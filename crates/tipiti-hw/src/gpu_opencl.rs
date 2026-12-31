// Zero-crate runtime-loaded OpenCL 1.2 GPU compute probe and offload (Linux & Windows).
#![allow(non_camel_case_types, dead_code)]

use crate::gpu::{DedupKeyTuple, ProbeReport, check_gpu_budget};
#[cfg(any(target_os = "linux", target_os = "windows"))]
use crate::gpu::{DEDUP_SEED2, cpu_dedup, cpu_split_bf16, cpu_xxh64};

pub const OPENCL_KERNELS_SRC: &str = r#"
static inline ulong rotl64(ulong x, uint r) { return (x << r) | (x >> (64u - r)); }
static inline ulong rd64_le(__global const uchar *p) {
    return ((ulong)p[0]) | ((ulong)p[1] << 8) | ((ulong)p[2] << 16) | ((ulong)p[3] << 24) |
           ((ulong)p[4] << 32) | ((ulong)p[5] << 40) | ((ulong)p[6] << 48) | ((ulong)p[7] << 56);
}
static inline uint rd32_le(__global const uchar *p) {
    return ((uint)p[0]) | ((uint)p[1] << 8) | ((uint)p[2] << 16) | ((uint)p[3] << 24);
}
static inline ulong xxh_round(ulong acc, ulong inp) {
    const ulong P1 = 0x9E3779B185EBCA87UL, P2 = 0xC2B2AE3D27D4EB4FUL;
    return rotl64(acc + inp * P2, 31u) * P1;
}
static inline ulong xxh_merge(ulong acc, ulong val) {
    const ulong P1 = 0x9E3779B185EBCA87UL, P4 = 0x85EBCA77C2B2AE63UL;
    return (acc ^ xxh_round(0UL, val)) * P1 + P4;
}
static ulong xxh64_one(__global const uchar *d, uint len, ulong seed) {
    const ulong P1 = 0x9E3779B185EBCA87UL, P2 = 0xC2B2AE3D27D4EB4FUL;
    const ulong P3 = 0x165667B19E3779F9UL, P4 = 0x85EBCA77C2B2AE63UL, P5 = 0x27D4EB2F165667C5UL;
    uint i = 0u; ulong h;
    if (len >= 32u) {
        ulong v1 = seed + P1 + P2, v2 = seed + P2, v3 = seed, v4 = seed - P1;
        while (i + 32u <= len) {
            v1 = xxh_round(v1, rd64_le(d + i)); v2 = xxh_round(v2, rd64_le(d + i + 8u));
            v3 = xxh_round(v3, rd64_le(d + i + 16u)); v4 = xxh_round(v4, rd64_le(d + i + 24u));
            i += 32u;
        }
        h = rotl64(v1, 1u) + rotl64(v2, 7u) + rotl64(v3, 12u) + rotl64(v4, 18u);
        h = xxh_merge(h, v1); h = xxh_merge(h, v2); h = xxh_merge(h, v3); h = xxh_merge(h, v4);
    } else { h = seed + P5; }
    h += (ulong)len;
    while (i + 8u <= len) { h = rotl64(h ^ xxh_round(0UL, rd64_le(d + i)), 27u) * P1 + P4; i += 8u; }
    if (i + 4u <= len) { h = rotl64(h ^ ((ulong)rd32_le(d + i) * P1), 23u) * P2 + P3; i += 4u; }
    while (i < len) { h = rotl64(h ^ ((ulong)d[i] * P5), 11u) * P1; i += 1u; }
    h ^= h >> 33u; h *= P2; h ^= h >> 29u; h *= P3; h ^= h >> 32u;
    return h;
}
__kernel void dedup_fp(__global const uint *in_w, __global uint *out_h, const uint nchunks) {
    uint gid = get_global_id(0);
    if (gid >= nchunks) return;
    __global const uint *w = in_w + ((ulong)gid * 64UL);
    uint h = 0x811c9dc5u;
    for (uint i = 0; i < 64u; ++i) {
        h = (h ^ w[i]) * 0x01000193u;
        h = ((h << 13u) | (h >> 19u)) + 0x9e3779b9u;
        h ^= (h >> 16);
    }
    out_h[gid] = h;
}
__kernel void batch_xxh64(__global const uchar *flat, __global const ulong *offs,
                          __global const uint *lens, __global ulong *out_h1,
                          __global ulong *out_h2, const uint nblocks) {
    uint gid = get_global_id(0);
    if (gid >= nblocks) return;
    __global const uchar *p = flat + offs[gid]; uint n = lens[gid];
    out_h1[gid] = xxh64_one(p, n, 0UL);
    out_h2[gid] = xxh64_one(p, n, 0x9E3779B97F4A7C15UL);
}
__kernel void bf16_split(__global const uchar *inp, __global uchar *exp_p,
                         __global uchar *rest_p, const uint nelems) {
    uint gid = get_global_id(0);
    if (gid >= nelems) return;
    ushort v = (ushort)inp[(ulong)gid * 2UL] | ((ushort)inp[(ulong)gid * 2UL + 1UL] << 8);
    ushort r = (ushort)((v << 1) | (v >> 15));
    exp_p[gid] = (uchar)(r >> 8);
    rest_p[gid] = (uchar)(r & 0xFFu);
}
"#;

