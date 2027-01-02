// Shared pure-integer CM12, Anscombe, and predictor primitives for MRX3/MRX4 codecs.
pub(crate) const S_SCALE: f64 = 256.0;

#[inline(always)]
pub(crate) fn rd16(d: &[u8], off: usize, be: bool) -> u16 {
    let b = [d[off], d[off + 1]];
    if be { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) }
}

pub(crate) struct Tables {
    pub(crate) stretch: [i16; 4096],
    pub(crate) squash: [u16; 4096],
    pub(crate) next_st: [[u8; 2]; 256],
    pub(crate) n0: [u8; 256],
    pub(crate) n1: [u8; 256],
    pub(crate) dt: [u16; 1024],
}

pub(crate) fn build_tables() -> Box<Tables> {
    let mut t = Box::new(Tables {
        stretch: [0; 4096], squash: [0; 4096], next_st: [[0; 2]; 256],
        n0: [0; 256], n1: [0; 256], dt: [0; 1024],
    });
    for (p, slot) in t.stretch.iter_mut().enumerate() {
        let pf = (p.clamp(1, 4095) as f64) / 4096.0;
        *slot = ((pf / (1.0 - pf)).ln() * 256.0).round().clamp(-2047.0, 2047.0) as i16;
    }
    for (x, slot) in t.squash.iter_mut().enumerate() {
        let xf = ((x as i32) - 2048) as f64 / 256.0;
        *slot = (4096.0 / (1.0 + (-xf).exp())).round().clamp(1.0, 4095.0) as u16;
    }
    for (i, slot) in t.dt.iter_mut().enumerate() { *slot = (16_384 / (i + i + 3)).max(12) as u16; }
    for s in 0..256usize {
        let (a, b) = ((s & 15) as u8, (s >> 4) as u8);
        t.n0[s] = a; t.n1[s] = b;
        let (mut a0, mut a1) = (a.saturating_add(1), b);
        if a1 > 2 { a1 = (a1 * 3 / 4).max(1); } else if a1 == 2 && a0 >= 6 { a1 = 1; }
        if a0 > 15 { a0 = 15; if a1 > 1 { a1 -= 1; } }
        t.next_st[s][0] = (a1 << 4) | a0;
        let (mut b0, mut b1) = (a, b.saturating_add(1));
        if b0 > 2 { b0 = (b0 * 3 / 4).max(1); } else if b0 == 2 && b1 >= 6 { b0 = 1; }
        if b1 > 15 { b1 = 15; if b0 > 1 { b0 -= 1; } }
        t.next_st[s][1] = (b1 << 4) | b0;
    }
    t
}

#[derive(Clone)]
pub(crate) struct StateMap { p: [u32; 256], c: [u16; 256] }

impl StateMap {
    pub(crate) fn new(t: &Tables) -> Self {
        let mut sm = Self { p: [1 << 19; 256], c: [0; 256] };
        for s in 0..256 {
            let (n0, n1) = (t.n0[s] as u64, t.n1[s] as u64);
            sm.p[s] = ((((n1 * 2 + 1) << 20) / ((n0 + n1) * 2 + 2)) as u32).clamp(1, (1 << 20) - 1);
            sm.c[s] = ((n0 + n1).min(4) as u16) * 2;
        }
        sm
    }
    #[inline(always)] pub(crate) fn pred(&self, s: u8) -> u16 { (self.p[s as usize] >> 8).clamp(1, 4095) as u16 }
    #[inline(always)]
    pub(crate) fn update(&mut self, s: u8, bit: u32, t: &Tables) {
        let i = s as usize; let cnt = self.c[i] as usize;
        if cnt < 1023 { self.c[i] = (cnt + 1) as u16; }
        let tgt = if bit != 0 { (1i32 << 20) - 1 } else { 0 };
        let cur = self.p[i] as i32;
        self.p[i] = (cur + ((((tgt - cur) >> 6) * (t.dt[cnt] as i32)) >> 8)).clamp(1, (1 << 20) - 1) as u32;
    }
}

pub(crate) struct Apm { t: Vec<u16>, n_ctx: usize }

impl Apm {
    pub(crate) fn new(n_ctx: usize, sq: &[u16; 4096]) -> Self {
        let mut t = vec![2048u16; n_ctx * 33];
        for c in 0..n_ctx {
            for k in 0..33usize {
                t[c * 33 + k] = sq[(((k as i32) - 16) * 128 + 2048).clamp(0, 4095) as usize];
            }
        }
        Self { t, n_ctx }
    }
    #[inline(always)]
    pub(crate) fn pred(&self, ctx: usize, st: i32) -> (u16, usize, u32) {
        let c = ctx % self.n_ctx;
        let cl = (st + 2048).clamp(0, 4095) as u32;
        let (k, w) = ((cl >> 7) as usize, cl & 127);
        let idx = c * 33 + k;
        let p = (((self.t[idx] as u32) * (128 - w) + (self.t[idx + 1] as u32) * w) >> 7).clamp(1, 4095) as u16;
        (p, idx, w)
    }
    #[inline(always)]
    pub(crate) fn update(&mut self, idx: usize, w: u32, bit: u32, rate: i32) {
        let tgt = if bit != 0 { 4095i32 } else { 0i32 };
        self.t[idx] = (self.t[idx] as i32 + (((tgt - self.t[idx] as i32) * (128 - w as i32)) >> (7 + rate))).clamp(1, 4095) as u16;
        self.t[idx + 1] = (self.t[idx + 1] as i32 + (((tgt - self.t[idx + 1] as i32) * (w as i32)) >> (7 + rate))).clamp(1, 4095) as u16;
    }
}

