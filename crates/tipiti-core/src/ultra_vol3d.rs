// Vol3D-NLMS (V3N1): 2D/3D raster geometry probe + 6-tap Sign-NLMS + 125-state bias + VolRc.
use crate::ultra_rc::{RC_PROB_INIT, RcDec, RcEnc};

const NTAPS: usize = 6;
const NREG: usize = 4;
const BIAS_STATES: usize = 128;

#[derive(Clone, Copy, Debug)]
pub struct VolGeom {
    pub hdr: usize,
    pub w: usize,
    pub h_slice: usize,
    pub bits: u8,
    pub be: bool,
    pub is_3d: bool,
}

#[inline(always)]
fn read_px(data: &[u8], off: usize, bits: u8, be: bool) -> i32 {
    if bits <= 8 { i32::from(data[off]) }
    else if be { i32::from(u16::from_be_bytes([data[off], data[off + 1]])) }
    else { i32::from(u16::from_le_bytes([data[off], data[off + 1]])) }
}

#[inline(always)]
fn write_px(out: &mut [u8], off: usize, v: i32, bits: u8, be: bool) {
    if bits <= 8 { out[off] = v as u8; }
    else if be { out[off..off + 2].copy_from_slice(&(v as u16).to_be_bytes()); }
    else { out[off..off + 2].copy_from_slice(&(v as u16).to_le_bytes()); }
}

pub fn probe_vol_geom(data: &[u8]) -> Option<VolGeom> {
    if data.len() < 131_072 { return None; }
    let mid = (data.len() / 2) & !1;
    let s = &data[mid..mid + 32_768.min(data.len() - mid)];
    let (mut d_ev, mut d_od, mut d_b1) = (0u64, 0u64, 0u64);
    for i in 0..s.len() - 2 {
        if (i & 1) == 0 { d_ev += u64::from(s[i].abs_diff(s[i + 2])); } else { d_od += u64::from(s[i].abs_diff(s[i + 2])); }
        d_b1 += u64::from(s[i].abs_diff(s[i + 1]));
    }
    let is16 = (d_ev.min(d_od) as f64 * 1.8 < d_ev.max(d_od) as f64) && d_ev.min(d_od) < s.len() as u64 * 12;
    if !is16 && (d_b1 as f64 / s.len() as f64) > 36.0 { return None; }
    let (bits, be) = if is16 { (16u8, d_ev < d_od) } else { (8u8, false) };
    let bpp = if is16 { 2usize } else { 1usize };

    let mut best = (0usize, 0usize, f64::MAX);
    let hdrs: &[usize] = if is16 { &[0, 1] } else { &[0] };
    for &hdr in hdrs {
        let base = mid + hdr;
        let mut w = 128usize;
        while w <= 4096 {
            let row_b = w * bpp;
            if base + row_b * 20 < data.len() {
                let (mut err, mut cnt, step) = (0u64, 0u64, (w / 64).max(1));
                for r in 0..16usize {
                    let off = base + r * row_b;
                    let mut x = 0usize;
                    while x < w {
                        let p0 = off + x * bpp;
                        err += (read_px(data, p0, bits, be) - read_px(data, p0 + row_b, bits, be)).unsigned_abs() as u64;
                        cnt += 1; x += step;
                    }
                }
                let avg = err as f64 / cnt.max(1) as f64;
                if avg < best.2 { best = (hdr, w, avg); }
            }
            w += if w < 512 { 16 } else if w < 1024 { 32 } else { 64 };
        }
    }
    let (hdr, w, mae_2d) = best;
    if w == 0 { return None; }
    let (mut best_w, mut best_mae) = (w, mae_2d);
    for wc in w.saturating_sub(16).max(64)..=(w + 16).min(4096) {
        let row_b = wc * bpp;
        if mid + hdr + row_b * 20 >= data.len() { continue; }
        let (mut err, mut cnt, step) = (0u64, 0u64, (wc / 64).max(1));
        for r in 0..16usize {
            let off = mid + hdr + r * row_b;
            let mut x = 0usize;
            while x < wc {
                let p0 = off + x * bpp;
                err += (read_px(data, p0, bits, be) - read_px(data, p0 + row_b, bits, be)).unsigned_abs() as u64;
                cnt += 1; x += step;
            }
        }
        let avg = err as f64 / cnt.max(1) as f64;
        if avg < best_mae { best_mae = avg; best_w = wc; }
    }
    let row_b = best_w * bpp;
    let nrows = (data.len() - hdr) / row_b;
    if nrows < 64 { return None; }
    let (mut best_hz, mut best_z_mae) = (nrows, f64::MAX);
    for &hz in &[128usize, 192, 256, 320, 384, 512, 257, 258] {
        let slice_b = hz * row_b;
        if slice_b * 6 + hdr >= data.len() { continue; }
        let (mut err, mut cnt, s0) = (0u64, 0u64, hdr + slice_b * 2);
        for r in (0..hz).step_by(8) {
            for x in (0..best_w).step_by(8) {
                let p0 = s0 + r * row_b + x * bpp;
                if p0 + slice_b + bpp <= data.len() {
                    err += (read_px(data, p0, bits, be) - read_px(data, p0 + slice_b, bits, be)).unsigned_abs() as u64;
                    cnt += 1;
                }
            }
        }
        let avg = err as f64 / cnt.max(1) as f64;
        if avg < best_z_mae { best_z_mae = avg; best_hz = hz; }
    }
    let is_3d = best_z_mae < best_mae * 0.92 && best_hz < nrows;
    Some(VolGeom { hdr, w: best_w, h_slice: if is_3d { best_hz } else { nrows }, bits, be, is_3d })
}

