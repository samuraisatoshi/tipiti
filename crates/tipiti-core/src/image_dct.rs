// Pure-Rust HEVC-T8 8x8 integer DCT lossy codec for 8/10/16-bit image color planes.
use crate::dct_t8::{
    ZIGZAG8, build_qtab, fdct8x8, idct8x8, pack_zstd_streams, pop_i16_col, push_i16_col,
    quantize_8x8, unpack_zstd_streams,
};
use crate::lossy::quality_to_dct_scale;

fn plane_params(bits: u8, quality: u8, is_chroma: bool, is_exr: bool) -> (u8, i32, i32, i32, [i32; 64]) {
    let shift = if is_exr { 2u8 } else { bits.saturating_sub(12) };
    let eff_bits = bits - shift;
    let depth_mul = if is_exr { 4.0 } else { f64::from(1i32 << (eff_bits - 8)) };
    let maxv = (1i32 << bits) - 1;
    let mid = 1i32 << (eff_bits - 1);
    let qtab = build_qtab(quality_to_dct_scale(quality) * depth_mul, is_chroma);
    (shift, mid, maxv, if shift > 0 { 1 << (shift - 1) } else { 0 }, qtab)
}

#[allow(clippy::too_many_arguments)]
fn encode_plane_dct(
    plane: &[i32],
    w: usize,
    h: usize,
    bits: u8,
    quality: u8,
    is_chroma: bool,
    is_exr: bool,
    zstd_level: i32,
) -> Result<(Vec<u8>, Vec<i32>), String> {
    let (shift, mid, maxv, half_rnd, qtab) = plane_params(bits, quality, is_chroma, is_exr);
    let (nbx, nby) = (w.div_ceil(8), h.div_ceil(8));
    let mut rec = vec![0i32; w * h];
    let mut main: Vec<Vec<u8>> = (0..64).map(|_| Vec::with_capacity(nbx * nby)).collect();
    let mut ovf: Vec<Vec<u8>> = (0..64).map(|_| Vec::new()).collect();
    let (mut src, mut coef, mut q, mut dq, mut inv) = ([0i32; 64], [0i32; 64], [0i32; 64], [0i32; 64], [0i32; 64]);
    let mut prev_row_dc = 0i32;

    for byi in 0..nby {
        let mut prev_dc = prev_row_dc;
        let by = byi * 8;
        for bxi in 0..nbx {
            let bx = bxi * 8;
            for dy in 0..8 {
                let sy = (by + dy).min(h - 1);
                for dx in 0..8 {
                    let v = plane[sy * w + (bx + dx).min(w - 1)];
                    src[dy * 8 + dx] = if is_chroma { v >> shift } else { (v >> shift) - mid };
                }
            }
            fdct8x8(&src, &mut coef);
            quantize_8x8(&coef, &qtab, true, &mut q, &mut dq);
            let dc_diff = q[0] - prev_dc;
            prev_dc = q[0];
            if bxi == 0 { prev_row_dc = q[0]; }
            push_i16_col(&mut main[0], &mut ovf[0], dc_diff);
            for (k, &zz) in ZIGZAG8.iter().enumerate().skip(1) {
                push_i16_col(&mut main[k], &mut ovf[k], q[zz]);
            }
            idct8x8(&dq, &mut inv);
            for dy in 0..8 {
                if by + dy >= h { break; }
                for dx in 0..8 {
                    if bx + dx >= w { break; }
                    let r = inv[dy * 8 + dx];
                    rec[(by + dy) * w + (bx + dx)] = if is_chroma {
                        (r << shift).clamp(-maxv, maxv)
                    } else {
                        (((r + mid) << shift) + half_rnd).clamp(0, maxv)
                    };
                }
            }
        }
    }
    let mut refs: Vec<&[u8]> = Vec::with_capacity(128);
    for m in &main { refs.push(m); }
    for o in &ovf { refs.push(o); }
    Ok((pack_zstd_streams(&refs, zstd_level)?, rec))
}

