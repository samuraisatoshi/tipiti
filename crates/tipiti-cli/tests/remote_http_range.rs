// Offline mock HTTP Range E2E tests for https://, s3:// SigV4, gs:// OAuth2, TPQE v1, and mount.
#![cfg(feature = "remote")]

use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

fn tipiti_bin() -> &'static str { env!("CARGO_BIN_EXE_tipiti") }

fn temp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_remote_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

struct MockState {
    data: Vec<u8>,
    etag: String,
    etag_flip_after: Option<usize>,
    requests: AtomicUsize,
    bytes_sent: AtomicU64,
    headers: Mutex<Vec<HashMap<String, String>>>,
    paths: Mutex<Vec<String>>,
    stop: AtomicBool,
}

struct MockServer {
    port: u16,
    state: Arc<MockState>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    fn start(data: Vec<u8>, etag: &str, etag_flip_after: Option<usize>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(false).unwrap();
        let state = Arc::new(MockState {
            data,
            etag: etag.to_string(),
            etag_flip_after,
            requests: AtomicUsize::new(0),
            bytes_sent: AtomicU64::new(0),
            headers: Mutex::new(Vec::new()),
            paths: Mutex::new(Vec::new()),
            stop: AtomicBool::new(false),
        });
        let st = Arc::clone(&state);
        let handle = thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut s) = stream else { break };
                if st.stop.load(Ordering::Relaxed) {
                    break;
                }
                let st2 = Arc::clone(&st);
                thread::spawn(move || handle_conn(&mut s, &st2));
            }
        });
        Self { port, state, handle: Some(handle) }
    }

    fn req_count(&self) -> usize { self.state.requests.load(Ordering::SeqCst) }
    fn sent_bytes(&self) -> u64 { self.state.bytes_sent.load(Ordering::SeqCst) }
    fn reset_counters(&self) {
        self.state.requests.store(0, Ordering::SeqCst);
        self.state.bytes_sent.store(0, Ordering::SeqCst);
        self.state.headers.lock().unwrap().clear();
        self.state.paths.lock().unwrap().clear();
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.state.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn handle_conn(stream: &mut TcpStream, st: &MockState) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut req_line = String::new();
    if reader.read_line(&mut req_line).unwrap_or(0) == 0 { return; }
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/").to_string();
    let mut hdrs = HashMap::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 { break; }
        let t = line.trim_end();
        if t.is_empty() { break; }
        if let Some((k, v)) = t.split_once(':') {
            hdrs.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    let idx = st.requests.fetch_add(1, Ordering::SeqCst);
    st.headers.lock().unwrap().push(hdrs.clone());
    st.paths.lock().unwrap().push(path);
    let etag = match st.etag_flip_after {
        Some(n) if idx >= n => "\"flipped-etag\"".to_string(),
        _ => st.etag.clone(),
    };
    let total = st.data.len();
    if method == "HEAD" {
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: {etag}\r\nConnection: close\r\n\r\n"
        );
        let _ = stream.write_all(resp.as_bytes());
        return;
    }
    if let Some(range) = hdrs.get("range").and_then(|r| r.strip_prefix("bytes=")) {
        let Some((s_str, e_str)) = range.split_once('-') else { return; };
        let (start, end) = if s_str.is_empty() {
            let suffix: usize = e_str.parse().unwrap_or(0);
            (total.saturating_sub(suffix), total.saturating_sub(1))
        } else {
            let s: usize = s_str.parse().unwrap_or(0);
            let e: usize = if e_str.is_empty() { total - 1 } else { e_str.parse().unwrap_or(total - 1) };
            (s, e.min(total - 1))
        };
        let slice = &st.data[start..=end];
        st.bytes_sent.fetch_add(slice.len() as u64, Ordering::SeqCst);
        let resp = format!(
            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{total}\r\nETag: {etag}\r\nConnection: close\r\n\r\n",
            slice.len()
        );
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.write_all(slice);
        return;
    }
    st.bytes_sent.fetch_add(total as u64, Ordering::SeqCst);
    let resp = format!("HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: {etag}\r\nConnection: close\r\n\r\n");
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(&st.data);
}

fn rpc_call(stream: &mut TcpStream, xid: u32, prog: u32, vers: u32, proc_no: u32, body: &[u8]) -> Vec<u8> {
    let mut msg = Vec::new();
    for v in [xid, 0, 2, prog, vers, proc_no, 0, 0, 0, 0] { msg.extend_from_slice(&v.to_be_bytes()); }
    msg.extend_from_slice(body);
    let rm = 0x8000_0000u32 | (msg.len() as u32);
    stream.write_all(&rm.to_be_bytes()).unwrap();
    stream.write_all(&msg).unwrap();
    let mut out = Vec::new();
    loop {
        let mut h = [0u8; 4];
        stream.read_exact(&mut h).unwrap();
        let w = u32::from_be_bytes(h);
        let mut frag = vec![0u8; (w & 0x7fff_ffff) as usize];
        stream.read_exact(&mut frag).unwrap();
        out.extend_from_slice(&frag);
        if (w & 0x8000_0000) != 0 { break; }
    }
    out[24..].to_vec()
}

