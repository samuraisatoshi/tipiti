// Pure-Rust loopback-only ONC-RPC / MOUNT v3 / NFSv3 read-only server (RFC 5531 / 1813).
use crate::vfs::{VfsAttr, VirtualFs};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const PROG_MOUNT: u32 = 100_005;
const PROG_NFS: u32 = 100_003;
const MAX_RPC_RECORD: usize = 2 * 1024 * 1024;
const MAX_READ_BYTES: u32 = 1_048_576;
const COOKIE_VERF: [u8; 8] = *b"TIPITIV1";

const NFS3_OK: u32 = 0;
const NFS3ERR_NOENT: u32 = 2;
const NFS3ERR_IO: u32 = 5;
const NFS3ERR_NOTDIR: u32 = 20;
const NFS3ERR_ROFS: u32 = 30;
const NFS3ERR_STALE: u32 = 70;

struct XdrDec<'a> {
    b: &'a [u8],
    p: usize,
}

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
        if next > self.b.len() {
            return None;
        }
        self.p = next;
        Some(s)
    }
    fn skip_opaque_auth(&mut self) -> Option<()> {
        let _flavor = self.u32()?;
        let _body = self.opaque()?;
        Some(())
    }
    fn fh_id(&mut self) -> Option<u64> {
        let raw = self.opaque()?;
        if raw.len() != 8 {
            return None;
        }
        Some(u64::from_le_bytes(raw.try_into().ok()?))
    }
    fn str_utf8(&mut self) -> Option<&'a str> {
        std::str::from_utf8(self.opaque()?).ok()
    }
}

struct XdrEnc(Vec<u8>);

impl XdrEnc {
    fn new(cap: usize) -> Self {
        Self(Vec::with_capacity(cap))
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_be_bytes());
    }
    fn bytes(&mut self, raw: &[u8]) {
        self.u32(raw.len() as u32);
        self.0.extend_from_slice(raw);
        let pad = (4 - (raw.len() % 4)) % 4;
        self.0.resize(self.0.len() + pad, 0);
    }
    fn fh(&mut self, id: u64) {
        self.bytes(&id.to_le_bytes());
    }
    fn fattr3(&mut self, a: VfsAttr) {
        let (ftype, nlink) = if a.is_dir { (2u32, 2u32) } else { (1u32, 1u32) };
        let sec = if a.mtime_ns > 0 { (a.mtime_ns / 1_000_000_000) as u32 } else { 0 };
        let nsec = if a.mtime_ns > 0 { (a.mtime_ns % 1_000_000_000) as u32 } else { 0 };
        self.u32(ftype);
        self.u32(a.mode & 0o777);
        self.u32(nlink);
        self.u32(0);
        self.u32(0);
        self.u64(a.size);
        self.u64(a.size);
        self.u64(0);
        self.u64(1);
        self.u64(a.id);
        for _ in 0..3 {
            self.u32(sec);
            self.u32(nsec);
        }
    }
    fn post_op_attr(&mut self, attr: Option<VfsAttr>) {
        if let Some(a) = attr {
            self.u32(1);
            self.fattr3(a);
        } else {
            self.u32(0);
        }
    }
    fn reply_header(&mut self, xid: u32, accept_stat: u32) {
        self.u32(xid);
        self.u32(1);
        self.u32(0);
        self.u32(0);
        self.u32(0);
        self.u32(accept_stat);
    }
}

fn read_rpc_record(stream: &mut TcpStream) -> io::Result<Option<Vec<u8>>> {
    let mut msg = Vec::new();
    let mut hdr = [0u8; 4];
    loop {
        match stream.read_exact(&mut hdr) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof && msg.is_empty() => return Ok(None),
            Err(e) => return Err(e),
        }
        let word = u32::from_be_bytes(hdr);
        let last = (word & 0x8000_0000) != 0;
        let len = (word & 0x7FFF_FFFF) as usize;
        if msg.len() + len > MAX_RPC_RECORD {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "RPC record exceeds 2 MiB"));
        }
        let start = msg.len();
        msg.resize(start + len, 0);
        stream.read_exact(&mut msg[start..start + len])?;
        if last {
            return Ok(Some(msg));
        }
    }
}