fn decode_plane_dct(
    blob: &[u8],
    w: usize,
    h: usize,
    bits: u8,
    quality: u8,
    is_chroma: bool,
    is_exr: bool,
) -> Result<Vec<i32>, String> {
    let (shift, mid, maxv, half_rnd, qtab) = plane_params(bits, quality, is_chroma, is_exr);
    let (raw, rng) = unpack_zstd_streams(blob, 128)?;
    let (nbx, nby) = (w.div_ceil(8), h.div_ceil(8));
    let mut mi = [0usize; 64];
    let mut oi = [0usize; 64];
    let mut rec = vec![0i32; w * h];
    let (mut dq, mut inv) = ([0i32; 64], [0i32; 64]);
    let mut prev_row_dc = 0i32;

    for byi in 0..nby {
        let mut prev_dc = prev_row_dc;
        let by = byi * 8;
        for bxi in 0..nbx {
            let bx = bxi * 8;
            let dc_diff = pop_i16_col(&raw[rng[0].0..rng[0].1], &mut mi[0], &raw[rng[64].0..rng[64].1], &mut oi[0])?;
            let dc = prev_dc + dc_diff;
            prev_dc = dc;
            if bxi == 0 { prev_row_dc = dc; }
            dq[0] = dc * qtab[0];
            for (k, &zz) in ZIGZAG8.iter().enumerate().skip(1) {
                let qv = pop_i16_col(&raw[rng[k].0..rng[k].1], &mut mi[k], &raw[rng[64 + k].0..rng[64 + k].1], &mut oi[k])?;
                dq[zz] = qv * qtab[zz];
            }
            idct8x8(&dq, &mut inv);
            for dy in 0..8 {
                if by + dy >= h { break; }
                for dx in 0..8 {
                    if bx + dx >= w { break; }
                    let r = inv[dy * 8 + dx];
                    rec[(by + dy) * w + (bx + dx)] = if is_chroma {
                        (r << shift).clamp(-maxv, maxv)
                    } else {
                        (((r + mid) << shift) + half_rnd).clamp(0, maxv)
                    };
                }
            }
        }
    }
    Ok(rec)
}

/// Encodes all color planes with HEVC-T8 8x8 DCT in parallel when large enough.
pub fn encode_color_planes_dct(
    planes: &[Vec<i32>],
    w: usize,
    h: usize,
    bits: u8,
    quality: u8,
    is_exr: bool,
    zstd_level: i32,
) -> Result<(Vec<u8>, Vec<Vec<i32>>), String> {
    if planes.is_empty() || planes.len() > 4 || w == 0 || h == 0 {
        return Err("invalid image DCT plane dimensions".into());
    }
    type PlaneRes = Result<(Vec<u8>, Vec<i32>), String>;
    let results: Vec<PlaneRes> = if planes.len() > 1 && w.saturating_mul(h) >= 65_536 {
        std::thread::scope(|s| {
            let hs: Vec<_> = planes
                .iter()
                .enumerate()
                .map(|(i, p)| s.spawn(move || encode_plane_dct(p, w, h, bits, quality, i > 0, is_exr, zstd_level)))
                .collect();
            hs.into_iter().map(|hj| hj.join().unwrap_or_else(|_| Err("image DCT worker panicked".into()))).collect()
        })
    } else {
        planes.iter().enumerate().map(|(i, p)| encode_plane_dct(p, w, h, bits, quality, i > 0, is_exr, zstd_level)).collect()
    };
    let (mut blobs, mut recs) = (Vec::with_capacity(results.len()), Vec::with_capacity(results.len()));
    for r in results {
        let (b, rec) = r?;
        blobs.push(b);
        recs.push(rec);
    }
    let total = 1 + blobs.len() * 4 + blobs.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.push(blobs.len() as u8);
    for b in &blobs { out.extend_from_slice(&(b.len() as u32).to_le_bytes()); }
    for b in &blobs { out.extend_from_slice(b); }
    Ok((out, recs))
}

