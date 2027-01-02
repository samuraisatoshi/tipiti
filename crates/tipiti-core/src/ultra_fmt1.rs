// FMT1: Viterbi Shannon byte-lane schema DP + IEEE-754 order bijection + column transpose.
use crate::ultra_preproc::detect_struct;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FieldKind { U8Raw = 0, U8D1 = 1, I16Le = 2, I16Be = 3, F32Le = 4, F32Be = 5, F64Le = 6, F64Be = 7 }

impl FieldKind {
    fn from_u8(v: u8) -> Option<Self> {
        Some(match v {
            0 => Self::U8Raw, 1 => Self::U8D1, 2 => Self::I16Le, 3 => Self::I16Be,
            4 => Self::F32Le, 5 => Self::F32Be, 6 => Self::F64Le, 7 => Self::F64Be,
            _ => return None,
        })
    }
    fn width(self) -> usize {
        match self { Self::U8Raw | Self::U8D1 => 1, Self::I16Le | Self::I16Be => 2, Self::F32Le | Self::F32Be => 4, Self::F64Le | Self::F64Be => 8 }
    }
    fn max_bits(self) -> usize { self.width() * 8 }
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

fn rd_field(data: &[u8], o: usize, k: FieldKind) -> u64 {
    match k {
        FieldKind::U8Raw | FieldKind::U8D1 => u64::from(data[o]),
        FieldKind::I16Le => u64::from(u16::from_le_bytes([data[o], data[o + 1]])),
        FieldKind::I16Be => u64::from(u16::from_be_bytes([data[o], data[o + 1]])),
        FieldKind::F32Le => u64::from(u32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]])),
        FieldKind::F32Be => u64::from(u32::from_be_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]])),
        FieldKind::F64Le => u64::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3], data[o + 4], data[o + 5], data[o + 6], data[o + 7]]),
        FieldKind::F64Be => u64::from_be_bytes([data[o], data[o + 1], data[o + 2], data[o + 3], data[o + 4], data[o + 5], data[o + 6], data[o + 7]]),
    }
}

fn wr_field(out: &mut [u8], o: usize, v: u64, k: FieldKind) {
    match k {
        FieldKind::U8Raw | FieldKind::U8D1 => out[o] = v as u8,
        FieldKind::I16Le => out[o..o + 2].copy_from_slice(&(v as u16).to_le_bytes()),
        FieldKind::I16Be => out[o..o + 2].copy_from_slice(&(v as u16).to_be_bytes()),
        FieldKind::F32Le => out[o..o + 4].copy_from_slice(&(v as u32).to_le_bytes()),
        FieldKind::F32Be => out[o..o + 4].copy_from_slice(&(v as u32).to_be_bytes()),
        FieldKind::F64Le => out[o..o + 8].copy_from_slice(&v.to_le_bytes()),
        FieldKind::F64Be => out[o..o + 8].copy_from_slice(&v.to_be_bytes()),
    }
}

fn map_val(raw: u64, k: FieldKind) -> u64 {
    match k { FieldKind::F32Le | FieldKind::F32Be => phi_fwd(raw, 32), FieldKind::F64Le | FieldKind::F64Be => phi_fwd(raw, 64), _ => raw }
}

fn field_cost(data: &[u8], hdr: usize, stride: usize, col: usize, kind: FieldKind, nrows: usize) -> u64 {
    let (w, bits) = (kind.width(), kind.max_bits() as u32);
    let mask = if bits == 64 { u64::MAX } else { (1u64 << bits) - 1 };
    let mut hists = [[0u32; 256]; 8];
    let (nwin, win_len, mut total) = (8usize.min((nrows / 256).max(1)), 256usize.min(nrows), 0u64);
    for wi in 0..nwin {
        let start = if nwin == 1 { 0 } else { (wi * (nrows - win_len)) / (nwin - 1) };
        let mut prev = 0u64;
        for dr in 0..win_len {
            let cur = map_val(rd_field(data, hdr + (start + dr) * stride + col, kind), kind);
            let val = if kind == FieldKind::U8Raw || dr == 0 { cur } else { cur.wrapping_sub(prev) & mask };
            let bs = val.to_le_bytes();
            for lane in 0..w { hists[lane][bs[lane] as usize] += 1; }
            prev = cur; total += 1;
        }
    }
    let nf = total.max(1) as f64;
    let mut bits_sum = 0.0f64;
    for hist in hists.iter().take(w) {
        for &c in hist {
            if c > 0 { let cf = c as f64; bits_sum += cf * (nf / cf).log2(); }
        }
    }
    bits_sum.round() as u64
}

pub fn fmt1_probe(data: &[u8]) -> Option<(usize, usize, Vec<FieldKind>)> {
    let (hdr, stride) = detect_struct(data)?;
    let nrows = (data.len() - hdr) / stride;
    if nrows < 64 { return None; }
    let (mut dp, mut choice) = (vec![u64::MAX / 4; stride + 1], vec![(0usize, FieldKind::U8Raw); stride + 1]);
    dp[0] = 0;
    let kinds = [FieldKind::U8Raw, FieldKind::U8D1, FieldKind::I16Le, FieldKind::I16Be, FieldKind::F32Le, FieldKind::F32Be, FieldKind::F64Le, FieldKind::F64Be];
    for pos in 1..=stride {
        for &k in &kinds {
            let w = k.width();
            if pos >= w {
                let c = dp[pos - w] + field_cost(data, hdr, stride, pos - w, k, nrows) + 32;
                if c < dp[pos] { dp[pos] = c; choice[pos] = (pos - w, k); }
            }
        }
    }
    let (mut fields, mut cur) = (Vec::new(), stride);
    while cur > 0 { let (prev, k) = choice[cur]; fields.push(k); cur = prev; }
    fields.reverse();
    fields.iter().any(|&k| matches!(k, FieldKind::F64Le | FieldKind::F64Be)).then_some((hdr, stride, fields))
}

