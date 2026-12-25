// Pure-Rust loopback-only ONC-RPC / MOUNT v3 / NFSv3 read-only server (RFC 5531 / 1813).
use crate::nfs3_pool::{ReadJob, RpcPool, write_all_slices, write_rpc_record};
use crate::vfs::{ReadData, VfsAttr, VirtualFs};
use std::io::{self, Read};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const PROG_MOUNT: u32 = 100_005;
const PROG_NFS: u32 = 100_003;
const MAX_RPC_RECORD: usize = 2 * 1024 * 1024;
const MAX_READ_BYTES: u32 = 1_048_576;
const DEFAULT_MAX_CLIENTS: usize = 64;
const COOKIE_VERF: [u8; 8] = *b"TIPITIV1";
const ZEROS: [u8; 3] = [0; 3];

const NFS3_OK: u32 = 0;
const NFS3ERR_NOENT: u32 = 2;
const NFS3ERR_IO: u32 = 5;
const NFS3ERR_NOTDIR: u32 = 20;
const NFS3ERR_ROFS: u32 = 30;
const NFS3ERR_STALE: u32 = 70;

struct XdrDec<'a> { b: &'a [u8], p: usize }
impl<'a> XdrDec<'a> {
    fn u32(&mut self) -> Option<u32> {
        let s = self.b.get(self.p..self.p + 4)?;
        self.p += 4;
        Some(u32::from_be_bytes(s.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        let s = self.b.get(self.p..self.p + 8)?;
        self.p += 8;
        Some(u64::from_be_bytes(s.try_into().ok()?))
    }
    fn opaque(&mut self) -> Option<&'a [u8]> {
        let len = self.u32()? as usize;
        let pad = (4 - (len % 4)) % 4;
        let s = self.b.get(self.p..self.p.checked_add(len)?)?;
        let next = self.p.checked_add(len)?.checked_add(pad)?;
        if next > self.b.len() { return None; }
        self.p = next;
        Some(s)
    }
    fn skip_opaque_auth(&mut self) -> Option<()> { let _ = self.u32()?; let _ = self.opaque()?; Some(()) }
    fn fh_id(&mut self) -> Option<u64> {
        let raw = self.opaque()?;
        if raw.len() == 8 { Some(u64::from_le_bytes([raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7]])) } else { None }
    }
    fn str_utf8(&mut self) -> Option<&'a str> { std::str::from_utf8(self.opaque()?).ok() }
}

struct XdrEnc(Vec<u8>);
impl XdrEnc {
    fn new(cap: usize) -> Self { Self(Vec::with_capacity(cap)) }
    fn u32(&mut self, v: u32) { self.0.extend_from_slice(&v.to_be_bytes()); }
    fn u64(&mut self, v: u64) { self.0.extend_from_slice(&v.to_be_bytes()); }
    fn bytes(&mut self, raw: &[u8]) {
        self.u32(raw.len() as u32);
        self.0.extend_from_slice(raw);
        let pad = (4 - (raw.len() % 4)) % 4;
        self.0.resize(self.0.len() + pad, 0);
    }
    fn fh(&mut self, id: u64) { self.bytes(&id.to_le_bytes()); }
    fn fattr3(&mut self, a: VfsAttr, fsid: u64) {
        let (ftype, nlink) = if a.is_dir { (2u32, 2u32) } else { (1u32, 1u32) };
        let sec = if a.mtime_ns > 0 { (a.mtime_ns / 1_000_000_000) as u32 } else { 0 };
        let nsec = if a.mtime_ns > 0 { (a.mtime_ns % 1_000_000_000) as u32 } else { 0 };
        self.u32(ftype); self.u32(a.mode & 0o777); self.u32(nlink); self.u32(0); self.u32(0);
        self.u64(a.size); self.u64(a.size); self.u64(0); self.u64(fsid); self.u64(a.id);
        for _ in 0..3 { self.u32(sec); self.u32(nsec); }
    }
    fn post_op_attr(&mut self, attr: Option<VfsAttr>, fsid: u64) {
        if let Some(a) = attr { self.u32(1); self.fattr3(a, fsid); } else { self.u32(0); }
    }
    fn reply_header(&mut self, xid: u32, accept_stat: u32) {
        self.u32(xid); self.u32(1); self.u32(0); self.u32(0); self.u32(0); self.u32(accept_stat);
    }
}

