// Pure-integer deterministic primitives for Tipiti-CM4-Neural (zero external crates, zero float hot path).
pub(crate) const NN_BITS: usize = 17; // 131,072 slots * 24 i16 = 6 MiB/thread
pub(crate) const NN_MASK: usize = (1 << NN_BITS) - 1;
pub(crate) const NN_D: usize = 24;
pub(crate) const NN_CTX: usize = 8;

const EXP2_NEG_FRAC_Q16: [u32; 16] = [
    65_536, 62_757, 60_097, 57_549, 55_109, 52_773, 50_535, 48_393,
    46_341, 44_376, 42_495, 40_693, 38_968, 37_316, 35_734, 34_219,
];
const WT_Q8: [i32; NN_CTX] = [141, 192, 243, 282, 294, 269, 141, 230];

#[inline(always)]
pub(crate) fn hash64(a: u64, b: u64) -> u64 {
    let mut x = a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 29;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[inline(always)]
pub(crate) fn byte_class(b: u8) -> usize {
    match b {
        0 => 0, b'a'..=b'z' => 1, b'A'..=b'Z' => 2, b'0'..=b'9' => 3,
        b' ' | b'\t' => 4, b'\n' | b'\r' => 5,
        b'<' | b'>' | b'/' | b'=' | b'"' | b'\'' => 6,
        0x80..=0xFF => 7, _ => 0,
    }
}

/// 16-byte checksum-tagged 4-way associative bucket: [(tag:u16, state:u8, age:u8); 4]
#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Bh4Bucket {
    tags: [u16; 4],
    states: [u8; 4],
    ages: [u8; 4],
}

pub(crate) struct Bh4Table {
    buckets: Vec<Bh4Bucket>,
    mask: usize,
}

impl Bh4Table {
    pub(crate) fn new(bits: u32) -> Self {
        let sz = 1usize << bits;
        Self { buckets: vec![Bh4Bucket::default(); sz], mask: sz - 1 }
    }
    #[inline(always)]
    pub(crate) fn lookup(&mut self, h: u64) -> (usize, usize, u8) {
        let bidx = (h as usize) & self.mask;
        let tag = ((h >> 48) as u16) | 1;
        let b = &mut self.buckets[bidx];
        for s in 0..4 {
            if b.tags[s] == tag {
                b.ages[s] = b.ages[s].saturating_add(1);
                return (bidx, s, b.states[s]);
            }
            if b.tags[s] == 0 {
                b.tags[s] = tag; b.states[s] = 0; b.ages[s] = 1;
                return (bidx, s, 0);
            }
        }
        let (mut ev, mut min_a) = (0usize, b.ages[0]);
        for (s, &age) in b.ages.iter().enumerate().skip(1) {
            if age < min_a { min_a = age; ev = s; }
        }
        b.tags[ev] = tag; b.states[ev] = 0; b.ages[ev] = 1;
        (bidx, ev, 0)
    }
    #[inline(always)]
    pub(crate) fn set_slot(&mut self, bidx: usize, slot: usize, st: u8) {
        self.buckets[bidx].states[slot] = st;
    }
}

pub(crate) struct Tables {
    pub(crate) stretch: [i16; 4096],
    pub(crate) squash: [u16; 4096],
    pub(crate) next_state: [[u8; 2]; 256],
    pub(crate) n0_of: [u8; 256],
    pub(crate) n1_of: [u8; 256],
    pub(crate) dt: [u16; 1024],
}

pub(crate) fn build_tables() -> Box<Tables> {
    let mut t = Box::new(Tables {
        stretch: [0i16; 4096], squash: [0u16; 4096],
        next_state: [[0u8; 2]; 256], n0_of: [0u8; 256], n1_of: [0u8; 256], dt: [0u16; 1024],
    });
    // One-time LUT initialization; hot loop is 100% integer math.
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
        let (n0, n1) = ((s & 15) as u8, (s >> 4) as u8);
        t.n0_of[s] = n0; t.n1_of[s] = n1;
        let (mut a0, mut a1) = (n0.saturating_add(1), n1);
        if a1 > 2 { a1 = (a1 * 3 / 4).max(1); } else if a1 == 2 && a0 >= 6 { a1 = 1; }
        if a0 > 15 { a0 = 15; if a1 > 1 { a1 -= 1; } }
        t.next_state[s][0] = (a1 << 4) | a0;
        let (mut b0, mut b1) = (n0, n1.saturating_add(1));
        if b0 > 2 { b0 = (b0 * 3 / 4).max(1); } else if b0 == 2 && b1 >= 6 { b0 = 1; }
        if b1 > 15 { b1 = 15; if b0 > 1 { b0 -= 1; } }
        t.next_state[s][1] = (b1 << 4) | b0;
    }
    t
}

