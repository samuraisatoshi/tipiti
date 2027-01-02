// Reversible preprocessors for Tipiti ultra profile (BCJ, struct_v2, img2d, wrt_lite, FMT1).
use crate::zstd_ffi;
use std::collections::HashMap;

pub const PP_NONE: u8 = 0;
pub const PP_X86_BCJ: u8 = 1;
pub const PP_IMG2D: u8 = 2;
pub const PP_STRUCT_V2: u8 = 3;
pub const PP_WRT_LITE: u8 = 4;
pub const PP_FMT1: u8 = 5;

use crate::ultra_fmt1::{fmt1_decode, fmt1_encode, fmt1_probe};

pub fn bcj_x86_bijective(data: &[u8], encode: bool) -> Vec<u8> {
    let mut out = data.to_vec();
    if out.len() < 5 { return out; }
    let (mut i, mut last_end, limit) = (0usize, 0usize, out.len() - 4);
    while i < limit {
        if (out[i] == 0xE8 || out[i] == 0xE9) && (out[i + 4] == 0x00 || out[i + 4] == 0xFF) {
            let prev_e8 = (1..=3usize).any(|k| i >= last_end + k && (out[i - k] == 0xE8 || out[i - k] == 0xE9));
            if prev_e8 { i += 1; continue; }
            let cur = u32::from_le_bytes([out[i + 1], out[i + 2], out[i + 3], out[i + 4]]);
            let pos = (i as u32).wrapping_add(5);
            let raw25 = (cur & 0x00FF_FFFF) | (u32::from(out[i + 4] & 1) << 24);
            let out25 = if encode { raw25.wrapping_add(pos) } else { raw25.wrapping_sub(pos) } & 0x01FF_FFFF;
            out[i + 1] = out25 as u8;
            out[i + 2] = (out25 >> 8) as u8;
            out[i + 3] = (out25 >> 16) as u8;
            out[i + 4] = if (out25 & 0x0100_0000) != 0 { 0xFF } else { 0x00 };
            last_end = i + 5;
            i += 5;
            continue;
        }
        i += 1;
    }
    out
}

fn entropy_est(data: &[u8]) -> u64 {
    if data.is_empty() { return 0; }
    let mut cnt = [0u32; 256];
    let step = (data.len() / 65536).max(1);
    let (mut n, mut i) = (0u64, 0usize);
    while i < data.len() { cnt[data[i] as usize] += 1; n += 1; i += step; }
    let nf = n as f64;
    let mut h = 0.0f64;
    for &c in &cnt { if c > 0 { let p = c as f64 / nf; h -= p * p.log2(); } }
    (h * 1000.0) as u64
}

pub fn detect_struct(data: &[u8]) -> Option<(usize, usize)> {
    if data.len() < 4096 { return None; }
    let sample = &data[..data.len().min(262_144)];
    let (mut best_score, mut best_s) = (0u64, 0usize);
    for s in 4..=64usize {
        let (mut hits, mut tot, mut i) = (0u64, 0u64, 64usize);
        while i + s < sample.len() {
            let d = sample[i].wrapping_sub(sample[i + s]);
            if d == 0 { hits += 4; } else if d <= 3 || d >= 253 { hits += 2; }
            tot += 1; i += 1;
        }
        let score = hits * 1000 / tot.max(1);
        if score > best_score { best_score = score; best_s = s; }
    }
    if best_s == 0 || best_score < 900 { return None; }
    for d in [2, 3, 4] {
        if best_s % d == 0 && best_s / d >= 4 {
            let s2 = best_s / d;
            let (mut hits, mut tot, mut i) = (0u64, 0u64, 64usize);
            while i + s2 < sample.len() {
                let df = sample[i].wrapping_sub(sample[i + s2]);
                if df == 0 { hits += 4; } else if df <= 3 || df >= 253 { hits += 2; }
                tot += 1; i += 1;
            }
            if hits * 1000 / tot.max(1) * 100 >= best_score * 92 { best_s = s2; }
        }
    }
    if (sample.len() - 64) / best_s < 64 { return None; }
    let (mut best_h, mut best_ent) = (0usize, u64::MAX);
    for h in [0, 4, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 56, 64] {
        if h + best_s * 64 > sample.len() { break; }
        let mut ent_sum = 0u64;
        for c in 0..best_s {
            let mut col = Vec::with_capacity(512);
            let mut r = 0usize;
            while r < 512 && h + r * best_s + c < sample.len() { col.push(sample[h + r * best_s + c]); r += 1; }
            ent_sum += entropy_est(&col);
        }
        if ent_sum < best_ent { best_ent = ent_sum; best_h = h; }
    }
    if best_h > 0 && data.len() >= 28 {
        let s_le = u32::from_le_bytes([data[24], data[25], data[26], data[27]]) as usize;
        if s_le == best_s { best_h = 28; }
    }
    Some((best_h, best_s))
}

