// Carry-safe 32-bit adaptive binary Range Coder with explicit p12 support.
pub(crate) const RC_TOP: u32 = 1 << 24;
pub(crate) const RC_PROB_BITS: u32 = 12;
pub(crate) const RC_PROB_TOT: u32 = 1 << RC_PROB_BITS;
pub(crate) const RC_PROB_INIT: u16 = (RC_PROB_TOT >> 1) as u16;

pub(crate) struct RcEnc {
    pub(crate) buf: Vec<u8>,
    low: u64,
    range: u32,
    cache: u8,
    cache_size: u32,
}

impl RcEnc {
    pub(crate) fn with_capacity(cap: usize) -> Self {
        Self { buf: Vec::with_capacity(cap), low: 0, range: u32::MAX, cache: 0, cache_size: 1 }
    }

    #[inline(always)]
    fn shift_low(&mut self) {
        let low_hi = (self.low >> 32) as u32;
        if (self.low as u32) < 0xFF00_0000 || low_hi != 0 {
            let mut temp = self.cache;
            loop {
                self.buf.push(temp.wrapping_add(low_hi as u8));
                temp = 0xFF;
                self.cache_size = self.cache_size.saturating_sub(1);
                if self.cache_size == 0 { break; }
            }
            self.cache = ((self.low as u32) >> 24) as u8;
        }
        self.cache_size = self.cache_size.saturating_add(1);
        self.low = ((self.low as u32) << 8) as u64;
    }

    #[inline(always)]
    pub(crate) fn enc_bit_p(&mut self, p0: u16, bit: bool) {
        let p = u32::from(p0).clamp(1, RC_PROB_TOT - 1);
        let bound = (self.range >> RC_PROB_BITS) * p;
        if !bit {
            self.range = bound;
        } else {
            self.low += u64::from(bound);
            self.range -= bound;
        }
        while self.range < RC_TOP {
            self.range <<= 8;
            self.shift_low();
        }
    }

    #[inline(always)]
    pub(crate) fn enc_bit_adapt(&mut self, prob: &mut u16, shift: u32, bit: bool) {
        let mut p = u32::from(*prob);
        let bound = (self.range >> RC_PROB_BITS) * p;
        if !bit {
            self.range = bound;
            p += (RC_PROB_TOT - p) >> shift;
        } else {
            self.low += u64::from(bound);
            self.range -= bound;
            p -= p >> shift;
        }
        *prob = p.clamp(1, RC_PROB_TOT - 1) as u16;
        while self.range < RC_TOP {
            self.range <<= 8;
            self.shift_low();
        }
    }

    pub(crate) fn finish(mut self) -> Vec<u8> {
        for _ in 0..5 { self.shift_low(); }
        self.buf
    }
}

pub(crate) struct RcDec<'a> {
    buf: &'a [u8],
    pos: usize,
    code: u32,
    range: u32,
}

impl<'a> RcDec<'a> {
    pub(crate) fn new(buf: &'a [u8]) -> Self {
        let mut rc = Self { buf, pos: 0, code: 0, range: u32::MAX };
        for _ in 0..5 {
            let b = rc.next_byte();
            rc.code = (rc.code << 8) | u32::from(b);
        }
        rc
    }

    #[inline(always)]
    fn next_byte(&mut self) -> u8 {
        match self.buf.get(self.pos) {
            Some(&b) => { self.pos += 1; b }
            None => 0,
        }
    }

    #[inline(always)]
    pub(crate) fn dec_bit_p(&mut self, p0: u16) -> bool {
        let p = u32::from(p0).clamp(1, RC_PROB_TOT - 1);
        let bound = (self.range >> RC_PROB_BITS) * p;
        let bit = if self.code < bound {
            self.range = bound;
            false
        } else {
            self.code -= bound;
            self.range -= bound;
            true
        };
        while self.range < RC_TOP {
            let b = self.next_byte();
            self.code = (self.code << 8) | u32::from(b);
            self.range <<= 8;
        }
        bit
    }

    #[inline(always)]
    pub(crate) fn dec_bit_adapt(&mut self, prob: &mut u16, shift: u32) -> bool {
        let mut p = u32::from(*prob);
        let bound = (self.range >> RC_PROB_BITS) * p;
        let bit = if self.code < bound {
            self.range = bound;
            p += (RC_PROB_TOT - p) >> shift;
            false
        } else {
            self.code -= bound;
            self.range -= bound;
            p -= p >> shift;
            true
        };
        *prob = p.clamp(1, RC_PROB_TOT - 1) as u16;
        while self.range < RC_TOP {
            let b = self.next_byte();
            self.code = (self.code << 8) | u32::from(b);
            self.range <<= 8;
        }
        bit
    }
}

