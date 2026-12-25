// GOP-persistent video probability contexts, LOCO-I MED predictor, and intra coder.
use crate::range_coder::{N_SYM_STATES, RC_PROB_INIT, RcDec, RcEnc};

pub const NUM_INTRA_CTX: usize = 365;
pub const NUM_INTER_CTX: usize = 64;
pub const NUM_MV_CTX: usize = 4;

#[inline]
pub fn med3(w: i32, n: i32, nw: i32) -> i32 {
    let mn = w.min(n);
    let mx = w.max(n);
    if nw >= mx { mn } else if nw <= mn { mx } else { w + n - nw }
}

#[inline]
pub fn quant_grad(d: i32) -> i32 {
    if d <= -21 { -4 }
    else if d <= -7 { -3 }
    else if d <= -3 { -2 }
    else if d < 0 { -1 }
    else if d == 0 { 0 }
    else if d < 3 { 1 }
    else if d < 7 { 2 }
    else if d < 21 { 3 }
    else { 4 }
}

#[inline]
pub fn get_intra_ctx(g1: i32, g2: i32, g3: i32) -> (usize, bool) {
    let (mut q1, mut q2, mut q3) = (quant_grad(g1), quant_grad(g2), quant_grad(g3));
    let mut flip = false;
    if q1 < 0 || (q1 == 0 && (q2 < 0 || (q2 == 0 && q3 < 0))) {
        q1 = -q1;
        q2 = -q2;
        q3 = -q3;
        flip = true;
    }
    ((q1 * 81 + q2 * 9 + q3) as usize, flip)
}

#[inline]
pub fn quant_inter_act(act: i32) -> usize {
    if act == 0 { 0 }
    else if act == 1 { 1 }
    else if act == 2 { 2 }
    else if act <= 4 { 3 }
    else if act <= 7 { 4 }
    else if act <= 11 { 5 }
    else if act <= 16 { 6 }
    else if act <= 23 { 7 }
    else if act <= 33 { 8 }
    else if act <= 47 { 9 }
    else if act <= 67 { 10 }
    else if act <= 95 { 11 }
    else if act <= 135 { 12 }
    else if act <= 190 { 13 }
    else if act <= 270 { 14 }
    else { 15 }
}

#[inline]
#[allow(dead_code)]
pub fn bit_cost(mag: i32) -> i32 {
    if mag <= 0 {
        1
    } else {
        let e = mag.min(255) as u32;
        3 + 2 * (31 - e.leading_zeros() as i32)
    }
}

#[derive(Clone)]
pub struct BiasModel {
    pub n: [i16; NUM_INTRA_CTX],
    pub b: [i32; NUM_INTRA_CTX],
    pub c: [i8; NUM_INTRA_CTX],
}

impl Default for BiasModel {
    fn default() -> Self {
        Self::new()
    }
}

impl BiasModel {
    pub fn new() -> Self {
        Self { n: [1; NUM_INTRA_CTX], b: [0; NUM_INTRA_CTX], c: [0; NUM_INTRA_CTX] }
    }

    pub fn reset(&mut self) {
        self.n.fill(1);
        self.b.fill(0);
        self.c.fill(0);
    }

    #[inline]
    pub fn update(&mut self, ctx: usize, err_o: i32) {
        let mut b = self.b[ctx] + err_o;
        let mut n = self.n[ctx] + 1;
        let mut c = self.c[ctx];
        if n >= 64 {
            n >>= 1;
            b >>= 1;
            if n < 1 { n = 1; }
        }
        let ni = i32::from(n);
        if b <= -ni {
            b += ni;
            if c > -128 { c -= 1; }
            if b <= -ni { b = -ni + 1; }
        } else if b > 0 {
            b -= ni;
            c = c.saturating_add(1);
            if b > 0 { b = 0; }
        }
        self.n[ctx] = n;
        self.b[ctx] = b;
        self.c[ctx] = c;
    }
}

