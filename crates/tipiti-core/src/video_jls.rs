// Fast 64-bit Golomb-Rice bitstream and LOCO-I / JPEG-LS intra plane coder.
pub const N_JLS_CTX: usize = 365;
const RUN_J: [u32; 16] = [0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 4, 5];

pub const QG_LUT: [i8; 511] = {
    let mut t = [0i8; 511];
    let mut i = 0;
    while i < 511 {
        let d = i as i32 - 255;
        t[i] = if d <= -21 { -4 } else if d <= -7 { -3 } else if d <= -3 { -2 }
            else if d < 0 { -1 } else if d == 0 { 0 } else if d < 3 { 1 }
            else if d < 7 { 2 } else if d < 21 { 3 } else { 4 };
        i += 1;
    }
    t
};

#[inline(always)]
pub fn zigzag_i8(e: i8) -> u8 {
    ((e << 1) ^ (e >> 7)) as u8
}

#[inline(always)]
pub fn unzigzag_u8(z: u8) -> i8 {
    ((z >> 1) as i8) ^ (-((z & 1) as i8))
}

#[inline(always)]
pub fn med3(a: i32, b: i32, c: i32) -> i32 {
    let (mn, mx) = (a.min(b), a.max(b));
    if c >= mx { mn } else if c <= mn { mx } else { a + b - c }
}

#[inline(always)]
pub fn intra_ctx(g1: i32, g2: i32, g3: i32) -> (usize, bool) {
    let mut q1 = i32::from(QG_LUT[(g1.clamp(-255, 255) + 255) as usize]);
    let mut q2 = i32::from(QG_LUT[(g2.clamp(-255, 255) + 255) as usize]);
    let mut q3 = i32::from(QG_LUT[(g3.clamp(-255, 255) + 255) as usize]);
    let mut flip = false;
    if q1 < 0 || (q1 == 0 && (q2 < 0 || (q2 == 0 && q3 < 0))) {
        q1 = -q1; q2 = -q2; q3 = -q3; flip = true;
    }
    ((q1 * 81 + q2 * 9 + q3) as usize, flip)
}

#[inline(always)]
pub fn jls_k(n: u32, a: u32) -> u32 {
    let mut k = 0u32;
    while (n << k) < a && k < 7 { k += 1; }
    k
}

#[inline(always)]
pub fn act_ctx16(act: u32) -> usize {
    if act == 0 { 0 } else if act <= 1 { 1 } else if act <= 2 { 2 } else if act <= 4 { 3 }
    else if act <= 7 { 4 } else if act <= 11 { 5 } else if act <= 16 { 6 } else if act <= 23 { 7 }
    else if act <= 33 { 8 } else if act <= 47 { 9 } else if act <= 67 { 10 } else if act <= 95 { 11 }
    else if act <= 135 { 12 } else if act <= 190 { 13 } else if act <= 270 { 14 } else { 15 }
}

pub struct BitW {
    buf: Vec<u8>,
    acc: u64,
    nbits: u32,
}

impl BitW {
    pub fn with_capacity(cap: usize) -> Self {
        Self { buf: Vec::with_capacity(cap), acc: 0, nbits: 0 }
    }

    #[inline(always)]
    pub fn put(&mut self, val: u64, bits: u32) {
        self.acc = (self.acc << bits) | (val & ((1u64 << bits) - 1));
        self.nbits += bits;
        if self.nbits >= 32 {
            self.nbits -= 32;
            self.buf.extend_from_slice(&((self.acc >> self.nbits) as u32).to_be_bytes());
        }
    }

    #[inline(always)]
    pub fn rice(&mut self, v: u32, k: u32) {
        let q = v >> k;
        if q < 15 {
            self.put((1u64 << k) | u64::from(v & ((1u32 << k) - 1)), q + 1 + k);
        } else {
            self.put(1u64, 16);
            self.put(u64::from(v), 8);
        }
    }

