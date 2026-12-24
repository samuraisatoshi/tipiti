// End-to-end integration tests for the tarl CLI binary.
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

#[test]
fn test_version_help_and_usage_errors() {
    let v = Command::new(tarl_bin()).arg("--version").output().unwrap();
    assert!(v.status.success());
    assert!(String::from_utf8_lossy(&v.stdout).contains("tarl 0.2.0"));

    let h = Command::new(tarl_bin()).arg("--help").output().unwrap();
    assert!(h.status.success());
    assert!(String::from_utf8_lossy(&h.stdout).contains("Usage: tarl"));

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

    // 1. Repetitive text
    let prose = "TARL evoluindo o POSIX tar com indice central e ontologia.\n".repeat(400);
    fs::write(src.join("notes.txt"), &prose).unwrap();

    // 2. Structured NDJSON (triggers ONTOLOGY_COLUMNAR)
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

    // 3. Pre-compressed MP4 magic (triggers STORE bypass)
    let mut mp4 = vec![0u8; 4096];
    mp4[4..8].copy_from_slice(b"ftyp");
    for (i, b) in mp4[12..].iter_mut().enumerate() {
        *b = ((i * 73) ^ (i >> 3)) as u8;
    }
    fs::write(src.join("clip.mp4"), &mp4).unwrap();

    let arch = root.join("bundle.tarl");
    let cr = Command::new(tarl_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success(), "create failed: {}", String::from_utf8_lossy(&cr.stderr));

    // List confirms columnar + store routing
    let ls = Command::new(tarl_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(ls.status.success());
    let ls_out = String::from_utf8_lossy(&ls.stdout);
    assert!(ls_out.contains("zstd/col"), "expected NDJSON columnar transform in:\n{ls_out}");
    assert!(ls_out.contains("store/raw"), "expected MP4 store bypass in:\n{ls_out}");

    // Verify succeeds on intact archive
    let vf = Command::new(tarl_bin()).args(["verify", arch.to_str().unwrap()]).output().unwrap();
    assert!(vf.status.success(), "verify failed: {}", String::from_utf8_lossy(&vf.stderr));

    // Single-entry extract restores exact bytes
    let ex = Command::new(tarl_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap(), "telemetry.ndjson"])
        .output()
        .unwrap();
    assert!(ex.status.success(), "extract failed: {}", String::from_utf8_lossy(&ex.stderr));
    assert_eq!(fs::read_to_string(out.join("telemetry.ndjson")).unwrap(), ndjson);
    assert!(!out.join("notes.txt").exists(), "single-entry extract should skip other entries");

    // Single-bit flip in first payload byte MUST fail verify
    let mut raw_arch = fs::read(&arch).unwrap();
    raw_arch[84] ^= 0x01; // inside first block payload (after 64B header + 20B block hdr)
    let corrupt = root.join("corrupt.tarl");
    fs::write(&corrupt, &raw_arch).unwrap();
    let vfc = Command::new(tarl_bin()).args(["verify", corrupt.to_str().unwrap()]).output().unwrap();
    assert!(!vfc.status.success(), "verify must reject corrupted block");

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