#[inline(always)]
fn med_pred(w: i32, n: i32, nw: i32) -> i32 {
    let (mn, mx) = (w.min(n), w.max(n));
    if nw >= mx { mn } else if nw <= mn { mx } else { w + n - nw }
}

struct NlmsBias { w: [[i32; NTAPS]; NREG], b_sum: [i64; BIAS_STATES], b_cnt: [u32; BIAS_STATES], b_shift: u32 }

impl NlmsBias {
    fn new(bits: u8) -> Self {
        Self { w: [[0i32; NTAPS]; NREG], b_sum: [0i64; BIAS_STATES], b_cnt: [0u32; BIAS_STATES], b_shift: if bits > 8 { 4 } else { 0 } }
    }
    #[inline(always)]
    fn quant_grad(&self, g: i32) -> i32 {
        let (t1, t2) = (2i32 << self.b_shift, 8i32 << self.b_shift);
        if g <= -t2 { -2 } else if g <= -t1 { -1 } else if g < t1 { 0 } else if g < t2 { 1 } else { 2 }
    }
    #[inline(always)]
    fn bias_ctx(&self, g1: i32, g2: i32, g3: i32) -> (usize, i32) {
        let (mut q1, mut q2, mut q3) = (self.quant_grad(g1), self.quant_grad(g2), self.quant_grad(g3));
        let sign = if q1 < 0 || (q1 == 0 && q2 < 0) || (q1 == 0 && q2 == 0 && q3 < 0) {
            q1 = -q1; q2 = -q2; q3 = -q3; -1i32
        } else { 1i32 };
        ((((q1 + 2) * 25 + (q2 + 2) * 5 + (q3 + 2)) as usize).min(BIAS_STATES - 1), sign)
    }
    #[inline(always)]
    fn predict(&self, mu: i32, d: &[i32; NTAPS], reg: usize, b_ctx: usize, b_sign: i32, max_px: i32) -> (i32, i32) {
        let mut acc = 0i64;
        for k in 0..NTAPS { acc += i64::from(self.w[reg][k]) * i64::from(d[k]); }
        let pred_nlms = (mu + ((acc + 2048) >> 12) as i32).clamp(0, max_px);
        let cnt = self.b_cnt[b_ctx];
        let bias = if cnt > 0 { (self.b_sum[b_ctx] / i64::from(cnt)) as i32 } else { 0 };
        (pred_nlms, (pred_nlms + b_sign * bias).clamp(0, max_px))
    }
    #[inline(always)]
    fn update(&mut self, d: &[i32; NTAPS], reg: usize, b_ctx: usize, b_sign: i32, e_nlms: i32, bits: u8) {
        let clip_b = if bits > 8 { 512 } else { 64 };
        self.b_sum[b_ctx] += i64::from(e_nlms.clamp(-clip_b, clip_b) * b_sign);
        self.b_cnt[b_ctx] += 1;
        if self.b_cnt[b_ctx] >= 64 { self.b_sum[b_ctx] >>= 1; self.b_cnt[b_ctx] >>= 1; }
        if e_nlms == 0 { return; }
        let se = if e_nlms > 0 { 1i32 } else { -1i32 };
        let mut d_abs = if bits > 8 { 2048i32 } else { 512i32 };
        for &dk in d { d_abs += dk.abs(); }
        let wk = &mut self.w[reg];
        for k in 0..NTAPS {
            let step = ((i64::from(se) * i64::from(d[k]) * 64) / i64::from(d_abs)) as i32;
            wk[k] = (wk[k] + step - (wk[k] >> 12)).clamp(-4096, 4095);
        }
    }
}

