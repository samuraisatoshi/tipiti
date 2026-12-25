// Shared HEVC-T8 8x8 integer DCT, perceptual quantization, and columnar ZigZag zstd framing.
use crate::zstd_ffi;

pub const ESC_I8: i8 = -128;
const MAX_UNPACK_BYTES: usize = 256 * 1024 * 1024;

pub const ZIGZAG8: [usize; 64] = [
    0,  1,  8, 16,  9,  2,  3, 10,
   17, 24, 32, 25, 18, 11,  4,  5,
   12, 19, 26, 33, 40, 48, 41, 34,
   27, 20, 13,  6,  7, 14, 21, 28,
   35, 42, 49, 56, 57, 50, 43, 36,
   29, 22, 15, 23, 30, 37, 44, 51,
   58, 59, 52, 45, 38, 31, 39, 46,
   53, 60, 61, 54, 47, 55, 62, 63,
];

pub const QM_Y: [f64; 64] = [
    16.0, 16.0, 18.0, 20.0, 24.0, 28.0, 34.0, 40.0,
    16.0, 18.0, 20.0, 22.0, 26.0, 30.0, 36.0, 42.0,
    18.0, 20.0, 22.0, 26.0, 30.0, 34.0, 40.0, 46.0,
    20.0, 22.0, 26.0, 30.0, 34.0, 40.0, 46.0, 52.0,
    24.0, 26.0, 30.0, 34.0, 40.0, 46.0, 52.0, 56.0,
    28.0, 30.0, 34.0, 40.0, 46.0, 52.0, 56.0, 60.0,
    34.0, 36.0, 40.0, 46.0, 52.0, 56.0, 60.0, 62.0,
    40.0, 42.0, 46.0, 52.0, 56.0, 60.0, 62.0, 64.0,
];

pub fn build_qtab(scale: f64, chroma: bool) -> [i32; 64] {
    let mult = if chroma { 1.5 } else { 1.0 };
    let mut qt = [8i32; 64];
    for i in 0..64 {
        qt[i] = (QM_Y[i] * mult * scale).round().max(8.0) as i32;
    }
    qt
}

/// Forward 2D HEVC-T8 integer DCT (net orthonormal scale 8x).
pub fn fdct8x8(src: &[i32; 64], dst: &mut [i32; 64]) {
    let mut tmp = [0i32; 64];
    for r in 0..8 {
        let ro = r * 8;
        let (x0, x1, x2, x3) = (src[ro], src[ro + 1], src[ro + 2], src[ro + 3]);
        let (x4, x5, x6, x7) = (src[ro + 4], src[ro + 5], src[ro + 6], src[ro + 7]);
        let (e0, e1, e2, e3) = (x0 + x7, x1 + x6, x2 + x5, x3 + x4);
        let (o0, o1, o2, o3) = (x0 - x7, x1 - x6, x2 - x5, x3 - x4);
        let (ee0, ee1) = (e0 + e3, e1 + e2);
        let (eo0, eo1) = (e0 - e3, e1 - e2);
        tmp[ro]     = (64 * (ee0 + ee1) + 2) >> 2;
        tmp[ro + 4] = (64 * (ee0 - ee1) + 2) >> 2;
        tmp[ro + 2] = (83 * eo0 + 36 * eo1 + 2) >> 2;
        tmp[ro + 6] = (36 * eo0 - 83 * eo1 + 2) >> 2;
        tmp[ro + 1] = (89 * o0 + 75 * o1 + 50 * o2 + 18 * o3 + 2) >> 2;
        tmp[ro + 3] = (75 * o0 - 18 * o1 - 89 * o2 - 50 * o3 + 2) >> 2;
        tmp[ro + 5] = (50 * o0 - 89 * o1 + 18 * o2 + 75 * o3 + 2) >> 2;
        tmp[ro + 7] = (18 * o0 - 50 * o1 + 75 * o2 - 89 * o3 + 2) >> 2;
    }
    for c in 0..8 {
        let (x0, x1, x2, x3) = (tmp[c], tmp[8 + c], tmp[16 + c], tmp[24 + c]);
        let (x4, x5, x6, x7) = (tmp[32 + c], tmp[40 + c], tmp[48 + c], tmp[56 + c]);
        let (e0, e1, e2, e3) = (x0 + x7, x1 + x6, x2 + x5, x3 + x4);
        let (o0, o1, o2, o3) = (x0 - x7, x1 - x6, x2 - x5, x3 - x4);
        let (ee0, ee1) = (e0 + e3, e1 + e2);
        let (eo0, eo1) = (e0 - e3, e1 - e2);
        dst[c]      = (64 * (ee0 + ee1) + 512) >> 10;
        dst[32 + c] = (64 * (ee0 - ee1) + 512) >> 10;
        dst[16 + c] = (83 * eo0 + 36 * eo1 + 512) >> 10;
        dst[48 + c] = (36 * eo0 - 83 * eo1 + 512) >> 10;
        dst[8 + c]  = (89 * o0 + 75 * o1 + 50 * o2 + 18 * o3 + 512) >> 10;
        dst[24 + c] = (75 * o0 - 18 * o1 - 89 * o2 - 50 * o3 + 512) >> 10;
        dst[40 + c] = (50 * o0 - 89 * o1 + 18 * o2 + 75 * o3 + 512) >> 10;
        dst[56 + c] = (18 * o0 - 50 * o1 + 75 * o2 - 89 * o3 + 512) >> 10;
    }
}

