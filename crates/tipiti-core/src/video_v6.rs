// v1.6.0 slice-parallel LOCO-I Golomb-Rice & NEON/AVX2 padded half-pel hybrid video codec.
use crate::video_jls::{
    BitR, BitW, JlsState, act_ctx16, dec_jls_plane_into, dec_mb_intra, enc_jls_plane, enc_mb_intra,
    jls_k, med3, unzigzag_u8, zigzag_i8,
};
use crate::video_mc::TAG_RAW_ZSTD;
use crate::video_simd::{HpelRef, PaddedRef, mv_pred_16, search_mv_16};
use crate::zstd_ffi;

pub const TAG_V6_INTRA: u8 = 7;
pub const TAG_V6_INTER: u8 = 8;

#[inline(always)]
fn r_u32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}

fn slice_bands(h: usize, ch: usize, n_slices: usize, si: usize) -> (usize, usize, usize, usize) {
    let (c0, c1) = (si * ch / n_slices, (si + 1) * ch / n_slices);
    let y0 = c0 * 2;
    let y1 = if si + 1 == n_slices { h } else { c1 * 2 };
    (y0, y1, c0, c1)
}

/// Encodes an I420 frame as independent horizontal LOCO-I Golomb-Rice slices.
pub fn encode_frame_v6_intra(cur: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let n_slices = if h >= 32 { 4usize } else { 1usize };
    let mut out = Vec::with_capacity(cur.len() * 2 / 3 + 64);
    out.push(TAG_V6_INTRA);
    out.push(n_slices as u8);
    for si in 0..n_slices {
        let (y0, y1, c0, c1) = slice_bands(h, ch, n_slices, si);
        let ey = enc_jls_plane(&cur[y0 * w..y1 * w], w, y1 - y0);
        let eu = enc_jls_plane(&cur[y_sz + c0 * cw..y_sz + c1 * cw], cw, c1 - c0);
        let ev = enc_jls_plane(&cur[y_sz + uv_sz + c0 * cw..y_sz + uv_sz + c1 * cw], cw, c1 - c0);
        out.extend_from_slice(&(ey.len() as u32).to_le_bytes());
        out.extend_from_slice(&(eu.len() as u32).to_le_bytes());
        out.extend_from_slice(&(ev.len() as u32).to_le_bytes());
        out.extend_from_slice(&ey);
        out.extend_from_slice(&eu);
        out.extend_from_slice(&ev);
    }
    out
}

fn dec_frame_v6_intra(blob: &[u8], w: usize, h: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 2 { return Err("truncated V6_INTRA header".into()); }
    let n_slices = usize::from(blob[1]);
    if n_slices == 0 || n_slices > 16 { return Err("invalid V6_INTRA slice count".into()); }
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let mut out = vec![0u8; y_sz + 2 * uv_sz];
    let mut pos = 2usize;
    for si in 0..n_slices {
        if pos + 12 > blob.len() { return Err("truncated V6_INTRA slice header".into()); }
        let (ly, lu, lv) = (r_u32(blob, pos) as usize, r_u32(blob, pos + 4) as usize, r_u32(blob, pos + 8) as usize);
        pos += 12;
        let end = pos.checked_add(ly).and_then(|x| x.checked_add(lu)).and_then(|x| x.checked_add(lv))
            .ok_or("V6_INTRA slice overflow")?;
        if end > blob.len() { return Err("truncated V6_INTRA slice payload".into()); }
        let (y0, y1, c0, c1) = slice_bands(h, ch, n_slices, si);
        dec_jls_plane_into(&blob[pos..pos + ly], w, y1 - y0, &mut out[y0 * w..y1 * w], w)?;
        pos += ly;
        dec_jls_plane_into(&blob[pos..pos + lu], cw, c1 - c0, &mut out[y_sz + c0 * cw..y_sz + c1 * cw], cw)?;
        pos += lu;
        dec_jls_plane_into(&blob[pos..pos + lv], cw, c1 - c0, &mut out[y_sz + uv_sz + c0 * cw..y_sz + uv_sz + c1 * cw], cw)?;
        pos += lv;
    }
    if pos != blob.len() { return Err("trailing bytes in V6_INTRA frame".into()); }
    Ok(out)
}

