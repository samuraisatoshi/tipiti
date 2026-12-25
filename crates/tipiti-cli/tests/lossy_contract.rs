// Integration contracts verifying opt-in lossy flags never affect non-media data.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

const BIN: &str = env!("CARGO_BIN_EXE_tipiti");

fn tmp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_lossy_contract_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn run_tipiti(args: &[&str]) -> std::process::Output {
    Command::new(BIN).args(args).output().expect("spawn tipiti")
}

#[test]
fn test_lossy_never_alters_non_media_data() {
    let dir = tmp_dir("nonmedia");
    let src = dir.join("src");
    let out = dir.join("out");
    fs::create_dir_all(&src).unwrap();

    let log_data: String = (0..200)
        .map(|i| format!("2026-12-25T10:00:{:02}Z INFO req_id={} status=200 ip=10.0.0.{}\n", i % 60, 1000 + i, i % 250))
        .collect();
    let ndjson_data: String = (0..120)
        .map(|i| format!("{{\"ts\":{},\"service\":\"api\",\"ok\":true,\"lat\":{}}}\n", 1_700_000_000 + i, i % 30))
        .collect();
    let text_data = "Tipiti preserves text, source code, and documentation byte-for-byte.\n".repeat(64);
    let bin_data: Vec<u8> = (0..8192).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();

    fs::write(src.join("cloud.log"), &log_data).unwrap();
    fs::write(src.join("events.ndjson"), &ndjson_data).unwrap();
    fs::write(src.join("notes.txt"), &text_data).unwrap();
    fs::write(src.join("blob.bin"), &bin_data).unwrap();

    let archive = dir.join("test.tipiti");
    let create = run_tipiti(&["create", archive.to_str().unwrap(), src.to_str().unwrap(), "--lossy", "streaming"]);
    assert!(create.status.success(), "stderr: {}", String::from_utf8_lossy(&create.stderr));
    let stdout = String::from_utf8_lossy(&create.stdout);
    assert!(stdout.contains("lossy=q52(scope=all)"), "unexpected stdout: {stdout}");
    assert!(stdout.contains("protected=4"), "unexpected stdout: {stdout}");

    let list = run_tipiti(&["list", archive.to_str().unwrap()]);
    assert!(list.status.success());
    let list_out = String::from_utf8_lossy(&list.stdout);
    assert!(!list_out.contains("lossy/"), "non-media entry marked lossy:\n{list_out}");

    let verify = run_tipiti(&["verify", archive.to_str().unwrap()]);
    assert!(verify.status.success(), "stderr: {}", String::from_utf8_lossy(&verify.stderr));

    let extract = run_tipiti(&["extract", archive.to_str().unwrap(), "-C", out.to_str().unwrap()]);
    assert!(extract.status.success(), "stderr: {}", String::from_utf8_lossy(&extract.stderr));
    assert_eq!(fs::read_to_string(out.join("cloud.log")).unwrap(), log_data);
    assert_eq!(fs::read_to_string(out.join("events.ndjson")).unwrap(), ndjson_data);
    assert_eq!(fs::read_to_string(out.join("notes.txt")).unwrap(), text_data);
    assert_eq!(fs::read(out.join("blob.bin")).unwrap(), bin_data);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_inspect_shows_lossy_protection_and_media_mode() {
    let dir = tmp_dir("inspect");
    let log_path = dir.join("sample.log");
    fs::write(&log_path, "2026-12-25T10:00:00Z INFO hello world\n".repeat(40)).unwrap();
    let out_log = run_tipiti(&["inspect", log_path.to_str().unwrap(), "--lossy", "balanced"]);
    assert!(out_log.status.success(), "stderr: {}", String::from_utf8_lossy(&out_log.stderr));
    let txt_log = String::from_utf8_lossy(&out_log.stdout);
    assert!(txt_log.contains("protected (always 100% lossless)"), "unexpected:\n{txt_log}");

    let avi_path = dir.join("clip.avi");
    let mut vs = b"strh\x38\x00\x00\x00vidsI420".to_vec();
    vs.resize(8 + 56, 0);
    vs.extend_from_slice(b"strf\x28\x00\x00\x00");
    vs.extend_from_slice(&40u32.to_le_bytes());
    vs.extend_from_slice(&64u32.to_le_bytes());
    vs.extend_from_slice(&48u32.to_le_bytes());
    vs.extend_from_slice(&1u16.to_le_bytes());
    vs.extend_from_slice(&12u16.to_le_bytes());
    vs.extend_from_slice(b"I420");
    vs.resize(vs.len() + 20, 0);
    let mut strl = b"LIST".to_vec();
    strl.extend_from_slice(&((4 + vs.len()) as u32).to_le_bytes());
    strl.extend_from_slice(b"strl");
    strl.extend_from_slice(&vs);
    let mut hdrl = b"LIST".to_vec();
    hdrl.extend_from_slice(&((4 + strl.len()) as u32).to_le_bytes());
    hdrl.extend_from_slice(b"hdrl");
    hdrl.extend_from_slice(&strl);
    let mut avi = b"RIFF".to_vec();
    avi.extend_from_slice(&((4 + hdrl.len()) as u32).to_le_bytes());
    avi.extend_from_slice(b"AVI ");
    avi.extend_from_slice(&hdrl);
    fs::write(&avi_path, &avi).unwrap();
    let out_avi = run_tipiti(&["inspect", avi_path.to_str().unwrap(), "--lossy", "balanced"]);
    assert!(out_avi.status.success(), "stderr: {}", String::from_utf8_lossy(&out_avi.stderr));
    let txt_avi = String::from_utf8_lossy(&out_avi.stdout);
    assert!(txt_avi.contains("q68"), "unexpected:\n{txt_avi}");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn test_lossy_cli_validation_errors() {
    let dir = tmp_dir("cli_err");
    let inp = dir.join("a.txt");
    let arch = dir.join("out.tipiti");
    fs::write(&inp, "hello world").unwrap();

    for bad in [
        vec!["create", arch.to_str().unwrap(), inp.to_str().unwrap(), "--quality", "0"],
        vec!["create", arch.to_str().unwrap(), inp.to_str().unwrap(), "--quality", "101"],
        vec!["create", arch.to_str().unwrap(), inp.to_str().unwrap(), "--lossy", "high", "--quality", "80"],
        vec!["create", arch.to_str().unwrap(), inp.to_str().unwrap(), "--lossy-scope", "video"],
    ] {
        let out = run_tipiti(&bad);
        assert!(!out.status.success(), "expected error for args {bad:?}");
    }

    let ok = run_tipiti(&["create", arch.to_str().unwrap(), inp.to_str().unwrap(), "--quality", "100"]);
    assert!(ok.status.success(), "stderr: {}", String::from_utf8_lossy(&ok.stderr));
    let stdout = String::from_utf8_lossy(&ok.stdout);
    assert!(!stdout.contains("lossy="), "quality=100 must remain lossless: {stdout}");

    let _ = fs::remove_dir_all(&dir);
}