/// Inverse 2D HEVC-T8 integer DCT with zero-column and zero-row skipping.
pub fn idct8x8(src: &[i32; 64], dst: &mut [i32; 64]) {
    let mut tmp = [0i32; 64];
    for c in 0..8 {
        let (s0, s1, s2, s3) = (src[c], src[8 + c], src[16 + c], src[24 + c]);
        let (s4, s5, s6, s7) = (src[32 + c], src[40 + c], src[48 + c], src[56 + c]);
        if (s0 | s1 | s2 | s3 | s4 | s5 | s6 | s7) == 0 {
            continue;
        }
        let e0 = 64 * (s0 + s4);
        let e1 = 64 * (s0 - s4);
        let e2 = 83 * s2 + 36 * s6;
        let e3 = 36 * s2 - 83 * s6;
        let (ee0, ee1, ee2, ee3) = (e0 + e2, e1 + e3, e1 - e3, e0 - e2);
        let o0 = 89 * s1 + 75 * s3 + 50 * s5 + 18 * s7;
        let o1 = 75 * s1 - 18 * s3 - 89 * s5 - 50 * s7;
        let o2 = 50 * s1 - 89 * s3 + 18 * s5 + 75 * s7;
        let o3 = 18 * s1 - 50 * s3 + 75 * s5 - 89 * s7;
        tmp[c]      = (ee0 + o0 + 64) >> 7;
        tmp[8 + c]  = (ee1 + o1 + 64) >> 7;
        tmp[16 + c] = (ee2 + o2 + 64) >> 7;
        tmp[24 + c] = (ee3 + o3 + 64) >> 7;
        tmp[32 + c] = (ee3 - o3 + 64) >> 7;
        tmp[40 + c] = (ee2 - o2 + 64) >> 7;
        tmp[48 + c] = (ee1 - o1 + 64) >> 7;
        tmp[56 + c] = (ee0 - o0 + 64) >> 7;
    }
    for r in 0..8 {
        let ro = r * 8;
        let (s0, s1, s2, s3) = (tmp[ro], tmp[ro + 1], tmp[ro + 2], tmp[ro + 3]);
        let (s4, s5, s6, s7) = (tmp[ro + 4], tmp[ro + 5], tmp[ro + 6], tmp[ro + 7]);
        if (s0 | s1 | s2 | s3 | s4 | s5 | s6 | s7) == 0 {
            dst[ro..ro + 8].fill(0);
            continue;
        }
        let e0 = 64 * (s0 + s4);
        let e1 = 64 * (s0 - s4);
        let e2 = 83 * s2 + 36 * s6;
        let e3 = 36 * s2 - 83 * s6;
        let (ee0, ee1, ee2, ee3) = (e0 + e2, e1 + e3, e1 - e3, e0 - e2);
        let o0 = 89 * s1 + 75 * s3 + 50 * s5 + 18 * s7;
        let o1 = 75 * s1 - 18 * s3 - 89 * s5 - 50 * s7;
        let o2 = 50 * s1 - 89 * s3 + 18 * s5 + 75 * s7;
        let o3 = 18 * s1 - 50 * s3 + 75 * s5 - 89 * s7;
        dst[ro]     = (ee0 + o0 + 1024) >> 11;
        dst[ro + 1] = (ee1 + o1 + 1024) >> 11;
        dst[ro + 2] = (ee2 + o2 + 1024) >> 11;
        dst[ro + 3] = (ee3 + o3 + 1024) >> 11;
        dst[ro + 4] = (ee3 - o3 + 1024) >> 11;
        dst[ro + 5] = (ee2 - o2 + 1024) >> 11;
        dst[ro + 6] = (ee1 - o1 + 1024) >> 11;
        dst[ro + 7] = (ee0 - o0 + 1024) >> 11;
    }
}