pub fn fmt1_encode(data: &[u8], hdr: usize, stride: usize, fields: &[FieldKind]) -> Vec<u8> {
    let nrows = (data.len() - hdr) / stride;
    let tail = &data[hdr + nrows * stride..];
    let mut out = vec![0u8; 17 + fields.len() + hdr + tail.len() + nrows * stride];
    out[0..4].copy_from_slice(b"FMT1");
    out[4..8].copy_from_slice(&(hdr as u32).to_le_bytes());
    out[8..10].copy_from_slice(&(stride as u16).to_le_bytes());
    out[10..14].copy_from_slice(&(nrows as u32).to_le_bytes());
    out[14..16].copy_from_slice(&(tail.len() as u16).to_le_bytes());
    out[16] = fields.len() as u8;
    for (i, &f) in fields.iter().enumerate() { out[17 + i] = f as u8; }
    let mut o = 17 + fields.len();
    out[o..o + hdr].copy_from_slice(&data[..hdr]); o += hdr;
    out[o..o + tail.len()].copy_from_slice(tail);
    let body_base = o + tail.len();
    let mut f_off = 0usize;
    for &fk in fields {
        let w = fk.width();
        if matches!(fk, FieldKind::F64Le | FieldKind::F64Be) {
            let mut prev = 0u64;
            for r in 0..nrows {
                let v = phi_fwd(rd_field(data, hdr + r * stride + f_off, fk), 64);
                let diff = v.wrapping_sub(prev);
                let bs = if fk == FieldKind::F64Le { diff.to_le_bytes() } else { diff.to_be_bytes() };
                for lane in 0..8 { out[body_base + (f_off + lane) * nrows + r] = bs[lane]; }
                prev = v;
            }
        } else {
            for r in 0..nrows {
                for lane in 0..w { out[body_base + (f_off + lane) * nrows + r] = data[hdr + r * stride + f_off + lane]; }
            }
        }
        f_off += w;
    }
    out
}

pub fn fmt1_decode(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 17 || &blob[..4] != b"FMT1" { return Err("bad FMT1 magic".into()); }
    let hdr = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    let stride = u16::from_le_bytes([blob[8], blob[9]]) as usize;
    let nrows = u32::from_le_bytes([blob[10], blob[11], blob[12], blob[13]]) as usize;
    let tail_len = u16::from_le_bytes([blob[14], blob[15]]) as usize;
    let nf = blob[16] as usize;
    let body_len = nrows.checked_mul(stride).ok_or("FMT1 body overflow")?;
    let body_base = 17usize.checked_add(nf).and_then(|v| v.checked_add(hdr)).and_then(|v| v.checked_add(tail_len)).ok_or("FMT1 overflow")?;
    if body_base.checked_add(body_len) != Some(blob.len()) { return Err("FMT1 size mismatch".into()); }
    let total = hdr.checked_add(body_len).and_then(|v| v.checked_add(tail_len)).ok_or("FMT1 overflow")?;
    if total > max_out { return Err("FMT1 exceeds output budget".into()); }
    let (mut fields, mut off) = (Vec::with_capacity(nf), 0usize);
    for i in 0..nf {
        let fk = FieldKind::from_u8(blob[17 + i]).ok_or("FMT1 bad field kind")?;
        off = off.checked_add(fk.width()).ok_or("FMT1 stride overflow")?;
        fields.push(fk);
    }
    if off != stride { return Err("FMT1 stride mismatch".into()); }
    let mut out = vec![0u8; total];
    out[..hdr].copy_from_slice(&blob[17 + nf..17 + nf + hdr]);
    out[hdr + body_len..].copy_from_slice(&blob[17 + nf + hdr..body_base]);
    let mut f_off = 0usize;
    for &fk in &fields {
        let w = fk.width();
        if matches!(fk, FieldKind::F64Le | FieldKind::F64Be) {
            let mut prev = 0u64;
            for r in 0..nrows {
                let mut bs = [0u8; 8];
                for lane in 0..8 { bs[lane] = blob[body_base + (f_off + lane) * nrows + r]; }
                let diff = if fk == FieldKind::F64Le { u64::from_le_bytes(bs) } else { u64::from_be_bytes(bs) };
                let v = prev.wrapping_add(diff);
                wr_field(&mut out, hdr + r * stride + f_off, phi_inv(v, 64), fk);
                prev = v;
            }
        } else {
            for r in 0..nrows {
                for lane in 0..w { out[hdr + r * stride + f_off + lane] = blob[body_base + (f_off + lane) * nrows + r]; }
            }
        }
        f_off += w;
    }
    Ok(out)
}

