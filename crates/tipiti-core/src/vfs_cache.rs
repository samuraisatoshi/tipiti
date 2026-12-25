// Concurrent zero-copy LRU cache with multi-playhead buffering, oversized LRU, and decode budget.
use crate::format::{ArchiveReader, BlockRecord, decode_block};
use crate::resources::ResourceConfig;
use crate::vfs_stream::{AccessMode, DecodeBudget, MultiStreamTable, effective_buffer_target};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

pub type BlockKey = (u64, u32);
const MAX_OVERSIZED_HOT: usize = 4;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VfsStats {
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub coalesced_waits: u64,
    pub prefetch_completed: u64,
    pub prefetch_cancelled: u64,
    pub evictions: u64,
    pub bytes_served: u64,
    pub peak_cache_bytes: usize,
    pub buffer_target_bytes: usize,
    pub active_streams: usize,
    pub decode_waits: u64,
    pub peak_inflight_bytes: usize,
}

struct CacheEntry {
    last_used: u64,
    unread_prefetch: bool,
    data: Arc<Vec<u8>>,
}

enum InFlightState {
    Pending,
    Ready(Result<Arc<Vec<u8>>, String>),
}

type InFlightSlot = Arc<(Mutex<InFlightState>, Condvar)>;

struct CacheState {
    entries: HashMap<BlockKey, CacheEntry>,
    oversized_hot: VecDeque<(BlockKey, Arc<Vec<u8>>)>,
    in_flight: HashMap<BlockKey, InFlightSlot>,
    cache_bytes: usize,
    peak_cache_bytes: usize,
    cache_cap: usize,
    tick: u64,
    streams: MultiStreamTable,
}

impl CacheState {
    fn is_cached(&self, key: BlockKey) -> bool {
        self.entries.contains_key(&key) || self.oversized_hot.iter().any(|(k, _)| *k == key)
    }

    fn get_oversized(&mut self, key: BlockKey) -> Option<Arc<Vec<u8>>> {
        let pos = self.oversized_hot.iter().position(|(k, _)| *k == key)?;
        let entry = self.oversized_hot.remove(pos)?;
        let data = Arc::clone(&entry.1);
        self.oversized_hot.push_back(entry);
        Some(data)
    }

    fn insert(&mut self, key: BlockKey, data: Arc<Vec<u8>>, from_prefetch: bool) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        let len = data.len();
        if len > self.cache_cap {
            if let Some(pos) = self.oversized_hot.iter().position(|(k, _)| *k == key) {
                self.oversized_hot.remove(pos);
            } else if self.oversized_hot.len() >= MAX_OVERSIZED_HOT {
                self.oversized_hot.pop_front();
            }
            self.oversized_hot.push_back((key, data));
            return 0;
        }
        if let Some(prev) = self.entries.remove(&key) {
            self.cache_bytes = self.cache_bytes.saturating_sub(prev.data.len());
        }
        let mut evicted = 0u64;
        // Evict consumed entries before unread prefetched look-ahead blocks.
        while self.cache_bytes + len > self.cache_cap && !self.entries.is_empty() {
            let Some(ok) = self
                .entries
                .iter()
                .min_by_key(|(_, e)| (e.unread_prefetch, e.last_used))
                .map(|(&k, _)| k)
            else {
                break;
            };
            if let Some(old) = self.entries.remove(&ok) {
                self.cache_bytes = self.cache_bytes.saturating_sub(old.data.len());
                evicted += 1;
            }
        }
        self.cache_bytes += len;
        self.peak_cache_bytes = self.peak_cache_bytes.max(self.cache_bytes);
        self.entries.insert(
            key,
            CacheEntry { last_used: now, unread_prefetch: from_prefetch, data },
        );
        evicted
    }
}

struct PrefetchJob {
    stream_id: u64,
    epoch: u64,
    rec: BlockRecord,
}

struct PrefetchQueue {
    jobs: VecDeque<PrefetchJob>,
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
    cancelled: AtomicU64,
    evictions: AtomicU64,
    bytes_served: AtomicU64,
    buffer_target: AtomicUsize,
}

