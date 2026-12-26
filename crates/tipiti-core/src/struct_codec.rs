// Deterministic fixed-stride binary struct codec using entropy-guided delta planes.
use crate::router::shannon_entropy;
use crate::zstd_ffi;

const FORMAT_VER: u8 = 1;
const MIN_BLOCK_LEN: usize = 4096;
const PROBE_BYTES: usize = 32768;
const MIN_STRIDE: usize = 4;
const MAX_STRIDE: usize = 96;
const MIN_STRIDE_GAIN: f32 = 0.40;
const DELTA_GAIN_MIN: f32 = 0.50;
const STORE_ENTROPY_THRESHOLD: f32 = 7.20;
const MAX_HDR_SCAN: usize = 192;

const TR_DELTA_U64: u8 = 1;
const TR_DELTA_U32: u8 = 2;
const TR_DELTA_U16: u8 = 3;
const TR_BYTE_PLANES: u8 = 4;
const TR_STORE: u8 = 5;

#[derive(Clone, Copy, Debug)]
struct FieldSpec { off: u16, sz: u16, tr: u8 }

fn read_u16(b: &[u8], off: usize) -> u16 { u16::from_le_bytes([b[off], b[off + 1]]) }
fn read_u32(b: &[u8], off: usize) -> u32 { u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
fn read_u64(b: &[u8], off: usize) -> u64 { u64::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3], b[off + 4], b[off + 5], b[off + 6], b[off + 7]]) }
fn tr_size(tr: u8) -> usize { match tr { TR_DELTA_U64 => 8, TR_DELTA_U32 => 4, TR_DELTA_U16 => 2, _ => 0 } }

fn detect_stride(sample: &[u8], global_ent: f32) -> Option<usize> {
    let steady = &sample[2048.min(sample.len() / 4)..];
    let (mut best_stride, mut best_score, mut col) = (0usize, 0.0f32, Vec::with_capacity(300));
    for stride in MIN_STRIDE..=MAX_STRIDE {
        let nrec = (steady.len() / stride).min(300);
        if nrec < 64 { continue; }
        let mut ent_sum = 0.0f32;
        for off in 0..stride {
            col.clear();
            for r in 0..nrec { col.push(steady[r * stride + off]); }
            ent_sum += shannon_entropy(&col);
        }
        let adj = (global_ent - ent_sum / stride as f32) - 0.003 * stride as f32;
        if adj > best_score + 0.02 { best_score = adj; best_stride = stride; }
    }
    (best_stride > 0 && best_score >= MIN_STRIDE_GAIN).then_some(best_stride)
}

fn detect_header_bytes(sample: &[u8], stride: usize) -> usize {
    let steady_start = 2048.min(sample.len() / 4);
    let base_phase = steady_start % stride;
    let ref_n = ((sample.len() - steady_start) / stride).min(250);
    let limit = MAX_HDR_SCAN.min(sample.len().saturating_sub(stride * 20));
    if limit == 0 || ref_n < 16 { return 0; }
    // Build per-phase steady-state 256-bit presence masks and cardinalities.
    let (mut masks, mut cards) = (vec![[0u64; 4]; stride * stride], vec![0u16; stride * stride]);
    for ph in 0..stride {
        let start = steady_start + ((ph + stride - base_phase) % stride);
        let max_r = ((sample.len() - start) / stride).min(ref_n);
        for off in 0..stride {
            let (mut m, mut c) = ([0u64; 4], 0u16);
            for r in 0..max_r {
                let b = sample[start + r * stride + off] as usize;
                let (w, bit) = (b >> 6, 1u64 << (b & 63));
                if m[w] & bit == 0 { m[w] |= bit; c += 1; }
            }
            masks[ph * stride + off] = m;
            cards[ph * stride + off] = c;
        }
    }
    let (mut best_hdr, mut best_key) = (0usize, (u32::MAX, u32::MAX, 0i8, usize::MAX));
    for cand_hdr in 0..limit {
        let ph = cand_hdr % stride;
        let (mut const_bad, mut narrow_bad) = (0u32, 0u32);
        for r in 0..4 {
            let base = cand_hdr + r * stride;
            for off in 0..stride {
                let idx = ph * stride + off;
                let card = cards[idx];
                if card > 4 { continue; }
                let b = sample[base + off] as usize;
                if (masks[idx][b >> 6] & (1u64 << (b & 63))) == 0 {
                    if card == 1 { const_bad += 1; } else { narrow_bad += 1; }
                }
            }
        }
        let aligned = i8::from(cand_hdr == 0 || cand_hdr.is_multiple_of(8));
        let prev_nul = i8::from(cand_hdr > 0 && sample[cand_hdr - 1] == 0);
        let key = (const_bad, narrow_bad, -(prev_nul + aligned), cand_hdr);
        if key < best_key { best_key = key; best_hdr = cand_hdr; }
    }
    best_hdr
}

