// Multi-plane reversible tensor codec with per-plane entropy bypass and MDL gate.
use crate::router::shannon_entropy;
use crate::tensor_parse::TensorDtype;
use crate::zstd_ffi;

pub const PLANE_ENTROPY_STORE_THRESHOLD: f32 = 7.85;
const ENVELOPE_VER: u8 = 1;
const HEADER_LEN: usize = 12;
const PLANE_ENTRY_LEN: usize = 9;
const PLANE_STORE: u8 = 0;
const PLANE_ZSTD: u8 = 1;

fn split_ranges(body: &[u8], stride: usize, ranges: &[(usize, usize)]) -> Vec<Vec<u8>> {
    let n = body.len() / stride;
    let mut planes: Vec<Vec<u8>> = ranges
        .iter()
        .map(|(a, b)| Vec::with_capacity(n * (b - a)))
        .collect();
    for chunk in body.chunks_exact(stride) {
        for (p, &(a, b)) in planes.iter_mut().zip(ranges.iter()) {
            p.extend_from_slice(&chunk[a..b]);
        }
    }
    planes
}

fn join_ranges(planes: &[Vec<u8>], n: usize, stride: usize, ranges: &[(usize, usize)]) -> Result<Vec<u8>, String> {
    if planes.len() != ranges.len() {
        return Err("tensor plane count mismatch".into());
    }
    for (p, &(a, b)) in planes.iter().zip(ranges.iter()) {
        if p.len() != n * (b - a) {
            return Err("tensor plane byte length mismatch".into());
        }
    }
    let mut out = vec![0u8; n * stride];
    for i in 0..n {
        let base = i * stride;
        for (p, &(a, b)) in planes.iter().zip(ranges.iter()) {
            let w = b - a;
            out[base + a..base + b].copy_from_slice(&p[i * w..(i + 1) * w]);
        }
    }
    Ok(out)
}

fn split_byte_shuffle(body: &[u8], stride: usize) -> Vec<Vec<u8>> {
    let n = body.len() / stride;
    let mut planes = vec![Vec::with_capacity(n); stride];
    for chunk in body.chunks_exact(stride) {
        for k in 0..stride {
            planes[k].push(chunk[k]);
        }
    }
    planes
}

fn join_byte_shuffle(planes: &[Vec<u8>], n: usize, stride: usize) -> Result<Vec<u8>, String> {
    if planes.len() != stride || planes.iter().any(|p| p.len() != n) {
        return Err("byte-shuffle plane length mismatch".into());
    }
    let mut out = vec![0u8; n * stride];
    for i in 0..n {
        let base = i * stride;
        for (k, plane) in planes.iter().enumerate() {
            out[base + k] = plane[i];
        }
    }
    Ok(out)
}

fn split_bf16(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 2;
    let mut exp = Vec::with_capacity(n);
    let mut rest = Vec::with_capacity(n);
    for c in body.as_chunks::<2>().0 {
        let r = u16::from_le_bytes([c[0], c[1]]).rotate_left(1);
        exp.push((r >> 8) as u8);
        rest.push(r as u8);
    }
    vec![exp, rest]
}

fn join_bf16(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 2 || planes[0].len() != n || planes[1].len() != n {
        return Err("BF16 plane length mismatch".into());
    }
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let r = ((planes[0][i] as u16) << 8) | planes[1][i] as u16;
        out.extend_from_slice(&r.rotate_right(1).to_le_bytes());
    }
    Ok(out)
}

fn split_f16(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 2;
    let mut exp = Vec::with_capacity(n);
    let mut sm = Vec::with_capacity((11 * n).div_ceil(8));
    let mut acc = 0u64;
    let mut bits = 0u32;
    for c in body.as_chunks::<2>().0 {
        let w = u16::from_le_bytes([c[0], c[1]]);
        exp.push(((w >> 10) & 0x1F) as u8);
        let v = (((w >> 15) << 10) | (w & 0x03FF)) as u64;
        acc |= v << bits;
        bits += 11;
        while bits >= 8 {
            sm.push(acc as u8);
            acc >>= 8;
            bits -= 8;
        }
    }
    if bits > 0 {
        sm.push(acc as u8);
    }
    vec![exp, sm]
}