pub struct BlockCache {
    reader: Arc<ArchiveReader>,
    state: Arc<Mutex<CacheState>>,
    queue: Arc<(Mutex<PrefetchQueue>, Condvar)>,
    budget: Arc<DecodeBudget>,
    workers: Vec<thread::JoinHandle<()>>,
    n_workers: usize,
    explicit_buffer_bytes: Option<usize>,
    max_readahead: usize,
    counters: Arc<Counters>,
}

fn decode_and_store(
    reader: &ArchiveReader,
    state: &Mutex<CacheState>,
    key: BlockKey,
    rec: &BlockRecord,
    slot: &InFlightSlot,
    from_prefetch: bool,
    counters: &Counters,
) -> Result<Arc<Vec<u8>>, String> {
    let res = reader
        .read_raw_block_at(rec)
        .and_then(|payload| decode_block(rec, &payload))
        .map(Arc::new);
    let evicted = {
        let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
        let ev = if let Ok(ref data) = res {
            st.insert(key, Arc::clone(data), from_prefetch)
        } else {
            0
        };
        st.in_flight.remove(&key);
        ev
    };
    if evicted > 0 {
        counters.evictions.fetch_add(evicted, Ordering::Relaxed);
    }
    let (lock, cv) = &**slot;
    let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
    *guard = InFlightState::Ready(res.clone());
    cv.notify_all();
    res
}

