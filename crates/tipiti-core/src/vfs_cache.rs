// Concurrent zero-copy LRU cache with intelligent bidirectional streaming buffer and read-ahead.
use crate::format::{
    ALGO_STORE, ArchiveReader, BlockRecord, TRANSFORM_BIN_HOMOLOGY, TRANSFORM_PCM_AUDIO,
    TRANSFORM_RAW16_MEDIA, TRANSFORM_TENSOR_AUTO, TRANSFORM_VIDEO_AVI, decode_block,
};
use crate::resources::ResourceConfig;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

pub type BlockKey = (u64, u32);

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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccessMode {
    ColdStart,
    SeqForward,
    SeqBackward,
    RandomScrub,
}

#[derive(Debug, Clone, Copy)]
struct StreamTrack {
    last_blk: usize,
    dir: i8,
    streak: u32,
    rand_streak: u32,
    mode: AccessMode,
    epoch: u64,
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
    oversized_hot: Option<(BlockKey, Arc<Vec<u8>>)>,
    in_flight: HashMap<BlockKey, InFlightSlot>,
    cache_bytes: usize,
    peak_cache_bytes: usize,
    cache_cap: usize,
    tick: u64,
    streams: HashMap<u64, StreamTrack>,
}

impl CacheState {
    fn is_cached(&self, key: BlockKey) -> bool {
        self.entries.contains_key(&key)
            || self.oversized_hot.as_ref().is_some_and(|(k, _)| *k == key)
    }