fn mb_intra_sad_est(cur: &[u8], w: usize, bx: usize, by: usize, bw: usize, bh: usize) -> u32 {
    let (mut sad, mut ly) = (0u32, 0usize);
    while ly < bh {
        let y = by + ly;
        let mut lx = 0usize;
        while lx < bw {
            let x = bx + lx;
            let left = if x > 0 { i32::from(cur[y * w + x - 1]) } else { 128 };
            let up = if y > 0 { i32::from(cur[(y - 1) * w + x]) } else { left };
            let nw = if y > 0 && x > 0 { i32::from(cur[(y - 1) * w + x - 1]) } else { up };
            sad += (i32::from(cur[y * w + x]) - med3(left, up, nw)).unsigned_abs();
            lx += 2;
        }
        ly += 2;
    }
    sad * 4
}

#[allow(clippy::too_many_arguments)]
fn enc_mb_inter_st(
    bw_w: &mut BitW, rn: &mut [u32; 64], ra: &mut [u32; 64], cur: &[u8], mc: &[u8; 256],
    res_abs: &mut [u8], w: usize, bx: usize, by: usize, bw: usize, bh: usize, sq: usize,
) {
    let mut bd = [0i16; 256];
    for ly in 0..bh {
        let (y, row) = (by + ly, (by + ly) * w);
        for lx in 0..bw {
            let x = bx + lx;
            let bp = i32::from(mc[ly * 16 + lx]);
            let dw = if lx > 0 { i32::from(bd[ly * 16 + lx - 1]) } else { 0 };
            let dn = if ly > 0 { i32::from(bd[(ly - 1) * 16 + lx]) } else { 0 };
            let pred = (bp + ((dw + dn) >> 2)).clamp(0, 255);
            let cv = cur[row + x];
            let err = i32::from(cv.wrapping_sub(pred as u8) as i8);
            bd[ly * 16 + lx] = (i32::from(cv) - bp) as i16;
            let aw = if x > 0 { u32::from(res_abs[row + x - 1]) } else { 0 };
            let an = if y > 0 { u32::from(res_abs[(y - 1) * w + x]) } else { 0 };
            let anw = if x > 0 && y > 0 { u32::from(res_abs[(y - 1) * w + x - 1]) } else { 0 };
            let ctx = (sq << 4) | act_ctx16(aw + an + anw);
            bw_w.rice(u32::from(zigzag_i8(err as i8)), jls_k(rn[ctx], ra[ctx]));
            let ae = err.unsigned_abs();
            res_abs[row + x] = ae.min(255) as u8;
            ra[ctx] += ae;
            rn[ctx] += 1;
            if rn[ctx] >= 64 { rn[ctx] = (rn[ctx] >> 1).max(1); ra[ctx] >>= 1; }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn dec_mb_inter_st(
    br: &mut BitR<'_>, rn: &mut [u32; 64], ra: &mut [u32; 64], out: &mut [u8], mc: &[u8; 256],
    res_abs: &mut [u8], w: usize, bx: usize, by: usize, bw: usize, bh: usize, sq: usize,
) -> Result<(), String> {
    let mut bd = [0i16; 256];
    for ly in 0..bh {
        let (y, row) = (by + ly, (by + ly) * w);
        for lx in 0..bw {
            let x = bx + lx;
            let aw = if x > 0 { u32::from(res_abs[row + x - 1]) } else { 0 };
            let an = if y > 0 { u32::from(res_abs[(y - 1) * w + x]) } else { 0 };
            let anw = if x > 0 && y > 0 { u32::from(res_abs[(y - 1) * w + x - 1]) } else { 0 };
            let ctx = (sq << 4) | act_ctx16(aw + an + anw);
            let err = i32::from(unzigzag_u8(br.rice(jls_k(rn[ctx], ra[ctx]))? as u8));
            let bp = i32::from(mc[ly * 16 + lx]);
            let dw = if lx > 0 { i32::from(bd[ly * 16 + lx - 1]) } else { 0 };
            let dn = if ly > 0 { i32::from(bd[(ly - 1) * 16 + lx]) } else { 0 };
            let pred = (bp + ((dw + dn) >> 2)).clamp(0, 255);
            let rec = (pred as u8).wrapping_add(err as i8 as u8);
            out[row + x] = rec;
            bd[ly * 16 + lx] = (i32::from(rec) - bp) as i16;
            let ae = err.unsigned_abs();
            res_abs[row + x] = ae.min(255) as u8;
            ra[ctx] += ae;
            rn[ctx] += 1;
            if rn[ctx] >= 64 { rn[ctx] = (rn[ctx] >> 1).max(1); ra[ctx] >>= 1; }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn enc_chroma_inter(
    cu: &[u8], pref: &PaddedRef, cw: usize, ch: usize, nbx: usize, nby: usize,
    mvs: &[[i16; 2]], is_inter: &[bool], sqs: &[u8],
) -> Vec<u8> {
    let (mut bw_w, mut st) = (BitW::with_capacity(cw * ch / 2 + 64), JlsState::new());
    let (mut rn, mut ra, mut res_abs, mut mc) = ([1u32; 64], [4u32; 64], vec![0u8; cw * ch], [0u8; 256]);
    for myi in 0..nby {
        for mxi in 0..nbx {
            let (mi, bx, by) = (myi * nbx + mxi, mxi * 8, myi * 8);
            let (cbw, cbh) = ((cw - bx).min(8), (ch - by).min(8));
            if is_inter[mi] {
                let (hx, hy) = (i32::from(mvs[mi][0]) / 2, i32::from(mvs[mi][1]) / 2);
                pref.fill_mc_block(bx, by, cbw, cbh, hx, hy, &mut mc);
                enc_mb_inter_st(&mut bw_w, &mut rn, &mut ra, cu, &mc, &mut res_abs, cw, bx, by, cbw, cbh, usize::from(sqs[mi]));
            } else {
                enc_mb_intra(&mut bw_w, &mut st, cu, &mut res_abs, cw, bx, by, cbw, cbh);
            }
        }
    }
    bw_w.finish()
}

#[allow(clippy::too_many_arguments)]
fn dec_chroma_inter(
    enc: &[u8], pref: &PaddedRef, out: &mut [u8], cw: usize, ch: usize, nbx: usize, nby: usize,
    mvs: &[[i16; 2]], is_inter: &[bool], sqs: &[u8],
) -> Result<(), String> {
    let (mut br, mut st) = (BitR::new(enc), JlsState::new());
    let (mut rn, mut ra, mut res_abs, mut mc) = ([1u32; 64], [4u32; 64], vec![0u8; cw * ch], [0u8; 256]);
    for myi in 0..nby {
        for mxi in 0..nbx {
            let (mi, bx, by) = (myi * nbx + mxi, mxi * 8, myi * 8);
            let (cbw, cbh) = ((cw - bx).min(8), (ch - by).min(8));
            if is_inter[mi] {
                let (hx, hy) = (i32::from(mvs[mi][0]) / 2, i32::from(mvs[mi][1]) / 2);
                pref.fill_mc_block(bx, by, cbw, cbh, hx, hy, &mut mc);
                dec_mb_inter_st(&mut br, &mut rn, &mut ra, out, &mc, &mut res_abs, cw, bx, by, cbw, cbh, usize::from(sqs[mi]))?;
            } else {
                dec_mb_intra(&mut br, &mut st, out, &mut res_abs, cw, bx, by, cbw, cbh)?;
            }
        }
    }
    Ok(())
}

/// Encodes an inter I420 frame using NEON/AVX2 padded half-pel MC and fast intra fallback.
pub fn encode_frame_v6_inter(
    cur: &[u8], prev_y: &HpelRef, prev_u: &PaddedRef, prev_v: &PaddedRef, w: usize, h: usize,
) -> Vec<u8> {
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let (cy, cu, cv) = (&cur[..y_sz], &cur[y_sz..y_sz + uv_sz], &cur[y_sz + uv_sz..]);
    let (nbx, nby) = (w.div_ceil(16), h.div_ceil(16));
    let n_mb = nbx * nby;
    let (mut mvs, mut is_inter, mut sqs) = (vec![[0i16; 2]; n_mb], vec![false; n_mb], vec![0u8; n_mb]);
    let (mut tot_inter, mut tot_intra, mut uv_inter, mut uv_intra) = (0u64, 0u64, 0u64, 0u64);
    let mut mc = [0u8; 256];

    // Fast 1-in-4 row probe skips remaining ME on high-motion or clean intra-winning frames.
    let (mut probe_inter, mut probe_intra) = (0u64, 0u64);
    for myi in (0..nby).step_by(4) {
        for mxi in 0..nbx {
            let (mi, bx, by) = (myi * nbx + mxi, mxi * 16, myi * 16);
            let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
            let isad = mb_intra_sad_est(cy, w, bx, by, bw, bh);
            probe_intra += u64::from(isad);
            tot_intra += u64::from(isad);
            if bw == 16 && bh == 16 {
                let (pmhx, pmhy) = mv_pred_16(&mvs, nbx, mxi, myi);
                let (hx, hy, msad) = search_mv_16(cy, w, prev_y, bx, by, pmhx, pmhy);
                probe_inter += u64::from(msad);
                tot_inter += u64::from(msad);
                if msad + 16 < isad {
                    is_inter[mi] = true;
                    mvs[mi] = [hx as i16, hy as i16];
                    sqs[mi] = ((msad / 256) as usize).min(3) as u8;
                    let (cbx, cby, cbw, cbh) = (bx / 2, by / 2, (cw - bx / 2).min(8), (ch - by / 2).min(8));
                    uv_intra += u64::from(mb_intra_sad_est(cu, cw, cbx, cby, cbw, cbh)
                        + mb_intra_sad_est(cv, cw, cbx, cby, cbw, cbh));
                    for (cp, pr) in [(cu, prev_u), (cv, prev_v)] {
                        pr.fill_mc_block(cbx, cby, cbw, cbh, hx / 2, hy / 2, &mut mc);
                        for ly in 0..cbh {
                            let r = (cby + ly) * cw + cbx;
                            for lx in 0..cbw { uv_inter += u64::from(cp[r + lx].abs_diff(mc[ly * 16 + lx])); }
                        }
                    }
                }
            } else {
                probe_inter += u64::from(isad);
                tot_inter += u64::from(isad);
            }
        }
    }
    if probe_inter * 100 >= probe_intra * 96 {
        return encode_frame_v6_intra(cur, w, h);
    }
    for myi in (0..nby).filter(|r| r % 4 != 0) {
        for mxi in 0..nbx {
            let (mi, bx, by) = (myi * nbx + mxi, mxi * 16, myi * 16);
            let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
            let isad = mb_intra_sad_est(cy, w, bx, by, bw, bh);
            tot_intra += u64::from(isad);
            if bw == 16 && bh == 16 {
                let (pmhx, pmhy) = mv_pred_16(&mvs, nbx, mxi, myi);
                let (hx, hy, msad) = search_mv_16(cy, w, prev_y, bx, by, pmhx, pmhy);
                tot_inter += u64::from(msad);
                if msad + 16 < isad {
                    is_inter[mi] = true;
                    mvs[mi] = [hx as i16, hy as i16];
                    sqs[mi] = ((msad / 256) as usize).min(3) as u8;
                    let (cbx, cby, cbw, cbh) = (bx / 2, by / 2, (cw - bx / 2).min(8), (ch - by / 2).min(8));
                    uv_intra += u64::from(mb_intra_sad_est(cu, cw, cbx, cby, cbw, cbh)
                        + mb_intra_sad_est(cv, cw, cbx, cby, cbw, cbh));
                    for (cp, pr) in [(cu, prev_u), (cv, prev_v)] {
                        pr.fill_mc_block(cbx, cby, cbw, cbh, hx / 2, hy / 2, &mut mc);
                        for ly in 0..cbh {
                            let r = (cby + ly) * cw + cbx;
                            for lx in 0..cbw { uv_inter += u64::from(cp[r + lx].abs_diff(mc[ly * 16 + lx])); }
                        }
                    }
                }
            } else { tot_inter += u64::from(isad); }
        }
    }
    if tot_inter * 100 >= tot_intra * 96 {
        return encode_frame_v6_intra(cur, w, h);
    }

    let (mut bw_y, mut st_y) = (BitW::with_capacity(y_sz / 2 + 128), JlsState::new());
    let (mut rn_y, mut ra_y, mut res_y) = ([1u32; 64], [4u32; 64], vec![0u8; y_sz]);
    let mut enc_mvs = vec![[0i16; 2]; n_mb];
    for myi in 0..nby {
        for mxi in 0..nbx {
            let (mi, bx, by) = (myi * nbx + mxi, mxi * 16, myi * 16);
            let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
            let (pmhx, pmhy) = mv_pred_16(&enc_mvs, nbx, mxi, myi);
            let inter = is_inter[mi];
            bw_y.put(u64::from(inter), 1);
            if !inter {
                enc_mvs[mi] = [0, 0];
                enc_mb_intra(&mut bw_y, &mut st_y, cy, &mut res_y, w, bx, by, bw, bh);
            } else {
                let (hx, hy, sq) = (i32::from(mvs[mi][0]), i32::from(mvs[mi][1]), usize::from(sqs[mi]));
                bw_y.rice(u32::from(zigzag_i8((hx - pmhx).clamp(-127, 127) as i8)), 1);
                bw_y.rice(u32::from(zigzag_i8((hy - pmhy).clamp(-127, 127) as i8)), 1);
                bw_y.put(sq as u64, 2);
                enc_mvs[mi] = [hx as i16, hy as i16];
                let (p, ox, oy) = prev_y.plane(hx, hy);
                let rx = (bx as isize + crate::video_simd::PAD as isize + ox) as usize;
                let ry = (by as isize + crate::video_simd::PAD as isize + oy) as usize;
                for ly in 0..bh {
                    let r = (ry + ly) * prev_y.rw + rx;
                    mc[ly * 16..ly * 16 + bw].copy_from_slice(&p[r..r + bw]);
                }
                enc_mb_inter_st(&mut bw_y, &mut rn_y, &mut ra_y, cy, &mc, &mut res_y, w, bx, by, bw, bh, sq);
            }
        }
    }
    let by_buf = bw_y.finish();
    let chroma_inter = uv_inter + 16 < uv_intra;
    let (bu_buf, bv_buf) = if chroma_inter {
        (enc_chroma_inter(cu, prev_u, cw, ch, nbx, nby, &mvs, &is_inter, &sqs),
         enc_chroma_inter(cv, prev_v, cw, ch, nbx, nby, &mvs, &is_inter, &sqs))
    } else {
        (enc_jls_plane(cu, cw, ch), enc_jls_plane(cv, cw, ch))
    };
    let mut out = Vec::with_capacity(14 + by_buf.len() + bu_buf.len() + bv_buf.len());
    out.push(TAG_V6_INTER);
    out.push(u8::from(chroma_inter));
    out.extend_from_slice(&(by_buf.len() as u32).to_le_bytes());
    out.extend_from_slice(&(bu_buf.len() as u32).to_le_bytes());
    out.extend_from_slice(&(bv_buf.len() as u32).to_le_bytes());
    out.extend_from_slice(&by_buf);
    out.extend_from_slice(&bu_buf);
    out.extend_from_slice(&bv_buf);
    out
}

fn dec_frame_v6_inter(
    blob: &[u8], prev_y: &PaddedRef, prev_u: Option<&PaddedRef>, prev_v: Option<&PaddedRef>, w: usize, h: usize,
) -> Result<Vec<u8>, String> {
    if blob.len() < 14 { return Err("truncated V6_INTER header".into()); }
    let chroma_inter = (blob[1] & 1) != 0;
    let (ly, lu, lv) = (r_u32(blob, 2) as usize, r_u32(blob, 6) as usize, r_u32(blob, 10) as usize);
    let end = 14usize.checked_add(ly).and_then(|x| x.checked_add(lu)).and_then(|x| x.checked_add(lv))
        .ok_or("V6_INTER length overflow")?;
    if end != blob.len() { return Err("V6_INTER payload length mismatch".into()); }
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let mut out = vec![0u8; y_sz + 2 * uv_sz];
    let (oy, rest) = out.split_at_mut(y_sz);
    let (ou, ov) = rest.split_at_mut(uv_sz);
    let (nbx, nby) = (w.div_ceil(16), h.div_ceil(16));
    let n_mb = nbx * nby;
    let (mut mvs, mut is_inter, mut sqs) = (vec![[0i16; 2]; n_mb], vec![false; n_mb], vec![0u8; n_mb]);
    let (mut br_y, mut st_y) = (BitR::new(&blob[14..14 + ly]), JlsState::new());
    let (mut rn_y, mut ra_y, mut res_y, mut mc) = ([1u32; 64], [4u32; 64], vec![0u8; y_sz], [0u8; 256]);
    for myi in 0..nby {
        for mxi in 0..nbx {
            let (mi, bx, by) = (myi * nbx + mxi, mxi * 16, myi * 16);
            let (bw, bh) = ((w - bx).min(16), (h - by).min(16));
            let (pmhx, pmhy) = mv_pred_16(&mvs, nbx, mxi, myi);
            if br_y.get_bit()? == 0 {
                mvs[mi] = [0, 0];
                dec_mb_intra(&mut br_y, &mut st_y, oy, &mut res_y, w, bx, by, bw, bh)?;
            } else {
                let hx = pmhx + i32::from(unzigzag_u8(br_y.rice(1)? as u8));
                let hy = pmhy + i32::from(unzigzag_u8(br_y.rice(1)? as u8));
                let sq = br_y.get(2)? as usize;
                is_inter[mi] = true;
                mvs[mi] = [hx as i16, hy as i16];
                sqs[mi] = sq as u8;
                prev_y.fill_mc_block(bx, by, bw, bh, hx, hy, &mut mc);
                dec_mb_inter_st(&mut br_y, &mut rn_y, &mut ra_y, oy, &mc, &mut res_y, w, bx, by, bw, bh, sq)?;
            }
        }
    }
    let (u_sl, v_sl) = (&blob[14 + ly..14 + ly + lu], &blob[14 + ly + lu..end]);
    if chroma_inter {
        let pu = prev_u.ok_or("missing U reference for V6_INTER")?;
        let pv = prev_v.ok_or("missing V reference for V6_INTER")?;
        dec_chroma_inter(u_sl, pu, ou, cw, ch, nbx, nby, &mvs, &is_inter, &sqs)?;
        dec_chroma_inter(v_sl, pv, ov, cw, ch, nbx, nby, &mvs, &is_inter, &sqs)?;
    } else {
        dec_jls_plane_into(u_sl, cw, ch, ou, cw)?;
        dec_jls_plane_into(v_sl, cw, ch, ov, cw)?;
    }
    Ok(out)
}

/// Decodes a single V6 (`TAG_V6_INTRA`, `TAG_V6_INTER`) or `TAG_RAW_ZSTD` frame.
pub fn decode_frame_v6(
    blob: &[u8], prev_y: Option<&PaddedRef>, prev_u: Option<&PaddedRef>, prev_v: Option<&PaddedRef>, w: usize, h: usize,
) -> Result<Vec<u8>, String> {
    if blob.is_empty() { return Err("empty V6 video frame".into()); }
    match blob[0] {
        TAG_RAW_ZSTD => zstd_ffi::decompress(&blob[1..], w * h * 3 / 2),
        TAG_V6_INTRA => dec_frame_v6_intra(blob, w, h),
        TAG_V6_INTER => {
            let py = prev_y.ok_or("missing Y reference for V6_INTER")?;
            dec_frame_v6_inter(blob, py, prev_u, prev_v, w, h)
        }
        other => Err(format!("unsupported V6 video frame tag {other}")),
    }
}

/// Encodes one native I420 frame with zero-regret fallback to zstd.
pub fn encode_frame_v6_mdl(
    cur: &[u8], prev_y: Option<&HpelRef>, prev_u: Option<&PaddedRef>, prev_v: Option<&PaddedRef>,
    w: usize, h: usize, zstd_level: i32,
) -> Result<Vec<u8>, String> {
    let mut enc = match (prev_y, prev_u, prev_v) {
        (Some(py), Some(pu), Some(pv)) => encode_frame_v6_inter(cur, py, pu, pv, w, h),
        _ => encode_frame_v6_intra(cur, w, h),
    };
    if enc.len() * 100 >= cur.len() * 95
        && let Ok(z) = zstd_ffi::compress(cur, zstd_level)
        && 1 + z.len() < enc.len()
    {
        enc.clear();
        enc.reserve(1 + z.len());
        enc.push(TAG_RAW_ZSTD);
        enc.extend_from_slice(&z);
    }
    Ok(enc)
}

/// Encodes a GOP of native I420 frames into VID2 mode-2 payload (`vp[0] == 2`).
pub fn encode_gop_v6(frames: &[&[u8]], w: usize, h: usize, zstd_level: i32) -> Result<Vec<u8>, String> {
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let mut vp = Vec::with_capacity(frames.len() * cur_est(w, h) + 1);
    vp.push(2u8);
    let (mut py, mut pu, mut pv) = (None::<HpelRef>, None::<PaddedRef>, None::<PaddedRef>);
    for (fi, &cur) in frames.iter().enumerate() {
        let enc = encode_frame_v6_mdl(cur, py.as_ref(), pu.as_ref(), pv.as_ref(), w, h, zstd_level)?;
        vp.extend_from_slice(&(enc.len() as u32).to_le_bytes());
        vp.extend_from_slice(&enc);
        if fi + 1 < frames.len() {
            py = Some(HpelRef::build(&cur[..y_sz], w, h));
            pu = Some(PaddedRef::build(&cur[y_sz..y_sz + uv_sz], cw, ch));
            pv = Some(PaddedRef::build(&cur[y_sz + uv_sz..], cw, ch));
        }
    }
    Ok(vp)
}

#[inline(always)]
fn cur_est(w: usize, h: usize) -> usize { w * h * 3 / 4 }

/// Decodes a VID2 mode-2 payload back into exact I420 frames.
pub fn decode_gop_v6(vp: &[u8], n_frames: usize, w: usize, h: usize) -> Result<Vec<Vec<u8>>, String> {
    if vp.first() != Some(&2) { return Err("invalid VID2 V6 mode byte".into()); }
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let (mut pos, mut out) = (1usize, Vec::with_capacity(n_frames));
    let (mut py, mut pu, mut pv) = (None::<PaddedRef>, None::<PaddedRef>, None::<PaddedRef>);
    for fi in 0..n_frames {
        if pos + 4 > vp.len() { return Err("truncated VID2 V6 frame len".into()); }
        let flen = r_u32(vp, pos) as usize;
        pos += 4;
        let end = pos.checked_add(flen).ok_or("VID2 V6 frame overflow")?;
        if end > vp.len() { return Err("truncated VID2 V6 frame payload".into()); }
        let fr = decode_frame_v6(&vp[pos..end], py.as_ref(), pu.as_ref(), pv.as_ref(), w, h)?;
        pos = end;
        if fi + 1 < n_frames {
            let next_tag = vp.get(pos + 4).copied();
            let next_flags = vp.get(pos + 5).copied().unwrap_or(0);
            if next_tag == Some(TAG_V6_INTER) {
                py = Some(PaddedRef::build(&fr[..y_sz], w, h));
                if (next_flags & 1) != 0 {
                    pu = Some(PaddedRef::build(&fr[y_sz..y_sz + uv_sz], cw, ch));
                    pv = Some(PaddedRef::build(&fr[y_sz + uv_sz..], cw, ch));
                } else {
                    pu = None;
                    pv = None;
                }
            } else {
                py = None;
                pu = None;
                pv = None;
            }
        }
        out.push(fr);
    }
    if pos != vp.len() { return Err("trailing bytes in VID2 V6 payload".into()); }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synth_gop(w: usize, h: usize) -> Vec<Vec<u8>> {
        let fsz = w * h * 3 / 2;
        let mut s = 0xDEAD_BEEFu32;
        let mut f0 = vec![0u8; fsz];
        for (i, b) in f0.iter_mut().enumerate() {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            *b = if i / w < 4 { 80 } else { (((i % w) * 3 + (i / w) * 2) as u8).wrapping_add((s >> 27) as u8) };
        }
        let (mut f1, mut f2) = (f0.clone(), f0.clone());
        for y in 4..(h - 4) {
            for x in 4..(w - 4) {
                f1[y * w + x] = f0[(y - 2) * w + (x - 3)];
                f2[y * w + x] = f1[(y - 1) * w + (x - 2)];
            }
        }
        vec![f0, f1, f2]
    }

    #[test]
    fn v6_gop_aligned_and_unaligned_round_trip() {
        for (w, h) in [(64, 48), (72, 52)] {
            let gop = synth_gop(w, h);
            let refs: Vec<&[u8]> = gop.iter().map(Vec::as_slice).collect();
            let enc = encode_gop_v6(&refs, w, h, 3).unwrap();
            let dec = decode_gop_v6(&enc, gop.len(), w, h).unwrap();
            assert_eq!(dec, gop, "V6 GOP mismatch at {w}x{h}");
        }
    }
}
