// Multi-playhead stream tracking, content-aware buffer sizing, and unified decode budget.
use crate::format::{
    ALGO_LOSSY, ALGO_STORE, BlockRecord, TRANSFORM_AUDIO_MEDIA, TRANSFORM_BIN_HOMOLOGY,
    TRANSFORM_IMAGE_MEDIA, TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA, TRANSFORM_TENSOR_AUTO,
    TRANSFORM_VIDEO_AVI, TRANSFORM_VIDEO_MEDIA,
};
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

const MAX_PLAYHEADS_PER_BUCKET: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AccessMode {
    ColdStart,
    SeqForward,
    SeqBackward,
    RandomScrub,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct StreamTrack {
    pub stream_id: u64,
    pub last_blk: usize,
    pub dir: i8,
    pub streak: u32,
    pub rand_streak: u32,
    pub mode: AccessMode,
    pub epoch: u64,
    last_tick: u64,
}

fn clamp_target(val: usize, lo: usize, hi: usize) -> usize {
    val.max(lo.min(hi)).min(hi)
}

pub(crate) fn effective_buffer_target(explicit: Option<usize>, cache_cap: usize, rec: &BlockRecord) -> usize {
    if let Some(b) = explicit {
        return b.min(cache_cap);
    }
    let auto_cap = (cache_cap * 3 / 5).max(16 * 1024 * 1024).min(cache_cap);
    match rec.transform_id {
        TRANSFORM_VIDEO_AVI | TRANSFORM_VIDEO_MEDIA if rec.algo_id == ALGO_LOSSY => {
            clamp_target((rec.raw_len as usize).saturating_mul(2), 32 * 1024 * 1024, auto_cap)
        }
        TRANSFORM_VIDEO_AVI | TRANSFORM_VIDEO_MEDIA => {
            clamp_target((rec.raw_len as usize).saturating_mul(3), 64 * 1024 * 1024, auto_cap)
        }
        TRANSFORM_RAW16_MEDIA | TRANSFORM_IMAGE_MEDIA | TRANSFORM_PCM_AUDIO | TRANSFORM_AUDIO_MEDIA
        | TRANSFORM_TENSOR_AUTO | TRANSFORM_BIN_HOMOLOGY => {
            let cap = (cache_cap / 2).max(32 * 1024 * 1024).min(cache_cap);
            clamp_target((rec.raw_len as usize).saturating_mul(4), 32 * 1024 * 1024, cap)
        }
        _ if rec.algo_id == ALGO_STORE => {
            (32 * 1024 * 1024).min((cache_cap / 2).max(16 * 1024 * 1024)).min(cache_cap)
        }
        _ => (16 * 1024 * 1024).min((cache_cap / 2).max(8 * 1024 * 1024)).min(cache_cap),
    }
}

pub(crate) struct MultiStreamTable {
    buckets: HashMap<(u64, u64), Vec<StreamTrack>>,
    epochs: HashMap<u64, u64>,
    next_stream_id: u64,
}

impl MultiStreamTable {
    pub fn new() -> Self {
        Self { buckets: HashMap::new(), epochs: HashMap::new(), next_stream_id: 1 }
    }

    /// Tracks up to 4 independent playheads per (client_id, node_id) bucket.
    pub fn record_access(&mut self, client_id: u64, node_id: u64, cur_blk: usize, tick: u64) -> Option<(StreamTrack, bool)> {
        let bucket = self.buckets.entry((client_id, node_id)).or_default();
        if let Some(t) = bucket.iter_mut().find(|t| t.last_blk == cur_blk) {
            t.last_tick = tick;
            return None;
        }
        let seq_idx = bucket
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                let d = cur_blk.abs_diff(t.last_blk);
                (d <= 2).then_some((d, i))
            })
            .min_by_key(|&(d, _)| d)
            .map(|(_, i)| i);
        if let Some(idx) = seq_idx {
            let t = &mut bucket[idx];
            if cur_blk > t.last_blk {
                t.dir = 1;
                t.mode = AccessMode::SeqForward;
            } else {
                t.dir = -1;
                t.mode = AccessMode::SeqBackward;
            }
            t.last_blk = cur_blk;
            t.streak = (t.streak + 1).min(64);
            t.rand_streak = 0;
            t.last_tick = tick;
            return Some((*t, false));
        }

        if let Some(idx) = bucket
            .iter()
            .enumerate()
            .filter(|(_, t)| t.streak == 0)
            .min_by_key(|(_, t)| t.last_tick)
            .map(|(i, _)| i)
        {
            let t = &mut bucket[idx];
            t.dir = if cur_blk > t.last_blk { 1 } else { -1 };
            t.last_blk = cur_blk;
            t.streak = 0;
            t.rand_streak = (t.rand_streak + 1).min(16);
            t.mode = AccessMode::RandomScrub;
            t.epoch += 1;
            t.last_tick = tick;
            self.epochs.insert(t.stream_id, t.epoch);
            return Some((*t, true));
        }

        if bucket.len() < MAX_PLAYHEADS_PER_BUCKET {
            let stream_id = self.next_stream_id;
            self.next_stream_id += 1;
            let track = StreamTrack {
                stream_id,
                last_blk: cur_blk,
                dir: 1,
                streak: 0,
                rand_streak: 0,
                mode: if cur_blk == 0 { AccessMode::ColdStart } else { AccessMode::RandomScrub },
                epoch: 1,
                last_tick: tick,
            };
            self.epochs.insert(stream_id, 1);
            bucket.push(track);
            return Some((track, false));
        }

        let lru_idx = bucket
            .iter()
            .enumerate()
            .min_by_key(|(_, t)| t.last_tick)
            .map(|(i, _)| i)
            .unwrap_or(0);
        let t = &mut bucket[lru_idx];
        t.dir = if cur_blk > t.last_blk { 1 } else { -1 };
        t.last_blk = cur_blk;
        t.streak = 0;
        t.rand_streak = 1;
        t.mode = AccessMode::RandomScrub;
        t.epoch += 1;
        t.last_tick = tick;
        self.epochs.insert(t.stream_id, t.epoch);
        Some((*t, true))
    }

    pub fn is_current(&self, stream_id: u64, epoch: u64) -> bool {
        self.epochs.get(&stream_id).copied() == Some(epoch)
    }

    pub fn active_count(&self) -> usize {
        self.buckets.values().map(Vec::len).sum()
    }
}

