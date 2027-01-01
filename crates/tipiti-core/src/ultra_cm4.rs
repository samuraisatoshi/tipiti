// Tipiti-CM4-Neural: 24-expert deterministic integer Context Mixer + OnlineHashLmQ12.
// Checksum-tagged BH4 maps (O2..O12, Word 1..3, Sparse 1..5, LineCol, RecDelta, ICM),
// 4-way Long Match, 6-context mixer, L2 meta-mixer, and 4-stage cascaded APM.
use crate::ultra_cm_nn::{
    Apm, Bh4Table, MixerBank, OnlineHashLmQ12, StateMap, Tables, build_tables, byte_class, hash64,
};
use crate::ultra_rc::{RcDec, RcEnc};

const N_MODELS: usize = 24;

struct Cm4Model {
    tbl: Box<Tables>,
    t_o0: [u8; 256],
    t_o1: Vec<u8>,
    bh: [Bh4Table; 19],
    icm2_hist: Vec<u16>,
    icm3_hist: Vec<u16>,
    sm: [StateMap; 21],
    nn: OnlineHashLmQ12,
    nn_lo: usize, nn_hi: usize,
    mix: [MixerBank; 6],
    mix_l2: MixerBank,
    apm: [Apm; 4],
    buf: Vec<u8>, pos: usize, c0: u32, bpos: usize,
    h12_roll: u64, wh: u64, pwh1: u64, pwh2: u64, wlen: usize,
    col: usize, prev_nl: usize, prev_nl2: usize,
    rec_last_pair: Vec<u32>, rec_votes: [u32; 65], rec_stride: usize,
    m_ht8: Vec<[u32; 4]>, m_ht6: Vec<[u32; 2]>,
    match_pos: usize, match_len: usize,
    bh_slot: [(usize, usize); 19],
    st: [u8; 21], x: [i32; N_MODELS],
    rows: [usize; 7], l2_in: [i32; 8],
    pr_mix: [u16; 6], pr_l2: u16, apm_slot: [(usize, u32); 4],
}

impl Cm4Model {
    fn new(max_len: usize) -> Self {
        let tbl = build_tables();
        let sm: [StateMap; 21] = std::array::from_fn(|_| StateMap::new(&tbl));
        let bh: [Bh4Table; 19] = [
            Bh4Table::new(17), Bh4Table::new(19), Bh4Table::new(20), Bh4Table::new(20),
            Bh4Table::new(20), Bh4Table::new(20), Bh4Table::new(19), Bh4Table::new(19),
            Bh4Table::new(19), Bh4Table::new(19), Bh4Table::new(18), Bh4Table::new(18),
            Bh4Table::new(18), Bh4Table::new(18), Bh4Table::new(18), Bh4Table::new(18),
            Bh4Table::new(18), Bh4Table::new(18), Bh4Table::new(18),
        ];
        let init_m = [
            120, 180, 260, 340, 380, 380, 340, 300, 260, 340, 300, 240,
            180, 200, 200, 180, 160, 240, 260, 240, 260, 620, 280, 380,
        ];
        let mix = [
            MixerBank::new(64, &init_m), MixerBank::new(64, &init_m),
            MixerBank::new(512, &init_m), MixerBank::new(256, &init_m),
            MixerBank::new(1024, &init_m), MixerBank::new(128, &init_m),
        ];
        let mix_l2 = MixerBank::new(32, &[900, 900, 700, 600, 700, 500, 480, 560]);
        let apm = [
            Apm::new(256 * 8, &tbl.squash), Apm::new(16_384, &tbl.squash),
            Apm::new(16_384, &tbl.squash), Apm::new(16_384, &tbl.squash),
        ];
        Self {
            tbl, t_o0: [0; 256], t_o1: vec![0; 65_536], bh,
            icm2_hist: vec![0; 65_536], icm3_hist: vec![0; 1 << 20],
            sm, nn: OnlineHashLmQ12::new(), nn_lo: 0, nn_hi: 256,
            mix, mix_l2, apm,
            buf: Vec::with_capacity(max_len.min(64 * 1024 * 1024)),
            pos: 0, c0: 1, bpos: 0, h12_roll: 0,
            wh: 0, pwh1: 0, pwh2: 0, wlen: 0, col: 0, prev_nl: 0, prev_nl2: 0,
            rec_last_pair: vec![u32::MAX; 65_536], rec_votes: [0; 65], rec_stride: 1,
            m_ht8: vec![[u32::MAX; 4]; 1 << 20], m_ht6: vec![[u32::MAX; 2]; 1 << 20],
            match_pos: 0, match_len: 0,
            bh_slot: [(0, 0); 19], st: [0; 21], x: [0; N_MODELS],
            rows: [0; 7], l2_in: [0; 8], pr_mix: [2048; 6], pr_l2: 2048, apm_slot: [(0, 0); 4],
        }
    }

