// Pure-integer deterministic PicCM16-3D codec (ALGO_PIC16_CM = 8, magic PC16).
// Detects DICOM 7FE0,0010, LE/BE endianness, row width, and 3D Z-slice periodicity.
use crate::ultra_cm_nn::{Apm, StateMap, Tables, build_tables};
use crate::ultra_rc::{RcDec, RcEnc};

const NT: usize = 12;
const CM_MASK: usize = 0xFFFF;

#[derive(Clone, Copy, Debug)]
pub struct Pic16Geom {
    pub hdr: usize,
    pub w: usize,
    pub h_slice: usize,
    pub be: bool,
    pub is_3d: bool,
}

#[inline(always)]
fn rd16(data: &[u8], off: usize, be: bool) -> i32 {
    let bs = [data[off], data[off + 1]];
    i32::from(if be { u16::from_be_bytes(bs) } else { u16::from_le_bytes(bs) })
}

/// Probes 16-bit 2D/3D medical/raster geometry using pure integer MAE checks.
pub fn probe_pic16_geom(data: &[u8]) -> Option<Pic16Geom> {
    if data.len() < 131_072 { return None; }
    let mut dicom_off = None;
    let scan_lim = data.len().min(65_536);
    for i in 0..scan_lim.saturating_sub(8) {
        if &data[i..i + 4] == b"\xE0\x7F\x10\x00" {
            let lf = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) as usize;
            if i + 8 + lf == data.len() || (lf > 100_000 && i + 8 < data.len()) {
                dicom_off = Some(i + 8);
                break;
            }
        }
    }
    let mid_base = dicom_off.unwrap_or(data.len() / 2);
    let mid = (mid_base + (data.len() - mid_base) / 2) & !1;
    let s_end = (mid + 32_768).min(data.len());
    let (mut mae_le, mut mae_be, mut cnt) = (0u64, 0u64, 0u64);
    let mut i = mid;
    while i + 3 < s_end {
        mae_le += (rd16(data, i, false) - rd16(data, i + 2, false)).unsigned_abs() as u64;
        mae_be += (rd16(data, i, true) - rd16(data, i + 2, true)).unsigned_abs() as u64;
        cnt += 1;
        i += 2;
    }
    let be = mae_be < mae_le;
    if mae_le.min(mae_be) > cnt.max(1) * 1800 && dicom_off.is_none() { return None; }

    let start_hdr = dicom_off.unwrap_or(0);
    let mut base = (start_hdr + (data.len() - start_hdr) / 2) & !1;
    if dicom_off.is_some() { base = start_hdr + (((base - start_hdr) / 2) * 2); }
    let mut best = (0usize, u64::MAX);
    let mut w = 128usize;
    while w <= 2560 {
        let rb = w * 2;
        if base + rb * 20 < data.len() {
            let (mut err, mut c) = (0u64, 0u64);
            let step = (w / 64).max(1);
            for r in 0..16usize {
                let off = base + r * rb;
                let mut x = 0usize;
                while x < w {
                    err += (rd16(data, off + x * 2, be) - rd16(data, off + x * 2 + rb, be)).unsigned_abs() as u64;
                    c += 1; x += step;
                }
            }
            let avg = (err * 16) / c.max(1);
            if avg < best.1 { best = (w, avg); }
        }
        w += 16;
    }
    if best.0 == 0 { return None; }
    let (lo, hi) = (best.0.saturating_sub(16).max(64), (best.0 + 16).min(2560));
    for wc in lo..=hi {
        let rb = wc * 2;
        if base + rb * 20 >= data.len() { continue; }
        let (mut err, mut c) = (0u64, 0u64);
        let step = (wc / 64).max(1);
        for r in 0..16usize {
            let off = base + r * rb;
            let mut x = 0usize;
            while x < wc {
                err += (rd16(data, off + x * 2, be) - rd16(data, off + x * 2 + rb, be)).unsigned_abs() as u64;
                c += 1; x += step;
            }
        }
        let avg = (err * 16) / c.max(1);
        if avg < best.1 { best = (wc, avg); }
    }
    let (w, row_mae16) = best;
    let rb = w * 2;
    let hdr = if let Some(d) = dicom_off {
        if d + rb <= data.len() { d } else { 0 }
    } else {
        let rem = data.len() % rb;
        if rem > 0 && rem <= 4096 && (rem & 1) == 0 && (data.len() - rem).is_multiple_of(rb) {
            let (a0, a1, b0) = (rd16(data, rem, be), rd16(data, rem + 2, be), rd16(data, rem + rb, be));
            if (a0 - a1).abs() < 400 && (a0 - b0).abs() < 400 { rem } else { 0 }
        } else { 0 }
    };
    let nrows = (data.len() - hdr) / rb;
    if nrows < 64 { return None; }
    let (mut best_hz, mut best_z_mae16) = (nrows, u64::MAX);
    for &hz in &[128usize, 192, 256, 257, 258, 320, 384, 512, 1024] {
        let sb = hz * rb;
        if sb.saturating_mul(4).saturating_add(hdr) > data.len() { continue; }
        let (mut err, mut c) = (0u64, 0u64);
        let lim = sb.min(131_072);
        let mut o = 0usize;
        while o + 2 <= lim {
            err += (rd16(data, hdr + sb + o, be) - rd16(data, hdr + sb * 2 + o, be)).unsigned_abs() as u64;
            c += 1; o += 14;
        }
        let avg = (err * 16) / c.max(1);
        if avg < best_z_mae16 { best_z_mae16 = avg; best_hz = hz; }
    }
    let is_3d = best_z_mae16 * 100 < row_mae16 * 85 && (nrows / best_hz) >= 4;
    if !is_3d && row_mae16 > 4000 * 16 { return None; }
    Some(Pic16Geom { hdr, w, h_slice: if is_3d { best_hz } else { nrows }, be, is_3d })
}

