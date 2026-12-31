// EC-DAG-RePair (EDR1): Stratified canonical DAG grammar + zero-bit pi_fwd o Token-LF-WT-BWT.
use crate::ultra_dag_tok::{compress_lf_wt_tokens, decompress_lf_wt_tokens, read_varint, write_varint};
use std::collections::{HashMap, HashSet};

const MAX_EXP_LEN: usize = 64;
const MAX_RULES: usize = 3840;
const MIN_FREQ: u32 = 12;
const BATCH_CAP: usize = 64;

fn expand_all(rules: &[(u16, u16)], max_exp: usize) -> Result<Vec<Vec<u8>>, String> {
    let mut exp: Vec<Vec<u8>> = (0..=255u8).map(|b| vec![b]).collect();
    exp.reserve(rules.len());
    for &(l, r) in rules {
        let ll = exp.get(l as usize).ok_or("dag rule left oob")?;
        let rr = exp.get(r as usize).ok_or("dag rule right oob")?;
        let total = ll.len().checked_add(rr.len()).ok_or("dag exp overflow")?;
        if total > max_exp { return Err("dag expansion length exceeded".into()); }
        let mut v = Vec::with_capacity(total);
        v.extend_from_slice(ll);
        v.extend_from_slice(rr);
        exp.push(v);
    }
    Ok(exp)
}

fn canonicalize_dag(raw_rules: &[(u16, u16)], syms: &mut [u16]) -> (Vec<(u16, u16)>, Vec<u16>) {
    let m = raw_rules.len();
    if m == 0 { return (Vec::new(), Vec::new()); }
    let mut depth = vec![0u16; 256 + m];
    for (i, &(l, r)) in raw_rules.iter().enumerate() {
        depth[256 + i] = 1 + depth[l as usize].max(depth[r as usize]);
    }
    let max_d = depth[256..].iter().copied().max().unwrap_or(0);
    let mut remap = vec![0u16; 256 + m];
    for (b, slot) in remap.iter_mut().enumerate().take(256) { *slot = b as u16; }
    let (mut canon_rules, mut strata_sizes, mut next_id) = (Vec::with_capacity(m), Vec::with_capacity(max_d as usize), 256u16);
    for d in 1..=max_d {
        let mut layer = Vec::new();
        for (i, &(l, r)) in raw_rules.iter().enumerate() {
            if depth[256 + i] == d { layer.push((remap[l as usize], remap[r as usize], i)); }
        }
        layer.sort_unstable();
        strata_sizes.push(layer.len() as u16);
        for (cl, cr, orig_i) in layer {
            remap[256 + orig_i] = next_id;
            canon_rules.push((cl, cr));
            next_id += 1;
        }
    }
    for t in syms.iter_mut() { *t = remap[*t as usize]; }
    (canon_rules, strata_sizes)
}

fn build_pi_fwd(rules: &[(u16, u16)]) -> Result<(Vec<u16>, Vec<u16>), String> {
    let k = 256 + rules.len();
    let exp = expand_all(rules, MAX_EXP_LEN)?;
    let mut order: Vec<u16> = (0..k as u16).collect();
    order.sort_unstable_by(|&a, &b| exp[a as usize].cmp(&exp[b as usize]).then_with(|| a.cmp(&b)));
    let mut fwd = vec![0u16; k];
    for (rank, &sym) in order.iter().enumerate() { fwd[sym as usize] = rank as u16; }
    Ok((fwd, order))
}

fn repair_encode(data: &[u8]) -> (Vec<(u16, u16)>, Vec<u16>, Vec<u16>) {
    let mut syms: Vec<u16> = data.iter().map(|&b| u16::from(b)).collect();
    let mut exp_len: Vec<usize> = vec![1; 256];
    let mut rules: Vec<(u16, u16)> = Vec::new();
    let mut pair_table: HashMap<u32, u32> = HashMap::with_capacity(65536);
    while rules.len() < MAX_RULES && syms.len() >= 2 {
        pair_table.clear();
        let mut i = 0usize;
        while i + 1 < syms.len() {
            let (a, b) = (syms[i], syms[i + 1]);
            *pair_table.entry((u32::from(a) << 16) | u32::from(b)).or_insert(0) += 1;
            if a == b && i + 2 < syms.len() && syms[i + 2] == a { i += 2; } else { i += 1; }
        }
        let mut cands = Vec::new();
        for (&key, &cnt) in &pair_table {
            if cnt >= MIN_FREQ {
                let (a, b) = ((key >> 16) as u16, (key & 0xFFFF) as u16);
                if exp_len[a as usize] + exp_len[b as usize] <= MAX_EXP_LEN { cands.push((cnt, a, b)); }
            }
        }
        if cands.is_empty() { break; }
        cands.sort_unstable_by(|x, y| y.0.cmp(&x.0).then_with(|| x.1.cmp(&y.1)).then_with(|| x.2.cmp(&y.2)));
        let take_cap = BATCH_CAP.min(MAX_RULES - rules.len());
        let (mut used_sym, mut p2r) = (HashSet::with_capacity(take_cap * 2), HashMap::with_capacity(take_cap));
        for (_, a, b) in cands {
            if p2r.len() >= take_cap { break; }
            if used_sym.contains(&a) || used_sym.contains(&b) { continue; }
            let rid = (256 + rules.len()) as u16;
            rules.push((a, b));
            exp_len.push(exp_len[a as usize] + exp_len[b as usize]);
            p2r.insert((u32::from(a) << 16) | u32::from(b), rid);
            used_sym.insert(a); used_sym.insert(b);
        }
        if p2r.is_empty() { break; }
        let (mut r, mut w, n) = (0usize, 0usize, syms.len());
        while r < n {
            if r + 1 < n && let Some(&rid) = p2r.get(&((u32::from(syms[r]) << 16) | u32::from(syms[r + 1]))) {
                syms[w] = rid; w += 1; r += 2;
            } else {
                syms[w] = syms[r]; w += 1; r += 1;
            }
        }
        syms.truncate(w);
    }
    let (canon_rules, strata_sizes) = canonicalize_dag(&rules, &mut syms);
    (canon_rules, strata_sizes, syms)
}

