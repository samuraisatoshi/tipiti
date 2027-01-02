// Tipiti-CM6: 33-expert pure-integer Q12 Context Mixer (magic CM6\0 under ALGO_CM_NEURAL = 7).
// Extends CM5 with adaptive 20-21b BH4 tables, WordMatch, O10/O16, punct-word, and 16B match.
use crate::ultra_cm_nn::{
    Apm, Bh4Table, MixerBank, OnlineHashLmQ12, OnlineHashLmQ20Ef, StateMap, Tables, build_tables, byte_class, hash64,
};
use crate::ultra_rc::{RcDec, RcEnc};

const N_MODELS: usize = 33;

#[derive(Clone, Copy, Default)]
struct PpmSlot { syms: [u8; 4], cnts: [u8; 4] }

struct PpmByteMix6 {
    o0: [u32; 256], o0_tot: u32,
    tbls: [Vec<PpmSlot>; 4],
    hi_mask: usize,
    cdf: [u32; 257],
}

impl PpmByteMix6 {
    fn new(hi_bits: u32) -> Self {
        let hi_sz = 1usize << hi_bits;
        Self {
            o0: [1; 256], o0_tot: 256,
            tbls: [
                vec![PpmSlot::default(); 256], vec![PpmSlot::default(); 1 << 16],
                vec![PpmSlot::default(); hi_sz], vec![PpmSlot::default(); hi_sz],
            ],
            hi_mask: hi_sz - 1,
            cdf: [0; 257],
        }
    }
    fn predict_byte(&mut self, c1: usize, c2: usize, c3: usize, c4: usize) {
        let idxs = [
            c1, (c1 << 8) | c2,
            hash64((c1 | (c2 << 8) | (c3 << 16)) as u64, 0x31) as usize & self.hi_mask,
            hash64((c1 | (c2 << 8) | (c3 << 16) | (c4 << 24)) as u64, 0x41) as usize & self.hi_mask,
        ];
        let mut p = [0u32; 256];
        let denom = self.o0_tot.max(1) as u64;
        for c in 0..256 { p[c] = ((self.o0[c] as u64 * 1024) / denom) as u32 + 1; }
        const W_ORD: [u32; 4] = [16, 48, 128, 256];
        for k in 0..4 {
            let sl = &self.tbls[k][idxs[k]];
            let sum: u32 = sl.cnts.iter().map(|&v| v as u32).sum();
            if sum > 0 {
                let wt = W_ORD[k];
                for j in 0..4 {
                    if sl.cnts[j] > 0 {
                        let s = sl.syms[j] as usize;
                        p[s] = p[s].saturating_add((sl.cnts[j] as u32 * wt * 16) / (sum + 2));
                    }
                }
            }
        }
        let mut acc = 0u32;
        self.cdf[0] = 0;
        for c in 0..256 { acc = acc.saturating_add(p[c].max(1)); self.cdf[c + 1] = acc; }
    }
    #[inline(always)]
    fn bit_p1(&self, lo: usize, hi: usize) -> u16 {
        let mid = (lo + hi) >> 1;
        let tot = self.cdf[hi].saturating_sub(self.cdf[lo]).max(1);
        let right = self.cdf[hi].saturating_sub(self.cdf[mid]);
        (((right as u64) << 12) / (tot as u64)).clamp(1, 4095) as u16
    }
    fn update_byte(&mut self, byte: u8, c1: usize, c2: usize, c3: usize, c4: usize) {
        self.o0[byte as usize] += 1; self.o0_tot += 1;
        if self.o0_tot > 65_536 {
            self.o0_tot = 0;
            for v in &mut self.o0 { *v = (*v >> 1).max(1); self.o0_tot += *v; }
        }
        let idxs = [
            c1, (c1 << 8) | c2,
            hash64((c1 | (c2 << 8) | (c3 << 16)) as u64, 0x31) as usize & self.hi_mask,
            hash64((c1 | (c2 << 8) | (c3 << 16) | (c4 << 24)) as u64, 0x41) as usize & self.hi_mask,
        ];
        for k in 0..4 {
            let sl = &mut self.tbls[k][idxs[k]];
            let mut found = false;
            for j in 0..4 {
                if sl.cnts[j] > 0 && sl.syms[j] == byte {
                    sl.cnts[j] = sl.cnts[j].saturating_add(1);
                    if sl.cnts[j] == 255 { for c in &mut sl.cnts { *c >>= 1; } }
                    found = true; break;
                }
            }
            if !found {
                let (mut ev, mut mc) = (0usize, sl.cnts[0]);
                for (j, &c) in sl.cnts.iter().enumerate().skip(1) { if c < mc { mc = c; ev = j; } }
                sl.syms[ev] = byte; sl.cnts[ev] = 1;
            }
        }
    }
}

