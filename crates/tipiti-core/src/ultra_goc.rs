// Pure-integer GOC2 bond-first causal inversion for 2D V2000 SDF molecular catalogs (PP_GOC2 = 10).
// Covers 100% of canonical blocks via neg-zero bits (-0.0000) and atom/bond suffix dictionary dedup.
use std::collections::HashMap;

const D6_COS: [i32; 12] = [10000, 8660, 5000, 0, -5000, -8660, -10000, -8660, -5000, 0, 5000, 8660];
const D6_SIN: [i32; 12] = [0, 5000, 8660, 10000, 8660, 5000, 0, -5000, -8660, -10000, -8660, -5000];

#[inline(always)] fn zigzag_i32(v: i32) -> u32 { ((v << 1) ^ (v >> 31)) as u32 }
#[inline(always)] fn unzigzag_i32(u: u32) -> i32 { ((u >> 1) as i32) ^ (-((u & 1) as i32)) }

fn rd_u32(s: &[u8], off: usize) -> Option<u32> {
    let b = s.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn put_u32v(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 { out.push(((v as u8) & 0x7F) | 0x80); v >>= 7; }
    out.push(v as u8);
}

fn get_u32v(src: &[u8], pos: &mut usize) -> Result<u32, String> {
    let (mut res, mut sh) = (0u32, 0u32);
    loop {
        let b = *src.get(*pos).ok_or("GOC2 truncated varint")?;
        *pos += 1;
        res |= u32::from(b & 0x7F) << sh;
        if b < 0x80 { return Ok(res); }
        sh += 7;
        if sh >= 35 { return Err("GOC2 varint overflow".into()); }
    }
}

fn push_blob(out: &mut Vec<u8>, b: &[u8]) {
    out.extend_from_slice(&(b.len() as u32).to_le_bytes());
    out.extend_from_slice(b);
}

fn pull_blob<'a>(src: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    let len = rd_u32(src, *pos).ok_or("GOC2 truncated len")? as usize;
    *pos = pos.checked_add(4).ok_or("GOC2 pos overflow")?;
    let end = pos.checked_add(len).ok_or("GOC2 overflow")?;
    let b = src.get(*pos..end).ok_or("GOC2 truncated blob")?;
    *pos = end;
    Ok(b)
}

#[inline(always)]
fn d6_vec(len: i32, dir: usize) -> (i32, i32) {
    let d = dir % 12;
    let vx = (i64::from(len) * i64::from(D6_COS[d]) + if D6_COS[d] >= 0 { 5000 } else { -5000 }) / 10000;
    let vy = (i64::from(len) * i64::from(D6_SIN[d]) + if D6_SIN[d] >= 0 { 5000 } else { -5000 }) / 10000;
    (vx as i32, vy as i32)
}

#[inline(always)]
fn nearest_d6(dx: i32, dy: i32, len: i32) -> usize {
    let (mut best_d, mut best_e) = (0usize, i64::MAX);
    for a in 0..12 {
        let (vx, vy) = d6_vec(len, a);
        let e = i64::from(dx).wrapping_sub(i64::from(vx)).abs()
            .saturating_add(i64::from(dy).wrapping_sub(i64::from(vy)).abs());
        if e < best_e { best_e = e; best_d = a; }
    }
    best_d
}

fn isqrt_u128(n: u128) -> u128 {
    if n < 2 { return n; }
    let (mut x, mut y) = (n, (n + 1) >> 1);
    while y < x { x = y; y = (x + n / x) >> 1; }
    x
}