fn write_rpc_record(stream: &mut TcpStream, body: &[u8]) -> io::Result<()> {
    let mark = 0x8000_0000u32 | (body.len() as u32);
    stream.write_all(&mark.to_be_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn handle_mount(proc_id: u32, dec: &mut XdrDec<'_>, enc: &mut XdrEnc) {
    match proc_id {
        0 | 3 | 4 => {}
        1 => {
            let _path = dec.str_utf8();
            enc.u32(0);
            enc.fh(1);
            enc.u32(2);
            enc.u32(0);
            enc.u32(1);
        }
        5 => {
            enc.u32(1);
            enc.bytes(b"/");
            enc.u32(0);
            enc.u32(0);
        }
        _ => {
            enc.0.truncate(20);
            enc.u32(3);
        }
    }
}

fn handle_nfs(proc_id: u32, dec: &mut XdrDec<'_>, enc: &mut XdrEnc, vfs_mu: &Arc<Mutex<VirtualFs>>) {
    match proc_id {
        0 => {}
        1 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); return; };
            let attr = vfs_mu.lock().unwrap().stat(id);
            match attr {
                Some(a) => { enc.u32(NFS3_OK); enc.fattr3(a); }
                None => enc.u32(NFS3ERR_STALE),
            }
        }
        3 => {
            let (Some(dir_id), Some(name)) = (dec.fh_id(), dec.str_utf8()) else {
                enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); return;
            };
            let vfs = vfs_mu.lock().unwrap();
            let dir_attr = vfs.stat(dir_id);
            match dir_attr {
                Some(da) if !da.is_dir => { enc.u32(NFS3ERR_NOTDIR); enc.post_op_attr(dir_attr); }
                None => { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); }
                Some(_) => match vfs.lookup(dir_id, name) {
                    Some(cid) => {
                        enc.u32(NFS3_OK);
                        enc.fh(cid);
                        enc.post_op_attr(vfs.stat(cid));
                        enc.post_op_attr(dir_attr);
                    }
                    None => { enc.u32(NFS3ERR_NOENT); enc.post_op_attr(dir_attr); }
                },
            }
        }
        4 => {
            let (Some(id), Some(mask)) = (dec.fh_id(), dec.u32()) else {
                enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); return;
            };
            let attr = vfs_mu.lock().unwrap().stat(id);
            match attr {
                Some(_) => { enc.u32(NFS3_OK); enc.post_op_attr(attr); enc.u32(mask & 0x23); }
                None => { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); }
            }
        }
        6 => {
            let (Some(id), Some(off), Some(cnt)) = (dec.fh_id(), dec.u64(), dec.u32()) else {
                enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); return;
            };
            let clamped = cnt.min(MAX_READ_BYTES);
            let mut vfs = vfs_mu.lock().unwrap();
            let attr = vfs.stat(id);
            match vfs.read_range(id, off, clamped) {
                Ok((data, eof)) => {
                    enc.u32(NFS3_OK);
                    enc.post_op_attr(attr);
                    enc.u32(data.len() as u32);
                    enc.u32(if eof { 1 } else { 0 });
                    enc.bytes(&data);
                }
                Err(_) => { enc.u32(NFS3ERR_IO); enc.post_op_attr(attr); }
            }
        }
        16 | 17 => handle_readdir(proc_id == 17, dec, enc, vfs_mu),
        18 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); return; };
            let vfs = vfs_mu.lock().unwrap();
            let attr = vfs.stat(id);
            enc.u32(NFS3_OK);
            enc.post_op_attr(attr);
            enc.u64(vfs.total_raw_bytes());
            enc.u64(0);
            enc.u64(0);
            enc.u64(vfs.node_count());
            enc.u64(0);
            enc.u64(0);
            enc.u32(60);
        }
        19 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); return; };
            let attr = vfs_mu.lock().unwrap().stat(id);
            enc.u32(NFS3_OK);
            enc.post_op_attr(attr);
            enc.u32(MAX_READ_BYTES);
            enc.u32(MAX_READ_BYTES);
            enc.u32(4096);
            enc.u32(0);
            enc.u32(0);
            enc.u32(4096);
            enc.u32(65_536);
            enc.u64(u64::MAX);
            enc.u32(1);
            enc.u32(0);
            enc.u32(0x0008);
        }
        20 => {
            let Some(id) = dec.fh_id() else { enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); return; };
            let attr = vfs_mu.lock().unwrap().stat(id);
            enc.u32(NFS3_OK);
            enc.post_op_attr(attr);
            enc.u32(1);
            enc.u32(255);
            enc.u32(1);
            enc.u32(1);
            enc.u32(0);
            enc.u32(1);
        }
        2 | 7..=15 => {
            enc.u32(NFS3ERR_ROFS);
            enc.u32(0);
            enc.u32(0);
        }
        _ => {
            enc.0.truncate(20);
            enc.u32(3);
        }
    }
}