    #[inline(always)]
    fn bb(&self, k: usize) -> u8 { if self.pos >= k { self.buf[self.pos - k] } else { 0 } }

    fn on_byte_end(&mut self, byte: u8) {
        self.nn.update_byte(byte);
        let (c1, c2, c3) = (self.bb(1) as usize, self.bb(2) as usize, self.bb(3) as usize);
        let i2 = (c1 << 8) | c2;
        self.icm2_hist[i2] = (self.icm2_hist[i2] << 8) | (byte as u16);
        let i3 = ((c1 << 12) ^ (c2 << 6) ^ c3) & ((1 << 20) - 1);
        self.icm3_hist[i3] = (self.icm3_hist[i3] << 8) | (byte as u16);

        self.buf.push(byte);
        self.pos += 1;
        self.c0 = 1; self.bpos = 0; self.nn_lo = 0; self.nn_hi = 256;
        let old12 = if self.pos > 12 { self.buf[self.pos - 13] as u64 } else { 0 };
        self.h12_roll = self.h12_roll.rotate_left(5) ^ (byte as u64) ^ old12.rotate_left(60);
        if byte == b'\n' {
            self.prev_nl2 = self.prev_nl; self.prev_nl = self.pos; self.col = 0;
        } else {
            self.col = self.col.saturating_add(1).min(4095);
        }
        let is_w = byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80;
        if is_w {
            self.wh = self.wh.wrapping_mul(1_315_423_911) ^ (byte.to_ascii_lowercase() as u64);
            self.wlen = self.wlen.saturating_add(1).min(31);
        } else if self.wlen > 0 {
            self.pwh2 = self.pwh1; self.pwh1 = self.wh; self.wh = byte as u64; self.wlen = 0;
        } else {
            self.wh = self.wh.wrapping_mul(31) ^ (byte as u64);
        }
        if self.pos >= 2 {
            let pair = ((self.buf[self.pos - 2] as usize) << 8) | (self.buf[self.pos - 1] as usize);
            let prev = self.rec_last_pair[pair];
            let pu = self.pos as u32;
            self.rec_last_pair[pair] = pu;
            if prev != u32::MAX {
                let d = pu.saturating_sub(prev) as usize;
                if (4..=64).contains(&d) {
                    self.rec_votes[d] = self.rec_votes[d].saturating_add(1);
                    if (self.pos & 0x3FF) == 0 {
                        let (mut bs, mut bv) = (1usize, 8u32);
                        for s in 4..=64 {
                            if self.rec_votes[s] > bv { bv = self.rec_votes[s]; bs = s; }
                            self.rec_votes[s] >>= 1;
                        }
                        self.rec_stride = bs;
                    }
                }
            }
        }
        if self.pos >= 8 {
            let p = self.pos;
            let k8 = u64::from_le_bytes([
                self.buf[p - 8], self.buf[p - 7], self.buf[p - 6], self.buf[p - 5],
                self.buf[p - 4], self.buf[p - 3], self.buf[p - 2], self.buf[p - 1],
            ]);
            let h8 = hash64(k8, 0x517cc1b727220a95) as usize & ((1 << 20) - 1);
            let c8 = self.m_ht8[h8];
            self.m_ht8[h8] = [p as u32, c8[0], c8[1], c8[2]];
            let h6 = hash64(k8 >> 16, 0xA24B_AED4_963E_E407) as usize & ((1 << 20) - 1);
            let c6 = self.m_ht6[h6];
            self.m_ht6[h6] = [p as u32, c6[0]];
            if self.match_len > 0 {
                if self.match_pos < self.buf.len() && self.buf[self.match_pos] == byte {
                    self.match_pos += 1;
                    self.match_len = self.match_len.saturating_add(1).min(4095);
                } else {
                    self.match_len = 0;
                }
            }
            if self.match_len == 0 {
                let mut best: Option<(usize, usize)> = None;
                for &c in c8.iter().chain(c6.iter()) {
                    if c == u32::MAX { continue; }
                    let cp = c as usize;
                    if cp >= p || cp < 6 { continue; }
                    let mut m = 0usize;
                    while m < 64 && cp >= m + 1 && p >= m + 1 && self.buf[cp - m - 1] == self.buf[p - m - 1] {
                        m += 1;
                    }
                    if m >= 5 && best.is_none_or(|b| m > b.1) { best = Some((cp, m)); }
                }
                if let Some((cp, ml)) = best { self.match_pos = cp; self.match_len = ml; }
            }
        }
    }

