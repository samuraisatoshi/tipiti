// Pure-integer 2D NL-PGDL Anscombe codec (magic MT16 under ALGO_PIC16_CM = 8).
// Causal non-local patch-graph diffusion lifting in variance-stabilizing Anscombe space.
use crate::ultra_pic16::Pic16Geom;
use crate::ultra_rc::{RcDec, RcEnc};

const S_SCALE: f64 = 256.0;
const CM_MASK: usize = 0xFFFF;

fn rd_u16(d: &[u8], off: usize) -> Option<u16> {
    let b = d.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn rd_u32(d: &[u8], off: usize) -> Option<u32> {
    let b = d.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

#[inline(always)]
fn rd16(data: &[u8], off: usize, be: bool) -> u16 {
    let bs = [data[off], data[off + 1]];
    if be { u16::from_be_bytes(bs) } else { u16::from_le_bytes(bs) }
}

fn estimate_poisson_params(pix: &[u16], w: usize, h: usize) -> (u32, u32) {
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); 16];
    let (step_y, step_x) = ((h / 64).max(1), (w / 64).max(1));
    for y in (1..h).step_by(step_y) {
        for x in (1..w).step_by(step_x) {
            let idx = y * w + x;
            let dxy = (i32::from(pix[idx]) - i32::from(pix[idx - 1])
                - i32::from(pix[idx - w]) + i32::from(pix[idx - w - 1])).unsigned_abs();
            bins[((pix[idx] as usize) >> 8).min(15)].push(dxy);
        }
    }
    let mut pts: Vec<(f64, f64)> = Vec::new();
    for (b, v) in bins.iter_mut().enumerate() {
        if v.len() < 40 { continue; }
        v.sort_unstable();
        let sigma = (v[v.len() / 2] as f64) / 1.349;
        let var = sigma * sigma;
        if var.is_finite() && var < 1e7 { pts.push(((b as f64 + 0.5) * 256.0, var)); }
    }
    let (mut alpha, mut sigma2) = (0.25f64, 16.0f64);
    if pts.len() >= 2 {
        let n = pts.len() as f64;
        let sx: f64 = pts.iter().map(|p| p.0).sum();
        let sy: f64 = pts.iter().map(|p| p.1).sum();
        let sxx: f64 = pts.iter().map(|p| p.0 * p.0).sum();
        let sxy: f64 = pts.iter().map(|p| p.0 * p.1).sum();
        let den = n * sxx - sx * sx;
        if den.abs() > 1e-6 {
            let a = ((n * sxy - sx * sy) / den).clamp(0.01, 64.0);
            alpha = a;
            sigma2 = ((sy - a * sx) / n).clamp(1.0, 4096.0);
        }
    }
    ((alpha * 256.0).round().clamp(1.0, 65535.0) as u32, (sigma2 * 16.0).round().clamp(1.0, 65535.0) as u32)
}

fn build_anscombe_lut(alpha_q8: u32, sig2_q4: u32) -> Vec<i32> {
    let a = (alpha_q8 as f64) / 256.0;
    let s2 = (sig2_q4 as f64) / 16.0;
    let mut u = vec![0i32; 65536];
    for (x, slot) in u.iter_mut().enumerate() {
        let val = S_SCALE * (2.0 / a) * (a * (x as f64) + 0.375 * a * a + s2).sqrt();
        *slot = val.round().clamp(0.0, 1_000_000_000.0) as i32;
    }
    u
}

#[inline(always)]
fn u_inv(u_lut: &[i32], v: i32) -> i32 {
    if v <= u_lut[0] { return 0; }
    if v >= u_lut[65535] { return 65535; }
    let idx = u_lut.partition_point(|&val| val < v).min(65535);
    if idx > 0 && (u_lut[idx - 1] - v).abs() <= (u_lut[idx] - v).abs() { (idx - 1) as i32 } else { idx as i32 }
}

fn build_exp_lut() -> [u32; 256] {
    let mut lut = [0u32; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let x = (i as f64) / 32.0;
        *slot = (4096.0 * (-0.5 * x * x).exp()).round() as u32;
    }
    lut
}

struct BitCm { p: [Vec<u16>; 12], c: [Vec<u8>; 12] }
impl BitCm {
    fn new() -> Self {
        Self {
            p: std::array::from_fn(|_| vec![2048u16; CM_MASK + 1]),
            c: std::array::from_fn(|_| vec![0u8; CM_MASK + 1]),
        }
    }
    #[inline(always)]
    fn pred(&self, idxs: &[usize; 12]) -> u16 {
        const W: [u32; 12] = [3, 4, 4, 3, 2, 2, 3, 2, 2, 2, 2, 1];
        let mut s = 0u32;
        for k in 0..12 { s += (self.p[k][idxs[k] & CM_MASK] as u32) * W[k]; }
        (s / 30).clamp(1, 4095) as u16
    }
    #[inline(always)]
    fn update(&mut self, idxs: &[usize; 12], bit: bool) {
        let tgt = if bit { 4095i32 } else { 0i32 };
        for k in 0..12 {
            let idx = idxs[k] & CM_MASK;
            let cnt = self.c[k][idx];
            if cnt < 63 { self.c[k][idx] = cnt + 1; }
            let sh = (3 + (cnt >> 3)).min(7);
            let cur = self.p[k][idx] as i32;
            self.p[k][idx] = (cur + ((tgt - cur) >> sh)).clamp(1, 4095) as u16;
        }
    }
}

