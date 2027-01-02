// LF-WT-BWT: Co-occurrence Wavelet Tree + progressive LF induction + gap geometry.
use crate::ultra_rc::{RC_PROB_INIT, RcDec, RcEnc};
use crate::ultra_sais::{bwt_forward_exact, bwt_inverse_exact};
use std::collections::BinaryHeap;

const MAX_LF_WT_BLOCKS: usize = 1024;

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
struct WtNode { left: u16, right: u16, sym: u16, weight: u32 }

#[inline(always)]
fn gap_class(d_prev: u32, d_next: u32) -> usize {
    match (d_prev == 1, d_next == 1, d_prev <= 8) {
        (true, true, _) => 0, (true, false, _) => 1,
        (false, true, true) => 2, (false, true, false) => 3,
        (false, false, true) => 4, (false, false, false) => 5,
    }
}

#[inline(always)]
fn run_bucket(run_len: u32) -> usize {
    match run_len { 0 => 0, 1 => 1, 2..=3 => 2, 4..=7 => 3, 8..=15 => 4, 16..=31 => 5, 32..=63 => 6, _ => 7 }
}

#[inline(always)]
fn adapt(p: &mut u16, bit: bool, shift: u32) {
    let mut v = u32::from(*p);
    if !bit { v += (4096 - v) >> shift; } else { v -= v >> shift; }
    *p = v.clamp(1, 4095) as u16;
}

struct NodeModel {
    p_fast: u16,
    p_med: u16,
    p_run: [u16; 2 * 8 * 6 * 4],
    p_f1: [u16; 256 * 16],
    p_f2: [u16; 4096 * 4],
    w: [[i32; 4]; 4],
}