struct PicCtxMixer {
    tbl: Box<Tables>, maps: [Vec<u8>; 10], sm: [StateMap; 10],
    w0: Vec<[i32; 10]>, w1: Vec<[i32; 10]>, apm: [Apm; 2],
    idx: [usize; 10], st: [u8; 10], x: [i32; 10],
    r0: usize, r1: usize, p0: u16, p1: u16, ap_s: [(usize, u32); 2],
}

impl PicCtxMixer {
    fn new() -> Self {
        let tbl = build_tables();
        let sm: [StateMap; 10] = std::array::from_fn(|_| StateMap::new(&tbl));
        let maps: [Vec<u8>; 10] = std::array::from_fn(|_| vec![0u8; CM_MASK + 1]);
        let apm = [Apm::new(8192, &tbl.squash), Apm::new(8192, &tbl.squash)];
        Self {
            tbl, maps, sm, w0: vec![[410; 10]; 1024], w1: vec![[410; 10]; 512], apm,
            idx: [0; 10], st: [0; 10], x: [0; 10], r0: 0, r1: 0, p0: 2048, p1: 2048, ap_s: [(0, 0); 2],
        }
    }
    #[inline(always)]
    fn mix_row(w: &[i32; 10], x: &[i32; 10]) -> i32 {
        let mut s = 0i64;
        for i in 0..10 { s += (w[i] as i64) * (x[i] as i64); }
        (s >> 12).clamp(-2047, 2047) as i32
    }
    #[inline(always)]
    fn upd_row(w: &mut [i32; 10], x: &[i32; 10], pr: u16, bit: u32, sh: i32) {
        let err = ((bit as i32) << 12) - (pr as i32);
        for i in 0..10 { w[i] = (w[i] + ((err * x[i]) >> sh)).clamp(-32_768, 32_768); }
    }
    fn predict(&mut self, ctxs: [usize; 10], r0: usize, r1: usize, a0: usize, a1: usize) -> u16 {
        for k in 0..10 {
            let ix = ctxs[k] & CM_MASK; self.idx[k] = ix;
            let s = self.maps[k][ix]; self.st[k] = s;
            self.x[k] = self.tbl.stretch[self.sm[k].pred(s) as usize] as i32;
        }
        self.r0 = r0 & 1023; self.r1 = r1 & 511;
        let s0 = Self::mix_row(&self.w0[self.r0], &self.x);
        let s1 = Self::mix_row(&self.w1[self.r1], &self.x);
        self.p0 = self.tbl.squash[(s0 + 2048).clamp(0, 4095) as usize];
        self.p1 = self.tbl.squash[(s1 + 2048).clamp(0, 4095) as usize];
        let (q0, i0, w0) = self.apm[0].p_and_slot(a0, (s0 + s1) >> 1);
        self.ap_s[0] = (i0, w0);
        let pm = ((q0 as u32 + self.p0 as u32 + self.p1 as u32) / 3).clamp(1, 4095) as u16;
        let (q1, i1, w1) = self.apm[1].p_and_slot(a1, self.tbl.stretch[pm as usize] as i32);
        self.ap_s[1] = (i1, w1);
        ((q1 as u32 + (pm as u32) * 3) >> 2).clamp(1, 4095) as u16
    }
    fn update(&mut self, bit: u32) {
        let bi = bit as usize;
        for k in 0..10 {
            self.maps[k][self.idx[k]] = self.tbl.next_state[self.st[k] as usize][bi];
            self.sm[k].update(self.st[k], bit, &self.tbl);
        }
        Self::upd_row(&mut self.w0[self.r0], &self.x, self.p0, bit, 15);
        Self::upd_row(&mut self.w1[self.r1], &self.x, self.p1, bit, 16);
        self.apm[0].update(self.ap_s[0].0, self.ap_s[0].1, bit, 4);
        self.apm[1].update(self.ap_s[1].0, self.ap_s[1].1, bit, 5);
    }
}