pub fn struct_v2_encode(data: &[u8], hdr: usize, stride: usize) -> Vec<u8> {
    let body_len = data.len() - hdr;
    let nrows = body_len / stride;
    let tail_off = hdr + nrows * stride;
    let tail_len = data.len() - tail_off;
    let mut out = Vec::with_capacity(12 + hdr + stride + body_len);
    out.extend_from_slice(&(hdr as u32).to_le_bytes());
    out.extend_from_slice(&(stride as u16).to_le_bytes());
    out.extend_from_slice(&(nrows as u32).to_le_bytes());
    out.extend_from_slice(&(tail_len as u16).to_le_bytes());
    out.extend_from_slice(&data[..hdr]);
    let modes_pos = out.len();
    out.resize(modes_pos + stride, 0);
    let body = &data[hdr..tail_off];
    let (mut col, mut d1, mut d2) = (vec![0u8; nrows], vec![0u8; nrows], vec![0u8; nrows]);
    for c in 0..stride {
        let (mut prev, mut p2) = (0u8, 0u8);
        for r in 0..nrows {
            let v = body[r * stride + c];
            col[r] = v;
            let dv = v.wrapping_sub(prev);
            d1[r] = dv; d2[r] = dv.wrapping_sub(p2);
            p2 = dv; prev = v;
        }
        let (e0, e1, e2) = (entropy_est(&col), entropy_est(&d1), entropy_est(&d2));
        let (mode, src) = if e0 <= e1 && e0 <= e2 { (0u8, &col) } else if e1 <= e2 { (1u8, &d1) } else { (2u8, &d2) };
        out[modes_pos + c] = mode;
        out.extend_from_slice(src);
    }
    out.extend_from_slice(&data[tail_off..]);
    out
}

pub fn struct_v2_decode(data: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if data.len() < 12 { return Err("struct_v2 too short".into()); }
    let hdr = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let stride = u16::from_le_bytes([data[4], data[5]]) as usize;
    let nrows = u32::from_le_bytes([data[6], data[7], data[8], data[9]]) as usize;
    let tail_len = u16::from_le_bytes([data[10], data[11]]) as usize;
    if stride == 0 { return Err("struct_v2 stride 0".into()); }
    let body_len = nrows.checked_mul(stride).ok_or("struct_v2 overflow")?;
    let cols_off = 12usize.checked_add(hdr).and_then(|v| v.checked_add(stride)).ok_or("struct_v2 overflow")?;
    let tail_off = cols_off.checked_add(body_len).ok_or("struct_v2 overflow")?;
    if tail_off.checked_add(tail_len) != Some(data.len()) { return Err("struct_v2 length mismatch".into()); }
    let total = hdr.checked_add(body_len).and_then(|v| v.checked_add(tail_len)).ok_or("struct_v2 overflow")?;
    if total > max_out { return Err("struct_v2 exceeds output budget".into()); }
    let mut out = vec![0u8; total];
    out[..hdr].copy_from_slice(&data[12..12 + hdr]);
    let modes = &data[12 + hdr..cols_off];
    let body = &mut out[hdr..hdr + body_len];
    for c in 0..stride {
        let col = &data[cols_off + c * nrows..cols_off + (c + 1) * nrows];
        match modes[c] {
            0 => for r in 0..nrows { body[r * stride + c] = col[r]; },
            1 => {
                let mut acc = 0u8;
                for r in 0..nrows { acc = acc.wrapping_add(col[r]); body[r * stride + c] = acc; }
            }
            2 => {
                let (mut acc, mut d) = (0u8, 0u8);
                for r in 0..nrows { d = d.wrapping_add(col[r]); acc = acc.wrapping_add(d); body[r * stride + c] = acc; }
            }
            m => return Err(format!("struct_v2 bad mode {m}")),
        }
    }
    out[hdr + body_len..].copy_from_slice(&data[tail_off..]);
    Ok(out)
}

