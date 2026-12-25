// Bounded fair round-robin NFSv3 READ pool and vectored socket writer helpers.
use crate::vfs::VirtualFs;
use std::collections::{HashMap, VecDeque};
use std::io::{self, IoSlice, Write};
use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

pub(crate) struct ReadJob {
    pub client_id: u64,
    pub xid: u32,
    pub id: u64,
    pub off: u64,
    pub cnt: u32,
    pub writer: Arc<Mutex<TcpStream>>,
}

struct FairQueueState {
    per_client: HashMap<u64, VecDeque<ReadJob>>,
    rr_order: VecDeque<u64>,
    total_queued: usize,
    shutdown: bool,
}

struct FairQueue {
    state: Mutex<FairQueueState>,
    not_empty: Condvar,
    not_full: Condvar,
    max_queued: usize,
    max_per_client: usize,
}

pub(crate) struct RpcPool {
    queue: Arc<FairQueue>,
}

impl RpcPool {
    pub fn start(
        vfs: Arc<VirtualFs>,
        workers: usize,
        fsid: u64,
        handler: fn(&ReadJob, &VirtualFs, u64),
    ) -> (Arc<Self>, Vec<thread::JoinHandle<()>>) {
        let max_queued = (workers * 16).clamp(64, 256);
        let max_per_client = (max_queued / 2).max(32);
        let queue = Arc::new(FairQueue {
            state: Mutex::new(FairQueueState {
                per_client: HashMap::new(),
                rr_order: VecDeque::new(),
                total_queued: 0,
                shutdown: false,
            }),
            not_empty: Condvar::new(),
            not_full: Condvar::new(),
            max_queued,
            max_per_client,
        });
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let q = Arc::clone(&queue);
            let v = Arc::clone(&vfs);
            handles.push(thread::spawn(move || loop {
                let job = {
                    let mut st = q.state.lock().unwrap_or_else(|e| e.into_inner());
                    while !st.shutdown && st.total_queued == 0 {
                        st = q.not_empty.wait(st).unwrap_or_else(|e| e.into_inner());
                    }
                    if st.shutdown && st.total_queued == 0 {
                        break;
                    }
                    let Some(cid) = st.rr_order.pop_front() else { continue };
                    let (job, still_more) = match st.per_client.get_mut(&cid) {
                        Some(dq) => (dq.pop_front(), !dq.is_empty()),
                        None => (None, false),
                    };
                    if still_more {
                        st.rr_order.push_back(cid);
                    } else {
                        st.per_client.remove(&cid);
                    }
                    let Some(job) = job else { continue };
                    st.total_queued = st.total_queued.saturating_sub(1);
                    q.not_full.notify_one();
                    job
                };
                handler(&job, &v, fsid);
            }));
        }
        (Arc::new(Self { queue }), handles)
    }

    /// Enqueues a READ job under global and per-client bounds for fair round-robin service.
    pub fn submit(&self, job: ReadJob) -> bool {
        let cid = job.client_id;
        let mut st = self.queue.state.lock().unwrap_or_else(|e| e.into_inner());
        while !st.shutdown
            && (st.total_queued >= self.queue.max_queued
                || st.per_client.get(&cid).map_or(0, VecDeque::len) >= self.queue.max_per_client)
        {
            st = self.queue.not_full.wait(st).unwrap_or_else(|e| e.into_inner());
        }
        if st.shutdown {
            return false;
        }
        let dq = st.per_client.entry(cid).or_default();
        let was_empty = dq.is_empty();
        dq.push_back(job);
        if was_empty {
            st.rr_order.push_back(cid);
        }
        st.total_queued += 1;
        self.queue.not_empty.notify_one();
        true
    }

    /// Drops unstarted queued jobs when a client disconnects cleanly or abruptly.
    pub fn drop_client(&self, client_id: u64) {
        let mut st = self.queue.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(removed) = st.per_client.remove(&client_id) {
            st.total_queued = st.total_queued.saturating_sub(removed.len());
            st.rr_order.retain(|&c| c != client_id);
            self.queue.not_full.notify_all();
        }
    }

    pub fn shutdown(&self) {
        let mut st = self.queue.state.lock().unwrap_or_else(|e| e.into_inner());
        st.shutdown = true;
        self.queue.not_empty.notify_all();
        self.queue.not_full.notify_all();
    }
}

pub(crate) fn write_all_slices(stream: &mut TcpStream, parts: &mut [&[u8]]) -> io::Result<()> {
    let mut idx = 0usize;
    let mut off = 0usize;
    while idx < parts.len() {
        while idx < parts.len() && off >= parts[idx].len() {
            idx += 1;
            off = 0;
        }
        if idx >= parts.len() {
            break;
        }
        let mut iovs = [IoSlice::new(&[]); 4];
        let mut n_iov = 0usize;
        for (k, &p) in parts[idx..].iter().enumerate().take(4) {
            let s = if k == 0 { &p[off..] } else { p };
            if !s.is_empty() {
                iovs[n_iov] = IoSlice::new(s);
                n_iov += 1;
            }
        }
        let written = match stream.write_vectored(&iovs[..n_iov]) {
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        if written == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "zero vectored write"));
        }
        let mut rem = written;
        while rem > 0 && idx < parts.len() {
            let avail = parts[idx].len() - off;
            if rem >= avail {
                rem -= avail;
                idx += 1;
                off = 0;
            } else {
                off += rem;
                rem = 0;
            }
        }
    }
    Ok(())
}

pub(crate) fn write_rpc_record(writer: &Mutex<TcpStream>, body: &[u8]) -> io::Result<()> {
    let mark = (0x8000_0000u32 | (body.len() as u32)).to_be_bytes();
    let mut s = writer.lock().unwrap_or_else(|e| e.into_inner());
    write_all_slices(&mut s, &mut [&mark[..], body])?;
    s.flush()
}
