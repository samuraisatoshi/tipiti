// Lossless 16-bit RAW codec: YCoCg-R, hybrid 4-tap/MED, MDL k-split+zstd vs Tile64 Rice.
use crate::zstd_ffi;

const ENVELOPE_VER: u8 = 1;
const HYBRID_THRESH: i32 = 256;
const HYBRID_THRESH_8BIT: i32 = 16;
const PLANE_KSPLIT: u8 = 0;
const PLANE_RICE: u8 = 1;
const PLANE_KSPLIT_T16: u8 = 2;
const PLANE_RICE_T16: u8 = 3;
const RICE_TILE: usize = 64;
const RICE_QCAP: u32 = 31;
const RICE_MAX_K: usize = 10;
const KSPLIT_MAX_K: u8 = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raw16Mode {
    Rgb16Le = 0, Rgb16Be = 1, Bayer16Le = 2, Bayer16Be = 3, Gray16Le = 4, Gray16Be = 5,
}

impl Raw16Mode {
    pub fn id(&self) -> u8 { *self as u8 }
    pub fn from_id(id: u8) -> Option<Self> {
        Some(match id { 0 => Self::Rgb16Le, 1 => Self::Rgb16Be, 2 => Self::Bayer16Le, 3 => Self::Bayer16Be, 4 => Self::Gray16Le, 5 => Self::Gray16Be, _ => return None })
    }
    pub fn bytes_per_pixel(&self) -> usize { if matches!(self, Self::Rgb16Le | Self::Rgb16Be) { 6 } else { 2 } }
    pub fn label(&self) -> &'static str {
        ["rgb16le", "rgb16be", "bayer16le", "bayer16be", "gray16le", "gray16be"][self.id() as usize]
    }
    fn is_be(self) -> bool { self.id() & 1 == 1 }
    fn is_bayer(self) -> bool { matches!(self, Self::Bayer16Le | Self::Bayer16Be) }
    fn plane_count(self) -> u8 { match self { Self::Rgb16Le | Self::Rgb16Be => 3, Self::Bayer16Le | Self::Bayer16Be => 4, _ => 1 } }
}

#[inline] fn is_pnm_ws(b: u8) -> bool { matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c) }
#[inline] fn read_u32_le(b: &[u8], off: usize) -> usize {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) as usize
}
#[inline] fn read_u16(b: &[u8], off: usize, be: bool) -> i32 {
    let p = [b[off], b[off + 1]];
    (if be { u16::from_be_bytes(p) } else { u16::from_le_bytes(p) }) as i32
}
#[inline] fn write_u16(out: &mut [u8], off: usize, v: i32, be: bool) -> Result<(), String> {
    if !(0..=65535).contains(&v) { return Err(format!("sample out of u16 range: {v}")); }
    let p = if be { (v as u16).to_be_bytes() } else { (v as u16).to_le_bytes() };
    out[off..off + 2].copy_from_slice(&p);
    Ok(())
}

fn skip_pnm_ws_comments(raw: &[u8], mut pos: usize) -> usize {
    while pos < raw.len() {
        if is_pnm_ws(raw[pos]) { pos += 1; }
        else if raw[pos] == b'#' {
            while pos < raw.len() && raw[pos] != b'\n' && raw[pos] != b'\r' { pos += 1; }
        } else { break; }
    }
    pos
}

fn read_pnm_u32(raw: &[u8], pos: usize) -> Option<(u32, usize)> {
    let start = skip_pnm_ws_comments(raw, pos);
    let (mut cur, mut val) = (start, 0u32);
    while cur < raw.len() && raw[cur].is_ascii_digit() {
        val = val.checked_mul(10)?.checked_add((raw[cur] - b'0') as u32)?;
        cur += 1;
    }
    (cur > start).then_some((val, cur))
}

