// Carry-safe 32-bit LZMA-style adaptive binary Range Coder with fast-start shifts.
pub const RC_TOP: u32 = 1 << 24;
pub const RC_PROB_BITS: u32 = 12;
pub const RC_PROB_TOT: u32 = 1 << RC_PROB_BITS;
pub const RC_PROB_INIT: u16 = (RC_PROB_TOT >> 1) as u16;
pub const N_SYM_STATES: usize = 20;

#[inline]
fn shift_from_cnt(cnt: u8) -> u32 {
    if cnt < 4 { 2 } else if cnt < 16 { 3 } else if cnt < 64 { 4 } else { 5 }
}

pub struct RcEnc {
    pub buf: Vec<u8>,
    low: u64,
    range: u32,
    cache: u8,
    cache_size: u32,
}

impl RcEnc {
    pub fn with_capacity(cap: usize) -> Self {
        Self { buf: Vec::with_capacity(cap), low: 0, range: u32::MAX, cache: 0, cache_size: 1 }
    }

    #[inline]
    fn shift_low(&mut self) {
        let low_hi = (self.low >> 32) as u32;
        if (self.low as u32) < 0xFF00_0000 || low_hi != 0 {
            let mut temp = self.cache;
            loop {
                self.buf.push(temp.wrapping_add(low_hi as u8));
                temp = 0xFF;
                self.cache_size -= 1;
                if self.cache_size == 0 {
                    break;
                }
            }
            self.cache = ((self.low as u32) >> 24) as u8;
        }
        self.cache_size += 1;
        self.low = ((self.low as u32) << 8) as u64;
    }

    #[inline]
    pub fn enc_bit_f(&mut self, prob: &mut u16, cnt: &mut u8, bit: bool) {
        let mut p = u32::from(*prob);
        let c = *cnt;
        let sh = shift_from_cnt(c);
        let bound = (self.range >> RC_PROB_BITS) * p;
        if !bit {
            self.range = bound;
            p += (RC_PROB_TOT - p) >> sh;
        } else {
            self.low += u64::from(bound);
            self.range -= bound;
            p -= p >> sh;
        }
        *prob = p.clamp(1, RC_PROB_TOT - 1) as u16;
        if c < 64 {
            *cnt = c + 1;
        }
        while self.range < RC_TOP {
            self.range <<= 8;
            self.shift_low();
        }
    }

    #[inline]
    pub fn enc_bit_raw(&mut self, bit: bool) {
        self.range >>= 1;
        if bit {
            self.low += u64::from(self.range);
        }
        while self.range < RC_TOP {
            self.range <<= 8;
            self.shift_low();
        }
    }

    #[inline]
    pub fn enc_freq(&mut self, cum: u32, freq: u32, tot: u32) {
        let r = self.range / tot;
        self.low += u64::from(r) * u64::from(cum);
        self.range = r * freq;
        while self.range < RC_TOP {
            self.range <<= 8;
            self.shift_low();
        }
    }

    #[inline]
    pub fn enc_sym_f(&mut self, st: &mut [u16], cnt: &mut [u8], err: i32) {
        if err == 0 {
            self.enc_bit_f(&mut st[0], &mut cnt[0], false);
            return;
        }
        self.enc_bit_f(&mut st[0], &mut cnt[0], true);
        let neg = err < 0;
        self.enc_bit_f(&mut st[1], &mut cnt[1], neg);
        let mag = err.unsigned_abs();
        let l2 = (31 - mag.leading_zeros()) as usize;
        for k in 0..l2 {
            self.enc_bit_f(&mut st[2 + k], &mut cnt[2 + k], true);
        }
        if l2 < 7 {
            self.enc_bit_f(&mut st[2 + l2], &mut cnt[2 + l2], false);
            for b in (0..l2).rev() {
                let bit = ((mag >> b) & 1) != 0;
                if b == l2 - 1 {
                    self.enc_bit_f(&mut st[9 + l2], &mut cnt[9 + l2], bit);
                } else if l2 <= 4 && b == l2 - 2 {
                    self.enc_bit_f(&mut st[16 + (l2 - 2)], &mut cnt[16 + (l2 - 2)], bit);
                } else {
                    self.enc_bit_raw(bit);
                }
            }
        }
    }

    #[inline]
    pub fn enc_mv_f(&mut self, st: &mut [u16], cnt: &mut [u8], d: i32) {
        if d == 0 {
            self.enc_bit_f(&mut st[0], &mut cnt[0], false);
            return;
        }
        self.enc_bit_f(&mut st[0], &mut cnt[0], true);
        let neg = d < 0;
        self.enc_bit_f(&mut st[1], &mut cnt[1], neg);
        let mag = d.unsigned_abs();
        let l2 = ((31 - mag.leading_zeros()) as usize).min(7);
        for k in 0..l2 {
            self.enc_bit_f(&mut st[2 + k], &mut cnt[2 + k], true);
        }
        self.enc_bit_f(&mut st[2 + l2], &mut cnt[2 + l2], false);
        for b in (0..l2).rev() {
            self.enc_bit_raw(((mag >> b) & 1) != 0);
        }
    }

    pub fn finish(mut self) -> Vec<u8> {
        for _ in 0..5 {
            self.shift_low();
        }
        self.buf
    }
}

pub struct RcDec<'a> {
    buf: &'a [u8],
    pos: usize,
    code: u32,
    range: u32,
}