#[inline(always)] fn med_p(w: i32, n: i32, nw: i32) -> i32 {
    if nw >= w.max(n) { w.min(n) } else if nw <= w.min(n) { w.max(n) } else { w + n - nw }
}
#[inline(always)] fn gap_p(w: i32, n: i32, nw: i32, ne: i32, ww: i32, nn: i32) -> i32 {
    let dh = (w - ww).abs() + (n - nw).abs() + (n - ne).abs();
    let dv = (w - nw).abs() + (n - nn).abs() + (ne - nw).abs();
    let d = dv - dh;
    if d > 80 { w } else if d < -80 { n } else {
        let mut p = ((w + n) * 2 + (ne - nw)) >> 2;
        if d > 32 { p = (p + w) >> 1; } else if d > 8 { p = (3 * p + w) >> 2; }
        else if d < -32 { p = (p + n) >> 1; } else if d < -8 { p = (3 * p + n) >> 2; }
        p
    }
}
#[inline(always)] fn q_mag(v: i32) -> usize { let a = v.unsigned_abs(); if a == 0 { 0 } else { (32 - a.leading_zeros()).min(15) as usize } }
#[inline(always)] fn q_grad(g: i32) -> i32 {
    if g <= -64 { -2 } else if g <= -12 { -1 } else if g < 12 { 0 } else if g < 64 { 1 } else { 2 }
}
#[inline(always)] fn sgn_c(v: i32) -> usize { if v < 0 { 1 } else if v > 0 { 2 } else { 0 } }

struct PicEngine {
    g: Pic16Geom, cm: PicCtxMixer,
    nlms_w: [[i32; NT]; 4], ema_err: [[u32; 3]; 4],
    bias_q8: [i32; 125], bias_cnt: [u32; 125],
    pix: Vec<i32>, errs: Vec<i32>,
}