/// Parses a binary 16-bit Netpbm P6 (RGB) or P5 (Gray) header and returns raster offset.
pub fn parse_pnm16_header(raw: &[u8]) -> Option<(Raw16Mode, u32, u32, usize)> {
    if raw.len() < 4 || raw[0] != b'P' { return None; }
    let mode = match raw[1] { b'6' => Raw16Mode::Rgb16Be, b'5' => Raw16Mode::Gray16Be, _ => return None };
    if !is_pnm_ws(raw[2]) && raw[2] != b'#' { return None; }
    let (w, pos) = read_pnm_u32(raw, 2)?;
    let (h, pos) = read_pnm_u32(raw, pos)?;
    let (maxval, pos) = read_pnm_u32(raw, pos)?;
    // Exactly one whitespace byte separates maxval from raw pixel data.
    if pos >= raw.len() || !is_pnm_ws(raw[pos]) { return None; }
    if w < 1 || h < 1 || !(256..=65535).contains(&maxval) { return None; }
    Some((mode, w, h, pos + 1))
}

#[inline] pub(crate) fn ycocgr_fwd(r: i32, g: i32, b: i32) -> (i32, i32, i32) {
    let co = r - b; let t = b + (co >> 1); let cg = g - t; (t + (cg >> 1), co, cg)
}
#[inline] pub(crate) fn ycocgr_inv(y: i32, co: i32, cg: i32) -> (i32, i32, i32) {
    let t = y - (cg >> 1); let b = t - (co >> 1); (b + co, cg + t, b)
}
#[inline] fn med_pred(w: i32, n: i32, nw: i32) -> i32 {
    let (mn, mx) = (w.min(n), w.max(n));
    if nw >= mx { mn } else if nw <= mn { mx } else { w + n - nw }
}

#[inline] fn hybrid_pred(plane: &[i32], y: usize, x: usize, w: usize, thresh: i32) -> i32 {
    if y == 0 && x == 0 { return 0; }
    if y == 0 { return plane[x - 1]; }
    if x == 0 { return plane[(y - 1) * w]; }
    let (wp, np, nw) = (plane[y * w + x - 1], plane[(y - 1) * w + x], plane[(y - 1) * w + x - 1]);
    if (wp - nw).abs().max((np - nw).abs()) > thresh {
        return med_pred(wp, np, nw);
    }
    let row = (y - 1) * w;
    let (ne, nne) = (plane[row + (x + 1).min(w - 1)], plane[row + (x + 2).min(w - 1)]);
    (3 * wp + 3 * np + ne + nne + 4) >> 3
}

#[inline] fn zz_enc(e: i32) -> u32 {
    if e >= 0 { (e as u32) << 1 } else { (e.wrapping_neg() as u32).wrapping_shl(1).wrapping_sub(1) }
}
#[inline] fn zz_dec(z: u32) -> i32 {
    if (z & 1) == 0 { (z >> 1) as i32 } else { -((z >> 1) as i32) - 1 }
}

fn hybrid_pred_enc(plane: &[i32], w: usize, h: usize, thresh: i32) -> Vec<u32> {
    let mut out = vec![0u32; w * h];
    for y in 0..h { for x in 0..w { out[y * w + x] = zz_enc(plane[y * w + x].wrapping_sub(hybrid_pred(plane, y, x, w, thresh))); } }
    out
}
fn hybrid_pred_dec(z: &[u32], w: usize, h: usize, thresh: i32) -> Vec<i32> {
    let mut p = vec![0i32; w * h];
    for y in 0..h { for x in 0..w { p[y * w + x] = hybrid_pred(&p, y, x, w, thresh).wrapping_add(zz_dec(z[y * w + x])); } }
    p
}

struct BitW { buf: Vec<u8>, acc: u64, bits: u32 }
impl BitW {
    fn with_capacity(cap: usize) -> Self { Self { buf: Vec::with_capacity(cap), acc: 0, bits: 0 } }
    #[inline] fn put(&mut self, val: u32, nbits: u32) {
        let mask = if nbits == 32 { u64::from(u32::MAX) } else { (1u64 << nbits) - 1 };
        self.acc |= (u64::from(val) & mask) << self.bits;
        self.bits += nbits;
        while self.bits >= 8 { self.buf.push((self.acc & 0xFF) as u8); self.acc >>= 8; self.bits -= 8; }
    }
    #[inline] fn put_ones(&mut self, mut count: u32) {
        while count > 0 { let take = count.min(24); self.put((1u32 << take) - 1, take); count -= take; }
    }
    fn finish(mut self) -> Vec<u8> { if self.bits > 0 { self.buf.push((self.acc & 0xFF) as u8); } self.buf }
}