#[inline(always)]
fn med_pred(w: i32, n: i32, nw: i32) -> i32 {
    let (mn, mx) = (w.min(n), w.max(n));
    if nw >= mx { mn } else if nw <= mn { mx } else { w + n - nw }
}

pub fn img2d_encode_raw(data: &[u8], hdr: usize, w: usize, bits: u8, be: bool) -> Vec<u8> {
    let bpp = if bits == 16 { 2 } else { 1 };
    let body_len = data.len() - hdr;
    let h = body_len / (w * bpp);
    let used = h * w * bpp;
    let thresh = if bits <= 8 { 16 } else { 256 };
    let mut out = Vec::with_capacity(14 + data.len());
    out.extend_from_slice(&(hdr as u32).to_le_bytes());
    out.extend_from_slice(&(w as u32).to_le_bytes());
    out.extend_from_slice(&(h as u32).to_le_bytes());
    out.push(bits); out.push(u8::from(be));
    out.extend_from_slice(&data[..hdr]);
    let n = w * h;
    let mut p = vec![0i32; n];
    if bpp == 1 { for i in 0..n { p[i] = i32::from(data[hdr + i]); } }
    else {
        for i in 0..n {
            let pair = [data[hdr + i * 2], data[hdr + i * 2 + 1]];
            p[i] = i32::from(if be { u16::from_be_bytes(pair) } else { u16::from_le_bytes(pair) });
        }
    }
    let mut lo = Vec::with_capacity(n);
    let mut hi = if bpp == 2 { Vec::with_capacity(n) } else { Vec::new() };
    for y in 0..h {
        for x in 0..w {
            let pred = if y == 0 && x == 0 { 0 } else if y == 0 { p[x - 1] } else if x == 0 { p[(y - 1) * w] }
            else {
                let (wp, np, nw) = (p[y * w + x - 1], p[(y - 1) * w + x], p[(y - 1) * w + x - 1]);
                if (wp - nw).abs().max((np - nw).abs()) > thresh { med_pred(wp, np, nw) }
                else {
                    let row = (y - 1) * w;
                    (3 * wp + 3 * np + p[row + (x + 1).min(w - 1)] + p[row + (x + 2).min(w - 1)] + 4) >> 3
                }
            };
            let zz: u32 = if bpp == 2 {
                let d = (p[y * w + x] as u16).wrapping_sub(pred as u16) as i16;
                if d >= 0 { (d as u16 as u32) << 1 } else { ((d as i32).wrapping_neg() as u32) * 2 - 1 }
            } else {
                let d = (p[y * w + x] as u8).wrapping_sub(pred as u8) as i8;
                if d >= 0 { (d as u8 as u32) << 1 } else { ((d as i32).wrapping_neg() as u32) * 2 - 1 }
            };
            lo.push((zz & 0xFF) as u8);
            if bpp == 2 { hi.push(((zz >> 8) & 0xFF) as u8); }
        }
    }
    if bpp == 2 { out.extend_from_slice(&hi); }
    out.extend_from_slice(&lo);
    if body_len > used { out.extend_from_slice(&data[hdr + used..]); }
    out
}