    #[inline(always)]
    pub fn run_len(&mut self, mut run: u32) {
        let mut idx = 0usize;
        while run >= (1u32 << RUN_J[idx]) {
            self.put(1, 1);
            run -= 1u32 << RUN_J[idx];
            if idx < 15 { idx += 1; }
        }
        self.put(u64::from(run), RUN_J[idx] + 1);
    }

    pub fn finish(mut self) -> Vec<u8> {
        if self.nbits > 0 {
            let out = (self.acc << (64 - self.nbits)).to_be_bytes();
            let nb = self.nbits.div_ceil(8) as usize;
            self.buf.extend_from_slice(&out[..nb]);
        }
        self.buf
    }
}

pub struct BitR<'a> {
    buf: &'a [u8],
    pos: usize,
    acc: u64,
    nbits: u32,
}

impl<'a> BitR<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        let mut r = Self { buf, pos: 0, acc: 0, nbits: 0 };
        r.refill();
        r
    }

    #[inline(always)]
    fn refill(&mut self) {
        while self.nbits <= 56 && self.pos < self.buf.len() {
            self.acc = (self.acc << 8) | u64::from(self.buf[self.pos]);
            self.pos += 1;
            self.nbits += 8;
        }
    }

    #[inline(always)]
    pub fn get_bit(&mut self) -> Result<u32, String> {
        if self.nbits == 0 { self.refill(); }
        if self.nbits == 0 { return Err("truncated V6 bitstream".into()); }
        self.nbits -= 1;
        Ok(((self.acc >> self.nbits) & 1) as u32)
    }

    #[inline(always)]
    pub fn get(&mut self, bits: u32) -> Result<u32, String> {
        if bits == 0 { return Ok(0); }
        if self.nbits < bits { self.refill(); }
        if self.nbits < bits { return Err("truncated V6 bitstream".into()); }
        self.nbits -= bits;
        Ok(((self.acc >> self.nbits) & ((1u64 << bits) - 1)) as u32)
    }

    #[inline(always)]
    pub fn rice(&mut self, k: u32) -> Result<u32, String> {
        if self.nbits < 24 { self.refill(); }
        if self.nbits == 0 { return Err("truncated V6 rice code".into()); }
        let top = self.acc << (64 - self.nbits);
        let q = top.leading_zeros();
        if q < 15 {
            let need = q + 1 + k;
            if self.nbits < need { return Err("truncated V6 rice code".into()); }
            self.nbits -= need;
            let rem = if k > 0 { ((self.acc >> self.nbits) & ((1u64 << k) - 1)) as u32 } else { 0 };
            Ok((q << k) | rem)
        } else {
            if self.nbits < 16 { return Err("truncated V6 rice escape".into()); }
            self.nbits -= 16;
            self.get(8)
        }
    }

    #[inline(always)]
    pub fn run_len(&mut self) -> Result<u32, String> {
        let (mut idx, mut run) = (0usize, 0u32);
        while self.get_bit()? == 1 {
            run = run.saturating_add(1u32 << RUN_J[idx]);
            if idx < 15 { idx += 1; }
        }
        Ok(run.saturating_add(self.get(RUN_J[idx])?))
    }
}

#[inline(always)]
pub fn jls_update(n: &mut u32, a: &mut u32, b: &mut i32, c: &mut i8, err: i32) {
    *b += err;
    *a += err.unsigned_abs();
    *n += 1;
    if *n >= 64 {
        *n = (*n >> 1).max(1);
        *a >>= 1;
        *b >>= 1;
    }
    let ni = *n as i32;
    if *b <= -ni {
        *b += ni;
        if *c > -128 { *c -= 1; }
        if *b <= -ni { *b = -ni + 1; }
    } else if *b > 0 {
        *b -= ni;
        *c = c.saturating_add(1);
        if *b > 0 { *b = 0; }
    }
}

