// Token scanners, LEB128/DoD varints, and MDL stream helpers for text_template_v2.
use crate::zstd_ffi;
use std::collections::HashMap;

pub(crate) const SENTINEL: u8 = 0x01;
pub(crate) const TAG_UUID: u8 = 1;
pub(crate) const TAG_HEX: u8 = 2;
pub(crate) const TAG_QENUM: u8 = 3;
pub(crate) const TAG_IPV4: u8 = 4;
pub(crate) const TAG_UINT: u8 = 5;
pub(crate) const TAG_PINT: u8 = 6;
pub(crate) const STREAM_COUNT: usize = 16;
const MAX_CANON_UINT: u64 = 9_000_000_000_000_000_000;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SlotKind { Uuid, Hex, QEnum, Ipv4, Uint, PInt }

impl SlotKind {
    pub(crate) fn from_tag(t: u8) -> Result<Self, String> {
        match t {
            TAG_UUID => Ok(Self::Uuid),
            TAG_HEX => Ok(Self::Hex),
            TAG_QENUM => Ok(Self::QEnum),
            TAG_IPV4 => Ok(Self::Ipv4),
            TAG_UINT => Ok(Self::Uint),
            TAG_PINT => Ok(Self::PInt),
            _ => Err("unknown template v2 slot tag".into()),
        }
    }
}

pub(crate) fn is_lower_hex(b: u8) -> bool { b.is_ascii_digit() || (b'a'..=b'f').contains(&b) }
pub(crate) fn hex_val(b: u8) -> u8 { if b.is_ascii_digit() { b - b'0' } else { b - b'a' + 10 } }
pub(crate) fn read_u32(data: &[u8], off: usize) -> u32 { u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]]) }

pub(crate) fn parse_uuid(b: &[u8], start: usize) -> Option<[u8; 16]> {
    if start + 36 > b.len() { return None; }
    if start > 0 && b[start - 1].is_ascii_hexdigit() { return None; }
    if b.get(start + 36).is_some_and(|&c| c.is_ascii_hexdigit()) { return None; }
    let s = &b[start..start + 36];
    if s[8] != b'-' || s[13] != b'-' || s[18] != b'-' || s[23] != b'-' { return None; }
    let (mut out, mut oi, mut i) = ([0u8; 16], 0usize, 0usize);
    while i < 36 {
        if s[i] == b'-' { i += 1; continue; }
        if !is_lower_hex(s[i]) || !is_lower_hex(s[i + 1]) { return None; }
        out[oi] = (hex_val(s[i]) << 4) | hex_val(s[i + 1]);
        oi += 1; i += 2;
    }
    Some(out)
}

pub(crate) fn parse_quoted_enum(b: &[u8], start: usize) -> Option<usize> {
    if b[start] != b'\'' { return None; }
    let end_lim = (start + 66).min(b.len());
    for (i, &c) in b[start + 1..end_lim].iter().enumerate() {
        if c == b'\'' { return (i >= 1).then_some(start + 1 + i + 1); }
        if matches!(c, b'\\' | b'\r' | b'\n' | SENTINEL) { return None; }
    }
    None
}

pub(crate) fn parse_hex_token(b: &[u8], start: usize) -> Option<usize> {
    if start > 0 && b[start - 1].is_ascii_alphanumeric() { return None; }
    let mut end = start;
    while end < b.len() && end - start <= 64 && is_lower_hex(b[end]) { end += 1; }
    let len = end - start;
    if !(12..=64).contains(&len) || !len.is_multiple_of(2) { return None; }
    if b.get(end).is_some_and(|&c| c.is_ascii_alphanumeric()) { return None; }
    Some(end)
}

pub(crate) fn parse_ipv4(b: &[u8], start: usize) -> Option<([u8; 4], usize)> {
    if start > 0 && (b[start - 1].is_ascii_alphanumeric() || b[start - 1] == b'.') { return None; }
    let (mut octs, mut pos) = ([0u8; 4], start);
    for (idx, slot) in octs.iter_mut().enumerate() {
        let (d0, mut val) = (pos, 0u16);
        while pos < b.len() && b[pos].is_ascii_digit() {
            val = val.saturating_mul(10) + u16::from(b[pos] - b'0');
            if val > 255 { return None; }
            pos += 1;
        }
        let dlen = pos - d0;
        if dlen == 0 || (dlen > 1 && b[d0] == b'0') { return None; }
        *slot = val as u8;
        if idx < 3 {
            if b.get(pos) != Some(&b'.') { return None; }
            pos += 1;
        }
    }
    if b.get(pos).is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'.') { return None; }
    Some((octs, pos))
}

pub(crate) fn parse_uint(b: &[u8], start: usize) -> Option<(u64, u8, usize)> {
    if !b[start].is_ascii_digit() || (start > 0 && b[start - 1].is_ascii_digit()) { return None; }
    let mut end = start;
    while end < b.len() && b[end].is_ascii_digit() { end += 1; }
    let len = end - start;
    if len > 19 { return None; }
    let mut val = 0u64;
    for &c in &b[start..end] {
        val = val.checked_mul(10)?.checked_add(u64::from(c - b'0'))?;
        if val > MAX_CANON_UINT { return None; }
    }
    Some((val, if len > 1 && b[start] == b'0' { len as u8 } else { 0 }, end))
}

