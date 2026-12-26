// Low-level scanners, hex/timestamp/varint helpers, and schema-agnostic clustering for TJ2\x01.
use std::collections::{HashMap, HashSet};

pub const TJ2_MAGIC: &[u8; 4] = b"TJ2\x01";
pub const FLAG_TRAILING_NL: u8 = 0x01;
pub const FLAG_HAS_PERM: u8 = 0x02;
pub const OP_EQ: u8 = 0x01;
pub const OP_LIT_STR: u8 = 0x02;
pub const OP_HEX: u8 = 0x03;
pub const OP_TS: u8 = 0x04;
pub const OP_NUM: u8 = 0x05;
pub const OP_TPL: u8 = 0x06;
pub const OP_TPL_HEX: u8 = 0x07;
pub const OP_TRUE: u8 = 0x08;
pub const OP_FALSE: u8 = 0x0B;
pub const OP_NULL: u8 = 0x0C;
pub const MAX_DEPTH: usize = 64;
pub const MAX_ROW_SLOTS: usize = 64;
pub const MAX_HEX_DICT: usize = 65_536;
pub const MAX_PATS: usize = 4_096;
const MAX_CLUSTER_LINES: usize = 200_000;
const HEX_CHARS: &[u8; 16] = b"0123456789abcdef";