/// Encodes one 8-bit plane losslessly with LOCO-I bias correction and run-mode Golomb-Rice.
pub fn enc_jls_plane(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut bw = BitW::with_capacity(src.len() / 2 + 64);
    let (mut n, mut a, mut b, mut c) = ([1u32; N_JLS_CTX], [4u32; N_JLS_CTX], [0i32; N_JLS_CTX], [0i8; N_JLS_CTX]);
    let (mut rn, mut ra) = ([1u32; 2], [4u32; 2]);
    for y in 0..h {
        let (row, prev, mut x) = (y * w, if y > 0 { (y - 1) * w } else { 0 }, 0usize);
        while x < w {
            let left = if x > 0 { i32::from(src[row + x - 1]) } else if y > 0 { i32::from(src[prev]) } else { 128 };
            let up = if y > 0 { i32::from(src[prev + x]) } else { left };
            let nw = if y > 0 && x > 0 { i32::from(src[prev + x - 1]) } else { up };
            let ne = if y > 0 && x + 1 < w { i32::from(src[prev + x + 1]) } else { up };
            let (g1, g2, g3) = (ne - up, up - nw, nw - left);
            if g1 == 0 && g2 == 0 && g3 == 0 {
                let target = left as u8;
                let mut run = 0u32;
                while x + (run as usize) < w && src[row + x + run as usize] == target { run += 1; }
                bw.run_len(run);
                x += run as usize;
                if x < w {
                    let rb = if y > 0 { i32::from(src[prev + x]) } else { left };
                    let ri = usize::from(left == rb);
                    let (pred, sign) = if ri == 1 { (left, 1) } else { (rb, if left > rb { -1 } else { 1 }) };
                    let err = (((i32::from(src[row + x]) - pred) * sign + 128) & 255) - 128;
                    let temp = if ri == 1 { ra[1] + (rn[1] >> 1) } else { ra[0] };
                    let z = u32::from(zigzag_i8(err as i8));
                    bw.rice(if ri == 1 { z.saturating_sub(1) } else { z }, jls_k(rn[ri], temp));
                    ra[ri] += (err.unsigned_abs() + 1) >> 1;
                    rn[ri] += 1;
                    if rn[ri] >= 64 { rn[ri] = (rn[ri] >> 1).max(1); ra[ri] >>= 1; }
                    x += 1;
                }
                continue;
            }
            let (ctx, flip) = intra_ctx(g1, g2, g3);
            let pred = (med3(left, up, nw) + if flip { -i32::from(c[ctx]) } else { i32::from(c[ctx]) }).clamp(0, 255);
            let mut err = i32::from(src[row + x].wrapping_sub(pred as u8) as i8);
            if flip && err != -128 { err = -err; }
            let k = jls_k(n[ctx], a[ctx]);
            let map = if k == 0 && 2 * b[ctx] <= -(n[ctx] as i32) {
                if err >= 0 { (2 * err + 1) as u32 } else { (-2 * (err + 1)) as u32 }
            } else { u32::from(zigzag_i8(err as i8)) };
            bw.rice(map, k);
            jls_update(&mut n[ctx], &mut a[ctx], &mut b[ctx], &mut c[ctx], err);
            x += 1;
        }
    }
    bw.finish()
}

/// Decodes one 8-bit plane encoded by `enc_jls_plane`.
pub fn dec_jls_plane(enc: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    let mut out = vec![0u8; w * h];
    dec_jls_plane_into(enc, w, h, &mut out, w)?;
    Ok(out)
}