struct BitR<'a> { buf: &'a [u8], pos: usize, acc: u64, bits: u32 }
impl<'a> BitR<'a> {
    fn new(buf: &'a [u8]) -> Self { Self { buf, pos: 0, acc: 0, bits: 0 } }
    #[inline] fn get(&mut self, nbits: u32) -> Result<u32, String> {
        while self.bits < nbits {
            let b = *self.buf.get(self.pos).ok_or("truncated bitstream")?;
            self.pos += 1;
            self.acc |= u64::from(b) << self.bits;
            self.bits += 8;
        }
        let mask = if nbits == 32 { u32::MAX } else { (1u32 << nbits) - 1 };
        let v = (self.acc as u32) & mask;
        self.acc >>= nbits;
        self.bits -= nbits;
        Ok(v)
    }
    #[inline] fn get_unary(&mut self, cap: u32) -> Result<u32, String> {
        for q in 0..cap { if self.get(1)? == 0 { return Ok(q); } }
        Ok(cap)
    }
}

fn maybe_zstd(data: Vec<u8>, level: i32) -> (u8, Vec<u8>) {
    if data.is_empty() { return (0, data); }
    match zstd_ffi::compress(&data, level) {
        Ok(c) if c.len() < data.len() => (1, c),
        _ => (0, data),
    }
}

fn enc_ksplit(z: &[u32], zstd_level: i32, tag: u8) -> Option<Vec<u8>> {
    let n = z.len() as u64;
    let mut k = KSPLIT_MAX_K;
    for cand in 0..=KSPLIT_MAX_K {
        let under = z.iter().filter(|&&v| (v >> cand) < 255).count() as u64;
        // Exact integer equivalent of under / n >= 0.98.
        if under * 50 >= n * 49 { k = cand; break; }
    }
    let mut q8 = Vec::with_capacity(z.len());
    let mut esc = Vec::new();
    let mask = if k > 0 { (1u32 << k) - 1 } else { 0 };
    let mut bw = BitW::with_capacity(if k > 0 { (z.len() * k as usize).div_ceil(8) } else { 0 });
    for &v in z {
        let q = v >> k;
        if q >= 255 { q8.push(255); esc.extend_from_slice(&(q - 255).to_le_bytes()); } else { q8.push(q as u8); }
        if k > 0 { bw.put(v & mask, k as u32); }
    }
    let rem = if k > 0 { bw.finish() } else { Vec::new() };
    let (f_q, pq) = maybe_zstd(q8, zstd_level);
    let (f_e, pe) = maybe_zstd(esc, zstd_level);
    let (lq, le, lr) = (u32::try_from(pq.len()).ok()?, u32::try_from(pe.len()).ok()?, u32::try_from(rem.len()).ok()?);
    let mut out = Vec::with_capacity(17 + pq.len() + pe.len() + rem.len());
    out.extend_from_slice(&[tag, k, f_q, f_e, 0]);
    for len in [lq, le, lr] { out.extend_from_slice(&len.to_le_bytes()); }
    for part in [&pq, &pe, &rem] { out.extend_from_slice(part); }
    Some(out)
}

