// GPU compute probe and budget-guarded offload (Metal 4 on macOS; CPU fallback elsewhere).
use std::sync::OnceLock;
use std::thread;

pub const DEDUP_SEED2: u64 = 0x9E37_79B9_7F4A_7C15;
const XXH64_P1: u64 = 0x9E37_79B1_85EB_CA87;
const XXH64_P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
const XXH64_P3: u64 = 0x1656_67B1_9E37_79F9;
const XXH64_P4: u64 = 0x85EB_CA77_C2B2_AE63;
const XXH64_P5: u64 = 0x27D4_EB2F_1656_67C5;
const MIN_GPU_DEDUP_BYTES: usize = 16 * 1024 * 1024;
const MIN_GPU_HASH_BYTES: usize = 8 * 1024 * 1024;
const MIN_GPU_TRANSFORM_BYTES: usize = 8 * 1024 * 1024;
pub type DedupKeyTuple = (u64, u64, u32);

#[derive(Debug, Clone)]
pub struct ProbeReport {
    pub cpu_cores: usize,
    pub gpu_backend: &'static str,
    pub gpu_name: Option<String>,
    pub unified_memory: bool,
    pub gpu_max_working_set: u64,
    pub dedup_bytes: usize,
    pub dedup_cpu_ms: f64,
    pub dedup_gpu_ms: Option<f64>,
    pub dedup_parity_ok: bool,
    pub use_gpu_for_dedup: bool,
    pub batch_hash_bytes: usize,
    pub batch_hash_cpu_ms: f64,
    pub batch_hash_gpu_ms: Option<f64>,
    pub batch_hash_parity_ok: bool,
    pub use_gpu_for_hash: bool,
    pub transform_bytes: usize,
    pub transform_cpu_ms: f64,
    pub transform_gpu_ms: Option<f64>,
    pub transform_parity_ok: bool,
    pub use_gpu_for_transform: bool,
}

impl ProbeReport {
    pub fn cpu_only(cpu_cores: usize) -> Self {
        Self {
            cpu_cores,
            gpu_backend: "none",
            gpu_name: None,
            unified_memory: false,
            gpu_max_working_set: 0,
            dedup_bytes: 0,
            dedup_cpu_ms: 0.0,
            dedup_gpu_ms: None,
            dedup_parity_ok: false,
            use_gpu_for_dedup: false,
            batch_hash_bytes: 0,
            batch_hash_cpu_ms: 0.0,
            batch_hash_gpu_ms: None,
            batch_hash_parity_ok: false,
            use_gpu_for_hash: false,
            transform_bytes: 0,
            transform_cpu_ms: 0.0,
            transform_gpu_ms: None,
            transform_parity_ok: false,
            use_gpu_for_transform: false,
        }
    }
}

/// Checks `needed_bytes > 0 && max_gpu_mem > 0 && needed_bytes <= max_gpu_mem`.
pub fn check_gpu_budget(needed_bytes: usize, max_gpu_mem: u64) -> bool {
    needed_bytes > 0 && max_gpu_mem > 0 && (needed_bytes as u64) <= max_gpu_mem
}

