// Integration tests for compression profiles, --level/--block-size overrides, and YAML config.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tipiti_bin() -> &'static str {
    env!("CARGO_BIN_EXE_tipiti")
}

fn temp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_cfg_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn make_ndjson(rows: usize) -> Vec<u8> {
    let mut s = String::new();
    for i in 0..rows {
        s.push_str(&format!(
            "{{\"id\":\"{i}\",\"type\":\"PushEvent\",\"actor\":{{\"login\":\"dev{}\"}},\"repo\":{{\"name\":\"org/r{}\"}},\"ok\":true}}\n",
            i % 12, i % 6
        ));
    }
    s.into_bytes()
}

fn make_log(rows: usize) -> Vec<u8> {
    let mut s = String::new();
    for i in 0..rows {
        s.push_str(&format!(
            "2026-12-26T12:00:{:02}Z INFO edge req={} src=10.0.1.{} status=200 bytes={}\n",
            i % 60, 1000 + i, (i % 200) + 1, 512 + (i * 17) % 4096
        ));
    }
    s.into_bytes()
}

#[test]
fn config_init_check_and_overwrite_guard() {
    let d = temp_dir("init");
    let cfg = d.join("tipiti.yaml");

    let out = Command::new(tipiti_bin()).args(["config", "init"]).arg(&cfg).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(cfg.exists());

    let out2 = Command::new(tipiti_bin()).args(["config", "init"]).arg(&cfg).output().unwrap();
    assert!(!out2.status.success());

    let out3 = Command::new(tipiti_bin()).args(["config", "init"]).arg(&cfg).arg("--force").output().unwrap();
    assert!(out3.status.success());

    let chk = Command::new(tipiti_bin()).args(["config", "check"]).arg(&cfg).output().unwrap();
    assert!(chk.status.success(), "{}", String::from_utf8_lossy(&chk.stderr));
    let stdout = String::from_utf8_lossy(&chk.stdout);
    assert!(stdout.contains("cold-audit") && stdout.contains("cold-archival") && stdout.contains("streaming-origin"));
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn profiles_and_direct_overrides_round_trip() {
    let d = temp_dir("profiles");
    let src = d.join("events.ndjson");
    let raw = make_ndjson(1500);
    fs::write(&src, &raw).unwrap();

    let cases: &[&[&str]] = &[
        &["--profile", "fast"],
        &["--profile", "balanced"],
        &["--profile", "max-stream"],
        &["--profile", "archival"],
        &["--level", "9", "--block-size", "2M"],
    ];
    for (idx, flags) in cases.iter().enumerate() {
        let arch = d.join(format!("out_{idx}.tipiti"));
        let ext = d.join(format!("ext_{idx}"));
        let mut cmd = Command::new(tipiti_bin());
        cmd.arg("create").arg(&arch).arg(&src).arg("--no-dedup").args(*flags);
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "flags={flags:?}: {}", String::from_utf8_lossy(&out.stderr));
        let ver = Command::new(tipiti_bin()).arg("verify").arg(&arch).output().unwrap();
        assert!(ver.status.success(), "verify flags={flags:?}: {}", String::from_utf8_lossy(&ver.stderr));
        let ex = Command::new(tipiti_bin()).arg("extract").arg(&arch).arg("-C").arg(&ext).output().unwrap();
        assert!(ex.status.success(), "extract flags={flags:?}: {}", String::from_utf8_lossy(&ex.stderr));
        assert_eq!(fs::read(ext.join("events.ndjson")).unwrap(), raw, "mismatch for {flags:?}");
    }
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn yaml_config_objectives_env_var_and_no_autodiscovery() {
    let d = temp_dir("yaml");
    let in_dir = d.join("in");
    fs::create_dir_all(&in_dir).unwrap();
    let log_raw = make_log(400);
    let ndj_raw = make_ndjson(400);
    fs::write(in_dir.join("app.log"), &log_raw).unwrap();
    fs::write(in_dir.join("events.ndjson"), &ndj_raw).unwrap();

    let cfg = d.join("custom.yaml");
    fs::write(&cfg, "\
defaults:
  objective: cold-audit
objectives:
  cold-audit:
    base: max-stream
    dedup: false
    types:
      logs:   { level: 12, block_size: 4M }
      ndjson: { level: 15, block_size: 4M }
  override-obj:
    base: fast
").unwrap();

    // Ensure a bogus ./tipiti.yaml in cwd is NOT auto-discovered (Option A).
    fs::write(d.join("tipiti.yaml"), "BOGUS: [invalid\n").unwrap();
    let arch_no_cfg = d.join("nocfg.tipiti");
    let o0 = Command::new(tipiti_bin()).current_dir(&d)
        .args(["create"]).arg(&arch_no_cfg).arg(&in_dir).output().unwrap();
    assert!(o0.status.success(), "Option A must ignore local tipiti.yaml: {}", String::from_utf8_lossy(&o0.stderr));

    // TIPITI_CONFIG env var activates YAML; CLI --level overrides YAML.
    let arch_env = d.join("env.tipiti");
    let o1 = Command::new(tipiti_bin()).env("TIPITI_CONFIG", &cfg)
        .args(["create"]).arg(&arch_env).arg(&in_dir).args(["--level", "19"]).output().unwrap();
    assert!(o1.status.success(), "{}", String::from_utf8_lossy(&o1.stderr));
    let s1 = String::from_utf8_lossy(&o1.stdout);
    assert!(s1.contains("profile=cold-audit"), "stdout={s1}");

    // Explicit --config overrides TIPITI_CONFIG and --objective selects override-obj.
    let bad = d.join("bad.yaml");
    fs::write(&bad, "defaults:\n  unknown_key: 123\n").unwrap();
    let o2 = Command::new(tipiti_bin()).env("TIPITI_CONFIG", &bad)
        .args(["create"]).arg(d.join("ok2.tipiti")).arg(&in_dir)
        .arg("--config").arg(&cfg).args(["--objective", "override-obj"]).output().unwrap();
    assert!(o2.status.success(), "{}", String::from_utf8_lossy(&o2.stderr));
    assert!(String::from_utf8_lossy(&o2.stdout).contains("profile=override-obj"));

    // Verify lossless extraction for env archive.
    let ext = d.join("ext");
    assert!(Command::new(tipiti_bin()).args(["extract"]).arg(&arch_env).args(["-C"]).arg(&ext).output().unwrap().status.success());
    assert_eq!(fs::read(ext.join("app.log")).unwrap(), log_raw);
    assert_eq!(fs::read(ext.join("events.ndjson")).unwrap(), ndj_raw);

    // Non-media lossy inside YAML must fail validation with line number.
    let bad_lossy = d.join("bad_lossy.yaml");
    fs::write(&bad_lossy, "objectives:\n  x:\n    types:\n      logs: { lossy: near }\n").unwrap();
    let o3 = Command::new(tipiti_bin()).args(["config", "check"]).arg(&bad_lossy).output().unwrap();
    assert!(!o3.status.success());
    let err = String::from_utf8_lossy(&o3.stderr);
    assert!(err.contains("line 4") && err.contains("non-media"), "stderr={err}");
    let _ = fs::remove_dir_all(&d);
}
