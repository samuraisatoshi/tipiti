// Hardware abstraction layer: multi-core pool, OS RAM/disk probes, governor, and GPU offload.
pub mod governor;
pub mod gpu;
pub mod gpu_opencl;

pub use gpu::{
    DEDUP_SEED2, ProbeReport, cpu_dedup, cpu_split_bf16, cpu_split_byte_shuffle_2, cpu_xxh64,
    gpu_batch_dedup_keys, gpu_dedup_prefilter, gpu_dedup_prefilter_capped, gpu_split_bf16,
    gpu_split_byte_shuffle_2, probe,
};

use std::path::Path;
use std::thread;

pub fn available_cores() -> usize {
    governor::active_plan(&governor::UserLimits::default()).effective_threads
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
                        if let Some(item) = slot.take() {
                            out.push(f_ref(item));
                        }
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().expect("worker thread panicked")).collect()
    });

    chunks.into_iter().flatten().collect()
}

#[cfg(unix)]
unsafe extern "C" {
    fn tipiti_hw_total_ram_bytes() -> u64;
    fn tipiti_hw_available_ram_bytes() -> u64;
    fn tipiti_hw_load_avg_1m() -> f64;
    fn tipiti_hw_free_disk_bytes(path: *const std::ffi::c_char, out_bytes: *mut u64) -> i32;
    fn tipiti_hw_install_stop_handler();
    fn tipiti_hw_stop_requested() -> i32;
}

#[cfg(windows)]
mod win_os {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};

    #[repr(C)]
    struct MemoryStatusEx {
        dw_length: u32,
        dw_memory_load: u32,
        ull_total_phys: u64,
        ull_avail_phys: u64,
        ull_total_page_file: u64,
        ull_avail_page_file: u64,
        ull_total_virtual: u64,
        ull_avail_virtual: u64,
        ull_avail_extended_virtual: u64,
    }

    type HandlerRoutine = unsafe extern "system" fn(u32) -> i32;

    unsafe extern "system" {
        fn GlobalMemoryStatusEx(buf: *mut MemoryStatusEx) -> i32;
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            free_avail: *mut u64,
            total_bytes: *mut u64,
            total_free: *mut u64,
        ) -> i32;
        fn SetConsoleCtrlHandler(handler: Option<HandlerRoutine>, add: i32) -> i32;
    }

    static WIN_STOP: AtomicBool = AtomicBool::new(false);
    static WIN_INSTALLED: AtomicBool = AtomicBool::new(false);

    unsafe extern "system" fn ctrl_handler(_ctrl_type: u32) -> i32 {
        WIN_STOP.store(true, Ordering::SeqCst);
        1
    }

    pub fn install_stop_handler() {
        WIN_STOP.store(false, Ordering::SeqCst);
        if !WIN_INSTALLED.swap(true, Ordering::SeqCst) {
            unsafe {
                let _ = SetConsoleCtrlHandler(Some(ctrl_handler), 1);
            }
        }
    }

    pub fn stop_requested() -> bool {
        WIN_STOP.load(Ordering::SeqCst)
    }

    pub fn available_ram_bytes() -> u64 {
        let mut st = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 && st.ull_avail_phys > 0 {
            st.ull_avail_phys
        } else {
            0
        }
    }

    pub fn total_ram_bytes() -> u64 {
        let mut st = MemoryStatusEx {
            dw_length: std::mem::size_of::<MemoryStatusEx>() as u32,
            dw_memory_load: 0,
            ull_total_phys: 0,
            ull_avail_phys: 0,
            ull_total_page_file: 0,
            ull_avail_page_file: 0,
            ull_total_virtual: 0,
            ull_avail_virtual: 0,
            ull_avail_extended_virtual: 0,
        };
        if unsafe { GlobalMemoryStatusEx(&mut st) } != 0 && st.ull_total_phys > 0 {
            st.ull_total_phys
        } else {
            0
        }
    }

    pub fn free_disk_bytes(path: &Path) -> Result<u64, String> {
        let mut probe_path = if path.as_os_str().is_empty() {
            PathBuf::from(".")
        } else {
            path.to_path_buf()
        };
        while !probe_path.exists() || !probe_path.is_dir() {
            match probe_path.parent() {
                Some(p) if !p.as_os_str().is_empty() => probe_path = p.to_path_buf(),
                _ => {
                    probe_path = PathBuf::from(".");
                    break;
                }
            }
        }
        let mut wide: Vec<u16> = OsStr::new(&probe_path).encode_wide().collect();
        wide.push(0);
        let (mut avail, mut total, mut total_free) = (0u64, 0u64, 0u64);
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut total_free)
        };
        if ok == 0 {
            return Err(format!("GetDiskFreeSpaceExW failed for {}", probe_path.display()));
        }
        Ok(avail)
    }
}