/// Quantizes and dequantizes an 8x8 DCT block; returns true when all coeffs are zero.
pub fn quantize_8x8(
    coef: &[i32; 64],
    qtab: &[i32; 64],
    is_intra: bool,
    qout: &mut [i32; 64],
    dqout: &mut [i32; 64],
) -> bool {
    let mut all_zero = true;
    for i in 0..64 {
        let qs = qtab[i].max(1);
        let rnd = if is_intra { qs / 2 } else { qs / 4 };
        let c = coef[i];
        let mag = (c.abs() + rnd) / qs;
        let q = if c < 0 { -mag } else { mag };
        qout[i] = q;
        dqout[i] = q * qs;
        if q != 0 {
            all_zero = false;
        }
    }
    all_zero
}

#[inline]
pub fn push_i16_col(main: &mut Vec<u8>, ovf: &mut Vec<u8>, v: i32) {
    if (-127..=127).contains(&v) {
        main.push(v as i8 as u8);
    } else {
        main.push(ESC_I8 as u8);
        let clamped = v.clamp(i16::MIN as i32, i16::MAX as i32) as i16;
        ovf.extend_from_slice(&clamped.to_le_bytes());
    }
}

#[inline]
pub fn pop_i16_col(main: &[u8], mi: &mut usize, ovf: &[u8], oi: &mut usize) -> Result<i32, String> {
    let b = *main.get(*mi).ok_or("truncated columnar stream")? as i8;
    *mi += 1;
    if b != ESC_I8 {
        return Ok(i32::from(b));
    }
    if *oi + 2 > ovf.len() {
        return Err("truncated columnar escape stream".into());
    }
    let v = i16::from_le_bytes([ovf[*oi], ovf[*oi + 1]]);
    *oi += 2;
    Ok(i32::from(v))
}

/// Packs multiple byte streams into a length-prefixed zstd envelope.
pub fn pack_zstd_streams(streams: &[&[u8]], zstd_level: i32) -> Result<Vec<u8>, String> {
    let cnt = u32::try_from(streams.len()).map_err(|_| "too many streams")?;
    let mut total = 4usize.checked_add(streams.len().checked_mul(4).ok_or("stream header overflow")?)
        .ok_or("stream header overflow")?;
    for s in streams {
        u32::try_from(s.len()).map_err(|_| "stream exceeds 4 GiB")?;
        total = total.checked_add(s.len()).ok_or("stream payload overflow")?;
    }
    let mut raw = Vec::with_capacity(total);
    raw.extend_from_slice(&cnt.to_le_bytes());
    for s in streams {
        raw.extend_from_slice(&(s.len() as u32).to_le_bytes());
    }
    for s in streams {
        raw.extend_from_slice(s);
    }
    let comp = zstd_ffi::compress(&raw, zstd_level)?;
    let mut out = Vec::with_capacity(4 + comp.len());
    out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    out.extend_from_slice(&comp);
    Ok(out)
}

pub type UnpackedStreams = (Vec<u8>, Vec<(usize, usize)>);

/// Unpacks and strictly bounds-checks a zstd-compressed columnar stream envelope.
pub fn unpack_zstd_streams(blob: &[u8], expected_count: usize) -> Result<UnpackedStreams, String> {
    if blob.len() < 4 {
        return Err("truncated stream envelope header".into());
    }
    let raw_len = u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]) as usize;
    if !(4..=MAX_UNPACK_BYTES).contains(&raw_len) {
        return Err(format!("invalid unpacked stream size: {raw_len}"));
    }
    let raw = zstd_ffi::decompress(&blob[4..], raw_len)?;
    let cnt = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    if cnt != expected_count {
        return Err(format!("stream count mismatch: got {cnt}, expected {expected_count}"));
    }
    let hdr_bytes = 4usize.checked_add(cnt.checked_mul(4).ok_or("stream count overflow")?)
        .ok_or("stream count overflow")?;
    if hdr_bytes > raw.len() {
        return Err("truncated stream directory".into());
    }
    let mut ranges = Vec::with_capacity(cnt);
    let mut off = hdr_bytes;
    for i in 0..cnt {
        let len_off = 4 + i * 4;
        let ln = u32::from_le_bytes([raw[len_off], raw[len_off + 1], raw[len_off + 2], raw[len_off + 3]]) as usize;
        let end = off.checked_add(ln).ok_or("stream range overflow")?;
        if end > raw.len() {
            return Err("stream extends past unpacked buffer".into());
        }
        ranges.push((off, end));
        off = end;
    }
    if off != raw.len() {
        return Err("trailing bytes in unpacked stream envelope".into());
    }
    Ok((raw, ranges))
}

