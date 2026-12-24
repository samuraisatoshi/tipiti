// End-to-end integration tests for tarl v0.3.0 streaming, dedup, disk-swap, and guards.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tarl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_tarl")
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tarl-test-{label}-{nanos}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn make_incompressible_block(len: usize, seed: u64) -> Vec<u8> {
    let mut rng = seed;
    let mut out = vec![0u8; len];
    for b in &mut out {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        *b = rng as u8;
    }
    out
}

#[test]
fn test_version_help_and_usage_errors() {
    let v = Command::new(tarl_bin()).arg("--version").output().unwrap();
    assert!(v.status.success());
    assert!(String::from_utf8_lossy(&v.stdout).contains("tarl 0.3.0"));

    let h = Command::new(tarl_bin()).arg("--help").output().unwrap();
    assert!(h.status.success());
    let h_out = String::from_utf8_lossy(&h.stdout);
    assert!(h_out.contains("Usage: tarl"));
    assert!(h_out.contains("--disk-swap"));
    assert!(h_out.contains("--max-output"));

    let empty = Command::new(tarl_bin()).output().unwrap();
    assert_eq!(empty.status.code(), Some(2));

    let bad = Command::new(tarl_bin()).arg("bogus").output().unwrap();
    assert_eq!(bad.status.code(), Some(1));
}