fn handle_readdir(plus: bool, dec: &mut XdrDec<'_>, enc: &mut XdrEnc, vfs_mu: &Arc<Mutex<VirtualFs>>) {
    let (Some(dir_id), Some(req_cookie), Some(_verf)) = (dec.fh_id(), dec.u64(), dec.u64()) else {
        enc.u32(NFS3ERR_STALE); enc.post_op_attr(None); return;
    };
    let budget = if plus {
        let _dircnt = dec.u32().unwrap_or(4096);
        dec.u32().unwrap_or(32_768)
    } else {
        dec.u32().unwrap_or(32_768)
    } as usize;

    let vfs = vfs_mu.lock().unwrap();
    let dir_attr = vfs.stat(dir_id);
    let Some(children) = vfs.readdir(dir_id) else {
        enc.u32(NFS3ERR_NOTDIR); enc.post_op_attr(dir_attr); return;
    };
    let parent_id = vfs.parent(dir_id).unwrap_or(dir_id);

    let mut all_items: Vec<(u64, String, u64)> = Vec::with_capacity(children.len() + 2);
    all_items.push((dir_id, ".".into(), 1));
    all_items.push((parent_id, "..".into(), 2));
    for (i, (cid, name)) in children.iter().enumerate() {
        all_items.push((*cid, name.clone(), 3 + i as u64));
    }

    enc.u32(NFS3_OK);
    enc.post_op_attr(dir_attr);
    enc.0.extend_from_slice(&COOKIE_VERF);
    let start_bytes = enc.0.len();
    let mut eof = true;
    for (eid, ename, cookie) in all_items {
        if cookie <= req_cookie {
            continue;
        }
        let est = 24 + ename.len() + if plus { 104 } else { 0 };
        if enc.0.len() > start_bytes && (enc.0.len() - start_bytes + est + 16) > budget {
            eof = false;
            break;
        }
        enc.u32(1);
        enc.u64(eid);
        enc.bytes(ename.as_bytes());
        enc.u64(cookie);
        if plus {
            enc.post_op_attr(vfs.stat(eid));
            enc.u32(1);
            enc.fh(eid);
        }
    }
    enc.u32(0);
    enc.u32(if eof { 1 } else { 0 });
}

fn serve_client(mut stream: TcpStream, vfs_mu: Arc<Mutex<VirtualFs>>) {
    let _ = stream.set_nodelay(true);
    while let Ok(Some(msg)) = read_rpc_record(&mut stream) {
        let mut dec = XdrDec { b: &msg, p: 0 };
        let (Some(xid), Some(mtype), Some(rpc_ver), Some(prog), Some(vers), Some(proc_id)) = (
            dec.u32(), dec.u32(), dec.u32(), dec.u32(), dec.u32(), dec.u32(),
        ) else {
            break;
        };
        if mtype != 0 || rpc_ver != 2 || dec.skip_opaque_auth().is_none() || dec.skip_opaque_auth().is_none() {
            break;
        }
        let mut enc = XdrEnc::new(4096);
        enc.reply_header(xid, 0);
        match (prog, vers) {
            (PROG_MOUNT, 3) => handle_mount(proc_id, &mut dec, &mut enc),
            (PROG_NFS, 3) => handle_nfs(proc_id, &mut dec, &mut enc, &vfs_mu),
            (PROG_MOUNT, _) | (PROG_NFS, _) => {
                enc.0.truncate(20);
                enc.u32(2);
                enc.u32(3);
                enc.u32(3);
            }
            _ => {
                enc.0.truncate(20);
                enc.u32(1);
            }
        }
        if write_rpc_record(&mut stream, &enc.0).is_err() {
            break;
        }
    }
}