#[allow(clippy::large_enum_variant)]
enum LmEngine {
    Q12(OnlineHashLmQ12),
    Q20Ef(OnlineHashLmQ20Ef),
}

impl LmEngine {
    fn predict_byte(&mut self, c14: u64, c58: u64, c1: u64, c3: u64, wh: u64) {
        match self {
            Self::Q12(m) => m.predict_byte(c14, c58, c1, c3, wh),
            Self::Q20Ef(m) => m.predict_byte(c14, c58, c1, c3, wh),
        }
    }
    #[inline(always)]
    fn bit_p1(&self, lo: usize, hi: usize) -> u16 {
        match self { Self::Q12(m) => m.bit_p1(lo, hi), Self::Q20Ef(m) => m.bit_p1(lo, hi) }
    }
    fn update_byte(&mut self, target: u8) {
        match self { Self::Q12(m) => m.update_byte(target), Self::Q20Ef(m) => m.update_byte(target) }
    }
}

struct Cm6Model {
    tbl: Box<Tables>,
    t_o0: [u8; 256], t_o1: Vec<u8>,
    bh: [Bh4Table; 25],
    icm2_hist: Vec<u16>, icm3_hist: Vec<u16>, icm3_mask: usize,
    sm: [StateMap; 27],
    nn: LmEngine, ppm: PpmByteMix6, lo: usize, hi: usize,
    mix: [MixerBank; 6], mix_l2: MixerBank, apm: [Apm; 4],
    buf: Vec<u8>, pos: usize, c0: u32, bpos: usize,
    h10_roll: u64, h12_roll: u64, h16_roll: u64,
    wh: u64, pwh1: u64, pwh2: u64, wlen: usize, last_punct: u8,
    col: usize, prev_nl: usize, prev_nl2: usize,
    exe_op: u8, exe_phase: u8, xml_mode: u8, tag_h: u64, nest_d: u8,
    rec_last_pair: Vec<u32>, rec_votes: [u32; 65], rec_stride: usize,
    m_ht16: Vec<[u32; 4]>, m_ht12: Vec<[u32; 2]>, m_ht8: Vec<[u32; 4]>, m_ht6: Vec<[u32; 2]>,
    m16_mask: usize, m12_mask: usize, m8_mask: usize, m6_mask: usize,
    match_pos: usize, match_len: usize,
    wm_ht: Vec<u32>, wm_mask: usize, wm_pos: usize, wm_len: usize, wm_active: bool,
    bh_slot: [(usize, usize); 25], st: [u8; 27], x: [i32; N_MODELS],
    rows: [usize; 7], l2_in: [i32; 10], pr_mix: [u16; 6], pr_l2: u16, apm_slot: [(usize, u32); 4],
}

