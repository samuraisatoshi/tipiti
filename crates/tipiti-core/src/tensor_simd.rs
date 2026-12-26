// Zero-dependency SIMD tensor plane split/join kernels (NEON, SSE2, runtime AVX2, scalar tail).
#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

/// Returns the active SIMD backend used for tensor plane pre-transforms.
pub fn active_tensor_simd() -> &'static str {
    #[cfg(target_arch = "aarch64")]
    { "neon" }
    #[cfg(target_arch = "x86_64")]
    { if std::is_x86_feature_detected!("avx2") { "avx2" } else { "sse2" } }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    { "scalar" }
}

pub(crate) fn split_bf16(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 2;
    let (mut exp, mut rest) = (vec![0u8; n], vec![0u8; n]);
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    // Safety: loop bounds guarantee 32B input and 16B output per iteration.
    unsafe {
        while i + 16 <= n {
            let v0 = vreinterpretq_u16_u8(vld1q_u8(body.as_ptr().add(i * 2)));
            let v1 = vreinterpretq_u16_u8(vld1q_u8(body.as_ptr().add(i * 2 + 16)));
            let r0 = vreinterpretq_u8_u16(vorrq_u16(vshlq_n_u16::<1>(v0), vshrq_n_u16::<15>(v0)));
            let r1 = vreinterpretq_u8_u16(vorrq_u16(vshlq_n_u16::<1>(v1), vshrq_n_u16::<15>(v1)));
            vst1q_u8(rest.as_mut_ptr().add(i), vuzp1q_u8(r0, r1));
            vst1q_u8(exp.as_mut_ptr().add(i), vuzp2q_u8(r0, r1));
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx2") {
            unsafe { i = split_bf16_avx2(body, &mut exp, &mut rest, n); }
        } else {
            unsafe { i = split_bf16_sse2(body, &mut exp, &mut rest, n); }
        }
    }
    while i < n {
        let r = u16::from_le_bytes([body[i * 2], body[i * 2 + 1]]).rotate_left(1);
        exp[i] = (r >> 8) as u8;
        rest[i] = r as u8;
        i += 1;
    }
    vec![exp, rest]
}

pub(crate) fn join_bf16(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 2 || planes[0].len() != n || planes[1].len() != n {
        return Err("BF16 plane length mismatch".into());
    }
    let (exp, rest) = (&planes[0], &planes[1]);
    let mut out = vec![0u8; n * 2];
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        while i + 16 <= n {
            let e = vld1q_u8(exp.as_ptr().add(i));
            let r = vld1q_u8(rest.as_ptr().add(i));
            let v0 = vreinterpretq_u16_u8(vzip1q_u8(r, e));
            let v1 = vreinterpretq_u16_u8(vzip2q_u8(r, e));
            let o0 = vreinterpretq_u8_u16(vorrq_u16(vshrq_n_u16::<1>(v0), vshlq_n_u16::<15>(v0)));
            let o1 = vreinterpretq_u8_u16(vorrq_u16(vshrq_n_u16::<1>(v1), vshlq_n_u16::<15>(v1)));
            vst1q_u8(out.as_mut_ptr().add(i * 2), o0);
            vst1q_u8(out.as_mut_ptr().add(i * 2 + 16), o1);
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx2") {
            unsafe { i = join_bf16_avx2(exp, rest, &mut out, n); }
        } else {
            unsafe { i = join_bf16_sse2(exp, rest, &mut out, n); }
        }
    }
    while i < n {
        let r = ((exp[i] as u16) << 8) | rest[i] as u16;
        out[i * 2..i * 2 + 2].copy_from_slice(&r.rotate_right(1).to_le_bytes());
        i += 1;
    }
    Ok(out)
}