/// Exact CPU XXH64 matching `tipiti-core::xxh64` for parity and fallback.
pub fn cpu_xxh64(data: &[u8], seed: u64) -> u64 {
    let rd64 = |off: usize| u64::from_le_bytes(data[off..off + 8].try_into().unwrap());
    let rd32 = |off: usize| u32::from_le_bytes(data[off..off + 4].try_into().unwrap());
    let round = |acc: u64, inp: u64| acc.wrapping_add(inp.wrapping_mul(XXH64_P2)).rotate_left(31).wrapping_mul(XXH64_P1);
    let merge = |acc: u64, val: u64| (acc ^ round(0, val)).wrapping_mul(XXH64_P1).wrapping_add(XXH64_P4);
    let len = data.len();
    let mut i = 0usize;
    let mut h = if len >= 32 {
        let mut v1 = seed.wrapping_add(XXH64_P1).wrapping_add(XXH64_P2);
        let mut v2 = seed.wrapping_add(XXH64_P2);
        let mut v3 = seed;
        let mut v4 = seed.wrapping_sub(XXH64_P1);
        while i + 32 <= len {
            v1 = round(v1, rd64(i));
            v2 = round(v2, rd64(i + 8));
            v3 = round(v3, rd64(i + 16));
            v4 = round(v4, rd64(i + 24));
            i += 32;
        }
        let mut a = v1.rotate_left(1).wrapping_add(v2.rotate_left(7))
            .wrapping_add(v3.rotate_left(12)).wrapping_add(v4.rotate_left(18));
        a = merge(a, v1);
        a = merge(a, v2);
        a = merge(a, v3);
        merge(a, v4)
    } else {
        seed.wrapping_add(XXH64_P5)
    };
    h = h.wrapping_add(len as u64);
    while i + 8 <= len {
        h = (h ^ round(0, rd64(i))).rotate_left(27).wrapping_mul(XXH64_P1).wrapping_add(XXH64_P4);
        i += 8;
    }
    if i + 4 <= len {
        h = (h ^ (rd32(i) as u64).wrapping_mul(XXH64_P1)).rotate_left(23).wrapping_mul(XXH64_P2).wrapping_add(XXH64_P3);
        i += 4;
    }
    while i < len {
        h = (h ^ (data[i] as u64).wrapping_mul(XXH64_P5)).rotate_left(11).wrapping_mul(XXH64_P1);
        i += 1;
    }
    h ^= h >> 33;
    h = h.wrapping_mul(XXH64_P2);
    h ^= h >> 29;
    h = h.wrapping_mul(XXH64_P3);
    h ^ (h >> 32)
}

pub fn cpu_dedup(words: &[u32], out: &mut [u32], threads: usize) {
    let chunk = out.len().div_ceil(threads.max(1));
    thread::scope(|s| {
        for (ti, oslice) in out.chunks_mut(chunk).enumerate() {
            let start = ti * chunk;
            let src = &words[start * 64..(start + oslice.len()) * 64];
            s.spawn(move || {
                for (k, o) in oslice.iter_mut().enumerate() {
                    let mut h: u32 = 0x811c_9dc5;
                    for &x in &src[k * 64..(k + 1) * 64] {
                        h = (h ^ x).wrapping_mul(0x0100_0193);
                        h = h.rotate_left(13).wrapping_add(0x9e37_79b9);
                        h ^= h >> 16;
                    }
                    *o = h;
                }
            });
        }
    });
}

pub fn cpu_split_bf16(data: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let n = data.len() / 2;
    let (mut exp, mut rest) = (vec![0u8; n], vec![0u8; n]);
    for i in 0..n {
        let r = u16::from_le_bytes([data[i * 2], data[i * 2 + 1]]).rotate_left(1);
        exp[i] = (r >> 8) as u8;
        rest[i] = r as u8;
    }
    (exp, rest)
}

pub fn cpu_split_byte_shuffle_2(data: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let n = data.len() / 2;
    let (mut p0, mut p1) = (vec![0u8; n], vec![0u8; n]);
    for i in 0..n {
        p0[i] = data[i * 2];
        p1[i] = data[i * 2 + 1];
    }
    (p0, p1)
}

fn cached_probe() -> &'static ProbeReport {
    static CACHED: OnceLock<ProbeReport> = OnceLock::new();
    CACHED.get_or_init(probe)
}

#[cfg(target_os = "macos")]
mod metal {
    use super::*;
    use std::ffi::{CStr, c_char, c_void};
    use std::time::Instant;

