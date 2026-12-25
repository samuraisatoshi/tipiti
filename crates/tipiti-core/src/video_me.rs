// Half-pel motion estimation, diamond search, MV prediction, and block bit-cost estimators.
#![allow(dead_code)]
use crate::video_ctx::{BiasModel, bit_cost, get_intra_ctx, med3};

const SEARCH_RANGE: i32 = 24;

#[inline]
pub fn ref_px(r: &[u8], w: usize, h: usize, x: i32, y: i32) -> i32 {
    let cx = x.clamp(0, w as i32 - 1) as usize;
    let cy = y.clamp(0, h as i32 - 1) as usize;
    i32::from(r[cy * w + cx])
}

#[inline]
pub fn ref_px_hpel(r: &[u8], w: usize, h: usize, hx: i32, hy: i32) -> i32 {
    let (ix, iy) = (hx >> 1, hy >> 1);
    match (hx & 1, hy & 1) {
        (0, 0) => ref_px(r, w, h, ix, iy),
        (1, 0) => (ref_px(r, w, h, ix, iy) + ref_px(r, w, h, ix + 1, iy) + 1) >> 1,
        (0, 1) => (ref_px(r, w, h, ix, iy) + ref_px(r, w, h, ix, iy + 1) + 1) >> 1,
        _ => (ref_px(r, w, h, ix, iy) + ref_px(r, w, h, ix + 1, iy)
            + ref_px(r, w, h, ix, iy + 1) + ref_px(r, w, h, ix + 1, iy + 1) + 2) >> 2,
    }
}

#[inline]
pub fn mv_cost_est(dx: i32, dy: i32) -> i32 {
    let mut c = 0i32;
    if dx != 0 { c += 2 + (31 - dx.unsigned_abs().leading_zeros() as i32) * 2; }
    if dy != 0 { c += 2 + (31 - dy.unsigned_abs().leading_zeros() as i32) * 2; }
    c
}

#[inline]
pub fn q_sad(sad: i32, area: usize) -> u8 {
    let avg = sad / area.max(1) as i32;
    if avg == 0 { 0 } else if avg <= 2 { 1 } else if avg <= 6 { 2 } else { 3 }
}

#[inline]
fn median3(mut a: i32, mut b: i32, c: i32) -> i32 {
    if a > b { core::mem::swap(&mut a, &mut b); }
    if b > c { b = c; if a > b { b = a; } }
    b
}

pub fn mv_pred(mvs: &[[i32; 2]], nbx: usize, mxi: usize, myi: usize) -> (i32, i32) {
    let (mut vx, mut vy, mut cnt) = ([0i32; 3], [0i32; 3], 0usize);
    if mxi > 0 { let m = mvs[myi * nbx + (mxi - 1)]; vx[cnt] = m[0]; vy[cnt] = m[1]; cnt += 1; }
    if myi > 0 { let m = mvs[(myi - 1) * nbx + mxi]; vx[cnt] = m[0]; vy[cnt] = m[1]; cnt += 1; }
    if myi > 0 && mxi + 1 < nbx { let m = mvs[(myi - 1) * nbx + (mxi + 1)]; vx[cnt] = m[0]; vy[cnt] = m[1]; cnt += 1; }
    match cnt {
        0 => (0, 0),
        1 => (vx[0], vy[0]),
        2 => ((vx[0] + vx[1]) >> 1, (vy[0] + vy[1]) >> 1),
        _ => (median3(vx[0], vx[1], vx[2]), median3(vy[0], vy[1], vy[2])),
    }
}