pub fn img2d_decode_raw(data: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if data.len() < 14 { return Err("img2d too short".into()); }
    let hdr = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let w = u32::from_le_bytes([data[4], data[5], data[6], data[7]]) as usize;
    let h = u32::from_le_bytes([data[8], data[9], data[10], data[11]]) as usize;
    let bits = data[12];
    let be = data[13] != 0;
    let bpp = if bits == 16 { 2usize } else if bits == 8 { 1usize } else { return Err("img2d invalid bits".into()); };
    let n = w.checked_mul(h).ok_or("img2d dim overflow")?;
    let pix_bytes = n.checked_mul(bpp).ok_or("img2d bytes overflow")?;
    let tail_off = 14usize.checked_add(hdr).and_then(|v| v.checked_add(pix_bytes)).ok_or("img2d overflow")?;
    if tail_off > data.len() { return Err("img2d truncated".into()); }
    let total = data.len() - 14;
    if total > max_out { return Err("img2d exceeds output budget".into()); }
    let thresh = if bits <= 8 { 16 } else { 256 };
    let (hi, lo) = if bpp == 2 { (&data[14 + hdr..14 + hdr + n], &data[14 + hdr + n..tail_off]) }
    else { (&[][..], &data[14 + hdr..tail_off]) };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&data[14..14 + hdr]);
    let mut p = vec![0i32; n];
    for y in 0..h {
        for x in 0..w {
            let idx = y * w + x;
            let pred = if y == 0 && x == 0 { 0 } else if y == 0 { p[x - 1] } else if x == 0 { p[(y - 1) * w] }
            else {
                let (wp, np, nw) = (p[idx - 1], p[(y - 1) * w + x], p[(y - 1) * w + x - 1]);
                if (wp - nw).abs().max((np - nw).abs()) > thresh { med_pred(wp, np, nw) }
                else {
                    let row = (y - 1) * w;
                    (3 * wp + 3 * np + p[row + (x + 1).min(w - 1)] + p[row + (x + 2).min(w - 1)] + 4) >> 3
                }
            };
            let zz = if bpp == 2 { (u32::from(hi[idx]) << 8) | u32::from(lo[idx]) } else { u32::from(lo[idx]) };
            let d = if (zz & 1) == 0 { (zz >> 1) as i32 } else { -((zz >> 1) as i32) - 1 };
            let v = if bpp == 2 { i32::from((pred as u16).wrapping_add(d as u16)) } else { i32::from((pred as u8).wrapping_add(d as u8)) };
            p[idx] = v;
            if bpp == 1 { out.push(v as u8); }
            else if be { out.extend_from_slice(&(v as u16).to_be_bytes()); }
            else { out.extend_from_slice(&(v as u16).to_le_bytes()); }
        }
    }
    out.extend_from_slice(&data[tail_off..]);
    Ok(out)
}

pub fn detect_img2d(data: &[u8]) -> Option<(usize, usize, u8, bool)> {
    if data.len() < 65536 { return None; }
    let mid = (data.len() / 2) & !1;
    let s = &data[mid..mid + 16384.min(data.len() - mid)];
    let (mut d_ev, mut d_od, mut d_b1) = (0u64, 0u64, 0u64);
    for i in 0..s.len() - 2 {
        if i % 2 == 0 { d_ev += u64::from(s[i].abs_diff(s[i + 2])); } else { d_od += u64::from(s[i].abs_diff(s[i + 2])); }
        d_b1 += u64::from(s[i].abs_diff(s[i + 1]));
    }
    let is16 = (d_ev.min(d_od) as f64 * 1.8 < d_ev.max(d_od) as f64) && d_ev.min(d_od) < s.len() as u64 * 12;
    if !is16 && (d_b1 as f64 / s.len() as f64) > 40.0 { return None; }
    let (bits, be) = if is16 { (16u8, d_ev < d_od) } else { (8u8, false) };
    let bpp = if bits == 16 { 2 } else { 1 };
    let mut best = (0usize, 0usize, f64::MAX);
    let hdr_cands: &[usize] = if is16 { &[0, 1] } else { &[0] };
    for &hdr in hdr_cands {
        let base = mid + hdr;
        for w in [256usize, 320, 512, 640, 768, 1024, 1536, 2048] {
            let row_b = w * bpp;
            if base + row_b * 20 >= data.len() { continue; }
            let (mut err, mut cnt) = (0u64, 0u64);
            for r in 0..16 {
                let off = base + r * row_b;
                for x in (0..w).step_by(4) {
                    let p0 = off + x * bpp;
                    let p1 = p0 + row_b;
                    let v0 = if bpp == 1 { i32::from(data[p0]) } else if be { i32::from(u16::from_be_bytes([data[p0], data[p0 + 1]])) } else { i32::from(u16::from_le_bytes([data[p0], data[p0 + 1]])) };
                    let v1 = if bpp == 1 { i32::from(data[p1]) } else if be { i32::from(u16::from_be_bytes([data[p1], data[p1 + 1]])) } else { i32::from(u16::from_le_bytes([data[p1], data[p1 + 1]])) };
                    err += (v0 - v1).unsigned_abs() as u64; cnt += 1;
                }
            }
            let avg = err as f64 / cnt.max(1) as f64;
            if avg < best.2 { best = (hdr, w, avg); }
        }
    }
    if best.1 == 0 { None } else { Some((best.0, best.1, bits, be)) }
}

