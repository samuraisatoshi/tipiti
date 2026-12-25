// Concurrent zero-copy LRU block cache with single-flight coalescing and adaptive read-ahead.
use crate::format::{ArchiveReader, BlockRecord, decode_block};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

pub type BlockKey = (u64, u32);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VfsStats {
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub coalesced_waits: u64,
    pub prefetch_completed: u64,
    pub bytes_served: u64,
}

enum InFlightState {
    Pending,
    Ready(Result<Arc<Vec<u8>>, String>),
}

type InFlightSlot = Arc<(Mutex<InFlightState>, Condvar)>;

struct CacheState {
    entries: HashMap<BlockKey, (u64, Arc<Vec<u8>>)>,
    oversized_hot: Option<(BlockKey, Arc<Vec<u8>>)>,
    in_flight: HashMap<BlockKey, InFlightSlot>,
    cache_bytes: usize,
    cache_cap: usize,
    tick: u64,
    seq_track: HashMap<u64, (usize, u32)>,
}

impl CacheState {
    fn is_cached(&self, key: BlockKey) -> bool {
        self.entries.contains_key(&key)
            || self.oversized_hot.as_ref().is_some_and(|(k, _)| *k == key)
    }

    fn insert(&mut self, key: BlockKey, data: Arc<Vec<u8>>) {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        let len = data.len();
        if len > self.cache_cap {
            self.oversized_hot = Some((key, data));
            return;
        }
        if let Some((_, prev)) = self.entries.remove(&key) {
            self.cache_bytes = self.cache_bytes.saturating_sub(prev.len());
        }
        while self.cache_bytes + len > self.cache_cap && !self.entries.is_empty() {
            let Some(ok) = self.entries.iter().min_by_key(|(_, (t, _))| *t).map(|(&k, _)| k) else {
                break;
            };
            if let Some((_, evicted)) = self.entries.remove(&ok) {
                self.cache_bytes = self.cache_bytes.saturating_sub(evicted.len());
            }
        }
        self.cache_bytes += len;
        self.entries.insert(key, (now, data));
    }
}

struct PrefetchQueue {
    jobs: VecDeque<BlockRecord>,
    queued_bytes: usize,
    queued_keys: HashSet<BlockKey>,
    shutdown: bool,
}

#[derive(Default)]
struct Counters {
    hits: AtomicU64,
    misses: AtomicU64,
    coalesced: AtomicU64,
    prefetched: AtomicU64,
    bytes_served: AtomicU64,
}

pub struct BlockCache {
    reader: Arc<ArchiveReader>,
    state: Arc<Mutex<CacheState>>,
    queue: Arc<(Mutex<PrefetchQueue>, Condvar)>,
    workers: Vec<thread::JoinHandle<()>>,
    max_readahead: usize,
    counters: Arc<Counters>,
}

fn decode_and_store(
    reader: &ArchiveReader,
    state: &Mutex<CacheState>,
    key: BlockKey,
    rec: &BlockRecord,
    slot: &InFlightSlot,
) -> Result<Arc<Vec<u8>>, String> {
    let res = reader
        .read_raw_block_at(rec)
        .and_then(|payload| decode_block(rec, &payload))
        .map(Arc::new);
    {
        let mut st = state.lock().unwrap();
        if let Ok(ref data) = res {
            st.insert(key, Arc::clone(data));
        }
        st.in_flight.remove(&key);
    }
    let (lock, cv) = &**slot;
    let mut guard = lock.lock().unwrap();
    *guard = InFlightState::Ready(res.clone());
    cv.notify_all();
    res
}

