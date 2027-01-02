// Exact-bit-depth 12b/10b medical codecs (MRX3 2D & MRX4 3D under ALGO_PIC16_CM = 8).
use crate::ultra_mrx_cm::{
    Cm12, S_SCALE, build_anscombe, estimate_poisson, gap_p, h3, med_p, q_grad, q_mag, rd16, sgn_c, u_inv,
};
use crate::ultra_pic16::Pic16Geom;
use crate::ultra_rc::{RcDec, RcEnc};

const NT3: usize = 20;
const NT4: usize = 24;
const MASK3: usize = 0xFFFF;
const MASK4: usize = 0x3_FFFF;

#[inline(always)] fn zz(d: i32) -> u32 { if d >= 0 { (d as u32) << 1 } else { ((-d) as u32) * 2 - 1 } }
#[inline(always)] fn unzz(u: u32) -> i32 { if (u & 1) == 0 { (u >> 1) as i32 } else { -((u >> 1) as i32) - 1 } }

struct Header {
    orig_len: usize, w: usize, h_tot: usize, h_sl: usize,
    be: bool, is_3d: bool, bit_depth: u8, mn: u16, mx: u16, alpha_q8: u32, sig2_q4: u32,
}

#[allow(clippy::too_many_arguments)]
fn write_hdr(out: &mut Vec<u8>, magic: &[u8; 4], orig_len: usize, g: Pic16Geom, h_tot: usize, h_sl: usize, bd: u8, mn: u16, mx: u16, a: u32, s2: u32) -> Result<(), String> {
    let ol = u32::try_from(orig_len).map_err(|_| "MRX len ovf")?;
    let hl = u32::try_from(g.hdr).map_err(|_| "MRX hdr ovf")?;
    let wu = u16::try_from(g.w).map_err(|_| "MRX w ovf")?;
    let hu = u16::try_from(h_tot).map_err(|_| "MRX h ovf")?;
    let su = u16::try_from(h_sl).map_err(|_| "MRX sl ovf")?;
    out.extend_from_slice(magic);
    out.extend_from_slice(&ol.to_le_bytes());
    out.extend_from_slice(&hl.to_le_bytes());
    out.extend_from_slice(&wu.to_le_bytes());
    out.extend_from_slice(&hu.to_le_bytes());
    out.extend_from_slice(&su.to_le_bytes());
    out.push(u8::from(g.be) | (u8::from(g.is_3d) << 1));
    out.push(bd);
    out.extend_from_slice(&mn.to_le_bytes());
    out.extend_from_slice(&mx.to_le_bytes());
    out.extend_from_slice(&a.to_le_bytes());
    out.extend_from_slice(&s2.to_le_bytes());
    Ok(())
}

#[allow(clippy::type_complexity)]
fn parse_hdr<'a>(blob: &'a [u8], magic: &[u8; 4], max_out: usize) -> Result<(Header, &'a [u8], &'a [u8], &'a [u8]), String> {
    if blob.len() < 36 || &blob[..4] != magic { return Err("bad MRX magic".into()); }
    let orig_len = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    let hdr_len = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]) as usize;
    let w = u16::from_le_bytes([blob[12], blob[13]]) as usize;
    let h_tot = u16::from_le_bytes([blob[14], blob[15]]) as usize;
    let h_sl = u16::from_le_bytes([blob[16], blob[17]]) as usize;
    let flags = blob[18];
    let (be, is_3d) = ((flags & 1) != 0, (flags & 2) != 0);
    let bit_depth = blob[19];
    let mn = u16::from_le_bytes([blob[20], blob[21]]);
    let mx = u16::from_le_bytes([blob[22], blob[23]]);
    let alpha_q8 = u32::from_le_bytes([blob[24], blob[25], blob[26], blob[27]]);
    let sig2_q4 = u32::from_le_bytes([blob[28], blob[29], blob[30], blob[31]]);
    if orig_len > max_out || hdr_len > orig_len || w == 0 || h_tot == 0 || h_sl == 0 || !h_tot.is_multiple_of(h_sl) || mn > mx || !(1..=16).contains(&bit_depth) {
        return Err("MRX header bounds".into());
    }
    let npix = w.checked_mul(h_tot).ok_or("MRX npix ovf")?;
    let pix_bytes = npix.checked_mul(2).ok_or("MRX pix ovf")?;
    if hdr_len.checked_add(pix_bytes).is_none_or(|v| v > orig_len) { return Err("MRX dim oob".into()); }
    let hdr_end = 32usize.checked_add(hdr_len).ok_or("MRX pos ovf")?;
    let hdr = blob.get(32..hdr_end).ok_or("MRX hdr eof")?;
    let bl_end = hdr_end.checked_add(4).ok_or("MRX bl ovf")?;
    let bl_s = blob.get(hdr_end..bl_end).ok_or("MRX body len eof")?;
    let body_len = u32::from_le_bytes([bl_s[0], bl_s[1], bl_s[2], bl_s[3]]) as usize;
    let body_end = bl_end.checked_add(body_len).ok_or("MRX body ovf")?;
    let body = blob.get(bl_end..body_end).ok_or("MRX body eof")?;
    let tail = blob.get(body_end..).ok_or("MRX tail eof")?;
    Ok((Header { orig_len, w, h_tot, h_sl, be, is_3d, bit_depth, mn, mx, alpha_q8, sig2_q4 }, hdr, body, tail))
}