/// Decodes one 8-bit LOCO-I plane directly into `out` with row stride `stride`.
pub fn dec_jls_plane_into(enc: &[u8], w: usize, h: usize, out: &mut [u8], stride: usize) -> Result<(), String> {
    let mut br = BitR::new(enc);
    let (mut n, mut a, mut b, mut c) = ([1u32; N_JLS_CTX], [4u32; N_JLS_CTX], [0i32; N_JLS_CTX], [0i8; N_JLS_CTX]);
    let (mut rn, mut ra) = ([1u32; 2], [4u32; 2]);
    for y in 0..h {
        let (row, prev, mut x) = (y * stride, if y > 0 { (y - 1) * stride } else { 0 }, 0usize);
        while x < w {
            let left = if x > 0 { i32::from(out[row + x - 1]) } else if y > 0 { i32::from(out[prev]) } else { 128 };
            let up = if y > 0 { i32::from(out[prev + x]) } else { left };
            let nw = if y > 0 && x > 0 { i32::from(out[prev + x - 1]) } else { up };
            let ne = if y > 0 && x + 1 < w { i32::from(out[prev + x + 1]) } else { up };
            let (g1, g2, g3) = (ne - up, up - nw, nw - left);
            if g1 == 0 && g2 == 0 && g3 == 0 {
                let run = br.run_len()? as usize;
                let end = x.saturating_add(run).min(w);
                out[row + x..row + end].fill(left as u8);
                x = end;
                if x < w {
                    let rb = if y > 0 { i32::from(out[prev + x]) } else { left };
                    let ri = usize::from(left == rb);
                    let (pred, sign) = if ri == 1 { (left, 1) } else { (rb, if left > rb { -1 } else { 1 }) };
                    let temp = if ri == 1 { ra[1] + (rn[1] >> 1) } else { ra[0] };
                    let ev = br.rice(jls_k(rn[ri], temp))?;
                    let z = if ri == 1 { ev + 1 } else { ev };
                    let err = i32::from(unzigzag_u8(z as u8));
                    out[row + x] = (pred + err * sign).rem_euclid(256) as u8;
                    ra[ri] += (err.unsigned_abs() + 1) >> 1;
                    rn[ri] += 1;
                    if rn[ri] >= 64 { rn[ri] = (rn[ri] >> 1).max(1); ra[ri] >>= 1; }
                    x += 1;
                }
                continue;
            }
            let (ctx, flip) = intra_ctx(g1, g2, g3);
            let k = jls_k(n[ctx], a[ctx]);
            let map = br.rice(k)?;
            let err_o = if k == 0 && 2 * b[ctx] <= -(n[ctx] as i32) {
                if (map & 1) != 0 { (map >> 1) as i32 } else { -((map >> 1) as i32) - 1 }
            } else { i32::from(unzigzag_u8(map as u8)) };
            let err = if flip && err_o != -128 { -err_o } else { err_o };
            let pred = (med3(left, up, nw) + if flip { -i32::from(c[ctx]) } else { i32::from(c[ctx]) }).clamp(0, 255);
            out[row + x] = (pred as u8).wrapping_add(err as i8 as u8);
            jls_update(&mut n[ctx], &mut a[ctx], &mut b[ctx], &mut c[ctx], err_o);
            x += 1;
        }
    }
    Ok(())
}

pub struct JlsState {
    pub n: [u32; N_JLS_CTX],
    pub a: [u32; N_JLS_CTX],
    pub b: [i32; N_JLS_CTX],
    pub c: [i8; N_JLS_CTX],
}

impl Default for JlsState {
    fn default() -> Self { Self::new() }
}