impl PicEngine {
    fn new(g: Pic16Geom, total_px: usize) -> Self {
        let init_q12 = if g.is_3d {
            [983, 901, -573, 246, 0, 0, 0, 0, 2949, -246, -246, 82]
        } else {
            [2130, 2130, -1065, 573, 164, 164, 0, 0, 0, 0, 0, 0]
        };
        Self {
            g, cm: PicCtxMixer::new(), nlms_w: [init_q12; 4],
            ema_err: [[180, 280, 280]; 4], bias_q8: [0; 125], bias_cnt: [0; 125],
            pix: vec![0; total_px], errs: vec![0; total_px],
        }
    }
    #[inline(always)] fn px(&self, z: usize, y: usize, x: usize, dz: isize, dy: isize, dx: isize) -> i32 {
        let (nz, ny, nx) = (z as isize + dz, y as isize + dy, x as isize + dx);
        if nz < 0 || ny < 0 || nx < 0 || ny >= self.g.h_slice as isize || nx >= self.g.w as isize { return 0; }
        let idx = (nz as usize * self.g.h_slice + ny as usize) * self.g.w + nx as usize;
        if idx < self.pix.len() { self.pix[idx] } else { 0 }
    }
    #[inline(always)] fn er(&self, z: usize, y: usize, x: usize, dz: isize, dy: isize, dx: isize) -> i32 {
        let (nz, ny, nx) = (z as isize + dz, y as isize + dy, x as isize + dx);
        if nz < 0 || ny < 0 || nx < 0 || ny >= self.g.h_slice as isize || nx >= self.g.w as isize { return 0; }
        let idx = (nz as usize * self.g.h_slice + ny as usize) * self.g.w + nx as usize;
        if idx < self.errs.len() { self.errs[idx] } else { 0 }
    }

    #[inline(always)]
    fn blend_preds_signed(&self, reg: usize, p: [i32; 3]) -> i32 {
        let e = self.ema_err[reg];
        let i0 = 65_536i64 / e[0].max(4) as i64;
        let i1 = 65_536i64 / e[1].max(4) as i64;
        let i2 = 65_536i64 / e[2].max(4) as i64;
        let tot = (i0 + i1 + i2).max(1);
        ((i0 * p[0] as i64 + i1 * p[1] as i64 + i2 * p[2] as i64) / tot) as i32
    }
    #[allow(clippy::type_complexity)]
    fn predict_px(&self, z: usize, y: usize, x: usize) -> (i32, [i32; NT], i32, [i32; 3], usize, usize, usize, usize, usize, usize, bool) {
        let w = self.px(z, y, x, 0, 0, -1);
        let n = self.px(z, y, x, 0, -1, 0);
        let nw = self.px(z, y, x, 0, -1, -1);
        let ne = if x + 1 < self.g.w { self.px(z, y, x, 0, -1, 1) } else { n };
        let ww = if x >= 2 { self.px(z, y, x, 0, 0, -2) } else { w };
        let nn = if y >= 2 { self.px(z, y, x, 0, -2, 0) } else { n };
        let wnw = if x >= 2 && y >= 1 { self.px(z, y, x, 0, -1, -2) } else { nw };
        let nne = if x + 1 < self.g.w && y >= 2 { self.px(z, y, x, 0, -2, 1) } else { ne };
        let has_z = self.g.is_3d && z > 0;
        let (zc, zw, zn, znw) = if has_z {
            (self.px(z, y, x, -1, 0, 0), self.px(z, y, x, -1, 0, -1),
             self.px(z, y, x, -1, -1, 0), self.px(z, y, x, -1, -1, -1))
        } else { (w, w, n, nw) };
        let taps = [w, n, nw, ne, ww, nn, wnw, nne, zc, zw, zn, znw];
        let used = if has_z { 12i32 } else { 8i32 };
        let mut sum_t = 0i32;
        for &t in &taps[..used as usize] { sum_t += t; }
        let mean = sum_t / used;

        let (gh, gv, gz) = (w - nw, n - nw, if has_z { zc - zw } else { 0 });
        let g_mag = gh.abs() + gv.abs() + gz.abs();
        let reg = match g_mag { 0..=48 => 0, 49..=180 => 1, 181..=700 => 2, _ => 3 };

        let (mut q1, mut q2, mut q3) = (q_grad(gh), q_grad(gv), q_grad(gz));
        let mut raw_b = q1 * 25 + q2 * 5 + q3 + 62;
        let flip = raw_b < 62;
        if flip { q1 = -q1; q2 = -q2; q3 = -q3; raw_b = q1 * 25 + q2 * 5 + q3 + 62; }
        let b_idx = raw_b.clamp(0, 124) as usize;
        let bc = (if flip { -self.bias_q8[b_idx] } else { self.bias_q8[b_idx] }) >> 8;

        let mut acc = 0i64;
        for i in 0..used as usize { acc += (self.nlms_w[reg][i] as i64) * ((taps[i] - mean) as i64); }
        let p_nlms = mean + (acc >> 12) as i32;
        let preds = [p_nlms, med_p(w, n, nw), gap_p(w, n, nw, ne, ww, nn)];
        let p_hat = (self.blend_preds_signed(reg, preds) + bc).clamp(0, 65_535);

        let ew_e = self.er(z, y, x, 0, 0, -1);
        let en_e = self.er(z, y, x, 0, -1, 0);
        let ez_e = if has_z { self.er(z, y, x, -1, 0, 0) } else { 0 };
        let act = q_mag(gh.abs() + gv.abs() + ew_e.abs() + en_e.abs() + ez_e.abs());
        let ebn = (q_mag(ew_e).min(7) << 3) | q_mag(en_e).min(7);
        let ebz = q_mag(ez_e).min(7);
        let sgn_ctx = sgn_c(ew_e) + sgn_c(en_e) * 3 + sgn_c(ez_e) * 9;
        (p_hat, taps, mean, preds, reg, act, ebn, ebz, sgn_ctx, b_idx, flip)
    }

    #[allow(clippy::too_many_arguments)]
    fn update_predictors(&mut self, z: usize, y: usize, x: usize, val: i32, p_hat: i32,
                         taps: [i32; NT], mean: i32, preds: [i32; 3], reg: usize, b_idx: usize, flip: bool) {
        let idx = (z * self.g.h_slice + y) * self.g.w + x;
        self.pix[idx] = val;
        self.errs[idx] = val - p_hat;
        let used = if self.g.is_3d && z > 0 { 12 } else { 8 };
        let mut norm = 128i64;
        let mut dt = [0i64; NT];
        for i in 0..used { let d = (taps[i] - mean) as i64; dt[i] = d; norm += d * d; }
        let e_n = (val - preds[0]).clamp(-2048, 2048) as i64;
        for i in 0..used {
            let dw = (e_n * 184 * dt[i]) / norm.max(128);
            self.nlms_w[reg][i] = (self.nlms_w[reg][i] + dw as i32).clamp(-10_240, 10_240);
        }
        for k in 0..3 {
            let ae = (val - preds[k]).unsigned_abs().min(4096);
            self.ema_err[reg][k] = (self.ema_err[reg][k] * 31 + ae) >> 5;
        }
        let base_e = (val - self.blend_preds_signed(reg, preds)).clamp(-256, 256);
        let signed_e = if flip { -base_e } else { base_e };
        self.bias_cnt[b_idx] = self.bias_cnt[b_idx].saturating_add(1).min(512);
        let sh = if self.bias_cnt[b_idx] < 16 { 4 } else if self.bias_cnt[b_idx] < 64 { 5 } else { 6 };
        self.bias_q8[b_idx] = (self.bias_q8[b_idx] + (((signed_e << 8) - self.bias_q8[b_idx]) >> sh)).clamp(-32_768, 32_767);
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    fn ctx_pack(&self, stage: usize, act: usize, ebn: usize, ebz: usize, sgn: usize, ph_hi: usize, extra: usize) -> ([usize; 10], usize, usize, usize, usize) {
        let (ew, en) = (ebn >> 3, ebn & 7);
        let c = [
            (stage << 12) | (act << 8) | (ebn << 2) | (extra & 3),
            (stage << 12) | (ew << 9) | (en << 6) | (ebz << 3) | (extra & 7),
            (stage << 12) | (sgn << 7) | (act << 3) | (extra & 7),
            (stage << 12) | (ph_hi << 8) | (act << 4) | (extra & 15),
            (stage << 12) | (extra << 4) | act,
            (stage << 12) | (extra << 5) | (ew << 2) | en.min(3),
            (stage << 12) | (ebn << 6) | (extra & 63),
            (stage << 12) | (ebz << 9) | (act << 5) | (extra & 31),
            (stage << 12) | (sgn << 7) | (extra & 127),
            (stage << 12) | (extra & 0xFFF),
        ];
        (c, (stage << 7) | (act << 3) | (extra & 7), (stage << 6) | (ebz << 3) | (extra & 7),
         (stage << 9) | (act << 5) | (extra & 31), (stage << 9) | (ebn << 3) | (extra & 7))
    }

    #[allow(clippy::too_many_arguments)]
    fn code_res_enc(&mut self, rc: &mut RcEnc, r: i16, act: usize, ebn: usize, ebz: usize, sgn: usize, ph_hi: usize) {
        let (c, r0, r1, a0, a1) = self.ctx_pack(0, act, ebn, ebz, sgn, ph_hi, 0);
        let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
        rc.enc_bit_p(p0, r != 0); self.cm.update(u32::from(r != 0));
        if r == 0 { return; }
        let neg = r < 0;
        let (c, r0, r1, a0, a1) = self.ctx_pack(1, act, ebn, ebz, sgn, ph_hi, 0);
        let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
        rc.enc_bit_p(p0, neg); self.cm.update(u32::from(neg));
        let mag = (r as i32).unsigned_abs() - 1;
        let msb = if mag == 0 { 0usize } else { (32 - mag.leading_zeros()) as usize };
        for k in 0..msb.min(15) {
            let (c, r0, r1, a0, a1) = self.ctx_pack(2, act, ebn, ebz, sgn, ph_hi, (k << 1) | usize::from(neg));
            let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
            rc.enc_bit_p(p0, true); self.cm.update(1);
        }
        if msb < 15 {
            let (c, r0, r1, a0, a1) = self.ctx_pack(2, act, ebn, ebz, sgn, ph_hi, (msb << 1) | usize::from(neg));
            let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
            rc.enc_bit_p(p0, false); self.cm.update(0);
        }
        if msb >= 2 {
            let rem = msb - 1; let mut partial = 1usize;
            for bp in (0..rem).rev() {
                let bit = (mag >> bp) & 1;
                let stg = if rem - bp <= 4 { 3 } else { 4 };
                let (c, r0, r1, a0, a1) = self.ctx_pack(stg, act, ebn, ebz, sgn, ph_hi, (msb << 4) | (bp << 1) | (partial & 1));
                let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
                rc.enc_bit_p(p0, bit != 0); self.cm.update(bit);
                partial = (partial << 1) | (bit as usize);
            }
        }
    }

    fn code_res_dec(&mut self, rc: &mut RcDec<'_>, act: usize, ebn: usize, ebz: usize, sgn: usize, ph_hi: usize) -> i16 {
        let (c, r0, r1, a0, a1) = self.ctx_pack(0, act, ebn, ebz, sgn, ph_hi, 0);
        let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
        let nz = rc.dec_bit_p(p0); self.cm.update(u32::from(nz));
        if !nz { return 0; }
        let (c, r0, r1, a0, a1) = self.ctx_pack(1, act, ebn, ebz, sgn, ph_hi, 0);
        let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
        let neg = rc.dec_bit_p(p0); self.cm.update(u32::from(neg));
        let mut msb = 0usize;
        while msb < 15 {
            let (c, r0, r1, a0, a1) = self.ctx_pack(2, act, ebn, ebz, sgn, ph_hi, (msb << 1) | usize::from(neg));
            let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
            let one = rc.dec_bit_p(p0); self.cm.update(u32::from(one));
            if !one { break; }
            msb += 1;
        }
        let mag = if msb == 0 { 0u32 } else {
            let mut m = 1u32 << (msb - 1); let rem = msb - 1; let mut partial = 1usize;
            for bp in (0..rem).rev() {
                let stg = if rem - bp <= 4 { 3 } else { 4 };
                let (c, r0, r1, a0, a1) = self.ctx_pack(stg, act, ebn, ebz, sgn, ph_hi, (msb << 4) | (bp << 1) | (partial & 1));
                let p0 = (4096 - self.cm.predict(c, r0, r1, a0, a1) as u32).clamp(1, 4095) as u16;
                let bit = u32::from(rc.dec_bit_p(p0)); self.cm.update(bit);
                m |= bit << bp; partial = (partial << 1) | (bit as usize);
            }
            m
        };
        (if neg { -((mag + 1) as i32) } else { (mag + 1) as i32 }) as i16
    }
}