fn nfs_lookup_and_read(port: u16, name: &str, len: usize) -> Vec<u8> {
    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut lb = Vec::new();
    lb.extend_from_slice(&8u32.to_be_bytes());
    lb.extend_from_slice(&1u64.to_le_bytes());
    lb.extend_from_slice(&(name.len() as u32).to_be_bytes());
    lb.extend_from_slice(name.as_bytes());
    while lb.len() % 4 != 0 { lb.push(0); }
    let r = rpc_call(&mut c, 1, 100_003, 3, 3, &lb);
    assert_eq!(u32::from_be_bytes(r[0..4].try_into().unwrap()), 0);
    assert_eq!(u32::from_be_bytes(r[4..8].try_into().unwrap()), 8);
    let fh = u64::from_le_bytes(r[8..16].try_into().unwrap());
    let mut rb = Vec::new();
    rb.extend_from_slice(&8u32.to_be_bytes());
    rb.extend_from_slice(&fh.to_le_bytes());
    rb.extend_from_slice(&0u64.to_be_bytes());
    rb.extend_from_slice(&(len as u32).to_be_bytes());
    let rr = rpc_call(&mut c, 2, 100_003, 3, 6, &rb);
    assert_eq!(u32::from_be_bytes(rr[0..4].try_into().unwrap()), 0);
    let dlen = u32::from_be_bytes(rr[100..104].try_into().unwrap()) as usize;
    assert_eq!(dlen, len);
    rr[104..104 + dlen].to_vec()
}

fn build_fixture(root: &Path, extra_create_args: &[&str]) -> (PathBuf, Vec<u8>, Vec<u8>) {
    let src = root.join("src");
    fs::create_dir_all(&src).unwrap();
    let small = b"tipiti remote small payload\n".repeat(40);
    let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
    let big: Vec<u8> = (0..(512 * 1024)).map(|_| {
        rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; rng as u8
    }).collect();
    fs::write(src.join("small.txt"), &small).unwrap();
    fs::write(src.join("big.bin"), &big).unwrap();
    let arch = root.join("fixture.tipiti");
    let mut args = vec!["create", arch.to_str().unwrap(), src.to_str().unwrap()];
    args.extend_from_slice(extra_create_args);
    let cr = Command::new(tipiti_bin()).args(args).output().unwrap();
    assert!(cr.status.success(), "create failed: {}", String::from_utf8_lossy(&cr.stderr));
    (arch, small, big)
}