pub fn wrt_lite_encode(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 4096 { return None; }
    let sample = &data[..data.len().min(65536)];
    let printable = sample.iter().filter(|&&b| (32..=126).contains(&b) || matches!(b, b'\n' | b'\r' | b'\t')).count();
    if printable * 10 < sample.len() * 6 { return None; }
    let mut freq: HashMap<&[u8], u32> = HashMap::with_capacity(16384);
    let mut i = 0usize;
    while i < data.len() {
        if data[i].is_ascii_alphabetic() {
            let s = i;
            while i < data.len() && data[i].is_ascii_alphabetic() && i - s < 24 { i += 1; }
            if i - s >= 3 { *freq.entry(&data[s..i]).or_insert(0) += 1; }
        } else { i += 1; }
    }
    let mut scored: Vec<(&[u8], u64)> = freq.into_iter()
        .filter(|(w, c)| *c >= 4 && (*c as u64) * (w.len().saturating_sub(2) as u64) >= 16)
        .map(|(w, c)| (w, (c as u64) * (w.len().saturating_sub(2) as u64))).collect();
    if scored.len() < 64 { return None; }
    scored.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    scored.truncate(4096);
    let mut map: HashMap<&[u8], u16> = HashMap::with_capacity(scored.len() * 2);
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&(scored.len() as u16).to_le_bytes());
    for (idx, (w, _)) in scored.iter().enumerate() {
        out.push(w.len() as u8); out.extend_from_slice(w); map.insert(w, idx as u16);
    }
    i = 0;
    while i < data.len() {
        if data[i].is_ascii_alphabetic() {
            let s = i;
            while i < data.len() && data[i].is_ascii_alphabetic() && i - s < 24 { i += 1; }
            let w = &data[s..i];
            if w.len() >= 3 && let Some(&id) = map.get(w) {
                if id < 256 { out.push(0xFD); out.push(id as u8); }
                else { let r = id - 256; out.push(0xFE); out.push((r >> 8) as u8); out.push(r as u8); }
                continue;
            }
            out.extend_from_slice(w);
        } else {
            let b = data[i];
            if b >= 0xFC { out.push(0xFC); }
            out.push(b); i += 1;
        }
    }
    Some(out)
}

pub fn wrt_lite_decode(data: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if data.len() < 2 { return Err("wrt too short".into()); }
    let nw = u16::from_le_bytes([data[0], data[1]]) as usize;
    if nw > 4096 { return Err("wrt dict overflow".into()); }
    let (mut pos, mut dict) = (2usize, Vec::with_capacity(nw));
    for _ in 0..nw {
        let l = *data.get(pos).ok_or("wrt dict truncated")? as usize;
        pos += 1;
        let w = data.get(pos..pos + l).ok_or("wrt word truncated")?;
        dict.push(w); pos += l;
    }
    let mut out = Vec::with_capacity(data.len().min(max_out));
    while pos < data.len() {
        let b = data[pos]; pos += 1;
        match b {
            0xFC => {
                if out.len() >= max_out { return Err("wrt output budget exceeded".into()); }
                out.push(*data.get(pos).ok_or("wrt esc eof")?); pos += 1;
            }
            0xFD => {
                let id = *data.get(pos).ok_or("wrt id1 eof")? as usize; pos += 1;
                let w = *dict.get(id).ok_or("wrt bad id1")?;
                if out.len() + w.len() > max_out { return Err("wrt output budget exceeded".into()); }
                out.extend_from_slice(w);
            }
            0xFE => {
                if pos + 1 >= data.len() { return Err("wrt id2 eof".into()); }
                let id = 256 + ((data[pos] as usize) << 8) + (data[pos + 1] as usize); pos += 2;
                let w = *dict.get(id).ok_or("wrt bad id2")?;
                if out.len() + w.len() > max_out { return Err("wrt output budget exceeded".into()); }
                out.extend_from_slice(w);
            }
            _ => {
                if out.len() >= max_out { return Err("wrt output budget exceeded".into()); }
                out.push(b);
            }
        }
    }
    Ok(out)
}



pub fn apply_ultra_pp(tag: u8, data: &[u8]) -> Option<Vec<u8>> {
    match tag {
        PP_NONE => Some(data.to_vec()),
        PP_X86_BCJ => (data.len() >= 1024).then(|| bcj_x86_bijective(data, true)),
        PP_IMG2D => { let (h, w, b, be) = detect_img2d(data)?; Some(img2d_encode_raw(data, h, w, b, be)) }
        PP_STRUCT_V2 => { let (h, s) = detect_struct(data)?; Some(struct_v2_encode(data, h, s)) }
        PP_WRT_LITE => wrt_lite_encode(data),
        PP_FMT1 => { let (h, s, f) = fmt1_probe(data)?; Some(fmt1_encode(data, h, s, &f)) }
        _ => None,
    }
}