fn serialize_rules(rules: &[(u16, u16)], strata: &[u16], out: &mut Vec<u8>) {
    write_varint(out, rules.len() as u32);
    write_varint(out, strata.len() as u32);
    let mut off = 0usize;
    for &cnt in strata {
        write_varint(out, u32::from(cnt));
        let (mut prev_l, mut prev_r) = (0u32, 0u32);
        for &(l, r) in &rules[off..off + cnt as usize] {
            let dl = u32::from(l) - prev_l;
            write_varint(out, dl);
            write_varint(out, if dl == 0 { u32::from(r) - prev_r } else { u32::from(r) });
            prev_l = u32::from(l); prev_r = u32::from(r);
        }
        off += cnt as usize;
    }
}

fn deserialize_rules(data: &[u8], pos: &mut usize) -> Result<Vec<(u16, u16)>, String> {
    let m = read_varint(data, pos)? as usize;
    let ns = read_varint(data, pos)? as usize;
    if m > MAX_RULES || ns > m.max(1) + 1 { return Err("dag rules overflow".into()); }
    let mut rules = Vec::with_capacity(m);
    for _ in 0..ns {
        let cnt = read_varint(data, pos)? as usize;
        if cnt > m.saturating_sub(rules.len()) { return Err("dag stratum overflow".into()); }
        let (mut prev_l, mut prev_r) = (0u32, 0u32);
        for _ in 0..cnt {
            let dl = read_varint(data, pos)?;
            let l = prev_l.checked_add(dl).ok_or("dag l overflow")?;
            let r = if dl == 0 { prev_r.checked_add(read_varint(data, pos)?).ok_or("dag r overflow")? } else { read_varint(data, pos)? };
            if l as usize >= 256 + rules.len() || r as usize >= 256 + rules.len() {
                return Err("dag rule ref oob or cyclic".into());
            }
            rules.push((l as u16, r as u16));
            prev_l = l; prev_r = r;
        }
    }
    if rules.len() != m { return Err("dag rule count mismatch".into()); }
    Ok(rules)
}

pub fn compress_ec_dag_repair(data: &[u8]) -> Result<Vec<u8>, String> {
    let (rules, strata, mut syms) = repair_encode(data);
    let k = 256 + rules.len();
    let (pi_fwd, _) = build_pi_fwd(&rules)?;
    for t in syms.iter_mut() { *t = pi_fwd[*t as usize]; }
    let tok_blob = compress_lf_wt_tokens(&syms, k);
    let mut out = Vec::with_capacity(tok_blob.len() + rules.len() * 4 + 16);
    out.extend_from_slice(b"EDR1");
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    serialize_rules(&rules, &strata, &mut out);
    out.extend_from_slice(&tok_blob);
    Ok(out)
}

pub fn decompress_ec_dag_repair(blob: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 12 || &blob[..4] != b"EDR1" { return Err("bad EDR1 magic".into()); }
    let orig_len = u64::from_le_bytes([blob[4], blob[5], blob[6], blob[7], blob[8], blob[9], blob[10], blob[11]]) as usize;
    if orig_len != expected_raw_len { return Err("EDR1 expected raw len mismatch".into()); }
    let mut pos = 12usize;
    let rules = deserialize_rules(blob, &mut pos)?;
    let (_, pi_inv) = build_pi_fwd(&rules)?;
    let mapped_syms = decompress_lf_wt_tokens(&blob[pos..], orig_len)?;
    let exp = expand_all(&rules, MAX_EXP_LEN)?;
    let mut out = Vec::with_capacity(orig_len);
    for ms in mapped_syms {
        let sym = *pi_inv.get(ms as usize).ok_or("edr sym oob")?;
        let chunk = exp.get(sym as usize).ok_or("edr exp oob")?;
        if out.len().checked_add(chunk.len()).is_none_or(|n| n > orig_len) {
            return Err("edr output overflow".into());
        }
        out.extend_from_slice(chunk);
    }
    if out.len() != orig_len { return Err("edr len mismatch".into()); }
    Ok(out)
}