/// Clamps requested GPU budget to device global memory and verifies sufficiency.
pub fn check_opencl_budget(needed_bytes: usize, max_gpu_mem: u64, dev_global_mem: u64) -> bool {
    let cap = if dev_global_mem > 0 { max_gpu_mem.min(dev_global_mem) } else { max_gpu_mem };
    check_gpu_budget(needed_bytes, cap)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
mod runtime {
    use super::*;
    use std::ffi::{CStr, CString, c_char, c_void};
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;

    type cl_int = i32;
    type cl_uint = u32;
    type cl_ulong = u64;
    type cl_platform_id = *mut c_void;
    type cl_device_id = *mut c_void;
    type cl_context = *mut c_void;
    type cl_command_queue = *mut c_void;
    type cl_program = *mut c_void;
    type cl_kernel = *mut c_void;
    type cl_mem = *mut c_void;
    type cl_event = *mut c_void;
    type cl_device_type = u64;
    type cl_mem_flags = u64;
    type cl_device_info = u32;

    const CL_SUCCESS: cl_int = 0;
    const CL_DEVICE_TYPE_GPU: cl_device_type = 1 << 2;
    const CL_DEVICE_NAME: cl_device_info = 0x102B;
    const CL_DEVICE_GLOBAL_MEM_SIZE: cl_device_info = 0x101F;
    const CL_DEVICE_HOST_UNIFIED_MEMORY: cl_device_info = 0x1035;
    const CL_MEM_READ_ONLY: cl_mem_flags = 1 << 2;
    const CL_MEM_WRITE_ONLY: cl_mem_flags = 1 << 1;
    const CL_MEM_COPY_HOST_PTR: cl_mem_flags = 1 << 5;

    type FnGetPlatformIDs = unsafe extern "system" fn(cl_uint, *mut cl_platform_id, *mut cl_uint) -> cl_int;
    type FnGetDeviceIDs = unsafe extern "system" fn(cl_platform_id, cl_device_type, cl_uint, *mut cl_device_id, *mut cl_uint) -> cl_int;
    type FnGetDeviceInfo = unsafe extern "system" fn(cl_device_id, cl_device_info, usize, *mut c_void, *mut usize) -> cl_int;
    type FnCreateContext = unsafe extern "system" fn(*const isize, cl_uint, *const cl_device_id, *const c_void, *mut c_void, *mut cl_int) -> cl_context;
    type FnCreateQueue = unsafe extern "system" fn(cl_context, cl_device_id, u64, *mut cl_int) -> cl_command_queue;
    type FnCreateProgram = unsafe extern "system" fn(cl_context, cl_uint, *const *const c_char, *const usize, *mut cl_int) -> cl_program;
    type FnBuildProgram = unsafe extern "system" fn(cl_program, cl_uint, *const cl_device_id, *const c_char, *const c_void, *mut c_void) -> cl_int;
    type FnCreateKernel = unsafe extern "system" fn(cl_program, *const c_char, *mut cl_int) -> cl_kernel;
    type FnCreateBuffer = unsafe extern "system" fn(cl_context, cl_mem_flags, usize, *mut c_void, *mut cl_int) -> cl_mem;
    type FnSetKernelArg = unsafe extern "system" fn(cl_kernel, cl_uint, usize, *const c_void) -> cl_int;
    type FnEnqueueNDRange = unsafe extern "system" fn(cl_command_queue, cl_kernel, cl_uint, *const usize, *const usize, *const usize, cl_uint, *const cl_event, *mut cl_event) -> cl_int;
    type FnEnqueueRead = unsafe extern "system" fn(cl_command_queue, cl_mem, cl_uint, usize, usize, *mut c_void, cl_uint, *const cl_event, *mut cl_event) -> cl_int;
    type FnFinish = unsafe extern "system" fn(cl_command_queue) -> cl_int;
    type FnReleaseMem = unsafe extern "system" fn(cl_mem) -> cl_int;

    #[cfg(target_os = "linux")]
    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    #[cfg(target_os = "windows")]
    unsafe extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    pub(crate) fn open_dynlib(names: &[&str]) -> *mut c_void {
        for n in names {
            let Ok(cn) = CString::new(*n) else { continue; };
            #[cfg(target_os = "linux")]
            let h = unsafe { dlopen(cn.as_ptr(), 1 /* RTLD_LAZY */) };
            #[cfg(target_os = "windows")]
            let h = unsafe { LoadLibraryA(cn.as_ptr()) };
            if !h.is_null() { return h; }
        }
        std::ptr::null_mut()
    }

    unsafe fn sym<T: Copy>(lib: *mut c_void, name: &[u8]) -> Option<T> {
        #[cfg(target_os = "linux")]
        let p = unsafe { dlsym(lib, name.as_ptr() as *const c_char) };
        #[cfg(target_os = "windows")]
        let p = unsafe { GetProcAddress(lib, name.as_ptr() as *const c_char) };
        if p.is_null() { None } else { Some(unsafe { std::mem::transmute_copy::<*mut c_void, T>(&p) }) }
    }

    struct ClCtx {
        dev_name: String,
        unified_mem: bool,
        global_mem: u64,
        ctx: cl_context,
        queue: cl_command_queue,
        k_dedup: cl_kernel,
        k_xxh64: cl_kernel,
        k_bf16: cl_kernel,
        f_buf: FnCreateBuffer,
        f_arg: FnSetKernelArg,
        f_nd: FnEnqueueNDRange,
        f_read: FnEnqueueRead,
        f_fin: FnFinish,
        f_rel: FnReleaseMem,
    }
    unsafe impl Send for ClCtx {}

    fn get_ctx() -> Option<&'static Mutex<ClCtx>> {
        static CTX: OnceLock<Option<Mutex<ClCtx>>> = OnceLock::new();
        CTX.get_or_init(|| init_cl().map(Mutex::new)).as_ref()
    }

    fn init_cl() -> Option<ClCtx> {
        #[cfg(target_os = "linux")]
        let lib = open_dynlib(&["libOpenCL.so.1", "libOpenCL.so"]);
        #[cfg(target_os = "windows")]
        let lib = open_dynlib(&["OpenCL.dll"]);
        if lib.is_null() { return None; }
        unsafe {
            let f_plat: FnGetPlatformIDs = sym(lib, b"clGetPlatformIDs\0")?;
            let f_devs: FnGetDeviceIDs = sym(lib, b"clGetDeviceIDs\0")?;
            let f_info: FnGetDeviceInfo = sym(lib, b"clGetDeviceInfo\0")?;
            let f_ctx: FnCreateContext = sym(lib, b"clCreateContext\0")?;
            let f_q: FnCreateQueue = sym(lib, b"clCreateCommandQueue\0")?;
            let f_prog: FnCreateProgram = sym(lib, b"clCreateProgramWithSource\0")?;
            let f_bld: FnBuildProgram = sym(lib, b"clBuildProgram\0")?;
            let f_kern: FnCreateKernel = sym(lib, b"clCreateKernel\0")?;
            let f_buf: FnCreateBuffer = sym(lib, b"clCreateBuffer\0")?;
            let f_arg: FnSetKernelArg = sym(lib, b"clSetKernelArg\0")?;
            let f_nd: FnEnqueueNDRange = sym(lib, b"clEnqueueNDRangeKernel\0")?;
            let f_read: FnEnqueueRead = sym(lib, b"clEnqueueReadBuffer\0")?;
            let f_fin: FnFinish = sym(lib, b"clFinish\0")?;
            let f_rel: FnReleaseMem = sym(lib, b"clReleaseMemObject\0")?;

            let mut plats = [std::ptr::null_mut(); 8];
            let mut nplat = 0u32;
            if f_plat(8, plats.as_mut_ptr(), &mut nplat) != CL_SUCCESS || nplat == 0 { return None; }
            let mut dev: cl_device_id = std::ptr::null_mut();
            let mut ndev = 0u32;
            for &pl in &plats[..nplat as usize] {
                if f_devs(pl, CL_DEVICE_TYPE_GPU, 1, &mut dev, &mut ndev) == CL_SUCCESS && ndev > 0 { break; }
            }
            if dev.is_null() { return None; }

            let mut name_buf = [0u8; 128];
            let mut ret = 0usize;
            let _ = f_info(dev, CL_DEVICE_NAME, name_buf.len() - 1, name_buf.as_mut_ptr() as *mut c_void, &mut ret);
            let dev_name = CStr::from_ptr(name_buf.as_ptr() as *const c_char).to_string_lossy().into_owned();
            let (mut global_mem, mut unified) = (0u64, 0u32);
            let _ = f_info(dev, CL_DEVICE_GLOBAL_MEM_SIZE, 8, &mut global_mem as *mut _ as *mut c_void, &mut ret);
            let _ = f_info(dev, CL_DEVICE_HOST_UNIFIED_MEMORY, 4, &mut unified as *mut _ as *mut c_void, &mut ret);

            let mut err = CL_SUCCESS;
            let ctx = f_ctx(std::ptr::null(), 1, &dev, std::ptr::null(), std::ptr::null_mut(), &mut err);
            if ctx.is_null() || err != CL_SUCCESS { return None; }
            let queue = f_q(ctx, dev, 0, &mut err);
            if queue.is_null() || err != CL_SUCCESS { return None; }
            let src_ptr = OPENCL_KERNELS_SRC.as_ptr() as *const c_char;
            let src_len = OPENCL_KERNELS_SRC.len();
            let prog = f_prog(ctx, 1, &src_ptr, &src_len, &mut err);
            if prog.is_null() || err != CL_SUCCESS { return None; }
            if f_bld(prog, 1, &dev, std::ptr::null(), std::ptr::null(), std::ptr::null_mut()) != CL_SUCCESS { return None; }
            let k_dedup = f_kern(prog, b"dedup_fp\0".as_ptr() as *const c_char, &mut err);
            let k_xxh64 = f_kern(prog, b"batch_xxh64\0".as_ptr() as *const c_char, &mut err);
            let k_bf16 = f_kern(prog, b"bf16_split\0".as_ptr() as *const c_char, &mut err);
            if k_dedup.is_null() || k_xxh64.is_null() || k_bf16.is_null() { return None; }
            Some(ClCtx {
                dev_name, unified_mem: unified != 0, global_mem, ctx, queue,
                k_dedup, k_xxh64, k_bf16, f_buf, f_arg, f_nd, f_read, f_fin, f_rel,
            })
        }
    }

    pub fn run_dedup(data: &[u8], max_gpu_mem: u64) -> Option<(Vec<u32>, f64)> {
        let nchunks = (data.len() / 256) as u32;
        if nchunks == 0 { return None; }
        let g = get_ctx()?.lock().ok()?;
        let out_bytes = nchunks as usize * 4;
        if !check_opencl_budget(data.len().saturating_add(out_bytes), max_gpu_mem, g.global_mem) { return None; }
        let mut out = vec![0u32; nchunks as usize];
        let mut err = CL_SUCCESS;
        let t0 = Instant::now();
        unsafe {
            let b_in = (g.f_buf)(g.ctx, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, data.len(), data.as_ptr() as *mut c_void, &mut err);
            let b_out = (g.f_buf)(g.ctx, CL_MEM_WRITE_ONLY, out_bytes, std::ptr::null_mut(), &mut err);
            if b_in.is_null() || b_out.is_null() {
                if !b_in.is_null() { (g.f_rel)(b_in); }
                if !b_out.is_null() { (g.f_rel)(b_out); }
                return None;
            }
            let ok = (g.f_arg)(g.k_dedup, 0, std::mem::size_of::<cl_mem>(), &b_in as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_dedup, 1, std::mem::size_of::<cl_mem>(), &b_out as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_dedup, 2, 4, &nchunks as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_nd)(g.queue, g.k_dedup, 1, std::ptr::null(), &(nchunks as usize), std::ptr::null(), 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_read)(g.queue, b_out, 1, 0, out_bytes, out.as_mut_ptr() as *mut c_void, 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_fin)(g.queue) == CL_SUCCESS;
            (g.f_rel)(b_in);
            (g.f_rel)(b_out);
            if !ok { return None; }
        }
        Some((out, t0.elapsed().as_secs_f64() * 1000.0))
    }

    pub fn run_batch_xxh64(blocks: &[Vec<u8>], max_gpu_mem: u64) -> Option<(Vec<DedupKeyTuple>, f64)> {
        if blocks.is_empty() { return Some((Vec::new(), 0.0)); }
        let g = get_ctx()?.lock().ok()?;
        let total: usize = blocks.iter().map(|b| b.len()).sum();
        if !check_opencl_budget(total.saturating_add(blocks.len() * 32), max_gpu_mem, g.global_mem) { return None; }
        let mut flat = Vec::with_capacity(total.max(1));
        let (mut offs, mut lens) = (Vec::with_capacity(blocks.len()), Vec::with_capacity(blocks.len()));
        for b in blocks { offs.push(flat.len() as u64); lens.push(b.len() as u32); flat.extend_from_slice(b); }
        if flat.is_empty() { flat.push(0); }
        let (mut h1, mut h2) = (vec![0u64; blocks.len()], vec![0u64; blocks.len()]);
        let nblocks = blocks.len() as u32;
        let mut err = CL_SUCCESS;
        let t0 = Instant::now();
        unsafe {
            let b_f = (g.f_buf)(g.ctx, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, flat.len(), flat.as_ptr() as *mut c_void, &mut err);
            let b_o = (g.f_buf)(g.ctx, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, offs.len() * 8, offs.as_ptr() as *mut c_void, &mut err);
            let b_l = (g.f_buf)(g.ctx, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, lens.len() * 4, lens.as_ptr() as *mut c_void, &mut err);
            let b_h1 = (g.f_buf)(g.ctx, CL_MEM_WRITE_ONLY, h1.len() * 8, std::ptr::null_mut(), &mut err);
            let b_h2 = (g.f_buf)(g.ctx, CL_MEM_WRITE_ONLY, h2.len() * 8, std::ptr::null_mut(), &mut err);
            let ok = !b_f.is_null() && !b_o.is_null() && !b_l.is_null() && !b_h1.is_null() && !b_h2.is_null()
                && (g.f_arg)(g.k_xxh64, 0, std::mem::size_of::<cl_mem>(), &b_f as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_xxh64, 1, std::mem::size_of::<cl_mem>(), &b_o as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_xxh64, 2, std::mem::size_of::<cl_mem>(), &b_l as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_xxh64, 3, std::mem::size_of::<cl_mem>(), &b_h1 as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_xxh64, 4, std::mem::size_of::<cl_mem>(), &b_h2 as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_xxh64, 5, 4, &nblocks as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_nd)(g.queue, g.k_xxh64, 1, std::ptr::null(), &(nblocks as usize), std::ptr::null(), 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_read)(g.queue, b_h1, 1, 0, h1.len() * 8, h1.as_mut_ptr() as *mut c_void, 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_read)(g.queue, b_h2, 1, 0, h2.len() * 8, h2.as_mut_ptr() as *mut c_void, 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_fin)(g.queue) == CL_SUCCESS;
            for b in [b_f, b_o, b_l, b_h1, b_h2] { if !b.is_null() { (g.f_rel)(b); } }
            if !ok { return None; }
        }
        let out = (0..blocks.len()).map(|i| (h1[i], h2[i], lens[i])).collect();
        Some((out, t0.elapsed().as_secs_f64() * 1000.0))
    }

    pub fn run_bf16_split(data: &[u8], max_gpu_mem: u64) -> Option<(Vec<u8>, Vec<u8>, f64)> {
        let nelems = data.len() / 2;
        if nelems == 0 { return Some((Vec::new(), Vec::new(), 0.0)); }
        let g = get_ctx()?.lock().ok()?;
        if !check_opencl_budget(data.len().saturating_mul(2), max_gpu_mem, g.global_mem) { return None; }
        let (mut exp, mut rest) = (vec![0u8; nelems], vec![0u8; nelems]);
        let ne = nelems as u32;
        let mut err = CL_SUCCESS;
        let t0 = Instant::now();
        unsafe {
            let b_in = (g.f_buf)(g.ctx, CL_MEM_READ_ONLY | CL_MEM_COPY_HOST_PTR, data.len(), data.as_ptr() as *mut c_void, &mut err);
            let b_e = (g.f_buf)(g.ctx, CL_MEM_WRITE_ONLY, nelems, std::ptr::null_mut(), &mut err);
            let b_r = (g.f_buf)(g.ctx, CL_MEM_WRITE_ONLY, nelems, std::ptr::null_mut(), &mut err);
            let ok = !b_in.is_null() && !b_e.is_null() && !b_r.is_null()
                && (g.f_arg)(g.k_bf16, 0, std::mem::size_of::<cl_mem>(), &b_in as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_bf16, 1, std::mem::size_of::<cl_mem>(), &b_e as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_bf16, 2, std::mem::size_of::<cl_mem>(), &b_r as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_arg)(g.k_bf16, 3, 4, &ne as *const _ as *const c_void) == CL_SUCCESS
                && (g.f_nd)(g.queue, g.k_bf16, 1, std::ptr::null(), &nelems, std::ptr::null(), 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_read)(g.queue, b_e, 1, 0, nelems, exp.as_mut_ptr() as *mut c_void, 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_read)(g.queue, b_r, 1, 0, nelems, rest.as_mut_ptr() as *mut c_void, 0, std::ptr::null(), std::ptr::null_mut()) == CL_SUCCESS
                && (g.f_fin)(g.queue) == CL_SUCCESS;
            for b in [b_in, b_e, b_r] { if !b.is_null() { (g.f_rel)(b); } }
            if !ok { return None; }
        }
        Some((exp, rest, t0.elapsed().as_secs_f64() * 1000.0))
    }

    pub fn probe_opencl(cores: usize) -> ProbeReport {
        let mut rep = ProbeReport::cpu_only(cores);
        let Some(mtx) = get_ctx() else { return rep; };
        let Ok(g) = mtx.lock() else { return rep; };
        rep.gpu_backend = "opencl";
        rep.gpu_name = Some(g.dev_name.clone());
        rep.unified_memory = g.unified_mem;
        rep.gpu_max_working_set = g.global_mem;
        let cap = g.global_mem;
        drop(g);

        let d_bytes = 64 * 1024 * 1024usize;
        let mut d_in = vec![0u8; d_bytes];
        for (i, ch) in d_in.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *ch = ((i as u32).wrapping_mul(0x9E37_79B9) ^ 0xA5A5_5A5A).to_le_bytes();
        }
        let d_words: Vec<u32> = d_in.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        let mut cpu_out = vec![0u32; d_bytes / 256];
        let t0 = Instant::now();
        cpu_dedup(&d_words, &mut cpu_out, cores);
        rep.dedup_bytes = d_bytes;
        rep.dedup_cpu_ms = t0.elapsed().as_secs_f64() * 1000.0;
        if let Some((go, gm)) = run_dedup(&d_in, cap) {
            rep.dedup_gpu_ms = Some(gm);
            rep.dedup_parity_ok = go == cpu_out;
            rep.use_gpu_for_dedup = rep.dedup_parity_ok && gm < rep.dedup_cpu_ms;
        }
        drop(d_words);

        let blocks: Vec<Vec<u8>> = (0..64).map(|b| d_in[b * 1024 * 1024..(b + 1) * 1024 * 1024].to_vec()).collect();
        let t1 = Instant::now();
        let cpu_h: Vec<DedupKeyTuple> = crate::parallel_map(blocks.clone(), cores, |b| (cpu_xxh64(&b, 0), cpu_xxh64(&b, DEDUP_SEED2), b.len() as u32));
        rep.batch_hash_bytes = d_bytes;
        rep.batch_hash_cpu_ms = t1.elapsed().as_secs_f64() * 1000.0;
        if let Some((gh, gm)) = run_batch_xxh64(&blocks, cap) {
            rep.batch_hash_gpu_ms = Some(gm);
            rep.batch_hash_parity_ok = gh == cpu_h;
            rep.use_gpu_for_hash = rep.batch_hash_parity_ok && gm < rep.batch_hash_cpu_ms;
        }

        let t_in = &d_in[..32 * 1024 * 1024];
        let t2 = Instant::now();
        let (ce, cr) = cpu_split_bf16(t_in);
        rep.transform_bytes = t_in.len();
        rep.transform_cpu_ms = t2.elapsed().as_secs_f64() * 1000.0;
        if let Some((ge, gr, gm)) = run_bf16_split(t_in, cap) {
            rep.transform_gpu_ms = Some(gm);
            rep.transform_parity_ok = ge == ce && gr == cr;
            rep.use_gpu_for_transform = rep.transform_parity_ok && gm < rep.transform_cpu_ms;
        }
        rep
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub use runtime::{probe_opencl, run_batch_xxh64, run_bf16_split, run_dedup};

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn probe_opencl(cores: usize) -> ProbeReport { ProbeReport::cpu_only(cores) }
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn run_dedup(_data: &[u8], _max_gpu_mem: u64) -> Option<(Vec<u32>, f64)> { None }
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn run_batch_xxh64(_blocks: &[Vec<u8>], _max_gpu_mem: u64) -> Option<(Vec<DedupKeyTuple>, f64)> { None }
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
pub fn run_bf16_split(_data: &[u8], _max_gpu_mem: u64) -> Option<(Vec<u8>, Vec<u8>, f64)> { None }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencl_kernels_and_budget_invariants() {
        assert!(OPENCL_KERNELS_SRC.contains("__kernel void dedup_fp("));
        assert!(OPENCL_KERNELS_SRC.contains("__kernel void batch_xxh64("));
        assert!(OPENCL_KERNELS_SRC.contains("__kernel void bf16_split("));
        assert!(!check_opencl_budget(0, 1024, 2048));
        assert!(!check_opencl_budget(1024, 0, 2048));
        assert!(!check_opencl_budget(3000, 4096, 2048));
        assert!(check_opencl_budget(1024, 2048, 4096));
    }

    #[cfg(any(target_os = "linux", target_os = "windows"))]
    #[test]
    fn missing_dynlib_returns_null_cleanly() {
        assert!(runtime::open_dynlib(&["libtipiti_nonexistent_opencl.so.99"]).is_null());
    }
}