pub(crate) fn split_byte_shuffle_2(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 2;
    let (mut p0, mut p1) = (vec![0u8; n], vec![0u8; n]);
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        while i + 16 <= n {
            let v = vld2q_u8(body.as_ptr().add(i * 2));
            vst1q_u8(p0.as_mut_ptr().add(i), v.0);
            vst1q_u8(p1.as_mut_ptr().add(i), v.1);
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx2") {
            unsafe { i = split_s2_avx2(body, &mut p0, &mut p1, n); }
        } else {
            unsafe { i = split_s2_sse2(body, &mut p0, &mut p1, n); }
        }
    }
    while i < n { p0[i] = body[i * 2]; p1[i] = body[i * 2 + 1]; i += 1; }
    vec![p0, p1]
}

pub(crate) fn join_byte_shuffle_2(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 2 || planes[0].len() != n || planes[1].len() != n {
        return Err("byte-shuffle plane length mismatch".into());
    }
    let (p0, p1) = (&planes[0], &planes[1]);
    let mut out = vec![0u8; n * 2];
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        while i + 16 <= n {
            let v = uint8x16x2_t(vld1q_u8(p0.as_ptr().add(i)), vld1q_u8(p1.as_ptr().add(i)));
            vst2q_u8(out.as_mut_ptr().add(i * 2), v);
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        if std::is_x86_feature_detected!("avx2") {
            unsafe { i = join_s2_avx2(p0, p1, &mut out, n); }
        } else {
            unsafe { i = join_s2_sse2(p0, p1, &mut out, n); }
        }
    }
    while i < n { out[i * 2] = p0[i]; out[i * 2 + 1] = p1[i]; i += 1; }
    Ok(out)
}

pub(crate) fn split_f32(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 4;
    let mut p = [vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n]];
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        while i + 16 <= n {
            let bp = body.as_ptr().add(i * 4);
            let r0 = neon_rol1_u32(vld1q_u8(bp));
            let r1 = neon_rol1_u32(vld1q_u8(bp.add(16)));
            let r2 = neon_rol1_u32(vld1q_u8(bp.add(32)));
            let r3 = neon_rol1_u32(vld1q_u8(bp.add(48)));
            let (b0, b1, b2, b3) = neon_transpose4x16(r0, r1, r2, r3);
            vst1q_u8(p[0].as_mut_ptr().add(i), b3);
            vst1q_u8(p[1].as_mut_ptr().add(i), b2);
            vst1q_u8(p[2].as_mut_ptr().add(i), b1);
            vst1q_u8(p[3].as_mut_ptr().add(i), b0);
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    unsafe { i = split_f32_sse2(body, &mut p, n); }
    while i < n {
        let b = u32::from_le_bytes([body[i * 4], body[i * 4 + 1], body[i * 4 + 2], body[i * 4 + 3]])
            .rotate_left(1).to_le_bytes();
        p[0][i] = b[3]; p[1][i] = b[2]; p[2][i] = b[1]; p[3][i] = b[0];
        i += 1;
    }
    p.to_vec()
}