fn circle_intersections(p1: (i32, i32), l1: i32, p2: (i32, i32), l2: i32) -> Option<((i32, i32), (i32, i32))> {
    let dx = i64::from(p2.0).wrapping_sub(i64::from(p1.0));
    let dy = i64::from(p2.1).wrapping_sub(i64::from(p1.1));
    let d2 = i128::from(dx).checked_mul(i128::from(dx))?.checked_add(i128::from(dy).checked_mul(i128::from(dy))?)?;
    if d2 <= 0 { return None; }
    let d = isqrt_u128(d2 as u128) as i64;
    if d == 0 || d >= i64::from(l1) + i64::from(l2) || d <= (i64::from(l1) - i64::from(l2)).abs() { return None; }
    let (l1s, l2s) = (i128::from(l1) * i128::from(l1), i128::from(l2) * i128::from(l2));
    let a = (l1s - l2s + d2) / (2 * i128::from(d));
    let h2 = l1s.checked_sub(a.checked_mul(a)?)?;
    if h2 < 0 { return None; }
    let h = isqrt_u128(h2 as u128) as i128;
    let x2 = i128::from(p1.0) + (a * i128::from(dx)) / i128::from(d);
    let y2 = i128::from(p1.1) + (a * i128::from(dy)) / i128::from(d);
    let rx = (-i128::from(dy) * h) / i128::from(d);
    let ry = (i128::from(dx) * h) / i128::from(d);
    Some((((x2 + rx) as i32, (y2 + ry) as i32), ((x2 - rx) as i32, (y2 - ry) as i32)))
}

fn fmt_coord(v: i32, neg_zero: bool) -> String {
    if v == 0 && neg_zero { return "   -0.0000".to_string(); }
    let a = v.unsigned_abs();
    let (ip, fp) = (a / 10000, a % 10000);
    if v < 0 { format!("{:>5}.{:04}", format!("-{ip}"), fp) } else { format!("{ip:5}.{fp:04}") }
}

fn parse_coord(s: &[u8]) -> Option<(i32, bool)> {
    if s.len() != 10 { return None; }
    if s == b"   -0.0000" { return Some((0, true)); }
    let (neg, body) = match std::str::from_utf8(s).ok()?.trim().strip_prefix('-') {
        Some(b) => (true, b), None => (false, std::str::from_utf8(s).ok()?.trim()),
    };
    let (ip_s, fp_s) = body.split_once('.')?;
    if fp_s.len() != 4 { return None; }
    let (ip, fp): (i32, i32) = (ip_s.parse().ok()?, fp_s.parse().ok()?);
    let mag = ip.checked_mul(10000)?.checked_add(fp)?;
    let v = if neg { -mag } else { mag };
    (fmt_coord(v, false).as_bytes() == s).then_some((v, false))
}

fn parse_i3_canon(s: &[u8]) -> Option<usize> {
    if s.len() != 3 { return None; }
    let v: usize = std::str::from_utf8(s).ok()?.trim().parse().ok()?;
    (format!("{v:3}").as_bytes() == s).then_some(v)
}

#[inline(always)]
fn bond_len_for(a: &[u8; 3], b: &[u8; 3]) -> i32 {
    if a == b"H  " || b == b"H  " { 6200 } else { 10000 }
}

type V2kAtom<'a> = (i32, bool, i32, bool, [u8; 3], &'a [u8]);
type V2kBond<'a> = (usize, usize, usize, &'a [u8]);
type ParsedBlock<'a> = (&'a [u8], &'a [u8], usize, usize, Vec<V2kAtom<'a>>, Vec<V2kBond<'a>>, &'a [u8]);

fn parse_v2000_block(blk: &[u8]) -> Option<ParsedBlock<'_>> {
    let (mut nl, mut cnt) = ([0usize; 4], 0usize);
    for (i, &b) in blk.iter().enumerate() {
        if b == b'\n' { nl[cnt] = i + 1; cnt += 1; if cnt == 4 { break; } }
    }
    if cnt < 4 { return None; }
    let (hdr, cnt_line) = (&blk[..nl[2]], &blk[nl[2]..nl[3]]);
    if cnt_line.len() < 12 || !cnt_line.ends_with(b"V2000\n") { return None; }
    let (na, nb) = (parse_i3_canon(&cnt_line[0..3])?, parse_i3_canon(&cnt_line[3..6])?);
    let mut cur = nl[3];
    let mut atoms = Vec::with_capacity(na);
    for _ in 0..na {
        let rel = blk.get(cur..)?.iter().position(|&b| b == b'\n')?;
        let line = blk.get(cur..cur + rel + 1)?;
        cur += rel + 1;
        if line.len() < 36 || line[30] != b' ' { return None; }
        let (x, nzx) = parse_coord(&line[0..10])?;
        let (y, nzy) = parse_coord(&line[10..20])?;
        if &line[20..30] != b"    0.0000" { return None; }
        atoms.push((x, nzx, y, nzy, [line[31], line[32], line[33]], &line[34..]));
    }
    let mut bonds = Vec::with_capacity(nb);
    for _ in 0..nb {
        let rel = blk.get(cur..)?.iter().position(|&b| b == b'\n')?;
        let line = blk.get(cur..cur + rel + 1)?;
        cur += rel + 1;
        if line.len() < 10 { return None; }
        let (u, v, bt) = (parse_i3_canon(&line[0..3])?, parse_i3_canon(&line[3..6])?, parse_i3_canon(&line[6..9])?);
        if bt > 255 { return None; }
        bonds.push((u, v, bt, &line[9..]));
    }
    Some((hdr, cnt_line, na, nb, atoms, bonds, blk.get(cur..)?))
}