#[derive(Clone)]
pub struct VeCtx {
    pub intra_st_y: Box<[u16; NUM_INTRA_CTX * N_SYM_STATES]>,
    pub intra_cnt_y: Box<[u8; NUM_INTRA_CTX * N_SYM_STATES]>,
    pub intra_st_uv: Box<[u16; NUM_INTRA_CTX * N_SYM_STATES]>,
    pub intra_cnt_uv: Box<[u8; NUM_INTRA_CTX * N_SYM_STATES]>,
    pub inter_st_y: Box<[u16; NUM_INTER_CTX * N_SYM_STATES]>,
    pub inter_cnt_y: Box<[u8; NUM_INTER_CTX * N_SYM_STATES]>,
    pub inter_st_uv: Box<[u16; NUM_INTER_CTX * N_SYM_STATES]>,
    pub inter_cnt_uv: Box<[u8; NUM_INTER_CTX * N_SYM_STATES]>,
    pub mv_st: [u16; NUM_MV_CTX * N_SYM_STATES],
    pub mv_cnt: [u8; NUM_MV_CTX * N_SYM_STATES],
    pub flags: [u16; 16],
    pub flags_cnt: [u8; 16],
    pub bm_y: BiasModel,
    pub bm_u: BiasModel,
    pub bm_v: BiasModel,
}

impl Default for VeCtx {
    fn default() -> Self {
        Self::new()
    }
}

impl VeCtx {
    pub fn new() -> Self {
        Self {
            intra_st_y: Box::new([RC_PROB_INIT; NUM_INTRA_CTX * N_SYM_STATES]),
            intra_cnt_y: Box::new([0; NUM_INTRA_CTX * N_SYM_STATES]),
            intra_st_uv: Box::new([RC_PROB_INIT; NUM_INTRA_CTX * N_SYM_STATES]),
            intra_cnt_uv: Box::new([0; NUM_INTRA_CTX * N_SYM_STATES]),
            inter_st_y: Box::new([RC_PROB_INIT; NUM_INTER_CTX * N_SYM_STATES]),
            inter_cnt_y: Box::new([0; NUM_INTER_CTX * N_SYM_STATES]),
            inter_st_uv: Box::new([RC_PROB_INIT; NUM_INTER_CTX * N_SYM_STATES]),
            inter_cnt_uv: Box::new([0; NUM_INTER_CTX * N_SYM_STATES]),
            mv_st: [RC_PROB_INIT; NUM_MV_CTX * N_SYM_STATES],
            mv_cnt: [0; NUM_MV_CTX * N_SYM_STATES],
            flags: [RC_PROB_INIT; 16],
            flags_cnt: [0; 16],
            bm_y: BiasModel::new(),
            bm_u: BiasModel::new(),
            bm_v: BiasModel::new(),
        }
    }

    pub fn reset(&mut self) {
        self.intra_st_y.fill(RC_PROB_INIT);
        self.intra_cnt_y.fill(0);
        self.intra_st_uv.fill(RC_PROB_INIT);
        self.intra_cnt_uv.fill(0);
        self.inter_st_y.fill(RC_PROB_INIT);
        self.inter_cnt_y.fill(0);
        self.inter_st_uv.fill(RC_PROB_INIT);
        self.inter_cnt_uv.fill(0);
        self.mv_st.fill(RC_PROB_INIT);
        self.mv_cnt.fill(0);
        self.flags.fill(RC_PROB_INIT);
        self.flags_cnt.fill(0);
        self.bm_y.reset();
        self.bm_u.reset();
        self.bm_v.reset();
    }
}

#[allow(dead_code)]
pub fn enc_plane_intra(
    rc: &mut RcEnc,
    st: &mut [u16],
    cnt: &mut [u8],
    bm: &mut BiasModel,
    plane: &[u8],
    w: usize,
    h: usize,
) {
    for y in 0..h {
        let row = &plane[y * w..(y + 1) * w];
        let prev = if y > 0 { Some(&plane[(y - 1) * w..y * w]) } else { None };
        for x in 0..w {
            let left = if x > 0 { i32::from(row[x - 1]) } else if let Some(pr) = prev { i32::from(pr[0]) } else { 128 };
            let n = prev.map_or(left, |pr| i32::from(pr[x]));
            let nw = match (prev, x > 0) { (Some(pr), true) => i32::from(pr[x - 1]), _ => n };
            let ne = match (prev, x + 1 < w) { (Some(pr), true) => i32::from(pr[x + 1]), _ => n };
            let (ctx, flip) = get_intra_ctx(ne - n, n - nw, nw - left);
            let bias = i32::from(bm.c[ctx]);
            let pred = (med3(left, n, nw) + if flip { -bias } else { bias }).clamp(0, 255);
            let err = i32::from(row[x].wrapping_sub(pred as u8) as i8);
            let err_o = if flip && err != -128 { -err } else { err };
            let base = ctx * N_SYM_STATES;
            rc.enc_sym_f(&mut st[base..base + N_SYM_STATES], &mut cnt[base..base + N_SYM_STATES], err_o);
            bm.update(ctx, err_o);
        }
    }
}

