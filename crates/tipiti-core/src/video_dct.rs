// Pure-Rust HEVC-T8 8x8 integer DCT lossy GOP codec for 8/10/16-bit YUV video planes.
use crate::dct_t8::{
    ZIGZAG8, build_qtab, fdct8x8, idct8x8, pack_zstd_streams, pop_i16_col, push_i16_col,
    quantize_8x8, unpack_zstd_streams,
};
use crate::lossy::quality_to_dct_scale;
use crate::video_pix::PlanarFrame;

fn mv_pred(mvs: &[[i32; 2]], nbx: usize, mxi: usize, myi: usize) -> (i32, i32) {
    let mut cand = [[0i32; 2]; 3];
    let mut n = 0usize;
    if mxi > 0 { cand[n] = mvs[myi * nbx + mxi - 1]; n += 1; }
    if myi > 0 { cand[n] = mvs[(myi - 1) * nbx + mxi]; n += 1; }
    if myi > 0 && mxi + 1 < nbx { cand[n] = mvs[(myi - 1) * nbx + mxi + 1]; n += 1; }
    if n == 0 { return (0, 0); }
    if n == 1 { return (cand[0][0], cand[0][1]); }
    if n == 2 { return ((cand[0][0] + cand[1][0]) / 2, (cand[0][1] + cand[1][1]) / 2); }
    let med = |a: i32, b: i32, c: i32| {
        if (a <= b && b <= c) || (c <= b && b <= a) { b }
        else if (b <= a && a <= c) || (c <= a && a <= b) { a }
        else { c }
    };
    (med(cand[0][0], cand[1][0], cand[2][0]), med(cand[0][1], cand[1][1], cand[2][1]))
}

#[allow(clippy::too_many_arguments)]
fn sad_hpel_mb(cur: &[u16], rf: &[u16], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, hx: i32, hy: i32) -> i32 {
    let (ix0, iy0, fx, fy) = (hx >> 1, hy >> 1, hx & 1, hy & 1);
    let mut sad = 0i32;
    if fx == 0 && fy == 0 && bx as i32 + ix0 >= 0 && by as i32 + iy0 >= 0
        && bx as i32 + ix0 + bw as i32 <= w as i32 && by as i32 + iy0 + bh as i32 <= h as i32
    {
        for dy in 0..bh {
            let co = (by + dy) * w + bx;
            let ro = (by as i32 + iy0 + dy as i32) as usize * w + (bx as i32 + ix0) as usize;
            for dx in 0..bw { sad += (i32::from(cur[co + dx]) - i32::from(rf[ro + dx])).abs(); }
        }
        return sad;
    }
    let (max_x, max_y) = ((w as i32 - 1) * 2, (h as i32 - 1) * 2);
    for dy in 0..bh {
        let cy = (by + dy) * w + bx;
        let ry2 = ((by as i32 + dy as i32) * 2 + hy).clamp(0, max_y);
        let (ry, rfy) = ((ry2 >> 1) as usize, ry2 & 1);
        let ry1 = (ry + 1).min(h - 1);
        for dx in 0..bw {
            let rx2 = ((bx as i32 + dx as i32) * 2 + hx).clamp(0, max_x);
            let (rx, rfx) = ((rx2 >> 1) as usize, rx2 & 1);
            let rx1 = (rx + 1).min(w - 1);
            let p = match (rfx, rfy) {
                (0, 0) => i32::from(rf[ry * w + rx]),
                (1, 0) => (i32::from(rf[ry * w + rx]) + i32::from(rf[ry * w + rx1]) + 1) >> 1,
                (0, 1) => (i32::from(rf[ry * w + rx]) + i32::from(rf[ry1 * w + rx]) + 1) >> 1,
                _ => (i32::from(rf[ry * w + rx]) + i32::from(rf[ry * w + rx1])
                    + i32::from(rf[ry1 * w + rx]) + i32::from(rf[ry1 * w + rx1]) + 2) >> 2,
            };
            sad += (i32::from(cur[cy + dx]) - p).abs();
        }
    }
    sad
}