pub fn compress_pic16(data: &[u8], g: Pic16Geom) -> Result<Vec<u8>, String> {
    if g.w == 0 || g.h_slice == 0 || g.hdr >= data.len() { return Err("invalid pic16 geometry".into()); }
    let n_px = (data.len() - g.hdr) / 2;
    let slice_px = g.w.checked_mul(g.h_slice).ok_or("pic16 slice overflow")?;
    let nz = if g.is_3d { n_px / slice_px } else { 1 };
    if nz == 0 { return Err("pic16 empty volume".into()); }
    let used_px = if g.is_3d { nz.checked_mul(slice_px).ok_or("pic16 px overflow")? } else { n_px };
    let used_rows = if g.is_3d { g.h_slice } else { used_px / g.w };
    let total_rows = if g.is_3d { nz * g.h_slice } else { used_rows };
    let mut eng = PicEngine::new(Pic16Geom { h_slice: used_rows, ..g }, total_rows * g.w);
    let mut rc = RcEnc::with_capacity(data.len() / 2 + 64);
    let mut idx = 0usize;
    for r in 0..total_rows {
        let (z, y) = if g.is_3d { (r / g.h_slice, r % g.h_slice) } else { (0, r) };
        for x in 0..g.w {
            let raw = rd16(data, g.hdr + idx * 2, g.be) as u16;
            let (ph, taps, mean, preds, reg, act, ebn, ebz, sgn, bi, fl) = eng.predict_px(z, y, x);
            eng.code_res_enc(&mut rc, raw.wrapping_sub(ph as u16) as i16, act, ebn, ebz, sgn, (ph as usize) >> 12);
            eng.update_predictors(z, y, x, raw as i32, ph, taps, mean, preds, reg, bi, fl);
            idx += 1;
        }
    }
    let tail = &data[g.hdr + idx * 2..];
    let body_rc = rc.finish();
    let total_u32 = u32::try_from(data.len()).map_err(|_| "pic16 exceeds 4 GiB")?;
    let tail_u16 = u16::try_from(tail.len()).map_err(|_| "pic16 tail overflow")?;
    let mut out = Vec::with_capacity(28 + g.hdr + tail.len() + body_rc.len());
    out.extend_from_slice(b"PC16");
    out.extend_from_slice(&total_u32.to_le_bytes());
    out.extend_from_slice(&(g.hdr as u32).to_le_bytes());
    out.extend_from_slice(&(g.w as u32).to_le_bytes());
    out.extend_from_slice(&(used_rows as u32).to_le_bytes());
    out.extend_from_slice(&(nz as u32).to_le_bytes());
    out.push(u8::from(g.be)); out.push(u8::from(g.is_3d));
    out.extend_from_slice(&tail_u16.to_le_bytes());
    out.extend_from_slice(&data[..g.hdr]);
    out.extend_from_slice(tail);
    out.extend_from_slice(&body_rc);
    Ok(out)
}