struct VolRc { p_zero: [u16; 64], p_sign: [u16; 48], p_msb: [[u16; 16]; 16], p_top2: [[u16; 4]; 256], p_low: [[u16; 16]; 16] }

impl VolRc {
    fn new() -> Box<Self> {
        Box::new(Self {
            p_zero: [RC_PROB_INIT; 64], p_sign: [RC_PROB_INIT; 48],
            p_msb: [[RC_PROB_INIT; 16]; 16], p_top2: [[RC_PROB_INIT; 4]; 256], p_low: [[RC_PROB_INIT; 16]; 16],
        })
    }
    #[inline(always)]
    fn enc(&mut self, rc: &mut RcEnc, e: i32, c_sig: usize, z_ctx: usize, s_ctx: usize, max_bits: usize) {
        let nz = e != 0;
        rc.enc_bit_adapt(&mut self.p_zero[c_sig * 4 + z_ctx], 5, nz);
        if !nz { return; }
        rc.enc_bit_adapt(&mut self.p_sign[c_sig * 3 + s_ctx], 5, e < 0);
        let mag = e.unsigned_abs();
        let m = (31 - mag.leading_zeros()) as usize;
        for (k, p) in self.p_msb[c_sig].iter_mut().enumerate().take(max_bits) { let gt = m > k; rc.enc_bit_adapt(p, 5, gt); if !gt { break; } }
        let mut node = 1usize;
        for bi in (0..m).rev() {
            let bit = ((mag >> bi) & 1) != 0;
            if m - 1 - bi < 2 { rc.enc_bit_adapt(&mut self.p_top2[m * 16 + c_sig][node], 5, bit); node = (node << 1) | usize::from(bit); }
            else { rc.enc_bit_adapt(&mut self.p_low[c_sig][bi], 6, bit); }
        }
    }
    #[inline(always)]
    fn dec(&mut self, rc: &mut RcDec<'_>, c_sig: usize, z_ctx: usize, s_ctx: usize, max_bits: usize) -> i32 {
        if !rc.dec_bit_adapt(&mut self.p_zero[c_sig * 4 + z_ctx], 5) { return 0; }
        let neg = rc.dec_bit_adapt(&mut self.p_sign[c_sig * 3 + s_ctx], 5);
        let mut m = 0usize;
        while m < max_bits && rc.dec_bit_adapt(&mut self.p_msb[c_sig][m], 5) { m += 1; }
        let (mut mag, mut node) = (1u32 << m.min(31), 1usize);
        for bi in (0..m.min(16)).rev() {
            let bit = if m - 1 - bi < 2 {
                let b = rc.dec_bit_adapt(&mut self.p_top2[m.min(15) * 16 + c_sig][node], 5);
                node = (node << 1) | usize::from(b); b
            } else { rc.dec_bit_adapt(&mut self.p_low[c_sig][bi], 6) };
            if bit { mag |= 1u32 << bi; }
        }
        if neg { -(mag as i32) } else { mag as i32 }
    }
}

#[inline(always)]
fn log2_u32(v: u32) -> usize { if v == 0 { 0 } else { (31 - v.leading_zeros()) as usize } }