    unsafe extern "C" {
        fn tipiti_hw_metal_info(name_buf: *mut c_char, name_cap: usize, unified_mem: *mut u32, max_ws: *mut u64) -> i32;
        fn tipiti_hw_metal_dedup(in_ptr: *const u32, in_len: usize, out_ptr: *mut u32, nchunks: u32, timed_runs: i32, gpu_ms_out: *mut f64) -> i32;
        fn tipiti_hw_metal_batch_xxh64(
            flat_ptr: *const u8, flat_len: usize, offs_ptr: *const u64, lens_ptr: *const u32,
            nblocks: u32, out_h1: *mut u64, out_h2: *mut u64, timed_runs: i32, gpu_ms_out: *mut f64,
        ) -> i32;
        fn tipiti_hw_metal_bf16_split(in_ptr: *const u8, in_len: usize, exp_ptr: *mut u8, rest_ptr: *mut u8, nelems: u32, timed_runs: i32, gpu_ms_out: *mut f64) -> i32;
        fn tipiti_hw_metal_shuffle2_split(in_ptr: *const u8, in_len: usize, p0_ptr: *mut u8, p1_ptr: *mut u8, nelems: u32, timed_runs: i32, gpu_ms_out: *mut f64) -> i32;
        fn posix_memalign(memptr: *mut *mut c_void, alignment: usize, size: usize) -> i32;
        fn free(ptr: *mut c_void);
    }

    struct AlignedBuf { ptr: *mut c_void, len: usize }
    impl AlignedBuf {
        fn new(min_bytes: usize) -> Option<Self> {
            let len = (min_bytes.max(1) + 16383) & !16383;
            let mut ptr: *mut c_void = std::ptr::null_mut();
            if unsafe { posix_memalign(&mut ptr, 16384, len) } != 0 { return None; }
            Some(Self { ptr, len })
        }
        fn as_mut_slice(&mut self) -> &mut [u8] {
            unsafe { std::slice::from_raw_parts_mut(self.ptr as *mut u8, self.len) }
        }
        fn as_slice(&self) -> &[u8] {
            unsafe { std::slice::from_raw_parts(self.ptr as *const u8, self.len) }
        }
    }
    impl Drop for AlignedBuf {
        fn drop(&mut self) { unsafe { free(self.ptr); } }
    }

    pub fn info() -> Option<(String, bool, u64)> {
        let mut buf = [0u8; 128];
        let (mut unified, mut max_ws) = (0u32, 0u64);
        let rc = unsafe { tipiti_hw_metal_info(buf.as_mut_ptr() as *mut c_char, buf.len(), &mut unified, &mut max_ws) };
        if rc != 0 { return None; }
        let name = unsafe { CStr::from_ptr(buf.as_ptr() as *const c_char) }.to_string_lossy().into_owned();
        Some((name, unified != 0, max_ws))
    }

    pub fn run_dedup(data: &[u8], timed_runs: i32) -> Option<(Vec<u32>, f64)> {
        let nchunks = (data.len() / 256) as u32;
        if nchunks == 0 { return None; }
        let mut b_in = AlignedBuf::new(data.len())?;
        b_in.as_mut_slice()[..data.len()].copy_from_slice(data);
        if b_in.len > data.len() { b_in.as_mut_slice()[data.len()..].fill(0); }
        let b_out = AlignedBuf::new(nchunks as usize * 4)?;
        let mut ms = 0.0f64;
        let rc = unsafe {
            tipiti_hw_metal_dedup(b_in.ptr as *const u32, b_in.len, b_out.ptr as *mut u32, nchunks, timed_runs, &mut ms)
        };
        if rc != 0 { return None; }
        let s = unsafe { std::slice::from_raw_parts(b_out.ptr as *const u32, nchunks as usize) };
        Some((s.to_vec(), ms))
    }

