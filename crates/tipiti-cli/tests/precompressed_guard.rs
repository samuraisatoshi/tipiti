use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_pcg_{tag}_{}_{nanos}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    d
}

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_tipiti")
}

#[test]
fn ultra_rejects_zip_with_actionable_hint() {
    let d = tmp_dir("ultra_zip");
    let zip = d.join("bundle.zip");
    let out = d.join("out.tipiti");
    let mut data = b"PK\x03\x04\x14\x00\x00\x00\x08\x00".to_vec();
    data.extend_from_slice(&vec![0x55u8; 4096]);
    fs::write(&zip, &data).unwrap();

    let st = Command::new(bin()).args(["create", "--profile", "ultra"]).arg(&out).arg(&zip).output().unwrap();
    assert!(!st.status.success(), "expected ultra to reject zip");
    let err = String::from_utf8_lossy(&st.stderr);
    assert!(err.contains("unpack"), "missing unpack hint: {err}");
    assert!(err.contains("--allow-precompressed-archives"), "missing opt-out flag: {err}");
    assert!(!out.exists(), "output archive should be cleaned up on refusal");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn ultra_allows_zip_with_opt_out_and_roundtrips() {
    let d = tmp_dir("ultra_zip_ok");
    let zip = d.join("bundle.zip");
    let out = d.join("out.tipiti");
    let ext = d.join("ext");
    let mut data = b"PK\x03\x04\x14\x00\x00\x00\x08\x00".to_vec();
    data.extend_from_slice(&vec![0x3Au8; 4096]);
    fs::write(&zip, &data).unwrap();

    let st = Command::new(bin())
        .args(["create", "--profile", "ultra", "--allow-precompressed-archives"])
        .arg(&out)
        .arg(&zip)
        .output()
        .unwrap();
    assert!(st.status.success(), "stderr: {}", String::from_utf8_lossy(&st.stderr));

    let ex = Command::new(bin()).arg("extract").arg(&out).arg("-C").arg(&ext).output().unwrap();
    assert!(ex.status.success(), "stderr: {}", String::from_utf8_lossy(&ex.stderr));
    assert_eq!(fs::read(ext.join("bundle.zip")).unwrap(), data);
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn default_profile_warns_on_zip_and_succeeds() {
    let d = tmp_dir("def_zip");
    let zip = d.join("data.zip");
    let out = d.join("out.tipiti");
    let mut data = b"PK\x03\x04\x14\x00\x00\x00\x08\x00".to_vec();
    data.extend_from_slice(&vec![0x11u8; 4096]);
    fs::write(&zip, &data).unwrap();

    let st = Command::new(bin()).arg("create").arg(&out).arg(&zip).output().unwrap();
    assert!(st.status.success(), "stderr: {}", String::from_utf8_lossy(&st.stderr));
    let err = String::from_utf8_lossy(&st.stderr);
    assert!(err.contains("already compressed"), "expected warning on stderr: {err}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn ultra_keeps_png_media_silent_store() {
    let d = tmp_dir("ultra_png");
    let png = d.join("photo.png");
    let out = d.join("out.tipiti");
    let mut data = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDR".to_vec();
    data.extend_from_slice(&vec![0x77u8; 4096]);
    fs::write(&png, &data).unwrap();

    let st = Command::new(bin()).args(["create", "--profile", "ultra"]).arg(&out).arg(&png).output().unwrap();
    assert!(st.status.success(), "stderr: {}", String::from_utf8_lossy(&st.stderr));
    let err = String::from_utf8_lossy(&st.stderr);
    assert!(!err.contains("already compressed"), "unexpected warning for PNG: {err}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn ultra_rejects_tar_containing_zip_member() {
    let d = tmp_dir("ultra_tar_zip");
    let tar = d.join("jars.tar");
    let out = d.join("out.tipiti");
    let mut data = vec![0u8; 2048];
    data[..8].copy_from_slice(b"test.jar");
    data[257..263].copy_from_slice(b"ustar\0");
    data[512..516].copy_from_slice(b"PK\x03\x04");
    fs::write(&tar, &data).unwrap();

    let st = Command::new(bin()).args(["create", "--profile", "ultra"]).arg(&out).arg(&tar).output().unwrap();
    assert!(!st.status.success(), "expected ultra to reject tar with embedded ZIP");
    let err = String::from_utf8_lossy(&st.stderr);
    assert!(err.contains("TAR containing pre-compressed"), "unexpected err: {err}");
    assert!(err.contains("tar -xf"), "missing tar unpack hint: {err}");
    let _ = fs::remove_dir_all(&d);
}

fn write_tar_member(out: &mut Vec<u8>, name: &[u8], body: &[u8]) {
    let mut hdr = [0u8; 512];
    hdr[..name.len()].copy_from_slice(name);
    let sz = format!("{:011o}\0", body.len());
    hdr[124..136].copy_from_slice(sz.as_bytes());
    hdr[156] = b'0';
    hdr[257..263].copy_from_slice(b"ustar\0");
    out.extend_from_slice(&hdr);
    out.extend_from_slice(body);
    let pad = (512 - (body.len() % 512)) % 512;
    out.extend(std::iter::repeat_n(0u8, pad));
}

#[test]
fn ultra_rejects_tar_with_zip_past_64kib() {
    let d = tmp_dir("ultra_tar_zip_deep");
    let tar = d.join("deep.tar");
    let out = d.join("out.tipiti");
    let mut data = Vec::new();
    let txt = vec![b'a'; 72 * 1024];
    write_tar_member(&mut data, b"readme.txt", &txt);
    let mut zip = b"PK\x03\x04\x14\x00\x00\x00\x08\x00".to_vec();
    zip.extend(std::iter::repeat_n(0x42u8, 1024));
    write_tar_member(&mut data, b"mod.jar", &zip);
    data.extend(std::iter::repeat_n(0u8, 1024));
    fs::write(&tar, &data).unwrap();

    let st = Command::new(bin()).args(["create", "--profile", "ultra"]).arg(&out).arg(&tar).output().unwrap();
    assert!(!st.status.success(), "expected ultra to reject tar with deep ZIP");
    let err = String::from_utf8_lossy(&st.stderr);
    assert!(err.contains("TAR containing pre-compressed"), "unexpected err: {err}");
    assert!(err.contains("tar -xf"), "missing tar unpack hint: {err}");
    let _ = fs::remove_dir_all(&d);
}

#[test]
fn ultra_allows_plain_xml_tar() {
    let d = tmp_dir("ultra_xml_tar");
    let tar = d.join("docs.tar");
    let out = d.join("out.tipiti");
    let ext = d.join("ext");
    let mut data = Vec::new();
    let xml = b"<doc><title>Alpha</title><body id=\"1\">Bravo charlie delta.</body></doc>\n".repeat(40);
    write_tar_member(&mut data, b"a.xml", &xml);
    write_tar_member(&mut data, b"b.xml", &xml);
    data.extend(std::iter::repeat_n(0u8, 1024));
    fs::write(&tar, &data).unwrap();

    let st = Command::new(bin()).args(["create", "--profile", "ultra"]).arg(&out).arg(&tar).output().unwrap();
    assert!(st.status.success(), "stderr: {}", String::from_utf8_lossy(&st.stderr));
    let ex = Command::new(bin()).arg("extract").arg(&out).arg("-C").arg(&ext).output().unwrap();
    assert!(ex.status.success(), "stderr: {}", String::from_utf8_lossy(&ex.stderr));
    assert_eq!(fs::read(ext.join("docs.tar")).unwrap(), data);
    let _ = fs::remove_dir_all(&d);
}