pub(crate) struct Cm12 {
    cm_mask: usize, w0_mask: usize, w1_mask: usize,
    tbl: Box<Tables>, maps: [Vec<u8>; 12], sm: [StateMap; 12],
    w0: Vec<[i32; 12]>, w1: Vec<[i32; 12]>, apm: [Apm; 2],
    idx: [usize; 12], st: [u8; 12], x: [i32; 12],
    r0: usize, r1: usize, p0: u16, p1: u16, ap_s: [(usize, u32); 2],
}

impl Cm12 {
    pub(crate) fn new(cm_bits: u32, w0_rows: usize, w1_rows: usize, apm_ctx: usize) -> Self {
        let cm_sz = 1usize << cm_bits;
        let tbl = build_tables();
        let sm: [StateMap; 12] = std::array::from_fn(|_| StateMap::new(&tbl));
        let maps: [Vec<u8>; 12] = std::array::from_fn(|_| vec![0u8; cm_sz]);
        let apm = [Apm::new(apm_ctx, &tbl.squash), Apm::new(apm_ctx, &tbl.squash)];
        Self {
            cm_mask: cm_sz - 1, w0_mask: w0_rows - 1, w1_mask: w1_rows - 1,
            tbl, maps, sm, w0: vec![[340; 12]; w0_rows], w1: vec![[340; 12]; w1_rows], apm,
            idx: [0; 12], st: [0; 12], x: [0; 12], r0: 0, r1: 0, p0: 2048, p1: 2048, ap_s: [(0, 0); 2],
        }
    }
    #[inline(always)] fn mix_row(w: &[i32; 12], x: &[i32; 12]) -> i32 {
        let mut s = 0i64; for i in 0..12 { s += (w[i] as i64) * (x[i] as i64); }
        (s >> 12).clamp(-2047, 2047) as i32
    }
    #[inline(always)] fn upd_row(w: &mut [i32; 12], x: &[i32; 12], pr: u16, bit: u32, sh: i32) {
        let err = ((bit as i32) << 12) - (pr as i32);
        for i in 0..12 { w[i] = (w[i] + ((err * x[i]) >> sh)).clamp(-32_768, 32_768); }
    }
    pub(crate) fn predict(&mut self, ctxs: [usize; 12], r0: usize, r1: usize, a0: usize, a1: usize) -> u16 {
        for k in 0..12 {
            let ix = ctxs[k] & self.cm_mask; self.idx[k] = ix;
            let s = self.maps[k][ix]; self.st[k] = s;
            self.x[k] = self.tbl.stretch[self.sm[k].pred(s) as usize] as i32;
        }
        self.r0 = r0 & self.w0_mask; self.r1 = r1 & self.w1_mask;
        let s0 = Self::mix_row(&self.w0[self.r0], &self.x);
        let s1 = Self::mix_row(&self.w1[self.r1], &self.x);
        self.p0 = self.tbl.squash[(s0 + 2048).clamp(0, 4095) as usize];
        self.p1 = self.tbl.squash[(s1 + 2048).clamp(0, 4095) as usize];
        let sm = (s0 + s1) >> 1;
        let (q0, i0, w0) = self.apm[0].pred(a0, sm); self.ap_s[0] = (i0, w0);
        let pm = ((q0 as u32 + self.p0 as u32 + self.p1 as u32) / 3).clamp(1, 4095) as u16;
        let (q1, i1, w1) = self.apm[1].pred(a1, self.tbl.stretch[pm as usize] as i32); self.ap_s[1] = (i1, w1);
        ((q1 as u32 + (pm as u32) * 3) >> 2).clamp(1, 4095) as u16
    }
    pub(crate) fn update(&mut self, bit: u32) {
        let bi = bit as usize;
        for k in 0..12 {
            self.maps[k][self.idx[k]] = self.tbl.next_st[self.st[k] as usize][bi];
            self.sm[k].update(self.st[k], bit, &self.tbl);
        }
        Self::upd_row(&mut self.w0[self.r0], &self.x, self.p0, bit, 15);
        Self::upd_row(&mut self.w1[self.r1], &self.x, self.p1, bit, 16);
        self.apm[0].update(self.ap_s[0].0, self.ap_s[0].1, bit, 4);
        self.apm[1].update(self.ap_s[1].0, self.ap_s[1].1, bit, 5);
    }
}