pub(crate) fn detect_quoted_enums(sample: &[u8]) -> bool {
    let (mut counts, mut i, lim) = (HashMap::<&[u8], u32>::new(), 0usize, sample.len().min(32768));
    while i < lim {
        if sample[i] == b'\'' && let Some(next) = parse_quoted_enum(sample, i) {
            *counts.entry(&sample[i..next]).or_insert(0) += 1;
            i = next;
        } else { i += 1; }
    }
    counts.values().filter(|&&c| c >= 3).count() >= 2
}

pub(crate) fn write_leb128(out: &mut Vec<u8>, mut v: u128) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        out.push(if v != 0 { b | 0x80 } else { b });
        if v == 0 { break; }
    }
}

pub(crate) fn read_leb128(data: &[u8], pos: &mut usize) -> Result<u128, String> {
    let (mut val, mut shift) = (0u128, 0u32);
    loop {
        let b = *data.get(*pos).ok_or("truncated varint")?;
        *pos += 1;
        if shift == 126 && b > 3 { return Err("varint overflow".into()); }
        val |= u128::from(b & 0x7f) << shift;
        if b & 0x80 == 0 { return Ok(val); }
        shift += 7;
        if shift > 126 { return Err("varint too long".into()); }
    }
}

pub(crate) fn encode_dod(vals: &[u64], out: &mut Vec<u8>) {
    let (mut prev, mut prev_d) = (0i128, 0i128);
    for &v in vals {
        let cur = i128::from(v);
        let d = cur - prev;
        let dd = d - prev_d;
        write_leb128(out, ((dd << 1) ^ (dd >> 127)) as u128);
        prev = cur; prev_d = d;
    }
}

pub(crate) fn decode_dod(data: &[u8], pos: &mut usize, count: usize, out: &mut Vec<u64>) -> Result<(), String> {
    out.clear();
    let (mut prev, mut prev_d) = (0i128, 0i128);
    for _ in 0..count {
        let z = read_leb128(data, pos)?;
        let dd = ((z >> 1) as i128) ^ (-((z & 1) as i128));
        let d = prev_d.checked_add(dd).ok_or("delta overflow")?;
        let cur = prev.checked_add(d).ok_or("value overflow")?;
        out.push(u64::try_from(cur).map_err(|_| "slot value out of u64 range")?);
        prev = cur; prev_d = d;
    }
    Ok(())
}

pub(crate) fn pack_streams(streams: &[Vec<u8>], zstd_level: i32) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for s in streams {
        let rl = u32::try_from(s.len()).ok()?;
        let (flag, payload) = if s.is_empty() { (0u8, Vec::new()) } else {
            match zstd_ffi::compress(s, zstd_level) {
                Ok(z) if z.len() < s.len() => (1u8, z),
                _ => (0u8, s.clone()),
            }
        };
        let cl = u32::try_from(payload.len()).ok()?;
        out.push(flag);
        out.extend_from_slice(&rl.to_le_bytes());
        out.extend_from_slice(&cl.to_le_bytes());
        out.extend_from_slice(&payload);
    }
    Some(out)
}

pub(crate) fn unpack_streams(payload: &[u8], expected_raw_len: usize) -> Result<Vec<Vec<u8>>, String> {
    if expected_raw_len > zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES {
        return Err("template v2 expected_raw_len exceeds limit".into());
    }
    let budget = expected_raw_len.saturating_mul(4).saturating_add(256 * 1024).min(zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES);
    let (mut pos, mut total_raw, mut meta) = (0usize, 0usize, Vec::with_capacity(STREAM_COUNT));
    for _ in 0..STREAM_COUNT {
        if pos + 9 > payload.len() { return Err("truncated template v2 stream header".into()); }
        let (flag, rl, cl) = (payload[pos], read_u32(payload, pos + 1) as usize, read_u32(payload, pos + 5) as usize);
        if flag > 1 { return Err("invalid stream flag".into()); }
        total_raw = total_raw.checked_add(rl).ok_or("template v2 total_raw overflow")?;
        if total_raw > budget { return Err("template v2 cumulative stream size exceeds budget".into()); }
        pos += 9;
        let end = pos.checked_add(cl).ok_or("stream overflow")?;
        if end > payload.len() { return Err("truncated template v2 stream payload".into()); }
        meta.push((flag, rl, pos, end));
        pos = end;
    }
    if pos != payload.len() { return Err("trailing bytes in template v2 payload".into()); }
    let mut streams = Vec::with_capacity(STREAM_COUNT);
    for (flag, rl, st_off, end) in meta {
        let chunk = &payload[st_off..end];
        streams.push(match flag {
            0 if chunk.len() == rl => chunk.to_vec(),
            0 => return Err("raw stream length mismatch".into()),
            _ => zstd_ffi::decompress(chunk, rl)?,
        });
    }
    Ok(streams)
}

pub(crate) fn fmt_u64(mut v: u64, buf: &mut [u8; 20]) -> &[u8] {
    if v == 0 { return b"0"; }
    let mut i = buf.len();
    while v > 0 { i -= 1; buf[i] = b'0' + (v % 10) as u8; v /= 10; }
    &buf[i..]
}

pub(crate) fn push_hex(out: &mut Vec<u8>, bytes: &[u8]) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    for &b in bytes { out.push(HEX[(b >> 4) as usize]); out.push(HEX[(b & 0x0f) as usize]); }
}
