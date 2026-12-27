// Bounded MSB-first bit I/O and partitioned Golomb-Rice coding for auto/pcm v2.
// Pure std, zero panics on untrusted input; design aligned with IETF CELLAR RFC 9639.

pub const MAX_PART_ORDER: u32 = 4;
pub const MIN_PART_SAMPLES: usize = 16;
pub const MAX_RICE_K: u32 = 24;
pub const MAX_UNARY_Q: u32 = 64;
pub const RICE_ESC_K: u32 = 31;
pub const MAX_RAW_BITS: u32 = 34;

#[inline]
pub fn zigzag_enc(r: i64) -> u64 {
    ((r << 1) ^ (r >> 63)) as u64
}

#[inline]
pub fn zigzag_dec(u: u64) -> i64 {
    ((u >> 1) as i64) ^ (-((u & 1) as i64))
}

#[derive(Default)]
pub struct BitWriter {
    buf: Vec<u8>,
    acc: u64,
    bits: u32,
}

impl BitWriter {
    pub fn with_capacity(bytes: usize) -> Self {
        Self { buf: Vec::with_capacity(bytes), acc: 0, bits: 0 }
    }

    pub fn bit_len(&self) -> usize {
        self.buf.len() * 8 + self.bits as usize
    }

    pub fn clear(&mut self) {
        self.buf.clear();
        self.acc = 0;
        self.bits = 0;
    }

    pub fn write_bits(&mut self, val: u64, n: u32) {
        if n == 0 {
            return;
        }
        let mut rem = n.min(64);
        while rem > 0 {
            let take = rem.min(32);
            let shift = rem - take;
            let mask = if take == 32 { u32::MAX as u64 } else { (1u64 << take) - 1 };
            let chunk = (val >> shift) & mask;
            self.acc = (self.acc << take) | chunk;
            self.bits += take;
            while self.bits >= 8 {
                self.bits -= 8;
                self.buf.push(((self.acc >> self.bits) & 0xFF) as u8);
            }
            rem -= take;
        }
    }

    pub fn write_signed(&mut self, val: i64, n: u32) {
        let mask = if n >= 64 { u64::MAX } else { (1u64 << n) - 1 };
        self.write_bits((val as u64) & mask, n);
    }

    pub fn write_unary_zeros(&mut self, mut q: u32) {
        while q >= 32 {
            self.write_bits(0, 32);
            q -= 32;
        }
        if q > 0 {
            self.write_bits(0, q);
        }
        self.write_bits(1, 1);
    }

    pub fn append_writer(&mut self, other: &BitWriter) {
        for &b in &other.buf {
            self.write_bits(u64::from(b), 8);
        }
        if other.bits > 0 {
            let mask = (1u64 << other.bits) - 1;
            self.write_bits(other.acc & mask, other.bits);
        }
    }

    pub fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 {
            let last = ((self.acc << (8 - self.bits)) & 0xFF) as u8;
            self.buf.push(last);
            self.bits = 0;
            self.acc = 0;
        }
        self.buf
    }
}

pub struct BitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_pos: u8,
}