    pub fn run_batch_xxh64(blocks: &[Vec<u8>], timed_runs: i32) -> Option<(Vec<DedupKeyTuple>, f64)> {
        if blocks.is_empty() { return Some((Vec::new(), 0.0)); }
        let total: usize = blocks.iter().map(|b| b.len()).sum();
        let mut b_flat = AlignedBuf::new(total)?;
        let mut offs = Vec::with_capacity(blocks.len());
        let mut lens = Vec::with_capacity(blocks.len());
        let mut cur = 0usize;
        let dst = b_flat.as_mut_slice();
        for b in blocks {
            offs.push(cur as u64);
            lens.push(b.len() as u32);
            dst[cur..cur + b.len()].copy_from_slice(b);
            cur += b.len();
        }
        let (mut h1, mut h2) = (vec![0u64; blocks.len()], vec![0u64; blocks.len()]);
        let mut ms = 0.0f64;
        let rc = unsafe {
            tipiti_hw_metal_batch_xxh64(
                b_flat.ptr as *const u8, b_flat.len, offs.as_ptr(), lens.as_ptr(),
                blocks.len() as u32, h1.as_mut_ptr(), h2.as_mut_ptr(), timed_runs, &mut ms,
            )
        };
        if rc != 0 { return None; }
        let out = (0..blocks.len()).map(|i| (h1[i], h2[i], lens[i])).collect();
        Some((out, ms))
    }

    pub fn run_split2(data: &[u8], bf16: bool, timed_runs: i32) -> Option<(Vec<u8>, Vec<u8>, f64)> {
        let nelems = data.len() / 2;
        if nelems == 0 { return Some((Vec::new(), Vec::new(), 0.0)); }
        let mut b_in = AlignedBuf::new(data.len())?;
        b_in.as_mut_slice()[..data.len()].copy_from_slice(data);
        let b_p0 = AlignedBuf::new(nelems)?;
        let b_p1 = AlignedBuf::new(nelems)?;
        let mut ms = 0.0f64;
        let rc = unsafe {
            if bf16 {
                tipiti_hw_metal_bf16_split(b_in.ptr as *const u8, b_in.len, b_p0.ptr as *mut u8, b_p1.ptr as *mut u8, nelems as u32, timed_runs, &mut ms)
            } else {
                tipiti_hw_metal_shuffle2_split(b_in.ptr as *const u8, b_in.len, b_p0.ptr as *mut u8, b_p1.ptr as *mut u8, nelems as u32, timed_runs, &mut ms)
            }
        };
        if rc != 0 { return None; }
        Some((b_p0.as_slice()[..nelems].to_vec(), b_p1.as_slice()[..nelems].to_vec(), ms))
    }

    pub fn probe_metal(cores: usize) -> ProbeReport {
        let mut rep = ProbeReport::cpu_only(cores);
        let Some((name, unified, max_ws)) = info() else { return rep; };
        rep.gpu_backend = "metal4";
        rep.gpu_name = Some(name);
        rep.unified_memory = unified;
        rep.gpu_max_working_set = max_ws;

        // 1. Dedup prefilter (64 MiB)
        let d_bytes = 64 * 1024 * 1024usize;
        let mut d_in = vec![0u8; d_bytes];
        for (i, ch) in d_in.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *ch = ((i as u32).wrapping_mul(0x9E37_79B9) ^ 0xA5A5_5A5A).to_le_bytes();
        }
        let d_words: Vec<u32> = d_in.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        let mut cpu_out = vec![0u32; d_bytes / 256];
        let t0 = Instant::now();
        cpu_dedup(&d_words, &mut cpu_out, cores);
        let d_cpu_ms = t0.elapsed().as_secs_f64() * 1000.0;
        rep.dedup_bytes = d_bytes;
        rep.dedup_cpu_ms = d_cpu_ms;
        if let Some((gpu_out, g_ms)) = run_dedup(&d_in, 3) {
            rep.dedup_gpu_ms = Some(g_ms);
            rep.dedup_parity_ok = gpu_out == cpu_out;
            rep.use_gpu_for_dedup = rep.dedup_parity_ok && g_ms < d_cpu_ms;
        }
        drop(d_words);