fn read_exact_poll(stream: &mut TcpStream, buf: &mut [u8], shutdown: &AtomicBool, allow_eof: bool) -> io::Result<bool> {
    let mut off = 0usize;
    while off < buf.len() {
        match stream.read(&mut buf[off..]) {
            Ok(0) => return if allow_eof && off == 0 { Ok(false) } else { Err(io::Error::new(io::ErrorKind::UnexpectedEof, "eof")) },
            Ok(n) => off += n,
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                if shutdown.load(Ordering::Relaxed) && (allow_eof && off == 0 || !allow_eof) { return Ok(false); }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

fn read_rpc_record(stream: &mut TcpStream, shutdown: &AtomicBool) -> io::Result<Option<Vec<u8>>> {
    let mut msg = Vec::new();
    let mut hdr = [0u8; 4];
    loop {
        if !read_exact_poll(stream, &mut hdr, shutdown, msg.is_empty())? { return Ok(None); }
        let word = u32::from_be_bytes(hdr);
        let last = (word & 0x8000_0000) != 0;
        let len = (word & 0x7FFF_FFFF) as usize;
        if msg.len() + len > MAX_RPC_RECORD {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "RPC record exceeds 2 MiB"));
        }
        let start = msg.len();
        msg.resize(start + len, 0);
        if !read_exact_poll(stream, &mut msg[start..start + len], shutdown, false)? { return Ok(None); }
        if last { return Ok(Some(msg)); }
    }
}

fn write_read_reply_vectored(
    writer: &Mutex<TcpStream>, xid: u32, attr: Option<VfsAttr>, fsid: u64, data: &ReadData, eof: bool,
) -> io::Result<()> {
    let dlen = data.len();
    let pad = (4 - (dlen % 4)) % 4;
    let mut hdr = XdrEnc::new(160);
    hdr.u32(0); hdr.reply_header(xid, 0); hdr.u32(NFS3_OK); hdr.post_op_attr(attr, fsid);
    hdr.u32(dlen as u32); hdr.u32(u32::from(eof)); hdr.u32(dlen as u32);
    let body_len = (hdr.0.len() - 4) + dlen + pad;
    hdr.0[0..4].copy_from_slice(&(0x8000_0000u32 | (body_len as u32)).to_be_bytes());
    let mut s = writer.lock().unwrap_or_else(|e| e.into_inner());
    write_all_slices(&mut s, &mut [&hdr.0[..], data.as_slice(), &ZEROS[..pad]])?;
    std::io::Write::flush(&mut *s)
}

fn handle_read_job(job: &ReadJob, vfs: &VirtualFs, fsid: u64) {
    let attr = vfs.stat(job.id);
    let _ = match vfs.read_slices_for_client(job.client_id, job.id, job.off, job.cnt) {
        Ok((data, eof)) => write_read_reply_vectored(&job.writer, job.xid, attr, fsid, &data, eof),
        Err(_) => {
            let mut enc = XdrEnc::new(128);
            enc.reply_header(job.xid, 0); enc.u32(NFS3ERR_IO); enc.post_op_attr(attr, fsid);
            write_rpc_record(&job.writer, &enc.0)
        }
    };
}

fn handle_mount(proc_id: u32, dec: &mut XdrDec<'_>, enc: &mut XdrEnc) {
    match proc_id {
        0 | 3 | 4 => {}
        1 => { let _ = dec.str_utf8(); enc.u32(0); enc.fh(1); enc.u32(2); enc.u32(0); enc.u32(1); }
        5 => { enc.u32(1); enc.bytes(b"/"); enc.u32(0); enc.u32(0); }
        _ => { enc.0.truncate(20); enc.u32(3); }
    }
}

fn handle_nfs_meta(proc_id: u32, dec: &mut XdrDec<'_>, enc: &mut XdrEnc, vfs: &VirtualFs, fsid: u64) {
    match proc_id {
        0 => {}
        1 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); return; };
            match vfs.stat(id) { Some(a) => { enc.u32(NFS3_OK); enc.fattr3(a, fsid); } None => enc.u32(NFS3ERR_STALE) }
        }
        3 => {
            let (Some(dir_id), Some(name)) = (dec.fh_id(), dec.str_utf8()) else {
                enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); return;
            };
            let dir_attr = vfs.stat(dir_id);
            match dir_attr {
                Some(da) if !da.is_dir => { enc.u32(NFS3ERR_NOTDIR); enc.post_op_attr(dir_attr, fsid); }
                None => { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); }
                Some(_) => match vfs.lookup(dir_id, name) {
                    Some(cid) => { enc.u32(NFS3_OK); enc.fh(cid); enc.post_op_attr(vfs.stat(cid), fsid); enc.post_op_attr(dir_attr, fsid); }
                    None => { enc.u32(NFS3ERR_NOENT); enc.post_op_attr(dir_attr, fsid); }
                },
            }
        }
        4 => {
            let (Some(id), Some(mask)) = (dec.fh_id(), dec.u32()) else {
                enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); return;
            };
            let attr = vfs.stat(id);
            if attr.is_some() { enc.u32(NFS3_OK); enc.post_op_attr(attr, fsid); enc.u32(mask & 0x23); }
            else { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); }
        }
        16 | 17 => handle_readdir(proc_id == 17, dec, enc, vfs, fsid),
        18 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); return; };
            enc.u32(NFS3_OK); enc.post_op_attr(vfs.stat(id), fsid);
            enc.u64(vfs.total_raw_bytes()); enc.u64(0); enc.u64(0);
            enc.u64(vfs.node_count()); enc.u64(0); enc.u64(0); enc.u32(60);
        }
        19 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); return; };
            enc.u32(NFS3_OK); enc.post_op_attr(vfs.stat(id), fsid);
            enc.u32(MAX_READ_BYTES); enc.u32(MAX_READ_BYTES); enc.u32(4096);
            enc.u32(65_536); enc.u32(65_536); enc.u32(4096); enc.u32(65_536);
            enc.u64(u64::MAX); enc.u32(1); enc.u32(0); enc.u32(0x0008);
        }
        20 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); return; };
            enc.u32(NFS3_OK); enc.post_op_attr(vfs.stat(id), fsid);
            enc.u32(1); enc.u32(255); enc.u32(1); enc.u32(1); enc.u32(0); enc.u32(1);
        }
        2 | 7..=15 => { enc.u32(NFS3ERR_ROFS); enc.u32(0); enc.u32(0); }
        _ => { enc.0.truncate(20); enc.u32(3); }
    }
}