#[derive(Clone)]
pub(crate) struct StateMap { p: [u32; 256], c: [u16; 256] }
impl StateMap {
    pub(crate) fn new(t: &Tables) -> Self {
        let mut sm = Self { p: [1 << 19; 256], c: [0u16; 256] };
        for s in 0..256usize {
            let (n0, n1) = (t.n0_of[s] as u64, t.n1_of[s] as u64);
            sm.p[s] = ((((n1 * 2 + 1) << 20) / ((n0 + n1) * 2 + 2)) as u32).clamp(1, (1 << 20) - 1);
            sm.c[s] = ((n0 + n1).min(4) as u16) * 2;
        }
        sm
    }
    #[inline(always)] pub(crate) fn pred(&self, s: u8) -> u16 { (self.p[s as usize] >> 8).clamp(1, 4095) as u16 }
    #[inline(always)]
    pub(crate) fn update(&mut self, s: u8, bit: u32, t: &Tables) {
        let i = s as usize;
        let cnt = self.c[i] as usize;
        if cnt < 1023 { self.c[i] = (cnt + 1) as u16; }
        let tgt = if bit != 0 { (1i32 << 20) - 1 } else { 0 };
        let cur = self.p[i] as i32;
        self.p[i] = (cur + ((((tgt - cur) >> 6) * (t.dt[cnt] as i32)) >> 8)).clamp(1, (1 << 20) - 1) as u32;
    }
}

pub(crate) struct Apm { t: Vec<u16>, n_ctx: usize }
impl Apm {
    pub(crate) fn new(n_ctx: usize, squash_tbl: &[u16; 4096]) -> Self {
        let mut t = vec![2048u16; n_ctx * 33];
        for c in 0..n_ctx {
            for k in 0..33usize {
                t[c * 33 + k] = squash_tbl[(((k as i32) - 16) * 128 + 2048).clamp(0, 4095) as usize];
            }
        }
        Self { t, n_ctx }
    }
    #[inline(always)]
    pub(crate) fn p_and_slot(&self, ctx: usize, st: i32) -> (u16, usize, u32) {
        let c = ctx % self.n_ctx;
        let cl = (st + 2048).clamp(0, 4095) as u32;
        let k = (cl >> 7) as usize;
        let w = cl & 127;
        let idx = c * 33 + k;
        let p = (((self.t[idx] as u32) * (128 - w) + (self.t[idx + 1] as u32) * w) >> 7).clamp(1, 4095) as u16;
        (p, idx, w)
    }
    #[inline(always)]
    pub(crate) fn update(&mut self, idx: usize, w: u32, bit: u32, rate: i32) {
        let tgt = if bit != 0 { 4095i32 } else { 0i32 };
        let g0 = ((tgt - self.t[idx] as i32) * (128 - w as i32)) >> (7 + rate);
        self.t[idx] = (self.t[idx] as i32 + g0).clamp(1, 4095) as u16;
        let g1 = ((tgt - self.t[idx + 1] as i32) * (w as i32)) >> (7 + rate);
        self.t[idx + 1] = (self.t[idx + 1] as i32 + g1).clamp(1, 4095) as u16;
    }
}

pub(crate) struct MixerBank { w: Vec<i32>, rows: usize, dim: usize }
impl MixerBank {
    pub(crate) fn new(rows: usize, init: &[i32]) -> Self {
        let dim = init.len();
        let mut w = vec![0i32; rows * dim];
        for r in 0..rows { w[r * dim..(r + 1) * dim].copy_from_slice(init); }
        Self { w, rows, dim }
    }
    #[inline(always)]
    pub(crate) fn mix(&self, row: usize, x: &[i32]) -> i32 {
        let base = (row % self.rows) * self.dim;
        let mut sum = 0i64;
        for i in 0..self.dim { sum += (self.w[base + i] as i64) * (x[i] as i64); }
        (sum >> 12).clamp(-2047, 2047) as i32
    }
    #[inline(always)]
    pub(crate) fn update(&mut self, row: usize, x: &[i32], pr: u16, bit: u32, lr_shift: i32) {
        let err = ((bit as i32) << 12) - (pr as i32);
        let base = (row % self.rows) * self.dim;
        for i in 0..self.dim {
            let nw = self.w[base + i] + ((err * x[i]) >> lr_shift);
            self.w[base + i] = nw.clamp(-65_536, 65_536);
        }
    }
}