struct BudgetState {
    active_decodes: usize,
    inflight_bytes: usize,
    peak_inflight_bytes: usize,
    demand_waiters: usize,
    waits: u64,
    shutdown: bool,
}

pub(crate) struct DecodeBudget {
    state: Mutex<BudgetState>,
    cv: Condvar,
    max_cores: usize,
    max_inflight_bytes: usize,
}

pub(crate) struct DecodePermit {
    budget: Arc<DecodeBudget>,
    bytes: usize,
}

impl Drop for DecodePermit {
    fn drop(&mut self) {
        let mut st = self.budget.state.lock().unwrap_or_else(|e| e.into_inner());
        st.active_decodes = st.active_decodes.saturating_sub(1);
        st.inflight_bytes = st.inflight_bytes.saturating_sub(self.bytes);
        self.budget.cv.notify_all();
    }
}

impl DecodeBudget {
    pub fn new(max_cores: usize, max_inflight_bytes: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(BudgetState {
                active_decodes: 0,
                inflight_bytes: 0,
                peak_inflight_bytes: 0,
                demand_waiters: 0,
                waits: 0,
                shutdown: false,
            }),
            cv: Condvar::new(),
            max_cores: max_cores.max(1),
            max_inflight_bytes: max_inflight_bytes.max(1024 * 1024),
        })
    }

    /// Reserves a decode core and in-flight RAM slot; demand reads preempt prefetch.
    pub fn acquire(self: &Arc<Self>, bytes: usize, from_prefetch: bool) -> Option<DecodePermit> {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if from_prefetch {
            if bytes > self.max_inflight_bytes {
                return None;
            }
            while !st.shutdown
                && (st.demand_waiters > 0
                    || st.active_decodes >= self.max_cores
                    || (st.active_decodes > 0 && st.inflight_bytes.saturating_add(bytes) > self.max_inflight_bytes))
            {
                st.waits += 1;
                st = self.cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            if st.shutdown {
                return None;
            }
        } else {
            let mut counted = false;
            while st.active_decodes > 0
                && (st.active_decodes >= self.max_cores
                    || st.inflight_bytes.saturating_add(bytes) > self.max_inflight_bytes)
            {
                if !counted {
                    st.demand_waiters += 1;
                    st.waits += 1;
                    counted = true;
                }
                st = self.cv.wait(st).unwrap_or_else(|e| e.into_inner());
            }
            if counted {
                st.demand_waiters -= 1;
            }
        }
        st.active_decodes += 1;
        st.inflight_bytes = st.inflight_bytes.saturating_add(bytes);
        st.peak_inflight_bytes = st.peak_inflight_bytes.max(st.inflight_bytes);
        Some(DecodePermit { budget: Arc::clone(self), bytes })
    }

    pub fn is_shutdown(&self) -> bool {
        self.state.lock().unwrap_or_else(|e| e.into_inner()).shutdown
    }

    pub fn shutdown(&self) {
        let mut st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        st.shutdown = true;
        self.cv.notify_all();
    }

    pub fn stats(&self) -> (u64, usize) {
        let st = self.state.lock().unwrap_or_else(|e| e.into_inner());
        (st.waits, st.peak_inflight_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::ALGO_MULTIPLANE;

    fn mk_rec(raw_len: u32, transform_id: u8, algo_id: u8) -> BlockRecord {
        BlockRecord { offset: 0, raw_len, comp_len: raw_len / 2, xxh64: 0, transform_id, algo_id }
    }

    #[test]
    fn test_effective_buffer_target_lossy_and_broad_media() {
        let mib = 1024 * 1024;
        let cache = 1024 * mib;
        let v_ll = mk_rec(96 * mib as u32, TRANSFORM_VIDEO_MEDIA, ALGO_MULTIPLANE);
        let v_ls = mk_rec(96 * mib as u32, TRANSFORM_VIDEO_MEDIA, ALGO_LOSSY);
        assert_eq!(effective_buffer_target(None, cache, &v_ll), 288 * mib);
        assert_eq!(effective_buffer_target(None, cache, &v_ls), 192 * mib);

        let img = mk_rec(12 * mib as u32, TRANSFORM_IMAGE_MEDIA, ALGO_LOSSY);
        let aud = mk_rec(10 * mib as u32, TRANSFORM_AUDIO_MEDIA, ALGO_MULTIPLANE);
        assert_eq!(effective_buffer_target(None, cache, &img), 48 * mib);
        assert_eq!(effective_buffer_target(None, cache, &aud), 40 * mib);
        assert_eq!(effective_buffer_target(Some(64 * mib), cache, &v_ls), 64 * mib);
    }
}