fn handle_readdir(plus: bool, dec: &mut XdrDec<'_>, enc: &mut XdrEnc, vfs: &VirtualFs, fsid: u64) {
    let (Some(dir_id), Some(req_cookie), Some(_verf)) = (dec.fh_id(), dec.u64(), dec.u64()) else {
        enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid); return;
    };
    let budget = (if plus { let _ = dec.u32(); dec.u32() } else { dec.u32() }).unwrap_or(32_768) as usize;
    let dir_attr = vfs.stat(dir_id);
    let Some(children) = vfs.readdir(dir_id) else {
        enc.u32(NFS3ERR_NOTDIR); enc.post_op_attr(dir_attr, fsid); return;
    };
    let parent_id = vfs.parent(dir_id).unwrap_or(dir_id);
    let mut items = Vec::with_capacity(children.len() + 2);
    items.push((dir_id, ".", 1u64));
    items.push((parent_id, "..", 2u64));
    for (i, (cid, name)) in children.iter().enumerate() { items.push((*cid, name.as_str(), 3 + i as u64)); }

    enc.u32(NFS3_OK);
    enc.post_op_attr(dir_attr, fsid);
    enc.0.extend_from_slice(&COOKIE_VERF);
    let start_bytes = enc.0.len();
    let mut eof = true;
    for (eid, ename, cookie) in items {
        if cookie <= req_cookie { continue; }
        let est = 24 + ename.len() + if plus { 104 } else { 0 };
        if enc.0.len() > start_bytes && (enc.0.len() - start_bytes + est + 16) > budget { eof = false; break; }
        enc.u32(1); enc.u64(eid); enc.bytes(ename.as_bytes()); enc.u64(cookie);
        if plus { enc.post_op_attr(vfs.stat(eid), fsid); enc.u32(1); enc.fh(eid); }
    }
    enc.u32(0);
    enc.u32(u32::from(eof));
}