        // 2. Batch XXH64 (64 x 1 MiB blocks)
        let blocks: Vec<Vec<u8>> = (0..64).map(|b| {
            let mut v = d_in[b * 1024 * 1024..(b + 1) * 1024 * 1024].to_vec();
            v[0] = b as u8;
            v
        }).collect();
        let t1 = Instant::now();
        let cpu_h: Vec<(u64, u64, u32)> = crate::parallel_map(blocks.clone(), cores, |blk| {
            (cpu_xxh64(&blk, 0), cpu_xxh64(&blk, DEDUP_SEED2), blk.len() as u32)
        });
        let h_cpu_ms = t1.elapsed().as_secs_f64() * 1000.0;
        rep.batch_hash_bytes = d_bytes;
        rep.batch_hash_cpu_ms = h_cpu_ms;
        if let Some((gpu_h, g_ms)) = run_batch_xxh64(&blocks, 3) {
            rep.batch_hash_gpu_ms = Some(g_ms);
            rep.batch_hash_parity_ok = gpu_h == cpu_h;
            rep.use_gpu_for_hash = rep.batch_hash_parity_ok && g_ms < h_cpu_ms;
        }

        // 3. BF16 byte-plane transform (32 MiB)
        let t_bytes = 32 * 1024 * 1024usize;
        let t_in = &d_in[..t_bytes];
        let t2 = Instant::now();
        let (ce, cr) = cpu_split_bf16(t_in);
        let t_cpu_ms = t2.elapsed().as_secs_f64() * 1000.0;
        rep.transform_bytes = t_bytes;
        rep.transform_cpu_ms = t_cpu_ms;
        if let Some((ge, gr, g_ms)) = run_split2(t_in, true, 3) {
            rep.transform_gpu_ms = Some(g_ms);
            rep.transform_parity_ok = ge == ce && gr == cr;
            rep.use_gpu_for_transform = rep.transform_parity_ok && g_ms < t_cpu_ms;
        }
        rep
    }
}

pub fn probe() -> ProbeReport {
    #[cfg(target_os = "macos")]
    { metal::probe_metal(crate::available_cores()) }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    { crate::gpu_opencl::probe_opencl(crate::available_cores()) }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    { ProbeReport::cpu_only(crate::available_cores()) }
}

/// Optional GPU zero-copy chunk pre-hash (legacy uncapped wrapper).
pub fn gpu_dedup_prefilter(data: &[u8]) -> Option<Vec<u32>> {
    let lim = crate::governor::active_plan(&crate::governor::UserLimits::default()).effective_gpu_mem;
    gpu_dedup_prefilter_capped(data, lim)
}