#[inline(always)]
fn build_features(px: &[i32], x: usize, y: usize, w: usize, h_tot: usize, z_stride: usize, is_3d: bool) -> (i32, [i32; NTAPS], usize, i32, i32, i32) {
    let (idx, yi, xi) = (y * w + x, y as isize, x as isize);
    let wp = if x > 0 { px[idx - 1] } else if y > 0 { px[idx - w] } else { 0 };
    let np = if y > 0 { px[idx - w] } else { wp };
    let nw = if x > 0 && y > 0 { px[idx - w - 1] } else { wp.min(np) };
    let ne = if y > 0 && x + 1 < w { px[idx - w + 1] } else { np };
    let get = |yy: isize, xx: isize| -> i32 {
        if yy < 0 || yy >= h_tot as isize || xx < 0 || xx >= w as isize { return wp; }
        let pi = (yy as usize) * w + (xx as usize);
        if pi < idx { px[pi] } else { wp }
    };
    let mu = if y == 0 && x == 0 { 0 } else if y == 0 { wp } else if x == 0 { np } else { med_pred(wp, np, nw) };
    let (g1, g2, g3) = (ne - np, np - nw, nw - wp);
    let reg = (log2_u32(1 + g1.unsigned_abs() + g2.unsigned_abs() + g3.unsigned_abs()) >> 2).min(NREG - 1);
    let cl = |v: i32| v.clamp(-4096, 4095);
    let tap5 = if is_3d && idx >= z_stride { cl(px[idx - z_stride] - mu) } else { cl(get(yi - 2, xi) - mu) };
    (mu, [cl(wp - mu), cl(np - mu), cl(nw - mu), cl(ne - mu), cl(get(yi, xi - 2) - mu), tap5], reg, g1, g2, g3)
}

#[inline(always)]
fn wrap_res(val: i32, pred: i32, bits: u8) -> i32 {
    if bits <= 8 { i32::from((val as u8).wrapping_sub(pred as u8) as i8) } else { i32::from((val as u16).wrapping_sub(pred as u16) as i16) }
}
#[inline(always)]
fn unwrap_res(pred: i32, e: i32, bits: u8) -> i32 {
    if bits <= 8 { i32::from((pred as u8).wrapping_add(e as u8)) } else { i32::from((pred as u16).wrapping_add(e as u16)) }
}

pub fn compress_vol3d_rls(data: &[u8], g: VolGeom) -> Vec<u8> {
    let bpp = if g.bits <= 8 { 1usize } else { 2usize };
    let h_tot = (data.len() - g.hdr) / (g.w * bpp);
    let tail = &data[g.hdr + h_tot * g.w * bpp..];
    let (n, max_px, max_bits, z_stride) = (g.w * h_tot, if g.bits <= 8 { 255 } else { 65535 }, usize::from(g.bits), g.h_slice * g.w);
    let mut px = vec![0i32; n];
    for (i, slot) in px.iter_mut().enumerate() { *slot = read_px(data, g.hdr + i * bpp, g.bits, g.be); }
    let (mut errs, mut pred_st, mut vrc, mut enc) = (vec![0i32; n], NlmsBias::new(g.bits), VolRc::new(), RcEnc::with_capacity(data.len() / 4 + 256));
    for y in 0..h_tot {
        for x in 0..g.w {
            let idx = y * g.w + x;
            let (mu, d, reg, g1, g2, g3) = build_features(&px, x, y, g.w, h_tot, z_stride, g.is_3d);
            let (b_ctx, b_sign) = pred_st.bias_ctx(g1, g2, g3);
            let (pred_nlms, pred) = pred_st.predict(mu, &d, reg, b_ctx, b_sign, max_px);
            let ew = if x > 0 { errs[idx - 1] } else { 0 };
            let en = if y > 0 { errs[idx - g.w] } else { 0 };
            let enw = if x > 0 && y > 0 { errs[idx - g.w - 1] } else { 0 };
            let ene = if y > 0 && x + 1 < g.w { errs[idx - g.w + 1] } else { 0 };
            let ez = if g.is_3d && idx >= z_stride { errs[idx - z_stride] } else { 0 };
            let sig = (2 * ew.unsigned_abs() + 2 * en.unsigned_abs() + enw.unsigned_abs() + ene.unsigned_abs() + ez.unsigned_abs()) >> 3;
            let (c_sig, z_ctx) = (log2_u32(1 + sig).min(15), (usize::from(ew == 0) << 1) | usize::from(en == 0));
            let s_ctx = if ew + en < 0 { 0 } else if ew + en == 0 { 1 } else { 2 };
            let e = wrap_res(px[idx], pred, g.bits);
            vrc.enc(&mut enc, e, c_sig, z_ctx, s_ctx, max_bits);
            errs[idx] = e;
            pred_st.update(&d, reg, b_ctx, b_sign, wrap_res(px[idx], pred_nlms, g.bits), g.bits);
        }
    }
    let payload = enc.finish();
    let mut out = Vec::with_capacity(26 + g.hdr + tail.len() + payload.len());
    out.extend_from_slice(b"V3N1");
    out.extend_from_slice(&(g.hdr as u32).to_le_bytes());
    out.extend_from_slice(&(g.w as u32).to_le_bytes());
    out.extend_from_slice(&(h_tot as u32).to_le_bytes());
    out.extend_from_slice(&(g.h_slice as u32).to_le_bytes());
    out.push(g.bits);
    out.push((u8::from(g.be) << 1) | u8::from(g.is_3d));
    out.extend_from_slice(&(tail.len() as u32).to_le_bytes());
    out.extend_from_slice(&data[..g.hdr]);
    out.extend_from_slice(tail);
    out.extend_from_slice(&payload);
    out
}