fn join_f16(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    let sm_len = (11 * n).div_ceil(8);
    if planes.len() != 2 || planes[0].len() != n || planes[1].len() != sm_len {
        return Err("F16 plane length mismatch".into());
    }
    let mut out = Vec::with_capacity(n * 2);
    let mut pos = 0usize;
    let mut acc = 0u64;
    let mut bits = 0u32;
    for i in 0..n {
        while bits < 11 {
            acc |= (*planes[1].get(pos).ok_or("F16 truncated mantissa")? as u64) << bits;
            pos += 1;
            bits += 8;
        }
        let v = (acc & 0x07FF) as u16;
        acc >>= 11;
        bits -= 11;
        let w = ((v & 0x0400) << 5) | ((planes[0][i] as u16) << 10) | (v & 0x03FF);
        out.extend_from_slice(&w.to_le_bytes());
    }
    Ok(out)
}

fn split_f32(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 4;
    let mut p = [Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n)];
    for c in body.as_chunks::<4>().0 {
        let b = u32::from_le_bytes([c[0], c[1], c[2], c[3]]).rotate_left(1).to_le_bytes();
        p[0].push(b[3]);
        p[1].push(b[2]);
        p[2].push(b[1]);
        p[3].push(b[0]);
    }
    p.to_vec()
}

fn join_f32(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 4 || planes.iter().any(|p| p.len() != n) {
        return Err("F32 plane length mismatch".into());
    }
    let mut out = Vec::with_capacity(n * 4);
    for i in 0..n {
        let w = u32::from_le_bytes([planes[3][i], planes[2][i], planes[1][i], planes[0][i]]).rotate_right(1);
        out.extend_from_slice(&w.to_le_bytes());
    }
    Ok(out)
}

// MXFP4 17B block: dE8M0 ZigZag, raw sign bits, max(mag)==7 mask, split 6-bit mag pairs.
fn split_mxfp4(body: &[u8]) -> Vec<Vec<u8>> {
    let n = body.len() / 17;
    let mut zz_dexp = Vec::with_capacity(n);
    let mut sign_bits = Vec::with_capacity(n * 4);
    let mut max7_bits = vec![0u8; n.div_ceil(8)];
    let mut mag_m6 = Vec::with_capacity(n * 8);
    let mut mag_m7 = Vec::with_capacity(n * 8);
    let mut prev = 0u8;
    for (i, blk) in body.as_chunks::<17>().0.iter().enumerate() {
        let exp = blk[0];
        let d = exp.wrapping_sub(prev) as i8;
        zz_dexp.push(((d << 1) ^ (d >> 7)) as u8);
        prev = exp;
        let mut s_word = 0u32;
        let mut bmax = 0u8;
        let mut pair = [0u8; 16];
        for j in 0..16 {
            let b = blk[1 + j];
            let lo = b & 0x0F;
            let hi = b >> 4;
            s_word |= (((lo >> 3) & 1) as u32) << (2 * j);
            s_word |= (((hi >> 3) & 1) as u32) << (2 * j + 1);
            let mlo = lo & 0x07;
            let mhi = hi & 0x07;
            bmax = bmax.max(mlo).max(mhi);
            pair[j] = mlo | (mhi << 3);
        }
        sign_bits.extend_from_slice(&s_word.to_le_bytes());
        if bmax == 7 {
            max7_bits[i / 8] |= 1 << (i % 8);
            mag_m7.extend_from_slice(&pair);
        } else {
            mag_m6.extend_from_slice(&pair);
        }
    }
    vec![zz_dexp, sign_bits, max7_bits, mag_m6, mag_m7]
}