impl JlsState {
    pub fn new() -> Self {
        Self { n: [1; N_JLS_CTX], a: [4; N_JLS_CTX], b: [0; N_JLS_CTX], c: [0; N_JLS_CTX] }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn enc_mb_intra(
    bw_w: &mut BitW, st: &mut JlsState, cur: &[u8], res_abs: &mut [u8],
    w: usize, bx: usize, by: usize, bw: usize, bh: usize,
) {
    let x_end = bx + bw;
    for ly in 0..bh {
        let (y, row) = (by + ly, (by + ly) * w);
        let prev = if y > 0 { (y - 1) * w } else { 0 };
        for lx in 0..bw {
            let x = bx + lx;
            let left = if x > 0 { i32::from(cur[row + x - 1]) } else if y > 0 { i32::from(cur[prev]) } else { 128 };
            let up = if y > 0 { i32::from(cur[prev + x]) } else { left };
            let nw = if y > 0 && x > 0 { i32::from(cur[prev + x - 1]) } else { up };
            let ne = if y > 0 && x + 1 < x_end { i32::from(cur[prev + x + 1]) } else { up };
            let (ctx, flip) = intra_ctx(ne - up, up - nw, nw - left);
            let pred = (med3(left, up, nw) + if flip { -i32::from(st.c[ctx]) } else { i32::from(st.c[ctx]) }).clamp(0, 255);
            let mut err = i32::from(cur[row + x].wrapping_sub(pred as u8) as i8);
            if flip && err != -128 { err = -err; }
            let k = jls_k(st.n[ctx], st.a[ctx]);
            let map = if k == 0 && 2 * st.b[ctx] <= -(st.n[ctx] as i32) {
                if err >= 0 { (2 * err + 1) as u32 } else { (-2 * (err + 1)) as u32 }
            } else { u32::from(zigzag_i8(err as i8)) };
            bw_w.rice(map, k);
            res_abs[row + x] = err.unsigned_abs().min(255) as u8;
            jls_update(&mut st.n[ctx], &mut st.a[ctx], &mut st.b[ctx], &mut st.c[ctx], err);
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn dec_mb_intra(
    br: &mut BitR<'_>, st: &mut JlsState, out: &mut [u8], res_abs: &mut [u8],
    w: usize, bx: usize, by: usize, bw: usize, bh: usize,
) -> Result<(), String> {
    let x_end = bx + bw;
    for ly in 0..bh {
        let (y, row) = (by + ly, (by + ly) * w);
        let prev = if y > 0 { (y - 1) * w } else { 0 };
        for lx in 0..bw {
            let x = bx + lx;
            let left = if x > 0 { i32::from(out[row + x - 1]) } else if y > 0 { i32::from(out[prev]) } else { 128 };
            let up = if y > 0 { i32::from(out[prev + x]) } else { left };
            let nw = if y > 0 && x > 0 { i32::from(out[prev + x - 1]) } else { up };
            let ne = if y > 0 && x + 1 < x_end { i32::from(out[prev + x + 1]) } else { up };
            let (ctx, flip) = intra_ctx(ne - up, up - nw, nw - left);
            let k = jls_k(st.n[ctx], st.a[ctx]);
            let map = br.rice(k)?;
            let err_o = if k == 0 && 2 * st.b[ctx] <= -(st.n[ctx] as i32) {
                if (map & 1) != 0 { (map >> 1) as i32 } else { -((map >> 1) as i32) - 1 }
            } else { i32::from(unzigzag_u8(map as u8)) };
            let err = if flip && err_o != -128 { -err_o } else { err_o };
            let pred = (med3(left, up, nw) + if flip { -i32::from(st.c[ctx]) } else { i32::from(st.c[ctx]) }).clamp(0, 255);
            out[row + x] = (pred as u8).wrapping_add(err as i8 as u8);
            res_abs[row + x] = err_o.unsigned_abs().min(255) as u8;
            jls_update(&mut st.n[ctx], &mut st.a[ctx], &mut st.b[ctx], &mut st.c[ctx], err_o);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jls_round_trip_flat_gradient_noise_odd() {
        for (w, h) in [(64, 48), (37, 29)] {
            let flat = vec![42u8; w * h];
            assert_eq!(dec_jls_plane(&enc_jls_plane(&flat, w, h), w, h).unwrap(), flat);
            let mut s = 0x55AA_1234u32;
            let noise: Vec<u8> = (0..w * h).map(|i| {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if (i / w) < 4 { 100 } else { (((i % w) * 3) as u8).wrapping_add((s >> 25) as u8) }
            }).collect();
            let enc = enc_jls_plane(&noise, w, h);
            assert_eq!(dec_jls_plane(&enc, w, h).unwrap(), noise);
        }
    }
}
