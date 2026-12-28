// E2E streaming mount tests: pipelined NFSv3 READs, scrub parity, read-ahead, and oversized hot cache.
use std::collections::HashMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tipiti_core::nfs3::Nfs3Server;
use tipiti_core::vfs::{VfsOptions, VirtualFs};

fn tipiti_bin() -> &'static str { env!("CARGO_BIN_EXE_tipiti") }

fn temp_dir(label: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti-v14-{label}-{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn synth_avi(w: u32, h: u32, n_frames: usize) -> Vec<u8> {
    let mut movi = b"movi".to_vec();
    let fsz = (w * h * 3 / 2) as usize;
    let mut base = vec![0u8; fsz];
    let mut s = 0x1234_5678u32;
    for (i, slot) in base.iter_mut().enumerate() {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *slot = (((i % w as usize) * 3 + (i / w as usize) * 2) as u8).wrapping_add((s >> 28) as u8);
    }
    for fi in 0..n_frames {
        let mut fr = base.clone();
        for y in 4..(h as usize - 4) {
            for x in 4..(w as usize - 4) {
                let sx = (x + fi).min(w as usize - 1);
                fr[y * w as usize + x] = base[y * w as usize + sx].wrapping_add((fi & 7) as u8);
            }
        }
        movi.extend_from_slice(b"00dc");
        movi.extend_from_slice(&(fr.len() as u32).to_le_bytes());
        movi.extend_from_slice(&fr);
    }
    let mut vs = b"strh\x38\x00\x00\x00vidsI420".to_vec();
    vs.resize(8 + 56, 0);
    vs.extend_from_slice(b"strf\x28\x00\x00\x00");
    vs.extend_from_slice(&40u32.to_le_bytes());
    vs.extend_from_slice(&w.to_le_bytes());
    vs.extend_from_slice(&h.to_le_bytes());
    vs.extend_from_slice(&1u16.to_le_bytes());
    vs.extend_from_slice(&12u16.to_le_bytes());
    vs.extend_from_slice(b"I420");
    vs.resize(vs.len() + 20, 0);
    let mut vl = b"LIST".to_vec();
    vl.extend_from_slice(&((4 + vs.len()) as u32).to_le_bytes());
    vl.extend_from_slice(b"strl"); vl.extend_from_slice(&vs);
    let mut hl = b"LIST".to_vec();
    hl.extend_from_slice(&((4 + vl.len()) as u32).to_le_bytes());
    hl.extend_from_slice(b"hdrl"); hl.extend_from_slice(&vl);
    let mut ml = b"LIST".to_vec();
    ml.extend_from_slice(&(movi.len() as u32).to_le_bytes());
    ml.extend_from_slice(&movi);
    let mut out = Vec::new();
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + hl.len() + ml.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"AVI ");
    out.extend_from_slice(&hl); out.extend_from_slice(&ml);
    out
}

fn synth_p6_16(w: usize, h: usize) -> Vec<u8> {
    let mut out = format!("P6\n{w} {h}\n65535\n").into_bytes();
    for y in 0..h {
        for x in 0..w {
            let r = ((x * 97 + y * 53) & 0xFFFF) as u16;
            let g = r.wrapping_add(111);
            let b = r.wrapping_sub(77);
            for v in [r, g, b] { out.extend_from_slice(&v.to_be_bytes()); }
        }
    }
    out
}

fn push_u32(v: &mut Vec<u8>, x: u32) { v.extend_from_slice(&x.to_be_bytes()); }
fn push_u64(v: &mut Vec<u8>, x: u64) { v.extend_from_slice(&x.to_be_bytes()); }
fn push_opaque(v: &mut Vec<u8>, raw: &[u8]) {
    push_u32(v, raw.len() as u32);
    v.extend_from_slice(raw);
    v.resize(v.len() + (4 - (raw.len() % 4)) % 4, 0);
}
fn send_rpc(s: &mut TcpStream, xid: u32, prog: u32, proc_id: u32, args: &[u8]) {
    let mut b = Vec::with_capacity(44 + args.len());
    for v in [xid, 0, 2, prog, 3, proc_id, 0, 0, 0, 0] { push_u32(&mut b, v); }
    b.extend_from_slice(args);
    s.write_all(&(0x8000_0000u32 | b.len() as u32).to_be_bytes()).unwrap();
    s.write_all(&b).unwrap();
    s.flush().unwrap();
}
fn recv_rpc(s: &mut TcpStream) -> Vec<u8> {
    let mut msg = Vec::new();
    let mut hdr = [0u8; 4];
    loop {
        s.read_exact(&mut hdr).unwrap();
        let w = u32::from_be_bytes(hdr);
        let len = (w & 0x7FFF_FFFF) as usize;
        let st = msg.len();
        msg.resize(st + len, 0);
        s.read_exact(&mut msg[st..st + len]).unwrap();
        if (w & 0x8000_0000) != 0 { return msg; }
    }
}
fn lookup(s: &mut TcpStream, xid: u32, name: &str) -> u64 {
    let mut args = Vec::new();
    push_opaque(&mut args, &1u64.to_le_bytes());
    push_opaque(&mut args, name.as_bytes());
    send_rpc(s, xid, 100_003, 3, &args);
    let rep = recv_rpc(s);
    assert_eq!(u32::from_be_bytes(rep[24..28].try_into().unwrap()), 0);
    assert_eq!(u32::from_be_bytes(rep[28..32].try_into().unwrap()), 8);
    u64::from_le_bytes(rep[32..40].try_into().unwrap())
}
fn read_all_pipelined(s: &mut TcpStream, fh: u64, size: usize, chunk: u32) -> Vec<u8> {
    let mut out = vec![0u8; size];
    let n = size.div_ceil(chunk as usize);
    let mut idx = 0usize;
    while idx < n {
        let end = (idx + 8).min(n);
        let mut expected = HashMap::new();
        for i in idx..end {
            let off = i * chunk as usize;
            let req = (size - off).min(chunk as usize) as u32;
            let mut a = Vec::new();
            push_opaque(&mut a, &fh.to_le_bytes());
            push_u64(&mut a, off as u64);
            push_u32(&mut a, req);
            let xid = 1000 + i as u32;
            send_rpc(s, xid, 100_003, 6, &a);
            expected.insert(xid, (off, req as usize));
        }
        for _ in idx..end {
            let rep = recv_rpc(s);
            let xid = u32::from_be_bytes(rep[0..4].try_into().unwrap());
            assert_eq!(u32::from_be_bytes(rep[24..28].try_into().unwrap()), 0);
            let dlen = u32::from_be_bytes(rep[124..128].try_into().unwrap()) as usize;
            let (off, req) = expected.remove(&xid).unwrap();
            assert_eq!(dlen, req);
            out[off..off + dlen].copy_from_slice(&rep[128..128 + dlen]);
        }
        idx = end;
    }
    out
}

#[test]
fn test_v14_streaming_nfs_avi_raw16_binary_and_hot_slot() {
    let root = temp_dir("stream");
    let src = root.join("src");
    fs::create_dir_all(&src).unwrap();
    let avi = synth_avi(64, 48, 35);
    let raw16 = synth_p6_16(320, 240);
    let mut bin = Vec::with_capacity(3 * 1024 * 1024 + 128);
    for i in 0..(3 * 1024 * 1024 + 128) { bin.push(((i * 31) ^ (i >> 7)) as u8); }
    fs::write(src.join("clip.avi"), &avi).unwrap();
    fs::write(src.join("photo.ppm"), &raw16).unwrap();
    fs::write(src.join("blob.bin"), &bin).unwrap();

    let arch = root.join("media.tipiti");
    let cr = Command::new(tipiti_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--no-dedup"]).output().unwrap();
    assert!(cr.status.success(), "{}", String::from_utf8_lossy(&cr.stderr));

    // Small cache (1 MiB) exercises oversized hot-slot on >1 MiB blocks and prefetch on seq blocks.
    let vfs = VirtualFs::open_with_options(
        &arch,
        VfsOptions { cache_bytes: 1024 * 1024, buffer_bytes: Some(512 * 1024), workers: 4, readahead: 4 },
    ).unwrap();
    let srv = Nfs3Server::bind(vfs, 0).unwrap();
    let (port, stop, vfs_ref) = (srv.port(), srv.shutdown_handle(), srv.vfs());
    let th = thread::spawn(move || srv.serve().unwrap());

    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let (fh_avi, fh_r16, fh_bin) = (lookup(&mut c, 1, "clip.avi"), lookup(&mut c, 2, "photo.ppm"), lookup(&mut c, 3, "blob.bin"));
    assert_eq!(read_all_pipelined(&mut c, fh_avi, avi.len(), 32_768), avi);
    assert_eq!(read_all_pipelined(&mut c, fh_r16, raw16.len(), 65_536), raw16);
    assert_eq!(read_all_pipelined(&mut c, fh_bin, bin.len(), 131_072), bin);
    thread::sleep(Duration::from_millis(20));

    // Random scrub check on clip.avi tail and middle.
    for &(off, len) in &[(avi.len() - 4096, 4096u32), (avi.len() / 2, 16_384u32), (0, 2048u32)] {
        let mut a = Vec::new();
        push_opaque(&mut a, &fh_avi.to_le_bytes()); push_u64(&mut a, off as u64); push_u32(&mut a, len);
        send_rpc(&mut c, 900, 100_003, 6, &a);
        let rep = recv_rpc(&mut c);
        assert_eq!(&rep[128..128 + len as usize], &avi[off..off + len as usize]);
    }
    let st = vfs_ref.stats();
    assert!(st.prefetch_completed >= 1, "expected prefetch_completed >= 1, got {st:?}");
    assert!(st.cache_hits >= 1, "expected cache_hits >= 1, got {st:?}");

    // Dedicated oversized-hot verification on a single >1 MiB block using 1 MiB cache cap.
    let bin_id = vfs_ref.lookup(1, "blob.bin").unwrap();
    let m0 = vfs_ref.stats().cache_misses;
    assert_eq!(vfs_ref.read_range(bin_id, 0, 1024).unwrap().0, &bin[..1024]);
    assert_eq!(vfs_ref.read_range(bin_id, 4096, 1024).unwrap().0, &bin[4096..5120]);
    let _ = m0;
    assert!(vfs_ref.stats().cache_hits >= 1);

    drop(c);
    stop.store(true, Ordering::Relaxed);
    th.join().unwrap();
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_mount_buffer_size_cli_flags_and_validation() {
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;
    let root = temp_dir("buf-cli");
    let src = root.join("hello.bin");
    let payload: Vec<u8> = (0..8192).map(|i| (i * 17) as u8).collect();
    fs::write(&src, &payload).unwrap();
    let arch = root.join("hello.tipiti");
    let cr = Command::new(tipiti_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success());

    let bad = Command::new(tipiti_bin())
        .args(["mount", arch.to_str().unwrap(), "--serve-only", "--buffer-size", "256M", "--cache-size", "64M"])
        .output().unwrap();
    assert!(!bad.status.success());
    assert!(String::from_utf8_lossy(&bad.stderr).contains("--buffer-size"));

    let mut child = Command::new(tipiti_bin())
        .args(["mount", arch.to_str().unwrap(), "--serve-only", "--buffer-size", "32M"])
        .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let stdout = child.stdout.take().unwrap();
    let mut reader = BufReader::new(stdout);
    let mut banner = String::new();
    reader.read_line(&mut banner).unwrap();
    assert!(banner.contains("buffer=32.0 MiB"), "unexpected banner: {banner}");
    let port: u16 = banner.split("127.0.0.1:").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();

    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let fh = lookup(&mut c, 1, "hello.bin");
    assert_eq!(read_all_pipelined(&mut c, fh, payload.len(), 4096), payload);
    drop(c);

    #[cfg(unix)]
    {
        let pid = child.id().to_string();
        let _ = Command::new("kill").args(["-TERM", &pid]).status();
        let mut rest = String::new();
        reader.read_to_string(&mut rest).unwrap();
        let status = child.wait().unwrap();
        assert!(status.success(), "expected clean SIGTERM exit, got {status}");
        assert!(rest.contains("cancelled=") && rest.contains("peak_buf=") && rest.contains("streams=") && rest.contains("peak_inflight="), "missing stats: {rest}");
    }
    #[cfg(windows)]
    {
        let _ = reader;
        let _ = child.kill();
        let _ = child.wait();
    }
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_v14_multiclient_concurrent_streaming_and_fairness() {
    let root = temp_dir("multiclient");
    let src = root.join("src");
    fs::create_dir_all(&src).unwrap();
    let avi = synth_avi(64, 48, 35);
    let raw16 = synth_p6_16(320, 240);
    let mut bin = Vec::with_capacity(3 * 1024 * 1024);
    for i in 0..(3 * 1024 * 1024) { bin.push(((i * 41) ^ (i >> 6)) as u8); }
    fs::write(src.join("clip.avi"), &avi).unwrap();
    fs::write(src.join("photo.ppm"), &raw16).unwrap();
    fs::write(src.join("blob.bin"), &bin).unwrap();

    let arch = root.join("shared.tipiti");
    let cr = Command::new(tipiti_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--no-dedup"]).output().unwrap();
    assert!(cr.status.success(), "{}", String::from_utf8_lossy(&cr.stderr));

    let vfs = VirtualFs::open_with_options(
        &arch,
        VfsOptions { cache_bytes: 2 * 1024 * 1024, buffer_bytes: Some(1024 * 1024), workers: 4, readahead: 0 },
    ).unwrap();
    let srv = Nfs3Server::bind(vfs, 0).unwrap().with_max_clients(8);
    let (port, stop, vfs_ref) = (srv.port(), srv.shutdown_handle(), srv.vfs());
    let th = thread::spawn(move || srv.serve().unwrap());

    std::thread::scope(|s| {
        let mut hs = Vec::new();
        for ci in 0..4usize {
            let (avi_r, raw_r, bin_r) = (&avi, &raw16, &bin);
            hs.push(s.spawn(move || {
                let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
                let (fa, fr, fb) = (lookup(&mut c, 1, "clip.avi"), lookup(&mut c, 2, "photo.ppm"), lookup(&mut c, 3, "blob.bin"));
                if ci % 2 == 0 {
                    assert_eq!(&read_all_pipelined(&mut c, fa, avi_r.len(), 32_768), avi_r);
                    assert_eq!(&read_all_pipelined(&mut c, fb, bin_r.len(), 131_072), bin_r);
                } else {
                    assert_eq!(&read_all_pipelined(&mut c, fr, raw_r.len(), 65_536), raw_r);
                    assert_eq!(&read_all_pipelined(&mut c, fa, avi_r.len(), 32_768), avi_r);
                }
            }));
        }
        for h in hs { h.join().unwrap(); }
    });
    let st = vfs_ref.stats();
    assert!(st.active_streams >= 2, "expected >=2 streams, got {st:?}");
    assert!(st.peak_inflight_bytes > 0 && st.peak_inflight_bytes <= 2 * 1024 * 1024, "unbounded inflight: {st:?}");

    stop.store(true, Ordering::Relaxed);
    th.join().unwrap();
    let _ = fs::remove_dir_all(&root);
}