fn join_mxfp4(planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    if planes.len() != 5 {
        return Err("MXFP4 plane count mismatch".into());
    }
    let (zz, sb, m7b, m6, m7) = (&planes[0], &planes[1], &planes[2], &planes[3], &planes[4]);
    if zz.len() != n || sb.len() != n * 4 || m7b.len() != n.div_ceil(8) {
        return Err("MXFP4 control plane length mismatch".into());
    }
    let mut cnt7 = 0usize;
    for i in 0..n {
        if (m7b[i / 8] >> (i % 8)) & 1 == 1 {
            cnt7 += 1;
        }
    }
    if m7.len() != cnt7 * 16 || m6.len() != (n - cnt7) * 16 {
        return Err("MXFP4 magnitude plane length mismatch".into());
    }
    let mut out = Vec::with_capacity(n * 17);
    let mut prev = 0u8;
    let (mut p6, mut p7) = (0usize, 0usize);
    for i in 0..n {
        let z = zz[i];
        let d = (z >> 1) ^ 0u8.wrapping_sub(z & 1);
        prev = prev.wrapping_add(d);
        out.push(prev);
        let s_word = u32::from_le_bytes([sb[i * 4], sb[i * 4 + 1], sb[i * 4 + 2], sb[i * 4 + 3]]);
        let is7 = (m7b[i / 8] >> (i % 8)) & 1 == 1;
        let pair = if is7 {
            let s = &m7[p7..p7 + 16];
            p7 += 16;
            s
        } else {
            let s = &m6[p6..p6 + 16];
            p6 += 16;
            s
        };
        for (j, &pv) in pair.iter().enumerate() {
            let mlo = pv & 0x07;
            let mhi = (pv >> 3) & 0x07;
            let slo = ((s_word >> (2 * j)) & 1) as u8;
            let shi = ((s_word >> (2 * j + 1)) & 1) as u8;
            out.push((mlo | (slo << 3)) | ((mhi | (shi << 3)) << 4));
        }
    }
    Ok(out)
}

const R_Q8_0: &[(usize, usize)] = &[(0, 1), (1, 2), (2, 34)];
const R_Q4_0: &[(usize, usize)] = &[(0, 1), (1, 2), (2, 18)];
const R_Q4_1: &[(usize, usize)] = &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 20)];
const R_Q4_K: &[(usize, usize)] = &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 16), (16, 144)];
const R_Q5_K: &[(usize, usize)] = &[(0, 1), (1, 2), (2, 3), (3, 4), (4, 16), (16, 48), (48, 176)];
const R_Q6_K: &[(usize, usize)] = &[(0, 128), (128, 192), (192, 208), (208, 209), (209, 210)];

fn split_planes(dtype: TensorDtype, body: &[u8]) -> Option<Vec<Vec<u8>>> {
    Some(match dtype {
        TensorDtype::BF16 => split_bf16(body),
        TensorDtype::F16 => split_f16(body),
        TensorDtype::F32 => split_f32(body),
        TensorDtype::F64 | TensorDtype::I64 | TensorDtype::U64 => split_byte_shuffle(body, 8),
        TensorDtype::I32 | TensorDtype::U32 => split_byte_shuffle(body, 4),
        TensorDtype::I16 | TensorDtype::U16 => split_byte_shuffle(body, 2),
        TensorDtype::Q8_0 => split_ranges(body, 34, R_Q8_0),
        TensorDtype::Mxfp4 => split_mxfp4(body),
        TensorDtype::Q4_0 => split_ranges(body, 18, R_Q4_0),
        TensorDtype::Q4_1 => split_ranges(body, 20, R_Q4_1),
        TensorDtype::Q4_K => split_ranges(body, 144, R_Q4_K),
        TensorDtype::Q5_K => split_ranges(body, 176, R_Q5_K),
        TensorDtype::Q6_K => split_ranges(body, 210, R_Q6_K),
        TensorDtype::I8 | TensorDtype::U8 | TensorDtype::Unknown => return None,
    })
}

fn join_planes(dtype: TensorDtype, planes: &[Vec<u8>], n: usize) -> Result<Vec<u8>, String> {
    match dtype {
        TensorDtype::BF16 => join_bf16(planes, n),
        TensorDtype::F16 => join_f16(planes, n),
        TensorDtype::F32 => join_f32(planes, n),
        TensorDtype::F64 | TensorDtype::I64 | TensorDtype::U64 => join_byte_shuffle(planes, n, 8),
        TensorDtype::I32 | TensorDtype::U32 => join_byte_shuffle(planes, n, 4),
        TensorDtype::I16 | TensorDtype::U16 => join_byte_shuffle(planes, n, 2),
        TensorDtype::Q8_0 => join_ranges(planes, n, 34, R_Q8_0),
        TensorDtype::Mxfp4 => join_mxfp4(planes, n),
        TensorDtype::Q4_0 => join_ranges(planes, n, 18, R_Q4_0),
        TensorDtype::Q4_1 => join_ranges(planes, n, 20, R_Q4_1),
        TensorDtype::Q4_K => join_ranges(planes, n, 144, R_Q4_K),
        TensorDtype::Q5_K => join_ranges(planes, n, 176, R_Q5_K),
        TensorDtype::Q6_K => join_ranges(planes, n, 210, R_Q6_K),
        TensorDtype::I8 | TensorDtype::U8 | TensorDtype::Unknown => Err("unsupported multi-plane dtype".into()),
    }
}

