// Hardware abstraction layer: multi-core CPU worker pool and Metal 4 zero-copy auto-probe.
use std::thread;

#[derive(Debug, Clone)]
pub struct ProbeReport {
    pub cpu_cores: usize,
    pub gpu_name: Option<String>,
    pub unified_memory: bool,
    pub dedup_bytes: usize,
    pub dedup_cpu_ms: f64,
    pub dedup_gpu_ms: Option<f64>,
    pub dedup_parity_ok: bool,
    pub use_gpu_for_dedup: bool,
}

pub fn available_cores() -> usize {
    thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Maps `items` across up to `max_threads` worker threads preserving output order.
pub fn parallel_map<T, R, F>(items: Vec<T>, max_threads: usize, f: F) -> Vec<R>
where
    T: Send,
    R: Send,
    F: Fn(T) -> R + Sync,
{
    let n = items.len();
    if n <= 1 || max_threads <= 1 {
        return items.into_iter().map(f).collect();
    }
    let workers = max_threads.min(n);
    let mut slots: Vec<Option<T>> = items.into_iter().map(Some).collect();
    let chunk_size = n.div_ceil(workers);
    let f_ref = &f;

    let chunks: Vec<Vec<R>> = thread::scope(|s| {
        let handles: Vec<_> = slots
            .chunks_mut(chunk_size)
            .map(|chunk| {
                s.spawn(move || {
                    let mut out = Vec::with_capacity(chunk.len());
                    for slot in chunk.iter_mut() {
                        out.push(f_ref(slot.take().unwrap()));
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("worker thread panicked")).collect()
    });

    chunks.into_iter().flatten().collect()
}

fn cpu_dedup(words: &[u32], out: &mut [u32], threads: usize) {
    let nchunks = out.len();
    let chunk = nchunks.div_ceil(threads);
    thread::scope(|s| {
        for (ti, oslice) in out.chunks_mut(chunk).enumerate() {
            let start = ti * chunk;
            let src = &words[start * 64..(start + oslice.len()) * 64];
            s.spawn(move || {
                for (k, o) in oslice.iter_mut().enumerate() {
                    let w = &src[k * 64..(k + 1) * 64];
                    let mut h: u32 = 0x811c_9dc5;
                    for &x in w {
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

#[cfg(target_os = "macos")]
unsafe extern "C" {
    fn tarl_hw_metal_probe(
        name_buf: *mut std::ffi::c_char,
        name_cap: usize,
        unified_mem: *mut u32,
        in_ptr: *const u32,
        in_len: usize,
        out_ptr: *mut u32,
        nchunks: u32,
        gpu_ms_out: *mut f64,
    ) -> i32;
    fn posix_memalign(memptr: *mut *mut std::ffi::c_void, alignment: usize, size: usize) -> i32;
    fn free(ptr: *mut std::ffi::c_void);
}

#[cfg(target_os = "macos")]
pub fn probe() -> ProbeReport {
    use std::ffi::{CStr, c_char, c_void};
    use std::time::Instant;

    let cores = available_cores();
    let bytes = 64 * 1024 * 1024usize; // 64 MiB zero-copy probe
    let nchunks = (bytes / 256) as u32;

    let mut raw_in: *mut c_void = std::ptr::null_mut();
    let mut raw_out_gpu: *mut c_void = std::ptr::null_mut();
    assert_eq!(unsafe { posix_memalign(&mut raw_in, 16384, bytes) }, 0);
    let out_bytes = (((nchunks as usize) * 4) + 16383) & !16383;
    assert_eq!(unsafe { posix_memalign(&mut raw_out_gpu, 16384, out_bytes) }, 0);

    let words = unsafe { std::slice::from_raw_parts_mut(raw_in as *mut u32, bytes / 4) };
    for (i, w) in words.iter_mut().enumerate() {
        *w = (i as u32).wrapping_mul(0x9E37_79B9) ^ 0xA5A5_5A5A;
    }
    let mut cpu_out = vec![0u32; nchunks as usize];
    let t0 = Instant::now();
    cpu_dedup(words, &mut cpu_out, cores);
    let cpu_ms = t0.elapsed().as_secs_f64() * 1000.0;

    let mut name_buf = [0u8; 128];
    let mut unified: u32 = 0;
    let mut gpu_ms: f64 = 0.0;
    let rc = unsafe {
        tarl_hw_metal_probe(
            name_buf.as_mut_ptr() as *mut c_char,
            name_buf.len(),
            &mut unified,
            raw_in as *const u32,
            bytes,
            raw_out_gpu as *mut u32,
            nchunks,
            &mut gpu_ms,
        )
    };

    let (gpu_name, gpu_ms_opt, parity_ok) = if rc == 0 {
        let nm = unsafe { CStr::from_ptr(name_buf.as_ptr() as *const c_char) }
            .to_string_lossy()
            .into_owned();
        let gpu_slice = unsafe { std::slice::from_raw_parts(raw_out_gpu as *const u32, nchunks as usize) };
        let ok = gpu_slice == cpu_out.as_slice();
        (Some(nm), Some(gpu_ms), ok)
    } else {
        (None, None, false)
    };

    unsafe {
        free(raw_in);
        free(raw_out_gpu);
    }

    let use_gpu = parity_ok && gpu_ms_opt.is_some_and(|g| g < cpu_ms);
    ProbeReport {
        cpu_cores: cores,
        gpu_name,
        unified_memory: unified != 0,
        dedup_bytes: bytes,
        dedup_cpu_ms: cpu_ms,
        dedup_gpu_ms: gpu_ms_opt,
        dedup_parity_ok: parity_ok,
        use_gpu_for_dedup: use_gpu,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn probe() -> ProbeReport {
    ProbeReport {
        cpu_cores: available_cores(),
        gpu_name: None,
        unified_memory: false,
        dedup_bytes: 0,
        dedup_cpu_ms: 0.0,
        dedup_gpu_ms: None,
        dedup_parity_ok: false,
        use_gpu_for_dedup: false,
    }
}