#[inline(always)]
fn tanh_q12(x: i32) -> i16 {
    if x >= 12_288 { return 4095; }
    if x <= -12_288 { return -4095; }
    let x64 = x as i64;
    let x2 = (x64 * x64) >> 12;
    let c27 = 27i64 * 4096;
    let num = x64 * (c27 + x2);
    let den = (c27 + 9 * x2).max(1);
    (num / den).clamp(-4095, 4095) as i16
}

#[inline(always)]
fn exp_neg_q16(diff_q12: u32) -> u32 {
    let d = diff_q12.min(65_536) as u64;
    let t_q12 = (d * 5909) >> 12;
    let k = (t_q12 >> 12) as u32;
    let f = ((t_q12 >> 8) & 15) as usize;
    EXP2_NEG_FRAC_Q16[f] >> k.min(16)
}

/// 100% deterministic integer Q12 online Hashed-Context Neural LM (0 MB external weights).
pub(crate) struct OnlineHashLmQ12 {
    emb: Vec<i16>,      // (1<<17) * 24 in Q12 (~6 MiB/thread)
    w_out: Vec<i16>,    // 256 * 24 in Q12
    b_out: [i32; 256],  // Q12
    h: [i16; NN_D],
    probs_q12: [u16; 256],
    cdf: [u64; 257],
    ids: [usize; NN_CTX],
}

impl OnlineHashLmQ12 {
    pub(crate) fn new() -> Self {
        let mut z = 0x434D_345F_4E4E_3031u64;
        let mut next = || -> i16 {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^= x >> 31;
            ((x >> 56) as i16) - 128 // [-128..127] ~ [-0.031..+0.031] in Q12
        };
        let mut emb = vec![0i16; (1 << NN_BITS) * NN_D];
        for v in &mut emb { *v = next() >> 1; }
        let mut w_out = vec![0i16; 256 * NN_D];
        for v in &mut w_out { *v = next(); }
        Self {
            emb, w_out, b_out: [0; 256], h: [0; NN_D],
            probs_q12: [16; 256], cdf: [0; 257], ids: [0; NN_CTX],
        }
    }

    pub(crate) fn predict_byte(&mut self, c14: u64, c58: u64, c1: u64, c3: u64, wh: u64) {
        self.ids = [
            hash64(c1, 1) as usize & NN_MASK,
            hash64(c14 & 0xFFFF, 2) as usize & NN_MASK,
            hash64(c14 & 0xFF_FFFF, 3) as usize & NN_MASK,
            hash64(c14, 4) as usize & NN_MASK,
            hash64(c14 ^ ((c58 & 0xFFFF) << 32), 6) as usize & NN_MASK,
            hash64(c14 ^ (c58 << 32), 8) as usize & NN_MASK,
            hash64(c1 | (c3 << 8), 7) as usize & NN_MASK,
            hash64(wh, 9) as usize & NN_MASK,
        ];
        let mut acc_h = [0i32; NN_D];
        for k in 0..NN_CTX {
            let off = self.ids[k] * NN_D;
            let wt = WT_Q8[k];
            let sl = &self.emb[off..off + NN_D];
            for d in 0..NN_D { acc_h[d] += (wt * (sl[d] as i32)) >> 8; }
        }
        for d in 0..NN_D { self.h[d] = tanh_q12(acc_h[d]); }

        let mut logits = [0i32; 256];
        let mut max_l = i32::MIN;
        for c in 0..256 {
            let row = &self.w_out[c * NN_D..(c + 1) * NN_D];
            let mut acc = self.b_out[c];
            for d in 0..NN_D { acc += ((row[d] as i32) * (self.h[d] as i32)) >> 12; }
            logits[c] = acc;
            if acc > max_l { max_l = acc; }
        }
        let mut e = [1u32; 256];
        let mut sum = 0u64;
        for c in 0..256 {
            let diff = max_l.saturating_sub(logits[c]).max(0) as u32;
            let v = exp_neg_q16(diff).max(1);
            e[c] = v;
            sum += v as u64;
        }
        let mut acc = 0u64;
        self.cdf[0] = 0;
        let denom = sum.max(1);
        for c in 0..256 {
            let v = e[c] as u64;
            self.probs_q12[c] = ((v << 12) / denom).min(4096) as u16;
            acc += v;
            self.cdf[c + 1] = acc;
        }
    }