#[cfg(test)]
mod tests {
    use super::*;

    const T8: [[i32; 8]; 8] = [
        [64, 64, 64, 64, 64, 64, 64, 64],
        [89, 75, 50, 18, -18, -50, -75, -89],
        [83, 36, -36, -83, -83, -36, 36, 83],
        [75, -18, -89, -50, 50, 89, 18, -75],
        [64, -64, -64, 64, 64, -64, -64, 64],
        [50, -89, 18, 75, -75, -18, 89, -50],
        [36, -83, 83, -36, -36, 83, -83, 36],
        [18, -50, 75, -89, 89, -75, 50, -18],
    ];

    #[test]
    fn test_dct_butterfly_and_roundtrip() {
        let mut seed = 0x1234_5678u32;
        for case in 0..20 {
            let mut src = [0i32; 64];
            for v in &mut src {
                if case < 3 {
                    *v = [0, 100, 255][case];
                } else {
                    seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    *v = (seed as i32 % 511) - 255;
                }
            }
            let (mut tmp, mut ref_c) = ([0i32; 64], [0i32; 64]);
            for r in 0..8 {
                for c in 0..8 {
                    let s: i32 = (0..8).map(|k| T8[c][k] * src[r * 8 + k]).sum();
                    tmp[r * 8 + c] = (s + 2) >> 2;
                }
            }
            for r in 0..8 {
                for c in 0..8 {
                    let s: i32 = (0..8).map(|k| T8[r][k] * tmp[k * 8 + c]).sum();
                    ref_c[r * 8 + c] = (s + 512) >> 10;
                }
            }
            let (mut coef, mut rec) = ([0i32; 64], [0i32; 64]);
            fdct8x8(&src, &mut coef);
            assert_eq!(coef, ref_c);
            idct8x8(&coef, &mut rec);
            let lim = if case < 3 { 1 } else { 3 };
            for i in 0..64 {
                assert!((rec[i] - src[i]).abs() <= lim, "case={case} i={i}: {} vs {}", rec[i], src[i]);
            }
        }
    }

    #[test]
    fn test_quantize_and_columnar_streams() {
        let qt = build_qtab(2.0, false);
        assert!(build_qtab(2.0, true)[0] >= qt[0]);
        let (mut q, mut dq) = ([0i32; 64], [0i32; 64]);
        assert!(quantize_8x8(&[0i32; 64], &qt, false, &mut q, &mut dq));
        let mut coef = [0i32; 64];
        coef[0] = 100;
        coef[1] = -100;
        assert!(!quantize_8x8(&coef, &qt, true, &mut q, &mut dq));
        assert_eq!(q[0], -q[1]);
        assert_eq!(dq[0], -dq[1]);

        let (mut main, mut ovf) = (Vec::new(), Vec::new());
        let samples = [-32768, -128, -127, 0, 127, 128, 32767];
        for &v in &samples {
            push_i16_col(&mut main, &mut ovf, v);
        }
        let (mut mi, mut oi) = (0usize, 0usize);
        for &v in &samples {
            assert_eq!(pop_i16_col(&main, &mut mi, &ovf, &mut oi).unwrap(), v);
        }
        assert!(pop_i16_col(&main, &mut mi, &ovf, &mut oi).is_err());

        let packed = pack_zstd_streams(&[&main, &ovf], 3).unwrap();
        let (raw, rng) = unpack_zstd_streams(&packed, 2).unwrap();
        assert_eq!(&raw[rng[0].0..rng[0].1], main.as_slice());
        assert_eq!(&raw[rng[1].0..rng[1].1], ovf.as_slice());
        assert!(unpack_zstd_streams(&packed[..packed.len() - 1], 2).is_err());
        assert!(unpack_zstd_streams(&packed, 3).is_err());
        assert!(unpack_zstd_streams(&[0u8; 2], 2).is_err());
    }
}
