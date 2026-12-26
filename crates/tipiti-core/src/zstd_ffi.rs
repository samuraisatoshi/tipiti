// Safe minimal wrapper around system libzstd C API.
use std::ffi::c_void;

pub const MAX_ZSTD_DECOMPRESS_BYTES: usize = 512 * 1024 * 1024;
const ZSTD_CONTENTSIZE_UNKNOWN: u64 = u64::MAX;
const ZSTD_CONTENTSIZE_ERROR: u64 = u64::MAX - 1;

unsafe extern "C" {
    fn ZSTD_compress(
        dst: *mut c_void,
        dst_capacity: usize,
        src: *const c_void,
        src_size: usize,
        compression_level: i32,
    ) -> usize;
    fn ZSTD_decompress(
        dst: *mut c_void,
        dst_capacity: usize,
        src: *const c_void,
        compressed_size: usize,
    ) -> usize;
    fn ZSTD_compressBound(src_size: usize) -> usize;
    fn ZSTD_getFrameContentSize(src: *const c_void, src_size: usize) -> u64;
    fn ZSTD_isError(code: usize) -> u32;
}

pub fn compress(src: &[u8], level: i32) -> Result<Vec<u8>, String> {
    let cap = unsafe { ZSTD_compressBound(src.len()) };
    let mut dst = vec![0u8; cap];
    let rc = unsafe {
        ZSTD_compress(
            dst.as_mut_ptr() as *mut c_void,
            cap,
            src.as_ptr() as *const c_void,
            src.len(),
            level,
        )
    };
    if unsafe { ZSTD_isError(rc) } != 0 {
        return Err(format!("zstd compress failed (code {rc})"));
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
    let mut dst = vec![0u8; expected_raw_len];
    let rc = unsafe {
        ZSTD_decompress(
            dst.as_mut_ptr() as *mut c_void,
            expected_raw_len,
            src.as_ptr() as *const c_void,
            src.len(),
        )
    };
    if unsafe { ZSTD_isError(rc) } != 0 {
        return Err(format!("zstd decompress failed (code {rc})"));
    }
    if rc != expected_raw_len {
        return Err(format!("zstd size mismatch: got {rc}, expected {expected_raw_len}"));
    }
    Ok(dst)
}