#[test]
fn test_create_list_extract_verify_and_columnar_ndjson() {
    let root = temp_dir("e2e");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    let prose = "TARL evoluindo o POSIX tar com indice central e ontologia.\n".repeat(400);
    fs::write(src.join("notes.txt"), &prose).unwrap();

    let mut ndjson = String::new();
    let mut ts = 1_766_580_000_000_000_000i64;
    for i in 0..500 {
        ts += 10_000_000 + (i % 9) * 1000;
        let svc = ["tarl-api", "tarl-pack", "tarl-verify"][(i % 3) as usize];
        ndjson.push_str(&format!(
            "{{\"ts_ns\":{},\"service\":\"{}\",\"status\":200,\"lat\":{},\"trace\":\"tr-{:04x}\"}}\n",
            ts, svc, 400 + (i * 19) % 1000, i
        ));
    }
    fs::write(src.join("telemetry.ndjson"), &ndjson).unwrap();

    let mut mp4 = vec![0u8; 4096];
    mp4[4..8].copy_from_slice(b"ftyp");
    for (i, b) in mp4[12..].iter_mut().enumerate() {
        *b = ((i * 73) ^ (i >> 3)) as u8;
    }
    fs::write(src.join("clip.mp4"), &mp4).unwrap();

    let arch = root.join("bundle.tarl");
    let cr = Command::new(tarl_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success(), "create failed: {}", String::from_utf8_lossy(&cr.stderr));

    let ls = Command::new(tarl_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(ls.status.success());
    let ls_out = String::from_utf8_lossy(&ls.stdout);
    assert!(ls_out.contains("zstd/col"), "expected NDJSON columnar transform in:\n{ls_out}");
    assert!(ls_out.contains("store/raw"), "expected MP4 store bypass in:\n{ls_out}");

    let vf = Command::new(tarl_bin()).args(["verify", arch.to_str().unwrap()]).output().unwrap();
    assert!(vf.status.success(), "verify failed: {}", String::from_utf8_lossy(&vf.stderr));

    let ex = Command::new(tarl_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap(), "telemetry.ndjson"])
        .output()
        .unwrap();
    assert!(ex.status.success(), "extract failed: {}", String::from_utf8_lossy(&ex.stderr));
    assert_eq!(fs::read_to_string(out.join("telemetry.ndjson")).unwrap(), ndjson);
    assert!(!out.join("notes.txt").exists(), "single-entry extract should skip other entries");

    let mut raw_arch = fs::read(&arch).unwrap();
    raw_arch[84] ^= 0x01;
    let corrupt = root.join("corrupt.tarl");
    fs::write(&corrupt, &raw_arch).unwrap();
    let vfc = Command::new(tarl_bin()).args(["verify", corrupt.to_str().unwrap()]).output().unwrap();
    assert!(!vfc.status.success(), "verify must reject corrupted block");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_paged_streaming_and_cross_file_dedup() {
    let root = temp_dir("dedup");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    // 2.5 MiB incompressible payload copied 3 times (7.5 MiB total raw).
    let payload = make_incompressible_block(2_560 * 1024, 0xCAFE_BABE_1234_5678);
    for name in ["a.bin", "b.bin", "c.bin"] {
        fs::write(src.join(name), &payload).unwrap();
    }

    let arch_dedup = root.join("dedup.tarl");
    let cr = Command::new(tarl_bin())
        .args(["create", arch_dedup.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M", "--memory-limit", "16M"])
        .output()
        .unwrap();
    assert!(cr.status.success(), "create dedup failed: {}", String::from_utf8_lossy(&cr.stderr));
    let sz_dedup = fs::metadata(&arch_dedup).unwrap().len();
    assert!(sz_dedup < (payload.len() as u64) + 64 * 1024, "expected dedup archive near 1 copy, got {sz_dedup}");

    let arch_nodedup = root.join("nodedup.tarl");
    let cr2 = Command::new(tarl_bin())
        .args(["create", arch_nodedup.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M", "--no-dedup"])
        .output()
        .unwrap();
    assert!(cr2.status.success());
    let sz_nodedup = fs::metadata(&arch_nodedup).unwrap().len();
    assert!(sz_dedup * 2 < sz_nodedup, "dedup ({sz_dedup}) must be < 50% of no-dedup ({sz_nodedup})");

    let vf = Command::new(tarl_bin())
        .args(["verify", arch_dedup.to_str().unwrap(), "--page-size", "1M"])
        .output()
        .unwrap();
    assert!(vf.status.success(), "verify failed: {}", String::from_utf8_lossy(&vf.stderr));

    let ex = Command::new(tarl_bin())
        .args(["extract", arch_dedup.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ex.status.success(), "extract failed: {}", String::from_utf8_lossy(&ex.stderr));
    for name in ["a.bin", "b.bin", "c.bin"] {
        assert_eq!(fs::read(out.join(name)).unwrap(), payload, "mismatch on {name}");
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_disk_swap_cross_page_dedup_and_cleanup() {
    let root = temp_dir("swap");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    let payload = make_incompressible_block(2_048 * 1024, 0xDEAD_BEEF_9988_7766);
    fs::write(src.join("x.bin"), &payload).unwrap();
    fs::write(src.join("y.bin"), &payload).unwrap();

    let arch = root.join("swap.tarl");
    let cr = Command::new(tarl_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M", "--memory-limit", "16M", "--disk-swap"])
        .output()
        .unwrap();
    assert!(cr.status.success(), "create disk-swap failed: {}", String::from_utf8_lossy(&cr.stderr));
    let stdout = String::from_utf8_lossy(&cr.stdout);
    assert!(stdout.contains("swap=true"), "expected swap=true in: {stdout}");
    assert!(fs::metadata(&arch).unwrap().len() < (payload.len() as u64) + 64 * 1024);

    // Confirm zero leftover .tarl-swap-*.tmp files.
    let leftovers: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tarl-swap-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover swap files found: {leftovers:?}");

    let ex = Command::new(tarl_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ex.status.success());
    assert_eq!(fs::read(out.join("x.bin")).unwrap(), payload);
    assert_eq!(fs::read(out.join("y.bin")).unwrap(), payload);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_max_output_zip_bomb_guard() {
    let root = temp_dir("bomb");
    let src = root.join("zeros.bin");
    let out = root.join("out");
    fs::write(&src, vec![0u8; 200 * 1024]).unwrap();

    let arch = root.join("bomb.tarl");
    let cr = Command::new(tarl_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success());

    let ex = Command::new(tarl_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap(), "--max-output", "64K"])
        .output()
        .unwrap();
    assert!(!ex.status.success(), "extract must fail when exceeding max-output");
    assert!(String::from_utf8_lossy(&ex.stderr).contains("max-output"));
    assert!(!out.join("zeros.bin").exists(), "partial output file must be removed");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_disk_headroom_guard() {
    let root = temp_dir("headroom");
    let src = root.join("tiny.txt");
    fs::write(&src, b"hello headroom guard\n").unwrap();
    let arch = root.join("blocked.tarl");

    let cr = Command::new(tarl_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--disk-headroom", "999T"])
        .output()
        .unwrap();
    assert!(!cr.status.success(), "create must fail when free disk < headroom");
    let err = String::from_utf8_lossy(&cr.stderr);
    assert!(err.contains("disk headroom") || err.contains("free disk space"), "unexpected stderr: {err}");
    assert!(!arch.exists(), "partial archive must not remain after headroom failure");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_streaming_ndjson_columnar_across_pages() {
    let root = temp_dir("ndjson_mp");
    let src = root.join("big.ndjson");
    let out = root.join("out");

    let mut ndjson = String::with_capacity(1_800_000);
    let mut ts = 1_766_580_000_000_000_000i64;
    for i in 0..22_000usize {
        ts += 10_000_000 + (i as i64 % 11) * 1000;
        let svc = ["tarl-api", "tarl-pack", "tarl-verify", "tarl-sync"][i % 4];
        ndjson.push_str(&format!(
            "{{\"ts_ns\":{},\"service\":\"{}\",\"status\":200,\"lat\":{},\"trace\":\"tr-{:06x}\"}}\n",
            ts, svc, 400 + (i * 19) % 1000, i
        ));
    }
    assert!(ndjson.len() > 1_500_000);
    fs::write(&src, &ndjson).unwrap();

    let arch = root.join("big.tarl");
    let cr = Command::new(tarl_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M"])
        .output()
        .unwrap();
    assert!(cr.status.success(), "create failed: {}", String::from_utf8_lossy(&cr.stderr));

    let ls = Command::new(tarl_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(String::from_utf8_lossy(&ls.stdout).contains("zstd/col"), "multi-page NDJSON must retain zstd/col");

    let ex = Command::new(tarl_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ex.status.success());
    assert_eq!(fs::read_to_string(out.join("big.ndjson")).unwrap(), ndjson);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_ustar_auto_detection() {
    let root = temp_dir("ustar");
    let mut tar_data = vec![0u8; 1024];
    tar_data[0..9].copy_from_slice(b"hello.txt");
    tar_data[124..135].copy_from_slice(b"00000000000");
    tar_data[257..263].copy_from_slice(b"ustar\0");
    let tar_path = root.join("legacy.tar");
    fs::write(&tar_path, &tar_data).unwrap();

    let ls = Command::new(tarl_bin()).args(["list", tar_path.to_str().unwrap()]).output().unwrap();
    assert!(ls.status.success());
    let out = String::from_utf8_lossy(&ls.stdout);
    assert!(out.contains("detected POSIX ustar"));
    assert!(out.contains("hello.txt"));

    let _ = fs::remove_dir_all(&root);
}