#[allow(clippy::too_many_arguments)]
fn sad_int(cur: &[u8], r: &[u8], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, mx: i32, my: i32) -> i32 {
    let (rx, ry) = (bx as i32 + mx, by as i32 + my);
    let mut sad = 0i32;
    if rx >= 0 && ry >= 0 && rx as usize + bw <= w && ry as usize + bh <= h {
        let (rxu, ryu) = (rx as usize, ry as usize);
        for dy in 0..bh {
            let cp = &cur[(by + dy) * w + bx..(by + dy) * w + bx + bw];
            let rp = &r[(ryu + dy) * w + rxu..(ryu + dy) * w + rxu + bw];
            for dx in 0..bw { sad += (i32::from(cp[dx]) - i32::from(rp[dx])).abs(); }
        }
    } else {
        for dy in 0..bh {
            let cp = &cur[(by + dy) * w + bx..(by + dy) * w + bx + bw];
            for (dx, &cv) in cp.iter().enumerate() {
                sad += (i32::from(cv) - ref_px(r, w, h, rx + dx as i32, ry + dy as i32)).abs();
            }
        }
    }
    sad
}

#[allow(clippy::too_many_arguments)]
fn sad_hpel(cur: &[u8], r: &[u8], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, hx: i32, hy: i32) -> i32 {
    let (rx, ry) = (bx as i32 * 2 + hx, by as i32 * 2 + hy);
    let mut sad = 0i32;
    for dy in 0..bh {
        let cp = &cur[(by + dy) * w + bx..(by + dy) * w + bx + bw];
        for (dx, &cv) in cp.iter().enumerate() {
            sad += (i32::from(cv) - ref_px_hpel(r, w, h, rx + dx as i32 * 2, ry + dy as i32 * 2)).abs();
        }
    }
    sad
}

#[allow(clippy::too_many_arguments)]
pub fn search_mv_int(
    cur: &[u8], r: &[u8], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, pmx: i32, pmy: i32,
) -> (i32, i32) {
    let (mut bmx, mut bmy) = (0i32, 0i32);
    let mut best_cost = sad_int(cur, r, w, h, bx, by, bw, bh, 0, 0) + 3 * mv_cost_est(-pmx, -pmy);
    let (px, py) = (pmx.clamp(-SEARCH_RANGE, SEARCH_RANGE), pmy.clamp(-SEARCH_RANGE, SEARCH_RANGE));
    if px != 0 || py != 0 {
        let cost = sad_int(cur, r, w, h, bx, by, bw, bh, px, py) + 3 * mv_cost_est(px - pmx, py - pmy);
        if cost < best_cost { best_cost = cost; bmx = px; bmy = py; }
    }
    const DX: [i32; 8] = [-1, 1, 0, 0, -1, 1, -1, 1];
    const DY: [i32; 8] = [0, 0, -1, 1, -1, -1, 1, 1];
    let mut step = 8i32;
    while step >= 1 {
        let n_dir = if step == 1 { 8 } else { 4 };
        for _ in 0..6 {
            let (cx, cy, mut improved) = (bmx, bmy, false);
            for d in 0..n_dir {
                let (nx, ny) = (cx + DX[d] * step, cy + DY[d] * step);
                if !(-SEARCH_RANGE..=SEARCH_RANGE).contains(&nx) || !(-SEARCH_RANGE..=SEARCH_RANGE).contains(&ny) { continue; }
                let cost = sad_int(cur, r, w, h, bx, by, bw, bh, nx, ny) + 3 * mv_cost_est(nx - pmx, ny - pmy);
                if cost < best_cost { best_cost = cost; bmx = nx; bmy = ny; improved = true; }
            }
            if !improved { break; }
        }
        step >>= 1;
    }
    (bmx, bmy)
}

#[allow(clippy::too_many_arguments)]
pub fn refine_hpel(
    cur: &[u8], r: &[u8], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize,
    pmhx: i32, pmhy: i32, imx: i32, imy: i32,
) -> (i32, i32, i32) {
    let (mut bhx, mut bhy) = (imx * 2, imy * 2);
    let mut best_sad = sad_int(cur, r, w, h, bx, by, bw, bh, imx, imy);
    let mut best_cost = best_sad + 2 * mv_cost_est(bhx - pmhx, bhy - pmhy);
    const DX: [i32; 8] = [-1, 1, 0, 0, -1, 1, -1, 1];
    const DY: [i32; 8] = [0, 0, -1, 1, -1, -1, 1, 1];
    for i in 0..8 {
        let (nhx, nhy) = (imx * 2 + DX[i], imy * 2 + DY[i]);
        let s = sad_hpel(cur, r, w, h, bx, by, bw, bh, nhx, nhy);
        let cost = s + 2 * mv_cost_est(nhx - pmhx, nhy - pmhy);
        if cost < best_cost { best_cost = cost; best_sad = s; bhx = nhx; bhy = nhy; }
    }
    (bhx, bhy, best_sad)
}