#[allow(clippy::type_complexity)]
fn prep_shifted(data: &[u8], g: Pic16Geom) -> Result<(usize, usize, usize, u8, u16, u16, Vec<u16>), String> {
    if g.w == 0 || g.hdr >= data.len() { return Err("MRX invalid geom".into()); }
    let n = (data.len() - g.hdr) / 2;
    let h_tot = n / g.w;
    let h_sl = if g.is_3d { g.h_slice } else { h_tot };
    if h_tot == 0 || h_sl == 0 || h_tot < h_sl { return Err("MRX invalid height".into()); }
    let h_tot = (h_tot / h_sl) * h_sl;
    let npix = g.w.checked_mul(h_tot).ok_or("MRX npix ovf")?;
    let (mut mn, mut mx) = (u16::MAX, 0u16);
    let mut pix = vec![0u16; npix];
    for (i, slot) in pix.iter_mut().enumerate() {
        let v = rd16(data, g.hdr + i * 2, g.be);
        *slot = v; mn = mn.min(v); mx = mx.max(v);
    }
    let bd = (16 - mx.saturating_sub(mn).leading_zeros()).max(1) as u8;
    for v in &mut pix { *v -= mn; }
    Ok((h_tot, h_sl, npix, bd, mn, mx, pix))
}

// --- MRX3 (2D 12-bit shifted NL-PGDL Anscombe + 10-tap NLMS + 64K CM12) ---
struct Eng3 {
    w: usize, h_sl: usize, max_val: i32, cm: Cm12,
    nlms_w: [[f64; NT3]; 4], ens_w: [[f64; 3]; 4],
    bias_acc: [f64; 125], bias_cnt: [u32; 125],
    pix: Vec<i32>, errs: Vec<i32>, u_buf: Vec<i32>, u_lut: Vec<i32>, elut: [u32; 256],
}