    fn predict(&mut self) -> u16 {
        let (c1, c2, c3, c4) = (self.bb(1) as u64, self.bb(2) as u64, self.bb(3) as u64, self.bb(4) as u64);
        let (c5, c6, c7, c8) = (self.bb(5) as u64, self.bb(6) as u64, self.bb(7) as u64, self.bb(8) as u64);
        let c12 = c1 | (c2 << 8);
        let c14 = c12 | (c3 << 16) | (c4 << 24);
        let c58 = c5 | (c6 << 8) | (c7 << 16) | (c8 << 24);
        if self.bpos == 0 {
            self.nn.predict_byte(c14, c58, c1, c3, self.wh);
            self.nn_lo = 0; self.nn_hi = 256;
        }
        let c0 = self.c0 as u64;
        self.st[0] = self.t_o0[c0 as usize & 255];
        self.st[1] = self.t_o1[((c1 as usize) << 8) | (c0 as usize & 255)];
        let above1 = if self.prev_nl > 0 && self.prev_nl + self.col < self.pos { self.buf[self.prev_nl + self.col] as u64 } else { 0 };
        let above2 = if self.prev_nl2 > 0 && self.prev_nl2 + self.col < self.prev_nl { self.buf[self.prev_nl2 + self.col] as u64 } else { 0 };
        let rs = self.rec_stride;
        let r1 = if rs >= 4 && self.pos >= rs { self.buf[self.pos - rs] as u64 } else { 0 };
        let r2 = if rs >= 4 && self.pos >= rs * 2 { self.buf[self.pos - rs * 2] as u64 } else { 0 };
        let rd = (r1 as u8).wrapping_sub(r2 as u8) as u64;
        let ic2 = self.icm2_hist[((c1 as usize) << 8) | (c2 as usize)] as u64;
        let ic3 = self.icm3_hist[(((c1 as usize) << 12) ^ ((c2 as usize) << 6) ^ (c3 as usize)) & ((1 << 20) - 1)] as u64;

        let keys: [u64; 19] = [
            hash64(c12, c0),
            hash64(c12 | (c3 << 16), c0),
            hash64(c14, c0),
            hash64(c14 ^ (c5 << 32), c0),
            hash64(c14 ^ ((c5 | (c6 << 8)) << 32), c0),
            hash64(c14 ^ (c58 << 32), c0),
            hash64(self.h12_roll, c0),
            hash64(self.wh ^ ((self.wlen as u64) << 48), c0),
            hash64(self.wh ^ self.pwh1.rotate_left(17), c0),
            hash64(self.wh ^ self.pwh1.rotate_left(17) ^ self.pwh2.rotate_left(33), c0),
            hash64(c2, c0),
            hash64(c2 | (c3 << 8), c0),
            hash64(c1 | (c3 << 8), c0),
            hash64(c1 | (c4 << 8), c0),
            hash64(c2 | (c4 << 8), c0),
            hash64((self.col as u64) | (above1 << 16) | (above2 << 24), c0),
            hash64(((self.pos % rs.max(1)) as u64) | (r1 << 16) | (rd << 24) | (c1 << 32), c0),
            hash64(ic2 | (c1 << 16), c0),
            hash64(ic3 | (c1 << 16) | (c2 << 24), c0),
        ];
        for k in 0..19 {
            let (bi, sl, s) = self.bh[k].lookup(keys[k]);
            self.bh_slot[k] = (bi, sl);
            self.st[2 + k] = s;
        }
        for i in 0..21 {
            self.x[i] = self.tbl.stretch[self.sm[i].pred(self.st[i]) as usize] as i32;
        }
        let (mut mx1, mut mx2) = (0i32, 0i32);
        if self.match_len >= 5 && self.match_pos < self.buf.len() {
            let mb = self.buf[self.match_pos];
            let sh = 7 - self.bpos;
            if ((1u32 << self.bpos) | ((mb as u32) >> (sh + 1))) == self.c0 {
                let mag = match self.match_len {
                    5..=6 => 560, 7..=10 => 900, 11..=18 => 1220,
                    19..=36 => 1520, 37..=80 => 1800, _ => 2040,
                };
                mx1 = if ((mb >> sh) & 1) != 0 { mag } else { -mag };
                let prev_mb = if self.match_pos > 0 { self.buf[self.match_pos - 1] } else { 0 };
                mx2 = if prev_mb == (c1 as u8) { mx1 * 3 / 4 } else { mx1 / 3 };
            } else {
                self.match_len = 0;
            }
        }
        self.x[21] = mx1;
        self.x[22] = mx2;
        let x_nn = self.tbl.stretch[self.nn.bit_p1(self.nn_lo, self.nn_hi) as usize] as i32;
        self.x[23] = x_nn;

        let ml_b = match self.match_len { 0..=4 => 0, 5..=10 => 1, 11..=28 => 2, _ => 3 };
        let bc1 = byte_class(c1 as u8);
        self.rows[0] = bc1 * 8 + self.bpos;
        self.rows[1] = ml_b * 16 + ((self.c0 > 1) as usize) * 8 + self.bpos;
        self.rows[2] = (((c1 >> 4) as usize) * 32) + (((c2 >> 6) as usize) * 8) + self.bpos;
        self.rows[3] = ((self.c0 as usize & 7) * 32) + (self.wlen.min(7) * 4) + (self.bpos >> 1);
        self.rows[4] = ((c1 as usize) * 4) + (self.bpos >> 1);
        self.rows[5] = ((self.col.min(63) >> 3) * 16) + ((rs >= 4) as usize) * 8 + self.bpos;
        self.rows[6] = ml_b * 8 + (self.bpos >> 1) * 2 + (bc1 & 1);

        let mut s_out = [0i32; 6];
        for k in 0..6 {
            s_out[k] = self.mix[k].mix(self.rows[k], &self.x);
            self.pr_mix[k] = self.tbl.squash[(s_out[k] + 2048).clamp(0, 4095) as usize];
        }
        self.l2_in = [s_out[0], s_out[1], s_out[2], s_out[3], s_out[4], s_out[5], x_nn, mx1];
        let sl2 = self.mix_l2.mix(self.rows[6], &self.l2_in);
        self.pr_l2 = self.tbl.squash[(sl2 + 2048).clamp(0, 4095) as usize];

        let (p1, i1, w1) = self.apm[0].p_and_slot((self.c0 as usize) * 8 + bc1, sl2);
        self.apm_slot[0] = (i1, w1);
        let b1 = ((p1 as u32 + self.pr_l2 as u32) >> 1) as u16;
        let st1 = self.tbl.stretch[b1.clamp(1, 4095) as usize] as i32;

        let (p2, i2, w2) = self.apm[1].p_and_slot(((c1 as usize) << 8) ^ (self.c0 as usize), st1);
        self.apm_slot[1] = (i2, w2);
        let b2 = ((p2 as u32 + (b1 as u32) * 3) >> 2) as u16;
        let st2 = self.tbl.stretch[b2.clamp(1, 4095) as usize] as i32;

        let (p3, i3, w3) = self.apm[2].p_and_slot(hash64(c1 | ((c2 & 0xF0) << 8), c0) as usize, st2);
        self.apm_slot[2] = (i3, w3);
        let b3 = ((p3 as u32 + (b2 as u32) * 3) >> 2) as u16;
        let st3 = self.tbl.stretch[b3.clamp(1, 4095) as usize] as i32;

        let (p4, i4, w4) = self.apm[3].p_and_slot(
            hash64((ml_b as u64) | ((c1 >> 3) << 4) | ((c2 >> 5) << 12), c0) as usize, st3,
        );
        self.apm_slot[3] = (i4, w4);
        ((p4 as u32 + (b3 as u32) * 3) >> 2).clamp(1, 4095) as u16
    }