#[inline(always)]
pub(crate) fn h3(a: usize, b: usize, c: usize, mask: usize) -> usize {
    let mut x = (a as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (b as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ (c as u64).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 29; (x as usize) & mask
}

#[inline(always)]
pub(crate) fn med_p(w: f64, n: f64, nw: f64) -> f64 {
    if nw >= w.max(n) { w.min(n) } else if nw <= w.min(n) { w.max(n) } else { w + n - nw }
}

#[inline(always)]
pub(crate) fn gap_p(w: f64, n: f64, nw: f64, ne: f64, ww: f64, nn: f64) -> f64 {
    let dh = (w - ww).abs() + (n - nw).abs() + (n - ne).abs();
    let dv = (w - nw).abs() + (n - nn).abs() + (ne - nw).abs();
    let d = dv - dh;
    if d > 80.0 { w } else if d < -80.0 { n } else {
        let mut p = (w + n) * 0.5 + (ne - nw) * 0.25;
        if d > 32.0 { p = (p + w) * 0.5; } else if d > 8.0 { p = (3.0 * p + w) * 0.25; }
        else if d < -32.0 { p = (p + n) * 0.5; } else if d < -8.0 { p = (3.0 * p + n) * 0.25; }
        p
    }
}

#[inline(always)] pub(crate) fn q_mag(v: i32) -> usize {
    let a = v.unsigned_abs(); if a == 0 { 0 } else { (32 - a.leading_zeros()).min(15) as usize }
}
#[inline(always)] pub(crate) fn q_grad(g: i32) -> i32 {
    if g <= -64 { -2 } else if g <= -12 { -1 } else if g < 12 { 0 } else if g < 64 { 1 } else { 2 }
}
#[inline(always)] pub(crate) fn sgn_c(v: i32) -> usize { if v < 0 { 1 } else if v > 0 { 2 } else { 0 } }

pub(crate) fn estimate_poisson(pix: &[u16], w: usize, h: usize) -> (u32, u32) {
    let mut bins: Vec<Vec<u32>> = vec![Vec::new(); 16];
    let (sy, sx) = ((h / 64).max(1), (w / 64).max(1));
    let max_v = pix.iter().copied().max().unwrap_or(1).max(1) as usize;
    for y in (1..h).step_by(sy) {
        for x in (1..w).step_by(sx) {
            let i = y * w + x;
            let dxy = (i32::from(pix[i]) - i32::from(pix[i - 1]) - i32::from(pix[i - w]) + i32::from(pix[i - w - 1])).unsigned_abs();
            bins[(pix[i] as usize * 15) / max_v].push(dxy);
        }
    }
    let mut pts = Vec::new();
    for (b, v) in bins.iter_mut().enumerate() {
        if v.len() < 40 { continue; }
        v.sort_unstable();
        let s = (v[v.len() / 2] as f64) / 1.349;
        let var = s * s;
        if var.is_finite() && var < 1e7 { pts.push(((b as f64 + 0.5) * (max_v as f64 / 16.0), var)); }
    }
    let (mut a, mut s2) = (0.25f64, 16.0f64);
    if pts.len() >= 2 {
        let n = pts.len() as f64;
        let sx_: f64 = pts.iter().map(|p| p.0).sum();
        let sy_: f64 = pts.iter().map(|p| p.1).sum();
        let sxx: f64 = pts.iter().map(|p| p.0 * p.0).sum();
        let sxy: f64 = pts.iter().map(|p| p.0 * p.1).sum();
        let den = n * sxx - sx_ * sx_;
        if den.abs() > 1e-6 { a = ((n * sxy - sx_ * sy_) / den).clamp(0.01, 64.0); s2 = ((sy_ - a * sx_) / n).clamp(1.0, 4096.0); }
    }
    ((a * 256.0).round().clamp(1.0, 65535.0) as u32, (s2 * 16.0).round().clamp(1.0, 65535.0) as u32)
}

pub(crate) fn build_anscombe(alpha_q8: u32, sig2_q4: u32, max_range: usize) -> (Vec<i32>, [u32; 256]) {
    let (a, s2) = (alpha_q8 as f64 / 256.0, sig2_q4 as f64 / 16.0);
    let mut u = vec![0i32; max_range + 1];
    for (x, slot) in u.iter_mut().enumerate() {
        *slot = (S_SCALE * (2.0 / a) * (a * (x as f64) + 0.375 * a * a + s2).sqrt()).round().clamp(0.0, 1e9) as i32;
    }
    let mut elut = [0u32; 256];
    for (i, slot) in elut.iter_mut().enumerate() {
        let x = (i as f64) / 32.0;
        *slot = (4096.0 * (-0.5 * x * x).exp()).round() as u32;
    }
    (u, elut)
}

#[inline(always)]
pub(crate) fn u_inv(u_lut: &[i32], v: i32) -> i32 {
    if v <= u_lut[0] { return 0; }
    let last = u_lut.len() - 1;
    if v >= u_lut[last] { return last as i32; }
    let idx = u_lut.partition_point(|&val| val < v).min(last);
    if idx > 0 && (u_lut[idx - 1] - v).abs() <= (u_lut[idx] - v).abs() { (idx - 1) as i32 } else { idx as i32 }
}