    #[inline(always)]
    pub(crate) fn bit_p1(&self, lo: usize, hi: usize) -> u16 {
        let mid = (lo + hi) >> 1;
        let tot = self.cdf[hi].saturating_sub(self.cdf[lo]).max(1);
        let right = self.cdf[hi].saturating_sub(self.cdf[mid]);
        ((right << 12) / tot).clamp(1, 4095) as u16
    }

    pub(crate) fn update_byte(&mut self, target: u8) {
        let tgt = target as usize;
        let mut dh = [0i32; NN_D];
        for c in 0..256 {
            let g = (self.probs_q12[c] as i32) - if c == tgt { 4096 } else { 0 };
            if g.abs() < 8 { continue; }
            self.b_out[c] = (self.b_out[c] - (g >> 4)).clamp(-40_960, 40_960);
            let row = &mut self.w_out[c * NN_D..(c + 1) * NN_D];
            for d in 0..NN_D {
                let ow = row[d] as i32;
                dh[d] += (g * ow) >> 12;
                let dw = ((g as i64) * (self.h[d] as i64)) >> 16;
                row[d] = (ow - dw as i32).clamp(-16_384, 16_384) as i16;
            }
        }
        for d in 0..NN_D {
            let hd = self.h[d] as i32;
            let deriv = 4096 - ((hd * hd) >> 12);
            dh[d] = ((dh[d] as i64 * deriv as i64) >> 12) as i32;
        }
        for k in 0..NN_CTX {
            let off = self.ids[k] * NN_D;
            let wt = WT_Q8[k] as i64;
            let sl = &mut self.emb[off..off + NN_D];
            for d in 0..NN_D {
                let de = ((dh[d] as i64) * wt) >> 13;
                sl[d] = ((sl[d] as i32) - de as i32).clamp(-12_288, 12_288) as i16;
            }
        }
    }
}

fn build_exp2_lut257() -> [u32; 257] {
    let mut lut = [0u32; 257];
    for (i, slot) in lut.iter_mut().enumerate() {
        let f = (i as f64) / 256.0;
        *slot = ((2.0f64).powf(-f) * ((1u64 << 24) as f64)).round() as u32;
    }
    lut
}

#[inline(always)]
fn exp_neg_q24_lut(diff_q12: u32, lut: &[u32; 257]) -> u32 {
    let d = diff_q12.min(81_920) as u64;
    let t_q16 = (d * 94_548) >> 12;
    let k = (t_q16 >> 16) as u32;
    if k >= 24 { return 1; }
    let idx = ((t_q16 >> 8) & 255) as usize;
    let frac = t_q16 & 255;
    let (a, b) = (lut[idx] as u64, lut[idx + 1] as u64);
    ((a - (((a - b) * frac) >> 8)) >> k).max(1) as u32
}

/// Pure-integer Q20-EF online Hashed-Context Neural LM (i8 sigma-delta feedback + Q24 exp2 LUT).
pub(crate) struct OnlineHashLmQ20Ef {
    nn_mask: usize,
    emb: Vec<i16>, emb_ef: Vec<i8>,
    w_out: Vec<i16>, wo_ef: Vec<i8>,
    b_out: [i32; 256], h: [i16; NN_D],
    probs_q12: [u16; 256], cdf: [u64; 257],
    ids: [usize; NN_CTX], lut: [u32; 257],
}

impl OnlineHashLmQ20Ef {
    pub(crate) fn new() -> Self { Self::new_with_bits(NN_BITS) }

    pub(crate) fn new_with_bits(bits: usize) -> Self {
        let sz = 1usize << bits;
        let mut z = 0x434D_345F_4E4E_3031u64;
        let mut next = || -> i16 {
            z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut x = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            x ^= x >> 31;
            ((x >> 56) as i16) - 128
        };
        let mut emb = vec![0i16; sz * NN_D];
        for v in &mut emb { *v = next() >> 1; }
        let mut w_out = vec![0i16; 256 * NN_D];
        for v in &mut w_out { *v = next(); }
        Self {
            nn_mask: sz - 1,
            emb, emb_ef: vec![0i8; sz * NN_D],
            w_out, wo_ef: vec![0i8; 256 * NN_D],
            b_out: [0; 256], h: [0; NN_D],
            probs_q12: [16; 256], cdf: [0; 257],
            ids: [0; NN_CTX], lut: build_exp2_lut257(),
        }
    }