/// Budget-guarded GPU zero-copy chunk pre-hash for buffers >= 16 MiB.
pub fn gpu_dedup_prefilter_capped(data: &[u8], max_gpu_mem: u64) -> Option<Vec<u32>> {
    let needed = data.len().saturating_add((data.len() / 256) * 4);
    if data.len() < MIN_GPU_DEDUP_BYTES || !check_gpu_budget(needed, max_gpu_mem) { return None; }
    #[cfg(target_os = "macos")]
    {
        if !cached_probe().dedup_parity_ok { return None; }
        metal::run_dedup(data, 1).map(|(v, _)| v)
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        if !cached_probe().use_gpu_for_dedup { return None; }
        crate::gpu_opencl::run_dedup(data, max_gpu_mem).map(|(v, _)| v)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    { let _ = cached_probe(); None }
}

/// Budget-guarded GPU batch XXH64 dedup keys `(h1, h2, raw_len)`.
pub fn gpu_batch_dedup_keys(blocks: &[Vec<u8>], max_gpu_mem: u64) -> Option<Vec<DedupKeyTuple>> {
    let total: usize = blocks.iter().map(|b| b.len()).sum();
    let needed = total.saturating_add(blocks.len() * 32);
    if blocks.len() < 4 || total < MIN_GPU_HASH_BYTES || !check_gpu_budget(needed, max_gpu_mem) { return None; }
    #[cfg(target_os = "macos")]
    {
        if !cached_probe().use_gpu_for_hash { return None; }
        metal::run_batch_xxh64(blocks, 1).map(|(v, _)| v)
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        if !cached_probe().use_gpu_for_hash { return None; }
        crate::gpu_opencl::run_batch_xxh64(blocks, max_gpu_mem).map(|(v, _)| v)
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    { let _ = cached_probe(); None }
}

/// Budget-guarded GPU BF16 byte-plane split with automatic CPU fallback.
pub fn gpu_split_bf16(data: &[u8], max_gpu_mem: u64) -> Option<(Vec<u8>, Vec<u8>)> {
    if data.len() < MIN_GPU_TRANSFORM_BYTES || !check_gpu_budget(data.len().saturating_mul(2), max_gpu_mem) { return None; }
    #[cfg(target_os = "macos")]
    {
        if !cached_probe().use_gpu_for_transform { return None; }
        metal::run_split2(data, true, 1).map(|(a, b, _)| (a, b))
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    {
        if !cached_probe().use_gpu_for_transform { return None; }
        crate::gpu_opencl::run_bf16_split(data, max_gpu_mem).map(|(a, b, _)| (a, b))
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    { let _ = cached_probe(); None }
}

/// Budget-guarded GPU 2-byte shuffle split with automatic CPU fallback.
pub fn gpu_split_byte_shuffle_2(data: &[u8], max_gpu_mem: u64) -> Option<(Vec<u8>, Vec<u8>)> {
    if data.len() < MIN_GPU_TRANSFORM_BYTES || !check_gpu_budget(data.len().saturating_mul(2), max_gpu_mem) { return None; }
    #[cfg(target_os = "macos")]
    {
        if !cached_probe().use_gpu_for_transform { return None; }
        metal::run_split2(data, false, 1).map(|(a, b, _)| (a, b))
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = cached_probe(); None }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_guard_enforces_zero_and_overflow() {
        assert!(!check_gpu_budget(0, 64 * 1024 * 1024));
        assert!(!check_gpu_budget(1024, 0));
        assert!(!check_gpu_budget(1025, 1024));
        assert!(check_gpu_budget(1024, 1024));
        assert!(gpu_dedup_prefilter_capped(&vec![0u8; 16 * 1024 * 1024], 0).is_none());
        assert!(gpu_batch_dedup_keys(&vec![vec![1u8; 2 * 1024 * 1024]; 4], 1024).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn metal_xxh64_and_byte_planes_match_cpu_bit_exact() {
        let sizes = [0usize, 1, 7, 17, 31, 32, 33, 4096, 65_537];
        let blocks: Vec<Vec<u8>> = sizes.iter().enumerate().map(|(bi, &sz)| {
            (0..sz).map(|i| ((i.wrapping_mul(131) + bi * 17) & 0xFF) as u8).collect()
        }).collect();
        let cpu_h: Vec<(u64, u64, u32)> = blocks.iter()
            .map(|b| (cpu_xxh64(b, 0), cpu_xxh64(b, DEDUP_SEED2), b.len() as u32)).collect();
        let (gpu_h, _) = metal::run_batch_xxh64(&blocks, 1).expect("metal batch xxh64");
        assert_eq!(gpu_h, cpu_h);

        let raw: Vec<u8> = (0..131_072).map(|i| ((i * 73 + 19) & 0xFF) as u8).collect();
        let (ce, cr) = cpu_split_bf16(&raw);
        let (ge, gr, _) = metal::run_split2(&raw, true, 1).expect("metal bf16");
        assert_eq!((ge, gr), (ce, cr));

        let (cp0, cp1) = cpu_split_byte_shuffle_2(&raw);
        let (gp0, gp1, _) = metal::run_split2(&raw, false, 1).expect("metal shuffle2");
        assert_eq!((gp0, gp1), (cp0, cp1));
    }

    #[test]
    fn probe_reports_parity_and_invariants() {
        let r = probe();
        assert!(r.cpu_cores >= 1);
        if r.use_gpu_for_dedup { assert!(r.dedup_parity_ok); }
        if r.use_gpu_for_hash { assert!(r.batch_hash_parity_ok); }
        if r.use_gpu_for_transform { assert!(r.transform_parity_ok); }
    }
}

