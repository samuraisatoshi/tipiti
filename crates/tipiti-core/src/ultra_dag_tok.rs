// Token-LF-WT-BWT: Prefix-interval Wavelet Tree over pi_fwd-sorted token alphabet (K<=4096).
use crate::ultra_rc::{RC_PROB_INIT, RcDec, RcEnc};
use crate::ultra_sais::sais;
use std::collections::BinaryHeap;

struct WtLuts { stretch: [i16; 4096], squash: [u16; 4096] }

fn build_luts() -> Box<WtLuts> {
    let mut l = Box::new(WtLuts { stretch: [0; 4096], squash: [0; 4096] });
    for (p, slot) in l.stretch.iter_mut().enumerate() {
        let pf = (p.clamp(1, 4095) as f64) / 4096.0;
        *slot = (((pf / (1.0 - pf)).ln() * 256.0).round() as i32).clamp(-2047, 2047) as i16;
    }
    for (x, slot) in l.squash.iter_mut().enumerate() {
        let xf = ((x as i32) - 2048) as f64 / 256.0;
        *slot = (4096.0 / (1.0 + (-xf).exp())).round().clamp(1.0, 4095.0) as u16;
    }
    l
}

#[derive(Clone, Copy)]
struct TokNode { lo: u16, split_sym: u16, left: u16, right: u16, weight: u32 }

fn build_interval_tree(active_syms: &[u16], counts: &[u32], lo: usize, hi: usize, nodes: &mut Vec<TokNode>) -> u16 {
    if hi - lo == 1 {
        let id = nodes.len() as u16;
        nodes.push(TokNode { lo: lo as u16, split_sym: active_syms[lo], left: u16::MAX, right: u16::MAX, weight: counts[active_syms[lo] as usize] });
        return id;
    }
    let mut tot = 0u64;
    for &s in &active_syms[lo..hi] { tot += u64::from(counts[s as usize]); }
    let (half, mut acc, mut mid, mut best_diff) = (tot / 2, 0u64, lo + 1, u64::MAX);
    for i in (lo + 1)..hi {
        acc += u64::from(counts[active_syms[i - 1] as usize]);
        let diff = acc.abs_diff(half);
        if diff < best_diff { best_diff = diff; mid = i; }
    }
    let left = build_interval_tree(active_syms, counts, lo, mid, nodes);
    let right = build_interval_tree(active_syms, counts, mid, hi, nodes);
    let id = nodes.len() as u16;
    nodes.push(TokNode { lo: lo as u16, split_sym: active_syms[mid], left, right, weight: nodes[left as usize].weight.saturating_add(nodes[right as usize].weight) });
    id
}

#[inline(always)]
fn gap_class(d_prev: u32, d_next: u32) -> usize {
    match (d_prev == 1, d_next == 1, d_prev <= 8) {
        (true, true, _) => 0, (true, false, _) => 1,
        (false, true, true) => 2, (false, true, false) => 3,
        (false, false, true) => 4, (false, false, false) => 5,
    }
}

#[inline(always)]
fn run_bucket(r: u32) -> usize {
    match r { 0 => 0, 1 => 1, 2..=3 => 2, 4..=7 => 3, 8..=15 => 4, 16..=31 => 5, 32..=63 => 6, _ => 7 }
}

#[inline(always)]
fn adapt(p: &mut u16, bit: bool, shift: u32) {
    let mut v = u32::from(*p);
    if !bit { v += (4096 - v) >> shift; } else { v -= v >> shift; }
    *p = v.clamp(1, 4095) as u16;
}

struct TokModel {
    p_fast: u16,
    p_med: u16,
    p_run: [u16; 2 * 8 * 6 * 4],
    p_f1: [u16; 1024 * 8],
    p_f2: [u16; 4096 * 4],
    w: [[i32; 4]; 4],
}