fn delta_val(body: &[u8], p: usize, tr: u8, prev: u64) -> (u64, u64) {
    match tr {
        TR_DELTA_U64 => { let v = read_u64(body, p); (v, v.wrapping_sub(prev)) }
        TR_DELTA_U32 => { let v = u64::from(read_u32(body, p)); (v, u64::from((v as u32).wrapping_sub(prev as u32))) }
        _ => { let v = u64::from(read_u16(body, p)); (v, u64::from((v as u16).wrapping_sub(prev as u16))) }
    }
}

fn delta_plane_entropy(body: &[u8], stride: usize, nrec: usize, off: usize, tr: u8) -> f32 {
    let sz = tr_size(tr);
    let (mut planes, mut prev) = (vec![Vec::with_capacity(nrec); sz], 0u64);
    for r in 0..nrec {
        let (v, d) = delta_val(body, r * stride + off, tr, prev);
        let bytes = d.to_le_bytes();
        for (bi, pl) in planes.iter_mut().enumerate() { pl.push(bytes[bi]); }
        prev = v;
    }
    planes.iter().map(|pl| shannon_entropy(pl)).sum::<f32>() / sz as f32
}

fn plan_fields(body: &[u8], stride: usize) -> Vec<FieldSpec> {
    let nrec = (body.len() / stride).min(400);
    let (mut b_ents, mut col) = (vec![0.0f32; stride], Vec::with_capacity(nrec));
    for (off, ent_slot) in b_ents.iter_mut().enumerate() {
        col.clear();
        for r in 0..nrec { col.push(body[r * stride + off]); }
        *ent_slot = shannon_entropy(&col);
    }
    let mut cands: Vec<(f32, usize, usize, u8)> = Vec::new();
    for off in 0..stride {
        for tr in [TR_DELTA_U64, TR_DELTA_U32, TR_DELTA_U16] {
            let sz = tr_size(tr);
            if off + sz > stride || !off.is_multiple_of(sz.min(4)) { continue; }
            let raw_mean = b_ents[off..off + sz].iter().sum::<f32>() / sz as f32;
            let gain = raw_mean - delta_plane_entropy(body, stride, nrec, off, tr);
            if gain > DELTA_GAIN_MIN { cands.push((gain * sz as f32 + 0.01 * sz as f32, off, sz, tr)); }
        }
    }
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (mut used, mut fields) = (vec![false; stride], Vec::new());
    for (_, off, sz, tr) in cands {
        if used[off..off + sz].iter().any(|&u| u) { continue; }
        used[off..off + sz].fill(true);
        fields.push(FieldSpec { off: off as u16, sz: sz as u16, tr });
    }
    let mut i = 0;
    while i < stride {
        if used[i] { i += 1; continue; }
        let cls = if b_ents[i] < STORE_ENTROPY_THRESHOLD { TR_BYTE_PLANES } else { TR_STORE };
        let mut j = i + 1;
        while j < stride && !used[j] && (if b_ents[j] < STORE_ENTROPY_THRESHOLD { TR_BYTE_PLANES } else { TR_STORE }) == cls { j += 1; }
        fields.push(FieldSpec { off: i as u16, sz: (j - i) as u16, tr: cls });
        i = j;
    }
    fields.sort_by_key(|f| f.off);
    fields
}