impl Eng3 {
    fn new(w: usize, h_sl: usize, npix: usize, max_val: i32, a: u32, s2: u32) -> Self {
        let mut init_w = [0.0f64; NT3];
        init_w[..6].copy_from_slice(&[0.50, 0.50, -0.24, 0.14, 0.04, 0.04]);
        init_w[6] = 0.01; init_w[7] = 0.01;
        let (u_lut, elut) = build_anscombe(a, s2, max_val as usize);
        Self {
            w, h_sl, max_val, cm: Cm12::new(16, 1024, 512, 16_384),
            nlms_w: [init_w; 4], ens_w: [[0.50, 0.30, 0.20]; 4],
            bias_acc: [0.0; 125], bias_cnt: [0; 125],
            pix: vec![0; npix], errs: vec![0; npix], u_buf: vec![0; npix], u_lut, elut,
        }
    }
    #[inline(always)] fn px(&self, y: usize, x: usize, dy: isize, dx: isize) -> i32 {
        let (ny, nx) = (y as isize + dy, x as isize + dx);
        if ny < 0 || nx < 0 || ny >= self.h_sl as isize || nx >= self.w as isize { return 0; }
        self.pix[ny as usize * self.w + nx as usize]
    }
    #[inline(always)] fn er(&self, y: usize, x: usize, dy: isize, dx: isize) -> i32 {
        let (ny, nx) = (y as isize + dy, x as isize + dx);
        if ny < 0 || nx < 0 || ny >= self.h_sl as isize || nx >= self.w as isize { return 0; }
        self.errs[ny as usize * self.w + nx as usize]
    }
    fn nl_pgdl(&self, y: usize, x: usize, med: f64) -> (f64, usize) {
        if y == 0 || x == 0 || x + 1 >= self.w { return (med, 7); }
        let idx = y * self.w + x;
        let (uw, un, unw, une) = (self.u_buf[idx - 1], self.u_buf[idx - self.w], self.u_buf[idx - self.w - 1], self.u_buf[idx - self.w + 1]);
        let mean_p = (uw + un + unw + une) >> 2;
        let (mut ws, mut dvs, mut v2s) = (0i64, 0i64, 0i64);
        for dy in 0..=4usize {
            if dy > y { break; }
            let qy = y - dy; if qy == 0 { continue; }
            let x_hi = if dy == 0 { x.saturating_sub(1) } else { (x + 4).min(self.w - 2) };
            for qx in x.saturating_sub(4)..=x_hi {
                if qx == 0 || (dy == 0 && qx >= x) { continue; }
                let qi = qy * self.w + qx;
                let (qw, qn, qnw, qne) = (qi - 1, qi - self.w, qi - self.w - 1, qi - self.w + 1);
                let d2 = i64::from((uw - self.u_buf[qw]).abs()) + i64::from((un - self.u_buf[qn]).abs())
                    + i64::from((unw - self.u_buf[qnw]).abs()) + i64::from((une - self.u_buf[qne]).abs());
                let wt = self.elut[((d2 * 32) / 1024).min(255) as usize] as i64;
                if wt == 0 { continue; }
                let diff = i64::from(self.u_buf[qi] - ((self.u_buf[qw] + self.u_buf[qn] + self.u_buf[qnw] + self.u_buf[qne]) >> 2));
                ws += wt; dvs += wt * diff; v2s += wt * diff * diff;
            }
        }
        let x_nl = if ws >= 64 { u_inv(&self.u_lut, mean_p + ((dvs / (ws + 1)) as i32)) as f64 } else { med };
        let disp = if ws > 0 { v2s / ws } else { (S_SCALE * S_SCALE) as i64 };
        (x_nl, ((64 - disp.max(1).leading_zeros()) as usize / 2).min(15))
    }
    #[allow(clippy::type_complexity)]
    fn pred(&self, y: usize, x: usize) -> (i32, [f64; 10], f64, [f64; 3], usize, usize, usize, usize, usize, usize, bool) {
        let (w, n, nw) = (self.px(y, x, 0, -1) as f64, self.px(y, x, -1, 0) as f64, self.px(y, x, -1, -1) as f64);
        let ne = if x + 1 < self.w { self.px(y, x, -1, 1) as f64 } else { n };
        let ww = if x >= 2 { self.px(y, x, 0, -2) as f64 } else { w };
        let nn = if y >= 2 { self.px(y, x, -2, 0) as f64 } else { n };
        let wnw = if x >= 2 && y >= 1 { self.px(y, x, -1, -2) as f64 } else { nw };
        let nne = if x + 1 < self.w && y >= 2 { self.px(y, x, -2, 1) as f64 } else { ne };
        let nnw = if x >= 1 && y >= 2 { self.px(y, x, -2, -1) as f64 } else { nw };
        let nee = if x + 2 < self.w && y >= 1 { self.px(y, x, -1, 2) as f64 } else { ne };
        let taps = [w, n, nw, ne, ww, nn, wnw, nne, nnw, nee];
        let mean = taps.iter().sum::<f64>() * 0.1;
        let (gh, gv) = ((w - nw) as i32, (n - nw) as i32);
        let reg = match gh.abs() + gv.abs() { 0..=48 => 0, 49..=180 => 1, 181..=700 => 2, _ => 3 };
        let (mut q1, mut q2) = (q_grad(gh), q_grad(gv));
        let mut raw_b = q1 * 25 + q2 * 5 + 62;
        let flip = raw_b < 62;
        if flip { q1 = -q1; q2 = -q2; raw_b = q1 * 25 + q2 * 5 + 62; }
        let bi = raw_b.clamp(0, 124) as usize;
        let bc = if flip { -self.bias_acc[bi] } else { self.bias_acc[bi] };
        let mut p_nlms = mean;
        for i in 0..10 { p_nlms += self.nlms_w[reg][i] * (taps[i] - mean); }
        let p_med = med_p(w, n, nw);
        let (p_nl, aux) = self.nl_pgdl(y, x, p_med);
        let preds = [p_nlms, p_nl, p_med];
        let ew = self.ens_w[reg];
        let ph = (ew[0] * preds[0] + ew[1] * preds[1] + ew[2] * preds[2] + bc).clamp(0.0, self.max_val as f64).round() as i32;
        let (ew_e, en_e) = (self.er(y, x, 0, -1), self.er(y, x, -1, 0));
        let act = q_mag(gh.abs() + gv.abs() + ew_e.abs() + en_e.abs());
        let ebn = (q_mag(ew_e).min(7) << 3) | q_mag(en_e).min(7);
        let sgn = sgn_c(ew_e) + sgn_c(en_e) * 3;
        (ph, taps, mean, preds, reg, act, ebn, sgn, aux, bi, flip)
    }
    #[allow(clippy::too_many_arguments)]
    fn upd(&mut self, y: usize, x: usize, val: i32, ph: i32, taps: [f64; 10], mean: f64, preds: [f64; 3], reg: usize, bi: usize, flip: bool) {
        let idx = y * self.w + x;
        self.pix[idx] = val; self.u_buf[idx] = self.u_lut[val.clamp(0, self.max_val) as usize]; self.errs[idx] = val - ph;
        let vf = val as f64;
        let (mut norm, mut dt) = (128.0, [0.0f64; 10]);
        for i in 0..10 { let d = taps[i] - mean; dt[i] = d; norm += d * d; }
        let mu = 0.045 * (vf - preds[0]).clamp(-2048.0, 2048.0) / norm;
        for i in 0..10 { self.nlms_w[reg][i] = (self.nlms_w[reg][i] + mu * dt[i]).clamp(-2.5, 2.5); }
        let (mut inv, mut sum) = ([0.0f64; 3], 0.0);
        for k in 0..3 { inv[k] = self.ens_w[reg][k] * (-(vf - preds[k]).abs() * 0.0025).exp(); sum += inv[k]; }
        if sum > 1e-12 {
            for k in 0..3 { self.ens_w[reg][k] = (inv[k] / sum * 0.996 + 0.004 / 3.0).max(0.02); }
            let s2: f64 = self.ens_w[reg].iter().sum();
            for w in &mut self.ens_w[reg] { *w /= s2; }
        }
        let ew = self.ens_w[reg];
        let base_e = vf - (ew[0] * preds[0] + ew[1] * preds[1] + ew[2] * preds[2]);
        let se = if flip { -base_e } else { base_e }.clamp(-256.0, 256.0);
        self.bias_cnt[bi] = self.bias_cnt[bi].saturating_add(1).min(512);
        let alpha = (1.0 / (self.bias_cnt[bi] as f64 + 8.0)).max(0.008);
        self.bias_acc[bi] = (self.bias_acc[bi] + alpha * (se - self.bias_acc[bi])).clamp(-128.0, 128.0);
    }
    #[inline(always)]
    fn ctx12(bp: usize, act: usize, ebn: usize, sgn: usize, aux: usize, c0: usize, ph_hi: usize) -> ([usize; 12], usize, usize, usize, usize) {
        let (ew, en) = (ebn >> 3, ebn & 7);
        let c = [
            h3(bp, act, ebn, MASK3), h3(bp, ew, en, MASK3), h3(bp, sgn, act, MASK3), h3(bp, ph_hi, act, MASK3),
            h3(bp, c0, act, MASK3), h3(bp, c0, ebn, MASK3), h3(bp, c0, aux, MASK3), h3(bp, aux, act, MASK3),
            h3(bp, aux, ebn, MASK3), h3(bp, sgn, aux, MASK3), h3(bp, 0, c0, MASK3), (bp << 11) | (aux << 7) | (c0 & 127),
        ];
        (c, (bp << 6) | (act << 2) | (aux & 3), (bp << 5) | (sgn & 31), (bp << 10) | (aux << 6) | (c0 & 63), (bp << 10) | (act << 6) | (c0 & 63))
    }
}