impl TokModel {
    fn new() -> Box<Self> {
        Box::new(Self {
            p_fast: RC_PROB_INIT, p_med: RC_PROB_INIT,
            p_run: [RC_PROB_INIT; 2 * 8 * 6 * 4], p_f1: [RC_PROB_INIT; 1024 * 8],
            p_f2: [RC_PROB_INIT; 4096 * 4], w: [[256, 384, 320, 256]; 4],
        })
    }
    fn reset(&mut self) {
        self.p_fast = RC_PROB_INIT; self.p_med = RC_PROB_INIT;
        self.p_run.fill(RC_PROB_INIT); self.p_f1.fill(RC_PROB_INIT);
        self.p_f2.fill(RC_PROB_INIT); self.w = [[256, 384, 320, 256]; 4];
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn step(
        &mut self, bit: Option<bool>, luts: &WtLuts, f1: u16, f2v: u16, f3v: u16,
        d_prev: u32, d_next: u32, same_f1: bool, same_f2: bool,
        eq_p: usize, eq_n: usize, run_bit: usize, run_len: u32, hist4: usize,
        rc_enc: Option<&mut RcEnc>, rc_dec: Option<&mut RcDec<'_>>,
    ) -> bool {
        let beta = if same_f1 && same_f2 && d_prev == 1 { 0usize }
            else if same_f1 && same_f2 && d_prev <= 8 { 1 }
            else if same_f1 && d_prev <= 64 { 2 } else { 3 };
        let i_f1 = ((usize::from(f1) & 1023) << 3) | (hist4 & 7);
        if beta == 3 { self.p_fast = self.p_f1[i_f1]; }
        else if beta == 2 { self.p_fast = ((u32::from(self.p_fast) + u32::from(self.p_f1[i_f1])) >> 1) as u16; }
        let i_run = (((run_bit * 8 + run_bucket(run_len)) * 6 + gap_class(d_prev, d_next)) * 4) + beta;
        let i_f2 = if (f2v & 0x8000) != 0 {
            let h = (usize::from(f1).wrapping_mul(131)
                ^ usize::from(f2v & 0x7FFF).wrapping_mul(257)
                ^ usize::from(if (f3v & 0x8000) != 0 { f3v & 0x7FFF } else { 0 }).wrapping_mul(37)) & 4095;
            (h << 2) | (hist4 & 3)
        } else {
            (((eq_p << 1) | eq_n) << 4 | hist4) & ((4096 * 4) - 1)
        };
        let p0_loc = ((u32::from(self.p_fast) * 3 + u32::from(self.p_med)) >> 2).clamp(1, 4095) as u16;
        let xs = [
            luts.stretch[p0_loc as usize], luts.stretch[self.p_run[i_run] as usize],
            luts.stretch[self.p_f1[i_f1] as usize], luts.stretch[self.p_f2[i_f2] as usize],
        ];
        let w = &mut self.w[beta];
        let sum = i64::from(w[0]) * i64::from(xs[0]) + i64::from(w[1]) * i64::from(xs[1])
            + i64::from(w[2]) * i64::from(xs[2]) + i64::from(w[3]) * i64::from(xs[3]);
        let p0 = luts.squash[((sum >> 10) + 2048).clamp(0, 4095) as usize].clamp(1, 4095);
        let b = match (bit, rc_enc, rc_dec) {
            (Some(bv), Some(enc), None) => { enc.enc_bit_p(p0, bv); bv }
            (None, None, Some(dec)) => dec.dec_bit_p(p0),
            _ => false,
        };
        let err = if !b { 4095i32 - i32::from(p0) } else { -i32::from(p0) };
        for k in 0..4 { w[k] = (w[k] + ((err * i32::from(xs[k])) >> 16)).clamp(-8192, 8192); }
        adapt(&mut self.p_fast, b, 2);
        adapt(&mut self.p_med, b, 4);
        adapt(&mut self.p_run[i_run], b, 4);
        adapt(&mut self.p_f1[i_f1], b, 4);
        adapt(&mut self.p_f2[i_f2], b, 4);
        b
    }
}

fn build_order(nodes: &[TokNode], root: u16) -> Vec<u16> {
    let mut order = Vec::new();
    let mut heap = BinaryHeap::<(u32, u16)>::new();
    if nodes[root as usize].left != u16::MAX { heap.push((nodes[root as usize].weight, root)); }
    while let Some((_, nid)) = heap.pop() {
        order.push(nid);
        let nd = nodes[nid as usize];
        for c in [nd.left, nd.right] {
            if nodes[c as usize].left != u16::MAX { heap.push((nodes[c as usize].weight, c)); }
        }
    }
    order
}

fn bwt_tok_fwd(syms: &[u16], k: usize) -> (u32, Vec<u16>) {
    let n = syms.len();
    if n == 0 { return (0, Vec::new()); }
    let mut s = Vec::with_capacity(n + 1);
    for &t in syms { s.push(u32::from(t) + 1); }
    s.push(0);
    let sa = sais(&s, k + 1);
    let (mut lcol, mut srow) = (Vec::with_capacity(n), 0u32);
    for (pos, &p) in sa.iter().enumerate() {
        if p == 0 { srow = pos as u32; } else { lcol.push(syms[(p - 1) as usize]); }
    }
    (srow, lcol)
}

fn bwt_tok_inv(srow: u32, lcol: &[u16], k: usize) -> Result<Vec<u16>, String> {
    let n = lcol.len();
    if n == 0 { return Ok(Vec::new()); }
    let mut counts = vec![0u32; k];
    for &t in lcol {
        if (t as usize) >= k { return Err("tok sym oob".into()); }
        counts[t as usize] += 1;
    }
    let (mut base, mut sum) = (vec![0u32; k], 1u32);
    for c in 0..k { base[c] = sum; sum = sum.checked_add(counts[c]).ok_or("tok count overflow")?; }
    let (mut lf, mut cur) = (vec![0u32; n], base);
    for i in 0..n { let c = lcol[i] as usize; lf[i] = cur[c]; cur[c] += 1; }
    let (mut out, mut r) = (vec![0u16; n], 0u32);
    for i in (0..n).rev() {
        let idx = if r < srow { r } else { r.checked_sub(1).ok_or("tok bwt underflow")? } as usize;
        out[i] = *lcol.get(idx).ok_or("tok bwt inv oob")?;
        r = lf[idx];
    }
    Ok(out)
}

#[inline(always)]
fn sym_at_row(r: u32, base: &[u32], active_syms: &[u16], f_cur: &mut usize) -> u16 {
    if r == 0 { return 0; }
    let max_i = active_syms.len().saturating_sub(1);
    while *f_cur < max_i && r >= base[active_syms[*f_cur + 1] as usize] { *f_cur += 1; }
    active_syms[*f_cur]
}

fn induce_lf(sym: u16, idx: &[u32], srow: u32, base: &[u32], active_syms: &[u16], f2: &mut [u16], f3: &mut [u16]) {
    let (mut f_cur, dst) = (0usize, base[sym as usize] as usize);
    for (j, &u) in idx.iter().enumerate() {
        let r = if u < srow { u } else { u + 1 };
        let f_r = if r == 0 { 0x3FFF } else { sym_at_row(r, base, active_syms, &mut f_cur) };
        let q = dst + j;
        if let Some(s2) = f2.get_mut(q) { *s2 = 0x8000 | f_r; }
        let pf2 = f2.get(r as usize).copied().unwrap_or(0);
        if (pf2 & 0x8000) != 0 && let Some(s3) = f3.get_mut(q) { *s3 = pf2; }
    }
}

pub(crate) fn compress_lf_wt_tokens(syms: &[u16], k: usize) -> Vec<u8> {
    let (n, luts) = (syms.len(), build_luts());
    let (srow, lcol) = bwt_tok_fwd(syms, k);
    let mut counts = vec![0u32; k];
    for &t in &lcol { counts[t as usize] += 1; }
    let (mut base, mut sum, mut active_syms) = (vec![0u32; k], 1u32, Vec::new());
    for c in 0..k {
        base[c] = sum;
        if counts[c] > 0 { active_syms.push(c as u16); sum += counts[c]; }
    }
    let mut out = Vec::with_capacity(n / 2 + 256);
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&(k as u16).to_le_bytes());
    out.extend_from_slice(&srow.to_le_bytes());
    out.extend_from_slice(&(active_syms.len() as u16).to_le_bytes());
    let mut prev_s = 0i32;
    for &s in &active_syms {
        write_varint(&mut out, (i32::from(s) - prev_s) as u32);
        prev_s = i32::from(s) + 1;
        write_varint(&mut out, counts[s as usize]);
    }
    if active_syms.len() <= 1 { return out; }
    let mut nodes = Vec::with_capacity(active_syms.len() * 2);
    let root = build_interval_tree(&active_syms, &counts, 0, active_syms.len(), &mut nodes);
    let mut enc = RcEnc::with_capacity(n / 2 + 128);
    let mut active_idx: Vec<Vec<u32>> = vec![Vec::new(); nodes.len()];
    active_idx[root as usize] = (0..n as u32).collect();
    let (mut f2, mut f3, mut cls, mut next_cid, mut model) = (vec![0u16; n + 1], vec![0u16; n + 1], vec![0u16; n], 1u16, TokModel::new());
    for nid in build_order(&nodes, root) {
        let nd = nodes[nid as usize];
        let idx = std::mem::take(&mut active_idx[nid as usize]);
        let mut idx_l = Vec::with_capacity(nodes[nd.left as usize].weight as usize);
        let mut idx_r = Vec::with_capacity(nodes[nd.right as usize].weight as usize);
        model.reset();
        let (mut f_cur, mut prev_f1, mut prev_f2, mut run_bit, mut run_len, mut hist4) = (0usize, u16::MAX, 0u16, 0usize, 0u32, 0usize);
        let nlen = idx.len();
        for (kk, &u) in idx.iter().enumerate() {
            let r = if u < srow { u } else { u + 1 };
            let f1 = sym_at_row(r, &base, &active_syms, &mut f_cur);
            let (f2v, f3v) = (f2[r as usize], f3[r as usize]);
            let d_prev = if kk == 0 { u + 1 } else { u - idx[kk - 1] };
            let d_next = if kk + 1 == nlen { n as u32 - u } else { idx[kk + 1] - u };
            let cu = cls[u as usize];
            let eq_p = usize::from(u > 0 && cls[(u - 1) as usize] == cu);
            let eq_n = usize::from((u as usize) + 1 < n && cls[(u + 1) as usize] == cu);
            let bit = lcol[u as usize] >= nd.split_sym;
            model.step(Some(bit), &luts, f1, f2v, f3v, d_prev, d_next, kk > 0 && f1 == prev_f1, kk > 0 && f2v == prev_f2, eq_p, eq_n, run_bit, run_len, hist4, Some(&mut enc), None);
            if usize::from(bit) == run_bit { run_len += 1; } else { run_bit = usize::from(bit); run_len = 1; }
            hist4 = ((hist4 << 1) | usize::from(bit)) & 15;
            prev_f1 = f1; prev_f2 = f2v;
            if bit { idx_r.push(u); } else { idx_l.push(u); }
        }
        let cid_l = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        let cid_r = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        for &u in &idx_l { cls[u as usize] = cid_l; }
        for &u in &idx_r { cls[u as usize] = cid_r; }
        if nodes[nd.left as usize].left == u16::MAX { induce_lf(active_syms[nodes[nd.left as usize].lo as usize], &idx_l, srow, &base, &active_syms, &mut f2, &mut f3); } else { active_idx[nd.left as usize] = idx_l; }
        if nodes[nd.right as usize].left == u16::MAX { induce_lf(active_syms[nodes[nd.right as usize].lo as usize], &idx_r, srow, &base, &active_syms, &mut f2, &mut f3); } else { active_idx[nd.right as usize] = idx_r; }
    }
    let payload = enc.finish();
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

pub(crate) fn decompress_lf_wt_tokens(data: &[u8], max_tokens: usize) -> Result<Vec<u16>, String> {
    if data.len() < 12 { return Err("tok_wt short".into()); }
    let n = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let k = u16::from_le_bytes([data[4], data[5]]) as usize;
    let srow = u32::from_le_bytes([data[6], data[7], data[8], data[9]]);
    let na = u16::from_le_bytes([data[10], data[11]]) as usize;
    if n > max_tokens || k > 4096 || na > k { return Err("tok_wt header bounds exceeded".into()); }
    let (mut pos, mut counts, mut active_syms, mut prev_s) = (12usize, vec![0u32; k], Vec::with_capacity(na), 0i32);
    for _ in 0..na {
        let s = prev_s.checked_add(read_varint(data, &mut pos)? as i32).ok_or("tok_wt sym overflow")?;
        if s < 0 || (s as usize) >= k { return Err("tok_wt sym oob".into()); }
        prev_s = s + 1;
        counts[s as usize] = read_varint(data, &mut pos)?;
        active_syms.push(s as u16);
    }
    if na == 0 { return Ok(Vec::new()); }
    if na == 1 { return Ok(vec![active_syms[0]; n]); }
    let (mut base, mut sum) = (vec![0u32; k], 1u32);
    for &s in &active_syms { base[s as usize] = sum; sum = sum.checked_add(counts[s as usize]).ok_or("tok_wt sum overflow")?; }
    if (sum - 1) as usize != n { return Err("tok_wt count mismatch".into()); }
    if pos + 4 > data.len() { return Err("tok_wt plen eof".into()); }
    let plen = u32::from_le_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
    pos += 4;
    if pos.checked_add(plen) != Some(data.len()) { return Err("tok_wt payload len mismatch".into()); }
    let luts = build_luts();
    let mut nodes = Vec::with_capacity(na * 2);
    let root = build_interval_tree(&active_syms, &counts, 0, na, &mut nodes);
    let mut dec = RcDec::new(&data[pos..]);
    let mut active_idx: Vec<Vec<u32>> = vec![Vec::new(); nodes.len()];
    active_idx[root as usize] = (0..n as u32).collect();
    let (mut f2, mut f3, mut cls, mut lcol, mut next_cid, mut model) = (vec![0u16; n + 1], vec![0u16; n + 1], vec![0u16; n], vec![0u16; n], 1u16, TokModel::new());
    for nid in build_order(&nodes, root) {
        let nd = nodes[nid as usize];
        let idx = std::mem::take(&mut active_idx[nid as usize]);
        let mut idx_l = Vec::with_capacity(nodes[nd.left as usize].weight as usize);
        let mut idx_r = Vec::with_capacity(nodes[nd.right as usize].weight as usize);
        model.reset();
        let (mut f_cur, mut prev_f1, mut prev_f2, mut run_bit, mut run_len, mut hist4) = (0usize, u16::MAX, 0u16, 0usize, 0u32, 0usize);
        let nlen = idx.len();
        for (kk, &u) in idx.iter().enumerate() {
            let r = if u < srow { u } else { u + 1 };
            let f1 = sym_at_row(r, &base, &active_syms, &mut f_cur);
            let (f2v, f3v) = (f2.get(r as usize).copied().unwrap_or(0), f3.get(r as usize).copied().unwrap_or(0));
            let d_prev = if kk == 0 { u + 1 } else { u - idx[kk - 1] };
            let d_next = if kk + 1 == nlen { n as u32 - u } else { idx[kk + 1] - u };
            let cu = cls[u as usize];
            let eq_p = usize::from(u > 0 && cls[(u - 1) as usize] == cu);
            let eq_n = usize::from((u as usize) + 1 < n && cls[(u + 1) as usize] == cu);
            let bit = model.step(None, &luts, f1, f2v, f3v, d_prev, d_next, kk > 0 && f1 == prev_f1, kk > 0 && f2v == prev_f2, eq_p, eq_n, run_bit, run_len, hist4, None, Some(&mut dec));
            if usize::from(bit) == run_bit { run_len += 1; } else { run_bit = usize::from(bit); run_len = 1; }
            hist4 = ((hist4 << 1) | usize::from(bit)) & 15;
            prev_f1 = f1; prev_f2 = f2v;
            if bit { idx_r.push(u); } else { idx_l.push(u); }
        }
        let cid_l = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        let cid_r = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        for &u in &idx_l { cls[u as usize] = cid_l; }
        for &u in &idx_r { cls[u as usize] = cid_r; }
        if nodes[nd.left as usize].left == u16::MAX {
            let sym = active_syms[nodes[nd.left as usize].lo as usize];
            for &u in &idx_l { lcol[u as usize] = sym; }
            induce_lf(sym, &idx_l, srow, &base, &active_syms, &mut f2, &mut f3);
        } else { active_idx[nd.left as usize] = idx_l; }
        if nodes[nd.right as usize].left == u16::MAX {
            let sym = active_syms[nodes[nd.right as usize].lo as usize];
            for &u in &idx_r { lcol[u as usize] = sym; }
            induce_lf(sym, &idx_r, srow, &base, &active_syms, &mut f2, &mut f3);
        } else { active_idx[nd.right as usize] = idx_r; }
    }
    bwt_tok_inv(srow, &lcol, k)
}

#[inline(always)]
pub(crate) fn write_varint(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 { out.push(((v as u8) & 0x7F) | 0x80); v >>= 7; }
    out.push(v as u8);
}

#[inline(always)]
pub(crate) fn read_varint(data: &[u8], pos: &mut usize) -> Result<u32, String> {
    let (mut v, mut sh) = (0u32, 0u32);
    loop {
        if sh >= 35 { return Err("varint overflow".into()); }
        let b = *data.get(*pos).ok_or("varint eof")?;
        *pos += 1;
        v |= u32::from(b & 0x7F) << sh;
        if (b & 0x80) == 0 { return Ok(v); }
        sh += 7;
    }
}