fn push_mdl(out: &mut Vec<u8>, data: &[u8], zstd_level: i32) -> Option<()> {
    let raw_len = u32::try_from(data.len()).ok()?;
    let (flag, payload) = if data.is_empty() { (0u8, Vec::new()) } else {
        match zstd_ffi::compress(data, zstd_level) {
            Ok(z) if z.len() < data.len() => (1u8, z),
            _ => (0u8, data.to_vec()),
        }
    };
    let comp_len = u32::try_from(payload.len()).ok()?;
    out.push(flag);
    out.extend_from_slice(&raw_len.to_le_bytes());
    out.extend_from_slice(&comp_len.to_le_bytes());
    out.extend_from_slice(&payload);
    Some(())
}

fn pull_mdl(buf: &[u8], pos: &mut usize, expected_len: usize) -> Result<Vec<u8>, String> {
    if *pos + 9 > buf.len() { return Err("truncated struct MDL header".into()); }
    let (flag, raw_len, comp_len) = (buf[*pos], read_u32(buf, *pos + 1) as usize, read_u32(buf, *pos + 5) as usize);
    if raw_len != expected_len { return Err("struct stream raw length mismatch".into()); }
    *pos += 9;
    let end = pos.checked_add(comp_len).ok_or("struct stream overflow")?;
    if end > buf.len() { return Err("truncated struct MDL payload".into()); }
    let chunk = &buf[*pos..end];
    *pos = end;
    match flag {
        0 if comp_len == raw_len => Ok(chunk.to_vec()),
        0 => Err("struct raw stream length mismatch".into()),
        1 => zstd_ffi::decompress(chunk, raw_len),
        _ => Err("invalid struct MDL flag".into()),
    }
}

pub fn encode_struct_block(raw: &[u8], zstd_level: i32) -> Option<Vec<u8>> {
    if raw.len() < MIN_BLOCK_LEN { return None; }
    let sample = &raw[..raw.len().min(PROBE_BYTES)];
    let stride = detect_stride(sample, shannon_entropy(sample))?;
    let hdr_len = detect_header_bytes(sample, stride);
    if hdr_len + stride * 16 > raw.len() { return None; }
    let nrec = (raw.len() - hdr_len) / stride;
    let body_end = hdr_len + nrec * stride;
    let (hdr, body, tail) = (&raw[..hdr_len], &raw[hdr_len..body_end], &raw[body_end..]);
    let fields = plan_fields(body, stride);

    let mut out = Vec::with_capacity(raw.len() / 2);
    out.push(FORMAT_VER);
    out.extend_from_slice(&u32::try_from(hdr_len).ok()?.to_le_bytes());
    out.extend_from_slice(&u16::try_from(stride).ok()?.to_le_bytes());
    out.extend_from_slice(&u32::try_from(nrec).ok()?.to_le_bytes());
    out.extend_from_slice(&u16::try_from(fields.len()).ok()?.to_le_bytes());
    for f in &fields {
        out.extend_from_slice(&f.off.to_le_bytes());
        out.extend_from_slice(&f.sz.to_le_bytes());
        out.push(f.tr);
    }
    push_mdl(&mut out, hdr, zstd_level)?;
    push_mdl(&mut out, tail, zstd_level)?;

    let (mut planes, mut store_buf): (Vec<Vec<u8>>, Vec<u8>) = (Vec::new(), Vec::new());
    for f in &fields {
        let (off, sz) = (f.off as usize, f.sz as usize);
        match f.tr {
            TR_DELTA_U64 | TR_DELTA_U32 | TR_DELTA_U16 => {
                planes.resize_with(sz, Vec::new);
                for pl in &mut planes[..sz] { pl.clear(); pl.reserve(nrec); }
                let mut prev = 0u64;
                for r in 0..nrec {
                    let (v, d) = delta_val(body, r * stride + off, f.tr, prev);
                    let bytes = d.to_le_bytes();
                    for bi in 0..sz { planes[bi].push(bytes[bi]); }
                    prev = v;
                }
                for pl in &planes[..sz] { push_mdl(&mut out, pl, zstd_level)?; }
            }
            TR_BYTE_PLANES => {
                planes.resize_with(sz, Vec::new);
                for pl in &mut planes[..sz] { pl.clear(); pl.reserve(nrec); }
                for r in 0..nrec { for bi in 0..sz { planes[bi].push(body[r * stride + off + bi]); } }
                for pl in &planes[..sz] { push_mdl(&mut out, pl, zstd_level)?; }
            }
            TR_STORE => {
                store_buf.clear();
                store_buf.reserve(nrec * sz);
                for r in 0..nrec { let p = r * stride + off; store_buf.extend_from_slice(&body[p..p + sz]); }
                push_mdl(&mut out, &store_buf, zstd_level)?;
            }
            _ => return None,
        }
    }
    (out.len() < raw.len()).then_some(out)
}