    fn update(&mut self, bit: u32) {
        let bi = bit as usize;
        let mid = (self.nn_lo + self.nn_hi) >> 1;
        if bit == 0 { self.nn_hi = mid; } else { self.nn_lo = mid; }
        let c1 = self.bb(1) as usize;
        self.t_o0[self.c0 as usize & 255] = self.tbl.next_state[self.st[0] as usize][bi];
        self.sm[0].update(self.st[0], bit, &self.tbl);
        self.t_o1[(c1 << 8) | (self.c0 as usize & 255)] = self.tbl.next_state[self.st[1] as usize][bi];
        self.sm[1].update(self.st[1], bit, &self.tbl);
        for k in 0..19 {
            let (bidx, slot) = self.bh_slot[k];
            let ns = self.tbl.next_state[self.st[2 + k] as usize][bi];
            self.bh[k].set_slot(bidx, slot, ns);
            self.sm[2 + k].update(self.st[2 + k], bit, &self.tbl);
        }
        for k in 0..6 {
            let sh = if k == 2 || k == 4 { 17 } else { 16 };
            self.mix[k].update(self.rows[k], &self.x, self.pr_mix[k], bit, sh);
        }
        self.mix_l2.update(self.rows[6], &self.l2_in, self.pr_l2, bit, 16);
        for k in 0..4 {
            let rate = if k == 0 { 4 } else { 5 };
            self.apm[k].update(self.apm_slot[k].0, self.apm_slot[k].1, bit, rate);
        }
        self.c0 = (self.c0 << 1) | bit;
        self.bpos += 1;
        if self.bpos == 8 { self.on_byte_end((self.c0 & 0xFF) as u8); }
    }
}