impl<'a> RcDec<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        let mut rc = Self { buf, pos: 0, code: 0, range: u32::MAX };
        for _ in 0..5 {
            let b = rc.next_byte();
            rc.code = (rc.code << 8) | u32::from(b);
        }
        rc
    }

    #[inline]
    fn next_byte(&mut self) -> u8 {
        if self.pos < self.buf.len() {
            let b = self.buf[self.pos];
            self.pos += 1;
            b
        } else {
            0
        }
    }

    #[inline]
    pub fn dec_bit_f(&mut self, prob: &mut u16, cnt: &mut u8) -> bool {
        let mut p = u32::from(*prob);
        let c = *cnt;
        let sh = shift_from_cnt(c);
        let bound = (self.range >> RC_PROB_BITS) * p;
        let bit = if self.code < bound {
            self.range = bound;
            p += (RC_PROB_TOT - p) >> sh;
            false
        } else {
            self.code -= bound;
            self.range -= bound;
            p -= p >> sh;
            true
        };
        *prob = p.clamp(1, RC_PROB_TOT - 1) as u16;
        if c < 64 {
            *cnt = c + 1;
        }
        while self.range < RC_TOP {
            let b = self.next_byte();
            self.code = (self.code << 8) | u32::from(b);
            self.range <<= 8;
        }
        bit
    }

    #[inline]
    pub fn dec_bit_raw(&mut self) -> bool {
        self.range >>= 1;
        let bit = if self.code >= self.range {
            self.code -= self.range;
            true
        } else {
            false
        };
        while self.range < RC_TOP {
            let b = self.next_byte();
            self.code = (self.code << 8) | u32::from(b);
            self.range <<= 8;
        }
        bit
    }

    #[inline]
    pub fn dec_target(&self, tot: u32) -> u32 {
        let r = self.range / tot;
        if r == 0 { return tot - 1; }
        (self.code / r).min(tot - 1)
    }

    #[inline]
    pub fn dec_consume(&mut self, cum: u32, freq: u32, tot: u32) {
        let r = self.range / tot;
        self.code = self.code.wrapping_sub(r * cum);
        self.range = r * freq;
        while self.range < RC_TOP {
            let b = self.next_byte();
            self.code = (self.code << 8) | u32::from(b);
            self.range <<= 8;
        }
    }

    #[inline]
    pub fn dec_sym_f(&mut self, st: &mut [u16], cnt: &mut [u8]) -> i32 {
        if !self.dec_bit_f(&mut st[0], &mut cnt[0]) {
            return 0;
        }
        let neg = self.dec_bit_f(&mut st[1], &mut cnt[1]);
        let mut l2 = 0usize;
        while l2 < 7 && self.dec_bit_f(&mut st[2 + l2], &mut cnt[2 + l2]) {
            l2 += 1;
        }
        let mag = if l2 == 7 {
            128i32
        } else {
            let mut m = 1i32 << l2;
            for b in (0..l2).rev() {
                let bit = if b == l2 - 1 {
                    self.dec_bit_f(&mut st[9 + l2], &mut cnt[9 + l2])
                } else if l2 <= 4 && b == l2 - 2 {
                    self.dec_bit_f(&mut st[16 + (l2 - 2)], &mut cnt[16 + (l2 - 2)])
                } else {
                    self.dec_bit_raw()
                };
                if bit {
                    m |= 1 << b;
                }
            }
            m
        };
        if neg { -mag } else { mag }
    }

    #[inline]
    pub fn dec_mv_f(&mut self, st: &mut [u16], cnt: &mut [u8]) -> i32 {
        if !self.dec_bit_f(&mut st[0], &mut cnt[0]) {
            return 0;
        }
        let neg = self.dec_bit_f(&mut st[1], &mut cnt[1]);
        let mut l2 = 0usize;
        while l2 < 7 && self.dec_bit_f(&mut st[2 + l2], &mut cnt[2 + l2]) {
            l2 += 1;
        }
        let mut mag = 1i32 << l2;
        for b in (0..l2).rev() {
            if self.dec_bit_raw() {
                mag |= 1 << b;
            }
        }
        if neg { -mag } else { mag }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exhaustive_symbols_skewed_bits_and_mv_round_trip() {
        let mut enc = RcEnc::with_capacity(2048);
        let (mut st_e, mut cnt_e) = ([RC_PROB_INIT; N_SYM_STATES], [0u8; N_SYM_STATES]);
        let (mut mv_e, mut mc_e) = ([RC_PROB_INIT; N_SYM_STATES], [0u8; N_SYM_STATES]);
        let (mut p_skew, mut c_skew) = (RC_PROB_INIT, 0u8);

        for e in -128..=127i32 {
            enc.enc_sym_f(&mut st_e, &mut cnt_e, e);
        }
        for i in 0..500u32 {
            enc.enc_bit_f(&mut p_skew, &mut c_skew, i % 17 == 0);
        }
        for d in -96..=96i32 {
            enc.enc_mv_f(&mut mv_e, &mut mc_e, d);
        }
        let bytes = enc.finish();

        let mut dec = RcDec::new(&bytes);
        let (mut st_d, mut cnt_d) = ([RC_PROB_INIT; N_SYM_STATES], [0u8; N_SYM_STATES]);
        let (mut mv_d, mut mc_d) = ([RC_PROB_INIT; N_SYM_STATES], [0u8; N_SYM_STATES]);
        let (mut pd_skew, mut cd_skew) = (RC_PROB_INIT, 0u8);

        for e in -128..=127i32 {
            assert_eq!(dec.dec_sym_f(&mut st_d, &mut cnt_d), e);
        }
        for i in 0..500u32 {
            assert_eq!(dec.dec_bit_f(&mut pd_skew, &mut cd_skew), i % 17 == 0);
        }
        for d in -96..=96i32 {
            assert_eq!(dec.dec_mv_f(&mut mv_d, &mut mc_d), d);
        }
    }
}
