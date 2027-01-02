// FMT2 interleaved (magic FM2I): Viterbi typed-record schema + IEEE-754 order-preserving
// deltas (raw, d1, d2) preserving row adjacency for Context Mixing engines.
use crate::ultra_preproc::detect_struct;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind { U8 = 0, I16Le = 1, I16Be = 2, I32Le = 3, I32Be = 4, F32Le = 5, F32Be = 6, F64Le = 7, F64Be = 8 }

impl Kind {
    fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::U8, 1 => Self::I16Le, 2 => Self::I16Be, 3 => Self::I32Le, 4 => Self::I32Be,
            5 => Self::F32Le, 6 => Self::F32Be, 7 => Self::F64Le, 8 => Self::F64Be, _ => return None,
        })
    }
    fn width(self) -> usize {
        match self {
            Self::U8 => 1, Self::I16Le | Self::I16Be => 2,
            Self::I32Le | Self::I32Be | Self::F32Le | Self::F32Be => 4,
            Self::F64Le | Self::F64Be => 8,
        }
    }
    fn is_float(self) -> bool { matches!(self, Self::F32Le | Self::F32Be | Self::F64Le | Self::F64Be) }
}

#[inline(always)]
fn phi_fwd(u: u64, bits: u32) -> u64 {
    let (sign, mask) = (1u64 << (bits - 1), if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 });
    if (u & sign) != 0 { (!u) & mask } else { (u ^ sign) & mask }
}

#[inline(always)]
fn phi_inv(v: u64, bits: u32) -> u64 {
    let (sign, mask) = (1u64 << (bits - 1), if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 });
    if (v & sign) != 0 { (v ^ sign) & mask } else { (!v) & mask }
}

fn rd(data: &[u8], o: usize, k: Kind) -> u64 {
    match k {
        Kind::U8 => data[o] as u64,
        Kind::I16Le => u16::from_le_bytes([data[o], data[o + 1]]) as u64,
        Kind::I16Be => u16::from_be_bytes([data[o], data[o + 1]]) as u64,
        Kind::I32Le | Kind::F32Le => u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as u64,
        Kind::I32Be | Kind::F32Be => u32::from_be_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]) as u64,
        Kind::F64Le => u64::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3], data[o + 4], data[o + 5], data[o + 6], data[o + 7]]),
        Kind::F64Be => u64::from_be_bytes([data[o], data[o + 1], data[o + 2], data[o + 3], data[o + 4], data[o + 5], data[o + 6], data[o + 7]]),
    }
}

fn wr(out: &mut [u8], o: usize, v: u64, k: Kind) {
    match k {
        Kind::U8 => out[o] = v as u8,
        Kind::I16Le => out[o..o + 2].copy_from_slice(&(v as u16).to_le_bytes()),
        Kind::I16Be => out[o..o + 2].copy_from_slice(&(v as u16).to_be_bytes()),
        Kind::I32Le | Kind::F32Le => out[o..o + 4].copy_from_slice(&(v as u32).to_le_bytes()),
        Kind::I32Be | Kind::F32Be => out[o..o + 4].copy_from_slice(&(v as u32).to_be_bytes()),
        Kind::F64Le => out[o..o + 8].copy_from_slice(&v.to_le_bytes()),
        Kind::F64Be => out[o..o + 8].copy_from_slice(&v.to_be_bytes()),
    }
}