#[inline(always)]
fn h_ctx(a: usize, b: usize, c: usize) -> usize {
    let mut x = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (c as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29;
    (x as usize) & CM_MASK
}

#[inline(always)]
fn med_pred(w: i32, n: i32, nw: i32) -> i32 {
    let (mn, mx) = (w.min(n), w.max(n));
    if nw >= mx { mn } else if nw <= mn { mx } else { w + n - nw }
}

#[inline(always)]
fn nl_pgdl_2d(
    u: &[i32], x_arr: &[u16], u_lut: &[i32], exp_lut: &[u32; 256],
    w: usize, y: usize, x: usize,
) -> (i32, usize, i32) {
    let idx = y * w + x;
    if y == 0 && x == 0 { return (0, 7, 0); }
    let wp = if x > 0 { i32::from(x_arr[idx - 1]) } else { -1 };
    let np = if y > 0 { i32::from(x_arr[idx - w]) } else { -1 };
    let nwp = if x > 0 && y > 0 { i32::from(x_arr[idx - w - 1]) } else { -1 };
    let nep = if y > 0 && x + 1 < w { i32::from(x_arr[idx - w + 1]) } else { -1 };
    let med = match (wp >= 0, np >= 0, nwp >= 0) {
        (true, true, true) => med_pred(wp, np, nwp),
        (true, true, false) => (wp + np) >> 1,
        (true, false, _) => wp,
        (false, true, _) => np,
        _ => 0,
    };
    let grad_loc = if wp >= 0 && np >= 0 && nwp >= 0 { (wp - nwp).abs() + (np - nwp).abs() } else { 0 };
    if wp < 0 || np < 0 || nwp < 0 || nep < 0 {
        let gbin = ((32 - grad_loc.leading_zeros()) as usize).min(15);
        return (med, gbin, grad_loc);
    }
    let (uw, un, unw, une) = (u[idx - 1], u[idx - w], u[idx - w - 1], u[idx - w + 1]);
    let mean_p = (uw + un + unw + une) >> 2;
    let (mut w_sum, mut dv_sum, mut v2_sum) = (0i64, 0i64, 0i64);
    for dy in 0..=4usize {
        if dy > y { break; }
        let qy = y - dy;
        if qy == 0 { continue; }
        let x_lo = x.saturating_sub(4);
        let x_hi = if dy == 0 { x.saturating_sub(1) } else { (x + 4).min(w - 2) };
        for qx in x_lo..=x_hi {
            if qx == 0 || (dy == 0 && qx >= x) { continue; }
            let qi = qy * w + qx;
            let (q_w, q_n, q_nw, q_ne) = (qi - 1, qi - w, qi - w - 1, qi - w + 1);
            let d2 = i64::from((uw - u[q_w]).abs()) + i64::from((un - u[q_n]).abs())
                + i64::from((unw - u[q_nw]).abs()) + i64::from((une - u[q_ne]).abs());
            let bin = ((d2 * 32) / (4 * 256)).min(255) as usize;
            let wt = exp_lut[bin] as i64;
            if wt == 0 { continue; }
            let diff = i64::from(u[qi] - ((u[q_w] + u[q_n] + u[q_nw] + u[q_ne]) >> 2));
            w_sum += wt;
            dv_sum += wt * diff;
            v2_sum += wt * diff * diff;
        }
    }
    let x_hat = if w_sum >= 64 {
        let x_nl = u_inv(u_lut, mean_p + ((dv_sum / (w_sum + 1)) as i32));
        if w_sum >= 1024 { (x_nl * 3 + med) >> 2 } else { (x_nl + med) >> 1 }
    } else { med };
    let disp = if w_sum > 0 { v2_sum / w_sum } else { (S_SCALE * S_SCALE) as i64 };
    let disp_bin = ((64 - disp.max(1).leading_zeros()) as usize / 2).min(15);
    (x_hat.clamp(0, 65535), disp_bin, grad_loc)
}

#[inline(always)]
fn zigzag_i32(d: i32) -> u16 {
    if d >= 0 { ((d as u32) << 1).min(65535) as u16 }
    else { (((-d) as u32) * 2 - 1).min(65535) as u16 }
}
#[inline(always)]
fn unzigzag_i32(zz: u16) -> i32 {
    if (zz & 1) == 0 { (zz >> 1) as i32 } else { -((zz >> 1) as i32) - 1 }
}

#[allow(clippy::too_many_arguments)]
fn make_res_ctx(c0: usize, bpos: usize, disp_bin: usize, gbin: usize, prev_e: usize, top_e: usize, xh_bin: usize) -> [usize; 12] {
    [
        h_ctx(c0, bpos, disp_bin), h_ctx(c0, bpos, gbin), h_ctx(c0, prev_e, disp_bin),
        h_ctx(c0, top_e, gbin), h_ctx(c0, prev_e, top_e), h_ctx(c0, bpos, xh_bin),
        h_ctx(c0, xh_bin, disp_bin), h_ctx(c0, 0, bpos), h_ctx(c0, prev_e, xh_bin),
        h_ctx(c0, top_e, disp_bin), h_ctx(c0, gbin, prev_e ^ (top_e << 4)),
        (bpos << 11) | (disp_bin << 7) | (c0 & 127),
    ]
}

/// Encodes a 2D 16-bit medical/raster image using MT16 (`NL-PGDL` in Anscombe space).
pub fn compress_mt16(data: &[u8], g: Pic16Geom) -> Result<Vec<u8>, String> {
    if g.is_3d || g.w == 0 || g.hdr >= data.len() { return Err("MT16 requires valid 2D 16-bit geom".into()); }
    let n = (data.len() - g.hdr) / 2;
    let h_tot = n / g.w;
    if h_tot == 0 || g.w > u16::MAX as usize || h_tot > u16::MAX as usize { return Err("MT16 invalid dims".into()); }
    let n_pix = g.w.checked_mul(h_tot).ok_or("MT16 pix overflow")?;
    let used = n_pix.checked_mul(2).ok_or("MT16 bytes overflow")?;
    let mut pix = vec![0u16; n_pix];
    for (i, slot) in pix.iter_mut().enumerate() { *slot = rd16(data, g.hdr + i * 2, g.be); }

    let (alpha_q8, sig2_q4) = estimate_poisson_params(&pix, g.w, h_tot);
    let u_lut = build_anscombe_lut(alpha_q8, sig2_q4);
    let exp_lut = build_exp_lut();

    let (mut u_buf, mut err_buf) = (vec![0i32; n_pix], vec![0u8; n_pix]);
    let (mut cm_res, mut rc, mut bias) = (BitCm::new(), RcEnc::with_capacity(n_pix), [0i32; 128]);
    for y in 0..h_tot {
        for x in 0..g.w {
            let idx = y * g.w + x;
            let actual = pix[idx];
            u_buf[idx] = u_lut[actual as usize];
            let (pred_raw, disp_bin, grad_loc) = nl_pgdl_2d(&u_buf, &pix, &u_lut, &exp_lut, g.w, y, x);
            let gbin = ((32 - grad_loc.leading_zeros()) as usize).min(15);
            let xh_bin = (pred_raw as usize >> 10).min(63);
            let b_key = ((disp_bin & 7) << 4) | (xh_bin & 15);
            let pred = (pred_raw + (bias[b_key] >> 6)).clamp(0, 65535);
            let diff = i32::from(actual) - pred;
            bias[b_key] = (bias[b_key] + diff.clamp(-256, 256)).clamp(-32768, 32768);
            let zz = zigzag_i32(diff);
            let prev_e = if x > 0 { err_buf[idx - 1] as usize } else { 0 };
            let top_e = if y > 0 { err_buf[idx - g.w] as usize } else { 0 };
            let mut c0 = 1usize;
            for s in (0..16).rev() {
                let bit = ((zz >> s) & 1) != 0;
                let idxs = make_res_ctx(c0, 15 - s, disp_bin, gbin, prev_e, top_e, xh_bin);
                let p0 = (4096 - cm_res.pred(&idxs) as u32).clamp(1, 4095) as u16;
                rc.enc_bit_p(p0, bit);
                cm_res.update(&idxs, bit);
                c0 = (c0 << 1) | usize::from(bit);
            }
            err_buf[idx] = (32 - i32::from(zz).leading_zeros()).min(15) as u8;
        }
    }
    let body = rc.finish();
    let tail = &data[g.hdr + used..];
    let mut out = Vec::with_capacity(29 + g.hdr + body.len() + tail.len());
    out.extend_from_slice(b"MT16");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(g.hdr as u32).to_le_bytes());
    out.extend_from_slice(&(g.w as u16).to_le_bytes());
    out.extend_from_slice(&(h_tot as u16).to_le_bytes());
    out.push(u8::from(g.be));
    out.extend_from_slice(&alpha_q8.to_le_bytes());
    out.extend_from_slice(&sig2_q4.to_le_bytes());
    out.extend_from_slice(&data[..g.hdr]);
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out.extend_from_slice(tail);
    Ok(out)
}

