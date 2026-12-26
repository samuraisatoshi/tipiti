// End-to-end tests for PQC hybrid encrypted containers (ML-KEM-1024 + X25519 + Argon2id + VFS).
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tipiti_core::vfs::{VfsOptions, VirtualFs};
use tipiti_core::{ArchiveReader, ReaderLimits};
use tipiti_crypto::{HybridIdentity, PqcArchiveCipher, UnlockCredential};

fn tipiti_bin() -> &'static str { env!("CARGO_BIN_EXE_tipiti") }

fn temp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_pqc_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn make_payload(rows: usize) -> Vec<u8> {
    let mut s = String::new();
    for i in 0..rows {
        s.push_str(&format!(
            "{{\"id\":\"{i}\",\"secret\":\"top-secret-entry-{i:06}\",\"host\":\"node-{}\",\"ok\":true}}\n",
            i % 8
        ));
    }
    s.into_bytes()
}

#[test]
fn pqc_hybrid_multi_recipient_tamper_and_vfs_mount() {
    let d = temp_dir("e2e");
    let k1 = d.join("k1.key");
    let k2 = d.join("k2.key");
    let k3 = d.join("k3.key");
    let pw_file = d.join("pass.txt");
    fs::write(&pw_file, "correct-horse-battery-pqc\n").unwrap();

    let o1 = Command::new(tipiti_bin()).args(["keygen", "-o"]).arg(&k1).output().unwrap();
    assert!(o1.status.success(), "{}", String::from_utf8_lossy(&o1.stderr));
    let pk1 = String::from_utf8_lossy(&o1.stdout).trim().to_string();
    assert!(pk1.starts_with("tipiti1pub:"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&k1).unwrap().permissions().mode() & 0o777, 0o600);
    }

    let pub_from = Command::new(tipiti_bin()).args(["keygen", "--pub-from"]).arg(&k1).output().unwrap();
    assert!(pub_from.status.success());
    assert_eq!(String::from_utf8_lossy(&pub_from.stdout).trim(), pk1);

    let o2 = Command::new(tipiti_bin()).args(["keygen", "-o"]).arg(&k2).output().unwrap();
    assert!(o2.status.success());
    let pk2 = String::from_utf8_lossy(&o2.stdout).trim().to_string();
    assert!(Command::new(tipiti_bin()).args(["keygen", "-o"]).arg(&k3).output().unwrap().status.success());

    let rec_file = d.join("recipients.txt");
    fs::write(&rec_file, format!("# team keys\n{pk1}\n{pk2}\n")).unwrap();

    let in_dir = d.join("src");
    fs::create_dir_all(&in_dir).unwrap();
    let secret_ndjson = make_payload(2200);
    let secret_log = b"2026-12-26T16:00:00Z ERROR vault sensitive-token-abc123\n".repeat(400);
    fs::write(in_dir.join("confidential_records.ndjson"), &secret_ndjson).unwrap();
    fs::write(in_dir.join("audit_secret.log"), &secret_log).unwrap();

    let arch = d.join("vault.tipiti");
    let cr = Command::new(tipiti_bin())
        .arg("create").arg(&arch).arg(&in_dir)
        .arg("--recipient").arg(&rec_file)
        .arg("--passphrase-file").arg(&pw_file)
        .output().unwrap();
    assert!(cr.status.success(), "{}", String::from_utf8_lossy(&cr.stderr));
    let cr_out = String::from_utf8_lossy(&cr.stdout);
    assert!(cr_out.contains("encrypted=pqc-hybrid"), "stdout={cr_out}");

    // Ensure raw archive on disk hides filenames and plaintext contents (encrypted Central Index).
    let raw_arch = fs::read(&arch).unwrap();
    assert!(!raw_arch.windows(27).any(|w| w == b"confidential_records.ndjson"));
    assert!(!raw_arch.windows(16).any(|w| w == b"audit_secret.log"));
    assert!(!raw_arch.windows(22).any(|w| w == b"sensitive-token-abc123"));

    // Commands without credentials must refuse to open encrypted archive.
    let l_no = Command::new(tipiti_bin()).arg("list").arg(&arch).output().unwrap();
    assert!(!l_no.status.success() && String::from_utf8_lossy(&l_no.stderr).contains("encrypted"));
    let v_no = Command::new(tipiti_bin()).arg("verify").arg(&arch).output().unwrap();
    assert!(!v_no.status.success());
    let m_no = Command::new(tipiti_bin()).arg("mount").arg(&arch).arg("--serve-only").output().unwrap();
    assert!(!m_no.status.success());

    // Wrong identity and wrong passphrase fail.
    let l_bad = Command::new(tipiti_bin()).arg("list").arg(&arch).arg("--identity").arg(&k3).output().unwrap();
    assert!(!l_bad.status.success());
    let l_badpw = Command::new(tipiti_bin()).arg("list").arg(&arch).args(["--passphrase", "nope"]).output().unwrap();
    assert!(!l_badpw.status.success());

    // k1, k2, passphrase file, and TIPITI_IDENTITY all unlock and restore byte-exact.
    for (idx, extra) in [
        vec!["--identity".into(), k1.display().to_string()],
        vec!["--identity".into(), k2.display().to_string()],
        vec!["--passphrase-file".into(), pw_file.display().to_string()],
    ].iter().enumerate() {
        let l = Command::new(tipiti_bin()).arg("list").arg(&arch).args(extra).output().unwrap();
        assert!(l.status.success(), "list {idx}: {}", String::from_utf8_lossy(&l.stderr));
        assert!(String::from_utf8_lossy(&l.stdout).contains("confidential_records.ndjson"));

        let v = Command::new(tipiti_bin()).arg("verify").arg(&arch).args(extra).output().unwrap();
        assert!(v.status.success(), "verify {idx}: {}", String::from_utf8_lossy(&v.stderr));

        let ext = d.join(format!("ext_{idx}"));
        let e = Command::new(tipiti_bin()).arg("extract").arg(&arch).arg("-C").arg(&ext).args(extra).output().unwrap();
        assert!(e.status.success(), "extract {idx}: {}", String::from_utf8_lossy(&e.stderr));
        assert_eq!(fs::read(ext.join("confidential_records.ndjson")).unwrap(), secret_ndjson);
        assert_eq!(fs::read(ext.join("audit_secret.log")).unwrap(), secret_log);
    }

    let l_env = Command::new(tipiti_bin()).env("TIPITI_IDENTITY", &k1).arg("list").arg(&arch).output().unwrap();
    assert!(l_env.status.success(), "{}", String::from_utf8_lossy(&l_env.stderr));

    // Direct zero-extraction VirtualFs random-access read over encrypted archive.
    let id1 = HybridIdentity::parse_keyfile(&fs::read_to_string(&k1).unwrap()).unwrap();
    let reader = Arc::new(ArchiveReader::open_with_cipher_opener(&arch, ReaderLimits::default(), |_, env| {
        Ok(Arc::new(PqcArchiveCipher::open(env, &[UnlockCredential::Identity(id1)])?))
    }).unwrap());
    assert!(reader.is_encrypted());
    let vfs = VirtualFs::open_with_reader(reader, VfsOptions::default()).unwrap();
    let fid = vfs.lookup(1, "confidential_records.ndjson").unwrap();
    let (slice, _) = vfs.read_slices(fid, 1024, 512).unwrap();
    assert_eq!(slice.as_slice(), &secret_ndjson[1024..1536]);

    // mount --serve-only starts cleanly on encrypted archive with --identity.
    let mut child = Command::new(tipiti_bin())
        .arg("mount").arg(&arch).arg("--serve-only").arg("--identity").arg(&k1)
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(child.try_wait().unwrap().is_none(), "mount --serve-only exited early");
    let _ = child.kill();
    let _ = child.wait();

    // Flipping 1 byte inside the encrypted Central Index must break list.
    let mut idx_tamp = raw_arch.clone();
    let idx_pos = idx_tamp.len() - 40;
    idx_tamp[idx_pos] ^= 0x01;
    let arch_idx_bad = d.join("idx_bad.tipiti");
    fs::write(&arch_idx_bad, &idx_tamp).unwrap();
    assert!(!Command::new(tipiti_bin()).arg("list").arg(&arch_idx_bad).arg("--identity").arg(&k1).output().unwrap().status.success());

    // Flipping 1 byte inside the first encrypted block payload must break verify and extract.
    let crypto_len = u32::from_le_bytes(raw_arch[24..28].try_into().unwrap()) as usize;
    let mut blk_tamp = raw_arch;
    blk_tamp[64 + crypto_len + 20] ^= 0x01;
    let arch_blk_bad = d.join("blk_bad.tipiti");
    fs::write(&arch_blk_bad, &blk_tamp).unwrap();
    assert!(!Command::new(tipiti_bin()).arg("verify").arg(&arch_blk_bad).arg("--identity").arg(&k1).output().unwrap().status.success());
    let ext_bad = d.join("ext_bad");
    assert!(!Command::new(tipiti_bin()).arg("extract").arg(&arch_blk_bad).arg("-C").arg(&ext_bad).arg("--identity").arg(&k1).output().unwrap().status.success());

    let _ = fs::remove_dir_all(&d);
}