fn serve_client(client_id: u64, mut reader: TcpStream, vfs: Arc<VirtualFs>, pool: Arc<RpcPool>, shutdown: Arc<AtomicBool>, fsid: u64) {
    let _ = reader.set_nodelay(true);
    let _ = reader.set_read_timeout(Some(Duration::from_millis(100)));
    let Ok(w_stream) = reader.try_clone() else { return };
    let _ = w_stream.set_write_timeout(Some(Duration::from_secs(10)));
    let writer = Arc::new(Mutex::new(w_stream));
    while let Ok(Some(msg)) = read_rpc_record(&mut reader, &shutdown) {
        let mut dec = XdrDec { b: &msg, p: 0 };
        let (Some(xid), Some(mtype), Some(rpc_ver), Some(prog), Some(vers), Some(proc_id)) = (
            dec.u32(), dec.u32(), dec.u32(), dec.u32(), dec.u32(), dec.u32(),
        ) else { break };
        if mtype != 0 || rpc_ver != 2 || dec.skip_opaque_auth().is_none() || dec.skip_opaque_auth().is_none() { break; }
        if prog == PROG_NFS && vers == 3 && proc_id == 6 {
            if let (Some(id), Some(off), Some(cnt)) = (dec.fh_id(), dec.u64(), dec.u32()) {
                let job = ReadJob { client_id, xid, id, off, cnt: cnt.min(MAX_READ_BYTES), writer: Arc::clone(&writer) };
                if !pool.submit(job) { break; }
                continue;
            }
            let mut enc = XdrEnc::new(64);
            enc.reply_header(xid, 0); enc.u32(NFS3ERR_STALE); enc.post_op_attr(None, fsid);
            if write_rpc_record(&writer, &enc.0).is_err() { break; }
            continue;
        }
        let mut enc = XdrEnc::new(4096);
        enc.reply_header(xid, 0);
        match (prog, vers) {
            (PROG_MOUNT, 3) => handle_mount(proc_id, &mut dec, &mut enc),
            (PROG_NFS, 3) => handle_nfs_meta(proc_id, &mut dec, &mut enc, &vfs, fsid),
            (PROG_MOUNT, _) | (PROG_NFS, _) => { enc.0.truncate(20); enc.u32(2); enc.u32(3); enc.u32(3); }
            _ => { enc.0.truncate(20); enc.u32(1); }
        }
        if write_rpc_record(&writer, &enc.0).is_err() { break; }
    }
    pool.drop_client(client_id);
}

pub struct Nfs3Server {
    listener: TcpListener,
    port: u16,
    vfs: Arc<VirtualFs>,
    shutdown: Arc<AtomicBool>,
    max_clients: usize,
}

impl Nfs3Server {
    pub fn bind(vfs: VirtualFs, port: u16) -> Result<Self, String> { Self::bind_arc(Arc::new(vfs), port) }