fn dec_ksplit(blob: &[u8], w: usize, h: usize) -> Result<Vec<u32>, String> {
    if blob.len() < 17 { return Err("ksplit header too short".into()); }
    let (k, f_q, f_e) = (blob[1], blob[2], blob[3]);
    if k > KSPLIT_MAX_K || f_q > 1 || f_e > 1 { return Err("invalid ksplit header flags".into()); }
    let (lq, le, lr) = (read_u32_le(blob, 5), read_u32_le(blob, 9), read_u32_le(blob, 13));
    let end_q = 17usize.checked_add(lq).ok_or("ksplit overflow")?;
    let end_e = end_q.checked_add(le).ok_or("ksplit overflow")?;
    let end_r = end_e.checked_add(lr).ok_or("ksplit overflow")?;
    if end_r != blob.len() { return Err("ksplit blob length mismatch".into()); }
    let n = w.checked_mul(h).ok_or("plane size overflow")?;
    let q8 = if f_q == 1 { zstd_ffi::decompress(&blob[17..end_q], n)? }
             else if lq == n { blob[17..end_q].to_vec() }
             else { return Err("ksplit q8 length mismatch".into()); };
    let esc_cnt = q8.iter().filter(|&&b| b == 255).count();
    let esc_bytes = esc_cnt.checked_mul(4).ok_or("ksplit escape overflow")?;
    let esc = if esc_cnt == 0 {
        if le != 0 { return Err("unexpected ksplit escape bytes".into()); }
        Vec::new()
    } else if f_e == 1 { zstd_ffi::decompress(&blob[end_q..end_e], esc_bytes)? }
    else if le == esc_bytes { blob[end_q..end_e].to_vec() }
    else { return Err("ksplit escape length mismatch".into()); };
    let rem_exp = if k > 0 { n.checked_mul(k as usize).ok_or("rem overflow")?.div_ceil(8) } else { 0 };
    if lr != rem_exp { return Err("ksplit remainder length mismatch".into()); }
    let mut br = BitR::new(&blob[end_e..end_r]);
    let (mut z, mut ei, max_q) = (Vec::with_capacity(n), 0usize, u32::MAX >> k);
    for &qv in &q8 {
        let q = if qv == 255 {
            let add = read_u32_le(&esc, ei) as u32;
            ei += 4;
            255u32.checked_add(add).ok_or("ksplit escape value overflow")?
        } else { qv as u32 };
        if q > max_q { return Err("ksplit shifted quotient overflow".into()); }
        z.push((q << k) | if k > 0 { br.get(k as u32)? } else { 0 });
    }
    Ok(z)
}

fn enc_rice(z: &[u32], w: usize, h: usize, tag: u8) -> Option<Vec<u8>> {
    let mut bw = BitW::with_capacity(z.len() * 2 + 64);
    for ty in (0..h).step_by(RICE_TILE) {
        let yend = (ty + RICE_TILE).min(h);
        for tx in (0..w).step_by(RICE_TILE) {
            let xend = (tx + RICE_TILE).min(w);
            let mut cost = [4u64; RICE_MAX_K + 1];
            for y in ty..yend { for x in tx..xend {
                let v = z[y * w + x];
                for (k, c) in cost.iter_mut().enumerate() {
                    let q = v >> k;
                    *c += if q < RICE_QCAP { u64::from(q) + 1 + k as u64 } else { u64::from(RICE_QCAP) + 24 + k as u64 };
                }
            }}
            let mut best_k = 0usize;
            for k in 1..=RICE_MAX_K { if cost[k] < cost[best_k] { best_k = k; } }
            bw.put(best_k as u32, 4);
            let mask = if best_k == 0 { 0 } else { (1u32 << best_k) - 1 };
            for y in ty..yend { for x in tx..xend {
                let v = z[y * w + x];
                let q = v >> best_k;
                if q < RICE_QCAP { bw.put_ones(q); bw.put(0, 1); }
                else if q < (1u32 << 24) { bw.put_ones(RICE_QCAP); bw.put(q, 24); }
                else { return None; }
                if best_k > 0 { bw.put(v & mask, best_k as u32); }
            }}
        }
    }
    let raw = bw.finish();
    let lr = u32::try_from(raw.len()).ok()?;
    let mut out = Vec::with_capacity(5 + raw.len());
    out.push(tag); out.extend_from_slice(&lr.to_le_bytes()); out.extend_from_slice(&raw);
    Some(out)
}

