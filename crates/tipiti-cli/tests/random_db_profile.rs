// Integration tests for Phase 2 random-db (64 KiB lossless) profile and SQLite 3 random reads.
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tipiti_core::vfs::{VfsOptions, VirtualFs};
use tipiti_core::{ALGO_LOSSY, ArchiveReader};

fn bin() -> &'static str { env!("CARGO_BIN_EXE_tipiti") }

fn tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_rdb_{tag}_{nanos}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn build_sqlite_db(path: &PathBuf, rows: usize) {
    let mut sql = String::from(
        "PRAGMA page_size = 4096;\nPRAGMA journal_mode = DELETE;\n\
         CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id TEXT, amount INTEGER, payload TEXT);\n\
         BEGIN;\n",
    );
    for i in 0..rows {
        let cid = format!("cust_{:06}", i % 5000);
        let amt = 100 + ((i * 37) % 9900);
        let pad = format!("{:032x}{:032x}", i.wrapping_mul(0x9E37_79B9_7F4A_7C15), i ^ 0xA5A5_5A5A);
        sql.push_str(&format!("INSERT INTO orders VALUES ({i}, '{cid}', {amt}, '{pad}');\n"));
    }
    sql.push_str("COMMIT;\nCREATE INDEX idx_cust ON orders(customer_id);\n");
    let sql_path = path.with_extension("sql");
    fs::write(&sql_path, sql).unwrap();
    match Command::new("sqlite3")
        .arg(path)
        .arg(format!(".read {}", sql_path.display()))
        .output()
    {
        Ok(out) => {
            assert!(out.status.success(), "sqlite3 failed: {}", String::from_utf8_lossy(&out.stderr));
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            // Pure-Rust 5 MiB SQLite-magic 4 KiB-paged fallback when sqlite3 CLI is absent (e.g. Windows CI).
            let pages = 1280usize;
            let mut buf = vec![0u8; pages * 4096];
            buf[0..16].copy_from_slice(b"SQLite format 3\0");
            buf[16..18].copy_from_slice(&4096u16.to_be_bytes());
            for p in 1..pages {
                let base = p * 4096;
                for i in 0..4096 {
                    buf[base + i] = ((i.wrapping_mul(37) + p * 13) & 0x7F) as u8;
                }
            }
            fs::write(path, buf).unwrap();
        }
        Err(e) => panic!("sqlite3 binary error: {e}"),
    }
    let _ = fs::remove_file(sql_path);
}

fn run_tipiti(args: &[&str]) -> std::process::Output {
    Command::new(bin()).args(args).output().unwrap()
}

fn measure_cold_reads(arch: &std::path::Path, db_path: &std::path::Path, offsets: &[u64]) -> (u64, usize) {
    let reader = ArchiveReader::open(arch).unwrap();
    let entry = &reader.entries[0];
    let mut orig = File::open(db_path).unwrap();
    let mut decoded_bytes = 0u64;
    let mut peak_cache = 0usize;
    let cache_cap = 2 * 1024 * 1024;
    let mut expected = vec![0u8; 4096];

    for &off in offsets {
        // Fresh VirtualFs per probe measures true cold random-read amplification.
        let vfs = VirtualFs::open_with_options(
            arch,
            VfsOptions { cache_bytes: cache_cap, buffer_bytes: Some(0), workers: 1, readahead: 0 },
        ).unwrap();
        let fid = vfs.lookup(1, "orders.sqlite").unwrap();
        let (data, _eof) = vfs.read_range(fid, off, 4096).unwrap();
        orig.seek(SeekFrom::Start(off)).unwrap();
        orig.read_exact(&mut expected).unwrap();
        assert_eq!(data.as_slice(), expected.as_slice(), "byte mismatch at offset {off}");
        let st = vfs.stats();
        peak_cache = peak_cache.max(st.peak_cache_bytes);
        // Count raw bytes of every block overlapping [off, off + 4096).
        let mut cur = 0u64;
        for bi in entry.first_block_idx..(entry.first_block_idx + entry.block_count) {
            let blen = reader.blocks[bi as usize].raw_len as u64;
            if cur + blen > off && cur < off + 4096 {
                decoded_bytes += blen;
            }
            cur += blen;
        }
        assert!(peak_cache <= cache_cap, "cache exceeded bound: {peak_cache} > {cache_cap}");
    }
    (decoded_bytes, peak_cache)
}

