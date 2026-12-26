// Hybrid half-pel motion compensation (INTRA / INTER_RAW / INTER_ST) and frame-level Chroma.
use crate::range_coder::{N_SYM_STATES, RcDec, RcEnc};
use crate::video_ctx::{
    BiasModel, VeCtx, dec_frame_intra, dec_plane_intra, enc_frame_intra, enc_plane_intra,
    get_intra_ctx, med3, quant_inter_act,
};
use crate::video_me::{
    blk_cost_inter_raw, blk_cost_inter_st, blk_cost_intra, mv_cost_est, mv_pred, q_sad,
    ref_px_hpel, refine_hpel, search_mv_int,
};
use crate::zstd_ffi;

pub const TAG_RAW_ZSTD: u8 = 0;
pub const TAG_H5_INTRA: u8 = 5;
pub const TAG_H5_INTER: u8 = 6;

struct BlockGeom { w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, pmode: u8, hx: i32, hy: i32, sad_q: usize }

#[allow(dead_code, clippy::too_many_arguments)]
fn code_block_enc(
    rc: &mut RcEnc, intra_st: &mut [u16], intra_cnt: &mut [u8], inter_st: &mut [u16], inter_cnt: &mut [u8],
    bm: &mut BiasModel, cur: &[u8], r: &[u8], res_abs: &mut [u8], g: &BlockGeom,
) {
    let (x_end, y_end) = ((g.bx + g.bw).min(g.w), (g.by + g.bh).min(g.h));
    let rbw = x_end - g.bx;
    let mut blk_diff = [0i16; 256];
    for y in g.by..y_end {
        let ly = y - g.by;
        let row = &cur[y * g.w..(y + 1) * g.w];
        let prev = if y > 0 { Some(&cur[(y - 1) * g.w..y * g.w]) } else { None };
        for x in g.bx..x_end {
            let lx = x - g.bx;
            if g.pmode == 0 {
                let left = if x > 0 { i32::from(row[x - 1]) } else if let Some(pr) = prev { i32::from(pr[0]) } else { 128 };
                let n = prev.map_or(left, |pr| i32::from(pr[x]));
                let nw = match (prev, x > 0) { (Some(pr), true) => i32::from(pr[x - 1]), _ => n };
                let ne = match (prev, x + 1 < x_end) { (Some(pr), true) => i32::from(pr[x + 1]), _ => n };
                let (cidx, flip) = get_intra_ctx(ne - n, n - nw, nw - left);
                let bias = i32::from(bm.c[cidx]);
                let pred = (med3(left, n, nw) + if flip { -bias } else { bias }).clamp(0, 255);
                let err = i32::from(row[x].wrapping_sub(pred as u8) as i8);
                let err_o = if flip && err != -128 { -err } else { err };
                let b = cidx * N_SYM_STATES;
                rc.enc_sym_f(&mut intra_st[b..b + N_SYM_STATES], &mut intra_cnt[b..b + N_SYM_STATES], err_o);
                bm.update(cidx, err_o);
                res_abs[y * g.w + x] = err.abs().min(255) as u8;
            } else {
                let base = ref_px_hpel(r, g.w, g.h, x as i32 * 2 + g.hx, y as i32 * 2 + g.hy);
                let pred = if g.pmode == 2 {
                    let dw = if lx > 0 { i32::from(blk_diff[ly * rbw + (lx - 1)]) } else { 0 };
                    let dn = if ly > 0 { i32::from(blk_diff[(ly - 1) * rbw + lx]) } else { 0 };
                    (base + ((dw + dn) >> 2)).clamp(0, 255)
                } else { base };
                let err = i32::from(row[x].wrapping_sub(pred as u8) as i8);
                if g.pmode == 2 {
                    let rec_val = i32::from((pred as u8).wrapping_add(err as i8 as u8));
                    blk_diff[ly * rbw + lx] = (rec_val - base) as i16;
                }
                let aw = if x > 0 { i32::from(res_abs[y * g.w + (x - 1)]) } else { 0 };
                let an = if y > 0 { i32::from(res_abs[(y - 1) * g.w + x]) } else { 0 };
                let anw = if x > 0 && y > 0 { i32::from(res_abs[(y - 1) * g.w + (x - 1)]) } else { 0 };
                let cidx = g.sad_q * 16 + quant_inter_act(aw + an + anw);
                let b = cidx * N_SYM_STATES;
                rc.enc_sym_f(&mut inter_st[b..b + N_SYM_STATES], &mut inter_cnt[b..b + N_SYM_STATES], err);
                res_abs[y * g.w + x] = err.abs().min(255) as u8;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn code_block_dec(
    rc: &mut RcDec<'_>, intra_st: &mut [u16], intra_cnt: &mut [u8], inter_st: &mut [u16], inter_cnt: &mut [u8],
    bm: &mut BiasModel, out: &mut [u8], r: &[u8], res_abs: &mut [u8], g: &BlockGeom,
) {
    let (x_end, y_end) = ((g.bx + g.bw).min(g.w), (g.by + g.bh).min(g.h));
    let rbw = x_end - g.bx;
    let mut blk_diff = [0i16; 256];
    for y in g.by..y_end {
        let ly = y - g.by;
        let r_start = y * g.w;
        for x in g.bx..x_end {
            let lx = x - g.bx;
            if g.pmode == 0 {
                let left = if x > 0 { i32::from(out[r_start + x - 1]) } else if y > 0 { i32::from(out[(y - 1) * g.w]) } else { 128 };
                let n = if y > 0 { i32::from(out[(y - 1) * g.w + x]) } else { left };
                let nw = if y > 0 && x > 0 { i32::from(out[(y - 1) * g.w + x - 1]) } else { n };
                let ne = if y > 0 && x + 1 < x_end { i32::from(out[(y - 1) * g.w + x + 1]) } else { n };
                let (cidx, flip) = get_intra_ctx(ne - n, n - nw, nw - left);
                let b = cidx * N_SYM_STATES;
                let err_o = rc.dec_sym_f(&mut intra_st[b..b + N_SYM_STATES], &mut intra_cnt[b..b + N_SYM_STATES]);
                let err = if flip && err_o != -128 { -err_o } else { err_o };
                let bias = i32::from(bm.c[cidx]);
                let pred = (med3(left, n, nw) + if flip { -bias } else { bias }).clamp(0, 255);
                out[r_start + x] = (pred as u8).wrapping_add(err as i8 as u8);
                bm.update(cidx, err_o);
                res_abs[r_start + x] = err.abs().min(255) as u8;
            } else {
                let aw = if x > 0 { i32::from(res_abs[r_start + (x - 1)]) } else { 0 };
                let an = if y > 0 { i32::from(res_abs[(y - 1) * g.w + x]) } else { 0 };
                let anw = if x > 0 && y > 0 { i32::from(res_abs[(y - 1) * g.w + (x - 1)]) } else { 0 };
                let cidx = g.sad_q * 16 + quant_inter_act(aw + an + anw);
                let b = cidx * N_SYM_STATES;
                let err = rc.dec_sym_f(&mut inter_st[b..b + N_SYM_STATES], &mut inter_cnt[b..b + N_SYM_STATES]);
                let base = ref_px_hpel(r, g.w, g.h, x as i32 * 2 + g.hx, y as i32 * 2 + g.hy);
                let pred = if g.pmode == 2 {
                    let dw = if lx > 0 { i32::from(blk_diff[ly * rbw + (lx - 1)]) } else { 0 };
                    let dn = if ly > 0 { i32::from(blk_diff[(ly - 1) * rbw + lx]) } else { 0 };
                    (base + ((dw + dn) >> 2)).clamp(0, 255)
                } else { base };
                let rec_val = (pred as u8).wrapping_add(err as i8 as u8);
                out[r_start + x] = rec_val;
                if g.pmode == 2 { blk_diff[ly * rbw + lx] = (i32::from(rec_val) - base) as i16; }
                res_abs[r_start + x] = err.abs().min(255) as u8;
            }
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Copy, Default)]
struct MbPlan { split: bool, pmode: [u8; 4], hx: [i16; 4], hy: [i16; 4], sad_q: [u8; 4] }

#[allow(dead_code)]
fn enc_frame_inter(ctx: &mut VeCtx, cur: &[u8], prev: &[u8], w: usize, h: usize) -> (Vec<u8>, i64, i64) {
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let (cy, cu, cv) = (&cur[..y_sz], &cur[y_sz..y_sz + uv_sz], &cur[y_sz + uv_sz..y_sz + 2 * uv_sz]);
    let (py, pu, pv) = (&prev[..y_sz], &prev[y_sz..y_sz + uv_sz], &prev[y_sz + uv_sz..y_sz + 2 * uv_sz]);
    let (nbx, nby) = (w.div_ceil(16), h.div_ceil(16));
    let n_mb = nbx * nby;
    let mut mb_mv = vec![[0i32; 2]; n_mb];
    let mut plans = vec![MbPlan::default(); n_mb];
    let (mut uv_intra_c, mut uv_inter_c, mut tot_best_c, mut tot_intra_c) = (0i64, 0i64, 0i64, 0i64);

    for myi in 0..nby {
        for mxi in 0..nbx {
            let (bx, by) = (mxi * 16, myi * 16);
            let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
            let (pmhx, pmhy) = mv_pred(&mb_mv, nbx, mxi, myi);
            let (imx, imy) = search_mv_int(cy, py, w, h, bx, by, bw, bh, pmhx / 2, pmhy / 2);
            let (hx16, hy16, sad16) = refine_hpel(cy, py, w, h, bx, by, bw, bh, pmhx, pmhy, imx, imy);
            let c_intra16 = blk_cost_intra(cy, &ctx.bm_y, w, h, bx, by, bw, bh) + 1;
            let mvc16 = mv_cost_est(hx16 - pmhx, hy16 - pmhy);
            let c_raw16 = blk_cost_inter_raw(cy, py, w, h, bx, by, bw, bh, hx16, hy16) + mvc16 + 4;
            let c_st16 = blk_cost_inter_st(cy, py, w, h, bx, by, bw, bh, hx16, hy16) + mvc16 + 4;
            let (mut m16, mut best16) = (0u8, c_intra16);
            if c_raw16 < best16 { best16 = c_raw16; m16 = 1; }
            if c_st16 < best16 { best16 = c_st16; m16 = 2; }
            tot_intra_c += i64::from(c_intra16);

            let mut pl = MbPlan::default();
            if bw == 16 && bh == 16 {
                let (mut sum_c, mut sp_hx, mut sp_hy) = (1i32, pmhx, pmhy);
                for sy in 0..2 {
                    for sx in 0..2 {
                        let k = sy * 2 + sx;
                        let (sbx, sby) = (bx + sx * 8, by + sy * 8);
                        let (six, siy) = search_mv_int(cy, py, w, h, sbx, sby, 8, 8, sp_hx / 2, sp_hy / 2);
                        let (shx, shy, ssad) = refine_hpel(cy, py, w, h, sbx, sby, 8, 8, sp_hx, sp_hy, six, siy);
                        let sci = blk_cost_intra(cy, &ctx.bm_y, w, h, sbx, sby, 8, 8) + 1;
                        let smvc = mv_cost_est(shx - sp_hx, shy - sp_hy);
                        let scr = blk_cost_inter_raw(cy, py, w, h, sbx, sby, 8, 8, shx, shy) + smvc + 4;
                        let scs = blk_cost_inter_st(cy, py, w, h, sbx, sby, 8, 8, shx, shy) + smvc + 4;
                        let (mut sm, mut sbc) = (0u8, sci);
                        if scr < sbc { sbc = scr; sm = 1; }
                        if scs < sbc { sbc = scs; sm = 2; }
                        pl.pmode[k] = sm;
                        if sm != 0 {
                            pl.hx[k] = shx as i16; pl.hy[k] = shy as i16; pl.sad_q[k] = q_sad(ssad, 64);
                            sp_hx = shx; sp_hy = shy;
                        }
                        sum_c += sbc;
                    }
                }
                if sum_c + 6 < best16 + 1 { pl.split = true; tot_best_c += i64::from(sum_c); }
                else { tot_best_c += i64::from(best16); }
            } else { tot_best_c += i64::from(best16); }

            let mi = myi * nbx + mxi;
            if !pl.split {
                pl.pmode[0] = m16;
                if m16 != 0 {
                    pl.hx[0] = hx16 as i16; pl.hy[0] = hy16 as i16; pl.sad_q[0] = q_sad(sad16, bw * bh);
                    mb_mv[mi] = [hx16, hy16];
                    let (chx, chy, cbw, cbh) = (hx16 / 2, hy16 / 2, bw.div_ceil(2), bh.div_ceil(2));
                    uv_intra_c += i64::from(blk_cost_intra(cu, &ctx.bm_u, cw, ch, bx / 2, by / 2, cbw, cbh));
                    uv_intra_c += i64::from(blk_cost_intra(cv, &ctx.bm_v, cw, ch, bx / 2, by / 2, cbw, cbh));
                    uv_inter_c += i64::from(blk_cost_inter_raw(cu, pu, cw, ch, bx / 2, by / 2, cbw, cbh, chx, chy));
                    uv_inter_c += i64::from(blk_cost_inter_raw(cv, pv, cw, ch, bx / 2, by / 2, cbw, cbh, chx, chy));
                } else { mb_mv[mi] = [0, 0]; }
            } else {
                let (mut shx, mut shy, mut nimv) = (0i32, 0i32, 0i32);
                for sy in 0..2 {
                    for sx in 0..2 {
                        let k = sy * 2 + sx;
                        if pl.pmode[k] != 0 {
                            shx += i32::from(pl.hx[k]); shy += i32::from(pl.hy[k]); nimv += 1;
                            let (sbx, sby, chx, chy) = (bx + sx * 8, by + sy * 8, i32::from(pl.hx[k]) / 2, i32::from(pl.hy[k]) / 2);
                            uv_intra_c += i64::from(blk_cost_intra(cu, &ctx.bm_u, cw, ch, sbx / 2, sby / 2, 4, 4));
                            uv_intra_c += i64::from(blk_cost_intra(cv, &ctx.bm_v, cw, ch, sbx / 2, sby / 2, 4, 4));
                            uv_inter_c += i64::from(blk_cost_inter_raw(cu, pu, cw, ch, sbx / 2, sby / 2, 4, 4, chx, chy));
                            uv_inter_c += i64::from(blk_cost_inter_raw(cv, pv, cw, ch, sbx / 2, sby / 2, 4, 4, chx, chy));
                        }
                    }
                }
                mb_mv[mi] = if nimv > 0 { [shx / nimv, shy / nimv] } else { [0, 0] };
            }
            plans[mi] = pl;
        }
    }

    let chroma_inter = uv_inter_c < uv_intra_c;
    let (mut res_y, mut res_u, mut res_v) = (vec![0u8; y_sz], vec![0u8; uv_sz], vec![0u8; uv_sz]);
    mb_mv.fill([0, 0]);
    let mut rc = RcEnc::with_capacity(y_sz / 2 + 1024);
    rc.enc_bit_f(&mut ctx.flags[8], &mut ctx.flags_cnt[8], chroma_inter);

    for myi in 0..nby {
        for mxi in 0..nbx {
            let (bx, by) = (mxi * 16, myi * 16);
            let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
            let (pmhx, pmhy) = mv_pred(&mb_mv, nbx, mxi, myi);
            let mi = myi * nbx + mxi;
            let pl = plans[mi];
            rc.enc_bit_f(&mut ctx.flags[0], &mut ctx.flags_cnt[0], pl.split);
            if !pl.split {
                let pm = pl.pmode[0];
                let is_inter = pm != 0;
                rc.enc_bit_f(&mut ctx.flags[1], &mut ctx.flags_cnt[1], is_inter);
                let (mut hx, mut hy, mut sq) = (0i32, 0i32, 0usize);
                if is_inter {
                    rc.enc_bit_f(&mut ctx.flags[2], &mut ctx.flags_cnt[2], pm == 2);
                    hx = i32::from(pl.hx[0]); hy = i32::from(pl.hy[0]); sq = usize::from(pl.sad_q[0]);
                    rc.enc_mv_f(&mut ctx.mv_st[..N_SYM_STATES], &mut ctx.mv_cnt[..N_SYM_STATES], hx - pmhx);
                    rc.enc_mv_f(&mut ctx.mv_st[N_SYM_STATES..2 * N_SYM_STATES], &mut ctx.mv_cnt[N_SYM_STATES..2 * N_SYM_STATES], hy - pmhy);
                    rc.enc_bit_f(&mut ctx.flags[3], &mut ctx.flags_cnt[3], (sq & 2) != 0);
                    rc.enc_bit_f(&mut ctx.flags[4], &mut ctx.flags_cnt[4], (sq & 1) != 0);
                }
                mb_mv[mi] = [hx, hy];
                code_block_enc(&mut rc, ctx.intra_st_y.as_mut(), ctx.intra_cnt_y.as_mut(), ctx.inter_st_y.as_mut(), ctx.inter_cnt_y.as_mut(), &mut ctx.bm_y, cy, py, &mut res_y, &BlockGeom { w, h, bx, by, bw, bh, pmode: pm, hx, hy, sad_q: sq });
                if chroma_inter {
                    let g = BlockGeom { w: cw, h: ch, bx: bx / 2, by: by / 2, bw: bw.div_ceil(2), bh: bh.div_ceil(2), pmode: u8::from(is_inter), hx: hx / 2, hy: hy / 2, sad_q: sq };
                    code_block_enc(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_u, cu, pu, &mut res_u, &g);
                    code_block_enc(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_v, cv, pv, &mut res_v, &g);
                }
            } else {
                let (mut sp_hx, mut sp_hy, mut shx_s, mut shy_s, mut nimv) = (pmhx, pmhy, 0i32, 0i32, 0i32);
                for sy in 0..2 {
                    for sx in 0..2 {
                        let k = sy * 2 + sx;
                        let pm = pl.pmode[k];
                        let is_inter = pm != 0;
                        rc.enc_bit_f(&mut ctx.flags[1], &mut ctx.flags_cnt[1], is_inter);
                        let (mut hx, mut hy, mut sq) = (0i32, 0i32, 0usize);
                        if is_inter {
                            rc.enc_bit_f(&mut ctx.flags[5], &mut ctx.flags_cnt[5], pm == 2);
                            hx = i32::from(pl.hx[k]); hy = i32::from(pl.hy[k]); sq = usize::from(pl.sad_q[k]);
                            rc.enc_mv_f(&mut ctx.mv_st[2 * N_SYM_STATES..3 * N_SYM_STATES], &mut ctx.mv_cnt[2 * N_SYM_STATES..3 * N_SYM_STATES], hx - sp_hx);
                            rc.enc_mv_f(&mut ctx.mv_st[3 * N_SYM_STATES..4 * N_SYM_STATES], &mut ctx.mv_cnt[3 * N_SYM_STATES..4 * N_SYM_STATES], hy - sp_hy);
                            rc.enc_bit_f(&mut ctx.flags[6], &mut ctx.flags_cnt[6], (sq & 2) != 0);
                            rc.enc_bit_f(&mut ctx.flags[7], &mut ctx.flags_cnt[7], (sq & 1) != 0);
                            sp_hx = hx; sp_hy = hy; shx_s += hx; shy_s += hy; nimv += 1;
                        }
                        let (sbx, sby) = (bx + sx * 8, by + sy * 8);
                        code_block_enc(&mut rc, ctx.intra_st_y.as_mut(), ctx.intra_cnt_y.as_mut(), ctx.inter_st_y.as_mut(), ctx.inter_cnt_y.as_mut(), &mut ctx.bm_y, cy, py, &mut res_y, &BlockGeom { w, h, bx: sbx, by: sby, bw: 8, bh: 8, pmode: pm, hx, hy, sad_q: sq });
                        if chroma_inter {
                            let g = BlockGeom { w: cw, h: ch, bx: sbx / 2, by: sby / 2, bw: 4, bh: 4, pmode: u8::from(is_inter), hx: hx / 2, hy: hy / 2, sad_q: sq };
                            code_block_enc(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_u, cu, pu, &mut res_u, &g);
                            code_block_enc(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_v, cv, pv, &mut res_v, &g);
                        }
                    }
                }
                mb_mv[mi] = if nimv > 0 { [shx_s / nimv, shy_s / nimv] } else { [0, 0] };
            }
        }
    }
    if !chroma_inter {
        enc_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_u, cu, cw, ch);
        enc_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_v, cv, cw, ch);
    }
    (rc.finish(), tot_best_c, tot_intra_c)
}

fn dec_frame_inter(ctx: &mut VeCtx, payload: &[u8], prev: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let mut out = vec![0u8; y_sz + 2 * uv_sz];
    let (py, pu, pv) = (&prev[..y_sz], &prev[y_sz..y_sz + uv_sz], &prev[y_sz + uv_sz..y_sz + 2 * uv_sz]);
    let (nbx, nby) = (w.div_ceil(16), h.div_ceil(16));
    let mut mb_mv = vec![[0i32; 2]; nbx * nby];
    let (mut res_y, mut res_u, mut res_v) = (vec![0u8; y_sz], vec![0u8; uv_sz], vec![0u8; uv_sz]);
    let mut rc = RcDec::new(payload);
    let chroma_inter = rc.dec_bit_f(&mut ctx.flags[8], &mut ctx.flags_cnt[8]);
    let (oy, rest) = out.split_at_mut(y_sz);
    let (ou, ov) = rest.split_at_mut(uv_sz);

    for myi in 0..nby {
        for mxi in 0..nbx {
            let (bx, by) = (mxi * 16, myi * 16);
            let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
            let (pmhx, pmhy) = mv_pred(&mb_mv, nbx, mxi, myi);
            let mi = myi * nbx + mxi;
            if !rc.dec_bit_f(&mut ctx.flags[0], &mut ctx.flags_cnt[0]) {
                let is_inter = rc.dec_bit_f(&mut ctx.flags[1], &mut ctx.flags_cnt[1]);
                let (mut pm, mut hx, mut hy, mut sq) = (0u8, 0i32, 0i32, 0usize);
                if is_inter {
                    pm = if rc.dec_bit_f(&mut ctx.flags[2], &mut ctx.flags_cnt[2]) { 2 } else { 1 };
                    hx = pmhx + rc.dec_mv_f(&mut ctx.mv_st[..N_SYM_STATES], &mut ctx.mv_cnt[..N_SYM_STATES]);
                    hy = pmhy + rc.dec_mv_f(&mut ctx.mv_st[N_SYM_STATES..2 * N_SYM_STATES], &mut ctx.mv_cnt[N_SYM_STATES..2 * N_SYM_STATES]);
                    let b1 = usize::from(rc.dec_bit_f(&mut ctx.flags[3], &mut ctx.flags_cnt[3]));
                    let b0 = usize::from(rc.dec_bit_f(&mut ctx.flags[4], &mut ctx.flags_cnt[4]));
                    sq = (b1 << 1) | b0;
                }
                mb_mv[mi] = [hx, hy];
                code_block_dec(&mut rc, ctx.intra_st_y.as_mut(), ctx.intra_cnt_y.as_mut(), ctx.inter_st_y.as_mut(), ctx.inter_cnt_y.as_mut(), &mut ctx.bm_y, oy, py, &mut res_y, &BlockGeom { w, h, bx, by, bw, bh, pmode: pm, hx, hy, sad_q: sq });
                if chroma_inter {
                    let g = BlockGeom { w: cw, h: ch, bx: bx / 2, by: by / 2, bw: bw.div_ceil(2), bh: bh.div_ceil(2), pmode: u8::from(is_inter), hx: hx / 2, hy: hy / 2, sad_q: sq };
                    code_block_dec(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_u, ou, pu, &mut res_u, &g);
                    code_block_dec(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_v, ov, pv, &mut res_v, &g);
                }
            } else {
                let (mut sp_hx, mut sp_hy, mut shx_s, mut shy_s, mut nimv) = (pmhx, pmhy, 0i32, 0i32, 0i32);
                for sy in 0..2 {
                    for sx in 0..2 {
                        let is_inter = rc.dec_bit_f(&mut ctx.flags[1], &mut ctx.flags_cnt[1]);
                        let (mut pm, mut hx, mut hy, mut sq) = (0u8, 0i32, 0i32, 0usize);
                        if is_inter {
                            pm = if rc.dec_bit_f(&mut ctx.flags[5], &mut ctx.flags_cnt[5]) { 2 } else { 1 };
                            hx = sp_hx + rc.dec_mv_f(&mut ctx.mv_st[2 * N_SYM_STATES..3 * N_SYM_STATES], &mut ctx.mv_cnt[2 * N_SYM_STATES..3 * N_SYM_STATES]);
                            hy = sp_hy + rc.dec_mv_f(&mut ctx.mv_st[3 * N_SYM_STATES..4 * N_SYM_STATES], &mut ctx.mv_cnt[3 * N_SYM_STATES..4 * N_SYM_STATES]);
                            let b1 = usize::from(rc.dec_bit_f(&mut ctx.flags[6], &mut ctx.flags_cnt[6]));
                            let b0 = usize::from(rc.dec_bit_f(&mut ctx.flags[7], &mut ctx.flags_cnt[7]));
                            sq = (b1 << 1) | b0;
                            sp_hx = hx; sp_hy = hy; shx_s += hx; shy_s += hy; nimv += 1;
                        }
                        let (sbx, sby) = (bx + sx * 8, by + sy * 8);
                        code_block_dec(&mut rc, ctx.intra_st_y.as_mut(), ctx.intra_cnt_y.as_mut(), ctx.inter_st_y.as_mut(), ctx.inter_cnt_y.as_mut(), &mut ctx.bm_y, oy, py, &mut res_y, &BlockGeom { w, h, bx: sbx, by: sby, bw: 8, bh: 8, pmode: pm, hx, hy, sad_q: sq });
                        if chroma_inter {
                            let g = BlockGeom { w: cw, h: ch, bx: sbx / 2, by: sby / 2, bw: 4, bh: 4, pmode: u8::from(is_inter), hx: hx / 2, hy: hy / 2, sad_q: sq };
                            code_block_dec(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_u, ou, pu, &mut res_u, &g);
                            code_block_dec(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), ctx.inter_st_uv.as_mut(), ctx.inter_cnt_uv.as_mut(), &mut ctx.bm_v, ov, pv, &mut res_v, &g);
                        }
                    }
                }
                mb_mv[mi] = if nimv > 0 { [shx_s / nimv, shy_s / nimv] } else { [0, 0] };
            }
        }
    }
    if !chroma_inter {
        dec_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_u, ou, cw, ch);
        dec_plane_intra(&mut rc, ctx.intra_st_uv.as_mut(), ctx.intra_cnt_uv.as_mut(), &mut ctx.bm_v, ov, cw, ch);
    }
    out
}

#[allow(dead_code)]
pub fn encode_frame_h5(
    ctx: &mut VeCtx, cur: &[u8], prev: Option<&[u8]>, w: usize, h: usize, is_key: bool, zstd_level: i32,
) -> Result<Vec<u8>, String> {
    if is_key { ctx.reset(); }
    let snap = ctx.clone();
    let mut best_ctx = snap.clone();
    let mut best_blob = Vec::new();
    if let Ok(z) = zstd_ffi::compress(cur, zstd_level) {
        best_blob.reserve(1 + z.len());
        best_blob.push(TAG_RAW_ZSTD);
        best_blob.extend_from_slice(&z);
    } else {
        return Err("zstd fallback failed on video frame".into());
    }

    let mut try_intra = is_key || prev.is_none();
    if let Some(p) = prev.filter(|_| !is_key) {
        let mut c_inter = snap.clone();
        let (payload, best_c, intra_c) = enc_frame_inter(&mut c_inter, cur, p, w, h);
        if 1 + payload.len() < best_blob.len() {
            best_blob.clear();
            best_blob.push(TAG_H5_INTER);
            best_blob.extend_from_slice(&payload);
            best_ctx = c_inter;
        }
        if best_c * 100 >= intra_c * 97 { try_intra = true; }
    }
    if try_intra {
        let mut c_intra = snap;
        let payload = enc_frame_intra(&mut c_intra, cur, w, h);
        if 1 + payload.len() < best_blob.len() {
            best_blob.clear();
            best_blob.push(TAG_H5_INTRA);
            best_blob.extend_from_slice(&payload);
            best_ctx = c_intra;
        }
    }
    *ctx = best_ctx;
    Ok(best_blob)
}

pub fn decode_frame_h5(
    ctx: &mut VeCtx, blob: &[u8], prev: Option<&[u8]>, w: usize, h: usize, is_key: bool,
) -> Result<Vec<u8>, String> {
    if blob.is_empty() { return Err("empty encoded video frame".into()); }
    if w == 0 || h == 0 || !w.is_multiple_of(2) || !h.is_multiple_of(2) {
        return Err("invalid video frame dimensions".into());
    }
    let fsz = w
        .checked_mul(h)
        .and_then(|px| px.checked_mul(3))
        .map(|b| b / 2)
        .ok_or("video frame size overflow")?;
    if fsz > 512 * 1024 * 1024 {
        return Err("video frame exceeds size limit".into());
    }
    if is_key { ctx.reset(); }
    match blob[0] {
        TAG_RAW_ZSTD => zstd_ffi::decompress(&blob[1..], fsz),
        TAG_H5_INTRA => Ok(dec_frame_intra(ctx, &blob[1..], w, h)),
        TAG_H5_INTER => {
            let p = prev.ok_or("missing reference frame for H5_INTER")?;
            Ok(dec_frame_inter(ctx, &blob[1..], p, w, h))
        }
        other => Err(format!("unsupported video frame tag {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_gop(w: usize, h: usize) {
        let fsz = w * h * 3 / 2;
        let (mut f0, mut f1, mut f2) = (vec![0u8; fsz], vec![0u8; fsz], vec![0u8; fsz]);
        let mut s = 0xDEAD_BEEFu32;
        for i in 0..fsz {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let g = ((i % w) * 3 + (i / w) * 2) as u8;
            f0[i] = g.wrapping_add((s >> 27) as u8);
            f1[i] = g.wrapping_add(((s >> 28) & 3) as u8 + 5);
            f2[i] = g.wrapping_add(((s >> 27) & 3) as u8 + 9);
        }
        for y in 8..(h - 8) {
            for x in 10..(w - 10) {
                f1[y * w + x] = f0[(y - 2) * w + (x - 3)];
                f2[y * w + x] = f1[(y - 1) * w + (x - 2)];
            }
        }
        let seq = [&f0[..], &f1[..], &f2[..]];
        let (mut ectx, mut dctx) = (VeCtx::new(), VeCtx::new());
        let mut prev_e: Option<&[u8]> = None;
        let mut prev_d: Option<Vec<u8>> = None;
        for (i, cur) in seq.iter().enumerate() {
            let enc = encode_frame_h5(&mut ectx, cur, prev_e, w, h, i == 0, 3).unwrap();
            let dec = decode_frame_h5(&mut dctx, &enc, prev_d.as_deref(), w, h, i == 0).unwrap();
            assert_eq!(dec.as_slice(), *cur, "mismatch at {w}x{h} frame {i}");
            prev_e = Some(cur);
            prev_d = Some(dec);
        }
    }

    #[test]
    fn h5_gop_round_trip_aligned_and_unaligned() {
        test_gop(64, 48);
        test_gop(72, 52);
    }
}
