// Integration tests for SHA-256-verified embedded LLM agent docs (including binary tamper).
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tipiti_bin() -> &'static str { env!("CARGO_BIN_EXE_tipiti") }

fn temp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_help_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn embedded_help_works_standalone_and_verifies_pins() {
    let empty = temp_dir("empty_cwd");

    let idx = Command::new(tipiti_bin()).current_dir(&empty).arg("help").output().unwrap();
    assert!(idx.status.success(), "{}", String::from_utf8_lossy(&idx.stderr));
    let idx_txt = String::from_utf8_lossy(&idx.stdout);
    for topic in ["agent", "yaml", "profiles", "crypto", "mount", "format"] {
        assert!(idx_txt.contains(topic), "missing topic '{topic}' in:\n{idx_txt}");
    }

    let man = Command::new(tipiti_bin()).current_dir(&empty).args(["help", "--manifest"]).output().unwrap();
    assert!(man.status.success(), "{}", String::from_utf8_lossy(&man.stderr));
    let man_txt = String::from_utf8_lossy(&man.stdout);
    let manifest_hex = man_txt
        .lines()
        .find_map(|l| l.strip_prefix("manifest_sha256: "))
        .expect("manifest_sha256 line")
        .trim();
    assert_eq!(manifest_hex.len(), 64);

    // Every topic and alias works from an empty directory with zero external files.
    for args in [
        &["help", "agent"][..],
        &["help", "yaml"][..],
        &["--help", "yaml"][..],
        &["help", "profiles"][..],
        &["help", "crypto"][..],
        &["help", "pqc"][..],
        &["help", "mount"][..],
        &["help", "format"][..],
        &["help", "--all"][..],
    ] {
        let out = Command::new(tipiti_bin()).current_dir(&empty).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert!(!out.stdout.is_empty(), "empty output for {args:?}");
    }

    // Matching external pin via CLI and env var succeeds.
    let ok_cli = Command::new(tipiti_bin()).current_dir(&empty)
        .args(["help", "yaml", "--expect-manifest", manifest_hex]).output().unwrap();
    assert!(ok_cli.status.success() && String::from_utf8_lossy(&ok_cli.stdout).contains("tipiti.yaml"));

    let ok_env = Command::new(tipiti_bin()).current_dir(&empty)
        .env("TIPITI_HELP_MANIFEST_SHA256", manifest_hex)
        .args(["help", "agent"]).output().unwrap();
    assert!(ok_env.status.success() && String::from_utf8_lossy(&ok_env.stdout).contains("TIPITI-AGENT-GUIDE-V1"));

    // Wrong pin refuses and prints zero bytes to stdout.
    let bad_hex = "0".repeat(64);
    let bad_cli = Command::new(tipiti_bin()).current_dir(&empty)
        .args(["help", "yaml", "--expect-manifest", &bad_hex]).output().unwrap();
    assert!(!bad_cli.status.success());
    assert!(bad_cli.stdout.is_empty(), "must not leak help text on pin mismatch");
    assert!(String::from_utf8_lossy(&bad_cli.stderr).contains("SECURITY:"));

    let bad_env = Command::new(tipiti_bin()).current_dir(&empty)
        .env("TIPITI_HELP_MANIFEST_SHA256", &bad_hex)
        .args(["help", "agent"]).output().unwrap();
    assert!(!bad_env.status.success() && bad_env.stdout.is_empty());
    assert!(String::from_utf8_lossy(&bad_env.stderr).contains("SECURITY:"));

    // Unknown topic returns non-zero with topic list.
    let unk = Command::new(tipiti_bin()).current_dir(&empty).args(["help", "bogus"]).output().unwrap();
    assert!(!unk.status.success());
    assert!(String::from_utf8_lossy(&unk.stderr).contains("available:"));

    let _ = fs::remove_dir_all(&empty);
}

#[test]
fn detects_tampered_rodata_inside_binary() {
    let d = temp_dir("bin_tamper");
    let copy = d.join(format!("tipiti_tampered{}", std::env::consts::EXE_SUFFIX));
    let mut bytes = fs::read(tipiti_bin()).unwrap();
    let needle = b"TIPITI-AGENT-GUIDE-V1";
    let pos = bytes.windows(needle.len()).position(|w| w == needle).expect("embedded marker in binary");
    bytes[pos + needle.len() - 1] = b'2';
    fs::write(&copy, &bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&copy, fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = Command::new("codesign").args(["-f", "-s", "-"]).arg(&copy).output();
    }
    let out = Command::new(&copy).args(["help", "agent"]).output().unwrap();
    assert!(!out.status.success(), "tampered binary must fail help verification");
    assert!(out.stdout.is_empty(), "tampered binary must emit zero bytes of help text");
    if out.status.code().is_some() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(stderr.contains("SECURITY:"), "unexpected stderr: {stderr}");
    }
    let _ = fs::remove_dir_all(&d);
}