pub fn install_stop_handler() {
    #[cfg(unix)]
    unsafe { tipiti_hw_install_stop_handler(); }
    #[cfg(windows)]
    win_os::install_stop_handler();
}

pub fn stop_requested() -> bool {
    #[cfg(unix)]
    { unsafe { tipiti_hw_stop_requested() != 0 } }
    #[cfg(windows)]
    { win_os::stop_requested() }
    #[cfg(not(any(unix, windows)))]
    { false }
}

/// Returns total physical RAM in bytes (fallback 4 GiB if unavailable).
pub fn total_ram_bytes() -> u64 {
    #[cfg(unix)]
    {
        let v = unsafe { tipiti_hw_total_ram_bytes() };
        if v > 0 { return v; }
    }
    #[cfg(windows)]
    {
        let v = win_os::total_ram_bytes();
        if v > 0 { return v; }
    }
    4u64 * 1024 * 1024 * 1024
}

/// Returns live available RAM in bytes (prefers Linux /proc/meminfo MemAvailable).
pub fn available_ram_bytes() -> u64 {
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = std::fs::read_to_string("/proc/meminfo")
            && let Some(bytes) = governor::parse_meminfo_available(&text)
        {
            return bytes;
        }
    }
    #[cfg(unix)]
    {
        let v = unsafe { tipiti_hw_available_ram_bytes() };
        if v > 0 { return v; }
    }
    #[cfg(windows)]
    {
        let v = win_os::available_ram_bytes();
        if v > 0 { return v; }
    }
    total_ram_bytes() / 2
}

/// Returns 1-minute OS load average when supported by the host OS.
pub fn load_avg_1m() -> Option<f64> {
    #[cfg(unix)]
    {
        let v = unsafe { tipiti_hw_load_avg_1m() };
        if v >= 0.0 && v.is_finite() { Some(v) } else { None }
    }
    #[cfg(not(unix))]
    { None }
}

/// Returns free disk bytes on the filesystem containing `path` (walks up to nearest ancestor).
pub fn free_disk_bytes(path: &Path) -> Result<u64, String> {
    #[cfg(unix)]
    {
        use std::ffi::CString;
        let mut probe_path = if path.as_os_str().is_empty() {
            std::path::PathBuf::from(".")
        } else {
            path.to_path_buf()
        };
        while !probe_path.exists() {
            match probe_path.parent() {
                Some(p) if !p.as_os_str().is_empty() => probe_path = p.to_path_buf(),
                _ => {
                    probe_path = std::path::PathBuf::from(".");
                    break;
                }
            }
        }
        let cpath = CString::new(probe_path.to_string_lossy().as_bytes())
            .map_err(|_| "path contains NUL byte".to_string())?;
        let mut out = 0u64;
        let rc = unsafe { tipiti_hw_free_disk_bytes(cpath.as_ptr(), &mut out) };
        if rc != 0 {
            return Err(format!("statvfs failed for {} (rc={rc})", probe_path.display()));
        }
        Ok(out)
    }
    #[cfg(windows)]
    { win_os::free_disk_bytes(path) }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err("free disk probe not implemented on this OS".into())
    }
}

/// Verifies `free >= needed_bytes + headroom_bytes` before large writes.
pub fn check_disk_headroom(path: &Path, needed_bytes: u64, headroom_bytes: u64) -> Result<(), String> {
    let free = free_disk_bytes(path)?;
    let required = needed_bytes.saturating_add(headroom_bytes);
    if free < required {
        return Err(format!(
            "insufficient free disk space on {}: free {} B < needed {} B + headroom {} B (disk headroom guard)",
            path.display(), free, needed_bytes, headroom_bytes
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ram_and_disk_probes() {
        let ram = total_ram_bytes();
        assert!(ram >= 128 * 1024 * 1024, "unexpected RAM {ram}");
        let tmp = std::env::temp_dir();
        let free = free_disk_bytes(&tmp.join("tipiti-nonexistent-file-check.tipiti")).unwrap();
        assert!(free > 0, "expected positive free disk bytes");
        assert!(check_disk_headroom(&tmp, 1024, u64::MAX / 2).is_err());
    }
}