/// Encodes a tensor slice into a self-describing multi-plane envelope if it beats raw bytes.
pub fn encode_tensor_payload(dtype: TensorDtype, raw: &[u8], zstd_level: i32) -> Option<Vec<u8>> {
    let stride = dtype.block_stride();
    if stride <= 1 || raw.len() < stride * 16 {
        return None;
    }
    let n_units = raw.len() / stride;
    let body_len = n_units * stride;
    let planes = split_planes(dtype, &raw[..body_len])?;
    let tail = &raw[body_len..];

    let mut any_zstd = false;
    let mut encoded: Vec<(u8, u32, Vec<u8>)> = Vec::with_capacity(planes.len());
    for p in planes {
        let raw_len = u32::try_from(p.len()).ok()?;
        let sample = &p[..p.len().min(8192)];
        if p.len() >= 256 && shannon_entropy(sample) > PLANE_ENTROPY_STORE_THRESHOLD {
            encoded.push((PLANE_STORE, raw_len, p));
            continue;
        }
        if let Ok(c) = zstd_ffi::compress(&p, zstd_level)
            && c.len() < p.len()
        {
            any_zstd = true;
            encoded.push((PLANE_ZSTD, raw_len, c));
        } else {
            encoded.push((PLANE_STORE, raw_len, p));
        }
    }
    if !any_zstd {
        return None;
    }

    let total_payload: usize = encoded.iter().map(|(_, _, b)| b.len()).sum();
    let total_len = HEADER_LEN + encoded.len() * PLANE_ENTRY_LEN + total_payload + tail.len();
    if total_len >= raw.len() {
        return None;
    }
    let mut out = Vec::with_capacity(total_len);
    out.push(ENVELOPE_VER);
    out.push(dtype.id());
    out.push(encoded.len() as u8);
    out.push(0);
    out.extend_from_slice(&(n_units as u32).to_le_bytes());
    out.extend_from_slice(&(tail.len() as u32).to_le_bytes());
    for (codec, rlen, buf) in &encoded {
        out.push(*codec);
        out.extend_from_slice(&rlen.to_le_bytes());
        out.extend_from_slice(&(buf.len() as u32).to_le_bytes());
    }
    for (_, _, buf) in &encoded {
        out.extend_from_slice(buf);
    }
    out.extend_from_slice(tail);
    Some(out)
}