    /// Binds strictly to 127.0.0.1:<port> sharing an `Arc<VirtualFs>` with the caller.
    pub fn bind_arc(vfs: Arc<VirtualFs>, port: u16) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port)).map_err(|e| format!("bind 127.0.0.1:{port}: {e}"))?;
        let actual_port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Self { listener, port: actual_port, vfs, shutdown: Arc::new(AtomicBool::new(false)), max_clients: DEFAULT_MAX_CLIENTS })
    }

    pub fn with_max_clients(mut self, max_clients: usize) -> Self {
        self.max_clients = max_clients.clamp(1, 512);
        self
    }

    pub fn port(&self) -> u16 { self.port }
    pub fn vfs(&self) -> Arc<VirtualFs> { Arc::clone(&self.vfs) }
    pub fn shutdown_handle(&self) -> Arc<AtomicBool> { Arc::clone(&self.shutdown) }

    pub fn serve(self) -> Result<(), String> {
        let fsid = u64::from(self.port).max(1);
        let pool_workers = (self.vfs.workers() * 2).clamp(4, 16);
        let (pool, pool_handles) = RpcPool::start(Arc::clone(&self.vfs), pool_workers, fsid, handle_read_job);
        let mut client_handles: Vec<thread::JoinHandle<()>> = Vec::new();
        let mut next_client_id = 1u64;
        while !self.shutdown.load(Ordering::Relaxed) {
            client_handles.retain(|h| !h.is_finished());
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if client_handles.len() >= self.max_clients {
                        drop(stream);
                        continue;
                    }
                    let cid = next_client_id;
                    next_client_id += 1;
                    let _ = stream.set_nonblocking(false);
                    let (v, p, sd) = (Arc::clone(&self.vfs), Arc::clone(&pool), Arc::clone(&self.shutdown));
                    client_handles.push(thread::spawn(move || serve_client(cid, stream, v, p, sd, fsid)));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(20)),
                Err(e) => { pool.shutdown(); return Err(format!("accept: {e}")); }
            }
        }
        pool.shutdown();
        for h in pool_handles { let _ = h.join(); }
        for h in client_handles { let _ = h.join(); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checksum::xxh64;
    use crate::format::{ArchiveWriter, encode_block_framed};
    use crate::router::ContentKind;
    use std::collections::HashMap;
    use std::io::Write;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn send_rpc(stream: &mut TcpStream, xid: u32, prog: u32, proc_id: u32, args: &[u8]) {
        let mut req = XdrEnc::new(128 + args.len());
        req.u32(xid); req.u32(0); req.u32(2); req.u32(prog); req.u32(3); req.u32(proc_id);
        req.u32(0); req.u32(0); req.u32(0); req.u32(0);
        req.0.extend_from_slice(args);
        let mark = (0x8000_0000u32 | (req.0.len() as u32)).to_be_bytes();
        stream.write_all(&mark).unwrap();
        stream.write_all(&req.0).unwrap();
        stream.flush().unwrap();
    }

    fn rpc_call(stream: &mut TcpStream, xid: u32, prog: u32, proc_id: u32, args: &[u8]) -> Vec<u8> {
        send_rpc(stream, xid, prog, proc_id, args);
        read_rpc_record(stream, &AtomicBool::new(false)).unwrap().unwrap()
    }

    #[test]
    fn test_nfs3_mount_lookup_read_and_rofs() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-nfs-test-{ns}.tipiti"));
        let data: Vec<u8> = (0..150_000).map(|i| (i * 17) as u8).collect();
        let mut w = ArchiveWriter::create(&arch).unwrap();
        let p = w.begin_entry("sample.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::Binary, &data, 3).unwrap()).unwrap();
        w.finish_entry(p, data.len() as u64, xxh64(&data, 0), 0, 1);
        w.finish().unwrap();

        let vfs = VirtualFs::open(&arch, 4 * 1024 * 1024).unwrap();
        let _ = std::fs::remove_file(&arch);
        let srv = Nfs3Server::bind(vfs, 0).unwrap();
        let (port, stop) = (srv.port(), srv.shutdown_handle());
        let h = thread::spawn(move || srv.serve().unwrap());

        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut a = XdrEnc::new(16); a.bytes(b"/");
        let rep = rpc_call(&mut c, 1, PROG_MOUNT, 1, &a.0);
        let mut d = XdrDec { b: &rep, p: 24 };
        assert_eq!(d.u32(), Some(0));
        let root_fh = d.fh_id().unwrap();
        let mut la = XdrEnc::new(32); la.fh(root_fh); la.bytes(b"sample.bin");
        let lrep = rpc_call(&mut c, 2, PROG_NFS, 3, &la.0);
        let file_fh = XdrDec { b: &lrep, p: 28 }.fh_id().unwrap();

        let mut ra = XdrEnc::new(32); ra.fh(file_fh); ra.u64(1000); ra.u32(4096);
        let rrep = rpc_call(&mut c, 3, PROG_NFS, 6, &ra.0);
        let mut rd = XdrDec { b: &rrep, p: 24 };
        assert_eq!(rd.u32(), Some(NFS3_OK));
        assert_eq!(rd.u32(), Some(1)); rd.p += 84;
        assert_eq!(rd.u32(), Some(4096)); assert_eq!(rd.u32(), Some(0));
        assert_eq!(rd.opaque().unwrap(), &data[1000..5096]);

        let mut wa = XdrEnc::new(32); wa.fh(file_fh); wa.u64(0); wa.u32(4); wa.u32(0); wa.bytes(b"nope");
        let wrep = rpc_call(&mut c, 4, PROG_NFS, 7, &wa.0);
        assert_eq!(u32::from_be_bytes(wrep[24..28].try_into().unwrap()), NFS3ERR_ROFS);
        drop(c); stop.store(true, Ordering::Relaxed); h.join().unwrap();
    }

    #[test]
    fn test_nfs3_pipelined_concurrent_reads() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-nfs-pipe-{ns}.tipiti"));
        let mut w = ArchiveWriter::create(&arch).unwrap();
        let data: Vec<u8> = (0..(512 * 1024)).map(|i| ((i * 29) ^ (i >> 3)) as u8).collect();
        let p = w.begin_entry("pipe.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        for ch in data.chunks(128 * 1024) {
            w.write_encoded_block(encode_block_framed(ContentKind::Binary, ch, 3).unwrap()).unwrap();
        }
        w.finish_entry(p, data.len() as u64, xxh64(&data, 0), 0, 1);
        w.finish().unwrap();

        let vfs = VirtualFs::open(&arch, 4 * 1024 * 1024).unwrap();
        let _ = std::fs::remove_file(&arch);
        let srv = Nfs3Server::bind(vfs, 0).unwrap();
        let (port, stop) = (srv.port(), srv.shutdown_handle());
        let h = thread::spawn(move || srv.serve().unwrap());

        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut la = XdrEnc::new(32); la.fh(1); la.bytes(b"pipe.bin");
        let file_fh = XdrDec { b: &rpc_call(&mut c, 10, PROG_NFS, 3, &la.0), p: 28 }.fh_id().unwrap();
        for i in 0..8u32 {
            let mut ra = XdrEnc::new(32);
            ra.fh(file_fh); ra.u64(u64::from(i) * 65_536); ra.u32(65_536);
            send_rpc(&mut c, 100 + i, PROG_NFS, 6, &ra.0);
        }
        let mut replies = HashMap::new();
        for _ in 0..8 {
            let rep = read_rpc_record(&mut c, &AtomicBool::new(false)).unwrap().unwrap();
            let mut d = XdrDec { b: &rep, p: 0 };
            let xid = d.u32().unwrap();
            d.p = 24;
            assert_eq!(d.u32(), Some(NFS3_OK));
            assert_eq!(d.u32(), Some(1)); d.p += 84;
            assert_eq!(d.u32(), Some(65_536));
            let _eof = d.u32().unwrap();
            replies.insert(xid, d.opaque().unwrap().to_vec());
        }
        for i in 0..8u32 {
            let off = (i as usize) * 65_536;
            assert_eq!(replies.get(&(100 + i)).unwrap(), &data[off..off + 65_536]);
        }
        drop(c); stop.store(true, Ordering::Relaxed); h.join().unwrap();
    }

    #[test]
    fn test_nfs3_multiclient_fair_pool_and_disconnect() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-nfs-mc-{ns}.tipiti"));
        let mut w = ArchiveWriter::create(&arch).unwrap();
        let data: Vec<u8> = (0..(512 * 1024)).map(|i| ((i * 37) ^ (i >> 2)) as u8).collect();
        let p = w.begin_entry("multi.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        for ch in data.chunks(128 * 1024) {
            w.write_encoded_block(encode_block_framed(ContentKind::Binary, ch, 3).unwrap()).unwrap();
        }
        w.finish_entry(p, data.len() as u64, xxh64(&data, 0), 0, 1);
        w.finish().unwrap();

        let vfs = VirtualFs::open(&arch, 4 * 1024 * 1024).unwrap();
        let _ = std::fs::remove_file(&arch);
        let srv = Nfs3Server::bind(vfs, 0).unwrap().with_max_clients(8);
        let (port, stop) = (srv.port(), srv.shutdown_handle());
        let h = thread::spawn(move || srv.serve().unwrap());

        std::thread::scope(|s| {
            let mut hs = Vec::new();
            for ci in 0..4usize {
                let dref = &data;
                hs.push(s.spawn(move || {
                    let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
                    let mut la = XdrEnc::new(32); la.fh(1); la.bytes(b"multi.bin");
                    let fh = XdrDec { b: &rpc_call(&mut c, 1, PROG_NFS, 3, &la.0), p: 28 }.fh_id().unwrap();
                    for i in 0..8u32 {
                        let mut ra = XdrEnc::new(32);
                        ra.fh(fh); ra.u64(u64::from(i) * 65_536); ra.u32(65_536);
                        send_rpc(&mut c, 200 + i, PROG_NFS, 6, &ra.0);
                    }
                    if ci == 0 { drop(c); return; }
                    let mut out = HashMap::new();
                    for _ in 0..8 {
                        let rep = read_rpc_record(&mut c, &AtomicBool::new(false)).unwrap().unwrap();
                        let xid = u32::from_be_bytes(rep[0..4].try_into().unwrap());
                        let dlen = u32::from_be_bytes(rep[124..128].try_into().unwrap()) as usize;
                        out.insert(xid, rep[128..128 + dlen].to_vec());
                    }
                    for i in 0..8u32 {
                        let off = (i as usize) * 65_536;
                        assert_eq!(out.get(&(200 + i)).unwrap(), &dref[off..off + 65_536]);
                    }
                }));
            }
            for ch in hs { ch.join().unwrap(); }
        });
        stop.store(true, Ordering::Relaxed);
        h.join().unwrap();
    }
}