pub fn dec_plane_intra(
    rc: &mut RcDec<'_>,
    st: &mut [u16],
    cnt: &mut [u8],
    bm: &mut BiasModel,
    out: &mut [u8],
    w: usize,
    h: usize,
) {
    for y in 0..h {
        let r_start = y * w;
        for x in 0..w {
            let left = if x > 0 { i32::from(out[r_start + x - 1]) } else if y > 0 { i32::from(out[(y - 1) * w]) } else { 128 };
            let n = if y > 0 { i32::from(out[(y - 1) * w + x]) } else { left };
            let nw = if y > 0 && x > 0 { i32::from(out[(y - 1) * w + x - 1]) } else { n };
            let ne = if y > 0 && x + 1 < w { i32::from(out[(y - 1) * w + x + 1]) } else { n };
            let (ctx, flip) = get_intra_ctx(ne - n, n - nw, nw - left);
            let base = ctx * N_SYM_STATES;
            let err_o = rc.dec_sym_f(&mut st[base..base + N_SYM_STATES], &mut cnt[base..base + N_SYM_STATES]);
            let err = if flip && err_o != -128 { -err_o } else { err_o };
            let bias = i32::from(bm.c[ctx]);
            let pred = (med3(left, n, nw) + if flip { -bias } else { bias }).clamp(0, 255);
            out[r_start + x] = (pred as u8).wrapping_add(err as i8 as u8);
            bm.update(ctx, err_o);
        }
    }
}

#[allow(dead_code)]
pub fn enc_frame_intra(ctx: &mut VeCtx, cur: &[u8], w: usize, h: usize) -> Vec<u8> {
    let y_sz = w * h;
    let (cw, ch) = (w / 2, h / 2);
    let uv_sz = cw * ch;
    let mut rc = RcEnc::with_capacity(y_sz / 2 + 1024);
    enc_plane_intra(&mut rc, ctx.intra_st_y.as_mut(), ctx.intra_cnt_y.as_mut(), &mut ctx.bm_y, &cur[..y_sz], w, h);
    enc_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_u, &cur[y_sz..y_sz + uv_sz], cw, ch);
    enc_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_v, &cur[y_sz + uv_sz..y_sz + 2 * uv_sz], cw, ch);
    rc.finish()
}

pub fn dec_frame_intra(ctx: &mut VeCtx, payload: &[u8], w: usize, h: usize) -> Vec<u8> {
    let y_sz = w * h;
    let (cw, ch) = (w / 2, h / 2);
    let uv_sz = cw * ch;
    let mut out = vec![0u8; y_sz + 2 * uv_sz];
    let mut rc = RcDec::new(payload);
    dec_plane_intra(&mut rc, ctx.intra_st_y.as_mut(), ctx.intra_cnt_y.as_mut(), &mut ctx.bm_y, &mut out[..y_sz], w, h);
    dec_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_u, &mut out[y_sz..y_sz + uv_sz], cw, ch);
    dec_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_v, &mut out[y_sz + uv_sz..y_sz + 2 * uv_sz], cw, ch);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intra_gop_persistent_ctx_round_trip() {
        let (w, h) = (64usize, 48usize);
        let fsz = w * h * 3 / 2;
        let (mut f0, mut f1) = (vec![0u8; fsz], vec![0u8; fsz]);
        let mut s = 0x1234_5678u32;
        for i in 0..fsz {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let g = ((i % w) * 3 + (i / w) * 2) as u8;
            f0[i] = g.wrapping_add((s >> 27) as u8);
            f1[i] = g.wrapping_add(((s >> 28) & 3) as u8 + 5);
        }
        let (mut ectx, mut dctx) = (VeCtx::new(), VeCtx::new());
        let b0 = enc_frame_intra(&mut ectx, &f0, w, h);
        let b1 = enc_frame_intra(&mut ectx, &f1, w, h);
        assert_eq!(dec_frame_intra(&mut dctx, &b0, w, h), f0);
        assert_eq!(dec_frame_intra(&mut dctx, &b1, w, h), f1);
    }
}