struct StrDict<'a> { map: HashMap<&'a [u8], u8>, list: Vec<&'a [u8]>, limit: usize }
impl<'a> StrDict<'a> {
    fn new(limit: usize) -> Self { Self { map: HashMap::new(), list: Vec::new(), limit } }
    fn encode(&mut self, s: &'a [u8], ids: &mut Vec<u8>, raw: &mut Vec<u8>) {
        if let Some(&id) = self.map.get(s) {
            ids.push(id);
        } else if self.list.len() < self.limit {
            let id = self.list.len() as u8;
            self.list.push(s); self.map.insert(s, id); ids.push(id);
        } else {
            ids.push(0xFF); put_u32v(raw, s.len() as u32); raw.extend_from_slice(s);
        }
    }
    fn serialize(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_u32v(&mut out, self.list.len() as u32);
        for &s in &self.list { put_u32v(&mut out, s.len() as u32); out.extend_from_slice(s); }
        out
    }
}

fn load_dict<'a>(src: &'a [u8]) -> Result<Vec<&'a [u8]>, String> {
    let mut p = 0usize;
    let n = get_u32v(src, &mut p)? as usize;
    if n > 255 { return Err("GOC2 dict too large".into()); }
    let mut list = Vec::with_capacity(n);
    for _ in 0..n {
        let l = get_u32v(src, &mut p)? as usize;
        let end = p.checked_add(l).ok_or("GOC2 dict overflow")?;
        list.push(src.get(p..end).ok_or("GOC2 dict eof")?);
        p = end;
    }
    Ok(list)
}

fn push_checked(out: &mut Vec<u8>, bytes: &[u8], max_out: usize) -> Result<(), String> {
    if out.len().checked_add(bytes.len()).is_none_or(|n| n > max_out) {
        return Err("GOC2 exceeds output budget".into());
    }
    out.extend_from_slice(bytes);
    Ok(())
}