    pub(crate) fn predict_byte(&mut self, c14: u64, c58: u64, c1: u64, c3: u64, wh: u64) {
        let m = self.nn_mask;
        self.ids = [
            hash64(c1, 1) as usize & m, hash64(c14 & 0xFFFF, 2) as usize & m,
            hash64(c14 & 0xFF_FFFF, 3) as usize & m, hash64(c14, 4) as usize & m,
            hash64(c14 ^ ((c58 & 0xFFFF) << 32), 6) as usize & m, hash64(c14 ^ (c58 << 32), 8) as usize & m,
            hash64(c1 | (c3 << 8), 7) as usize & m, hash64(wh, 9) as usize & m,
        ];
        let mut acc_h = [0i32; NN_D];
        for k in 0..NN_CTX {
            let off = self.ids[k] * NN_D;
            let wt = WT_Q8[k];
            for d in 0..NN_D { acc_h[d] += (wt * (self.emb[off + d] as i32)) >> 8; }
        }
        for d in 0..NN_D { self.h[d] = tanh_q12(acc_h[d]); }
        let (mut logits, mut max_l) = ([0i32; 256], i32::MIN);
        for c in 0..256 {
            let row = &self.w_out[c * NN_D..(c + 1) * NN_D];
            let mut acc = self.b_out[c];
            for d in 0..NN_D { acc += ((row[d] as i32) * (self.h[d] as i32)) >> 12; }
            logits[c] = acc; if acc > max_l { max_l = acc; }
        }
        let (mut e, mut sum) = ([1u32; 256], 0u64);
        for c in 0..256 {
            let v = exp_neg_q24_lut(max_l.saturating_sub(logits[c]).max(0) as u32, &self.lut);
            e[c] = v; sum += v as u64;
        }
        let (mut acc, denom) = (0u64, sum.max(1));
        self.cdf[0] = 0;
        for c in 0..256 {
            let v = e[c] as u64;
            self.probs_q12[c] = ((v << 12) / denom).min(4096) as u16;
            acc += v; self.cdf[c + 1] = acc;
        }
    }

    #[inline(always)]
    pub(crate) fn bit_p1(&self, lo: usize, hi: usize) -> u16 {
        let mid = (lo + hi) >> 1;
        let tot = self.cdf[hi].saturating_sub(self.cdf[lo]).max(1);
        ((self.cdf[hi].saturating_sub(self.cdf[mid]) << 12) / tot).clamp(1, 4095) as u16
    }

    pub(crate) fn update_byte(&mut self, target: u8) {
        let tgt = target as usize;
        let mut dh = [0i32; NN_D];
        for c in 0..256 {
            let g = (self.probs_q12[c] as i32) - if c == tgt { 4096 } else { 0 };
            if g == 0 { continue; }
            self.b_out[c] = (self.b_out[c] - (g >> 4)).clamp(-40_960, 40_960);
            let base = c * NN_D;
            for d in 0..NN_D {
                let ow = self.w_out[base + d] as i32;
                dh[d] += (g * ow) >> 12;
                let num = -((g as i64 * self.h[d] as i64) >> 8) + self.wo_ef[base + d] as i64;
                let step = num >> 8;
                self.wo_ef[base + d] = (num - (step << 8)).clamp(-127, 127) as i8;
                self.w_out[base + d] = (ow + step as i32).clamp(-16_384, 16_384) as i16;
            }
        }
        for d in 0..NN_D {
            let hd = self.h[d] as i32;
            dh[d] = ((dh[d] as i64 * (4096 - ((hd * hd) >> 12)) as i64) >> 12) as i32;
        }
        for k in 0..NN_CTX {
            let (off, wt) = (self.ids[k] * NN_D, WT_Q8[k] as i64);
            for d in 0..NN_D {
                let num = -((dh[d] as i64 * wt) >> 5) + self.emb_ef[off + d] as i64;
                let step = num >> 8;
                self.emb_ef[off + d] = (num - (step << 8)).clamp(-127, 127) as i8;
                self.emb[off + d] = (self.emb[off + d] as i32 + step as i32).clamp(-12_288, 12_288) as i16;
            }
        }
    }
}

