// Safe minimal wrapper around system libzstd C API.
use std::ffi::c_void;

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