#[allow(clippy::too_many_arguments)]
pub fn blk_cost_intra(cur: &[u8], bm: &BiasModel, w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize) -> i32 {
    let (x_end, y_end) = ((bx + bw).min(w), (by + bh).min(h));
    let mut cost = 0i32;
    for y in by..y_end {
        let row = &cur[y * w..(y + 1) * w];
        let prev = if y > 0 { Some(&cur[(y - 1) * w..y * w]) } else { None };
        for x in bx..x_end {
            let left = if x > 0 { i32::from(row[x - 1]) } else if let Some(pr) = prev { i32::from(pr[0]) } else { 128 };
            let n = prev.map_or(left, |pr| i32::from(pr[x]));
            let nw = match (prev, x > 0) { (Some(pr), true) => i32::from(pr[x - 1]), _ => n };
            let ne = match (prev, x + 1 < x_end) { (Some(pr), true) => i32::from(pr[x + 1]), _ => n };
            let (cidx, flip) = get_intra_ctx(ne - n, n - nw, nw - left);
            let bias = i32::from(bm.c[cidx]);
            let pred = (med3(left, n, nw) + if flip { -bias } else { bias }).clamp(0, 255);
            let err = i32::from(row[x].wrapping_sub(pred as u8) as i8);
            cost += bit_cost(err.abs());
        }
    }
    cost
}

#[allow(clippy::too_many_arguments)]
pub fn blk_cost_inter_raw(cur: &[u8], r: &[u8], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, hx: i32, hy: i32) -> i32 {
    let (x_end, y_end) = ((bx + bw).min(w), (by + bh).min(h));
    let mut cost = 0i32;
    for y in by..y_end {
        let row = &cur[y * w..y * w + x_end];
        for (x, &cv) in row.iter().enumerate().skip(bx) {
            let base = ref_px_hpel(r, w, h, x as i32 * 2 + hx, y as i32 * 2 + hy);
            let err = i32::from(cv.wrapping_sub(base as u8) as i8);
            cost += bit_cost(err.abs());
        }
    }
    cost
}

#[allow(clippy::too_many_arguments)]
pub fn blk_cost_inter_st(cur: &[u8], r: &[u8], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, hx: i32, hy: i32) -> i32 {
    let (x_end, y_end) = ((bx + bw).min(w), (by + bh).min(h));
    let rbw = x_end - bx;
    let mut blk_diff = [0i16; 256];
    let mut cost = 0i32;
    for y in by..y_end {
        let ly = y - by;
        let row = &cur[y * w..y * w + x_end];
        for (x, &cv) in row.iter().enumerate().skip(bx) {
            let lx = x - bx;
            let base = ref_px_hpel(r, w, h, x as i32 * 2 + hx, y as i32 * 2 + hy);
            let dw = if lx > 0 { i32::from(blk_diff[ly * rbw + (lx - 1)]) } else { 0 };
            let dn = if ly > 0 { i32::from(blk_diff[(ly - 1) * rbw + lx]) } else { 0 };
            let pred = (base + ((dw + dn) >> 2)).clamp(0, 255);
            let err = i32::from(cv.wrapping_sub(pred as u8) as i8);
            let rec_val = i32::from((pred as u8).wrapping_add(err as i8 as u8));
            blk_diff[ly * rbw + lx] = (rec_val - base) as i16;
            cost += bit_cost(err.abs());
        }
    }
    cost
}