pub struct Nfs3Server {
    listener: TcpListener,
    port: u16,
    vfs: Arc<Mutex<VirtualFs>>,
    shutdown: Arc<AtomicBool>,
}

impl Nfs3Server {
    /// Binds strictly to 127.0.0.1:<port> (port 0 picks an ephemeral port).
    pub fn bind(vfs: VirtualFs, port: u16) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("bind 127.0.0.1:{port}: {e}"))?;
        let actual_port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        Ok(Self {
            listener,
            port: actual_port,
            vfs: Arc::new(Mutex::new(vfs)),
            shutdown: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn shutdown_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shutdown)
    }

    pub fn serve(self) -> Result<(), String> {
        while !self.shutdown.load(Ordering::Relaxed) {
            match self.listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let v = Arc::clone(&self.vfs);
                    thread::spawn(move || serve_client(stream, v));
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(25));
                }
                Err(e) => return Err(format!("accept: {e}")),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checksum::xxh64;
    use crate::format::{ArchiveWriter, encode_block_framed};
    use crate::router::ContentKind;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn rpc_call(stream: &mut TcpStream, xid: u32, prog: u32, proc_id: u32, args: &[u8]) -> Vec<u8> {
        let mut req = XdrEnc::new(128 + args.len());
        req.u32(xid); req.u32(0); req.u32(2); req.u32(prog); req.u32(3); req.u32(proc_id);
        req.u32(0); req.u32(0); req.u32(0); req.u32(0);
        req.0.extend_from_slice(args);
        write_rpc_record(stream, &req.0).unwrap();
        read_rpc_record(stream).unwrap().unwrap()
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
        let port = srv.port();
        let stop = srv.shutdown_handle();
        let h = thread::spawn(move || srv.serve().unwrap());

        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let mut a = XdrEnc::new(16); a.bytes(b"/");
        let rep = rpc_call(&mut c, 1, PROG_MOUNT, 1, &a.0);
        let mut d = XdrDec { b: &rep, p: 24 };
        assert_eq!(d.u32(), Some(0));
        let root_fh = d.fh_id().unwrap();
        assert_eq!(root_fh, 1);

        let mut la = XdrEnc::new(32); la.fh(root_fh); la.bytes(b"sample.bin");
        let lrep = rpc_call(&mut c, 2, PROG_NFS, 3, &la.0);
        let mut ld = XdrDec { b: &lrep, p: 24 };
        assert_eq!(ld.u32(), Some(NFS3_OK));
        let file_fh = ld.fh_id().unwrap();

        let mut ra = XdrEnc::new(32); ra.fh(file_fh); ra.u64(1000); ra.u32(4096);
        let rrep = rpc_call(&mut c, 3, PROG_NFS, 6, &ra.0);
        let mut rd = XdrDec { b: &rrep, p: 24 };
        assert_eq!(rd.u32(), Some(NFS3_OK));
        assert_eq!(rd.u32(), Some(1)); rd.p += 84;
        assert_eq!(rd.u32(), Some(4096));
        assert_eq!(rd.u32(), Some(0));
        assert_eq!(rd.opaque().unwrap(), &data[1000..5096]);

        let mut wa = XdrEnc::new(32); wa.fh(file_fh); wa.u64(0); wa.u32(4); wa.u32(0); wa.bytes(b"nope");
        let wrep = rpc_call(&mut c, 4, PROG_NFS, 7, &wa.0);
        assert_eq!(u32::from_be_bytes(wrep[24..28].try_into().unwrap()), NFS3ERR_ROFS);

        drop(c);
        stop.store(true, Ordering::Relaxed);
        h.join().unwrap();
    }
}