fn best_mode_cost(data: &[u8], hdr: usize, stride: usize, col: usize, k: Kind, nrows: usize) -> (u8, u64) {
    let (w, bits) = (k.width(), (k.width() * 8) as u32);
    let mask = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let nwin = 4usize.min((nrows / 1024).max(1));
    let win_len = 2048usize.min(nrows);
    let mut best = (0u8, u64::MAX);
    for mode in 0u8..3 {
        let mut hists = [[0u32; 256]; 8];
        let mut tot = 0u64;
        for wi in 0..nwin {
            let start = if nwin == 1 { 0 } else { (wi * (nrows - win_len)) / (nwin - 1) };
            let (mut p1, mut p2) = (0u64, 0u64);
            for dr in 0..win_len {
                let raw = rd(data, hdr + (start + dr) * stride + col, k);
                let cur = if mode == 0 || !k.is_float() { raw } else { phi_fwd(raw, bits) };
                let val = match mode {
                    0 => cur,
                    1 => if dr == 0 { cur } else { cur.wrapping_sub(p1) & mask },
                    _ => if dr == 0 { cur } else if dr == 1 { cur.wrapping_sub(p1) & mask }
                         else { cur.wrapping_sub(p1.wrapping_mul(2).wrapping_sub(p2)) & mask },
                };
                p2 = p1; p1 = cur;
                let bs = val.to_le_bytes();
                for lane in 0..w { hists[lane][bs[lane] as usize] += 1; }
                tot += 1;
            }
        }
        let nf = tot.max(1) as f64;
        let mut bits_sum = 0.0f64;
        for hist in hists.iter().take(w) {
            for &c in hist {
                if c > 0 { let cf = c as f64; bits_sum += cf * (nf / cf).log2(); }
            }
        }
        let cost = bits_sum.round() as u64;
        if cost < best.1 { best = (mode, cost); }
    }
    best
}

#[allow(clippy::type_complexity)]
pub fn fmt2_probe(data: &[u8]) -> Option<(usize, usize, Vec<(Kind, u8)>)> {
    let (hdr, stride) = detect_struct(data)?;
    if stride < 8 || hdr >= data.len() { return None; }
    let nrows = (data.len() - hdr) / stride;
    if nrows < 64 { return None; }
    let le = [Kind::U8, Kind::I16Le, Kind::I32Le, Kind::F32Le, Kind::F64Le];
    let be = [Kind::U8, Kind::I16Be, Kind::I32Be, Kind::F32Be, Kind::F64Be];
    let mut best_all: Option<(u64, Vec<(Kind, u8)>)> = None;
    for kinds in [le.as_slice(), be.as_slice()] {
        let mut dp = vec![u64::MAX / 4; stride + 1];
        let mut ch = vec![(0usize, Kind::U8, 0u8); stride + 1];
        dp[0] = 0;
        for pos in 1..=stride {
            for &k in kinds {
                let w = k.width();
                if pos >= w {
                    let (m, cost) = best_mode_cost(data, hdr, stride, pos - w, k, nrows);
                    let pen = if k.is_float() { 8u64 } else { 48u64 };
                    let tot = dp[pos - w].saturating_add(cost).saturating_add(pen);
                    if tot < dp[pos] { dp[pos] = tot; ch[pos] = (pos - w, k, m); }
                }
            }
        }
        let mut fields = Vec::new();
        let mut cur = stride;
        while cur > 0 { let (prev, k, m) = ch[cur]; fields.push((k, m)); cur = prev; }
        fields.reverse();
        if best_all.as_ref().is_none_or(|b| dp[stride] < b.0) { best_all = Some((dp[stride], fields)); }
    }
    let fields = best_all?.1;
    fields.iter().any(|&(k, m)| m > 0 && k.width() >= 2).then_some((hdr, stride, fields))
}

pub fn fmt2_encode_interleaved(data: &[u8], hdr: usize, stride: usize, fields: &[(Kind, u8)]) -> Option<Vec<u8>> {
    let nrows = (data.len() - hdr) / stride;
    let tail = &data[hdr + nrows * stride..];
    let tail_u16 = u16::try_from(tail.len()).ok()?;
    let nf = u8::try_from(fields.len()).ok()?;
    let mut out = vec![0u8; 17 + fields.len() * 2 + hdr + tail.len() + nrows * stride];
    out[0..4].copy_from_slice(b"FM2I");
    out[4..8].copy_from_slice(&(hdr as u32).to_le_bytes());
    out[8..10].copy_from_slice(&(stride as u16).to_le_bytes());
    out[10..14].copy_from_slice(&(nrows as u32).to_le_bytes());
    out[14..16].copy_from_slice(&tail_u16.to_le_bytes());
    out[16] = nf;
    for (i, &(k, m)) in fields.iter().enumerate() {
        out[17 + i * 2] = k as u8;
        out[17 + i * 2 + 1] = m;
    }
    let mut o = 17 + fields.len() * 2;
    out[o..o + hdr].copy_from_slice(&data[..hdr]); o += hdr;
    out[o..o + tail.len()].copy_from_slice(tail);
    let body_base = o + tail.len();
    let (mut p1, mut p2) = (vec![0u64; fields.len()], vec![0u64; fields.len()]);
    for r in 0..nrows {
        let mut f_off = 0usize;
        for (fi, &(k, mode)) in fields.iter().enumerate() {
            let (w, bits) = (k.width(), (k.width() * 8) as u32);
            let mask = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
            let raw = rd(data, hdr + r * stride + f_off, k);
            let cur = if mode == 0 || !k.is_float() { raw } else { phi_fwd(raw, bits) };
            let val = match mode {
                0 => cur,
                1 => if r == 0 { cur } else { cur.wrapping_sub(p1[fi]) & mask },
                _ => if r == 0 { cur } else if r == 1 { cur.wrapping_sub(p1[fi]) & mask }
                     else { cur.wrapping_sub(p1[fi].wrapping_mul(2).wrapping_sub(p2[fi])) & mask },
            };
            p2[fi] = p1[fi]; p1[fi] = cur;
            wr(&mut out, body_base + r * stride + f_off, val, k);
            f_off += w;
        }
    }
    Some(out)
}