impl NodeModel {
    fn new() -> Box<Self> {
        Box::new(Self {
            p_fast: RC_PROB_INIT, p_med: RC_PROB_INIT,
            p_run: [RC_PROB_INIT; 2 * 8 * 6 * 4],
            p_f1: [RC_PROB_INIT; 256 * 16],
            p_f2: [RC_PROB_INIT; 4096 * 4],
            w: [[256, 384, 320, 256]; 4],
        })
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    fn step(
        &mut self, bit: Option<bool>, luts: &WtLuts, f1: u8, f2_val: u16, f3_val: u16,
        d_prev: u32, d_next: u32, same_f1: bool, same_f2: bool,
        eq_p: usize, eq_n: usize, run_bit: usize, run_len: u32, hist4: usize,
        rc_enc: Option<&mut RcEnc>, rc_dec: Option<&mut RcDec<'_>>,
    ) -> bool {
        let beta = if same_f1 && same_f2 && d_prev == 1 { 0usize }
            else if same_f1 && same_f2 && d_prev <= 8 { 1 }
            else if same_f1 && d_prev <= 64 { 2 } else { 3 };
        let i_f1 = (usize::from(f1) << 4) | hist4;
        if beta == 3 { self.p_fast = self.p_f1[i_f1]; }
        else if beta == 2 { self.p_fast = ((u32::from(self.p_fast) + u32::from(self.p_f1[i_f1])) >> 1) as u16; }
        let i_run = (((run_bit * 8 + run_bucket(run_len)) * 6 + gap_class(d_prev, d_next)) * 4) + beta;
        let i_f2 = if (f2_val & 0x8000) != 0 {
            let h = (usize::from(f1).wrapping_mul(131)
                ^ usize::from(f2_val & 0x7FFF).wrapping_mul(257)
                ^ usize::from(if (f3_val & 0x8000) != 0 { f3_val & 0x7FFF } else { 0 }).wrapping_mul(37)) & 4095;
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

fn build_cooc_tree(lcol: &[u8], counts: &[u32; 256]) -> (Vec<WtNode>, u16) {
    let active: Vec<u8> = (0..=255u8).filter(|&c| counts[c as usize] > 0).collect();
    if active.is_empty() { return (Vec::new(), 0); }
    let mut adj = vec![0u32; 256 * 256];
    for w in lcol.windows(2) {
        let (a, b) = (w[0] as usize, w[1] as usize);
        if a != b {
            let (lo, hi) = if a < b { (a, b) } else { (b, a) };
            adj[lo * 256 + hi] = adj[lo * 256 + hi].saturating_add(1);
        }
    }
    let mut nodes: Vec<WtNode> = Vec::with_capacity(active.len() * 2);
    let mut groups: Vec<Vec<u8>> = Vec::with_capacity(active.len() * 2);
    for &c in &active {
        nodes.push(WtNode { left: 0, right: 0, sym: u16::from(c), weight: counts[c as usize] });
        groups.push(vec![c]);
    }
    let mut live_ids: Vec<usize> = (0..nodes.len()).collect();
    while live_ids.len() > 1 {
        let (mut best_ij, mut best_cost) = ((0usize, 1usize), u128::MAX);
        for ii in 0..live_ids.len() {
            let a = live_ids[ii];
            let wa = u128::from(nodes[a].weight);
            for (off, &b) in live_ids[(ii + 1)..].iter().enumerate() {
                let wb = u128::from(nodes[b].weight);
                let mut wab = 0u64;
                for &sa in &groups[a] {
                    for &sb in &groups[b] {
                        let (lo, hi) = if sa < sb { (sa as usize, sb as usize) } else { (sb as usize, sa as usize) };
                        wab += u64::from(adj[lo * 256 + hi]);
                    }
                }
                let wmin = wa.min(wb) + 16;
                let cost = ((wa + wb) * wmin * 1024) / (wmin + 4 * u128::from(wab));
                if cost < best_cost { best_cost = cost; best_ij = (ii, ii + 1 + off); }
            }
        }
        let (ii, jj) = best_ij;
        let (a, b) = (live_ids[ii], live_ids[jj]);
        let mut merged = groups[a].clone();
        merged.extend_from_slice(&groups[b]);
        let (left, right) = if nodes[a].weight >= nodes[b].weight { (a, b) } else { (b, a) };
        let nid = nodes.len();
        nodes.push(WtNode { left: left as u16, right: right as u16, sym: u16::MAX, weight: nodes[a].weight + nodes[b].weight });
        groups.push(merged);
        live_ids.remove(jj);
        live_ids[ii] = nid;
    }
    (nodes, live_ids[0] as u16)
}

fn serialize_tree(nodes: &[WtNode], root: u16, out: &mut Vec<u8>) {
    let n = nodes[root as usize];
    if n.sym != u16::MAX { out.push(0); out.push(n.sym as u8); }
    else { out.push(1); serialize_tree(nodes, n.left, out); serialize_tree(nodes, n.right, out); }
}

fn deserialize_tree(buf: &[u8], pos: &mut usize, counts: &[u32; 256], nodes: &mut Vec<WtNode>, depth: usize) -> Result<u16, String> {
    if depth > 256 || nodes.len() >= 512 { return Err("wt tree overflow".into()); }
    let tag = *buf.get(*pos).ok_or("wt tree eof")?;
    *pos += 1;
    if tag == 0 {
        let s = *buf.get(*pos).ok_or("wt leaf eof")?;
        *pos += 1;
        let id = nodes.len() as u16;
        nodes.push(WtNode { left: 0, right: 0, sym: u16::from(s), weight: counts[s as usize] });
        Ok(id)
    } else if tag == 1 {
        let l = deserialize_tree(buf, pos, counts, nodes, depth + 1)?;
        let r = deserialize_tree(buf, pos, counts, nodes, depth + 1)?;
        let id = nodes.len() as u16;
        nodes.push(WtNode { left: l, right: r, sym: u16::MAX, weight: nodes[l as usize].weight.saturating_add(nodes[r as usize].weight) });
        Ok(id)
    } else {
        Err("wt bad tag".into())
    }
}

fn build_node_order(nodes: &[WtNode], root: u16) -> Vec<u16> {
    let mut order = Vec::new();
    let mut heap = BinaryHeap::<(u32, u16)>::new();
    if nodes[root as usize].sym == u16::MAX { heap.push((nodes[root as usize].weight, root)); }
    while let Some((_, nid)) = heap.pop() {
        order.push(nid);
        let nd = nodes[nid as usize];
        for c in [nd.left, nd.right] {
            if nodes[c as usize].sym == u16::MAX { heap.push((nodes[c as usize].weight, c)); }
        }
    }
    order
}

fn induce_lf_leaf(sym: u16, idx: &[u32], srow: u32, base: &[u32; 256], f2: &mut [u16], f3: &mut [u16]) {
    let (mut f_cur, dst_base) = (0usize, base[sym as usize] as usize);
    for (j, &u) in idx.iter().enumerate() {
        let r = if u < srow { u } else { u + 1 };
        let f_r: u16 = if r == 0 { 0x3FFF } else {
            while f_cur < 255 && r >= base[f_cur + 1] { f_cur += 1; }
            f_cur as u16
        };
        let q = dst_base + j;
        if let Some(slot) = f2.get_mut(q) { *slot = 0x8000 | f_r; }
        let pf2 = f2.get(r as usize).copied().unwrap_or(0);
        if (pf2 & 0x8000) != 0 && let Some(s3) = f3.get_mut(q) { *s3 = pf2; }
    }
}

fn fill_side(nodes: &[WtNode], nid: u16, target: usize, out: &mut [[bool; 256]]) {
    let nd = nodes[nid as usize];
    if nd.sym != u16::MAX { out[target][nd.sym as usize] = true; }
    else { fill_side(nodes, nd.left, target, out); fill_side(nodes, nd.right, target, out); }
}

fn compress_block(chunk: &[u8], luts: &WtLuts) -> Result<Vec<u8>, String> {
    let n = chunk.len();
    let (srow, lcol) = bwt_forward_exact(chunk);
    let mut counts = [0u32; 256];
    for &b in &lcol { counts[b as usize] += 1; }
    let (mut base, mut sum) = ([0u32; 256], 1u32);
    for c in 0..256 { base[c] = sum; sum += counts[c]; }
    let active_cnt = counts.iter().filter(|&&c| c > 0).count();
    let mut out = Vec::with_capacity(n / 3 + 1024);
    out.extend_from_slice(&(n as u32).to_le_bytes());
    out.extend_from_slice(&srow.to_le_bytes());
    out.extend_from_slice(&(active_cnt as u16).to_le_bytes());
    for (c, &cnt) in counts.iter().enumerate() {
        if cnt > 0 { out.push(c as u8); out.extend_from_slice(&cnt.to_le_bytes()); }
    }
    if active_cnt <= 1 { return Ok(out); }
    let (raw_nodes, raw_root) = build_cooc_tree(&lcol, &counts);
    let tree_start = out.len();
    serialize_tree(&raw_nodes, raw_root, &mut out);
    let (mut tpos, mut nodes) = (tree_start, Vec::with_capacity(active_cnt * 2));
    let root = deserialize_tree(&out, &mut tpos, &counts, &mut nodes, 0)?;
    let mut go_right = vec![[false; 256]; nodes.len()];
    for nid in 0..nodes.len() {
        if nodes[nid].sym == u16::MAX { fill_side(&nodes, nodes[nid].right, nid, &mut go_right); }
    }
    let mut enc = RcEnc::with_capacity(n / 3 + 256);
    let mut active_idx: Vec<Vec<u32>> = vec![Vec::new(); nodes.len()];
    active_idx[root as usize] = (0..n as u32).collect();
    let (mut f2, mut f3, mut cls, mut next_cid) = (vec![0u16; n + 1], vec![0u16; n + 1], vec![0u8; n], 1u8);
    for nid in build_node_order(&nodes, root) {
        let nd = nodes[nid as usize];
        let idx = std::mem::take(&mut active_idx[nid as usize]);
        let mut idx_l = Vec::with_capacity(nodes[nd.left as usize].weight as usize);
        let mut idx_r = Vec::with_capacity(nodes[nd.right as usize].weight as usize);
        let mut model = NodeModel::new();
        let (mut f_cur, mut prev_f1, mut prev_f2, mut run_bit, mut run_len, mut hist4) = (0usize, 255u8, 0u16, 0usize, 0u32, 0usize);
        let nlen = idx.len();
        for (k, &u) in idx.iter().enumerate() {
            let r = if u < srow { u } else { u + 1 };
            while f_cur < 255 && r >= base[f_cur + 1] { f_cur += 1; }
            let f1 = if r == 0 { 0u8 } else { f_cur as u8 };
            let (f2v, f3v) = (f2[r as usize], f3[r as usize]);
            let d_prev = if k == 0 { u + 1 } else { u - idx[k - 1] };
            let d_next = if k + 1 == nlen { n as u32 - u } else { idx[k + 1] - u };
            let cu = cls[u as usize];
            let eq_p = usize::from(u > 0 && cls[(u - 1) as usize] == cu);
            let eq_n = usize::from((u as usize) + 1 < n && cls[(u + 1) as usize] == cu);
            let bit = go_right[nid as usize][lcol[u as usize] as usize];
            model.step(Some(bit), luts, f1, f2v, f3v, d_prev, d_next, k > 0 && f1 == prev_f1, k > 0 && f2v == prev_f2, eq_p, eq_n, run_bit, run_len, hist4, Some(&mut enc), None);
            if usize::from(bit) == run_bit { run_len += 1; } else { run_bit = usize::from(bit); run_len = 1; }
            hist4 = ((hist4 << 1) | usize::from(bit)) & 15;
            prev_f1 = f1; prev_f2 = f2v;
            if bit { idx_r.push(u); } else { idx_l.push(u); }
        }
        let cid_l = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        let cid_r = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        for &u in &idx_l { cls[u as usize] = cid_l; }
        for &u in &idx_r { cls[u as usize] = cid_r; }
        if nodes[nd.left as usize].sym != u16::MAX { induce_lf_leaf(nodes[nd.left as usize].sym, &idx_l, srow, &base, &mut f2, &mut f3); } else { active_idx[nd.left as usize] = idx_l; }
        if nodes[nd.right as usize].sym != u16::MAX { induce_lf_leaf(nodes[nd.right as usize].sym, &idx_r, srow, &base, &mut f2, &mut f3); } else { active_idx[nd.right as usize] = idx_r; }
    }
    let payload = enc.finish();
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
    Ok(out)
}

fn decompress_block(data: &[u8], pos: &mut usize, luts: &WtLuts, rem_budget: usize) -> Result<Vec<u8>, String> {
    if *pos + 10 > data.len() { return Err("lf_wt hdr short".into()); }
    let n = u32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]) as usize;
    if n > rem_budget { return Err("lf_wt block exceeds raw budget".into()); }
    let srow = u32::from_le_bytes([data[*pos + 4], data[*pos + 5], data[*pos + 6], data[*pos + 7]]);
    let active_cnt = u16::from_le_bytes([data[*pos + 8], data[*pos + 9]]) as usize;
    *pos += 10;
    if active_cnt > 256 { return Err("lf_wt active_cnt overflow".into()); }
    let (mut counts, mut single_sym) = ([0u32; 256], 0u8);
    for _ in 0..active_cnt {
        if *pos + 5 > data.len() { return Err("lf_wt counts eof".into()); }
        let s = data[*pos];
        let c = u32::from_le_bytes([data[*pos + 1], data[*pos + 2], data[*pos + 3], data[*pos + 4]]);
        *pos += 5;
        counts[s as usize] = c; single_sym = s;
    }
    if active_cnt <= 1 { return Ok(vec![single_sym; n]); }
    let (mut base, mut sum) = ([0u32; 256], 1u32);
    for c in 0..256 { base[c] = sum; sum = sum.checked_add(counts[c]).ok_or("lf_wt count sum overflow")?; }
    if (sum - 1) as usize != n { return Err("lf_wt count mismatch".into()); }
    let mut nodes = Vec::with_capacity(active_cnt * 2);
    let root = deserialize_tree(data, pos, &counts, &mut nodes, 0)?;
    if *pos + 4 > data.len() { return Err("lf_wt plen eof".into()); }
    let plen = u32::from_le_bytes([data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]]) as usize;
    *pos += 4;
    let p_end = (*pos).checked_add(plen).ok_or("lf_wt plen overflow")?;
    if p_end > data.len() { return Err("lf_wt payload oob".into()); }
    let mut dec = RcDec::new(&data[*pos..p_end]);
    *pos = p_end;
    let mut active_idx: Vec<Vec<u32>> = vec![Vec::new(); nodes.len()];
    active_idx[root as usize] = (0..n as u32).collect();
    let (mut f2, mut f3, mut cls, mut lcol, mut next_cid) = (vec![0u16; n + 1], vec![0u16; n + 1], vec![0u8; n], vec![0u8; n], 1u8);
    for nid in build_node_order(&nodes, root) {
        let nd = nodes[nid as usize];
        let idx = std::mem::take(&mut active_idx[nid as usize]);
        let mut idx_l = Vec::with_capacity(nodes[nd.left as usize].weight as usize);
        let mut idx_r = Vec::with_capacity(nodes[nd.right as usize].weight as usize);
        let mut model = NodeModel::new();
        let (mut f_cur, mut prev_f1, mut prev_f2, mut run_bit, mut run_len, mut hist4) = (0usize, 255u8, 0u16, 0usize, 0u32, 0usize);
        let nlen = idx.len();
        for (k, &u) in idx.iter().enumerate() {
            let r = if u < srow { u } else { u + 1 };
            while f_cur < 255 && r >= base[f_cur + 1] { f_cur += 1; }
            let f1 = if r == 0 { 0u8 } else { f_cur as u8 };
            let (f2v, f3v) = (f2.get(r as usize).copied().unwrap_or(0), f3.get(r as usize).copied().unwrap_or(0));
            let d_prev = if k == 0 { u + 1 } else { u - idx[k - 1] };
            let d_next = if k + 1 == nlen { n as u32 - u } else { idx[k + 1] - u };
            let cu = cls[u as usize];
            let eq_p = usize::from(u > 0 && cls[(u - 1) as usize] == cu);
            let eq_n = usize::from((u as usize) + 1 < n && cls[(u + 1) as usize] == cu);
            let bit = model.step(None, luts, f1, f2v, f3v, d_prev, d_next, k > 0 && f1 == prev_f1, k > 0 && f2v == prev_f2, eq_p, eq_n, run_bit, run_len, hist4, None, Some(&mut dec));
            if usize::from(bit) == run_bit { run_len += 1; } else { run_bit = usize::from(bit); run_len = 1; }
            hist4 = ((hist4 << 1) | usize::from(bit)) & 15;
            prev_f1 = f1; prev_f2 = f2v;
            if bit { idx_r.push(u); } else { idx_l.push(u); }
        }
        let cid_l = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        let cid_r = next_cid; next_cid = next_cid.wrapping_add(1).max(1);
        for &u in &idx_l { cls[u as usize] = cid_l; }
        for &u in &idx_r { cls[u as usize] = cid_r; }
        if nodes[nd.left as usize].sym != u16::MAX {
            let sym = nodes[nd.left as usize].sym;
            for &u in &idx_l { lcol[u as usize] = sym as u8; }
            induce_lf_leaf(sym, &idx_l, srow, &base, &mut f2, &mut f3);
        } else { active_idx[nd.left as usize] = idx_l; }
        if nodes[nd.right as usize].sym != u16::MAX {
            let sym = nodes[nd.right as usize].sym;
            for &u in &idx_r { lcol[u as usize] = sym as u8; }
            induce_lf_leaf(sym, &idx_r, srow, &base, &mut f2, &mut f3);
        } else { active_idx[nd.right as usize] = idx_r; }
    }
    bwt_inverse_exact(srow, &lcol)
}

pub fn compress_lf_wt_bwt(data: &[u8], block_size: usize) -> Result<Vec<u8>, String> {
    let luts = build_luts();
    let bs = block_size.max(1);
    let nblocks = if data.is_empty() { 0 } else { data.len().div_ceil(bs) };
    if nblocks > MAX_LF_WT_BLOCKS { return Err("lf_wt too many blocks".into()); }
    let mut out = Vec::with_capacity(data.len() / 3 + 128);
    out.extend_from_slice(&(nblocks as u32).to_le_bytes());
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    for chunk in data.chunks(bs) { out.extend_from_slice(&compress_block(chunk, &luts)?); }
    Ok(out)
}

pub fn decompress_lf_wt_bwt(data: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if data.len() < 12 { return Err("lf_wt too short".into()); }
    let nblocks = u32::from_le_bytes([data[0], data[1], data[2], data[3]]) as usize;
    let total_len = u64::from_le_bytes([data[4], data[5], data[6], data[7], data[8], data[9], data[10], data[11]]) as usize;
    if nblocks > MAX_LF_WT_BLOCKS || total_len != expected_raw_len {
        return Err("lf_wt header bounds mismatch".into());
    }
    let luts = build_luts();
    let (mut pos, mut out) = (12usize, Vec::with_capacity(total_len));
    for _ in 0..nblocks {
        let rem = total_len.checked_sub(out.len()).ok_or("lf_wt budget underflow")?;
        out.extend_from_slice(&decompress_block(data, &mut pos, &luts, rem)?);
    }
    if pos != data.len() || out.len() != total_len { return Err("lf_wt trailing/len mismatch".into()); }
    Ok(out)
}