/// Compresses a 2D 16-bit medical image at exact shifted bit-depth (`MRX3`).
pub fn compress_mrx3(data: &[u8], g: Pic16Geom) -> Result<Vec<u8>, String> {
    if g.is_3d { return Err("MRX3 expects 2D".into()); }
    let (h_tot, h_sl, npix, bd, mn, mx, shifted) = prep_shifted(data, g)?;
    let span = mx - mn;
    let res_bits = (bd + 1) as usize;
    let (a, s2) = estimate_poisson(&shifted, g.w, h_tot);
    let mut eng = Eng3::new(g.w, h_sl, npix, span as i32, a, s2);
    let mut rc = RcEnc::with_capacity(npix);
    for y in 0..h_sl {
        for x in 0..g.w {
            let actual = shifted[y * g.w + x] as i32;
            let (ph, taps, mean, preds, reg, act, ebn, sgn, aux, bi, fl) = eng.pred(y, x);
            let zzv = zz(actual - ph);
            let ph_hi = ((ph as usize) >> bd.saturating_sub(4)).min(15);
            let mut c0 = 1usize;
            for s in (0..res_bits).rev() {
                let bit = ((zzv >> s) & 1) != 0;
                let (ctxs, r0, r1, a0, a1) = Eng3::ctx12(res_bits - 1 - s, act, ebn, sgn, aux, c0, ph_hi);
                let p1 = eng.cm.predict(ctxs, r0, r1, a0, a1);
                rc.enc_bit_p((4096 - p1 as u32).clamp(1, 4095) as u16, bit);
                eng.cm.update(u32::from(bit));
                c0 = (c0 << 1) | usize::from(bit);
            }
            eng.upd(y, x, actual, ph, taps, mean, preds, reg, bi, fl);
        }
    }
    let body = rc.finish();
    let tail = &data[g.hdr + npix * 2..];
    let mut out = Vec::with_capacity(36 + g.hdr + body.len() + tail.len());
    write_hdr(&mut out, b"MRX3", data.len(), g, h_tot, h_sl, bd, mn, mx, a, s2)?;
    out.extend_from_slice(&data[..g.hdr]);
    out.extend_from_slice(&u32::try_from(body.len()).map_err(|_| "MRX3 body ovf")?.to_le_bytes());
    out.extend_from_slice(&body); out.extend_from_slice(tail);
    Ok(out)
}