/// Strictly bijective GOC2 encoder for 2D V2000 SDF molecular catalogs.
pub fn goc_encode(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 4096 || !data.windows(5).take(4096).any(|w| w == b"V2000") { return None; }
    let (mut flags, mut raw_esc, mut headers, mut counts, mut tails) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut elems, mut ar_ids, mut ar_raw) = (Vec::new(), Vec::new(), Vec::new());
    let (mut bonds_uv, mut bond_type, mut br_ids, mut br_raw) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut roots_xy, mut angles, mut chirals) = (Vec::new(), Vec::new(), Vec::new());
    let (mut res_ex, mut res_ey, mut nz_bits) = (Vec::new(), Vec::new(), Vec::new());
    let (mut ar_dict, mut br_dict) = (StrDict::new(254), StrDict::new(254));
    let (mut pos, mut canon_cnt, mut tot_cnt) = (0usize, 0usize, 0usize);
    let delim = b"$$$$\n";

    while pos < data.len() {
        let blk_end = match data[pos..].windows(delim.len()).position(|w| w == delim) {
            Some(rel) => pos + rel + delim.len(), None => data.len(),
        };
        let blk = &data[pos..blk_end];
        pos = blk_end;
        tot_cnt += 1;
        let Some((hdr, cnt_line, na, nb, atoms, bonds, tail)) = parse_v2000_block(blk) else {
            flags.push(1u8); put_u32v(&mut raw_esc, blk.len() as u32); raw_esc.extend_from_slice(blk); continue;
        };
        canon_cnt += 1; flags.push(0u8);
        put_u32v(&mut headers, hdr.len() as u32); headers.extend_from_slice(hdr);
        put_u32v(&mut counts, na as u32); put_u32v(&mut counts, nb as u32);
        put_u32v(&mut counts, cnt_line.len() as u32); counts.extend_from_slice(cnt_line);
        put_u32v(&mut tails, tail.len() as u32); tails.extend_from_slice(tail);

        let (mut adj, mut elem_arr, mut xy_arr) = (vec![Vec::new(); na], Vec::with_capacity(na), Vec::with_capacity(na));
        for &(x, nzx, y, nzy, ref el, rest) in &atoms {
            elems.extend_from_slice(el); ar_dict.encode(rest, &mut ar_ids, &mut ar_raw);
            elem_arr.push(*el); xy_arr.push((x, y));
            if x == 0 { nz_bits.push(u8::from(nzx)); }
            if y == 0 { nz_bits.push(u8::from(nzy)); }
        }
        for &(u, v, bt, rest) in &bonds {
            let (lo, hi, ord) = if u <= v { (u, v, 0u32) } else { (v, u, 1u32) };
            put_u32v(&mut bonds_uv, (lo as u32) << 1 | ord);
            put_u32v(&mut bonds_uv, hi.saturating_sub(lo) as u32);
            bond_type.push(bt as u8); br_dict.encode(rest, &mut br_ids, &mut br_raw);
            if u >= 1 && u <= na && v >= 1 && v <= na && u != v {
                adj[u - 1].push(v - 1); adj[v - 1].push(u - 1);
            }
        }
        let mut prev_root = (0i32, 0i32);
        for i in 0..na {
            let mut dec_nb: Vec<usize> = adj[i].iter().copied().filter(|&j| j < i).collect();
            dec_nb.sort_unstable(); dec_nb.dedup();
            let (xi, yi) = xy_arr[i];
            if dec_nb.is_empty() {
                put_u32v(&mut roots_xy, zigzag_i32(xi.wrapping_sub(prev_root.0)));
                put_u32v(&mut roots_xy, zigzag_i32(yi.wrapping_sub(prev_root.1)));
                prev_root = (xi, yi);
            } else if dec_nb.len() >= 2 {
                let (p1, p2) = (dec_nb[0], dec_nb[1]);
                let (l1, l2) = (bond_len_for(&elem_arr[p1], &elem_arr[i]), bond_len_for(&elem_arr[p2], &elem_arr[i]));
                if let Some((c0, c1)) = circle_intersections(xy_arr[p1], l1, xy_arr[p2], l2) {
                    let e0 = (xi.wrapping_sub(c0.0)).unsigned_abs().saturating_add((yi.wrapping_sub(c0.1)).unsigned_abs());
                    let e1 = (xi.wrapping_sub(c1.0)).unsigned_abs().saturating_add((yi.wrapping_sub(c1.1)).unsigned_abs());
                    let (ch, pred) = if e0 <= e1 { (0u8, c0) } else { (1u8, c1) };
                    chirals.push(ch);
                    put_u32v(&mut res_ex, zigzag_i32(xi.wrapping_sub(pred.0)));
                    put_u32v(&mut res_ey, zigzag_i32(yi.wrapping_sub(pred.1)));
                } else {
                    let (dx, dy) = (xi.wrapping_sub(xy_arr[p1].0), yi.wrapping_sub(xy_arr[p1].1));
                    let a = nearest_d6(dx, dy, l1);
                    let (vx, vy) = d6_vec(l1, a);
                    angles.push(a as u8);
                    put_u32v(&mut res_ex, zigzag_i32(dx.wrapping_sub(vx)));
                    put_u32v(&mut res_ey, zigzag_i32(dy.wrapping_sub(vy)));
                }
            } else {
                let p1 = dec_nb[0];
                let l1 = bond_len_for(&elem_arr[p1], &elem_arr[i]);
                let (dx, dy) = (xi.wrapping_sub(xy_arr[p1].0), yi.wrapping_sub(xy_arr[p1].1));
                let anchor = adj[p1].iter().copied().find(|&g| g < p1).map(|p2| {
                    let lp = bond_len_for(&elem_arr[p2], &elem_arr[p1]);
                    nearest_d6(xy_arr[p1].0.wrapping_sub(xy_arr[p2].0), xy_arr[p1].1.wrapping_sub(xy_arr[p2].1), lp)
                }).unwrap_or(0);
                let a = nearest_d6(dx, dy, l1);
                let (vx, vy) = d6_vec(l1, a);
                angles.push(((a + 12 - anchor) % 12) as u8);
                put_u32v(&mut res_ex, zigzag_i32(dx.wrapping_sub(vx)));
                put_u32v(&mut res_ey, zigzag_i32(dy.wrapping_sub(vy)));
            }
        }
    }
    if canon_cnt * 100 < tot_cnt.max(1) * 50 { return None; }
    let mut nz_packed = vec![0u8; nz_bits.len().div_ceil(8)];
    for (i, &b) in nz_bits.iter().enumerate() { if b != 0 { nz_packed[i >> 3] |= 1 << (i & 7); } }
    let (ar_d, br_d) = (ar_dict.serialize(), br_dict.serialize());

    let mut out = Vec::with_capacity(data.len() / 4);
    out.extend_from_slice(b"GOC2");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(tot_cnt as u32).to_le_bytes());
    out.extend_from_slice(&(nz_bits.len() as u32).to_le_bytes());
    for b in [
        &flags, &raw_esc, &headers, &counts, &elems, &ar_d, &ar_ids, &ar_raw,
        &bonds_uv, &bond_type, &br_d, &br_ids, &br_raw, &roots_xy, &angles,
        &chirals, &res_ex, &res_ey, &nz_packed, &tails,
    ] { push_blob(&mut out, b); }
    Some(out)
}