/// Decodes a multi-plane tensor envelope and verifies exact output length.
pub fn decode_tensor_payload(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if expected_raw_len > zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES {
        return Err("tensor expected_raw_len exceeds limit".into());
    }
    if payload.len() < HEADER_LEN {
        return Err("truncated tensor envelope header".into());
    }
    if payload[0] != ENVELOPE_VER {
        return Err(format!("unsupported tensor envelope version {}", payload[0]));
    }
    let dtype = TensorDtype::from_id(payload[1]).ok_or("unknown tensor dtype id")?;
    let pcount = payload[2] as usize;
    let n_units = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    let tail_len = u32::from_le_bytes([payload[8], payload[9], payload[10], payload[11]]) as usize;
    let body_len = n_units.checked_mul(dtype.block_stride()).ok_or("tensor body overflow")?;
    if body_len.checked_add(tail_len) != Some(expected_raw_len) {
        return Err("tensor expected length mismatch".into());
    }
    let table_end = HEADER_LEN.checked_add(pcount.checked_mul(PLANE_ENTRY_LEN).ok_or("overflow")?).ok_or("overflow")?;
    if table_end > payload.len() {
        return Err("truncated tensor plane table".into());
    }
    let budget = expected_raw_len.saturating_mul(2).saturating_add(64 * 1024).min(zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES);
    let (mut pos, mut total_rlen, mut meta) = (table_end, 0usize, Vec::with_capacity(pcount));
    for i in 0..pcount {
        let e = HEADER_LEN + i * PLANE_ENTRY_LEN;
        let codec = payload[e];
        if codec != PLANE_STORE && codec != PLANE_ZSTD {
            return Err(format!("unsupported plane codec {codec}"));
        }
        let rlen = u32::from_le_bytes([payload[e + 1], payload[e + 2], payload[e + 3], payload[e + 4]]) as usize;
        let clen = u32::from_le_bytes([payload[e + 5], payload[e + 6], payload[e + 7], payload[e + 8]]) as usize;
        total_rlen = total_rlen.checked_add(rlen).ok_or("tensor total_rlen overflow")?;
        if total_rlen > budget {
            return Err("tensor cumulative plane size exceeds budget".into());
        }
        let end = pos.checked_add(clen).ok_or("plane offset overflow")?;
        if end > payload.len() {
            return Err("truncated tensor plane payload".into());
        }
        meta.push((codec, rlen, pos, end));
        pos = end;
    }
    if pos.checked_add(tail_len) != Some(payload.len()) {
        return Err("tensor envelope tail length mismatch".into());
    }
    let mut planes = Vec::with_capacity(pcount);
    for (codec, rlen, st_off, end) in meta {
        let seg = &payload[st_off..end];
        let dec = match codec {
            PLANE_STORE if seg.len() == rlen => seg.to_vec(),
            PLANE_STORE => return Err("stored plane size mismatch".into()),
            _ => zstd_ffi::decompress(seg, rlen)?,
        };
        planes.push(dec);
    }
    let mut out = join_planes(dtype, &planes, n_units)?;
    out.extend_from_slice(&payload[pos..]);
    if out.len() != expected_raw_len {
        return Err(format!("tensor decoded size mismatch: {} != {}", out.len(), expected_raw_len));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pseudo_noise(len: usize, seed: u64) -> Vec<u8> {
        let mut s = seed;
        (0..len).map(|_| { s ^= s << 13; s ^= s >> 7; s ^= s << 17; s as u8 }).collect()
    }

    #[test]
    fn test_all_dtypes_roundtrip_and_tail() {
        let dtypes = [
            TensorDtype::BF16, TensorDtype::F16, TensorDtype::F32, TensorDtype::F64,
            TensorDtype::I16, TensorDtype::U16, TensorDtype::I32, TensorDtype::U32,
            TensorDtype::I64, TensorDtype::U64, TensorDtype::Q8_0, TensorDtype::Mxfp4,
            TensorDtype::Q4_0, TensorDtype::Q4_1, TensorDtype::Q4_K, TensorDtype::Q5_K,
            TensorDtype::Q6_K,
        ];
        for dt in dtypes {
            let stride = dt.block_stride();
            let mut raw = vec![0u8; stride * 256 + 3];
            for (i, b) in raw.iter_mut().enumerate() {
                let off = i % stride;
                *b = if off == 0 || off == stride - 1 { 0x3F } else { ((i * 37) ^ (i / stride)) as u8 };
            }
            let enc = encode_tensor_payload(dt, &raw, 3)
                .unwrap_or_else(|| panic!("expected compression for {:?}", dt));
            assert!(enc.len() < raw.len());
            let dec = decode_tensor_payload(&enc, raw.len()).unwrap();
            assert_eq!(dec, raw, "round-trip mismatch for {:?}", dt);
        }
    }

    #[test]
    fn test_bf16_gain_and_high_entropy_bypass() {
        let mut s = 0x1234_5678_9ABC_DEF0u64;
        let mut bf16 = Vec::with_capacity(65536);
        for _ in 0..32768 {
            s ^= s << 13; s ^= s >> 7; s ^= s << 17;
            let sign = ((s & 1) as u16) << 15;
            let exp = (124 + ((s >> 1) % 3) as u16) << 7;
            let mant = ((s >> 8) & 0x7F) as u16;
            bf16.extend_from_slice(&(sign | exp | mant).to_le_bytes());
        }
        let enc = encode_tensor_payload(TensorDtype::BF16, &bf16, 3).unwrap();
        assert!((enc.len() as f64) < (bf16.len() as f64) * 0.70, "BF16 ratio too high: {}", enc.len());
        assert_eq!(decode_tensor_payload(&enc, bf16.len()).unwrap(), bf16);

        let noise = pseudo_noise(65536, 0xCAFE_BABE_DEAD_BEEF);
        assert!(encode_tensor_payload(TensorDtype::U32, &noise, 3).is_none());
    }
}