/// Strictly bounded inverse of `compress_mrx3` (`MRX3`).
pub fn decompress_mrx3(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let (h, hdr, body, tail) = parse_hdr(blob, b"MRX3", max_out)?;
    if h.is_3d { return Err("MRX3 unexpected 3d".into()); }
    let span = h.mx - h.mn;
    let res_bits = (h.bit_depth + 1) as usize;
    let mut eng = Eng3::new(h.w, h.h_sl, h.w * h.h_tot, span as i32, h.alpha_q8, h.sig2_q4);
    let mut rc = RcDec::new(body);
    let mut out = Vec::with_capacity(h.orig_len);
    out.extend_from_slice(hdr);
    for y in 0..h.h_sl {
        for x in 0..h.w {
            let (ph, taps, mean, preds, reg, act, ebn, sgn, aux, bi, fl) = eng.pred(y, x);
            let ph_hi = ((ph as usize) >> h.bit_depth.saturating_sub(4)).min(15);
            let (mut c0, mut zzv) = (1usize, 0u32);
            for s in (0..res_bits).rev() {
                let (ctxs, r0, r1, a0, a1) = Eng3::ctx12(res_bits - 1 - s, act, ebn, sgn, aux, c0, ph_hi);
                let p1 = eng.cm.predict(ctxs, r0, r1, a0, a1);
                let bit = rc.dec_bit_p((4096 - p1 as u32).clamp(1, 4095) as u16);
                eng.cm.update(u32::from(bit));
                if bit { zzv |= 1 << s; }
                c0 = (c0 << 1) | usize::from(bit);
            }
            let actual = (ph + unzz(zzv)).clamp(0, span as i32);
            eng.upd(y, x, actual, ph, taps, mean, preds, reg, bi, fl);
            let v = (actual as u16) + h.mn;
            if h.be { out.extend_from_slice(&v.to_be_bytes()); } else { out.extend_from_slice(&v.to_le_bytes()); }
        }
    }
    if out.len().checked_add(tail.len()) != Some(h.orig_len) { return Err("MRX3 len mismatch".into()); }
    out.extend_from_slice(tail);
    Ok(out)
}

// --- MRX4 (3D 10-bit structured is_zero/sign/unary/mantissa + 24-tap NLMS + 256K CM12) ---
struct Eng4 {
    w: usize, h_sl: usize, max_val: i32, cm: Cm12,
    nlms_w: [[f64; NT4]; 4], ens_w: [[f64; 4]; 4],
    bias_acc: [f64; 125], bias_cnt: [u32; 125],
    pix: Vec<i32>, errs: Vec<i32>,
}