pub(crate) fn join_f32(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 4 || planes.iter().any(|p| p.len() != n) {
        return Err("F32 plane length mismatch".into());
    }
    let mut out = vec![0u8; n * 4];
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        while i + 16 <= n {
            let b3 = vld1q_u8(planes[0].as_ptr().add(i));
            let b2 = vld1q_u8(planes[1].as_ptr().add(i));
            let b1 = vld1q_u8(planes[2].as_ptr().add(i));
            let b0 = vld1q_u8(planes[3].as_ptr().add(i));
            let (r0, r1, r2, r3) = neon_untranspose4x16(b0, b1, b2, b3);
            let op = out.as_mut_ptr().add(i * 4);
            vst1q_u8(op, neon_ror1_u32(r0));
            vst1q_u8(op.add(16), neon_ror1_u32(r1));
            vst1q_u8(op.add(32), neon_ror1_u32(r2));
            vst1q_u8(op.add(48), neon_ror1_u32(r3));
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    unsafe { i = join_f32_sse2(planes, &mut out, n); }
    while i < n {
        let w = u32::from_le_bytes([planes[3][i], planes[2][i], planes[1][i], planes[0][i]]).rotate_right(1);
        out[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        i += 1;
    }
    Ok(out)
}

pub(crate) fn split_byte_shuffle_4(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 4;
    let mut p = [vec![0u8; n], vec![0u8; n], vec![0u8; n], vec![0u8; n]];
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        while i + 16 <= n {
            let v = vld4q_u8(body.as_ptr().add(i * 4));
            vst1q_u8(p[0].as_mut_ptr().add(i), v.0);
            vst1q_u8(p[1].as_mut_ptr().add(i), v.1);
            vst1q_u8(p[2].as_mut_ptr().add(i), v.2);
            vst1q_u8(p[3].as_mut_ptr().add(i), v.3);
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    unsafe { i = split_s4_sse2(body, &mut p, n); }
    while i < n {
        p[0][i] = body[i * 4]; p[1][i] = body[i * 4 + 1];
        p[2][i] = body[i * 4 + 2]; p[3][i] = body[i * 4 + 3];
        i += 1;
    }
    p.to_vec()
}

pub(crate) fn join_byte_shuffle_4(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 4 || planes.iter().any(|p| p.len() != n) {
        return Err("byte-shuffle plane length mismatch".into());
    }
    let mut out = vec![0u8; n * 4];
    #[cfg(not(target_arch = "x86_64"))] let mut i = 0usize;
    #[cfg(target_arch = "x86_64")] let mut i;
    #[cfg(target_arch = "aarch64")]
    unsafe {
        while i + 16 <= n {
            let v = uint8x16x4_t(
                vld1q_u8(planes[0].as_ptr().add(i)), vld1q_u8(planes[1].as_ptr().add(i)),
                vld1q_u8(planes[2].as_ptr().add(i)), vld1q_u8(planes[3].as_ptr().add(i)),
            );
            vst4q_u8(out.as_mut_ptr().add(i * 4), v);
            i += 16;
        }
    }
    #[cfg(target_arch = "x86_64")]
    unsafe { i = join_s4_sse2(planes, &mut out, n); }
    while i < n {
        out[i * 4] = planes[0][i]; out[i * 4 + 1] = planes[1][i];
        out[i * 4 + 2] = planes[2][i]; out[i * 4 + 3] = planes[3][i];
        i += 1;
    }
    Ok(out)
}

pub(crate) fn split_mxfp4(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 17;
    let mut zz_dexp = vec![0u8; n];
    let mut sign_bits = vec![0u8; n * 4];
    let mut max7_bits = vec![0u8; n.div_ceil(8)];
    let mut mag_m6 = Vec::with_capacity(n * 8);
    let mut mag_m7 = Vec::with_capacity(n * 8);
    let mut prev = 0u8;
    for (i, blk) in body.as_chunks::<17>().0.iter().enumerate() {
        let exp = blk[0];
        let d = exp.wrapping_sub(prev) as i8;
        zz_dexp[i] = ((d << 1) ^ (d >> 7)) as u8;
        prev = exp;
        let (s_word, is7, pair) = split_mxfp4_block(&blk[1..17]);
        sign_bits[i * 4..i * 4 + 4].copy_from_slice(&s_word.to_le_bytes());
        if is7 { max7_bits[i / 8] |= 1 << (i % 8); mag_m7.extend_from_slice(&pair); }
        else { mag_m6.extend_from_slice(&pair); }
    }
    vec![zz_dexp, sign_bits, max7_bits, mag_m6, mag_m7]
}

pub(crate) fn join_mxfp4(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 5 { return Err("MXFP4 plane count mismatch".into()); }
    let (zz, sb, m7b, m6, m7) = (&planes[0], &planes[1], &planes[2], &planes[3], &planes[4]);
    if zz.len() != n || sb.len() != n * 4 || m7b.len() != n.div_ceil(8) {
        return Err("MXFP4 control plane length mismatch".into());
    }
    let cnt7: usize = (0..n).filter(|&i| (m7b[i / 8] >> (i % 8)) & 1 == 1).count();
    if m7.len() != cnt7 * 16 || m6.len() != (n - cnt7) * 16 {
        return Err("MXFP4 magnitude plane length mismatch".into());
    }
    let mut out = vec![0u8; n * 17];
    let (mut prev, mut p6, mut p7) = (0u8, 0usize, 0usize);
    for i in 0..n {
        let z = zz[i];
        prev = prev.wrapping_add((z >> 1) ^ 0u8.wrapping_sub(z & 1));
        out[i * 17] = prev;
        let s_word = u32::from_le_bytes([sb[i * 4], sb[i * 4 + 1], sb[i * 4 + 2], sb[i * 4 + 3]]);
        let pair = if (m7b[i / 8] >> (i % 8)) & 1 == 1 {
            let s = &m7[p7..p7 + 16]; p7 += 16; s
        } else {
            let s = &m6[p6..p6 + 16]; p6 += 16; s
        };
        join_mxfp4_block(pair, s_word, &mut out[i * 17 + 1..i * 17 + 17]);
    }
    Ok(out)
}

#[inline(always)]
fn split_mxfp4_block(src: &[u8]) -> (u32, bool, [u8; 16]) {
    let mut pair = [0u8; 16];
    #[cfg(target_arch = "aarch64")]
    unsafe {
        const W: [u8; 16] = [1, 4, 16, 64, 1, 4, 16, 64, 1, 4, 16, 64, 1, 4, 16, 64];
        let v = vld1q_u8(src.as_ptr());
        let mlo = vandq_u8(v, vdupq_n_u8(0x07));
        let mhi = vandq_u8(vshrq_n_u8::<4>(v), vdupq_n_u8(0x07));
        vst1q_u8(pair.as_mut_ptr(), vorrq_u8(mlo, vshlq_n_u8::<3>(mhi)));
        let is7 = vmaxvq_u8(vmaxq_u8(mlo, mhi)) == 7;
        let s2 = vorrq_u8(vandq_u8(vshrq_n_u8::<3>(v), vdupq_n_u8(1)), vshlq_n_u8::<1>(vshrq_n_u8::<7>(v)));
        let sum4 = vpaddlq_u16(vpaddlq_u8(vmulq_u8(s2, vld1q_u8(W.as_ptr()))));
        let sw = vgetq_lane_u32::<0>(sum4) | (vgetq_lane_u32::<1>(sum4) << 8)
            | (vgetq_lane_u32::<2>(sum4) << 16) | (vgetq_lane_u32::<3>(sum4) << 24);
        (sw, is7, pair)
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let v = _mm_loadu_si128(src.as_ptr() as *const __m128i);
        let mlo = _mm_and_si128(v, _mm_set1_epi8(0x07));
        let mhi = _mm_and_si128(_mm_srli_epi16::<4>(v), _mm_set1_epi8(0x07));
        let p = _mm_or_si128(mlo, _mm_slli_epi16::<3>(mhi));
        _mm_storeu_si128(pair.as_mut_ptr() as *mut __m128i, p);
        let is7 = _mm_movemask_epi8(_mm_cmpgt_epi8(_mm_max_epu8(mlo, mhi), _mm_set1_epi8(6))) != 0;
        let lo_s = _mm_movemask_epi8(_mm_slli_epi16::<4>(v)) as u32;
        let hi_s = _mm_movemask_epi8(v) as u32;
        (part1by1(lo_s) | (part1by1(hi_s) << 1), is7, pair)
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        let (mut sw, mut bmax) = (0u32, 0u8);
        for j in 0..16 {
            let b = src[j];
            let (lo, hi) = (b & 0x0F, b >> 4);
            sw |= (((lo >> 3) & 1) as u32) << (2 * j);
            sw |= (((hi >> 3) & 1) as u32) << (2 * j + 1);
            let (mlo, mhi) = (lo & 0x07, hi & 0x07);
            bmax = bmax.max(mlo).max(mhi);
            pair[j] = mlo | (mhi << 3);
        }
        (sw, bmax == 7, pair)
    }
}

#[inline(always)]
fn join_mxfp4_block(pair: &[u8], s_word: u32, dst: &mut [u8]) {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        const SH: [i8; 16] = [0, -2, -4, -6, 0, -2, -4, -6, 0, -2, -4, -6, 0, -2, -4, -6];
        let pv = vld1q_u8(pair.as_ptr());
        let mlo = vandq_u8(pv, vdupq_n_u8(0x07));
        let mhi = vandq_u8(vshrq_n_u8::<3>(pv), vdupq_n_u8(0x07));
        let sb = s_word.to_le_bytes();
        let raw_s = [sb[0],sb[0],sb[0],sb[0], sb[1],sb[1],sb[1],sb[1], sb[2],sb[2],sb[2],sb[2], sb[3],sb[3],sb[3],sb[3]];
        let s2 = vshlq_u8(vld1q_u8(raw_s.as_ptr()), vld1q_s8(SH.as_ptr()));
        let lo = vorrq_u8(mlo, vshlq_n_u8::<3>(vandq_u8(s2, vdupq_n_u8(1))));
        let hi = vorrq_u8(mhi, vshlq_n_u8::<2>(vandq_u8(s2, vdupq_n_u8(2))));
        vst1q_u8(dst.as_mut_ptr(), vorrq_u8(lo, vshlq_n_u8::<4>(hi)));
    }
    #[cfg(not(target_arch = "aarch64"))]
    for (j, &pv) in pair.iter().enumerate() {
        let (mlo, mhi) = (pv & 0x07, (pv >> 3) & 0x07);
        let slo = ((s_word >> (2 * j)) & 1) as u8;
        let shi = ((s_word >> (2 * j + 1)) & 1) as u8;
        dst[j] = (mlo | (slo << 3)) | ((mhi | (shi << 3)) << 4);
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_rol1_u32(v: uint8x16_t) -> uint8x16_t {
    unsafe {
        let w = vreinterpretq_u32_u8(v);
        vreinterpretq_u8_u32(vorrq_u32(vshlq_n_u32::<1>(w), vshrq_n_u32::<31>(w)))
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_ror1_u32(v: uint8x16_t) -> uint8x16_t {
    unsafe {
        let w = vreinterpretq_u32_u8(v);
        vreinterpretq_u8_u32(vorrq_u32(vshrq_n_u32::<1>(w), vshlq_n_u32::<31>(w)))
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_transpose4x16(
    r0: uint8x16_t, r1: uint8x16_t, r2: uint8x16_t, r3: uint8x16_t,
) -> (uint8x16_t, uint8x16_t, uint8x16_t, uint8x16_t) {
    unsafe {
        let (t0e, t0o) = (vuzp1q_u8(r0, r1), vuzp2q_u8(r0, r1));
        let (t1e, t1o) = (vuzp1q_u8(r2, r3), vuzp2q_u8(r2, r3));
        (vuzp1q_u8(t0e, t1e), vuzp1q_u8(t0o, t1o), vuzp2q_u8(t0e, t1e), vuzp2q_u8(t0o, t1o))
    }
}

#[cfg(target_arch = "aarch64")]
#[inline(always)]
unsafe fn neon_untranspose4x16(
    b0: uint8x16_t, b1: uint8x16_t, b2: uint8x16_t, b3: uint8x16_t,
) -> (uint8x16_t, uint8x16_t, uint8x16_t, uint8x16_t) {
    unsafe {
        let (lo02, hi02) = (vzip1q_u8(b0, b2), vzip2q_u8(b0, b2));
        let (lo13, hi13) = (vzip1q_u8(b1, b3), vzip2q_u8(b1, b3));
        (vzip1q_u8(lo02, lo13), vzip2q_u8(lo02, lo13), vzip1q_u8(hi02, hi13), vzip2q_u8(hi02, hi13))
    }
}

#[cfg(target_arch = "x86_64")]
#[path = "tensor_simd_x86.rs"]
mod x86;
#[cfg(target_arch = "x86_64")]
use x86::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn noise(len: usize, seed: u64) -> Vec<u8> {
        let mut s = seed;
        (0..len).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s as u8 }).collect()
    }

    fn scalar_split_bf16(body: &[u8]) -> Vec<Vec<u8>> {
        let (mut e, mut r) = (Vec::new(), Vec::new());
        for c in body.as_chunks::<2>().0 {
            let w = u16::from_le_bytes([c[0], c[1]]).rotate_left(1);
            e.push((w >> 8) as u8); r.push(w as u8);
        }
        vec![e, r]
    }

    fn scalar_split_f32(body: &[u8]) -> Vec<Vec<u8>> {
        let mut p = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
        for c in body.as_chunks::<4>().0 {
            let b = u32::from_le_bytes([c[0], c[1], c[2], c[3]]).rotate_left(1).to_le_bytes();
            p[0].push(b[3]); p[1].push(b[2]); p[2].push(b[1]); p[3].push(b[0]);
        }
        p.to_vec()
    }

    fn scalar_split_s(body: &[u8], stride: usize) -> Vec<Vec<u8>> {
        let mut p = vec![Vec::new(); stride];
        for c in body.chunks_exact(stride) {
            for k in 0..stride { p[k].push(c[k]); }
        }
        p
    }

    fn scalar_split_mxfp4(body: &[u8]) -> Vec<Vec<u8>> {
        let n = body.len() / 17;
        let (mut zz, mut sb, mut m7b, mut m6, mut m7) = (vec![], vec![], vec![0u8; n.div_ceil(8)], vec![], vec![]);
        let mut prev = 0u8;
        for (i, blk) in body.as_chunks::<17>().0.iter().enumerate() {
            let d = blk[0].wrapping_sub(prev) as i8;
            zz.push(((d << 1) ^ (d >> 7)) as u8);
            prev = blk[0];
            let (mut sw, mut bmax, mut pair) = (0u32, 0u8, [0u8; 16]);
            for j in 0..16 {
                let (lo, hi) = (blk[1 + j] & 0x0F, blk[1 + j] >> 4);
                sw |= (((lo >> 3) & 1) as u32) << (2 * j);
                sw |= (((hi >> 3) & 1) as u32) << (2 * j + 1);
                bmax = bmax.max(lo & 7).max(hi & 7);
                pair[j] = (lo & 7) | ((hi & 7) << 3);
            }
            sb.extend_from_slice(&sw.to_le_bytes());
            if bmax == 7 { m7b[i / 8] |= 1 << (i % 8); m7.extend_from_slice(&pair); }
            else { m6.extend_from_slice(&pair); }
        }
        vec![zz, sb, m7b, m6, m7]
    }

    #[test]
    fn simd_matches_scalar_across_sizes_and_tails() {
        let sizes = [0, 1, 2, 7, 15, 16, 17, 31, 32, 33, 63, 64, 65, 1023, 4097];
        for n in sizes {
            let b2 = noise(n * 2, 0x1111 + n as u64);
            let p_bf = split_bf16(&b2);
            assert_eq!(p_bf, scalar_split_bf16(&b2), "bf16 split n={n}");
            assert_eq!(join_bf16(&p_bf, n).unwrap(), b2, "bf16 join n={n}");
            let p_s2 = split_byte_shuffle_2(&b2);
            assert_eq!(p_s2, scalar_split_s(&b2, 2), "s2 split n={n}");
            assert_eq!(join_byte_shuffle_2(&p_s2, n).unwrap(), b2, "s2 join n={n}");

            let b4 = noise(n * 4, 0x2222 + n as u64);
            let p_f32 = split_f32(&b4);
            assert_eq!(p_f32, scalar_split_f32(&b4), "f32 split n={n}");
            assert_eq!(join_f32(&p_f32, n).unwrap(), b4, "f32 join n={n}");
            let p_s4 = split_byte_shuffle_4(&b4);
            assert_eq!(p_s4, scalar_split_s(&b4, 4), "s4 split n={n}");
            assert_eq!(join_byte_shuffle_4(&p_s4, n).unwrap(), b4, "s4 join n={n}");
        }
        for nb in [0, 1, 2, 7, 8, 9, 17, 257] {
            let b = noise(nb * 17, 0x3333 + nb as u64);
            let p = split_mxfp4(&b);
            assert_eq!(p, scalar_split_mxfp4(&b), "mxfp4 split nb={nb}");
            assert_eq!(join_mxfp4(&p, nb).unwrap(), b, "mxfp4 join nb={nb}");
        }
    }
}