fn prefetch_worker(
    reader: Arc<ArchiveReader>,
    state: Arc<Mutex<CacheState>>,
    queue: Arc<(Mutex<PrefetchQueue>, Condvar)>,
    counters: Arc<Counters>,
) {
    loop {
        let rec = {
            let (lock, cv) = &*queue;
            let mut q = lock.lock().unwrap();
            while !q.shutdown && q.jobs.is_empty() {
                q = cv.wait(q).unwrap();
            }
            if q.shutdown && q.jobs.is_empty() {
                break;
            }
            let Some(rec) = q.jobs.pop_front() else { continue };
            let key = (rec.offset, rec.comp_len);
            q.queued_keys.remove(&key);
            q.queued_bytes = q.queued_bytes.saturating_sub(rec.raw_len as usize);
            rec
        };
        let key = (rec.offset, rec.comp_len);
        let slot = {
            let mut st = state.lock().unwrap();
            if st.is_cached(key) || st.in_flight.contains_key(&key) {
                continue;
            }
            let slot: InFlightSlot = Arc::new((Mutex::new(InFlightState::Pending), Condvar::new()));
            st.in_flight.insert(key, Arc::clone(&slot));
            slot
        };
        if decode_and_store(&reader, &state, key, &rec, &slot).is_ok() {
            counters.prefetched.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl BlockCache {
    pub fn new(reader: Arc<ArchiveReader>, cache_cap: usize, workers: usize, readahead: usize) -> Self {
        let cap = cache_cap.max(1024 * 1024);
        let n_workers = workers.clamp(1, 16);
        let max_ra = if readahead == 0 { (n_workers * 2).clamp(4, 16) } else { readahead };
        let state = Arc::new(Mutex::new(CacheState {
            entries: HashMap::new(),
            oversized_hot: None,
            in_flight: HashMap::new(),
            cache_bytes: 0,
            cache_cap: cap,
            tick: 0,
            seq_track: HashMap::new(),
        }));
        let queue = Arc::new((
            Mutex::new(PrefetchQueue {
                jobs: VecDeque::new(),
                queued_bytes: 0,
                queued_keys: HashSet::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let counters = Arc::new(Counters::default());
        let mut handles = Vec::with_capacity(n_workers);
        for _ in 0..n_workers {
            let (r, s, q, c) = (Arc::clone(&reader), Arc::clone(&state), Arc::clone(&queue), Arc::clone(&counters));
            handles.push(thread::spawn(move || prefetch_worker(r, s, q, c)));
        }
        Self { reader, state, queue, workers: handles, max_readahead: max_ra, counters }
    }

    pub fn get_or_decode(&self, rec: &BlockRecord) -> Result<Arc<Vec<u8>>, String> {
        let key = (rec.offset, rec.comp_len);
        enum Action {
            Hit(Arc<Vec<u8>>),
            Wait(InFlightSlot),
            Decode(InFlightSlot),
        }
        let action = {
            let mut st = self.state.lock().unwrap();
            st.tick = st.tick.wrapping_add(1);
            let now = st.tick;
            if let Some((last_used, data)) = st.entries.get_mut(&key) {
                *last_used = now;
                Action::Hit(Arc::clone(data))
            } else if let Some((_, data)) = st.oversized_hot.as_ref().filter(|(k, _)| *k == key) {
                Action::Hit(Arc::clone(data))
            } else if let Some(existing) = st.in_flight.get(&key) {
                Action::Wait(Arc::clone(existing))
            } else {
                let slot: InFlightSlot = Arc::new((Mutex::new(InFlightState::Pending), Condvar::new()));
                st.in_flight.insert(key, Arc::clone(&slot));
                Action::Decode(slot)
            }
        };
        match action {
            Action::Hit(data) => {
                self.counters.hits.fetch_add(1, Ordering::Relaxed);
                Ok(data)
            }
            Action::Wait(slot) => {
                self.counters.coalesced.fetch_add(1, Ordering::Relaxed);
                let (lock, cv) = &*slot;
                let mut guard = lock.lock().unwrap();
                loop {
                    match &*guard {
                        InFlightState::Pending => guard = cv.wait(guard).unwrap(),
                        InFlightState::Ready(res) => return res.clone(),
                    }
                }
            }
            Action::Decode(slot) => {
                self.counters.misses.fetch_add(1, Ordering::Relaxed);
                decode_and_store(&self.reader, &self.state, key, rec, &slot)
            }
        }
    }

    /// Detects sequential block progression and queues upcoming blocks within cache budget.
    pub fn note_access_and_prefetch(&self, node_id: u64, cur_blk: usize, file_blocks: &[BlockRecord]) {
        let (cands, budget) = {
            let mut st = self.state.lock().unwrap();
            let prev = st.seq_track.get(&node_id).copied();
            if prev.is_some_and(|(last, _)| last == cur_blk) {
                return;
            }
            let streak = match prev {
                Some((last, s)) if last.checked_add(1) == Some(cur_blk) => (s + 1).min(32),
                _ => 0,
            };
            st.seq_track.insert(node_id, (cur_blk, streak));
            let want = if streak == 0 {
                if cur_blk == 0 { 2.min(self.max_readahead) } else { 1 }
            } else {
                (1 + streak as usize * 2).min(self.max_readahead)
            };
            let start = cur_blk.saturating_add(1);
            let end = start.saturating_add(want).min(file_blocks.len());
            let mut out = Vec::new();
            for rec in file_blocks.get(start..end).unwrap_or(&[]) {
                if (rec.raw_len as usize) > st.cache_cap {
                    continue;
                }
                let key = (rec.offset, rec.comp_len);
                if !st.is_cached(key) && !st.in_flight.contains_key(&key) {
                    out.push(rec.clone());
                }
            }
            (out, (st.cache_cap / 2).max(16 * 1024 * 1024))
        };
        if cands.is_empty() {
            return;
        }
        let mut pushed = 0usize;
        {
            let (lock, cv) = &*self.queue;
            let mut q = lock.lock().unwrap();
            if q.shutdown {
                return;
            }
            for rec in cands {
                let key = (rec.offset, rec.comp_len);
                if q.queued_keys.contains(&key) {
                    continue;
                }
                let sz = rec.raw_len as usize;
                if q.queued_bytes > 0 && q.queued_bytes.saturating_add(sz) > budget {
                    break;
                }
                q.queued_bytes = q.queued_bytes.saturating_add(sz);
                q.queued_keys.insert(key);
                q.jobs.push_back(rec);
                pushed += 1;
            }
            if pushed == 1 {
                cv.notify_one();
            } else if pushed > 1 {
                cv.notify_all();
            }
        }
    }

    pub fn record_bytes(&self, n: u64) {
        self.counters.bytes_served.fetch_add(n, Ordering::Relaxed);
    }

    pub fn stats(&self) -> VfsStats {
        VfsStats {
            cache_hits: self.counters.hits.load(Ordering::Relaxed),
            cache_misses: self.counters.misses.load(Ordering::Relaxed),
            coalesced_waits: self.counters.coalesced.load(Ordering::Relaxed),
            prefetch_completed: self.counters.prefetched.load(Ordering::Relaxed),
            bytes_served: self.counters.bytes_served.load(Ordering::Relaxed),
        }
    }
}

impl Drop for BlockCache {
    fn drop(&mut self) {
        {
            let (lock, cv) = &*self.queue;
            let mut q = lock.lock().unwrap();
            q.shutdown = true;
            cv.notify_all();
        }
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}