/// Strictly bounded inverse of `goc_encode` (`GOC2`).
pub fn goc_decode(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 16 || &blob[..4] != b"GOC2" { return Err("bad GOC2 magic".into()); }
    let orig_len = rd_u32(blob, 4).ok_or("GOC2 orig_len")? as usize;
    let tot_cnt = rd_u32(blob, 8).ok_or("GOC2 tot_cnt")? as usize;
    let nz_len = rd_u32(blob, 12).ok_or("GOC2 nz_len")? as usize;
    if orig_len > max_out || tot_cnt > max_out || nz_len > max_out {
        return Err("GOC2 header exceeds budget".into());
    }
    let mut pos = 16usize;
    let flags = pull_blob(blob, &mut pos)?; let raw_esc = pull_blob(blob, &mut pos)?;
    let headers = pull_blob(blob, &mut pos)?; let counts = pull_blob(blob, &mut pos)?;
    let elems = pull_blob(blob, &mut pos)?; let ar_d_b = pull_blob(blob, &mut pos)?;
    let ar_ids = pull_blob(blob, &mut pos)?; let ar_raw = pull_blob(blob, &mut pos)?;
    let bonds_uv = pull_blob(blob, &mut pos)?; let bond_type = pull_blob(blob, &mut pos)?;
    let br_d_b = pull_blob(blob, &mut pos)?; let br_ids = pull_blob(blob, &mut pos)?;
    let br_raw = pull_blob(blob, &mut pos)?; let roots_xy = pull_blob(blob, &mut pos)?;
    let angles = pull_blob(blob, &mut pos)?; let chirals = pull_blob(blob, &mut pos)?;
    let res_ex = pull_blob(blob, &mut pos)?; let res_ey = pull_blob(blob, &mut pos)?;
    let nz_packed = pull_blob(blob, &mut pos)?; let tails = pull_blob(blob, &mut pos)?;
    if pos != blob.len() || flags.len() != tot_cnt { return Err("GOC2 framing mismatch".into()); }

    let (ar_d, br_d) = (load_dict(ar_d_b)?, load_dict(br_d_b)?);
    let (mut p_esc, mut p_hdr, mut p_cnt, mut p_el, mut p_ai, mut p_ar) = (0, 0, 0, 0, 0, 0);
    let (mut p_buv, mut p_bt, mut p_bi, mut p_br) = (0, 0, 0, 0);
    let (mut p_rt, mut p_ang, mut p_ch, mut p_ex, mut p_ey, mut p_nz, mut p_tl) = (0, 0, 0, 0, 0, 0, 0);
    let mut out = Vec::with_capacity(orig_len);

    for &fl in flags {
        if fl == 1 {
            let bl = get_u32v(raw_esc, &mut p_esc)? as usize;
            let end = p_esc.checked_add(bl).ok_or("GOC2 esc overflow")?;
            push_checked(&mut out, raw_esc.get(p_esc..end).ok_or("GOC2 esc eof")?, orig_len)?;
            p_esc = end; continue;
        }
        let hl = get_u32v(headers, &mut p_hdr)? as usize;
        let hdr = headers.get(p_hdr..p_hdr.checked_add(hl).ok_or("GOC2 hdr ovf")?).ok_or("GOC2 hdr eof")?;
        p_hdr += hl;
        let (na, nb) = (get_u32v(counts, &mut p_cnt)? as usize, get_u32v(counts, &mut p_cnt)? as usize);
        let cl = get_u32v(counts, &mut p_cnt)? as usize;
        if na > max_out || nb > max_out { return Err("GOC2 atom/bond budget exceeded".into()); }
        let cnt_line = counts.get(p_cnt..p_cnt.checked_add(cl).ok_or("GOC2 cnt ovf")?).ok_or("GOC2 cnt eof")?;
        p_cnt += cl;
        let tl = get_u32v(tails, &mut p_tl)? as usize;
        let tail = tails.get(p_tl..p_tl.checked_add(tl).ok_or("GOC2 tail ovf")?).ok_or("GOC2 tail eof")?;
        p_tl += tl;

        let (mut elem_arr, mut ar_arr) = (Vec::with_capacity(na), Vec::with_capacity(na));
        for _ in 0..na {
            let s = elems.get(p_el..p_el + 3).ok_or("GOC2 elem eof")?; p_el += 3;
            elem_arr.push([s[0], s[1], s[2]]);
            let id = *ar_ids.get(p_ai).ok_or("GOC2 aid eof")?; p_ai += 1;
            if id == 0xFF {
                let rl = get_u32v(ar_raw, &mut p_ar)? as usize;
                let end = p_ar.checked_add(rl).ok_or("GOC2 ar ovf")?;
                ar_arr.push(ar_raw.get(p_ar..end).ok_or("GOC2 ar eof")?); p_ar = end;
            } else { ar_arr.push(*ar_d.get(id as usize).ok_or("GOC2 bad aid")?); }
        }
        let (mut adj, mut bond_lines) = (vec![Vec::new(); na], Vec::with_capacity(nb));
        for _ in 0..nb {
            let (lo_f, diff) = (get_u32v(bonds_uv, &mut p_buv)?, get_u32v(bonds_uv, &mut p_buv)? as usize);
            let lo = (lo_f >> 1) as usize;
            let hi = lo.checked_add(diff).ok_or("GOC2 bond ovf")?;
            let (u, v) = if (lo_f & 1) == 0 { (lo, hi) } else { (hi, lo) };
            let bt = *bond_type.get(p_bt).ok_or("GOC2 btype eof")?; p_bt += 1;
            let id = *br_ids.get(p_bi).ok_or("GOC2 bid eof")?; p_bi += 1;
            let br = if id == 0xFF {
                let bl = get_u32v(br_raw, &mut p_br)? as usize;
                let end = p_br.checked_add(bl).ok_or("GOC2 br ovf")?;
                let s = br_raw.get(p_br..end).ok_or("GOC2 br eof")?; p_br = end; s
            } else { *br_d.get(id as usize).ok_or("GOC2 bad bid")? };
            bond_lines.push((u, v, bt, br));
            if u >= 1 && u <= na && v >= 1 && v <= na && u != v { adj[u - 1].push(v - 1); adj[v - 1].push(u - 1); }
        }

        let (mut xy_arr, mut prev_root) = (vec![(0i32, 0i32); na], (0i32, 0i32));
        for i in 0..na {
            let mut dec_nb: Vec<usize> = adj[i].iter().copied().filter(|&j| j < i).collect();
            dec_nb.sort_unstable(); dec_nb.dedup();
            if dec_nb.is_empty() {
                let dx = unzigzag_i32(get_u32v(roots_xy, &mut p_rt)?);
                let dy = unzigzag_i32(get_u32v(roots_xy, &mut p_rt)?);
                prev_root = (prev_root.0.wrapping_add(dx), prev_root.1.wrapping_add(dy));
                xy_arr[i] = prev_root;
            } else if dec_nb.len() >= 2 {
                let (p1, p2) = (dec_nb[0], dec_nb[1]);
                let (l1, l2) = (bond_len_for(&elem_arr[p1], &elem_arr[i]), bond_len_for(&elem_arr[p2], &elem_arr[i]));
                if let Some((c0, c1)) = circle_intersections(xy_arr[p1], l1, xy_arr[p2], l2) {
                    let ch = *chirals.get(p_ch).ok_or("GOC2 chiral eof")?; p_ch += 1;
                    let pred = if ch == 0 { c0 } else { c1 };
                    let ex = unzigzag_i32(get_u32v(res_ex, &mut p_ex)?);
                    let ey = unzigzag_i32(get_u32v(res_ey, &mut p_ey)?);
                    xy_arr[i] = (pred.0.wrapping_add(ex), pred.1.wrapping_add(ey));
                } else {
                    let a = *angles.get(p_ang).ok_or("GOC2 ang eof")? as usize; p_ang += 1;
                    let (vx, vy) = d6_vec(l1, a);
                    let ex = unzigzag_i32(get_u32v(res_ex, &mut p_ex)?);
                    let ey = unzigzag_i32(get_u32v(res_ey, &mut p_ey)?);
                    xy_arr[i] = (xy_arr[p1].0.wrapping_add(vx).wrapping_add(ex), xy_arr[p1].1.wrapping_add(vy).wrapping_add(ey));
                }
            } else {
                let p1 = dec_nb[0];
                let l1 = bond_len_for(&elem_arr[p1], &elem_arr[i]);
                let anchor = adj[p1].iter().copied().find(|&g| g < p1).map(|p2| {
                    let lp = bond_len_for(&elem_arr[p2], &elem_arr[p1]);
                    nearest_d6(xy_arr[p1].0.wrapping_sub(xy_arr[p2].0), xy_arr[p1].1.wrapping_sub(xy_arr[p2].1), lp)
                }).unwrap_or(0);
                let a_rel = *angles.get(p_ang).ok_or("GOC2 ang eof")? as usize; p_ang += 1;
                let (vx, vy) = d6_vec(l1, (a_rel + anchor) % 12);
                let ex = unzigzag_i32(get_u32v(res_ex, &mut p_ex)?);
                let ey = unzigzag_i32(get_u32v(res_ey, &mut p_ey)?);
                xy_arr[i] = (xy_arr[p1].0.wrapping_add(vx).wrapping_add(ex), xy_arr[p1].1.wrapping_add(vy).wrapping_add(ey));
            }
        }
        push_checked(&mut out, hdr, orig_len)?;
        push_checked(&mut out, cnt_line, orig_len)?;
        for i in 0..na {
            let nzx = if xy_arr[i].0 == 0 {
                let nb_byte = *nz_packed.get(p_nz >> 3).ok_or("GOC2 nz eof")?;
                let b = ((nb_byte >> (p_nz & 7)) & 1) != 0; p_nz += 1; b
            } else { false };
            let nzy = if xy_arr[i].1 == 0 {
                let nb_byte = *nz_packed.get(p_nz >> 3).ok_or("GOC2 nz eof")?;
                let b = ((nb_byte >> (p_nz & 7)) & 1) != 0; p_nz += 1; b
            } else { false };
            push_checked(&mut out, fmt_coord(xy_arr[i].0, nzx).as_bytes(), orig_len)?;
            push_checked(&mut out, fmt_coord(xy_arr[i].1, nzy).as_bytes(), orig_len)?;
            push_checked(&mut out, b"    0.0000 ", orig_len)?;
            push_checked(&mut out, &elem_arr[i], orig_len)?;
            push_checked(&mut out, ar_arr[i], orig_len)?;
        }
        for (u, v, bt, br) in bond_lines {
            push_checked(&mut out, format!("{u:3}{v:3}{bt:3}").as_bytes(), orig_len)?;
            push_checked(&mut out, br, orig_len)?;
        }
        push_checked(&mut out, tail, orig_len)?;
    }
    if p_nz != nz_len || out.len() != orig_len { return Err("GOC2 length/nz mismatch".into()); }
    Ok(out)
}