#[inline]
pub fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(((v as u8) & 0x7F) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

#[inline]
pub fn get_varint(data: &[u8], pos: &mut usize) -> Result<u64, String> {
    let mut v = 0u64;
    let mut shift = 0u32;
    loop {
        let b = *data.get(*pos).ok_or("truncated varint in TJ2 stream")?;
        *pos += 1;
        if shift >= 64 || (shift == 63 && b > 1) {
            return Err("varint overflow in TJ2 stream".into());
        }
        v |= u64::from(b & 0x7F) << shift;
        if (b & 0x80) == 0 {
            return Ok(v);
        }
        shift += 7;
    }
}

#[inline]
pub fn zigzag_enc(v: i64) -> u64 { ((v << 1) ^ (v >> 63)) as u64 }
#[inline]
pub fn zigzag_dec(z: u64) -> i64 { ((z >> 1) as i64) ^ -((z & 1) as i64) }

pub type HexBytes = ([u8; 32], u8);

const HEX_LUT: [u8; 256] = {
    let mut t = [255u8; 256];
    let mut i = 0u8;
    while i < 10 { t[(b'0' + i) as usize] = i; i += 1; }
    let mut j = 0u8;
    while j < 6 { t[(b'a' + j) as usize] = 10 + j; j += 1; }
    t
};

#[inline]
fn hex_nib(b: u8) -> u8 { HEX_LUT[b as usize] }

#[inline]
fn is_hex_byte(b: u8) -> bool { b.is_ascii_hexdigit() }

pub fn parse_lower_hex_exact(s: &[u8]) -> Option<HexBytes> {
    let len = s.len();
    if !matches!(len, 32 | 40 | 64) { return None; }
    let mut buf = [0u8; 32];
    for (dst, &[hi_b, lo_b]) in buf.iter_mut().zip(s.as_chunks::<2>().0.iter()) {
        let (hi, lo) = (hex_nib(hi_b), hex_nib(lo_b));
        if (hi | lo) >= 16 { return None; }
        *dst = (hi << 4) | lo;
    }
    Some((buf, (len / 2) as u8))
}

pub fn find_embedded_hex(s: &[u8], start: usize) -> Option<(usize, usize, HexBytes)> {
    let len = s.len();
    let mut i = start;
    while i + 32 <= len {
        if hex_nib(s[i]) >= 16 || (i > 0 && is_hex_byte(s[i - 1])) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < len && hex_nib(s[j]) < 16 { j += 1; }
        let next_is_hex = j < len && is_hex_byte(s[j]);
        if !next_is_hex && matches!(j - i, 32 | 40 | 64) {
            let raw = parse_lower_hex_exact(&s[i..j])?;
            return Some((i, j, raw));
        }
        i = j.max(i + 1);
    }
    None
}

#[inline]
pub fn is_utc_ts20(s: &[u8]) -> bool {
    let Ok(a): Result<&[u8; 20], _> = s.try_into() else { return false; };
    if a[19] != b'Z' || a[10] != b'T' || a[4] != b'-' || a[7] != b'-' || a[13] != b':' || a[16] != b':' {
        return false;
    }
    a[0].is_ascii_digit() && a[1].is_ascii_digit() && a[2].is_ascii_digit() && a[3].is_ascii_digit()
        && a[5].is_ascii_digit() && a[6].is_ascii_digit() && a[8].is_ascii_digit() && a[9].is_ascii_digit()
        && a[11].is_ascii_digit() && a[12].is_ascii_digit() && a[14].is_ascii_digit() && a[15].is_ascii_digit()
        && a[17].is_ascii_digit() && a[18].is_ascii_digit()
}

#[inline]
pub fn scan_str_end(line: &[u8], start: usize) -> Option<usize> {
    let len = line.len();
    let mut i = start + 1;
    while i < len {
        let b = line[i];
        if b == b'\\' {
            i = i.checked_add(2)?;
            if i > len { return None; }
            continue;
        }
        if b == b'"' { return Some(i + 1); }
        i += 1;
    }
    None
}

#[inline]
pub fn find_subslice(hay: &[u8], needle: &[u8]) -> Option<usize> {
    let n = needle.len();
    if n == 0 || n > hay.len() { return None; }
    let (first, last) = (needle[0], needle[n - 1]);
    let limit = hay.len() - n;
    let mid = &needle[1..n - 1];
    let mut i = 0usize;
    while i <= limit {
        if hay[i] == first && hay[i + n - 1] == last && (n <= 2 || &hay[i + 1..i + n - 1] == mid) {
            return Some(i);
        }
        i += 1;
    }
    None
}

#[inline]
pub fn is_num_byte(b: u8) -> bool {
    matches!(b, b'0'..=b'9' | b'.' | b'e' | b'E' | b'+' | b'-')
}

#[inline]
pub fn is_delim(b: Option<&u8>) -> bool {
    matches!(b, None | Some(b',' | b'}' | b']' | b' ' | b'\t' | b'\r' | b'\n'))
}

pub fn push_lower_hex(out: &mut Vec<u8>, bytes: &[u8]) {
    for &b in bytes {
        out.push(HEX_CHARS[(b >> 4) as usize]);
        out.push(HEX_CHARS[(b & 0x0F) as usize]);
    }
}

pub fn read_u32_le(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b.get(off..off + 4).ok_or("truncated u32 in TJ2 header")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn take_nul_slice<'a>(buf: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    let tail = buf.get(*pos..).ok_or("TJ2 stream overflow")?;
    let rel = tail.iter().position(|&b| b == 0).ok_or("missing NUL terminator in TJ2 stream")?;
    *pos = pos.checked_add(rel + 1).ok_or("TJ2 offset overflow")?;
    tail.get(..rel).ok_or_else(|| "TJ2 slice out of bounds".into())
}

pub fn push_checked(dst: &mut Vec<u8>, bytes: &[u8], limit: usize) -> Result<(), String> {
    if dst.len().checked_add(bytes.len()).is_none_or(|n| n > limit) {
        return Err("TJ2 decoded output exceeds expected_raw_len".into());
    }
    dst.extend_from_slice(bytes);
    Ok(())
}

fn extract_kv_val<'a>(line: &'a [u8], pat: &[u8]) -> &'a [u8] {
    let head = line.get(..line.len().min(1024)).unwrap_or(line);
    let Some(pos) = find_subslice(head, pat) else { return b""; };
    let st = pos + pat.len();
    let max_end = head.len().min(st.saturating_add(80));
    let Some(rel) = head.get(st..max_end).and_then(|s| s.iter().position(|&b| b == b'"')) else {
        return b"";
    };
    head.get(st..st + rel).unwrap_or(b"")
}

fn scan_top_keys_sig(line: &[u8]) -> u64 {
    let (mut h, mut i, mut depth) = (0xcbf2_9ce4_8422_2325u64, 0usize, 0usize);
    let head = line.get(..line.len().min(2048)).unwrap_or(line);
    while let Some(&b) = head.get(i) {
        match b {
            b'"' => {
                let Some(end) = scan_str_end(head, i) else { break; };
                if depth == 1 {
                    let mut k = end;
                    while matches!(head.get(k), Some(b' ' | b'\t')) { k += 1; }
                    if head.get(k) == Some(&b':') {
                        for &kb in head.get(i + 1..end - 1).unwrap_or(b"") {
                            h ^= u64::from(kb);
                            h = h.wrapping_mul(0x100_0000_01b3);
                        }
                        h ^= 0xFF;
                    }
                }
                i = end;
            }
            b'{' | b'[' => { depth += 1; i += 1; }
            b'}' | b']' => { depth = depth.saturating_sub(1); i += 1; }
            _ => i += 1,
        }
    }
    h
}