fn dec_rice(blob: &[u8], w: usize, h: usize) -> Result<Vec<u32>, String> {
    if blob.len() < 5 { return Err("rice header too short".into()); }
    if 5usize.checked_add(read_u32_le(blob, 1)) != Some(blob.len()) { return Err("rice blob length mismatch".into()); }
    let mut br = BitR::new(&blob[5..]);
    let mut z = vec![0u32; w.checked_mul(h).ok_or("plane size overflow")?];
    for ty in (0..h).step_by(RICE_TILE) {
        let yend = (ty + RICE_TILE).min(h);
        for tx in (0..w).step_by(RICE_TILE) {
            let xend = (tx + RICE_TILE).min(w);
            let k = br.get(4)?;
            if k as usize > RICE_MAX_K { return Err(format!("invalid rice k: {k}")); }
            let max_q = u32::MAX >> k;
            for y in ty..yend { for x in tx..xend {
                let q = br.get_unary(RICE_QCAP)?;
                let qval = if q < RICE_QCAP { q } else { br.get(24)? };
                if qval > max_q { return Err("rice shifted quotient overflow".into()); }
                z[y * w + x] = (qval << k) | if k > 0 { br.get(k)? } else { 0 };
            }}
        }
    }
    Ok(z)
}

fn encode_plane_t(plane: &[i32], w: usize, h: usize, zstd_level: i32, thresh: i32, ks_tag: u8, ri_tag: u8) -> Option<Vec<u8>> {
    let z = hybrid_pred_enc(plane, w, h, thresh);
    match (enc_ksplit(&z, zstd_level, ks_tag), enc_rice(&z, w, h, ri_tag)) {
        (Some(ks), Some(ri)) => Some(if ri.len() < ks.len() { ri } else { ks }),
        (Some(ks), None) => Some(ks),
        (None, Some(ri)) => Some(ri),
        (None, None) => None,
    }
}

pub(crate) fn encode_plane_bits(plane: &[i32], w: usize, h: usize, bits: u8, zstd_level: i32) -> Option<Vec<u8>> {
    let c256 = encode_plane_t(plane, w, h, zstd_level, HYBRID_THRESH, PLANE_KSPLIT, PLANE_RICE);
    if bits > 8 { return c256; }
    let c16 = encode_plane_t(plane, w, h, zstd_level, HYBRID_THRESH_8BIT, PLANE_KSPLIT_T16, PLANE_RICE_T16);
    match (c256, c16) {
        (Some(a), Some(b)) => Some(if b.len() < a.len() { b } else { a }),
        (a, b) => a.or(b),
    }
}

pub(crate) fn encode_plane(plane: &[i32], w: usize, h: usize, zstd_level: i32) -> Option<Vec<u8>> {
    encode_plane_bits(plane, w, h, 16, zstd_level)
}

pub(crate) fn decode_plane(blob: &[u8], w: usize, h: usize) -> Result<Vec<i32>, String> {
    let (z, thresh) = match *blob.first().ok_or("empty plane blob")? {
        PLANE_KSPLIT => (dec_ksplit(blob, w, h)?, HYBRID_THRESH),
        PLANE_RICE => (dec_rice(blob, w, h)?, HYBRID_THRESH),
        PLANE_KSPLIT_T16 => (dec_ksplit(blob, w, h)?, HYBRID_THRESH_8BIT),
        PLANE_RICE_T16 => (dec_rice(blob, w, h)?, HYBRID_THRESH_8BIT),
        m => return Err(format!("unknown plane mode: {m}")),
    };
    Ok(hybrid_pred_dec(&z, w, h, thresh))
}