pub fn fmt2_decode_interleaved(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 17 || &blob[..4] != b"FM2I" { return Err("bad FM2I magic".into()); }
    let hdr = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    let stride = u16::from_le_bytes([blob[8], blob[9]]) as usize;
    let nrows = u32::from_le_bytes([blob[10], blob[11], blob[12], blob[13]]) as usize;
    let tail_len = u16::from_le_bytes([blob[14], blob[15]]) as usize;
    let nf = blob[16] as usize;
    if stride == 0 { return Err("FM2I zero stride".into()); }
    let body_len = nrows.checked_mul(stride).ok_or("FM2I body overflow")?;
    let hdr_off = 17usize.checked_add(nf.checked_mul(2).ok_or("FM2I nf overflow")?).ok_or("FM2I hdr overflow")?;
    let body_base = hdr_off.checked_add(hdr).and_then(|v| v.checked_add(tail_len)).ok_or("FM2I base overflow")?;
    if body_base.checked_add(body_len) != Some(blob.len()) { return Err("FM2I size mismatch".into()); }
    let total = hdr.checked_add(body_len).and_then(|v| v.checked_add(tail_len)).ok_or("FM2I total overflow")?;
    if total > max_out { return Err("FM2I exceeds output budget".into()); }
    let (mut fields, mut width_sum) = (Vec::with_capacity(nf), 0usize);
    for i in 0..nf {
        let k = Kind::from_u8(blob[17 + i * 2]).ok_or("FM2I bad kind")?;
        let m = blob[17 + i * 2 + 1];
        if m > 2 { return Err("FM2I bad mode".into()); }
        width_sum = width_sum.checked_add(k.width()).ok_or("FM2I width overflow")?;
        fields.push((k, m));
    }
    if width_sum != stride { return Err("FM2I schema stride mismatch".into()); }
    let mut out = vec![0u8; total];
    out[..hdr].copy_from_slice(&blob[hdr_off..hdr_off + hdr]);
    out[hdr + body_len..].copy_from_slice(&blob[hdr_off + hdr..body_base]);
    let (mut p1, mut p2) = (vec![0u64; nf], vec![0u64; nf]);
    for r in 0..nrows {
        let mut f_off = 0usize;
        for (fi, &(k, mode)) in fields.iter().enumerate() {
            let (w, bits) = (k.width(), (k.width() * 8) as u32);
            let mask = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
            let val = rd(blob, body_base + r * stride + f_off, k);
            let cur = match mode {
                0 => val,
                1 => if r == 0 { val } else { p1[fi].wrapping_add(val) & mask },
                _ => if r == 0 { val } else if r == 1 { p1[fi].wrapping_add(val) & mask }
                     else { p1[fi].wrapping_mul(2).wrapping_sub(p2[fi]).wrapping_add(val) & mask },
            };
            p2[fi] = p1[fi]; p1[fi] = cur;
            let raw = if mode == 0 || !k.is_float() { cur } else { phi_inv(cur, bits) };
            wr(&mut out, hdr + r * stride + f_off, raw, k);
            f_off += w;
        }
    }
    Ok(out)
}