impl Cm6Model {
    fn new_with_lm(max_len: usize, ver: u8) -> Self {
        let shift: u32 = if max_len < 256 * 1024 { 3 } else if max_len < 2 * 1024 * 1024 { 1 } else { 0 };
        let tbl = build_tables();
        let sm: [StateMap; 27] = std::array::from_fn(|_| StateMap::new(&tbl));
        let bh_bits: [u32; 25] = if ver >= 8 {
            [18, 21, 22, 22, 22, 22, 21, 21, 21, 21, 18, 18, 18, 18, 18, 18, 18, 18, 18, 20, 20, 20, 21, 21, 21]
        } else {
            [18, 20, 21, 21, 21, 21, 20, 20, 20, 20, 18, 18, 18, 18, 18, 18, 18, 18, 18, 20, 20, 20, 20, 20, 20]
        };
        let bh: [Bh4Table; 25] = std::array::from_fn(|i| Bh4Table::new(bh_bits[i] - shift));
        let init_m = [
            110, 170, 240, 320, 360, 360, 320, 280, 240, 320, 280, 220,
            170, 180, 180, 170, 150, 220, 240, 220, 240, 620, 280, 320,
            220, 240, 240, 220, 260, 240, 220, 340, 200,
        ];
        let mix = [
            MixerBank::new(64, &init_m), MixerBank::new(64, &init_m),
            MixerBank::new(512, &init_m), MixerBank::new(256, &init_m),
            MixerBank::new(1024, &init_m), MixerBank::new(128, &init_m),
        ];
        let mix_l2 = MixerBank::new(32, &[820, 820, 640, 560, 640, 480, 420, 520, 360, 320]);
        let apm = [
            Apm::new(256 * 8, &tbl.squash), Apm::new(16_384, &tbl.squash),
            Apm::new(16_384, &tbl.squash), Apm::new(16_384, &tbl.squash),
        ];
        let (icm3_sz, m16_sz, m12_sz) = (1usize << (20 - shift), 1usize << (20 - shift), 1usize << (20 - shift));
        let (m8_sz, m6_sz, wm_sz) = (1usize << (21 - shift), 1usize << (20 - shift), 1usize << (21 - shift));
        let nn = match ver {
            8 => LmEngine::Q20Ef(OnlineHashLmQ20Ef::new_with_bits(19 - shift as usize)),
            7 => LmEngine::Q20Ef(OnlineHashLmQ20Ef::new()),
            _ => LmEngine::Q12(OnlineHashLmQ12::new()),
        };
        Self {
            tbl, t_o0: [0; 256], t_o1: vec![0; 65_536], bh,
            icm2_hist: vec![0; 65_536], icm3_hist: vec![0; icm3_sz], icm3_mask: icm3_sz - 1,
            sm, nn, ppm: PpmByteMix6::new(19 - shift), lo: 0, hi: 256,
            mix, mix_l2, apm, buf: Vec::with_capacity(max_len.min(64 * 1024 * 1024)),
            pos: 0, c0: 1, bpos: 0, h10_roll: 0, h12_roll: 0, h16_roll: 0,
            wh: 0, pwh1: 0, pwh2: 0, wlen: 0, last_punct: 0,
            col: 0, prev_nl: 0, prev_nl2: 0,
            exe_op: 0, exe_phase: 0, xml_mode: 0, tag_h: 0, nest_d: 0,
            rec_last_pair: vec![u32::MAX; 65_536], rec_votes: [0; 65], rec_stride: 1,
            m_ht16: vec![[u32::MAX; 4]; m16_sz], m_ht12: vec![[u32::MAX; 2]; m12_sz],
            m_ht8: vec![[u32::MAX; 4]; m8_sz], m_ht6: vec![[u32::MAX; 2]; m6_sz],
            m16_mask: m16_sz - 1, m12_mask: m12_sz - 1, m8_mask: m8_sz - 1, m6_mask: m6_sz - 1,
            match_pos: 0, match_len: 0,
            wm_ht: vec![u32::MAX; wm_sz], wm_mask: wm_sz - 1, wm_pos: 0, wm_len: 0, wm_active: false,
            bh_slot: [(0, 0); 25], st: [0; 27], x: [0; N_MODELS],
            rows: [0; 7], l2_in: [0; 10], pr_mix: [2048; 6], pr_l2: 2048, apm_slot: [(0, 0); 4],
        }
    }