fn split_planes(mode: Raw16Mode, w: usize, h: usize, px: &[u8]) -> (Vec<Vec<i32>>, usize, usize) {
    let be = mode.is_be();
    match mode {
        Raw16Mode::Rgb16Le | Raw16Mode::Rgb16Be => {
            let n = w * h;
            let (mut yp, mut cop, mut cgp) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
            for i in 0..n {
                let (y, co, cg) = ycocgr_fwd(read_u16(px, i * 6, be), read_u16(px, i * 6 + 2, be), read_u16(px, i * 6 + 4, be));
                yp.push(y); cop.push(co); cgp.push(cg);
            }
            (vec![yp, cop, cgp], w, h)
        }
        Raw16Mode::Bayer16Le | Raw16Mode::Bayer16Be => {
            let (hw, hh) = (w / 2, h / 2);
            let n = hw * hh;
            let (mut yp, mut cop, mut cgp, mut dgp) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
            for y in 0..hh {
                let (r0, r1) = (4 * y * w, (4 * y + 2) * w);
                for x in 0..hw {
                    let c0 = 4 * x;
                    let (r, g1, g2, b) = (read_u16(px, r0 + c0, be), read_u16(px, r0 + c0 + 2, be), read_u16(px, r1 + c0, be), read_u16(px, r1 + c0 + 2, be));
                    let dg = g2 - g1;
                    let (yv, co, cg) = ycocgr_fwd(r, g1 + (dg >> 1), b);
                    yp.push(yv); cop.push(co); cgp.push(cg); dgp.push(dg);
                }
            }
            (vec![yp, cop, cgp, dgp], hw, hh)
        }
        Raw16Mode::Gray16Le | Raw16Mode::Gray16Be => (vec![(0..w * h).map(|i| read_u16(px, i * 2, be)).collect()], w, h),
    }
}

/// Compresses a 16-bit RAW frame; returns None if MDL does not beat raw size.
pub fn encode_raw16_frame(mode: Raw16Mode, w: u32, h: u32, header_prefix: &[u8], pixels: &[u8], zstd_level: i32) -> Option<Vec<u8>> {
    if w < 1 || h < 1 || (mode.is_bayer() && (w < 2 || h < 2 || !w.is_multiple_of(2) || !h.is_multiple_of(2))) { return None; }
    let (wu, hu) = (w as usize, h as usize);
    if pixels.len() != wu.checked_mul(hu)?.checked_mul(mode.bytes_per_pixel())? { return None; }
    let hdr_len = u32::try_from(header_prefix.len()).ok()?;
    let raw_total = header_prefix.len().checked_add(pixels.len())?;
    let (planes, pw, ph) = split_planes(mode, wu, hu, pixels);
    let mut blobs = Vec::with_capacity(planes.len());
    for p in &planes { blobs.push(encode_plane(p, pw, ph, zstd_level)?); }
    let total = 15usize.checked_add(header_prefix.len())?.checked_add(blobs.len() * 4)?
        .checked_add(blobs.iter().try_fold(0usize, |a, b| a.checked_add(b.len()))?)?;
    if total >= raw_total { return None; }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&[ENVELOPE_VER, mode.id()]);
    for v in [w, h, hdr_len] { out.extend_from_slice(&v.to_le_bytes()); }
    out.extend_from_slice(header_prefix);
    out.push(blobs.len() as u8);
    for b in &blobs { out.extend_from_slice(&(u32::try_from(b.len()).ok()?).to_le_bytes()); }
    for b in &blobs { out.extend_from_slice(b); }
    Some(out)
}