#[test]
fn remote_plaintext_list_verify_extract_and_mount() {
    let root = temp_dir("plain");
    let (arch, small, _big) = build_fixture(&root, &[]);
    let bytes = fs::read(&arch).unwrap();
    let arch_len = bytes.len() as u64;
    let srv = MockServer::start(bytes, "\"v1-plain\"", None);
    let url = format!("http://127.0.0.1:{}/fixture.tipiti", srv.port);

    let lst = Command::new(tipiti_bin()).args(["list", &url]).output().unwrap();
    assert!(lst.status.success(), "{}", String::from_utf8_lossy(&lst.stderr));
    let out = String::from_utf8_lossy(&lst.stdout);
    assert!(out.contains("small.txt") && out.contains("big.bin"), "stdout={out}");
    assert!(srv.req_count() <= 2, "expected <=2 cold-open requests, got {}", srv.req_count());

    let ver = Command::new(tipiti_bin()).args(["verify", &url]).output().unwrap();
    assert!(ver.status.success(), "{}", String::from_utf8_lossy(&ver.stderr));

    srv.reset_counters();
    let ext_dir = root.join("out");
    let ext = Command::new(tipiti_bin())
        .args(["extract", &url, "-C", ext_dir.to_str().unwrap(), "small.txt"])
        .output().unwrap();
    assert!(ext.status.success(), "{}", String::from_utf8_lossy(&ext.stderr));
    assert_eq!(fs::read(ext_dir.join("small.txt")).unwrap(), small);
    assert!(srv.sent_bytes() < arch_len, "selective extract downloaded {} >= {}", srv.sent_bytes(), arch_len);

    let mut child = Command::new(tipiti_bin())
        .args(["mount", &url, "--serve-only"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());
    let mut banner = String::new();
    reader.read_line(&mut banner).unwrap();
    let port: u16 = banner.split(" on 127.0.0.1:").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    assert_eq!(nfs_lookup_and_read(port, "small.txt", small.len()), small);
    let _ = child.kill();
    let _ = child.wait();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn remote_tpqe_encrypted_requires_credentials_and_works() {
    let root = temp_dir("tpqe");
    let key = root.join("id.key");
    let pw = root.join("pw.txt");
    fs::write(&pw, "remote-pqc-passphrase\n").unwrap();
    let kg = Command::new(tipiti_bin()).args(["keygen", "-o", key.to_str().unwrap()]).output().unwrap();
    assert!(kg.status.success());
    let pk = String::from_utf8_lossy(&kg.stdout).trim().to_string();
    let rec = root.join("rec.txt");
    fs::write(&rec, format!("{pk}\n")).unwrap();
    let root2 = temp_dir("tpqe2");
    let (enc, small2, _) = build_fixture(&root2, &["--recipient", rec.to_str().unwrap(), "--passphrase-file", pw.to_str().unwrap()]);
    let srv = MockServer::start(fs::read(&enc).unwrap(), "\"v1-tpqe\"", None);
    let url = format!("http://127.0.0.1:{}/vault.tipiti", srv.port);

    let denied = Command::new(tipiti_bin()).args(["list", &url]).output().unwrap();
    assert!(!denied.status.success(), "encrypted archive must fail without credentials");

    let lst = Command::new(tipiti_bin()).args(["list", &url, "--identity", key.to_str().unwrap()]).output().unwrap();
    assert!(lst.status.success(), "{}", String::from_utf8_lossy(&lst.stderr));
    let ver = Command::new(tipiti_bin()).args(["verify", &url, "--passphrase-file", pw.to_str().unwrap()]).output().unwrap();
    assert!(ver.status.success(), "{}", String::from_utf8_lossy(&ver.stderr));
    let ext_dir = root2.join("out");
    let ext = Command::new(tipiti_bin())
        .args(["extract", &url, "-C", ext_dir.to_str().unwrap(), "small.txt", "--identity", key.to_str().unwrap()])
        .output().unwrap();
    assert!(ext.status.success(), "{}", String::from_utf8_lossy(&ext.stderr));
    assert_eq!(fs::read(ext_dir.join("small.txt")).unwrap(), small2);
    let _ = fs::remove_dir_all(&root);
    let _ = fs::remove_dir_all(&root2);
}

#[test]
fn remote_fail_closed_insecure_http_and_etag_drift() {
    let denied = Command::new(tipiti_bin()).args(["list", "http://example.com/archive.tipiti"]).output().unwrap();
    assert!(!denied.status.success());
    assert!(String::from_utf8_lossy(&denied.stderr).contains("--allow-insecure-http"));

    let root = temp_dir("etag");
    let (arch, _, _) = build_fixture(&root, &[]);
    let srv = MockServer::start(fs::read(&arch).unwrap(), "\"etag-v1\"", Some(2));
    let url = format!("http://127.0.0.1:{}/fixture.tipiti", srv.port);
    let ver = Command::new(tipiti_bin()).args(["verify", &url]).output().unwrap();
    assert!(!ver.status.success(), "verify must fail closed on ETag drift");
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn remote_s3_sigv4_and_gcs_oauth2_mock_headers() {
    let root = temp_dir("auth");
    let (arch, _, _) = build_fixture(&root, &[]);
    let srv = MockServer::start(fs::read(&arch).unwrap(), "\"v1-auth\"", None);
    let endpoint = format!("http://127.0.0.1:{}", srv.port);

    let s3 = Command::new(tipiti_bin())
        .args(["list", "s3://demo-bucket/folder/fixture.tipiti", "--s3-endpoint", &endpoint, "--s3-path-style", "--allow-insecure-http"])
        .env("AWS_ACCESS_KEY_ID", "AKIAIOSFODNN7EXAMPLE")
        .env("AWS_SECRET_ACCESS_KEY", "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY")
        .output().unwrap();
    assert!(s3.status.success(), "s3 failed: {}", String::from_utf8_lossy(&s3.stderr));
    let s3_hdrs = srv.state.headers.lock().unwrap();
    assert!(s3_hdrs.iter().any(|h| h.get("authorization").is_some_and(|v| v.starts_with("AWS4-HMAC-SHA256 "))), "missing SigV4 header: {s3_hdrs:?}");
    assert!(s3_hdrs.iter().any(|h| h.contains_key("x-amz-content-sha256")), "missing x-amz-content-sha256");
    drop(s3_hdrs);

    srv.reset_counters();
    let gs = Command::new(tipiti_bin())
        .args(["list", "gs://demo-bucket/folder/fixture.tipiti", "--allow-insecure-http"])
        .env("TIPITI_GCS_ENDPOINT", &endpoint)
        .env("TIPITI_GCS_TOKEN", "test-oauth-token")
        .output().unwrap();
    assert!(gs.status.success(), "gs failed: {}", String::from_utf8_lossy(&gs.stderr));
    let gs_hdrs = srv.state.headers.lock().unwrap();
    assert!(gs_hdrs.iter().any(|h| h.get("authorization").is_some_and(|v| v == "Bearer test-oauth-token")), "missing Bearer header: {gs_hdrs:?}");
    let _ = fs::remove_dir_all(&root);
}