impl Eng4 {
    fn new(w: usize, h_sl: usize, npix: usize, max_val: i32) -> Self {
        let init_w: [f64; NT4] = [
            0.24, 0.22, -0.12, 0.06, 0.01, 0.01, 0.0, 0.0, 0.0, 0.0,
            0.62, -0.05, -0.05, 0.02, 0.0, 0.0, 0.0, 0.0, 0.0, 0.08, 0.0, 0.0, 0.0, 0.0,
        ];
        Self {
            w, h_sl, max_val, cm: Cm12::new(18, 2048, 1024, 32_768),
            nlms_w: [init_w; 4], ens_w: [[0.40, 0.15, 0.15, 0.30]; 4],
            bias_acc: [0.0; 125], bias_cnt: [0; 125], pix: vec![0; npix], errs: vec![0; npix],
        }
    }
    #[inline(always)] fn px(&self, z: usize, y: usize, x: usize, dz: isize, dy: isize, dx: isize) -> i32 {
        let (nz, ny, nx) = (z as isize + dz, y as isize + dy, x as isize + dx);
        if nz < 0 || ny < 0 || nx < 0 || ny >= self.h_sl as isize || nx >= self.w as isize { return 0; }
        self.pix[(nz as usize * self.h_sl + ny as usize) * self.w + nx as usize]
    }
    #[inline(always)] fn er(&self, z: usize, y: usize, x: usize, dz: isize, dy: isize, dx: isize) -> i32 {
        let (nz, ny, nx) = (z as isize + dz, y as isize + dy, x as isize + dx);
        if nz < 0 || ny < 0 || nx < 0 || ny >= self.h_sl as isize || nx >= self.w as isize { return 0; }
        self.errs[(nz as usize * self.h_sl + ny as usize) * self.w + nx as usize]
    }
    #[allow(clippy::type_complexity)]
    fn pred(&self, z: usize, y: usize, x: usize) -> (i32, [f64; NT4], usize, f64, [f64; 4], usize, usize, usize, usize, usize, usize, usize, bool) {
        let (w, n, nw) = (self.px(z, y, x, 0, 0, -1) as f64, self.px(z, y, x, 0, -1, 0) as f64, self.px(z, y, x, 0, -1, -1) as f64);
        let ne = if x + 1 < self.w { self.px(z, y, x, 0, -1, 1) as f64 } else { n };
        let ww = if x >= 2 { self.px(z, y, x, 0, 0, -2) as f64 } else { w };
        let nn = if y >= 2 { self.px(z, y, x, 0, -2, 0) as f64 } else { n };
        let wnw = if x >= 2 && y >= 1 { self.px(z, y, x, 0, -1, -2) as f64 } else { nw };
        let nne = if x + 1 < self.w && y >= 2 { self.px(z, y, x, 0, -2, 1) as f64 } else { ne };
        let nnw = if x >= 1 && y >= 2 { self.px(z, y, x, 0, -2, -1) as f64 } else { nw };
        let nee = if x + 2 < self.w && y >= 1 { self.px(z, y, x, 0, -1, 2) as f64 } else { ne };
        let (has_z, has_z2) = (z > 0, z >= 2);
        let (taps, used, zc, zw, zn, ze, zs) = if has_z {
            let (zc, zw, zn, znw) = (self.px(z, y, x, -1, 0, 0) as f64, self.px(z, y, x, -1, 0, -1) as f64, self.px(z, y, x, -1, -1, 0) as f64, self.px(z, y, x, -1, -1, -1) as f64);
            let zne = if x + 1 < self.w { self.px(z, y, x, -1, -1, 1) as f64 } else { n };
            let ze = if x + 1 < self.w { self.px(z, y, x, -1, 0, 1) as f64 } else { w };
            let zs = if y + 1 < self.h_sl { self.px(z, y, x, -1, 1, 0) as f64 } else { n };
            let zsw = if y + 1 < self.h_sl && x >= 1 { self.px(z, y, x, -1, 1, -1) as f64 } else { w };
            let zse = if y + 1 < self.h_sl && x + 1 < self.w { self.px(z, y, x, -1, 1, 1) as f64 } else { n };
            let z2c = if has_z2 { self.px(z, y, x, -2, 0, 0) as f64 } else { zc };
            let z2w = if has_z2 && x >= 1 { self.px(z, y, x, -2, 0, -1) as f64 } else { zw };
            let z2n = if has_z2 && y >= 1 { self.px(z, y, x, -2, -1, 0) as f64 } else { zn };
            let zww = if x >= 2 { self.px(z, y, x, -1, 0, -2) as f64 } else { zw };
            let znn = if y >= 2 { self.px(z, y, x, -1, -2, 0) as f64 } else { zn };
            ([w, n, nw, ne, ww, nn, wnw, nne, nnw, nee, zc, zw, zn, znw, zne, ze, zs, zsw, zse, z2c, z2w, z2n, zww, znn], NT4, zc, zw, zn, ze, zs)
        } else {
            ([w, n, nw, ne, ww, nn, wnw, nne, nnw, nee, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], 10, w, w, n, w, n)
        };
        let mean = taps[..used].iter().sum::<f64>() / used as f64;
        let (gh, gv, gz) = ((w - nw) as i32, (n - nw) as i32, if has_z { (zc - zw) as i32 } else { 0 });
        let reg = match gh.abs() + gv.abs() + gz.abs() { 0..=48 => 0, 49..=180 => 1, 181..=700 => 2, _ => 3 };
        let (mut q1, mut q2, mut q3) = (q_grad(gh), q_grad(gv), q_grad(gz));
        let mut raw_b = q1 * 25 + q2 * 5 + q3 + 62;
        let flip = raw_b < 62;
        if flip { q1 = -q1; q2 = -q2; q3 = -q3; raw_b = q1 * 25 + q2 * 5 + q3 + 62; }
        let bi = raw_b.clamp(0, 124) as usize;
        let bc = if flip { -self.bias_acc[bi] } else { self.bias_acc[bi] };
        let mut p_nlms = mean;
        for i in 0..used { p_nlms += self.nlms_w[reg][i] * (taps[i] - mean); }
        let (p_med, p_gap) = (med_p(w, n, nw), gap_p(w, n, nw, ne, ww, nn));
        let p_zp = if has_z { zc + 0.5 * ((w - zw) + (n - zn)) } else { p_med };
        let aux = usize::from(w == 0.0) + usize::from(n == 0.0) + usize::from(nw == 0.0)
            + usize::from(zc == 0.0) + usize::from(ze == 0.0) + usize::from(zs == 0.0);
        let preds = [p_nlms, p_gap, p_med, p_zp];
        let ew = self.ens_w[reg];
        let ph = (ew[0] * preds[0] + ew[1] * preds[1] + ew[2] * preds[2] + ew[3] * preds[3] + bc).clamp(0.0, self.max_val as f64).round() as i32;
        let (ew_e, en_e, ez_e) = (self.er(z, y, x, 0, 0, -1), self.er(z, y, x, 0, -1, 0), if has_z { self.er(z, y, x, -1, 0, 0) } else { 0 });
        let act = q_mag(gh.abs() + gv.abs() + ew_e.abs() + en_e.abs() + ez_e.abs());
        let ebn = (q_mag(ew_e).min(7) << 3) | q_mag(en_e).min(7);
        let ebz = q_mag(ez_e).min(7);
        let sgn = sgn_c(ew_e) + sgn_c(en_e) * 3 + sgn_c(ez_e) * 9 + sgn_c(gh) * 27 + sgn_c(gv) * 81;
        (ph, taps, used, mean, preds, reg, act, ebn, ebz, sgn, aux, bi, flip)
    }
    #[allow(clippy::too_many_arguments)]
    fn upd(&mut self, z: usize, y: usize, x: usize, val: i32, ph: i32, taps: [f64; NT4], used: usize, mean: f64, preds: [f64; 4], reg: usize, bi: usize, flip: bool) {
        let idx = (z * self.h_sl + y) * self.w + x;
        self.pix[idx] = val; self.errs[idx] = val - ph;
        let vf = val as f64;
        let (mut norm, mut dt) = (128.0, [0.0f64; NT4]);
        for i in 0..used { let d = taps[i] - mean; dt[i] = d; norm += d * d; }
        let mu = 0.045 * (vf - preds[0]).clamp(-2048.0, 2048.0) / norm;
        for i in 0..used { self.nlms_w[reg][i] = (self.nlms_w[reg][i] + mu * dt[i]).clamp(-2.5, 2.5); }
        let (mut inv, mut sum) = ([0.0f64; 4], 0.0);
        for k in 0..4 { inv[k] = self.ens_w[reg][k] * (-(vf - preds[k]).abs() * 0.0025).exp(); sum += inv[k]; }
        if sum > 1e-12 {
            for k in 0..4 { self.ens_w[reg][k] = (inv[k] / sum * 0.996 + 0.004 / 4.0).max(0.015); }
            let s2: f64 = self.ens_w[reg].iter().sum();
            for w in &mut self.ens_w[reg] { *w /= s2; }
        }
        let ew = self.ens_w[reg];
        let base_e = vf - (ew[0] * preds[0] + ew[1] * preds[1] + ew[2] * preds[2] + ew[3] * preds[3]);
        let se = if flip { -base_e } else { base_e }.clamp(-256.0, 256.0);
        self.bias_cnt[bi] = self.bias_cnt[bi].saturating_add(1).min(512);
        let alpha = (1.0 / (self.bias_cnt[bi] as f64 + 8.0)).max(0.008);
        self.bias_acc[bi] = (self.bias_acc[bi] + alpha * (se - self.bias_acc[bi])).clamp(-128.0, 128.0);
    }
    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn ctx12(tag: usize, act: usize, ebn: usize, ebz: usize, sgn: usize, aux: usize, c0: usize, ph_hi: usize) -> ([usize; 12], usize, usize, usize, usize) {
        let (ew, en) = (ebn >> 3, ebn & 7);
        let c = [
            h3(tag, act, ebn, MASK4), h3(tag, ew, en | (ebz << 3), MASK4), h3(tag, sgn, act, MASK4), h3(tag, ph_hi, act, MASK4),
            h3(tag, c0, act, MASK4), h3(tag, c0, ebn, MASK4), h3(tag, c0, aux, MASK4), h3(tag, aux, act, MASK4),
            h3(tag, aux, ebn, MASK4), h3(tag, sgn, aux, MASK4), h3(tag, ebz, c0, MASK4), h3(tag, sgn, ebn, MASK4),
        ];
        (c, ((tag & 31) << 6) | ((act & 15) << 2) | (aux & 3), ((tag & 31) << 5) | (sgn & 31), h3(tag, aux, c0, 32_767), h3(tag, act, sgn, 32_767))
    }
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn enc_bit(&mut self, rc: &mut RcEnc, tag: usize, c0: usize, act: usize, ebn: usize, ebz: usize, sgn: usize, aux: usize, ph_hi: usize, bit: bool) {
        let (ctxs, r0, r1, a0, a1) = Self::ctx12(tag, act, ebn, ebz, sgn, aux, c0, ph_hi);
        let p1 = self.cm.predict(ctxs, r0, r1, a0, a1);
        rc.enc_bit_p((4096 - p1 as u32).clamp(1, 4095) as u16, bit);
        self.cm.update(u32::from(bit));
    }
    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn dec_bit(&mut self, rc: &mut RcDec, tag: usize, c0: usize, act: usize, ebn: usize, ebz: usize, sgn: usize, aux: usize, ph_hi: usize) -> bool {
        let (ctxs, r0, r1, a0, a1) = Self::ctx12(tag, act, ebn, ebz, sgn, aux, c0, ph_hi);
        let p1 = self.cm.predict(ctxs, r0, r1, a0, a1);
        let bit = rc.dec_bit_p((4096 - p1 as u32).clamp(1, 4095) as u16);
        self.cm.update(u32::from(bit));
        bit
    }
}