fn prefetch_worker(
    reader: Arc<ArchiveReader>,
    state: Arc<Mutex<CacheState>>,
    queue: Arc<(Mutex<PrefetchQueue>, Condvar)>,
    budget: Arc<DecodeBudget>,
    counters: Arc<Counters>,
) {
    loop {
        let job = {
            let (lock, cv) = &*queue;
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            while !q.shutdown && q.jobs.is_empty() {
                q = cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
            if q.shutdown && q.jobs.is_empty() {
                break;
            }
            let Some(job) = q.jobs.pop_front() else { continue };
            let key = (job.rec.offset, job.rec.comp_len);
            q.queued_keys.remove(&key);
            q.queued_bytes = q.queued_bytes.saturating_sub(job.rec.raw_len as usize);
            job
        };
        let key = (job.rec.offset, job.rec.comp_len);
        {
            let st = state.lock().unwrap_or_else(|e| e.into_inner());
            if !st.streams.is_current(job.stream_id, job.epoch) {
                counters.cancelled.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if st.is_cached(key) || st.in_flight.contains_key(&key) {
                continue;
            }
        }
        // Acquire core/RAM permit before inserting `in_flight` so demand reads are never blocked.
        let Some(_permit) = budget.acquire(job.rec.raw_len as usize, true) else {
            if budget.is_shutdown() {
                break;
            }
            continue;
        };
        let slot = {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            if !st.streams.is_current(job.stream_id, job.epoch) {
                counters.cancelled.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            if st.is_cached(key) || st.in_flight.contains_key(&key) {
                continue;
            }
            let slot: InFlightSlot = Arc::new((Mutex::new(InFlightState::Pending), Condvar::new()));
            st.in_flight.insert(key, Arc::clone(&slot));
            slot
        };
        if decode_and_store(&reader, &state, key, &job.rec, &slot, true, &counters).is_ok() {
            counters.prefetched.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl BlockCache {
    pub fn new(
        reader: Arc<ArchiveReader>,
        cache_cap: usize,
        buffer_bytes: Option<usize>,
        workers: usize,
        readahead: usize,
    ) -> Self {
        let cap = cache_cap.max(1024 * 1024);
        let n_workers = workers.clamp(1, 16);
        let init_target = buffer_bytes
            .unwrap_or_else(|| ResourceConfig::default_mount_buffer_bytes(cap))
            .min(cap);
        let state = Arc::new(Mutex::new(CacheState {
            entries: HashMap::new(),
            oversized_hot: VecDeque::with_capacity(MAX_OVERSIZED_HOT),
            in_flight: HashMap::new(),
            cache_bytes: 0,
            peak_cache_bytes: 0,
            cache_cap: cap,
            tick: 0,
            streams: MultiStreamTable::new(),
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
        let budget = DecodeBudget::new(n_workers, cap);
        let counters = Arc::new(Counters::default());
        counters.buffer_target.store(init_target, Ordering::Relaxed);
        let mut handles = Vec::with_capacity(n_workers);
        for _ in 0..n_workers {
            let (r, s, q, b, c) = (
                Arc::clone(&reader),
                Arc::clone(&state),
                Arc::clone(&queue),
                Arc::clone(&budget),
                Arc::clone(&counters),
            );
            handles.push(thread::spawn(move || prefetch_worker(r, s, q, b, c)));
        }
        Self {
            reader, state, queue, budget, workers: handles, n_workers,
            explicit_buffer_bytes: buffer_bytes.map(|b| b.min(cap)),
            max_readahead: readahead, counters,
        }
    }

    pub fn workers(&self) -> usize { self.n_workers }

    pub fn get_or_decode(&self, rec: &BlockRecord) -> Result<Arc<Vec<u8>>, String> {
        let key = (rec.offset, rec.comp_len);
        enum Action {
            Hit(Arc<Vec<u8>>),
            Wait(InFlightSlot),
            Decode(InFlightSlot),
        }
        let action = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.tick = st.tick.wrapping_add(1);
            let now = st.tick;
            if let Some(entry) = st.entries.get_mut(&key) {
                entry.last_used = now;
                entry.unread_prefetch = false;
                Action::Hit(Arc::clone(&entry.data))
            } else if let Some(data) = st.get_oversized(key) {
                Action::Hit(data)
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
                let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
                let res = loop {
                    match &*guard {
                        InFlightState::Pending => guard = cv.wait(guard).unwrap_or_else(|e| e.into_inner()),
                        InFlightState::Ready(res) => break res.clone(),
                    }
                };
                if res.is_ok()
                    && let Some(e) = self.state.lock().unwrap_or_else(|e| e.into_inner()).entries.get_mut(&key)
                {
                    e.unread_prefetch = false;
                }
                res
            }
            Action::Decode(slot) => {
                self.counters.misses.fetch_add(1, Ordering::Relaxed);
                let _permit = self.budget.acquire(rec.raw_len as usize, false);
                decode_and_store(&self.reader, &self.state, key, rec, &slot, false, &self.counters)
            }
        }
    }

    /// Tracks independent playheads per client/file and schedules byte-budgeted prefetch.
    pub fn note_access_and_prefetch(&self, client_id: u64, node_id: u64, cur_blk: usize, file_blocks: &[BlockRecord]) {
        let Some(cur_rec) = file_blocks.get(cur_blk) else { return };
        let cur_raw_len = cur_rec.raw_len as usize;
        let (cands, stream_id, cur_epoch, seek_occurred, q_budget) = {
            let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            st.tick = st.tick.wrapping_add(1);
            let now = st.tick;
            let Some((track, seek_occurred)) = st.streams.record_access(client_id, node_id, cur_blk, now) else {
                return;
            };
            let target = effective_buffer_target(self.explicit_buffer_bytes, st.cache_cap, cur_rec);
            self.counters.buffer_target.store(target, Ordering::Relaxed);
            let (desired_bytes, mut max_steps) = match track.mode {
                AccessMode::ColdStart => ((target / 2).max(cur_raw_len.saturating_mul(2)).min(target), 256),
                AccessMode::SeqForward | AccessMode::SeqBackward => {
                    let b = if track.streak == 1 { (target * 3 / 4).max(cur_raw_len).min(target) } else { target };
                    (b, 256)
                }
                AccessMode::RandomScrub if track.rand_streak >= 2 => (0, 0),
                AccessMode::RandomScrub => (cur_raw_len.min(target), 1),
            };
            if self.max_readahead > 0 {
                max_steps = max_steps.min(self.max_readahead);
            }
            let mut ready_bytes = 0usize;
            let mut cand_bytes = 0usize;
            let mut out = Vec::new();
            let mut pos = cur_blk as isize;
            for _ in 0..max_steps {
                pos += track.dir as isize;
                if pos < 0 || pos >= file_blocks.len() as isize {
                    break;
                }
                let rec = &file_blocks[pos as usize];
                let sz = rec.raw_len as usize;
                if sz > st.cache_cap {
                    continue;
                }
                let key = (rec.offset, rec.comp_len);
                if st.is_cached(key) || st.in_flight.contains_key(&key) {
                    ready_bytes = ready_bytes.saturating_add(sz);
                } else if ready_bytes.saturating_add(cand_bytes).saturating_add(sz) <= desired_bytes
                    || (ready_bytes == 0 && out.is_empty() && sz <= desired_bytes)
                {
                    cand_bytes = cand_bytes.saturating_add(sz);
                    out.push(rec.clone());
                } else {
                    break;
                }
            }
            if !seek_occurred && desired_bytes > 0 && ready_bytes >= desired_bytes * 3 / 4 {
                out.clear();
            }
            (out, track.stream_id, track.epoch, seek_occurred, target.max(st.cache_cap / 2))
        };
        if cands.is_empty() && !seek_occurred {
            return;
        }
        let mut pushed = 0usize;
        let mut cancelled = 0u64;
        {
            let (lock, cv) = &*self.queue;
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            if q.shutdown {
                return;
            }
            if seek_occurred {
                let mut i = 0usize;
                while i < q.jobs.len() {
                    if q.jobs[i].stream_id == stream_id && q.jobs[i].epoch != cur_epoch {
                        if let Some(old) = q.jobs.remove(i) {
                            q.queued_keys.remove(&(old.rec.offset, old.rec.comp_len));
                            q.queued_bytes = q.queued_bytes.saturating_sub(old.rec.raw_len as usize);
                            cancelled += 1;
                        }
                    } else {
                        i += 1;
                    }
                }
            }
            for rec in cands {
                let key = (rec.offset, rec.comp_len);
                if q.queued_keys.contains(&key) {
                    continue;
                }
                let sz = rec.raw_len as usize;
                if q.queued_bytes > 0 && q.queued_bytes.saturating_add(sz) > q_budget {
                    break;
                }
                q.queued_bytes = q.queued_bytes.saturating_add(sz);
                q.queued_keys.insert(key);
                q.jobs.push_back(PrefetchJob { stream_id, epoch: cur_epoch, rec });
                pushed += 1;
            }
            if pushed == 1 { cv.notify_one(); } else if pushed > 1 { cv.notify_all(); }
        }
        if cancelled > 0 {
            self.counters.cancelled.fetch_add(cancelled, Ordering::Relaxed);
        }
    }

    pub fn record_bytes(&self, n: u64) { self.counters.bytes_served.fetch_add(n, Ordering::Relaxed); }

    pub fn stats(&self) -> VfsStats {
        let (peak_cache_bytes, active_streams) = {
            let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
            (st.peak_cache_bytes, st.streams.active_count())
        };
        let (decode_waits, peak_inflight_bytes) = self.budget.stats();
        VfsStats {
            cache_hits: self.counters.hits.load(Ordering::Relaxed),
            cache_misses: self.counters.misses.load(Ordering::Relaxed),
            coalesced_waits: self.counters.coalesced.load(Ordering::Relaxed),
            prefetch_completed: self.counters.prefetched.load(Ordering::Relaxed),
            prefetch_cancelled: self.counters.cancelled.load(Ordering::Relaxed),
            evictions: self.counters.evictions.load(Ordering::Relaxed),
            bytes_served: self.counters.bytes_served.load(Ordering::Relaxed),
            peak_cache_bytes,
            buffer_target_bytes: self.counters.buffer_target.load(Ordering::Relaxed),
            active_streams,
            decode_waits,
            peak_inflight_bytes,
        }
    }
}

impl Drop for BlockCache {
    fn drop(&mut self) {
        self.budget.shutdown();
        {
            let (lock, cv) = &*self.queue;
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            q.shutdown = true;
            cv.notify_all();
        }
        for h in self.workers.drain(..) {
            let _ = h.join();
        }
    }
}