#[allow(clippy::too_many_arguments)]
fn search_mv_fast(cur: &[u16], rf: &[u16], w: usize, h: usize, bx: usize, by: usize, bw: usize, bh: usize, pmhx: i32, pmhy: i32, bm: i32) -> (i32, i32, i32) {
    let (mut cx, mut cy) = ((pmhx / 2).clamp(-32, 32), (pmhy / 2).clamp(-32, 32));
    let mut best = sad_hpel_mb(cur, rf, w, h, bx, by, bw, bh, cx * 2, cy * 2);
    let zero = sad_hpel_mb(cur, rf, w, h, bx, by, bw, bh, 0, 0);
    if zero + 12 * bm < best { best = zero; cx = 0; cy = 0; }
    for &step in &[4i32, 2, 1] {
        for _ in 0..4 {
            let (mut bx_n, mut by_n, mut imp) = (cx, cy, false);
            for &(dx, dy) in &[(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (cx + dx * step, cy + dy * step);
                if nx.abs() > 32 || ny.abs() > 32 { continue; }
                let s = sad_hpel_mb(cur, rf, w, h, bx, by, bw, bh, nx * 2, ny * 2);
                if s < best { best = s; bx_n = nx; by_n = ny; imp = true; }
            }
            if !imp { break; }
            cx = bx_n; cy = by_n;
        }
    }
    let (mut hx, mut hy) = (cx * 2, cy * 2);
    for &(dx, dy) in &[(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
        let s = sad_hpel_mb(cur, rf, w, h, bx, by, bw, bh, cx * 2 + dx, cy * 2 + dy);
        if s + 8 * bm < best { best = s; hx = cx * 2 + dx; hy = cy * 2 + dy; }
    }
    (hx, hy, best)
}

#[allow(clippy::too_many_arguments)]
fn fill_hpel_pred(rp: &[u16], pw: usize, ph: usize, bx: usize, by: usize, bw: usize, bh: usize, hx: i32, hy: i32, pred: &mut [i32; 64]) {
    let (ix0, iy0, fx, fy) = (hx >> 1, hy >> 1, hx & 1, hy & 1);
    if fx == 0 && fy == 0 && bx as i32 + ix0 >= 0 && by as i32 + iy0 >= 0
        && bx as i32 + ix0 + bw as i32 <= pw as i32 && by as i32 + iy0 + bh as i32 <= ph as i32
    {
        for dy in 0..bh {
            let ro = (by as i32 + iy0 + dy as i32) as usize * pw + (bx as i32 + ix0) as usize;
            for dx in 0..bw { pred[dy * 8 + dx] = i32::from(rp[ro + dx]); }
        }
        return;
    }
    let (max_x, max_y) = ((pw as i32 - 1) * 2, (ph as i32 - 1) * 2);
    for dy in 0..bh {
        let ry2 = ((by as i32 + dy as i32) * 2 + hy).clamp(0, max_y);
        let (ry, rfy) = ((ry2 >> 1) as usize, ry2 & 1);
        let ry1 = (ry + 1).min(ph - 1);
        for dx in 0..bw {
            let rx2 = ((bx as i32 + dx as i32) * 2 + hx).clamp(0, max_x);
            let (rx, rfx) = ((rx2 >> 1) as usize, rx2 & 1);
            let rx1 = (rx + 1).min(pw - 1);
            pred[dy * 8 + dx] = match (rfx, rfy) {
                (0, 0) => i32::from(rp[ry * pw + rx]),
                (1, 0) => (i32::from(rp[ry * pw + rx]) + i32::from(rp[ry * pw + rx1]) + 1) >> 1,
                (0, 1) => (i32::from(rp[ry * pw + rx]) + i32::from(rp[ry1 * pw + rx]) + 1) >> 1,
                _ => (i32::from(rp[ry * pw + rx]) + i32::from(rp[ry * pw + rx1])
                    + i32::from(rp[ry1 * pw + rx]) + i32::from(rp[ry1 * pw + rx1]) + 2) >> 2,
            };
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_intra_pred(rec: &[u16], pw: usize, bx: usize, by: usize, bw: usize, bh: usize, mode: u8, mid: i32, pred: &mut [i32; 64]) {
    let (has_l, has_t) = (bx > 0, by > 0);
    if mode == 0 || (!has_l && !has_t) || (mode == 1 && !has_l) || (mode == 2 && !has_t) {
        let (mut sum, mut cnt) = (0i32, 0i32);
        if has_l { for dy in 0..bh { sum += i32::from(rec[(by + dy) * pw + bx - 1]); cnt += 1; } }
        if has_t { for dx in 0..bw { sum += i32::from(rec[(by - 1) * pw + bx + dx]); cnt += 1; } }
        pred.fill(if cnt > 0 { (sum + cnt / 2) / cnt } else { mid });
    } else if mode == 1 {
        for dy in 0..bh {
            let v = i32::from(rec[(by + dy) * pw + bx - 1]);
            for dx in 0..8 { pred[dy * 8 + dx] = v; }
        }
    } else {
        for dx in 0..bw {
            let v = i32::from(rec[(by - 1) * pw + bx + dx]);
            for dy in 0..8 { pred[dy * 8 + dx] = v; }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn choose_intra_mode(cur: &[u16], rec: &[u16], pw: usize, bx: usize, by: usize, bw: usize, bh: usize, mid: i32) -> u8 {
    let (mut best_m, mut best_s, mut pred) = (0u8, i32::MAX, [0i32; 64]);
    for m in 0..3u8 {
        if (m == 1 && bx == 0) || (m == 2 && by == 0) { continue; }
        build_intra_pred(rec, pw, bx, by, bw, bh, m, mid, &mut pred);
        let mut sad = 0i32;
        for dy in 0..bh {
            let ro = (by + dy) * pw + bx;
            for dx in 0..bw { sad += (i32::from(cur[ro + dx]) - pred[dy * 8 + dx]).abs(); }
        }
        if sad < best_s { best_s = sad; best_m = m; }
    }
    best_m
}

fn deblock_plane(p: &mut [u16], w: usize, h: usize, tc: i32, maxv: i32) {
    if tc <= 0 { return; }
    let t4 = tc * 4;
    for y in 0..h {
        let ro = y * w;
        let mut x = 8usize;
        while x + 1 < w {
            let (p1, p0, q0, q1) = (i32::from(p[ro + x - 2]), i32::from(p[ro + x - 1]), i32::from(p[ro + x]), i32::from(p[ro + x + 1]));
            let diff = q0 - p0;
            if diff.abs() < t4 && (p1 - p0).abs() < tc && (q1 - q0).abs() < tc {
                let d = (diff / 3).clamp(-tc, tc);
                p[ro + x - 1] = (p0 + d).clamp(0, maxv) as u16;
                p[ro + x] = (q0 - d).clamp(0, maxv) as u16;
            }
            x += 8;
        }
    }
    let mut y = 8usize;
    while y + 1 < h {
        for x in 0..w {
            let (p1, p0, q0, q1) = (i32::from(p[(y - 2) * w + x]), i32::from(p[(y - 1) * w + x]), i32::from(p[y * w + x]), i32::from(p[(y + 1) * w + x]));
            let diff = q0 - p0;
            if diff.abs() < t4 && (p1 - p0).abs() < tc && (q1 - q0).abs() < tc {
                let d = (diff / 3).clamp(-tc, tc);
                p[(y - 1) * w + x] = (p0 + d).clamp(0, maxv) as u16;
                p[y * w + x] = (q0 - d).clamp(0, maxv) as u16;
            }
        }
        y += 8;
    }
}

#[allow(clippy::too_many_arguments)]
fn enc_8x8(
    cur: &[u16], rec: &mut [u16], pw: usize, bx: usize, by: usize, bw: usize, bh: usize,
    pred: &[i32; 64], qtab: &[i32; 64], is_intra: bool, maxv: i32,
    bands: &mut [Vec<u8>; 64], ovf: &mut Vec<u8>,
) -> bool {
    let mut res = [0i32; 64];
    for dy in 0..bh {
        let ro = (by + dy) * pw + bx;
        for dx in 0..bw { res[dy * 8 + dx] = i32::from(cur[ro + dx]) - pred[dy * 8 + dx]; }
    }
    let (mut coef, mut qcoef, mut dq) = ([0i32; 64], [0i32; 64], [0i32; 64]);
    fdct8x8(&res, &mut coef);
    let skip = quantize_8x8(&coef, qtab, is_intra, &mut qcoef, &mut dq);
    if skip {
        for dy in 0..bh {
            let ro = (by + dy) * pw + bx;
            for dx in 0..bw { rec[ro + dx] = pred[dy * 8 + dx].clamp(0, maxv) as u16; }
        }
        return true;
    }
    let mut irec = [0i32; 64];
    idct8x8(&dq, &mut irec);
    for dy in 0..bh {
        let ro = (by + dy) * pw + bx;
        for dx in 0..bw { rec[ro + dx] = (pred[dy * 8 + dx] + irec[dy * 8 + dx]).clamp(0, maxv) as u16; }
    }
    for (zi, &idx) in ZIGZAG8.iter().enumerate() { push_i16_col(&mut bands[zi], ovf, qcoef[idx]); }
    false
}

#[allow(clippy::too_many_arguments)]
fn dec_8x8(
    rec: &mut [u16], pw: usize, bx: usize, by: usize, bw: usize, bh: usize,
    pred: &[i32; 64], qtab: &[i32; 64], skip: bool, maxv: i32,
    raw: &[u8], band_rng: &[(usize, usize)], bpos: &mut [usize; 64], ovf: &[u8], oi: &mut usize,
) -> Result<(), String> {
    if skip {
        for dy in 0..bh {
            let ro = (by + dy) * pw + bx;
            for dx in 0..bw { rec[ro + dx] = pred[dy * 8 + dx].clamp(0, maxv) as u16; }
        }
        return Ok(());
    }
    let mut dq = [0i32; 64];
    for (zi, &idx) in ZIGZAG8.iter().enumerate() {
        let b = &raw[band_rng[zi].0..band_rng[zi].1];
        dq[idx] = pop_i16_col(b, &mut bpos[zi], ovf, oi)? * qtab[idx];
    }
    let mut irec = [0i32; 64];
    idct8x8(&dq, &mut irec);
    for dy in 0..bh {
        let ro = (by + dy) * pw + bx;
        for dx in 0..bw { rec[ro + dx] = (pred[dy * 8 + dx] + irec[dy * 8 + dx]).clamp(0, maxv) as u16; }
    }
    Ok(())
}

#[inline]
fn chroma_mv(w: usize, h: usize, cw: usize, ch: usize, hx: i32, hy: i32) -> (i32, i32) {
    let chx = if cw < w { hx / 2 } else { hx };
    let chy = if ch < h { hy / 2 } else { hy };
    (chx, chy)
}

#[inline]
fn to_internal(f: &PlanarFrame) -> (PlanarFrame, bool) {
    if f.bits <= 10 { return (f.clone(), false); }
    let shift = |src: &[u16]| src.iter().map(|&v| v >> 6).collect();
    (PlanarFrame { w: f.w, h: f.h, cw: f.cw, ch: f.ch, bits: 10, y: shift(&f.y), u: shift(&f.u), v: shift(&f.v) }, true)
}

#[inline]
fn from_internal(mut f: PlanarFrame, orig_16: bool) -> PlanarFrame {
    if !orig_16 { return f; }
    f.bits = 16;
    for s in f.y.iter_mut().chain(f.u.iter_mut()).chain(f.v.iter_mut()) { *s <<= 6; }
    f
}

/// Encodes a GOP of planar frames using HEVC-T8 DCT, half-pel MC, skip-blocks, and optional deblocking.
pub fn encode_gop_dct(frames: &[PlanarFrame], quality: u8, zstd_level: i32) -> Result<(Vec<u8>, Vec<PlanarFrame>), String> {
    if frames.is_empty() { return Err("empty GOP".into()); }
    let (w, h, cw, ch) = (frames[0].w, frames[0].h, frames[0].cw, frames[0].ch);
    let orig_16 = frames[0].bits > 10;
    let ibits = if frames[0].bits == 8 { 8u8 } else { 10u8 };
    let (maxv, mid, bm) = if ibits == 8 { (255i32, 128i32, 1i32) } else { (1023i32, 512i32, 4i32) };
    let scale = quality_to_dct_scale(quality);
    let qy = build_qtab(scale * bm as f64, false);
    let quv = build_qtab(scale * bm as f64, true);
    let tc = if quality <= 72 { (scale * 3.0).round() as i32 * bm } else { 0 };
    let (nbx, nby) = (w.div_ceil(16), h.div_ceil(16));
    let (mut mb_modes, mut intra_modes, mut skip_bits, mut mv_dx, mut mv_dy, mut ovf) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut bands_y: [Vec<u8>; 64] = std::array::from_fn(|_| Vec::new());
    let mut bands_uv: [Vec<u8>; 64] = std::array::from_fn(|_| Vec::new());
    let mut recs: Vec<PlanarFrame> = Vec::with_capacity(frames.len());
    let mut mb_mv = vec![[0i32; 2]; nbx * nby];
    let mut pred = [0i32; 64];
    let (sx_sub, sy_sub) = (if cw < w { 2 } else { 1 }, if ch < h { 2 } else { 1 });

    for (fi, raw_f) in frames.iter().enumerate() {
        let (cur, _) = to_internal(raw_f);
        let mut rec = PlanarFrame { w, h, cw, ch, bits: ibits, y: vec![0; w * h], u: vec![0; cw * ch], v: vec![0; cw * ch] };
        if fi == 0 {
            for by in (0..h).step_by(8) { for bx in (0..w).step_by(8) {
                let (bw, bh) = ((w - bx).min(8), (h - by).min(8));
                let m = choose_intra_mode(&cur.y, &rec.y, w, bx, by, bw, bh, mid);
                intra_modes.push(m);
                build_intra_pred(&rec.y, w, bx, by, bw, bh, m, mid, &mut pred);
                skip_bits.push(u8::from(enc_8x8(&cur.y, &mut rec.y, w, bx, by, bw, bh, &pred, &qy, true, maxv, &mut bands_y, &mut ovf)));
            }}
            for (cp, rp) in [(&cur.u, &mut rec.u), (&cur.v, &mut rec.v)] {
                for by in (0..ch).step_by(8) { for bx in (0..cw).step_by(8) {
                    let (bw, bh) = ((cw - bx).min(8), (ch - by).min(8));
                    let m = choose_intra_mode(cp, rp, cw, bx, by, bw, bh, mid);
                    intra_modes.push(m);
                    build_intra_pred(rp, cw, bx, by, bw, bh, m, mid, &mut pred);
                    skip_bits.push(u8::from(enc_8x8(cp, rp, cw, bx, by, bw, bh, &pred, &quv, true, maxv, &mut bands_uv, &mut ovf)));
                }}
            }
        } else {
            let prev = &recs[fi - 1];
            mb_mv.fill([0, 0]);
            for myi in 0..nby { for mxi in 0..nbx {
                let (bx, by) = (mxi * 16, myi * 16);
                let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
                let (pmhx, pmhy) = mv_pred(&mb_mv, nbx, mxi, myi);
                let (hx, hy, sad_inter) = search_mv_fast(&cur.y, &prev.y, w, h, bx, by, bw, bh, pmhx, pmhy, bm);
                let mut sad_intra = 0i32;
                for sy in (0..bh).step_by(8) { for sx in (0..bw).step_by(8) {
                    let (sw, sh) = ((bw - sx).min(8), (bh - sy).min(8));
                    let (mut sum, mut cnt) = (0i32, 0i32);
                    if bx + sx > 0 { for dy in 0..sh { sum += i32::from(rec.y[(by + sy + dy) * w + bx + sx - 1]); cnt += 1; } }
                    if by + sy > 0 { for dx in 0..sw { sum += i32::from(rec.y[(by + sy - 1) * w + bx + sx + dx]); cnt += 1; } }
                    let dc = if cnt > 0 { (sum + cnt / 2) / cnt } else { mid };
                    for dy in 0..sh { let ro = (by + sy + dy) * w + bx + sx; for dx in 0..sw { sad_intra += (i32::from(cur.y[ro + dx]) - dc).abs(); } }
                }}
                let use_inter = sad_inter <= sad_intra + 48 * bm;
                mb_modes.push(u8::from(use_inter));
                let (cbx, cby, cbw, cbh) = (bx / sx_sub, by / sy_sub, bw.div_ceil(sx_sub), bh.div_ceil(sy_sub));
                if !use_inter {
                    mb_mv[myi * nbx + mxi] = [0, 0];
                    for sy in (0..bh).step_by(8) { for sx in (0..bw).step_by(8) {
                        let (sw, sh) = ((bw - sx).min(8), (bh - sy).min(8));
                        let m = choose_intra_mode(&cur.y, &rec.y, w, bx + sx, by + sy, sw, sh, mid);
                        intra_modes.push(m);
                        build_intra_pred(&rec.y, w, bx + sx, by + sy, sw, sh, m, mid, &mut pred);
                        skip_bits.push(u8::from(enc_8x8(&cur.y, &mut rec.y, w, bx + sx, by + sy, sw, sh, &pred, &qy, true, maxv, &mut bands_y, &mut ovf)));
                    }}
                    for (cp, rp) in [(&cur.u, &mut rec.u), (&cur.v, &mut rec.v)] {
                        for sy in (0..cbh).step_by(8) { for sx in (0..cbw).step_by(8) {
                            let (sw, sh) = ((cbw - sx).min(8), (cbh - sy).min(8));
                            let m = choose_intra_mode(cp, rp, cw, cbx + sx, cby + sy, sw, sh, mid);
                            intra_modes.push(m);
                            build_intra_pred(rp, cw, cbx + sx, cby + sy, sw, sh, m, mid, &mut pred);
                            skip_bits.push(u8::from(enc_8x8(cp, rp, cw, cbx + sx, cby + sy, sw, sh, &pred, &quv, true, maxv, &mut bands_uv, &mut ovf)));
                        }}
                    }
                } else {
                    mb_mv[myi * nbx + mxi] = [hx, hy];
                    push_i16_col(&mut mv_dx, &mut ovf, hx - pmhx);
                    push_i16_col(&mut mv_dy, &mut ovf, hy - pmhy);
                    for sy in (0..bh).step_by(8) { for sx in (0..bw).step_by(8) {
                        let (sw, sh) = ((bw - sx).min(8), (bh - sy).min(8));
                        fill_hpel_pred(&prev.y, w, h, bx + sx, by + sy, sw, sh, hx, hy, &mut pred);
                        skip_bits.push(u8::from(enc_8x8(&cur.y, &mut rec.y, w, bx + sx, by + sy, sw, sh, &pred, &qy, false, maxv, &mut bands_y, &mut ovf)));
                    }}
                    let (chx, chy) = chroma_mv(w, h, cw, ch, hx, hy);
                    for (cp, pp, rp) in [(&cur.u, &prev.u, &mut rec.u), (&cur.v, &prev.v, &mut rec.v)] {
                        for sy in (0..cbh).step_by(8) { for sx in (0..cbw).step_by(8) {
                            let (sw, sh) = ((cbw - sx).min(8), (cbh - sy).min(8));
                            fill_hpel_pred(pp, cw, ch, cbx + sx, cby + sy, sw, sh, chx, chy, &mut pred);
                            skip_bits.push(u8::from(enc_8x8(cp, rp, cw, cbx + sx, cby + sy, sw, sh, &pred, &quv, false, maxv, &mut bands_uv, &mut ovf)));
                        }}
                    }
                }
            }}
        }
        if tc > 0 { deblock_plane(&mut rec.y, w, h, tc, maxv); }
        recs.push(rec);
    }

    let mut all: Vec<&[u8]> = Vec::with_capacity(6 + 128);
    all.extend([mb_modes.as_slice(), intra_modes.as_slice(), skip_bits.as_slice(), mv_dx.as_slice(), mv_dy.as_slice(), ovf.as_slice()]);
    for b in &bands_y { all.push(b.as_slice()); }
    for b in &bands_uv { all.push(b.as_slice()); }
    let blob = pack_zstd_streams(&all, zstd_level)?;
    let out_recs = recs.into_iter().map(|r| from_internal(r, orig_16)).collect();
    Ok((blob, out_recs))
}

/// Decodes a GOP compressed by `encode_gop_dct` with exact in-loop parity.
#[allow(clippy::too_many_arguments)]
pub fn decode_gop_dct(
    blob: &[u8], n_frames: usize, w: usize, h: usize, cw: usize, ch: usize, bits: u8, quality: u8,
) -> Result<Vec<PlanarFrame>, String> {
    let orig_16 = bits > 10;
    let ibits = if bits == 8 { 8u8 } else { 10u8 };
    let (maxv, mid, bm) = if ibits == 8 { (255i32, 128i32, 1i32) } else { (1023i32, 512i32, 4i32) };
    let scale = quality_to_dct_scale(quality);
    let qy = build_qtab(scale * bm as f64, false);
    let quv = build_qtab(scale * bm as f64, true);
    let tc = if quality <= 72 { (scale * 3.0).round() as i32 * bm } else { 0 };
    let (raw, rng) = unpack_zstd_streams(blob, 134)?;
    let (mb_modes, intra_modes, skip_bits) = (&raw[rng[0].0..rng[0].1], &raw[rng[1].0..rng[1].1], &raw[rng[2].0..rng[2].1]);
    let (mv_dx, mv_dy, ovf) = (&raw[rng[3].0..rng[3].1], &raw[rng[4].0..rng[4].1], &raw[rng[5].0..rng[5].1]);
    let (by_rng, buv_rng) = (&rng[6..70], &rng[70..134]);
    let (mut mi, mut ii, mut si, mut mxi_p, mut myi_p, mut oi) = (0, 0, 0, 0, 0, 0);
    let (mut bpos_y, mut bpos_uv) = ([0usize; 64], [0usize; 64]);
    let (nbx, nby) = (w.div_ceil(16), h.div_ceil(16));
    let (sx_sub, sy_sub) = (if cw < w { 2 } else { 1 }, if ch < h { 2 } else { 1 });
    let mut recs: Vec<PlanarFrame> = Vec::with_capacity(n_frames);
    let mut mb_mv = vec![[0i32; 2]; nbx * nby];
    let mut pred = [0i32; 64];
    let pop_u8 = |s: &[u8], i: &mut usize| -> Result<u8, String> {
        let v = *s.get(*i).ok_or("truncated DCT flag stream")?; *i += 1; Ok(v)
    };

    for fi in 0..n_frames {
        let mut rec = PlanarFrame { w, h, cw, ch, bits: ibits, y: vec![0; w * h], u: vec![0; cw * ch], v: vec![0; cw * ch] };
        if fi == 0 {
            for by in (0..h).step_by(8) { for bx in (0..w).step_by(8) {
                let (bw, bh) = ((w - bx).min(8), (h - by).min(8));
                let m = pop_u8(intra_modes, &mut ii)?;
                build_intra_pred(&rec.y, w, bx, by, bw, bh, m, mid, &mut pred);
                let sk = pop_u8(skip_bits, &mut si)? != 0;
                dec_8x8(&mut rec.y, w, bx, by, bw, bh, &pred, &qy, sk, maxv, &raw, by_rng, &mut bpos_y, ovf, &mut oi)?;
            }}
            for rp in [&mut rec.u, &mut rec.v] {
                for by in (0..ch).step_by(8) { for bx in (0..cw).step_by(8) {
                    let (bw, bh) = ((cw - bx).min(8), (ch - by).min(8));
                    let m = pop_u8(intra_modes, &mut ii)?;
                    build_intra_pred(rp, cw, bx, by, bw, bh, m, mid, &mut pred);
                    let sk = pop_u8(skip_bits, &mut si)? != 0;
                    dec_8x8(rp, cw, bx, by, bw, bh, &pred, &quv, sk, maxv, &raw, buv_rng, &mut bpos_uv, ovf, &mut oi)?;
                }}
            }
        } else {
            let prev = &recs[fi - 1];
            mb_mv.fill([0, 0]);
            for myi in 0..nby { for mxi in 0..nbx {
                let (bx, by) = (mxi * 16, myi * 16);
                let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
                let (cbx, cby, cbw, cbh) = (bx / sx_sub, by / sy_sub, bw.div_ceil(sx_sub), bh.div_ceil(sy_sub));
                let use_inter = pop_u8(mb_modes, &mut mi)? != 0;
                if !use_inter {
                    mb_mv[myi * nbx + mxi] = [0, 0];
                    for sy in (0..bh).step_by(8) { for sx in (0..bw).step_by(8) {
                        let (sw, sh) = ((bw - sx).min(8), (bh - sy).min(8));
                        let m = pop_u8(intra_modes, &mut ii)?;
                        build_intra_pred(&rec.y, w, bx + sx, by + sy, sw, sh, m, mid, &mut pred);
                        let sk = pop_u8(skip_bits, &mut si)? != 0;
                        dec_8x8(&mut rec.y, w, bx + sx, by + sy, sw, sh, &pred, &qy, sk, maxv, &raw, by_rng, &mut bpos_y, ovf, &mut oi)?;
                    }}
                    for rp in [&mut rec.u, &mut rec.v] {
                        for sy in (0..cbh).step_by(8) { for sx in (0..cbw).step_by(8) {
                            let (sw, sh) = ((cbw - sx).min(8), (cbh - sy).min(8));
                            let m = pop_u8(intra_modes, &mut ii)?;
                            build_intra_pred(rp, cw, cbx + sx, cby + sy, sw, sh, m, mid, &mut pred);
                            let sk = pop_u8(skip_bits, &mut si)? != 0;
                            dec_8x8(rp, cw, cbx + sx, cby + sy, sw, sh, &pred, &quv, sk, maxv, &raw, buv_rng, &mut bpos_uv, ovf, &mut oi)?;
                        }}
                    }
                } else {
                    let (pmhx, pmhy) = mv_pred(&mb_mv, nbx, mxi, myi);
                    let hx = pmhx + pop_i16_col(mv_dx, &mut mxi_p, ovf, &mut oi)?;
                    let hy = pmhy + pop_i16_col(mv_dy, &mut myi_p, ovf, &mut oi)?;
                    mb_mv[myi * nbx + mxi] = [hx, hy];
                    for sy in (0..bh).step_by(8) { for sx in (0..bw).step_by(8) {
                        let (sw, sh) = ((bw - sx).min(8), (bh - sy).min(8));
                        fill_hpel_pred(&prev.y, w, h, bx + sx, by + sy, sw, sh, hx, hy, &mut pred);
                        let sk = pop_u8(skip_bits, &mut si)? != 0;
                        dec_8x8(&mut rec.y, w, bx + sx, by + sy, sw, sh, &pred, &qy, sk, maxv, &raw, by_rng, &mut bpos_y, ovf, &mut oi)?;
                    }}
                    let (chx, chy) = chroma_mv(w, h, cw, ch, hx, hy);
                    for (pp, rp) in [(&prev.u, &mut rec.u), (&prev.v, &mut rec.v)] {
                        for sy in (0..cbh).step_by(8) { for sx in (0..cbw).step_by(8) {
                            let (sw, sh) = ((cbw - sx).min(8), (cbh - sy).min(8));
                            fill_hpel_pred(pp, cw, ch, cbx + sx, cby + sy, sw, sh, chx, chy, &mut pred);
                            let sk = pop_u8(skip_bits, &mut si)? != 0;
                            dec_8x8(rp, cw, cbx + sx, cby + sy, sw, sh, &pred, &quv, sk, maxv, &raw, buv_rng, &mut bpos_uv, ovf, &mut oi)?;
                        }}
                    }
                }
            }}
        }
        if tc > 0 { deblock_plane(&mut rec.y, w, h, tc, maxv); }
        recs.push(rec);
    }
    Ok(recs.into_iter().map(|r| from_internal(r, orig_16)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_clip(w: usize, h: usize, cw: usize, ch: usize, bits: u8, n: usize) -> Vec<PlanarFrame> {
        let maxv = if bits == 8 { 255usize } else { 1023usize };
        let sh = if bits == 8 { 0 } else { 2 };
        (0..n).map(|fi| {
            let mut y = vec![0u16; w * h];
            for r in 0..h { for c in 0..w { y[r * w + c] = ((((c + fi * 2) * 3 + (r + fi) * 2) & 0xFF) << sh).min(maxv) as u16; } }
            let u = (0..(cw * ch)).map(|i| ((96 + (i + fi) % 64) << sh).min(maxv) as u16).collect();
            let v = (0..(cw * ch)).map(|i| ((140 + (i * 3 + fi) % 48) << sh).min(maxv) as u16).collect();
            PlanarFrame { w, h, cw, ch, bits, y, u, v }
        }).collect()
    }

    #[test]
    fn test_dct_gop_zero_drift_all_subsamplings_and_depths() {
        for &(w, h, cw, ch, bits) in &[(64, 48, 32, 24, 8), (64, 48, 32, 48, 8), (64, 48, 64, 48, 8), (64, 48, 32, 48, 10)] {
            let clip = synth_clip(w, h, cw, ch, bits, 4);
            for &q in &[92u8, 68, 52] {
                let (blob, enc_recs) = encode_gop_dct(&clip, q, 3).unwrap();
                let dec_recs = decode_gop_dct(&blob, clip.len(), w, h, cw, ch, bits, q).unwrap();
                assert_eq!(enc_recs, dec_recs, "drift detected for {w}x{h} {cw}x{ch} {bits}b q={q}");
                let raw_est = clip.len() * (w * h + 2 * cw * ch) * if bits == 8 { 1 } else { 2 };
                assert!(blob.len() < raw_est, "no shrink for q={q}");
                let maxv = if bits == 8 { 255.0f64 } else { 1023.0f64 };
                let mse: f64 = clip.iter().zip(&dec_recs).flat_map(|(a, b)| a.y.iter().zip(&b.y))
                    .map(|(&o, &r)| { let d = f64::from(o) - f64::from(r); d * d }).sum::<f64>()
                    / (clip.len() * w * h) as f64;
                let psnr = if mse == 0.0 { 99.0 } else { 10.0 * ((maxv * maxv) / mse).log10() };
                assert!(psnr > 34.0, "low PSNR {psnr:.2} dB at q={q} {bits}b");
            }
        }
    }
}
