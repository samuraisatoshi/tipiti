// Border-padded reference planes, two-stage half-pel interpolation, and SIMD SAD/ME kernels.
#[cfg(target_arch = "aarch64")]
use std::arch::aarch64::*;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

pub const PAD: usize = 16;
pub const MAX_MV: i32 = 12;

fn copy_padded(src: &[u8], w: usize, h: usize) -> (usize, Vec<u8>) {
    let (rw, rh) = (w + 2 * PAD, h + 2 * PAD);
    let mut data = vec![0u8; rw * rh];
    for y in 0..h {
        let sr = &src[y * w..(y + 1) * w];
        let dr = &mut data[(y + PAD) * rw..(y + PAD + 1) * rw];
        dr[..PAD].fill(sr[0]);
        dr[PAD..PAD + w].copy_from_slice(sr);
        dr[PAD + w..].fill(sr[w - 1]);
    }
    let top = data[PAD * rw..(PAD + 1) * rw].to_vec();
    let bot = data[(PAD + h - 1) * rw..(PAD + h) * rw].to_vec();
    for y in 0..PAD {
        data[y * rw..(y + 1) * rw].copy_from_slice(&top);
        data[(PAD + h + y) * rw..(PAD + h + y + 1) * rw].copy_from_slice(&bot);
    }
    (rw, data)
}

#[inline(always)]
fn avg2(a: u8, b: u8) -> u8 {
    ((u16::from(a) + u16::from(b) + 1) >> 1) as u8
}

#[inline(always)]
fn avg4_twostage(a: u8, b: u8, c: u8, d: u8) -> u8 {
    avg2(avg2(a, b), avg2(c, d))
}

/// Single border-replicated reference plane for low-bandwidth decode motion compensation.
pub struct PaddedRef {
    pub w: usize,
    pub h: usize,
    pub rw: usize,
    pub data: Vec<u8>,
}