    #[inline(always)] fn bb(&self, k: usize) -> u8 { if self.pos >= k { self.buf[self.pos - k] } else { 0 } }

    fn on_byte_end(&mut self, byte: u8) {
        let (c1, c2, c3, c4) = (self.bb(1) as usize, self.bb(2) as usize, self.bb(3) as usize, self.bb(4) as usize);
        self.nn.update_byte(byte);
        self.ppm.update_byte(byte, c1, c2, c3, c4);
        self.icm2_hist[(c1 << 8) | c2] = (self.icm2_hist[(c1 << 8) | c2] << 8) | (byte as u16);
        let i3 = ((c1 << 12) ^ (c2 << 6) ^ c3) & self.icm3_mask;
        self.icm3_hist[i3] = (self.icm3_hist[i3] << 8) | (byte as u16);

        if self.exe_phase == 0 {
            self.exe_op = byte;
            self.exe_phase = match byte { 0xE8 | 0xE9 | 0x68 | 0xB8..=0xBF => 4, 0x0F | 0x8B | 0x89 | 0x8D => 2, _ => 0 };
        } else { self.exe_phase -= 1; }
        match byte {
            b'<' => { self.xml_mode = 1; self.tag_h = 0; }
            b'>' => { self.xml_mode = 0; }
            b' ' | b'\t' if self.xml_mode == 1 => { self.xml_mode = 2; }
            b'{' | b'[' | b'(' => { self.nest_d = self.nest_d.saturating_add(1).min(31); }
            b'}' | b']' | b')' => { self.nest_d = self.nest_d.saturating_sub(1); }
            _ if self.xml_mode == 1 => { self.tag_h = self.tag_h.wrapping_mul(131) ^ (byte as u64); }
            _ => {}
        }

        if self.wm_active {
            if self.wm_pos < self.buf.len() && self.buf[self.wm_pos] == byte && self.wm_len < 64 {
                self.wm_pos += 1; self.wm_len += 1;
            } else { self.wm_active = false; self.wm_len = 0; }
        }

        self.buf.push(byte); self.pos += 1;
        self.c0 = 1; self.bpos = 0; self.lo = 0; self.hi = 256;
        let old10 = if self.pos > 10 { self.buf[self.pos - 11] as u64 } else { 0 };
        let old12 = if self.pos > 12 { self.buf[self.pos - 13] as u64 } else { 0 };
        let old16 = if self.pos > 16 { self.buf[self.pos - 17] as u64 } else { 0 };
        self.h10_roll = self.h10_roll.rotate_left(5) ^ (byte as u64) ^ old10.rotate_left(50);
        self.h12_roll = self.h12_roll.rotate_left(5) ^ (byte as u64) ^ old12.rotate_left(60);
        self.h16_roll = self.h16_roll.rotate_left(3) ^ (byte as u64) ^ old16.rotate_left(48);
        if byte == b'\n' { self.prev_nl2 = self.prev_nl; self.prev_nl = self.pos; self.col = 0; }
        else { self.col = self.col.saturating_add(1).min(4095); }
        let is_w = byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'$' || byte >= 0x80;
        if is_w {
            self.wh = self.wh.wrapping_mul(1_315_423_911) ^ (byte.to_ascii_lowercase() as u64);
            self.wlen = self.wlen.saturating_add(1).min(31);
        } else {
            if self.wlen >= 2 {
                let slot = (hash64(self.wh, 0x574D_3031) as usize) & self.wm_mask;
                let prev = self.wm_ht[slot];
                self.wm_ht[slot] = self.pos as u32;
                if prev != u32::MAX && (prev as usize) < self.pos && !self.wm_active {
                    self.wm_pos = prev as usize; self.wm_len = 1; self.wm_active = true;
                }
                self.pwh2 = self.pwh1; self.pwh1 = self.wh; self.wh = byte as u64; self.wlen = 0;
            } else {
                self.wh = self.wh.wrapping_mul(31) ^ (byte as u64);
            }
            if byte != b' ' && byte != b'\t' && byte != b'\n' && byte != b'\r' {
                self.last_punct = byte;
            }
        }

        if self.pos >= 2 {
            let pair = ((self.buf[self.pos - 2] as usize) << 8) | (self.buf[self.pos - 1] as usize);
            let prev = self.rec_last_pair[pair]; let pu = self.pos as u32; self.rec_last_pair[pair] = pu;
            if prev != u32::MAX {
                let d = pu.saturating_sub(prev) as usize;
                if (4..=64).contains(&d) {
                    self.rec_votes[d] = self.rec_votes[d].saturating_add(1);
                    if (self.pos & 0x3FF) == 0 {
                        let (mut bs, mut bv) = (1usize, 8u32);
                        for (s, v) in self.rec_votes.iter_mut().enumerate().take(65).skip(4) { if *v > bv { bv = *v; bs = s; } *v >>= 1; }
                        self.rec_stride = bs;
                    }
                }
            }
        }
        if self.pos >= 16 {
            let p = self.pos;
            let k8 = u64::from_le_bytes([
                self.buf[p - 8], self.buf[p - 7], self.buf[p - 6], self.buf[p - 5],
                self.buf[p - 4], self.buf[p - 3], self.buf[p - 2], self.buf[p - 1],
            ]);
            let k8b = u64::from_le_bytes([
                self.buf[p - 16], self.buf[p - 15], self.buf[p - 14], self.buf[p - 13],
                self.buf[p - 12], self.buf[p - 11], self.buf[p - 10], self.buf[p - 9],
            ]);
            let k4 = u32::from_le_bytes([
                self.buf[p - 12], self.buf[p - 11], self.buf[p - 10], self.buf[p - 9],
            ]) as u64;
            let h16 = hash64(k8, k8b) as usize & self.m16_mask;
            let c16 = self.m_ht16[h16]; self.m_ht16[h16] = [p as u32, c16[0], c16[1], c16[2]];
            let h12 = hash64(k8, k4) as usize & self.m12_mask;
            let c12 = self.m_ht12[h12]; self.m_ht12[h12] = [p as u32, c12[0]];
            let h8 = hash64(k8, 0x517cc1b727220a95) as usize & self.m8_mask;
            let c8 = self.m_ht8[h8]; self.m_ht8[h8] = [p as u32, c8[0], c8[1], c8[2]];
            let h6 = hash64(k8 >> 16, 0xA24B_AED4_963E_E407) as usize & self.m6_mask;
            let c6 = self.m_ht6[h6]; self.m_ht6[h6] = [p as u32, c6[0]];
            if self.match_len > 0 {
                if self.match_pos < self.buf.len() && self.buf[self.match_pos] == byte {
                    self.match_pos += 1; self.match_len = self.match_len.saturating_add(1).min(4095);
                } else { self.match_len = 0; }
            }
            if self.match_len == 0 {
                let mut best: Option<(usize, usize)> = None;
                for &c in c16.iter().chain(c12.iter()).chain(c8.iter()).chain(c6.iter()) {
                    if c == u32::MAX { continue; }
                    let cp = c as usize; if cp >= p || cp < 6 { continue; }
                    let mut m = 0usize;
                    while m < 256 && cp > m && p > m && self.buf[cp - m - 1] == self.buf[p - m - 1] { m += 1; }
                    if m >= 5 && best.is_none_or(|b| m > b.1) { best = Some((cp, m)); }
                }
                if let Some((cp, ml)) = best { self.match_pos = cp; self.match_len = ml; }
            }
        }
    }