pub fn decompress_vol3d_rls(blob: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 26 || &blob[..4] != b"V3N1" { return Err("bad V3N1 magic".into()); }
    let hdr = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    let w = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]) as usize;
    let h_tot = u32::from_le_bytes([blob[12], blob[13], blob[14], blob[15]]) as usize;
    let h_slice = u32::from_le_bytes([blob[16], blob[17], blob[18], blob[19]]) as usize;
    let bits = blob[20];
    let (be, is_3d) = ((blob[21] & 2) != 0, (blob[21] & 1) != 0);
    let tail_len = u32::from_le_bytes([blob[22], blob[23], blob[24], blob[25]]) as usize;
    let bpp = if bits == 16 { 2usize } else if bits == 8 { 1usize } else { return Err("V3N1 bad bits".into()); };
    let n = w.checked_mul(h_tot).ok_or("V3N1 dim overflow")?;
    let pix_bytes = n.checked_mul(bpp).ok_or("V3N1 bytes overflow")?;
    let total = hdr.checked_add(pix_bytes).and_then(|v| v.checked_add(tail_len)).ok_or("V3N1 len overflow")?;
    if total != expected_raw_len { return Err("V3N1 expected raw len mismatch".into()); }
    let p_off = 26usize.checked_add(hdr).and_then(|v| v.checked_add(tail_len)).ok_or("V3N1 off overflow")?;
    if p_off > blob.len() { return Err("V3N1 truncated".into()); }
    let (max_px, max_bits) = (if bits <= 8 { 255 } else { 65535 }, usize::from(bits));
    let z_stride = h_slice.saturating_mul(w);
    let (mut px, mut errs, mut pred_st, mut vrc, mut dec) = (vec![0i32; n], vec![0i32; n], NlmsBias::new(bits), VolRc::new(), RcDec::new(&blob[p_off..]));
    for y in 0..h_tot {
        for x in 0..w {
            let idx = y * w + x;
            let (mu, d, reg, g1, g2, g3) = build_features(&px, x, y, w, h_tot, z_stride, is_3d);
            let (b_ctx, b_sign) = pred_st.bias_ctx(g1, g2, g3);
            let (pred_nlms, pred) = pred_st.predict(mu, &d, reg, b_ctx, b_sign, max_px);
            let ew = if x > 0 { errs[idx - 1] } else { 0 };
            let en = if y > 0 { errs[idx - w] } else { 0 };
            let enw = if x > 0 && y > 0 { errs[idx - w - 1] } else { 0 };
            let ene = if y > 0 && x + 1 < w { errs[idx - w + 1] } else { 0 };
            let ez = if is_3d && idx >= z_stride { errs[idx - z_stride] } else { 0 };
            let sig = (2 * ew.unsigned_abs() + 2 * en.unsigned_abs() + enw.unsigned_abs() + ene.unsigned_abs() + ez.unsigned_abs()) >> 3;
            let (c_sig, z_ctx) = (log2_u32(1 + sig).min(15), (usize::from(ew == 0) << 1) | usize::from(en == 0));
            let s_ctx = if ew + en < 0 { 0 } else if ew + en == 0 { 1 } else { 2 };
            let e = vrc.dec(&mut dec, c_sig, z_ctx, s_ctx, max_bits);
            errs[idx] = e;
            let val = unwrap_res(pred, e, bits);
            px[idx] = val;
            pred_st.update(&d, reg, b_ctx, b_sign, wrap_res(val, pred_nlms, bits), bits);
        }
    }
    let mut out = vec![0u8; total];
    out[..hdr].copy_from_slice(&blob[26..26 + hdr]);
    for (i, &v) in px.iter().enumerate().take(n) { write_px(&mut out, hdr + i * bpp, v, bits, be); }
    out[hdr + pix_bytes..].copy_from_slice(&blob[26 + hdr..p_off]);
    Ok(out)
}