impl PaddedRef {
    pub fn build(src: &[u8], w: usize, h: usize) -> Self {
        let (rw, data) = copy_padded(src, w, h);
        Self { w, h, rw, data }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_mc_block(
        &self, bx: usize, by: usize, bw: usize, bh: usize, hx: i32, hy: i32, dst: &mut [u8; 256],
    ) {
        let ox = (bx as isize + PAD as isize + hx.div_euclid(2) as isize) as usize;
        let oy = (by as isize + PAD as isize + hy.div_euclid(2) as isize) as usize;
        let (fx, fy, rw) = (hx & 1, hy & 1, self.rw);
        match (fx, fy) {
            (0, 0) => {
                for ly in 0..bh {
                    let r = (oy + ly) * rw + ox;
                    dst[ly * 16..ly * 16 + bw].copy_from_slice(&self.data[r..r + bw]);
                }
            }
            (1, 0) => {
                for ly in 0..bh {
                    let r = (oy + ly) * rw + ox;
                    let out = &mut dst[ly * 16..ly * 16 + 16];
                    if bw == 16 && Self::fill_h10_simd(&self.data[r..], out) {
                        continue;
                    }
                    for lx in 0..bw {
                        out[lx] = avg2(self.data[r + lx], self.data[r + lx + 1]);
                    }
                }
            }
            (0, 1) => {
                for ly in 0..bh {
                    let (r0, r1) = ((oy + ly) * rw + ox, (oy + ly + 1) * rw + ox);
                    let out = &mut dst[ly * 16..ly * 16 + 16];
                    if bw == 16 && Self::fill_h01_simd(&self.data[r0..], &self.data[r1..], out) {
                        continue;
                    }
                    for lx in 0..bw {
                        out[lx] = avg2(self.data[r0 + lx], self.data[r1 + lx]);
                    }
                }
            }
            _ => {
                for ly in 0..bh {
                    let (r0, r1) = ((oy + ly) * rw + ox, (oy + ly + 1) * rw + ox);
                    let out = &mut dst[ly * 16..ly * 16 + 16];
                    if bw == 16 && Self::fill_h11_simd(&self.data[r0..], &self.data[r1..], out) {
                        continue;
                    }
                    for lx in 0..bw {
                        out[lx] = avg4_twostage(
                            self.data[r0 + lx], self.data[r0 + lx + 1],
                            self.data[r1 + lx], self.data[r1 + lx + 1],
                        );
                    }
                }
            }
        }
    }

    #[inline(always)]
    fn fill_h10_simd(r0: &[u8], out: &mut [u8]) -> bool {
        #[cfg(target_arch = "aarch64")]
        unsafe {
            let a = vld1q_u8(r0.as_ptr());
            let b = vld1q_u8(r0.as_ptr().add(1));
            vst1q_u8(out.as_mut_ptr(), vrhaddq_u8(a, b));
            true
        }
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let a = _mm_loadu_si128(r0.as_ptr() as *const __m128i);
            let b = _mm_loadu_si128(r0.as_ptr().add(1) as *const __m128i);
            _mm_storeu_si128(out.as_mut_ptr() as *mut __m128i, _mm_avg_epu8(a, b));
            return true;
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        { let _ = (r0, out); false }
    }

    #[inline(always)]
    fn fill_h01_simd(r0: &[u8], r1: &[u8], out: &mut [u8]) -> bool {
        #[cfg(target_arch = "aarch64")]
        unsafe {
            let a = vld1q_u8(r0.as_ptr());
            let c = vld1q_u8(r1.as_ptr());
            vst1q_u8(out.as_mut_ptr(), vrhaddq_u8(a, c));
            true
        }
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let a = _mm_loadu_si128(r0.as_ptr() as *const __m128i);
            let c = _mm_loadu_si128(r1.as_ptr() as *const __m128i);
            _mm_storeu_si128(out.as_mut_ptr() as *mut __m128i, _mm_avg_epu8(a, c));
            return true;
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        { let _ = (r0, r1, out); false }
    }

    #[inline(always)]
    fn fill_h11_simd(r0: &[u8], r1: &[u8], out: &mut [u8]) -> bool {
        #[cfg(target_arch = "aarch64")]
        unsafe {
            let a = vld1q_u8(r0.as_ptr());
            let b = vld1q_u8(r0.as_ptr().add(1));
            let c = vld1q_u8(r1.as_ptr());
            let d = vld1q_u8(r1.as_ptr().add(1));
            vst1q_u8(out.as_mut_ptr(), vrhaddq_u8(vrhaddq_u8(a, b), vrhaddq_u8(c, d)));
            true
        }
        #[cfg(target_arch = "x86_64")]
        unsafe {
            let a = _mm_loadu_si128(r0.as_ptr() as *const __m128i);
            let b = _mm_loadu_si128(r0.as_ptr().add(1) as *const __m128i);
            let c = _mm_loadu_si128(r1.as_ptr() as *const __m128i);
            let d = _mm_loadu_si128(r1.as_ptr().add(1) as *const __m128i);
            let ab = _mm_avg_epu8(a, b);
            let cd = _mm_avg_epu8(c, d);
            _mm_storeu_si128(out.as_mut_ptr() as *mut __m128i, _mm_avg_epu8(ab, cd));
            return true;
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        { let _ = (r0, r1, out); false }
    }
}

/// Precomputed 4-phase padded half-pel planes for fast motion estimation during encode.
pub struct HpelRef {
    pub w: usize,
    pub h: usize,
    pub rw: usize,
    pub h00: Vec<u8>,
    pub h10: Vec<u8>,
    pub h01: Vec<u8>,
    pub h11: Vec<u8>,
}

impl HpelRef {
    pub fn build(src: &[u8], w: usize, h: usize) -> Self {
        let (rw, h00) = copy_padded(src, w, h);
        let rh = h + 2 * PAD;
        let sz = rw * rh;
        let (mut h10, mut h01, mut h11) = (vec![0u8; sz], vec![0u8; sz], vec![0u8; sz]);
        for y in 0..(rh - 1) {
            let (r0, r1, mut x) = (y * rw, (y + 1) * rw, 0usize);
            #[cfg(target_arch = "aarch64")]
            unsafe {
                while x + 16 < rw {
                    let a = vld1q_u8(h00.as_ptr().add(r0 + x));
                    let b = vld1q_u8(h00.as_ptr().add(r0 + x + 1));
                    let c = vld1q_u8(h00.as_ptr().add(r1 + x));
                    let d = vld1q_u8(h00.as_ptr().add(r1 + x + 1));
                    let v10 = vrhaddq_u8(a, b);
                    let v01 = vrhaddq_u8(a, c);
                    let v11 = vrhaddq_u8(v10, vrhaddq_u8(c, d));
                    vst1q_u8(h10.as_mut_ptr().add(r0 + x), v10);
                    vst1q_u8(h01.as_mut_ptr().add(r0 + x), v01);
                    vst1q_u8(h11.as_mut_ptr().add(r0 + x), v11);
                    x += 16;
                }
            }
            #[cfg(target_arch = "x86_64")]
            unsafe {
                while x + 16 < rw {
                    let a = _mm_loadu_si128(h00.as_ptr().add(r0 + x) as *const __m128i);
                    let b = _mm_loadu_si128(h00.as_ptr().add(r0 + x + 1) as *const __m128i);
                    let c = _mm_loadu_si128(h00.as_ptr().add(r1 + x) as *const __m128i);
                    let d = _mm_loadu_si128(h00.as_ptr().add(r1 + x + 1) as *const __m128i);
                    let v10 = _mm_avg_epu8(a, b);
                    let v01 = _mm_avg_epu8(a, c);
                    let v11 = _mm_avg_epu8(v10, _mm_avg_epu8(c, d));
                    _mm_storeu_si128(h10.as_mut_ptr().add(r0 + x) as *mut __m128i, v10);
                    _mm_storeu_si128(h01.as_mut_ptr().add(r0 + x) as *mut __m128i, v01);
                    _mm_storeu_si128(h11.as_mut_ptr().add(r0 + x) as *mut __m128i, v11);
                    x += 16;
                }
            }
            while x + 1 < rw {
                let (a, b) = (h00[r0 + x], h00[r0 + x + 1]);
                let (c, d) = (h00[r1 + x], h00[r1 + x + 1]);
                let v10 = avg2(a, b);
                h10[r0 + x] = v10;
                h01[r0 + x] = avg2(a, c);
                h11[r0 + x] = avg2(v10, avg2(c, d));
                x += 1;
            }
        }
        Self { w, h, rw, h00, h10, h01, h11 }
    }

    #[inline(always)]
    pub fn plane(&self, hx: i32, hy: i32) -> (&[u8], isize, isize) {
        let p = match (hx & 1, hy & 1) {
            (0, 0) => &self.h00,
            (1, 0) => &self.h10,
            (0, 1) => &self.h01,
            _ => &self.h11,
        };
        (p, hx.div_euclid(2) as isize, hy.div_euclid(2) as isize)
    }
}

#[allow(clippy::too_many_arguments)]
#[inline(always)]
pub fn sad_16x16(
    cur: &[u8], cw: usize, bx: usize, by: usize, rp: &[u8], rw: usize, rx: usize, ry: usize,
) -> u32 {
    #[cfg(target_arch = "aarch64")]
    unsafe {
        let mut acc = vdupq_n_u16(0);
        let mut cp = cur.as_ptr().add(by * cw + bx);
        let mut rptr = rp.as_ptr().add(ry * rw + rx);
        for _ in 0..16 {
            acc = vpadalq_u8(acc, vabdq_u8(vld1q_u8(cp), vld1q_u8(rptr)));
            cp = cp.add(cw);
            rptr = rptr.add(rw);
        }
        vaddlvq_u16(acc)
    }
    #[cfg(target_arch = "x86_64")]
    unsafe {
        let mut acc = _mm_setzero_si128();
        let mut cp = cur.as_ptr().add(by * cw + bx);
        let mut rptr = rp.as_ptr().add(ry * rw + rx);
        for _ in 0..16 {
            let a = _mm_loadu_si128(cp as *const __m128i);
            let b = _mm_loadu_si128(rptr as *const __m128i);
            acc = _mm_add_epi64(acc, _mm_sad_epu8(a, b));
            cp = cp.add(cw);
            rptr = rptr.add(rw);
        }
        let hi = _mm_unpackhi_epi64(acc, acc);
        return _mm_cvtsi128_si32(_mm_add_epi64(acc, hi)) as u32;
    }
    #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
    {
        sad_16x16_scalar(cur, cw, bx, by, rp, rw, rx, ry)
    }
}

#[allow(clippy::too_many_arguments)]
#[cfg(any(test, not(any(target_arch = "aarch64", target_arch = "x86_64"))))]
fn sad_16x16_scalar(
    cur: &[u8], cw: usize, bx: usize, by: usize, rp: &[u8], rw: usize, rx: usize, ry: usize,
) -> u32 {
    let mut s = 0u32;
    for y in 0..16 {
        let cr = &cur[(by + y) * cw + bx..(by + y) * cw + bx + 16];
        let rr = &rp[(ry + y) * rw + rx..(ry + y) * rw + rx + 16];
        for i in 0..16 {
            s += u32::from(cr[i].abs_diff(rr[i]));
        }
    }
    s
}

#[inline(always)]
pub fn mv_pred_16(mvs: &[[i16; 2]], nbx: usize, mx: usize, my: usize) -> (i32, i32) {
    let a = if mx > 0 { mvs[my * nbx + mx - 1] } else { [0, 0] };
    let b = if my > 0 { mvs[(my - 1) * nbx + mx] } else { a };
    let c = if my > 0 && mx + 1 < nbx { mvs[(my - 1) * nbx + mx + 1] } else { b };
    let med = |x: i32, y: i32, z: i32| x.max(y).min(z).max(x.min(y));
    (med(a[0].into(), b[0].into(), c[0].into()), med(a[1].into(), b[1].into(), c[1].into()))
}

#[inline(always)]
fn mv_cost(dx: i32, dy: i32) -> u32 {
    let c = |d: i32| if d == 0 { 1 } else { 2 + 2 * (32 - d.unsigned_abs().leading_zeros()) };
    (c(dx) + c(dy)) * 3
}

pub fn search_mv_16(
    cur: &[u8], w: usize, refs: &HpelRef, bx: usize, by: usize, pmhx: i32, pmhy: i32,
) -> (i32, i32, u32) {
    let rw = refs.rw;
    let ev = |ix: i32, iy: i32| -> u32 {
        let rx = (bx as isize + PAD as isize + ix as isize) as usize;
        let ry = (by as isize + PAD as isize + iy as isize) as usize;
        sad_16x16(cur, w, bx, by, &refs.h00, rw, rx, ry) + mv_cost(ix * 2 - pmhx, iy * 2 - pmhy)
    };
    let (mut bi, mut bj, mut best) = (0i32, 0i32, ev(0, 0));
    let (px, py) = ((pmhx / 2).clamp(-MAX_MV, MAX_MV), (pmhy / 2).clamp(-MAX_MV, MAX_MV));
    if (px, py) != (0, 0) {
        let c = ev(px, py);
        if c < best { best = c; bi = px; bj = py; }
    }
    for _ in 0..8 {
        let mut imp = false;
        for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (nx, ny) = (bi + dx, bj + dy);
            if nx.abs() > MAX_MV || ny.abs() > MAX_MV { continue; }
            let c = ev(nx, ny);
            if c < best { best = c; bi = nx; bj = ny; imp = true; }
        }
        if !imp { break; }
    }
    let (mut bhx, mut bhy) = (bi * 2, bj * 2);
    let eval_hp = |hx: i32, hy: i32| -> u32 {
        let (p, ox, oy) = refs.plane(hx, hy);
        let rx = (bx as isize + PAD as isize + ox) as usize;
        let ry = (by as isize + PAD as isize + oy) as usize;
        sad_16x16(cur, w, bx, by, p, rw, rx, ry)
    };
    let mut best_hp = eval_hp(bhx, bhy) + mv_cost(bhx - pmhx, bhy - pmhy);
    for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (-1, -1), (1, -1), (-1, 1), (1, 1)] {
        let (nx, ny) = (bi * 2 + dx, bj * 2 + dy);
        let c = eval_hp(nx, ny) + mv_cost(nx - pmhx, ny - pmhy);
        if c < best_hp { best_hp = c; bhx = nx; bhy = ny; }
    }
    (bhx, bhy, eval_hp(bhx, bhy))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rand_frame(w: usize, h: usize, seed: u32) -> Vec<u8> {
        let mut s = seed;
        (0..w * h).map(|_| {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (s >> 24) as u8
        }).collect()
    }