    fn predict(&mut self) -> u16 {
        let (c1, c2, c3, c4) = (self.bb(1) as u64, self.bb(2) as u64, self.bb(3) as u64, self.bb(4) as u64);
        let (c5, c6, c7, c8) = (self.bb(5) as u64, self.bb(6) as u64, self.bb(7) as u64, self.bb(8) as u64);
        let c12 = c1 | (c2 << 8); let c14 = c12 | (c3 << 16) | (c4 << 24); let c58 = c5 | (c6 << 8) | (c7 << 16) | (c8 << 24);
        if self.bpos == 0 {
            self.nn.predict_byte(c14, c58, c1, c3, self.wh);
            self.ppm.predict_byte(c1 as usize, c2 as usize, c3 as usize, c4 as usize);
            self.lo = 0; self.hi = 256;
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
        let rp = (r1 as u8).wrapping_mul(2).wrapping_sub(r2 as u8) as u64;
        let ic2 = self.icm2_hist[((c1 as usize) << 8) | (c2 as usize)] as u64;
        let ic3 = self.icm3_hist[(((c1 as usize) << 12) ^ ((c2 as usize) << 6) ^ (c3 as usize)) & self.icm3_mask] as u64;

        let keys: [u64; 25] = [
            hash64(c12, c0), hash64(c12 | (c3 << 16), c0), hash64(c14, c0),
            hash64(c14 ^ (c5 << 32), c0), hash64(c14 ^ ((c5 | (c6 << 8)) << 32), c0),
            hash64(c14 ^ (c58 << 32), c0), hash64(self.h12_roll, c0),
            hash64(self.wh ^ ((self.wlen as u64) << 48), c0),
            hash64(self.wh ^ self.pwh1.rotate_left(17), c0),
            hash64(self.wh ^ self.pwh1.rotate_left(17) ^ self.pwh2.rotate_left(33), c0),
            hash64(c2, c0), hash64(c2 | (c3 << 8), c0), hash64(c1 | (c3 << 8), c0),
            hash64(c1 | (c4 << 8), c0), hash64(c2 | (c4 << 8), c0),
            hash64((self.col as u64) | (above1 << 16) | (above2 << 24), c0),
            hash64(((self.pos % rs.max(1)) as u64) | (r1 << 16) | (rd << 24) | (c1 << 32), c0),
            hash64(ic2 | (c1 << 16), c0), hash64(ic3 | (c1 << 16) | (c2 << 24), c0),
            hash64((self.exe_op as u64) | ((self.exe_phase as u64) << 8) | (c1 << 16) | (c2 << 24), c0),
            hash64((self.xml_mode as u64) | ((self.nest_d as u64) << 4) | (self.tag_h << 12) ^ c1, c0),
            hash64(((self.pos % rs.max(1)) as u64) | (rp << 16) | (c1 << 24) | (r1 << 32), c0),
            hash64(self.h10_roll, c0), hash64(self.h16_roll, c0),
            hash64(self.wh ^ ((self.last_punct as u64) << 40) ^ ((self.wlen as u64) << 48), c0),
        ];
        for k in 0..25 {
            let (bi, sl, s) = self.bh[k].lookup(keys[k]);
            self.bh_slot[k] = (bi, sl); self.st[2 + k] = s;
        }
        for i in 0..21 { self.x[i] = self.tbl.stretch[self.sm[i].pred(self.st[i]) as usize] as i32; }
        let (mut mx1, mut mx2) = (0i32, 0i32);
        if self.match_len >= 5 && self.match_pos < self.buf.len() {
            let mb = self.buf[self.match_pos]; let sh = 7 - self.bpos;
            if ((1u32 << self.bpos) | ((mb as u32) >> (sh + 1))) == self.c0 {
                let mag = match self.match_len {
                    5..=6 => 560, 7..=10 => 900, 11..=18 => 1220, 19..=36 => 1520,
                    37..=80 => 1800, 81..=160 => 1960, _ => 2040,
                };
                mx1 = if ((mb >> sh) & 1) != 0 { mag } else { -mag };
                let prev_mb = if self.match_pos > 0 { self.buf[self.match_pos - 1] } else { 0 };
                mx2 = if prev_mb == (c1 as u8) { mx1 * 3 / 4 } else { mx1 / 3 };
            } else { self.match_len = 0; }
        }
        self.x[21] = mx1; self.x[22] = mx2;
        let x_nn = self.tbl.stretch[self.nn.bit_p1(self.lo, self.hi) as usize] as i32;
        self.x[23] = x_nn;
        self.x[24] = self.tbl.stretch[self.sm[21].pred(self.st[21]) as usize] as i32;
        self.x[25] = self.tbl.stretch[self.sm[22].pred(self.st[22]) as usize] as i32;
        let x_ppm = self.tbl.stretch[self.ppm.bit_p1(self.lo, self.hi) as usize] as i32;
        self.x[26] = x_ppm;
        self.x[27] = self.tbl.stretch[self.sm[23].pred(self.st[23]) as usize] as i32;
        self.x[28] = self.tbl.stretch[self.sm[24].pred(self.st[24]) as usize] as i32;
        self.x[29] = self.tbl.stretch[self.sm[25].pred(self.st[25]) as usize] as i32;
        self.x[30] = self.tbl.stretch[self.sm[26].pred(self.st[26]) as usize] as i32;
        let (mut wm1, mut wm2) = (0i32, 0i32);
        if self.wm_active && self.wm_pos < self.buf.len() {
            let wb = self.buf[self.wm_pos]; let sh = 7 - self.bpos;
            if ((1u32 << self.bpos) | ((wb as u32) >> (sh + 1))) == self.c0 {
                let mag = match self.wm_len { 0..=1 => 360, 2..=4 => 680, 5..=12 => 1040, _ => 1360 };
                wm1 = if ((wb >> sh) & 1) != 0 { mag } else { -mag };
                wm2 = (wm1 * (8 - self.bpos as i32)) >> 3;
            } else { self.wm_active = false; self.wm_len = 0; }
        }
        self.x[31] = wm1; self.x[32] = wm2;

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
        self.l2_in = [s_out[0], s_out[1], s_out[2], s_out[3], s_out[4], s_out[5], x_nn, mx1, x_ppm, wm1];
        let sl2 = self.mix_l2.mix(self.rows[6], &self.l2_in);
        self.pr_l2 = self.tbl.squash[(sl2 + 2048).clamp(0, 4095) as usize];

        let (p1, i1, w1) = self.apm[0].p_and_slot((self.c0 as usize) * 8 + bc1, sl2);
        self.apm_slot[0] = (i1, w1);
        let b1 = ((p1 as u32 + self.pr_l2 as u32) >> 1) as u16;
        let (p2, i2, w2) = self.apm[1].p_and_slot(((c1 as usize) << 8) ^ (self.c0 as usize), self.tbl.stretch[b1.clamp(1, 4095) as usize] as i32);
        self.apm_slot[1] = (i2, w2);
        let b2 = ((p2 as u32 + (b1 as u32) * 3) >> 2) as u16;
        let (p3, i3, w3) = self.apm[2].p_and_slot(hash64(c1 | ((c2 & 0xF0) << 8), c0) as usize, self.tbl.stretch[b2.clamp(1, 4095) as usize] as i32);
        self.apm_slot[2] = (i3, w3);
        let b3 = ((p3 as u32 + (b2 as u32) * 3) >> 2) as u16;
        let (p4, i4, w4) = self.apm[3].p_and_slot(hash64((ml_b as u64) | ((c1 >> 3) << 4) | ((c2 >> 5) << 12), c0) as usize, self.tbl.stretch[b3.clamp(1, 4095) as usize] as i32);
        self.apm_slot[3] = (i4, w4);
        ((p4 as u32 + (b3 as u32) * 3) >> 2).clamp(1, 4095) as u16
    }

    fn update(&mut self, bit: u32) {
        let bi = bit as usize;
        let mid = (self.lo + self.hi) >> 1;
        if bit == 0 { self.hi = mid; } else { self.lo = mid; }
        let c1 = self.bb(1) as usize;
        self.t_o0[self.c0 as usize & 255] = self.tbl.next_state[self.st[0] as usize][bi];
        self.sm[0].update(self.st[0], bit, &self.tbl);
        self.t_o1[(c1 << 8) | (self.c0 as usize & 255)] = self.tbl.next_state[self.st[1] as usize][bi];
        self.sm[1].update(self.st[1], bit, &self.tbl);
        for k in 0..25 {
            let (bidx, slot) = self.bh_slot[k];
            self.bh[k].set_slot(bidx, slot, self.tbl.next_state[self.st[2 + k] as usize][bi]);
            self.sm[2 + k].update(self.st[2 + k], bit, &self.tbl);
        }
        for k in 0..6 {
            let sh = if k == 2 || k == 4 { 17 } else { 16 };
            self.mix[k].update(self.rows[k], &self.x, self.pr_mix[k], bit, sh);
        }
        self.mix_l2.update(self.rows[6], &self.l2_in, self.pr_l2, bit, 16);
        for k in 0..4 { self.apm[k].update(self.apm_slot[k].0, self.apm_slot[k].1, bit, if k == 0 { 4 } else { 5 }); }
        self.c0 = (self.c0 << 1) | bit; self.bpos += 1;
        if self.bpos == 8 { self.on_byte_end((self.c0 & 0xFF) as u8); }
    }
}

fn compress_cm_inner(data: &[u8], magic: &[u8; 4], ver: u8) -> Result<Vec<u8>, String> {
    let orig_len = u32::try_from(data.len()).map_err(|_| "cm6/cm7/cm8 input exceeds 4 GiB")?;
    let mut m = Cm6Model::new_with_lm(data.len(), ver);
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
    out.extend_from_slice(magic);
    out.extend_from_slice(&orig_len.to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Encodes one block using deterministic integer Tipiti-CM6 (`CM6\0`, Q12 LM).
pub fn compress_cm6(data: &[u8]) -> Result<Vec<u8>, String> { compress_cm_inner(data, b"CM6\0", 6) }

/// Encodes one block using deterministic integer Tipiti-CM7 (`CM7\0`, Q20-EF 17b LM).
pub fn compress_cm7(data: &[u8]) -> Result<Vec<u8>, String> { compress_cm_inner(data, b"CM7\0", 7) }

/// Encodes one block using deterministic integer Tipiti-CM8 (`CM8\0`, Q20-EF 19b LM + BH22).
pub fn compress_cm8(data: &[u8]) -> Result<Vec<u8>, String> { compress_cm_inner(data, b"CM8\0", 8) }

/// Decodes a `CM6\0`, `CM7\0`, or `CM8\0` payload back to `expected_len` bytes.
pub fn decompress_cm6(payload: &[u8], expected_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < 8 { return Err("bad CM6/CM7/CM8 len".into()); }
    let ver = match &payload[..4] {
        b"CM6\0" => 6, b"CM7\0" => 7, b"CM8\0" => 8,
        _ => return Err("bad CM6/CM7/CM8 magic".into()),
    };
    let orig_len = u32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]) as usize;
    if orig_len != expected_len { return Err("CM6/CM7/CM8 len mismatch".into()); }
    let mut m = Cm6Model::new_with_lm(orig_len, ver);
    let mut rc = RcDec::new(&payload[8..]);
    let mut out = Vec::with_capacity(orig_len);
    for _ in 0..orig_len {
        let mut byte = 0u8;
        for s in (0..8).rev() {
            let p0 = (4096 - (m.predict() as u32).clamp(1, 4095)).clamp(1, 4095) as u16;
            let bit = u32::from(rc.dec_bit_p(p0));
            byte |= (bit as u8) << s;
            m.update(bit);
        }
        out.push(byte);
    }
    Ok(out)
}

