// Safe minimal wrapper around system libzstd C API (including CCtx/DCtx ultra controls).
use std::ffi::c_void;

pub const MAX_ZSTD_DECOMPRESS_BYTES: usize = 512 * 1024 * 1024;
const ZSTD_CONTENTSIZE_UNKNOWN: u64 = u64::MAX;
const ZSTD_CONTENTSIZE_ERROR: u64 = u64::MAX - 1;
const ZSTD_C_COMPRESSION_LEVEL: i32 = 100;
const ZSTD_C_WINDOW_LOG: i32 = 101;
const ZSTD_C_ENABLE_LDM: i32 = 160;
const ZSTD_D_WINDOW_LOG_MAX: i32 = 100;
const ULTRA_WINDOW_LOG_MAX: i32 = 27;

enum ZstdCCtx {}
enum ZstdDCtx {}

unsafe extern "C" {
    fn ZSTD_compress(dst: *mut c_void, dst_cap: usize, src: *const c_void, src_size: usize, level: i32) -> usize;
    fn ZSTD_compressBound(src_size: usize) -> usize;
    fn ZSTD_getFrameContentSize(src: *const c_void, src_size: usize) -> u64;
    fn ZSTD_isError(code: usize) -> u32;
    fn ZSTD_createCCtx() -> *mut ZstdCCtx;
    fn ZSTD_freeCCtx(cctx: *mut ZstdCCtx) -> usize;
    fn ZSTD_CCtx_setParameter(cctx: *mut ZstdCCtx, param: i32, value: i32) -> usize;
    fn ZSTD_compress2(cctx: *mut ZstdCCtx, dst: *mut c_void, dst_cap: usize, src: *const c_void, src_size: usize) -> usize;
    fn ZSTD_createDCtx() -> *mut ZstdDCtx;
    fn ZSTD_freeDCtx(dctx: *mut ZstdDCtx) -> usize;
    fn ZSTD_DCtx_setParameter(dctx: *mut ZstdDCtx, param: i32, value: i32) -> usize;
    fn ZSTD_decompressDCtx(dctx: *mut ZstdDCtx, dst: *mut c_void, dst_cap: usize, src: *const c_void, src_size: usize) -> usize;
}

struct CCtxGuard(*mut ZstdCCtx);
impl Drop for CCtxGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { ZSTD_freeCCtx(self.0); }
        }
    }
}

struct DCtxGuard(*mut ZstdDCtx);
impl Drop for DCtxGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { ZSTD_freeDCtx(self.0); }
        }
    }
}

pub fn compress(src: &[u8], level: i32) -> Result<Vec<u8>, String> {
    let cap = unsafe { ZSTD_compressBound(src.len()) };
    let mut dst = vec![0u8; cap];
    let rc = unsafe {
        ZSTD_compress(dst.as_mut_ptr() as *mut c_void, cap, src.as_ptr() as *const c_void, src.len(), level)
    };
    if unsafe { ZSTD_isError(rc) } != 0 {
        return Err(format!("zstd compress failed (code {rc})"));
    }
    dst.truncate(rc);
    Ok(dst)
}

pub fn compress_ultra(src: &[u8], level: i32, window_log: i32, enable_ldm: bool) -> Result<Vec<u8>, String> {
    let ctx = CCtxGuard(unsafe { ZSTD_createCCtx() });
    if ctx.0.is_null() {
        return Err("ZSTD_createCCtx failed".into());
    }
    let lv = level.clamp(1, 22);
    let rc_lv = unsafe { ZSTD_CCtx_setParameter(ctx.0, ZSTD_C_COMPRESSION_LEVEL, lv) };
    if unsafe { ZSTD_isError(rc_lv) } != 0 {
        return Err(format!("zstd set level failed (code {rc_lv})"));
    }
    if window_log > 0 {
        let wl = window_log.clamp(10, ULTRA_WINDOW_LOG_MAX);
        let rc_w = unsafe { ZSTD_CCtx_setParameter(ctx.0, ZSTD_C_WINDOW_LOG, wl) };
        if unsafe { ZSTD_isError(rc_w) } != 0 {
            return Err(format!("zstd set windowLog failed (code {rc_w})"));
        }
    }
    if enable_ldm {
        let rc_l = unsafe { ZSTD_CCtx_setParameter(ctx.0, ZSTD_C_ENABLE_LDM, 1) };
        if unsafe { ZSTD_isError(rc_l) } != 0 {
            return Err(format!("zstd enable LDM failed (code {rc_l})"));
        }
    }
    let cap = unsafe { ZSTD_compressBound(src.len()) };
    let mut dst = vec![0u8; cap];
    let rc = unsafe {
        ZSTD_compress2(ctx.0, dst.as_mut_ptr() as *mut c_void, cap, src.as_ptr() as *const c_void, src.len())
    };
    if unsafe { ZSTD_isError(rc) } != 0 {
        return Err(format!("zstd compress2 failed (code {rc})"));
    }
    dst.truncate(rc);
    Ok(dst)
}

pub fn decompress(src: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if expected_raw_len > MAX_ZSTD_DECOMPRESS_BYTES {
        return Err(format!("zstd expected size {expected_raw_len} exceeds limit"));
    }
    if expected_raw_len > 0 && src.len() < 4 {
        return Err("truncated zstd frame".into());
    }
    let fcs = unsafe { ZSTD_getFrameContentSize(src.as_ptr() as *const c_void, src.len()) };
    if fcs == ZSTD_CONTENTSIZE_ERROR {
        return Err("invalid zstd frame header".into());
    }
    if fcs != ZSTD_CONTENTSIZE_UNKNOWN && fcs != expected_raw_len as u64 {
        return Err(format!("zstd frame size mismatch: header {fcs}, expected {expected_raw_len}"));
    }
    let dctx = DCtxGuard(unsafe { ZSTD_createDCtx() });
    if dctx.0.is_null() {
        return Err("ZSTD_createDCtx failed".into());
    }
    let rc_w = unsafe { ZSTD_DCtx_setParameter(dctx.0, ZSTD_D_WINDOW_LOG_MAX, ULTRA_WINDOW_LOG_MAX) };
    if unsafe { ZSTD_isError(rc_w) } != 0 {
        return Err(format!("zstd set windowLogMax failed (code {rc_w})"));
    }
    let mut dst = vec![0u8; expected_raw_len];
    let rc = unsafe {
        ZSTD_decompressDCtx(dctx.0, dst.as_mut_ptr() as *mut c_void, expected_raw_len, src.as_ptr() as *const c_void, src.len())
    };
    if unsafe { ZSTD_isError(rc) } != 0 {
        return Err(format!("zstd decompress failed (code {rc})"));
    }
    if rc != expected_raw_len {
        return Err(format!("zstd size mismatch: got {rc}, expected {expected_raw_len}"));
    }
    Ok(dst)
}