    #[test]
    fn hpel_and_padded_ref_and_sad_parity() {
        for (w, h) in [(64, 48), (72, 52)] {
            let f0 = rand_frame(w, h, 0xA1B2_C3D4);
            let f1 = rand_frame(w, h, 0x1357_2468);
            let hp = HpelRef::build(&f0, w, h);
            let pr = PaddedRef::build(&f0, w, h);
            let mut blk = [0u8; 256];
            for hx in [-5, -1, 0, 1, 2, 7] {
                for hy in [-3, -1, 0, 1, 4, 5] {
                    let (bw, bh) = (16usize.min(w - 16), 16usize.min(h - 16));
                    pr.fill_mc_block(16, 16, bw, bh, hx, hy, &mut blk);
                    let (p, ox, oy) = hp.plane(hx, hy);
                    let rx = (16isize + PAD as isize + ox) as usize;
                    let ry = (16isize + PAD as isize + oy) as usize;
                    for ly in 0..bh {
                        for lx in 0..bw {
                            assert_eq!(blk[ly * 16 + lx], p[(ry + ly) * hp.rw + rx + lx]);
                        }
                    }
                    let s_simd = sad_16x16(&f1, w, 16, 16, p, hp.rw, rx, ry);
                    let s_scal = sad_16x16_scalar(&f1, w, 16, 16, p, hp.rw, rx, ry);
                    assert_eq!(s_simd, s_scal);
                }
            }
            pr.fill_mc_block(0, 0, 8, 8, -1, -1, &mut blk);
            let (p, ox, oy) = hp.plane(-1, -1);
            let rx = (PAD as isize + ox) as usize;
            let ry = (PAD as isize + oy) as usize;
            for ly in 0..8 {
                for lx in 0..8 {
                    assert_eq!(blk[ly * 16 + lx], p[(ry + ly) * hp.rw + rx + lx]);
                }
            }
        }
    }
}