pub fn decode_struct_block(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if expected_raw_len > zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES {
        return Err("struct expected_raw_len exceeds limit".into());
    }
    if payload.len() < 13 || payload[0] != FORMAT_VER { return Err("invalid struct block header".into()); }
    let (hdr_len, stride) = (read_u32(payload, 1) as usize, read_u16(payload, 5) as usize);
    let (nrec, nfields) = (read_u32(payload, 7) as usize, read_u16(payload, 11) as usize);
    if stride == 0 || nfields == 0 { return Err("invalid struct stride or field count".into()); }
    let mut pos = 13usize;
    if nfields.checked_mul(5).and_then(|n| pos.checked_add(n)).is_none_or(|e| e > payload.len()) {
        return Err("truncated struct field table".into());
    }
    let (mut fields, mut covered) = (Vec::with_capacity(nfields), vec![false; stride]);
    for _ in 0..nfields {
        let (off, sz, tr) = (read_u16(payload, pos) as usize, read_u16(payload, pos + 2) as usize, payload[pos + 4]);
        pos += 5;
        let end = off.checked_add(sz).ok_or("field range overflow")?;
        if sz == 0 || end > stride || covered[off..end].iter().any(|&c| c) { return Err("invalid or overlapping struct field".into()); }
        if matches!(tr, TR_DELTA_U64 | TR_DELTA_U32 | TR_DELTA_U16) && sz != tr_size(tr) { return Err("delta field size mismatch".into()); }
        covered[off..end].fill(true);
        fields.push(FieldSpec { off: off as u16, sz: sz as u16, tr });
    }
    if covered.iter().any(|&c| !c) { return Err("struct field table does not cover stride".into()); }

    let body_len = nrec.checked_mul(stride).ok_or("struct body overflow")?;
    let hdr_plus_body = hdr_len.checked_add(body_len).ok_or("struct size overflow")?;
    if hdr_plus_body > expected_raw_len { return Err("struct decoded length mismatch".into()); }
    let tail_len = expected_raw_len - hdr_plus_body;
    let (hdr, tail) = (pull_mdl(payload, &mut pos, hdr_len)?, pull_mdl(payload, &mut pos, tail_len)?);
    let total_len = expected_raw_len;

    let mut out = vec![0u8; total_len];
    out[..hdr_len].copy_from_slice(&hdr);
    out[hdr_len + body_len..].copy_from_slice(&tail);
    let body = &mut out[hdr_len..hdr_len + body_len];

    for f in fields {
        let (off, sz) = (f.off as usize, f.sz as usize);
        match f.tr {
            TR_DELTA_U64 | TR_DELTA_U32 | TR_DELTA_U16 => {
                let mut pls = Vec::with_capacity(sz);
                for _ in 0..sz {
                    pls.push(pull_mdl(payload, &mut pos, nrec)?);
                }
                let mut prev = 0u64;
                for r in 0..nrec {
                    let mut db = [0u8; 8];
                    for (slot, pl) in db.iter_mut().zip(pls.iter()).take(sz) { *slot = pl[r]; }
                    let (d, p) = (u64::from_le_bytes(db), r * stride + off);
                    prev = match f.tr {
                        TR_DELTA_U64 => { let v = prev.wrapping_add(d); body[p..p + 8].copy_from_slice(&v.to_le_bytes()); v }
                        TR_DELTA_U32 => { let v = (prev as u32).wrapping_add(d as u32); body[p..p + 4].copy_from_slice(&v.to_le_bytes()); u64::from(v) }
                        _ => { let v = (prev as u16).wrapping_add(d as u16); body[p..p + 2].copy_from_slice(&v.to_le_bytes()); u64::from(v) }
                    };
                }
            }
            TR_BYTE_PLANES => {
                for bi in 0..sz {
                    let pl = pull_mdl(payload, &mut pos, nrec)?;
                    for r in 0..nrec { body[r * stride + off + bi] = pl[r]; }
                }
            }
            TR_STORE => {
                let want = nrec.checked_mul(sz).ok_or("store column overflow")?;
                let col = pull_mdl(payload, &mut pos, want)?;
                for r in 0..nrec { let p = r * stride + off; body[p..p + sz].copy_from_slice(&col[r * sz..(r + 1) * sz]); }
            }
            _ => return Err("unknown struct field transform".into()),
        }
    }
    if pos != payload.len() { return Err("trailing bytes in struct payload".into()); }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_telemetry(nrec: usize) -> Vec<u8> {
        let mut out = vec![0u8; 64];
        out[0..6].copy_from_slice(b"IOTB\x00\x01");
        out[16..32].copy_from_slice(b"AMAZON-IOT-EDGE1");
        let (mut ts, mut temp, mut hum) = (1_766_592_000_000_000u64, 2400i16, 6500u16);
        for seq in 0..nrec {
            ts = ts.wrapping_add(100_000 + (seq as u64 % 17));
            temp = temp.wrapping_add(((seq % 5) as i16) - 2);
            hum = hum.wrapping_add((seq % 7) as u16);
            out.extend_from_slice(&ts.to_le_bytes());
            out.extend_from_slice(&(1000u32 + (seq % 32) as u32).to_le_bytes());
            out.extend_from_slice(&(seq as u32).to_le_bytes());
            out.extend_from_slice(&temp.to_le_bytes());
            out.extend_from_slice(&hum.to_le_bytes());
            out.extend_from_slice(&(101325i32 + (seq % 11) as i32).to_le_bytes());
            out.extend_from_slice(&[(seq % 4) as u8, (seq % 3) as u8, 0, 0]);
            out.extend_from_slice(&(-3.11f32 + (seq as f32) * 1e-4).to_le_bytes());
            out.extend_from_slice(&(-60.02f32 - (seq as f32) * 1e-4).to_le_bytes());
            out.extend_from_slice(&(1024.5f64 + (seq as f64) * 0.01).to_le_bytes());
            out.extend_from_slice(&crate::crc32c(&seq.to_le_bytes()).to_le_bytes());
        }
        out
    }

    #[test]
    fn telemetry_struct_round_trips_and_beats_zstd() {
        let raw = synth_telemetry(5000);
        let enc = encode_struct_block(&raw, 3).expect("should encode struct");
        assert!(enc.len() < zstd_ffi::compress(&raw, 3).unwrap().len());
        assert_eq!(decode_struct_block(&enc, raw.len()).unwrap(), raw);
        let shifted = &raw[16..];
        let enc2 = encode_struct_block(shifted, 3).expect("should encode shifted block");
        assert_eq!(decode_struct_block(&enc2, shifted.len()).unwrap(), shifted);
    }

    #[test]
    fn noise_bailout_and_corrupt_rejection() {
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        let noise: Vec<u8> = (0..16384).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 56) as u8 }).collect();
        assert!(encode_struct_block(&noise, 3).is_none());
        assert!(decode_struct_block(&[1, 0, 0], 100).is_err());
    }
}