/// Decodes HEVC-T8 DCT color planes back to integer samples in parallel when large enough.
pub fn decode_color_planes_dct(
    blob: &[u8],
    plane_count: usize,
    w: usize,
    h: usize,
    bits: u8,
    quality: u8,
    is_exr: bool,
) -> Result<Vec<Vec<i32>>, String> {
    if blob.is_empty() || blob[0] as usize != plane_count || plane_count == 0 || plane_count > 4 {
        return Err("invalid image DCT plane table".into());
    }
    let tbl_end = 1 + plane_count * 4;
    if tbl_end > blob.len() { return Err("truncated image DCT directory".into()); }
    let mut slices = Vec::with_capacity(plane_count);
    let mut pos = tbl_end;
    for i in 0..plane_count {
        let o = 1 + i * 4;
        let ln = u32::from_le_bytes([blob[o], blob[o + 1], blob[o + 2], blob[o + 3]]) as usize;
        let end = pos.checked_add(ln).ok_or("image DCT slice overflow")?;
        if end > blob.len() { return Err("truncated image DCT plane".into()); }
        slices.push(&blob[pos..end]);
        pos = end;
    }
    if pos != blob.len() { return Err("trailing bytes in image DCT payload".into()); }
    let results: Vec<Result<Vec<i32>, String>> = if plane_count > 1 && w.saturating_mul(h) >= 65_536 {
        std::thread::scope(|s| {
            let hs: Vec<_> = slices
                .iter()
                .enumerate()
                .map(|(i, &sl)| s.spawn(move || decode_plane_dct(sl, w, h, bits, quality, i > 0, is_exr)))
                .collect();
            hs.into_iter().map(|hj| hj.join().unwrap_or_else(|_| Err("image DCT decode panicked".into()))).collect()
        })
    } else {
        slices.iter().enumerate().map(|(i, &sl)| decode_plane_dct(sl, w, h, bits, quality, i > 0, is_exr)).collect()
    };
    results.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn psnr(a: &[i32], b: &[i32], maxv: f64) -> f64 {
        let mse: f64 = a.iter().zip(b).map(|(&x, &y)| f64::from(x - y).powi(2)).sum::<f64>() / a.len() as f64;
        if mse == 0.0 { 99.0 } else { 10.0 * (maxv * maxv / mse).log10() }
    }

    #[test]
    fn test_image_dct_overflow_odd_dims_and_monotonic_psnr() {
        let (w, h) = (73usize, 67usize);
        let checker: Vec<i32> = (0..w * h).map(|i| if ((i % w) / 4 + (i / w) / 4) % 2 == 0 { 0 } else { 65535 }).collect();
        for is_exr in [false, true] {
            let (b, rec_e) = encode_color_planes_dct(std::slice::from_ref(&checker), w, h, 16, 99, is_exr, 3).unwrap();
            let rec_d = decode_color_planes_dct(&b, 1, w, h, 16, 99, is_exr).unwrap();
            assert_eq!(rec_e, rec_d);
        }

        let y: Vec<i32> = (0..w * h).map(|i| (((i % w) * 600 + (i / w) * 400) & 0xFFFF) as i32).collect();
        let mut prev = 100.0;
        for q in [92u8, 82, 68, 52] {
            let (blob, re) = encode_color_planes_dct(std::slice::from_ref(&y), w, h, 16, q, false, 3).unwrap();
            let rd = decode_color_planes_dct(&blob, 1, w, h, 16, q, false).unwrap();
            assert_eq!(re, rd);
            let p = psnr(&y, &rd[0], 65535.0);
            assert!(p < prev, "PSNR must drop with q: q={q} p={p:.2} prev={prev:.2}");
            prev = p;
        }
    }
}