pub fn decompress_pic16(blob: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 28 || &blob[..4] != b"PC16" { return Err("bad PC16 magic".into()); }
    let total = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    let hdr = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]) as usize;
    let w = u32::from_le_bytes([blob[12], blob[13], blob[14], blob[15]]) as usize;
    let used_rows = u32::from_le_bytes([blob[16], blob[17], blob[18], blob[19]]) as usize;
    let nz = u32::from_le_bytes([blob[20], blob[21], blob[22], blob[23]]) as usize;
    let (be, is_3d) = (blob[24] != 0, blob[25] != 0);
    let tail_len = u16::from_le_bytes([blob[26], blob[27]]) as usize;
    if total != expected_len || w == 0 || used_rows == 0 || nz == 0 { return Err("PC16 bad header".into()); }
    let hdr_end = 28usize.checked_add(hdr).ok_or("PC16 hdr overflow")?;
    let tail_end = hdr_end.checked_add(tail_len).ok_or("PC16 tail overflow")?;
    if tail_end > blob.len() { return Err("PC16 truncated".into()); }
    let total_rows = if is_3d { nz.checked_mul(used_rows).ok_or("PC16 rows overflow")? } else { used_rows };
    let used_px = total_rows.checked_mul(w).ok_or("PC16 px overflow")?;
    let expect_bytes = hdr.checked_add(used_px.checked_mul(2).ok_or("PC16 bytes overflow")?)
        .and_then(|v| v.checked_add(tail_len)).ok_or("PC16 total overflow")?;
    if expect_bytes != total { return Err("PC16 geometry mismatch".into()); }
    let mut eng = PicEngine::new(Pic16Geom { hdr, w, h_slice: used_rows, be, is_3d }, used_px);
    let mut rc = RcDec::new(&blob[tail_end..]);
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&blob[28..hdr_end]);
    for r in 0..total_rows {
        let (z, y) = if is_3d { (r / used_rows, r % used_rows) } else { (0, r) };
        for x in 0..w {
            let (ph, taps, mean, preds, reg, act, ebn, ebz, sgn, bi, fl) = eng.predict_px(z, y, x);
            let res = eng.code_res_dec(&mut rc, act, ebn, ebz, sgn, (ph as usize) >> 12);
            let raw = (ph as u16).wrapping_add(res as u16);
            eng.update_predictors(z, y, x, raw as i32, ph, taps, mean, preds, reg, bi, fl);
            if be { out.extend_from_slice(&raw.to_be_bytes()); } else { out.extend_from_slice(&raw.to_le_bytes()); }
        }
    }
    out.extend_from_slice(&blob[hdr_end..tail_end]);
    Ok(out)
}