/// Compresses a 3D 16-bit medical volume with structured is_zero/sign/unary/mantissa coding (`MRX4`).
pub fn compress_mrx4(data: &[u8], g: Pic16Geom) -> Result<Vec<u8>, String> {
    if !g.is_3d { return Err("MRX4 expects 3D".into()); }
    let (h_tot, h_sl, npix, bd, mn, mx, shifted) = prep_shifted(data, g)?;
    let (n_sl, span) = ((h_tot / h_sl).max(1), mx - mn);
    let mut eng = Eng4::new(g.w, h_sl, npix, span as i32);
    let mut rc = RcEnc::with_capacity(npix);
    for z in 0..n_sl {
        for y in 0..h_sl {
            for x in 0..g.w {
                let actual = shifted[(z * h_sl + y) * g.w + x] as i32;
                let (ph, taps, used, mean, preds, reg, act, ebn, ebz, sgn, aux, bi, fl) = eng.pred(z, y, x);
                let ph_hi = ((ph as usize) >> bd.saturating_sub(4)).min(15);
                let (max_pos, max_neg) = ((span as i32 - ph) as u32, ph as u32);
                if max_pos != 0 || max_neg != 0 {
                    let e = actual - ph;
                    let is_nz = e != 0;
                    eng.enc_bit(&mut rc, 0, 1, act, ebn, ebz, sgn, aux, ph_hi, is_nz);
                    if is_nz {
                        let neg = e < 0;
                        if max_neg != 0 && max_pos != 0 { eng.enc_bit(&mut rc, 1, 1, act, ebn, ebz, sgn, aux, ph_hi, neg); }
                        let max_m = (if neg { max_neg } else { max_pos }) - 1;
                        let max_k = if max_m == 0 { 0 } else { (32 - max_m.leading_zeros()) as usize };
                        let m = e.unsigned_abs() - 1;
                        let k = if m == 0 { 0 } else { (32 - m.leading_zeros()) as usize };
                        for step in 0..max_k {
                            let more = k > step;
                            eng.enc_bit(&mut rc, 2 + step, 1 + step, act, ebn, ebz, sgn, aux, ph_hi, more);
                            if !more { break; }
                        }
                        if k >= 2 {
                            let mut cur = 1u32 << (k - 1);
                            for j in (0..k - 1).rev() {
                                if (cur | (1u32 << j)) <= max_m {
                                    let bit = ((m >> j) & 1) != 0;
                                    eng.enc_bit(&mut rc, 18 + j, (k << 4) | (j & 15), act, ebn, ebz, sgn, aux, ph_hi, bit);
                                    if bit { cur |= 1u32 << j; }
                                }
                            }
                        }
                    }
                }
                eng.upd(z, y, x, actual, ph, taps, used, mean, preds, reg, bi, fl);
            }
        }
    }
    let body = rc.finish();
    let tail = &data[g.hdr + npix * 2..];
    let mut out = Vec::with_capacity(36 + g.hdr + body.len() + tail.len());
    write_hdr(&mut out, b"MRX4", data.len(), g, h_tot, h_sl, bd, mn, mx, 1, 1)?;
    out.extend_from_slice(&data[..g.hdr]);
    out.extend_from_slice(&u32::try_from(body.len()).map_err(|_| "MRX4 body ovf")?.to_le_bytes());
    out.extend_from_slice(&body); out.extend_from_slice(tail);
    Ok(out)
}