/// Decodes a frame encoded by `encode_raw16_frame` and verifies exact output length.
pub fn decode_raw16_frame(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < 15 || payload[0] != ENVELOPE_VER { return Err("invalid raw16 envelope header".into()); }
    let mode = Raw16Mode::from_id(payload[1]).ok_or("unknown raw16 mode")?;
    let (w, h, hdr_len) = (read_u32_le(payload, 2), read_u32_le(payload, 6), read_u32_le(payload, 10));
    if w < 1 || h < 1 || (mode.is_bayer() && (w < 2 || h < 2 || w % 2 != 0 || h % 2 != 0)) {
        return Err("invalid raw16 dimensions".into());
    }
    let pix_len = w.checked_mul(h).and_then(|n| n.checked_mul(mode.bytes_per_pixel())).ok_or("raw size overflow")?;
    if hdr_len.checked_add(pix_len) != Some(expected_raw_len) { return Err("raw16 expected length mismatch".into()); }
    let hdr_end = 14usize.checked_add(hdr_len).ok_or("raw16 hdr_len overflow")?;
    if hdr_end >= payload.len() { return Err("truncated raw16 header prefix".into()); }
    let plane_count = payload[hdr_end];
    if plane_count != mode.plane_count() { return Err("raw16 plane count mismatch".into()); }
    let mut pos = hdr_end + 1;
    let tbl_end = pos.checked_add(plane_count as usize * 4).ok_or("raw16 table overflow")?;
    if tbl_end > payload.len() { return Err("truncated raw16 plane table".into()); }
    let lens: Vec<usize> = (0..plane_count as usize).map(|i| read_u32_le(payload, pos + i * 4)).collect();
    pos = tbl_end;
    let (pw, ph) = if mode.is_bayer() { (w / 2, h / 2) } else { (w, h) };
    let mut plane_blobs = Vec::with_capacity(lens.len());
    for ln in lens {
        let end = pos.checked_add(ln).ok_or("raw16 plane length overflow")?;
        if end > payload.len() { return Err("truncated raw16 plane blob".into()); }
        plane_blobs.push(&payload[pos..end]);
        pos = end;
    }
    if pos != payload.len() { return Err("trailing bytes in raw16 payload".into()); }
    let decoded: Vec<Result<Vec<i32>, String>> = if plane_blobs.len() > 1 && pw.saturating_mul(ph) >= 65_536 {
        std::thread::scope(|s| {
            let hs: Vec<_> = plane_blobs.iter().map(|&b| s.spawn(move || decode_plane(b, pw, ph))).collect();
            hs.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("raw16 worker panicked".into()))).collect()
        })
    } else {
        plane_blobs.into_iter().map(|b| decode_plane(b, pw, ph)).collect()
    };
    let mut planes = Vec::with_capacity(decoded.len());
    for r in decoded { planes.push(r?); }
    let be = mode.is_be();
    let mut out = vec![0u8; expected_raw_len];
    out[..hdr_len].copy_from_slice(&payload[14..hdr_end]);
    let pix = &mut out[hdr_len..];
    match mode {
        Raw16Mode::Rgb16Le | Raw16Mode::Rgb16Be => for i in 0..w * h {
            let (r, g, b) = ycocgr_inv(planes[0][i], planes[1][i], planes[2][i]);
            write_u16(pix, i * 6, r, be)?; write_u16(pix, i * 6 + 2, g, be)?; write_u16(pix, i * 6 + 4, b, be)?;
        },
        Raw16Mode::Bayer16Le | Raw16Mode::Bayer16Be => for y in 0..ph {
            let (r0, r1) = (4 * y * w, (4 * y + 2) * w);
            for x in 0..pw {
                let i = y * pw + x;
                let (r, gm, b) = ycocgr_inv(planes[0][i], planes[1][i], planes[2][i]);
                let (dg, c0) = (planes[3][i], 4 * x);
                let g1 = gm - (dg >> 1);
                write_u16(pix, r0 + c0, r, be)?; write_u16(pix, r0 + c0 + 2, g1, be)?;
                write_u16(pix, r1 + c0, g1 + dg, be)?; write_u16(pix, r1 + c0 + 2, b, be)?;
            }
        },
        Raw16Mode::Gray16Le | Raw16Mode::Gray16Be => for (i, &v) in planes[0].iter().enumerate() { write_u16(pix, i * 2, v, be)?; },
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn synth_pixels(mode: Raw16Mode, w: usize, h: usize) -> Vec<u8> {
        let be = mode.is_be();
        let mut out = Vec::with_capacity(w * h * mode.bytes_per_pixel());
        let push = |v: &mut Vec<u8>, s: u16| v.extend_from_slice(&if be { s.to_be_bytes() } else { s.to_le_bytes() });
        for y in 0..h {
            for x in 0..w {
                let edge = if x == w / 2 || y == h / 2 { 40000u16 } else { 0u16 };
                let base = ((x * 97 + y * 53) & 0x7FFF) as u16;
                if matches!(mode, Raw16Mode::Rgb16Le | Raw16Mode::Rgb16Be) {
                    push(&mut out, base.wrapping_add(edge));
                    push(&mut out, base.wrapping_add(123).wrapping_add(edge));
                    push(&mut out, base.wrapping_sub(77).wrapping_add(edge));
                } else {
                    push(&mut out, base.wrapping_add(edge));
                }
            }
        }
        out
    }

    #[test]
    fn roundtrip_all_modes_and_edges() {
        let cases = [
            (Raw16Mode::Rgb16Le, 73u32, 67u32), (Raw16Mode::Rgb16Be, 65, 71),
            (Raw16Mode::Bayer16Le, 130, 128), (Raw16Mode::Bayer16Be, 132, 134),
            (Raw16Mode::Gray16Le, 79, 69), (Raw16Mode::Gray16Be, 81, 65),
        ];
        for (mode, w, h) in cases {
            assert_eq!(Raw16Mode::from_id(mode.id()), Some(mode));
            let px = synth_pixels(mode, w as usize, h as usize);
            let enc = encode_raw16_frame(mode, w, h, b"", &px, 3).expect("should compress");
            assert_eq!(decode_raw16_frame(&enc, px.len()).expect("decode ok"), px, "{}", mode.label());
        }
        assert!(encode_raw16_frame(Raw16Mode::Bayer16Le, 3, 4, b"", &[0u8; 24], 3).is_none());
        // Direct k-split and Rice escape round-trip checks.
        let z: Vec<u32> = (0..4100u32).map(|i| if i % 19 == 0 { 9000 + i } else { i % 120 }).collect();
        assert_eq!(dec_ksplit(&enc_ksplit(&z, 3, PLANE_KSPLIT).unwrap(), 100, 41).unwrap(), z);
        assert_eq!(dec_rice(&enc_rice(&z, 100, 41, PLANE_RICE).unwrap(), 100, 41).unwrap(), z);
    }

    #[test]
    fn zero_regret_and_pnm_headers() {
        let mut rng = 0x9E37_79B9_7F4A_7C15u64;
        let noise: Vec<u8> = (0..64 * 64 * 2).map(|_| {
            rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; (rng >> 24) as u8
        }).collect();
        assert!(encode_raw16_frame(Raw16Mode::Gray16Le, 64, 64, b"", &noise, 3).is_none());
        let hdr = b"P6\n# camera meta\n71 67 # size\n65535\n";
        let mut raw = hdr.to_vec();
        raw.extend_from_slice(&synth_pixels(Raw16Mode::Rgb16Be, 71, 67));
        let (mode, w, h, off) = parse_pnm16_header(&raw).expect("valid p6");
        assert_eq!((mode, w, h, off), (Raw16Mode::Rgb16Be, 71, 67, hdr.len()));
        let enc = encode_raw16_frame(mode, w, h, &raw[..off], &raw[off..], 3).expect("compress");
        assert_eq!(decode_raw16_frame(&enc, raw.len()).expect("decode"), raw);
        assert_eq!(parse_pnm16_header(b"P5 8 8 4095 01234567"), Some((Raw16Mode::Gray16Be, 8, 8, 12)));
        assert_eq!(parse_pnm16_header(b"P6 8 8 255\n"), None);
    }

    #[test]
    fn real_corpus_cinema_and_bayer() {
        let cases = [
            (concat!(env!("CARGO_MANIFEST_DIR"), "/../../lab/corpus/raw_media/cinema_rgb16.raw"), Raw16Mode::Rgb16Le, 1024u32, 768u32, 42.6f64),
            (concat!(env!("CARGO_MANIFEST_DIR"), "/../../lab/corpus/raw_media/sensor_bayer14.raw"), Raw16Mode::Bayer16Le, 2048, 1536, 45.0),
        ];
        for (p, mode, w, h, max_ratio) in cases {
            let path = Path::new(p);
            if !path.exists() { continue; }
            let raw = std::fs::read(path).expect("read corpus");
            let enc = encode_raw16_frame(mode, w, h, b"", &raw, 3).expect("corpus must compress");
            let dec = decode_raw16_frame(&enc, raw.len()).expect("decode corpus");
            let ratio = enc.len() as f64 * 100.0 / raw.len() as f64;
            let parity_ok = dec == raw;
            println!("{} raw={} encoded={} ratio={:.4}% parity_ok={parity_ok}", mode.label(), raw.len(), enc.len(), ratio);
            assert!(parity_ok, "round-trip mismatch for {p}");
            assert!(ratio <= max_ratio, "ratio {ratio:.4}% > {max_ratio}% for {p}");
        }
    }
}