pub const PP_WRT3: u8 = 6;
pub const PP_FMT2_INT: u8 = 7;
pub const PP_TGR1: u8 = 8;

pub fn wrt3_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    crate::ultra_wrt3::wrt3_encode(data).map(|v| (PP_WRT3, v))
}

pub fn fmt2_int_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    let (h, s, f) = crate::ultra_fmt2::fmt2_probe(data)?;
    crate::ultra_fmt2::fmt2_encode_interleaved(data, h, s, &f).map(|v| (PP_FMT2_INT, v))
}

pub fn tgr1_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    crate::ultra_tgr::tar_group_encode(data).map(|v| (PP_TGR1, v))
}

pub const PP_SLQ2: u8 = 9;
pub const PP_GOC2: u8 = 10;
pub const PP_SGM1: u8 = 11;
pub const PP_PIL2: u8 = 12;
pub const PP_TGR2: u8 = 13;

pub fn slq2_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    crate::ultra_slq::slq_encode(data).map(|v| (PP_SLQ2, v))
}

pub fn goc2_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    crate::ultra_goc::goc_encode(data).map(|v| (PP_GOC2, v))
}

pub fn sgm1_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    crate::ultra_sgm::sgm_encode(data).map(|v| (PP_SGM1, v))
}

pub fn pil2_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    crate::ultra_pil::pil_encode(data).map(|v| (PP_PIL2, v))
}

pub fn tgr2_candidate(data: &[u8]) -> Option<(u8, Vec<u8>)> {
    crate::ultra_tgr2::tgr2_encode(data).map(|v| (PP_TGR2, v))
}

pub fn undo_ultra_pp(tag: u8, buf: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    match tag {
        PP_NONE => (buf.len() <= max_out).then(|| buf.to_vec()).ok_or_else(|| "pp none exceeds budget".into()),
        PP_X86_BCJ => (buf.len() <= max_out).then(|| bcj_x86_bijective(buf, false)).ok_or_else(|| "bcj exceeds budget".into()),
        PP_IMG2D => img2d_decode_raw(buf, max_out),
        PP_STRUCT_V2 => struct_v2_decode(buf, max_out),
        PP_WRT_LITE => wrt_lite_decode(buf, max_out),
        PP_FMT1 => fmt1_decode(buf, max_out),
        PP_WRT3 => crate::ultra_wrt3::wrt3_decode(buf, max_out),
        PP_FMT2_INT => crate::ultra_fmt2::fmt2_decode_interleaved(buf, max_out),
        PP_TGR1 => crate::ultra_tgr::tar_group_decode(buf, max_out),
        PP_SLQ2 => crate::ultra_slq::slq_decode(buf, max_out),
        PP_GOC2 => crate::ultra_goc::goc_decode(buf, max_out),
        PP_SGM1 => crate::ultra_sgm::sgm_decode(buf, max_out),
        PP_PIL2 => crate::ultra_pil::pil_decode(buf, max_out),
        PP_TGR2 => crate::ultra_tgr2::tgr2_decode(buf, max_out),
        _ => Err(format!("unknown ultra pp tag {tag}")),
    }
}

#[allow(clippy::type_complexity)]
pub fn best_pp_candidates(data: &[u8]) -> ((u8, Vec<u8>), Option<(u8, Vec<u8>)>) {
    let mut best_len = zstd_ffi::compress(data, 3).map(|v| v.len()).unwrap_or(data.len());
    let mut best_non_wrt = (PP_NONE, Vec::new());
    for &tag in &[PP_STRUCT_V2, PP_FMT1, PP_IMG2D, PP_X86_BCJ] {
        if let Some(tr) = apply_ultra_pp(tag, data)
            && let Ok(c) = zstd_ffi::compress(&tr, 3)
            && c.len() + 64 < best_len
        {
            best_len = c.len();
            best_non_wrt = (tag, tr);
        }
    }
    let wrt = apply_ultra_pp(PP_WRT_LITE, data).and_then(|tr| {
        let c = zstd_ffi::compress(&tr, 3).ok()?;
        (c.len() + 64 < best_len).then_some((PP_WRT_LITE, tr))
    });
    (best_non_wrt, wrt)
}