/// Strictly bounded inverse of `compress_mrx4` (`MRX4`).
pub fn decompress_mrx4(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let (h, hdr, body, tail) = parse_hdr(blob, b"MRX4", max_out)?;
    if !h.is_3d { return Err("MRX4 unexpected 2d".into()); }
    let (n_sl, span) = ((h.h_tot / h.h_sl).max(1), h.mx - h.mn);
    let mut eng = Eng4::new(h.w, h.h_sl, h.w * h.h_tot, span as i32);
    let mut rc = RcDec::new(body);
    let mut out = Vec::with_capacity(h.orig_len);
    out.extend_from_slice(hdr);
    for z in 0..n_sl {
        for y in 0..h.h_sl {
            for x in 0..h.w {
                let (ph, taps, used, mean, preds, reg, act, ebn, ebz, sgn, aux, bi, fl) = eng.pred(z, y, x);
                let ph_hi = ((ph as usize) >> h.bit_depth.saturating_sub(4)).min(15);
                let (max_pos, max_neg) = ((span as i32 - ph) as u32, ph as u32);
                let actual = if (max_pos == 0 && max_neg == 0) || !eng.dec_bit(&mut rc, 0, 1, act, ebn, ebz, sgn, aux, ph_hi) {
                    ph
                } else {
                    let neg = if max_neg == 0 { false } else if max_pos == 0 { true } else { eng.dec_bit(&mut rc, 1, 1, act, ebn, ebz, sgn, aux, ph_hi) };
                    let max_m = (if neg { max_neg } else { max_pos }) - 1;
                    let max_k = if max_m == 0 { 0 } else { (32 - max_m.leading_zeros()) as usize };
                    let mut k = 0usize;
                    for step in 0..max_k {
                        if eng.dec_bit(&mut rc, 2 + step, 1 + step, act, ebn, ebz, sgn, aux, ph_hi) { k += 1; } else { break; }
                    }
                    let m = if k == 0 { 0 } else if k == 1 { 1 } else {
                        let mut cur = 1u32 << (k - 1);
                        for j in (0..k - 1).rev() {
                            if (cur | (1u32 << j)) <= max_m && eng.dec_bit(&mut rc, 18 + j, (k << 4) | (j & 15), act, ebn, ebz, sgn, aux, ph_hi) {
                                cur |= 1u32 << j;
                            }
                        }
                        cur
                    };
                    if neg { ph - (m + 1) as i32 } else { ph + (m + 1) as i32 }
                };
                eng.upd(z, y, x, actual, ph, taps, used, mean, preds, reg, bi, fl);
                let v = (actual as u16) + h.mn;
                if h.be { out.extend_from_slice(&v.to_be_bytes()); } else { out.extend_from_slice(&v.to_le_bytes()); }
            }
        }
    }
    if out.len().checked_add(tail.len()) != Some(h.orig_len) { return Err("MRX4 len mismatch".into()); }
    out.extend_from_slice(tail);
    Ok(out)
}

