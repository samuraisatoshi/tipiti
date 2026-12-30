// End-to-end integration tests for Phase 1 .tipiti.idx search (local, drift, TPQE v1, HTTP Range).
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

fn bin() -> &'static str { env!("CARGO_BIN_EXE_tipiti") }

fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_sidx_{tag}_{nanos}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn generate_corpus(dir: &Path) {
    let mut ndjson = String::new();
    let mut logs = String::new();
    let mut sql = String::from("-- PostgreSQL database dump\nCREATE TABLE orders (id bigint, customer_id text, ts text);\n");
    // Generate ~16 blocks (16+ MiB total) so pruning ratios are unmistakable.
    for b in 0..16u32 {
        let day = 1 + b;
        let ts = format!("2026-12-{day:02}T10:00:00Z");
        for i in 0..4_200u32 {
            let level = if b == 7 && i == 123 { "error" } else if i % 200 == 0 { "warn" } else { "info" };
            let status = if b == 7 && i == 123 { 503 } else if b == 11 && i == 50 { 502 } else { 200 };
            let latency = if b == 7 && i == 123 { 980 } else { 15 + (i % 40) };
            let trace = if b == 7 && i == 123 {
                "deadbeef-7777-4444-8888-needle000001".to_string()
            } else {
                format!("tr-{b:02}-{i:05}-0000-000000000000")
            };
            let etype = if b == 7 && i == 123 { "OrderFailedEvent" } else { "HeartbeatEvent" };
            ndjson.push_str(&format!(
                "{{\"@type\":\"{etype}\",\"@id\":\"urn:ev:{b}:{i}\",\"ts\":\"{ts}\",\"level\":\"{level}\",\"status\":{status},\"latency_ms\":{latency},\"trace_id\":\"{trace}\"}}\n"
            ));
        }
        for i in 0..2_000u32 {
            let lvl = if b == 12 && i == 99 { "ERROR" } else { "INFO" };
            let req = if b == 12 && i == 99 { "logneedle-9999" } else { "ok-req" };
            logs.push_str(&format!("{ts} {lvl} service=billing status=200 req={req} idx={b}-{i}\n"));
        }
        for i in 0..1_200u32 {
            let cust = if b == 9 && i == 333 { "cust_vip_998877" } else { "cust_std" };
            sql.push_str(&format!(
                "INSERT INTO orders (id, customer_id, ts) VALUES ({}, '{cust}_{b}_{i}', '{ts}');\n",
                b * 10_000 + i
            ));
        }
    }
    fs::write(dir.join("events.jsonld"), ndjson).unwrap();
    fs::write(dir.join("app.log"), logs).unwrap();
    fs::write(dir.join("dump.sql"), sql).unwrap();
}

fn run_tipiti(args: &[&str]) -> std::process::Output {
    Command::new(bin()).args(args).output().unwrap()
}

fn parse_stat(stderr: &str, key: &str) -> u64 {
    for tok in stderr.split_whitespace() {
        if let Some(v) = tok.strip_prefix(&format!("{key}="))
            && let Ok(n) = v.parse::<u64>() { return n; }
    }
    panic!("missing stat '{key}' in stderr: {stderr}");
}

#[test]
fn search_help_commands_exit_zero() {
    for sub in ["index", "search"] {
        let out = run_tipiti(&[sub, "--help"]);
        assert!(out.status.success(), "{sub} --help failed: {:?}", String::from_utf8_lossy(&out.stderr));
    }
}

