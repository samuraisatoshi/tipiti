// Regression tests for v1.8.1 QA findings: verify blind spots, atomic extract, help, inspect, RAW16 hint.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tipiti_core::{ArchiveReader, FOOTER_SIZE};

fn tipiti_bin() -> &'static str { env!("CARGO_BIN_EXE_tipiti") }

fn temp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_qa181_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn verify_catches_header_reserved_footer_reserved_and_block_header_mutations() {
    let d = temp_dir("verify_mut");
    let src = d.join("sample.txt");
    fs::write(&src, "tipiti verify hardening payload\n".repeat(400)).unwrap();

    // Plaintext archive mutations.
    let plain = d.join("plain.tipiti");
    let c = Command::new(tipiti_bin()).args(["create", plain.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    let ok = Command::new(tipiti_bin()).args(["verify", plain.to_str().unwrap()]).output().unwrap();
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));

    let orig = fs::read(&plain).unwrap();
    let ftr_start = orig.len() - FOOTER_SIZE;
    let first_blk_off = ArchiveReader::open(&plain).unwrap().blocks[0].offset as usize;
    for (label, pos) in [
        ("hdr_res0", 10usize),
        ("hdr_res1_24", 24),
        ("hdr_res1_40", 40),
        ("hdr_res1_63", 63),
        ("ftr_res_26", ftr_start + 26),
        ("blk_hdr_flags", first_blk_off - 2),
        ("blk_hdr_raw_len", first_blk_off - 20),
    ] {
        let mut bad = orig.clone();
        bad[pos] ^= 0x01;
        let mp = d.join(format!("plain_{label}.tipiti"));
        fs::write(&mp, &bad).unwrap();
        let out = Command::new(tipiti_bin()).args(["verify", mp.to_str().unwrap()]).output().unwrap();
        assert!(!out.status.success(), "verify missed plaintext mutation {label} at byte {pos}");
    }

    // Encrypted TPQE v1 archive mutations.
    let key = d.join("vault.key");
    let kg = Command::new(tipiti_bin()).args(["keygen", "-o", key.to_str().unwrap()]).output().unwrap();
    assert!(kg.status.success(), "{}", String::from_utf8_lossy(&kg.stderr));
    let pub_key = String::from_utf8(kg.stdout).unwrap().trim().to_string();
    let enc = d.join("enc.tipiti");
    let ce = Command::new(tipiti_bin())
        .args(["create", enc.to_str().unwrap(), src.to_str().unwrap(), "--recipient", &pub_key])
        .output().unwrap();
    assert!(ce.status.success(), "{}", String::from_utf8_lossy(&ce.stderr));
    let eok = Command::new(tipiti_bin())
        .args(["verify", enc.to_str().unwrap(), "--identity", key.to_str().unwrap()])
        .output().unwrap();
    assert!(eok.status.success(), "{}", String::from_utf8_lossy(&eok.stderr));

    let eorig = fs::read(&enc).unwrap();
    let eftr = eorig.len() - FOOTER_SIZE;
    let crypto_hdr_len = u32::from_le_bytes([eorig[24], eorig[25], eorig[26], eorig[27]]) as usize;
    let eblk_hdr = 64 + crypto_hdr_len;
    for (label, pos) in [
        ("enc_hdr_res0", 10usize),
        ("enc_hdr_res1_28", 28),
        ("enc_hdr_res1_63", 63),
        ("enc_ftr_res_26", eftr + 26),
        ("enc_blk_hdr_flags", eblk_hdr + 18),
        ("enc_blk_hdr_raw_len", eblk_hdr),
    ] {
        let mut bad = eorig.clone();
        bad[pos] ^= 0x01;
        let mp = d.join(format!("enc_{label}.tipiti"));
        fs::write(&mp, &bad).unwrap();
        let out = Command::new(tipiti_bin())
            .args(["verify", mp.to_str().unwrap(), "--identity", key.to_str().unwrap()])
            .output().unwrap();
        assert!(!out.status.success(), "verify missed TPQE mutation {label} at byte {pos}");
    }

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn extract_rolls_back_all_files_on_mid_archive_error() {
    let d = temp_dir("atomic_ext");
    let src_dir = d.join("in");
    fs::create_dir_all(src_dir.join("a")).unwrap();
    fs::create_dir_all(src_dir.join("b")).unwrap();
    fs::create_dir_all(src_dir.join("c")).unwrap();
    fs::write(src_dir.join("a/first.txt"), "alpha ".repeat(2000)).unwrap();
    fs::write(src_dir.join("b/second.txt"), "beta ".repeat(2000)).unwrap();
    fs::write(src_dir.join("c/third.txt"), "gamma ".repeat(2000)).unwrap();

    let arch = d.join("three.tipiti");
    let c = Command::new(tipiti_bin()).args(["create", arch.to_str().unwrap(), src_dir.to_str().unwrap()]).output().unwrap();
    assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));

    // Corrupt a payload byte in the final entry's block.
    let reader = ArchiveReader::open(&arch).unwrap();
    let third = reader.entries.iter().find(|e| e.path.ends_with("third.txt")).unwrap();
    let blk = &reader.blocks[third.first_block_idx as usize];
    let mut bytes = fs::read(&arch).unwrap();
    bytes[blk.offset as usize] ^= 0x55;
    fs::write(&arch, &bytes).unwrap();

    let out_dir = d.join("out");
    fs::create_dir_all(&out_dir).unwrap();
    let sentinel = out_dir.join("keep.txt");
    fs::write(&sentinel, "do-not-touch").unwrap();

    let ext = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out_dir.to_str().unwrap()])
        .output().unwrap();
    assert!(!ext.status.success(), "extract should fail on corrupt 3rd entry");
    assert_eq!(fs::read_to_string(&sentinel).unwrap(), "do-not-touch");
    let entries: Vec<_> = fs::read_dir(&out_dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(entries, vec!["keep.txt"], "leftover files or dirs found: {entries:?}");

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn subcommand_help_exits_zero_for_all_subcommands() {
    for cmd in ["create", "inspect", "list", "extract", "verify", "mount", "config", "keygen", "probe"] {
        for flag in ["--help", "-h"] {
            let out = Command::new(tipiti_bin()).args([cmd, flag]).output().unwrap();
            assert!(out.status.success(), "{cmd} {flag} failed: {}", String::from_utf8_lossy(&out.stderr));
            let stdout = String::from_utf8_lossy(&out.stdout);
            assert!(stdout.contains("Usage:"), "{cmd} {flag} missing Usage: header:\n{stdout}");
        }
    }
}

#[test]
fn inspect_recognizes_plaintext_and_encrypted_tipiti_without_leaking() {
    let d = temp_dir("inspect_tpti");
    let secret = d.join("top_secret_ledger_999.txt");
    fs::write(&secret, "confidential financial rows\n".repeat(100)).unwrap();

    let plain = d.join("plain.tipiti");
    let cp = Command::new(tipiti_bin()).args(["create", plain.to_str().unwrap(), secret.to_str().unwrap()]).output().unwrap();
    assert!(cp.status.success());
    let ip = Command::new(tipiti_bin()).args(["inspect", plain.to_str().unwrap()]).output().unwrap();
    assert!(ip.status.success(), "{}", String::from_utf8_lossy(&ip.stderr));
    let ip_out = String::from_utf8_lossy(&ip.stdout);
    assert!(ip_out.contains("Tipiti v1 archive"), "{ip_out}");
    assert!(!ip_out.contains("PreCompressed") && !ip_out.contains("STORE bypass"), "{ip_out}");

    let key = d.join("vault.key");
    let kg = Command::new(tipiti_bin()).args(["keygen", "-o", key.to_str().unwrap()]).output().unwrap();
    assert!(kg.status.success());
    let pub_key = String::from_utf8(kg.stdout).unwrap().trim().to_string();
    let enc = d.join("enc.tipiti");
    let ce = Command::new(tipiti_bin())
        .args(["create", enc.to_str().unwrap(), secret.to_str().unwrap(), "--recipient", &pub_key])
        .output().unwrap();
    assert!(ce.status.success());

    let ie = Command::new(tipiti_bin()).args(["inspect", enc.to_str().unwrap()]).output().unwrap();
    assert!(ie.status.success(), "{}", String::from_utf8_lossy(&ie.stderr));
    let ie_out = String::from_utf8_lossy(&ie.stdout);
    assert!(ie_out.contains("TPQE v1"), "{ie_out}");
    assert!(!ie_out.contains("PreCompressed") && !ie_out.contains("STORE bypass"), "{ie_out}");
    assert!(!ie_out.contains("top_secret_ledger_999"), "leaked encrypted filename: {ie_out}");

    let _ = fs::remove_dir_all(&d);
}

#[test]
fn headerless_raw_emits_raw_geom_hint_and_uses_r16_with_flag() {
    let d = temp_dir("raw_hint");
    let raw_path = d.join("photo.raw");
    let mut pixels = Vec::with_capacity(64 * 64 * 6);
    for y in 0..64u16 {
        for x in 0..64u16 {
            for v in [x * 512, y * 512, (x + y) * 256] {
                pixels.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    fs::write(&raw_path, &pixels).unwrap();

    let ins = Command::new(tipiti_bin()).args(["inspect", raw_path.to_str().unwrap()]).output().unwrap();
    assert!(ins.status.success());
    let ins_out = String::from_utf8_lossy(&ins.stdout);
    assert!(ins_out.contains("Hint:") && ins_out.contains("--raw-geom"), "{ins_out}");

    let no_geom = d.join("no_geom.tipiti");
    let c1 = Command::new(tipiti_bin())
        .args(["create", no_geom.to_str().unwrap(), raw_path.to_str().unwrap()])
        .output().unwrap();
    assert!(c1.status.success());
    assert!(String::from_utf8_lossy(&c1.stderr).contains("--raw-geom"));

    let with_geom = d.join("with_geom.tipiti");
    let c2 = Command::new(tipiti_bin())
        .args(["create", with_geom.to_str().unwrap(), raw_path.to_str().unwrap(), "--raw-geom", "64x64:rgb16le"])
        .output().unwrap();
    assert!(c2.status.success(), "{}", String::from_utf8_lossy(&c2.stderr));
    assert!(!String::from_utf8_lossy(&c2.stderr).contains("--raw-geom"));

    let ls = Command::new(tipiti_bin()).args(["list", with_geom.to_str().unwrap()]).output().unwrap();
    assert!(ls.status.success());
    assert!(String::from_utf8_lossy(&ls.stdout).contains("/r16"), "{}", String::from_utf8_lossy(&ls.stdout));

    let _ = fs::remove_dir_all(&d);
}