impl<'a> BitReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, byte_pos: 0, bit_pos: 0 }
    }


    pub fn read_bits(&mut self, n: u32) -> Result<u64, String> {
        if n == 0 {
            return Ok(0);
        }
        if n > 64 {
            return Err("bit read exceeds 64 bits".into());
        }
        let mut out = 0u64;
        let mut rem = n;
        while rem > 0 {
            if self.byte_pos >= self.data.len() {
                return Err("truncated pcm bitstream".into());
            }
            let avail = 8 - u32::from(self.bit_pos);
            let take = rem.min(avail);
            let cur = u64::from(self.data[self.byte_pos]);
            let chunk = (cur >> (avail - take)) & ((1u64 << take) - 1);
            out = (out << take) | chunk;
            self.bit_pos += take as u8;
            if self.bit_pos == 8 {
                self.bit_pos = 0;
                self.byte_pos += 1;
            }
            rem -= take;
        }
        Ok(out)
    }

    pub fn read_signed(&mut self, n: u32) -> Result<i64, String> {
        if n == 0 || n > 64 {
            return Err("invalid signed bit width".into());
        }
        let v = self.read_bits(n)?;
        let shift = 64 - n;
        Ok(((v << shift) as i64) >> shift)
    }

    pub fn read_unary_zeros(&mut self, max_q: u32) -> Result<u32, String> {
        let mut q = 0u32;
        loop {
            let bit = self.read_bits(1)?;
            if bit == 1 {
                return Ok(q);
            }
            q += 1;
            if q >= max_q {
                return Err("rice unary quotient exceeds cap".into());
            }
        }
    }

    pub fn finish_checked(mut self) -> Result<(), String> {
        if self.bit_pos > 0 {
            let rem = 8 - u32::from(self.bit_pos);
            let pad = self.read_bits(rem)?;
            if pad != 0 {
                return Err("non-zero padding bits in pcm bitstream".into());
            }
        }
        if self.byte_pos != self.data.len() {
            return Err("trailing bytes in pcm bitstream".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct PartPlan {
    param: u32,
    raw_w: u32,
    bits: usize,
}

fn plan_partition(zz: &[u64]) -> Result<PartPlan, String> {
    let mut max_u = 0u64;
    let mut sum_u = 0u128;
    for &u in zz {
        if u > max_u {
            max_u = u;
        }
        sum_u += u128::from(u);
    }
    let raw_w = if max_u == 0 { 0 } else { 64 - max_u.leading_zeros() };
    if raw_w > MAX_RAW_BITS {
        return Err("pcm residual exceeds raw bit cap".into());
    }
    let esc_bits = 5usize + 6 + zz.len().saturating_mul(raw_w as usize);
    let mut best = PartPlan { param: RICE_ESC_K, raw_w, bits: esc_bits };
    if max_u == 0 || zz.is_empty() {
        return Ok(best);
    }
    let mean = (sum_u / zz.len() as u128) as u64;
    let k0 = if mean == 0 { 0 } else { (63 - mean.leading_zeros()).min(MAX_RICE_K) };
    let k_min_q = raw_w.saturating_sub(6);
    if k_min_q > MAX_RICE_K {
        return Ok(best);
    }
    let lo = k0.saturating_sub(2).max(k_min_q);
    let hi = k0.saturating_add(2).max(k_min_q).min(MAX_RICE_K);
    for k in lo..=hi {
        if (max_u >> k) >= u64::from(MAX_UNARY_Q) {
            continue;
        }
        let mut bits = 5usize;
        for &u in zz {
            bits = bits.saturating_add(((u >> k) as usize) + 1 + k as usize);
        }
        if bits < best.bits {
            best = PartPlan { param: k, raw_w, bits };
        }
    }
    Ok(best)
}

pub fn estimate_rice_bits(residuals: &[i64]) -> Result<usize, String> {
    let zz: Vec<u64> = residuals.iter().map(|&r| zigzag_enc(r)).collect();
    let (_, _, bits) = select_best_partitioning(&zz)?;
    Ok(bits)
}

fn select_best_partitioning(zz: &[u64]) -> Result<(u32, Vec<PartPlan>, usize), String> {
    let n = zz.len();
    let mut best_p = 0u32;
    let mut best_plans = Vec::new();
    let mut best_bits = usize::MAX;
    for p in 0..=MAX_PART_ORDER {
        let parts = 1usize << p;
        if p > 0 && n < parts * MIN_PART_SAMPLES {
            break;
        }
        let mut plans = Vec::with_capacity(parts);
        let mut total = 3usize;
        for i in 0..parts {
            let start = i * n / parts;
            let end = (i + 1) * n / parts;
            let plan = plan_partition(&zz[start..end])?;
            total = total.saturating_add(plan.bits);
            plans.push(plan);
        }
        if total < best_bits {
            best_bits = total;
            best_p = p;
            best_plans = plans;
        }
    }
    Ok((best_p, best_plans, best_bits))
}

pub fn write_partitioned_rice(bw: &mut BitWriter, residuals: &[i64]) -> Result<(), String> {
    let zz: Vec<u64> = residuals.iter().map(|&r| zigzag_enc(r)).collect();
    let (p, plans, _) = select_best_partitioning(&zz)?;
    let parts = 1usize << p;
    let n = zz.len();
    bw.write_bits(u64::from(p), 3);
    for (i, plan) in plans.iter().enumerate() {
        let start = i * n / parts;
        let end = (i + 1) * n / parts;
        bw.write_bits(u64::from(plan.param), 5);
        if plan.param == RICE_ESC_K {
            bw.write_bits(u64::from(plan.raw_w), 6);
            if plan.raw_w > 0 {
                for &u in &zz[start..end] {
                    bw.write_bits(u, plan.raw_w);
                }
            }
        } else {
            let k = plan.param;
            let rmask = if k == 0 { 0 } else { (1u64 << k) - 1 };
            for &u in &zz[start..end] {
                bw.write_unary_zeros((u >> k) as u32);
                bw.write_bits(u & rmask, k);
            }
        }
    }
    Ok(())
}

pub fn read_partitioned_rice(br: &mut BitReader<'_>, nres: usize) -> Result<Vec<i64>, String> {
    let p = br.read_bits(3)? as u32;
    if p > MAX_PART_ORDER {
        return Err("invalid rice partition order".into());
    }
    let parts = 1usize << p;
    if p > 0 && nres < parts * MIN_PART_SAMPLES {
        return Err("rice partition order too high for frame".into());
    }
    let mut out = Vec::with_capacity(nres);
    for i in 0..parts {
        let start = i * nres / parts;
        let end = (i + 1) * nres / parts;
        let param = br.read_bits(5)? as u32;
        if param == RICE_ESC_K {
            let raw_w = br.read_bits(6)? as u32;
            if raw_w > MAX_RAW_BITS {
                return Err("rice escape bit width exceeds cap".into());
            }
            for _ in start..end {
                let u = if raw_w == 0 { 0 } else { br.read_bits(raw_w)? };
                out.push(zigzag_dec(u));
            }
        } else if param <= MAX_RICE_K {
            for _ in start..end {
                let q = br.read_unary_zeros(MAX_UNARY_Q)?;
                let r = br.read_bits(param)?;
                let u = (u64::from(q) << param) | r;
                out.push(zigzag_dec(u));
            }
        } else {
            return Err("invalid rice parameter".into());
        }
    }
    Ok(out)
}