/// Computes a schema-agnostic line clustering order when lines have heterogeneous shapes.
pub fn auto_cluster_lines(lines: &[&[u8]]) -> Option<Vec<usize>> {
    if lines.len() < 16 || lines.len() > MAX_CLUSTER_LINES { return None; }
    let nsample = lines.len().min(128);
    let mut shapes = HashSet::new();
    let mut key_vals: HashMap<&[u8], Vec<&[u8]>> = HashMap::new();
    for &ln in lines.get(..nsample)? {
        shapes.insert(scan_top_keys_sig(ln));
        let head = ln.get(..ln.len().min(1024)).unwrap_or(ln);
        let (mut seen, mut i) = (HashSet::new(), 0usize);
        while let Some(&b) = head.get(i) {
            if b != b'"' { i += 1; continue; }
            let Some(kend) = scan_str_end(head, i) else { break; };
            let key = head.get(i + 1..kend - 1).unwrap_or(b"");
            i = kend;
            if head.get(i) != Some(&b':') || head.get(i + 1) != Some(&b'"') { continue; }
            let Some(vend) = scan_str_end(head, i + 1) else { break; };
            let val = head.get(i + 2..vend - 1).unwrap_or(b"");
            i = vend;
            if (1..=32).contains(&key.len()) && (1..=80).contains(&val.len())
                && !key.contains(&b'\\') && !val.contains(&b'\\') && seen.insert(key)
            {
                key_vals.entry(key).or_default().push(val);
            }
        }
    }
    // Skip clustering on uniform-schema logs to preserve monotonic timestamps.
    if shapes.len() < 2 { return None; }
    let (mut prim_key, mut prim_score): (Option<&[u8]>, isize) = (None, -1);
    let (mut sec_key, mut sec_score): (Option<&[u8]>, usize) = (None, 0);
    for (&k, vs) in &key_vals {
        if vs.len() * 5 < nsample * 2 { continue; }
        let mut cnt: HashMap<&[u8], usize> = HashMap::new();
        for &v in vs { *cnt.entry(v).or_insert(0) += 1; }
        let uniq = cnt.len();
        if (2..=64).contains(&uniq) {
            let score = (vs.len() as isize) * 100 - (uniq as isize) * 2;
            if score > prim_score { prim_score = score; prim_key = Some(k); }
        }
    }
    for (&k, vs) in &key_vals {
        if Some(k) == prim_key || vs.len() * 5 < nsample * 2 { continue; }
        let mut cnt: HashMap<&[u8], usize> = HashMap::new();
        for &v in vs { *cnt.entry(v).or_insert(0) += 1; }
        if cnt.len() > 2 {
            let rep: usize = cnt.iter().filter(|&(_, &c)| c > 1).map(|(v, &c)| (c - 1) * v.len()).sum();
            if rep > sec_score { sec_score = rep; sec_key = Some(k); }
        }
    }
    if prim_key.is_none() && sec_key.is_none() { return None; }
    let mk_pat = |ok: Option<&[u8]>| -> Vec<u8> {
        let Some(k) = ok else { return Vec::new(); };
        let mut p = Vec::with_capacity(k.len() + 4);
        p.push(b'"'); p.extend_from_slice(k); p.extend_from_slice(b"\":\""); p
    };
    let (p_pat, s_pat) = (mk_pat(prim_key), mk_pat(sec_key));
    let mut keyed: Vec<(&[u8], &[u8], usize)> = Vec::with_capacity(lines.len());
    for (idx, &ln) in lines.iter().enumerate() {
        let pv = if p_pat.is_empty() { b"" } else { extract_kv_val(ln, &p_pat) };
        let sv = if s_pat.is_empty() { b"" } else { extract_kv_val(ln, &s_pat) };
        keyed.push((pv, sv, idx));
    }
    keyed.sort_unstable();
    let order: Vec<usize> = keyed.into_iter().map(|(_, _, idx)| idx).collect();
    if order.iter().enumerate().all(|(i, &o)| i == o) { None } else { Some(order) }
}