/// Encodes one block using deterministic integer Tipiti-CM4-Neural (`CM4\0`).
pub fn compress_cm4(data: &[u8]) -> Result<Vec<u8>, String> {
    let orig_len = u32::try_from(data.len()).map_err(|_| "cm4 input exceeds 4 GiB")?;
    let mut m = Cm4Model::new(data.len());
    let mut rc = RcEnc::with_capacity(data.len() / 2 + 64);
    for &b in data {
        for s in (0..8).rev() {
            let bit = ((b >> s) & 1) as u32;
            let p0 = (4096 - (m.predict() as u32).clamp(1, 4095)).clamp(1, 4095) as u16;
            rc.enc_bit_p(p0, bit != 0);
            m.update(bit);
        }
    }
    let body = rc.finish();
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(b"CM4\0");
    out.extend_from_slice(&orig_len.to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Decodes a `CM4\0` payload back to the exact original `expected_len` bytes.
pub fn decompress_cm4(payload: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < 8 || &payload[..4] != b"CM4\0" { return Err("bad CM4 magic".into()); }
    let orig_len = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    if orig_len != expected_len { return Err("CM4 len mismatch".into()); }
    let mut m = Cm4Model::new(orig_len);
    let mut rc = RcDec::new(&payload[8..]);
    let mut out = Vec::with_capacity(orig_len);
    for _ in 0..orig_len {
        let mut byte = 0u8;
        for s in (0..8).rev() {
            let p0 = (4096 - (m.predict() as u32).clamp(1, 4095)).clamp(1, 4095) as u16;
            let bit = if rc.dec_bit_p(p0) { 1u32 } else { 0u32 };
            byte |= (bit as u8) << s;
            m.update(bit);
        }
        out.push(byte);
    }
    Ok(out)
}