#[test]
fn search_parity_pruning_drift_and_tamper() {
    let dir = tmp_dir("main");
    let data = dir.join("corpus");
    fs::create_dir_all(&data).unwrap();
    generate_corpus(&data);
    let arch = dir.join("logs.tipiti");
    let idx = dir.join("logs.tipiti.idx");

    let c = run_tipiti(&["create", "--index", "--block-size", "1M", arch.to_str().unwrap(), data.to_str().unwrap()]);
    assert!(c.status.success(), "create failed: {}", String::from_utf8_lossy(&c.stderr));
    assert!(idx.exists(), "expected sidecar index at {}", idx.display());

    // 1. Bloom UUID lookup + exact parity with --no-index.
    let s_idx = run_tipiti(&["search", arch.to_str().unwrap(), "deadbeef-7777-4444-8888-needle000001", "--stats"]);
    let s_raw = run_tipiti(&["search", arch.to_str().unwrap(), "deadbeef-7777-4444-8888-needle000001", "--no-index"]);
    assert!(s_idx.status.success() && s_raw.status.success());
    assert_eq!(s_idx.stdout, s_raw.stdout);
    let stdout = String::from_utf8_lossy(&s_idx.stdout);
    assert!(stdout.contains("OrderFailedEvent") && stdout.lines().count() == 1);
    let stderr = String::from_utf8_lossy(&s_idx.stderr);
    let total = parse_stat(&stderr, "blocks_total");
    let decoded = parse_stat(&stderr, "decoded");
    assert!(total >= 10 && decoded < total / 3, "poor pruning: decoded={decoded}/{total} stderr={stderr}");

    // 2. Inverted JSON-LD @type + numeric zone map status>=500 + latency_ms>500.
    let s_inv = run_tipiti(&["search", arch.to_str().unwrap(), "@type=OrderFailedEvent", "status>=500", "latency_ms>500", "--count"]);
    assert!(s_inv.status.success());
    assert_eq!(String::from_utf8_lossy(&s_inv.stdout).trim(), "1");

    // 3. Zone map time window --since / --until.
    let s_ts = run_tipiti(&[
        "search", arch.to_str().unwrap(), "status>=500",
        "--since", "2026-12-12T00:00:00Z", "--until", "2026-12-12T23:59:59Z", "--stats",
    ]);
    assert!(s_ts.status.success());
    assert_eq!(String::from_utf8_lossy(&s_ts.stdout).lines().count(), 1);
    assert!(String::from_utf8_lossy(&s_ts.stdout).contains("502"));

    // 4. SQL dump table + rare customer ID.
    let s_sql = run_tipiti(&["search", arch.to_str().unwrap(), "sql:table=orders", "cust_vip_998877_9_333", "--stats"]);
    assert!(s_sql.status.success());
    assert!(String::from_utf8_lossy(&s_sql.stdout).contains("cust_vip_998877_9_333"));
    let sql_dec = parse_stat(&String::from_utf8_lossy(&s_sql.stderr), "decoded");
    assert!(sql_dec <= 2, "expected SQL dump pruning to <=2 blocks, got {sql_dec}");
    // 5. Log line lookup.
    let s_log = run_tipiti(&["search", arch.to_str().unwrap(), "level=error", "logneedle-9999", "--stats"]);
    assert!(s_log.status.success(), "log search failed: {}", String::from_utf8_lossy(&s_log.stderr));
    assert!(String::from_utf8_lossy(&s_log.stdout).contains("app.log:"), "stdout={:?} stderr={}", String::from_utf8_lossy(&s_log.stdout), String::from_utf8_lossy(&s_log.stderr));

    // 6. Fail-closed tamper check.
    let orig_idx = fs::read(&idx).unwrap();
    let mut bad_idx = orig_idx.clone();
    let last = bad_idx.len() - 1;
    bad_idx[last] ^= 0xFF;
    fs::write(&idx, &bad_idx).unwrap();
    let s_tamper = run_tipiti(&["search", arch.to_str().unwrap(), "OrderFailedEvent"]);
    assert!(!s_tamper.status.success(), "tampered index must fail closed");
    fs::write(&idx, &orig_idx).unwrap();

    // 7. Fail-closed drift check after rewriting archive without updating sidecar.
    let extra = data.join("extra.log");
    fs::write(&extra, "2026-12-28T00:00:00Z INFO drift-marker\n").unwrap();
    let c2 = run_tipiti(&["create", "--block-size", "1M", arch.to_str().unwrap(), data.to_str().unwrap()]);
    assert!(c2.status.success());
    let s_drift = run_tipiti(&["search", arch.to_str().unwrap(), "OrderFailedEvent"]);
    assert!(!s_drift.status.success(), "stale sidecar must fail closed on drift");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn encrypted_tpqe_sidecar_zero_leak_and_mismatch_fail_closed() {
    let dir = tmp_dir("tpqe");
    let secret = dir.join("secret.log");
    fs::write(
        &secret,
        "2026-12-28T11:00:00Z ERROR secret-token-alpha-9981 user=classified_alice status=500\n",
    ).unwrap();
    let key = dir.join("id.key");
    let kg = run_tipiti(&["keygen", "-o", key.to_str().unwrap()]);
    assert!(kg.status.success());
    let pub_out = run_tipiti(&["keygen", "--pub-from", key.to_str().unwrap()]);
    let pub_key = String::from_utf8(pub_out.stdout).unwrap().trim().to_string();

    let arch_pqc = dir.join("enc_pqc.tipiti");
    let idx_pqc = dir.join("enc_pqc.tipiti.idx");
    let c = run_tipiti(&["create", "--index", "--recipient", &pub_key, arch_pqc.to_str().unwrap(), secret.to_str().unwrap()]);
    assert!(c.status.success(), "pqc create --index failed: {}", String::from_utf8_lossy(&c.stderr));
    let raw_idx = fs::read(&idx_pqc).unwrap();
    for forbidden in ["secret.log", "secret-token-alpha-9981", "classified_alice", "level=error"] {
        assert!(
            !raw_idx.windows(forbidden.len()).any(|w| w == forbidden.as_bytes()),
            "plaintext leak '{forbidden}' found inside encrypted .tipiti.idx!"
        );
    }

    // Valid identity unlocks both archive and encrypted sidecar.
    let ok = run_tipiti(&["search", arch_pqc.to_str().unwrap(), "secret-token-alpha-9981", "--identity", key.to_str().unwrap()]);
    assert!(ok.status.success(), "pqc search failed: {}", String::from_utf8_lossy(&ok.stderr));
    assert!(String::from_utf8_lossy(&ok.stdout).contains("classified_alice"));

    // Wrong identity must fail closed.
    let wrong_key = dir.join("wrong.key");
    assert!(run_tipiti(&["keygen", "-o", wrong_key.to_str().unwrap()]).status.success());
    let bad = run_tipiti(&["search", arch_pqc.to_str().unwrap(), "secret-token-alpha-9981", "--identity", wrong_key.to_str().unwrap()]);
    assert!(!bad.status.success());

    // Swapping a plaintext sidecar next to an encrypted archive must fail closed.
    let arch_plain = dir.join("plain.tipiti");
    let idx_plain = dir.join("plain.tipiti.idx");
    assert!(run_tipiti(&["create", "--index", arch_plain.to_str().unwrap(), secret.to_str().unwrap()]).status.success());
    let swap = run_tipiti(&[
        "search", arch_pqc.to_str().unwrap(), "secret-token-alpha-9981",
        "--identity", key.to_str().unwrap(), "--index", idx_plain.to_str().unwrap(),
    ]);
    assert!(!swap.status.success(), "plaintext sidecar swap must fail closed");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn remote_http_range_search_prunes_bytes_transferred() {
    let dir = tmp_dir("http");
    let data = dir.join("corpus");
    fs::create_dir_all(&data).unwrap();
    generate_corpus(&data);
    let arch = dir.join("logs.tipiti");
    let idx = dir.join("logs.tipiti.idx");
    assert!(run_tipiti(&["create", "--index", "--block-size", "1M", arch.to_str().unwrap(), data.to_str().unwrap()]).status.success());
    let arch_len = fs::metadata(&arch).unwrap().len();
    let idx_len = fs::metadata(&idx).unwrap().len();

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let stop = Arc::new(AtomicBool::new(false));
    let served_arch_bytes = Arc::new(AtomicU64::new(0));
    let stop_srv = Arc::clone(&stop);
    let arch_bytes_srv = Arc::clone(&served_arch_bytes);
    let arch_srv = arch.clone();
    let idx_srv = idx.clone();

    let handle = thread::spawn(move || {
        while !stop_srv.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(2)));
                    let mut req = [0u8; 4096];
                    let n = stream.read(&mut req).unwrap_or(0);
                    if n == 0 { continue; }
                    let text = String::from_utf8_lossy(&req[..n]);
                    let first = text.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("GET");
                    let path = parts.next().unwrap_or("/");
                    let (fpath, is_arch) = match path {
                        "/logs.tipiti" => (&arch_srv, true),
                        "/logs.tipiti.idx" => (&idx_srv, false),
                        _ => {
                            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                            continue;
                        }
                    };
                    let mut f = File::open(fpath).unwrap();
                    let flen = f.metadata().unwrap().len();
                    let mut range_hdr = None;
                    for line in text.lines() {
                        if let Some((k, v)) = line.split_once(':')
                            && k.eq_ignore_ascii_case("range") { range_hdr = Some(v.trim().to_string()); }
                    }
                    if method == "HEAD" {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {flen}\r\nAccept-Ranges: bytes\r\nETag: \"t1\"\r\nConnection: close\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        let _ = stream.flush();
                        continue;
                    }
                    if let Some(rh) = range_hdr.and_then(|s| s.strip_prefix("bytes=").map(|x| x.to_string())) {
                        let (s_str, e_str) = rh.split_once('-').unwrap_or(("0", ""));
                        let (start, end) = if s_str.is_empty() {
                            let suf: u64 = e_str.parse().unwrap_or(0);
                            (flen.saturating_sub(suf), flen - 1)
                        } else {
                            let st: u64 = s_str.parse().unwrap_or(0);
                            let en: u64 = if e_str.is_empty() { flen - 1 } else { e_str.parse().unwrap_or(flen - 1) };
                            (st, en.min(flen - 1))
                        };
                        let take = (end - start + 1) as usize;
                        let mut buf = vec![0u8; take];
                        f.seek(SeekFrom::Start(start)).unwrap();
                        f.read_exact(&mut buf).unwrap();
                        if is_arch { arch_bytes_srv.fetch_add(take as u64, Ordering::Relaxed); }
                        let hdr = format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {take}\r\nContent-Range: bytes {start}-{end}/{flen}\r\nAccept-Ranges: bytes\r\nETag: \"t1\"\r\nConnection: close\r\n\r\n"
                        );
                        let _ = stream.write_all(hdr.as_bytes());
                        let _ = stream.write_all(&buf);
                        let _ = stream.flush();
                    } else {
                        let mut buf = Vec::new();
                        f.read_to_end(&mut buf).unwrap();
                        if is_arch { arch_bytes_srv.fetch_add(buf.len() as u64, Ordering::Relaxed); }
                        let hdr = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"t1\"\r\nConnection: close\r\n\r\n",
                            buf.len()
                        );
                        let _ = stream.write_all(hdr.as_bytes());
                        let _ = stream.write_all(&buf);
                        let _ = stream.flush();
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let url = format!("http://127.0.0.1:{port}/logs.tipiti");
    let out = run_tipiti(&["search", &url, "deadbeef-7777-4444-8888-needle000001", "--allow-insecure-http", "--stats"]);
    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();

    assert!(out.status.success(), "http search failed: {}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("OrderFailedEvent"));
    let fetched = served_arch_bytes.load(Ordering::Relaxed);
    let pct = (fetched + idx_len) as f64 / arch_len as f64 * 100.0;
    assert!(
        fetched < arch_len,
        "expected remote HTTP Range pruning (<100% of archive bytes), got fetched={fetched} idx={idx_len} arch={arch_len} ({pct:.1}%)"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn parallel_search_deterministic_order_and_memory_limit() {
    let dir = tmp_dir("par");
    let log = dir.join("multi.log");
    let mut text = String::new();
    for b in 0..8 {
        for i in 0..2000 {
            if i == 100 {
                text.push_str(&format!("2026-12-30T10:0{b}:00Z ERROR par-hit-{b} status=503\n"));
            } else {
                text.push_str(&format!("2026-12-30T10:0{b}:00Z INFO ok blk={b} row={i} pad={:032x}\n", b * 100_000 + i));
            }
        }
    }
    fs::write(&log, &text).unwrap();
    let arch = dir.join("multi.tipiti");
    let c = run_tipiti(&["create", "--index", "--block-size", "256K", arch.to_str().unwrap(), log.to_str().unwrap()]);
    assert!(c.status.success(), "create failed: {}", String::from_utf8_lossy(&c.stderr));

    let s1 = run_tipiti(&["search", arch.to_str().unwrap(), "--no-index", "--threads", "1", "--memory-limit", "2M", "par-hit-", "--stats"]);
    let s4 = run_tipiti(&["search", arch.to_str().unwrap(), "--no-index", "--threads", "4", "--memory-limit", "2M", "par-hit-", "--stats"]);
    assert!(s1.status.success(), "s1 failed: {}", String::from_utf8_lossy(&s1.stderr));
    assert!(s4.status.success(), "s4 failed: {}", String::from_utf8_lossy(&s4.stderr));
    assert_eq!(s1.stdout, s4.stdout, "parallel search output must match 1-thread order identically");
    let lines: Vec<_> = String::from_utf8_lossy(&s4.stdout).lines().map(str::to_string).collect();
    assert_eq!(lines.len(), 8);
    assert!(String::from_utf8_lossy(&s4.stderr).contains("threads=4"));
    let _ = fs::remove_dir_all(&dir);
}