/// Strictly bounded inverse of `compress_mt16` (`MT16`).
pub fn decompress_mt16(blob: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 29 || &blob[..4] != b"MT16" { return Err("bad MT16 magic".into()); }
    let orig_len = rd_u32(blob, 4).ok_or("MT16 orig_len")? as usize;
    let hdr_len = rd_u32(blob, 8).ok_or("MT16 hdr_len")? as usize;
    let w = rd_u16(blob, 12).ok_or("MT16 w")? as usize;
    let h_tot = rd_u16(blob, 14).ok_or("MT16 h")? as usize;
    let be = (blob[16] & 1) != 0;
    let alpha_q8 = rd_u32(blob, 17).ok_or("MT16 alpha")?;
    let sig2_q4 = rd_u32(blob, 21).ok_or("MT16 sig2")?;
    if orig_len != expected_raw_len || w == 0 || h_tot == 0 || alpha_q8 == 0 || sig2_q4 == 0 {
        return Err("MT16 invalid header".into());
    }
    let n_pix = w.checked_mul(h_tot).ok_or("MT16 pix overflow")?;
    let pix_bytes = n_pix.checked_mul(2).ok_or("MT16 bytes overflow")?;
    if hdr_len.checked_add(pix_bytes).is_none_or(|e| e > orig_len) {
        return Err("MT16 exceeds output budget".into());
    }
    let hdr_end = 25usize.checked_add(hdr_len).ok_or("MT16 hdr ovf")?;
    let hdr = blob.get(25..hdr_end).ok_or("MT16 truncated hdr")?;
    let body_len = rd_u32(blob, hdr_end).ok_or("MT16 body_len")? as usize;
    let body_start = hdr_end.checked_add(4).ok_or("MT16 body start ovf")?;
    let body_end = body_start.checked_add(body_len).ok_or("MT16 body end ovf")?;
    let body = blob.get(body_start..body_end).ok_or("MT16 truncated body")?;
    let tail = blob.get(body_end..).ok_or("MT16 truncated tail")?;
    if hdr_len.saturating_add(pix_bytes).saturating_add(tail.len()) != orig_len {
        return Err("MT16 tail mismatch".into());
    }

    let u_lut = build_anscombe_lut(alpha_q8, sig2_q4);
    let exp_lut = build_exp_lut();
    let (mut pix, mut u_buf, mut err_buf) = (vec![0u16; n_pix], vec![0i32; n_pix], vec![0u8; n_pix]);
    let (mut cm_res, mut rc, mut bias) = (BitCm::new(), RcDec::new(body), [0i32; 128]);
    for y in 0..h_tot {
        for x in 0..w {
            let idx = y * w + x;
            let (pred_raw, disp_bin, grad_loc) = nl_pgdl_2d(&u_buf, &pix, &u_lut, &exp_lut, w, y, x);
            let gbin = ((32 - grad_loc.leading_zeros()) as usize).min(15);
            let xh_bin = (pred_raw as usize >> 10).min(63);
            let b_key = ((disp_bin & 7) << 4) | (xh_bin & 15);
            let pred = (pred_raw + (bias[b_key] >> 6)).clamp(0, 65535);
            let prev_e = if x > 0 { err_buf[idx - 1] as usize } else { 0 };
            let top_e = if y > 0 { err_buf[idx - w] as usize } else { 0 };
            let (mut c0, mut zz) = (1usize, 0u16);
            for s in (0..16).rev() {
                let idxs = make_res_ctx(c0, 15 - s, disp_bin, gbin, prev_e, top_e, xh_bin);
                let p0 = (4096 - cm_res.pred(&idxs) as u32).clamp(1, 4095) as u16;
                let bit = rc.dec_bit_p(p0);
                cm_res.update(&idxs, bit);
                if bit { zz |= 1 << s; }
                c0 = (c0 << 1) | usize::from(bit);
            }
            let diff = unzigzag_i32(zz);
            bias[b_key] = (bias[b_key] + diff.clamp(-256, 256)).clamp(-32768, 32768);
            let actual = (pred + diff).clamp(0, 65535) as u16;
            pix[idx] = actual;
            u_buf[idx] = u_lut[actual as usize];
            err_buf[idx] = (32 - i32::from(zz).leading_zeros()).min(15) as u8;
        }
    }
    let mut out = Vec::with_capacity(orig_len);
    out.extend_from_slice(hdr);
    for &p in &pix {
        if be { out.extend_from_slice(&p.to_be_bytes()); } else { out.extend_from_slice(&p.to_le_bytes()); }
    }
    out.extend_from_slice(tail);
    if out.len() != orig_len { return Err("MT16 output length mismatch".into()); }
    Ok(out)
}