#[test]
fn random_db_profile_blocks_lossless_inspect_and_amplification() {
    let dir = tmp_dir("sqlite");
    let db = dir.join("orders.sqlite");
    build_sqlite_db(&db, 40_000);
    let db_len = fs::metadata(&db).unwrap().len();
    assert!(db_len > 4 * 1024 * 1024, "expected >4 MiB sqlite db, got {db_len}");

    // 1. Inspect detects SQLite 3 and recommends --profile random-db + immutable=1.
    let insp = run_tipiti(&["inspect", db.to_str().unwrap()]);
    assert!(insp.status.success(), "inspect failed: {}", String::from_utf8_lossy(&insp.stderr));
    let insp_out = String::from_utf8_lossy(&insp.stdout);
    assert!(insp_out.contains("sqlite3"), "missing sqlite3 label: {insp_out}");
    assert!(insp_out.contains("random-db"), "missing random-db hint: {insp_out}");
    assert!(insp_out.contains("immutable=1"), "missing immutable=1 hint: {insp_out}");

    // 2. Pack under random-db (with --lossy streaming to prove DB stays strictly lossless) vs balanced.
    let arch_rdb = dir.join("rdb.tipiti");
    let arch_bal = dir.join("bal.tipiti");
    let c1 = run_tipiti(&[
        "create", "--profile", "random-db", "--lossy", "streaming", "--no-dedup",
        arch_rdb.to_str().unwrap(), db.to_str().unwrap(),
    ]);
    assert!(c1.status.success(), "random-db create failed: {}", String::from_utf8_lossy(&c1.stderr));
    let c2 = run_tipiti(&["create", "--profile", "balanced", "--no-dedup", arch_bal.to_str().unwrap(), db.to_str().unwrap()]);
    assert!(c2.status.success(), "balanced create failed: {}", String::from_utf8_lossy(&c2.stderr));

    // 3. Assert every random-db block is <= 64 KiB and strictly lossless.
    let r_rdb = ArchiveReader::open(&arch_rdb).unwrap();
    assert!(r_rdb.blocks.len() > 30);
    for rec in &r_rdb.blocks {
        assert!(rec.raw_len <= 65_536, "block exceeded 64 KiB: {}", rec.raw_len);
        assert_ne!(rec.algo_id, ALGO_LOSSY, "SQLite DB must never use lossy compression");
    }

    // 4. Deterministic 200 random 4 KiB page reads across the DB.
    let page_count = (db_len / 4096) as u64;
    let mut seed = 0x1234_5678_9ABC_DEF0u64;
    let mut offsets = Vec::with_capacity(200);
    for _ in 0..200 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let pg = seed % page_count;
        offsets.push(pg * 4096);
    }
    let (dec_rdb, _peak_rdb) = measure_cold_reads(&arch_rdb, &db, &offsets);
    let (dec_bal, _peak_bal) = measure_cold_reads(&arch_bal, &db, &offsets);
    let ratio = dec_bal as f64 / dec_rdb as f64;
    assert!(
        ratio >= 16.0,
        "expected >=16x lower read amplification for random-db vs balanced, got {ratio:.1}x (rdb={dec_rdb} bal={dec_bal})"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn bench_phase2_sqlite_profiles() {
    let dir = PathBuf::from("/tmp/tipiti_bench_p2");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let db = dir.join("orders.sqlite");
    build_sqlite_db(&db, 250_000);
    let db_len = fs::metadata(&db).unwrap().len();
    println!("SQLITE_DB: {} B ({:.2} MiB), 250000 rows + idx_cust", db_len, db_len as f64 / 1_048_576.0);

    let page_count = db_len / 4096;
    let mut seed = 0xCAFE_BABE_1234_5678u64;
    let mut offsets = Vec::with_capacity(100);
    for _ in 0..100 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        offsets.push((seed % page_count) * 4096);
    }

    let mut rdb_arch = PathBuf::new();
    for prof in ["balanced", "fast", "random-db"] {
        let arch = dir.join(format!("orders_{prof}.tipiti"));
        let t0 = std::time::Instant::now();
        let c = run_tipiti(&["create", "--profile", prof, "--no-dedup", arch.to_str().unwrap(), db.to_str().unwrap()]);
        assert!(c.status.success(), "{prof} create failed: {}", String::from_utf8_lossy(&c.stderr));
        let enc_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let arch_len = fs::metadata(&arch).unwrap().len();
        let reader = ArchiveReader::open(&arch).unwrap();
        let blocks = reader.blocks.len();
        let t1 = std::time::Instant::now();
        let mut lat = Vec::with_capacity(offsets.len());
        let mut dec_total = 0u64;
        for &off in &offsets {
            let tp = std::time::Instant::now();
            let (d, _) = measure_cold_reads(&arch, &db, &[off]);
            lat.push(tp.elapsed().as_secs_f64() * 1000.0);
            dec_total += d;
        }
        let tot_ms = t1.elapsed().as_secs_f64() * 1000.0;
        lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p50 = lat[lat.len() / 2];
        let p95 = lat[(lat.len() * 95) / 100];
        let avg_dec = dec_total as f64 / offsets.len() as f64;
        println!(
            "PROFILE={prof}: arch={} B ({:.2}%), blocks={blocks}, enc_ms={enc_ms:.1}, avg_decoded_B={avg_dec:.0}, read_amp={:.1}x, total_100_ms={tot_ms:.1}, p50_ms={p50:.2}, p95_ms={p95:.2}",
            arch_len, arch_len as f64 / db_len as f64 * 100.0, avg_dec / 4096.0
        );
        if prof == "random-db" { rdb_arch = arch; }
    }

    let q = "SELECT count(*), sum(amount) FROM orders WHERE customer_id = 'cust_001234';";
    let t_dir = std::time::Instant::now();
    let direct = Command::new("sqlite3").args([db.to_str().unwrap(), q]).output().unwrap();
    let direct_ms = t_dir.elapsed().as_secs_f64() * 1000.0;
    println!("DIRECT_SQLITE3: ok={} out={:?} ms={direct_ms:.2}", direct.status.success(), String::from_utf8_lossy(&direct.stdout).trim());

    if std::env::var("TIPITI_SKIP_OS_MOUNT").as_deref() == Ok("1") {
        println!("MOUNT_SQLITE3: skipped (TIPITI_SKIP_OS_MOUNT=1)");
        let _ = fs::remove_dir_all(&dir);
        return;
    }

    let mnt = dir.join("mnt");
    fs::create_dir_all(&mnt).unwrap();
    let mut child = Command::new(bin())
        .args(["mount", rdb_arch.to_str().unwrap(), mnt.to_str().unwrap()])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut mounted = false;
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(100));
        if mnt.join("orders.sqlite").exists() { mounted = true; break; }
        if let Ok(Some(_)) = child.try_wait() { break; }
    }
    if mounted {
        let uri = format!("file:{}/orders.sqlite?mode=ro&immutable=1", mnt.display());
        let tm = std::time::Instant::now();
        let m_out = Command::new("sqlite3").args([&uri, q]).output().unwrap();
        let m_ms = tm.elapsed().as_secs_f64() * 1000.0;
        println!("MOUNT_SQLITE3: ok={} out={:?} ms={m_ms:.2} match={}", m_out.status.success(), String::from_utf8_lossy(&m_out.stdout).trim(), m_out.stdout == direct.stdout);
        let _ = Command::new("/sbin/umount").arg(&mnt).output();
        let _ = child.kill();
        let _ = child.wait();
    } else {
        let _ = child.kill();
        let out = child.wait_with_output().unwrap();
        println!("MOUNT_SQLITE3: skipped/restricted stderr={:?}", String::from_utf8_lossy(&out.stderr).trim());
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore]
fn bench_vfs_external_file() {
    let arch = PathBuf::from(std::env::var("TIPITI_VFS_ARCH").expect("TIPITI_VFS_ARCH required"));
    let raw = PathBuf::from(std::env::var("TIPITI_VFS_RAW").expect("TIPITI_VFS_RAW required"));
    let entry_name = std::env::var("TIPITI_VFS_ENTRY").expect("TIPITI_VFS_ENTRY required");
    let probes: usize = std::env::var("TIPITI_VFS_PROBES").ok().and_then(|s| s.parse().ok()).unwrap_or(100);
    let read_len: usize = std::env::var("TIPITI_VFS_READ_LEN").ok().and_then(|s| s.parse().ok()).unwrap_or(4096);
    let cache_bytes: usize = std::env::var("TIPITI_VFS_CACHE_BYTES").ok().and_then(|s| s.parse().ok()).unwrap_or(16 * 1024 * 1024);

    let reader = ArchiveReader::open(&arch).expect("open archive");
    let entry = reader
        .entries
        .iter()
        .find(|e| e.path == entry_name || e.path.ends_with(&format!("/{entry_name}")))
        .unwrap_or_else(|| panic!("entry {entry_name} not found in archive"));
    let raw_len = fs::metadata(&raw).expect("stat raw").len();
    let arch_len = fs::metadata(&arch).expect("stat arch").len();
    let eff_len = read_len.min(raw_len as usize);
    let max_off = raw_len.saturating_sub(eff_len as u64);

    let mut offsets = Vec::with_capacity(probes.max(2));
    offsets.push(0u64);
    if max_off > 0 { offsets.push(max_off); }
    let align = eff_len.max(1) as u64;
    let slots = (max_off / align).max(1);
    let mut seed = 0xCAFE_BABE_1234_5678u64;
    while offsets.len() < probes {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        offsets.push((seed % slots) * align);
    }

    let mut block_ends = Vec::with_capacity(entry.block_count as usize);
    let mut cur = 0u64;
    for bi in entry.first_block_idx..(entry.first_block_idx + entry.block_count) {
        let blen = reader.blocks[bi as usize].raw_len as u64;
        block_ends.push((cur, blen));
        cur += blen;
    }

    let mut orig = File::open(&raw).expect("open raw");
    let mut expected = vec![0u8; eff_len];
    let mut lat = Vec::with_capacity(offsets.len());
    let mut dec_total = 0u64;
    let t_all = std::time::Instant::now();
    for &off in &offsets {
        let tp = std::time::Instant::now();
        let vfs = VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes, buffer_bytes: Some(0), workers: 1, readahead: 0 },
        ).expect("open vfs");
        let fid = vfs.lookup(1, &entry.path).expect("lookup entry");
        let (data, _eof) = vfs.read_range(fid, off, eff_len as u32).expect("read range");
        lat.push(tp.elapsed().as_secs_f64() * 1000.0);

        orig.seek(SeekFrom::Start(off)).unwrap();
        orig.read_exact(&mut expected).unwrap();
        assert_eq!(data.as_slice(), expected.as_slice(), "parity mismatch at offset {off}");

        let end = off + eff_len as u64;
        let first = block_ends.partition_point(|&(start, blen)| start + blen <= off);
        for &(start, blen) in &block_ends[first..] {
            if start >= end { break; }
            dec_total += blen;
        }
    }
    let tot_ms = t_all.elapsed().as_secs_f64() * 1000.0;
    lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let p50 = lat[lat.len() / 2];
    let p95 = lat[(lat.len() * 95) / 100];
    let avg_dec = dec_total as f64 / offsets.len() as f64;
    println!(
        "VFS_BENCH: entry={} raw_B={raw_len} arch_B={arch_len} blocks={} probes={} read_len={eff_len} avg_decoded_B={avg_dec:.0} read_amp={:.1}x total_ms={tot_ms:.1} p50_ms={p50:.2} p95_ms={p95:.2} parity=OK",
        entry.path, entry.block_count, offsets.len(), avg_dec / eff_len as f64
    );
}