    fn insert(&mut self, key: BlockKey, data: Arc<Vec<u8>>, from_prefetch: bool) -> u64 {
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        let len = data.len();
        if len > self.cache_cap {
            self.oversized_hot = Some((key, data));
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
    node_id: u64,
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
    workers: Vec<thread::JoinHandle<()>>,
    explicit_buffer_bytes: Option<usize>,
    max_readahead: usize,
    counters: Arc<Counters>,
}

fn clamp_target(val: usize, lo: usize, hi: usize) -> usize {
    val.max(lo.min(hi)).min(hi)
}

fn effective_buffer_target(explicit: Option<usize>, cache_cap: usize, rec: &BlockRecord) -> usize {
    if let Some(b) = explicit {
        return b.min(cache_cap);
    }
    let auto_cap = (cache_cap * 3 / 5).max(16 * 1024 * 1024).min(cache_cap);
    match rec.transform_id {
        TRANSFORM_VIDEO_AVI => {
            clamp_target((rec.raw_len as usize).saturating_mul(3), 64 * 1024 * 1024, auto_cap)
        }
        TRANSFORM_RAW16_MEDIA | TRANSFORM_PCM_AUDIO | TRANSFORM_TENSOR_AUTO | TRANSFORM_BIN_HOMOLOGY => {
            let cap = (cache_cap / 2).max(32 * 1024 * 1024).min(cache_cap);
            clamp_target((rec.raw_len as usize).saturating_mul(4), 32 * 1024 * 1024, cap)
        }
        _ if rec.algo_id == ALGO_STORE => {
            (32 * 1024 * 1024).min((cache_cap / 2).max(16 * 1024 * 1024)).min(cache_cap)
        }
        _ => (16 * 1024 * 1024).min((cache_cap / 2).max(8 * 1024 * 1024)).min(cache_cap),
    }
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
        let mut st = state.lock().unwrap();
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
        let job = {
            let (lock, cv) = &*queue;
            let mut q = lock.lock().unwrap();
            while !q.shutdown && q.jobs.is_empty() {
                q = cv.wait(q).unwrap();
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
        let slot = {
            let mut st = state.lock().unwrap();
            if st.streams.get(&job.node_id).is_some_and(|t| t.epoch != job.epoch) {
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
            oversized_hot: None,
            in_flight: HashMap::new(),
            cache_bytes: 0,
            peak_cache_bytes: 0,
            cache_cap: cap,
            tick: 0,
            streams: HashMap::new(),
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
        counters.buffer_target.store(init_target, Ordering::Relaxed);
        let mut handles = Vec::with_capacity(n_workers);
        for _ in 0..n_workers {
            let (r, s, q, c) = (Arc::clone(&reader), Arc::clone(&state), Arc::clone(&queue), Arc::clone(&counters));
            handles.push(thread::spawn(move || prefetch_worker(r, s, q, c)));
        }
        Self {
            reader,
            state,
            queue,
            workers: handles,
            explicit_buffer_bytes: buffer_bytes.map(|b| b.min(cap)),
            max_readahead: readahead,
            counters,
        }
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
            if let Some(entry) = st.entries.get_mut(&key) {
                entry.last_used = now;
                entry.unread_prefetch = false;
                Action::Hit(Arc::clone(&entry.data))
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
                let res = loop {
                    match &*guard {
                        InFlightState::Pending => guard = cv.wait(guard).unwrap(),
                        InFlightState::Ready(res) => break res.clone(),
                    }
                };
                if res.is_ok()
                    && let Some(e) = self.state.lock().unwrap().entries.get_mut(&key)
                {
                    e.unread_prefetch = false;
                }
                res
            }
            Action::Decode(slot) => {
                self.counters.misses.fetch_add(1, Ordering::Relaxed);
                decode_and_store(&self.reader, &self.state, key, rec, &slot, false, &self.counters)
            }
        }
    }

    /// Adapts direction, byte window, watermark refill, and seek cancellation per file.
    pub fn note_access_and_prefetch(&self, node_id: u64, cur_blk: usize, file_blocks: &[BlockRecord]) {
        let Some(cur_rec) = file_blocks.get(cur_blk) else { return };
        let cur_raw_len = cur_rec.raw_len as usize;
        let (cands, cur_gen, seek_occurred, q_budget) = {
            let mut st = self.state.lock().unwrap();
            let prev = st.streams.get(&node_id).copied();
            if prev.is_some_and(|p| p.last_blk == cur_blk) {
                return;
            }
            let target = effective_buffer_target(self.explicit_buffer_bytes, st.cache_cap, cur_rec);
            self.counters.buffer_target.store(target, Ordering::Relaxed);
            let (track, seek_occurred) = match prev {
                None => (
                    StreamTrack {
                        last_blk: cur_blk,
                        dir: 1,
                        streak: 0,
                        rand_streak: 0,
                        mode: if cur_blk == 0 { AccessMode::ColdStart } else { AccessMode::RandomScrub },
                        epoch: 1,
                    },
                    false,
                ),
                Some(p) if cur_blk > p.last_blk && cur_blk - p.last_blk <= 2 => (
                    StreamTrack {
                        last_blk: cur_blk, dir: 1, streak: (p.streak + 1).min(64),
                        rand_streak: 0, mode: AccessMode::SeqForward, epoch: p.epoch,
                    },
                    false,
                ),
                Some(p) if p.last_blk > cur_blk && p.last_blk - cur_blk <= 2 => (
                    StreamTrack {
                        last_blk: cur_blk, dir: -1, streak: (p.streak + 1).min(64),
                        rand_streak: 0, mode: AccessMode::SeqBackward, epoch: p.epoch,
                    },
                    false,
                ),
                Some(p) => (
                    StreamTrack {
                        last_blk: cur_blk,
                        dir: if cur_blk > p.last_blk { 1 } else { -1 },
                        streak: 0,
                        rand_streak: (p.rand_streak + 1).min(16),
                        mode: AccessMode::RandomScrub,
                        epoch: p.epoch + 1,
                    },
                    true,
                ),
            };
            st.streams.insert(node_id, track);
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
                // Skip oversized blocks so prefetch never evicts `oversized_hot`.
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
            (out, track.epoch, seek_occurred, target.max(st.cache_cap / 2))
        };
        if cands.is_empty() && !seek_occurred {
            return;
        }
        let mut pushed = 0usize;
        let mut cancelled = 0u64;
        {
            let (lock, cv) = &*self.queue;
            let mut q = lock.lock().unwrap();
            if q.shutdown {
                return;
            }
            if seek_occurred {
                let mut i = 0usize;
                while i < q.jobs.len() {
                    if q.jobs[i].node_id == node_id && q.jobs[i].epoch != cur_gen {
                        if let Some(old) = q.jobs.remove(i) {
                            let ok = (old.rec.offset, old.rec.comp_len);
                            q.queued_keys.remove(&ok);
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
                q.jobs.push_back(PrefetchJob { node_id, epoch: cur_gen, rec });
                pushed += 1;
            }
            if pushed == 1 {
                cv.notify_one();
            } else if pushed > 1 {
                cv.notify_all();
            }
        }
        if cancelled > 0 {
            self.counters.cancelled.fetch_add(cancelled, Ordering::Relaxed);
        }
    }

    pub fn record_bytes(&self, n: u64) {
        self.counters.bytes_served.fetch_add(n, Ordering::Relaxed);
    }

    pub fn stats(&self) -> VfsStats {
        let peak_cache_bytes = self.state.lock().unwrap().peak_cache_bytes;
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
