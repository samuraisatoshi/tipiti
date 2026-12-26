// Lossless CLP-style columnar template codec for plain-text cloud logs.
use std::collections::HashMap;

const SENTINEL: u8 = 0x01;
const TAG_INT: u8 = b'N';
const TAG_PINT: u8 = b'P';
const TAG_IPV4: u8 = b'I';
const FORMAT_VER: u8 = 1;
const MAX_CANON_UINT: u64 = 9_000_000_000_000_000_000;
const META_LEN: usize = 10;

#[derive(Clone, Copy)]
enum SlotKind { Int, PInt, Ipv4 }
enum TPart<'a> { Lit(&'a [u8]), Slot(SlotKind) }
enum SlotCol { Int { vals: Vec<u64>, widths: Vec<u8>, has_pad: bool }, Ipv4([Vec<u8>; 4]) }

pub fn looks_like_cloud_log(sample: &[u8]) -> bool {
    if sample.starts_with(b"{") || std::str::from_utf8(sample).is_err() { return false; }
    let (mut non_empty, mut matched) = (0usize, 0usize);
    for line in sample.split(|&b| b == b'\n').map(|l| l.strip_suffix(b"\r").unwrap_or(l)) {
        if line.is_empty() { continue; }
        non_empty += 1;
        if line_looks_like_log(line) { matched += 1; }
        if non_empty >= 64 { break; }
    }
    non_empty >= 4 && matched * 2 >= non_empty
}

fn line_looks_like_log(line: &[u8]) -> bool {
    let has_delim = line.iter().any(|&b| matches!(b, b':' | b'-' | b'/' | b'['));
    let (mut has_ip, mut ints, mut i) = (false, 0usize, 0usize);
    while i < line.len() {
        if let Some((_, next)) = parse_ipv4(line, i) { has_ip = true; i = next; }
        else if let Some((_, w, next)) = parse_uint(line, i) { if w == 0 { ints += 1; } i = next; }
        else if line[i].is_ascii_digit() { i = skip_digits(line, i); }
        else { i += 1; }
    }
    has_ip || (has_delim && ints >= 2)
}

fn skip_digits(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i].is_ascii_digit() { i += 1; }
    i
}

// Match canonical IPv4 bounded by non-alphanumeric, non-dot bytes.
fn parse_ipv4(b: &[u8], start: usize) -> Option<([u8; 4], usize)> {
    if start > 0 && (b[start - 1].is_ascii_alphanumeric() || b[start - 1] == b'.') {
        return None;
    }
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
    if b.get(pos).is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'.') {
        return None;
    }
    Some((octs, pos))
}

// Match unsigned decimal run without sign; return width > 0 if zero-padded.
fn parse_uint(b: &[u8], start: usize) -> Option<(u64, u8, usize)> {
    if !b[start].is_ascii_digit() || (start > 0 && b[start - 1].is_ascii_digit()) {
        return None;
    }
    let end = skip_digits(b, start);
    let len = end - start;
    if len > 19 { return None; }
    let mut val = 0u64;
    for &c in &b[start..end] {
        val = val.checked_mul(10)?.checked_add(u64::from(c - b'0'))?;
        if val > MAX_CANON_UINT { return None; }
    }
    Some((val, if len > 1 && b[start] == b'0' { len as u8 } else { 0 }, end))
}

fn scan_line(line: &[u8], tmpl: &mut Vec<u8>, kinds: &mut Vec<SlotKind>, ints: &mut Vec<(u64, u8)>, ips: &mut Vec<[u8; 4]>) {
    tmpl.clear(); kinds.clear(); ints.clear(); ips.clear();
    let mut i = 0;
    while i < line.len() {
        if let Some((ip, next)) = parse_ipv4(line, i) { tmpl.extend_from_slice(&[SENTINEL, TAG_IPV4]); kinds.push(SlotKind::Ipv4); ips.push(ip); i = next; }
        else if let Some((num, w, next)) = parse_uint(line, i) { tmpl.extend_from_slice(&[SENTINEL, TAG_INT]); kinds.push(SlotKind::Int); ints.push((num, w)); i = next; }
        else if line[i].is_ascii_digit() { let end = skip_digits(line, i); tmpl.extend_from_slice(&line[i..end]); i = end; }
        else { tmpl.push(line[i]); i += 1; }
    }
}

pub fn encode_logs(raw: &[u8], zstd_level: i32) -> Option<Vec<u8>> {
    if raw.contains(&SENTINEL) || std::str::from_utf8(raw).is_err() {
        return None;
    }
    let has_nl = raw.ends_with(b"\n");
    let body = if has_nl { &raw[..raw.len() - 1] } else { raw };
    let lines: Vec<&[u8]> = body.split(|&b| b == b'\n').collect();
    if lines.len() < 8 { return None; }

    let mut tmpl_map: HashMap<Vec<u8>, usize> = HashMap::new();
    let (mut templates, mut slot_cols): (Vec<Vec<u8>>, Vec<Vec<SlotCol>>) = (Vec::new(), Vec::new());
    let mut tmpl_ids: Vec<u64> = Vec::with_capacity(lines.len());
    let (mut tbuf, mut kbuf, mut ibuf, mut pbuf) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let max_templates = lines.len() / 2;

    for line in &lines {
        scan_line(line, &mut tbuf, &mut kbuf, &mut ibuf, &mut pbuf);
        let tid = match tmpl_map.get(&tbuf) {
            Some(&id) => id,
            None => {
                let id = templates.len();
                if id + 1 > max_templates { return None; }
                tmpl_map.insert(tbuf.clone(), id);
                templates.push(tbuf.clone());
                slot_cols.push(kbuf.iter().map(|&k| match k {
                    SlotKind::Ipv4 => SlotCol::Ipv4([Vec::new(), Vec::new(), Vec::new(), Vec::new()]),
                    _ => SlotCol::Int { vals: Vec::new(), widths: Vec::new(), has_pad: false },
                }).collect());
                id
            }
        };
        tmpl_ids.push(tid as u64);
        let (mut ni, mut ii) = (0usize, 0usize);
        for col in &mut slot_cols[tid] {
            match col {
                SlotCol::Int { vals, widths, has_pad } => {
                    let (v, w) = ibuf[ni]; ni += 1;
                    vals.push(v); widths.push(w);
                    if w > 0 { *has_pad = true; }
                }
                SlotCol::Ipv4(planes) => {
                    let ip = pbuf[ii]; ii += 1;
                    for p in 0..4 { planes[p].push(ip[p]); }
                }
            }
        }
    }

    // Tag only integer columns containing zero-padded tokens as \x01P.
    for (tid, tmpl) in templates.iter_mut().enumerate() {
        let (mut i, mut si) = (0usize, 0usize);
        while i + 1 < tmpl.len() {
            if tmpl[i] == SENTINEL {
                if let SlotCol::Int { has_pad: true, .. } = slot_cols[tid][si] { tmpl[i + 1] = TAG_PINT; }
                si += 1; i += 2;
            } else { i += 1; }
        }
    }
    let env = pack_streams(has_nl, lines.len(), &templates, &tmpl_ids, &slot_cols, zstd_level)?;
    (env.len() < raw.len()).then_some(env)
}

fn pack_streams(
    has_nl: bool, nrows: usize, templates: &[Vec<u8>],
    tmpl_ids: &[u64], slot_cols: &[Vec<SlotCol>], zstd_level: i32,
) -> Option<Vec<u8>> {
    let mut meta = vec![FORMAT_VER, u8::from(has_nl)];
    meta.extend_from_slice(&u32::try_from(nrows).ok()?.to_le_bytes());
    meta.extend_from_slice(&u32::try_from(templates.len()).ok()?.to_le_bytes());
    let mut tmpl_stream = Vec::new();
    for (i, t) in templates.iter().enumerate() { if i > 0 { tmpl_stream.push(b'\n'); } tmpl_stream.extend_from_slice(t); }
    let mut id_stream = Vec::with_capacity(tmpl_ids.len());
    for &id in tmpl_ids { write_leb128(&mut id_stream, u128::from(id)); }
    let mut streams = vec![meta, tmpl_stream, id_stream];
    for cols in slot_cols {
        for col in cols {
            match col {
                SlotCol::Int { vals, widths, has_pad } => { streams.push(encode_dod(vals)); if *has_pad { streams.push(widths.clone()); } }
                SlotCol::Ipv4(planes) => streams.extend(planes.iter().cloned()),
            }
        }
    }
    let sc = u32::try_from(streams.len()).ok()?;
    let (mut flags, mut rlens, mut clens, mut payloads) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for s in &streams {
        let rl = u32::try_from(s.len()).ok()?;
        let (f, d) = match crate::zstd_ffi::compress(s, zstd_level) { Ok(c) if c.len() < s.len() => (1u8, c), _ => (0u8, s.clone()) };
        clens.push(u32::try_from(d.len()).ok()?);
        flags.push(f); rlens.push(rl); payloads.push(d);
    }
    let mut out = Vec::new();
    out.extend_from_slice(&sc.to_le_bytes());
    out.extend_from_slice(&flags);
    for l in rlens.into_iter().chain(clens) { out.extend_from_slice(&l.to_le_bytes()); }
    for p in payloads { out.extend_from_slice(&p); }
    Some(out)
}

fn encode_dod(vals: &[u64]) -> Vec<u8> {
    let (mut buf, mut prev, mut prev_d) = (Vec::with_capacity(vals.len()), 0i128, 0i128);
    for &v in vals {
        let cur = i128::from(v);
        let d = cur - prev;
        let dd = d - prev_d;
        write_leb128(&mut buf, ((dd << 1) ^ (dd >> 127)) as u128);
        prev = cur; prev_d = d;
    }
    buf
}

fn decode_dod(data: &[u8], count: usize) -> Result<Vec<u64>, String> {
    if count > data.len() { return Err("truncated int slot stream".into()); }
    let (mut vals, mut pos, mut prev, mut prev_d) = (Vec::with_capacity(count), 0, 0i128, 0i128);
    for _ in 0..count {
        let z = read_leb128(data, &mut pos)?;
        let dd = ((z >> 1) as i128) ^ (-((z & 1) as i128));
        let d = prev_d.checked_add(dd).ok_or("delta overflow")?;
        let cur = prev.checked_add(d).ok_or("value overflow")?;
        vals.push(u64::try_from(cur).map_err(|_| "slot value out of u64 range")?);
        prev = cur; prev_d = d;
    }
    if pos != data.len() { return Err("trailing bytes in int slot stream".into()); }
    Ok(vals)
}

fn write_leb128(out: &mut Vec<u8>, mut v: u128) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        out.push(if v != 0 { b | 0x80 } else { b });
        if v == 0 { break; }
    }
}

fn read_leb128(data: &[u8], pos: &mut usize) -> Result<u128, String> {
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

fn read_u32(data: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([data[off], data[off + 1], data[off + 2], data[off + 3]])
}

fn unpack_streams(payload: &[u8], expected_raw_len: usize) -> Result<Vec<Vec<u8>>, String> {
    if expected_raw_len > crate::zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES {
        return Err("log expected_raw_len exceeds limit".into());
    }
    if payload.len() < 4 { return Err("truncated stream count".into()); }
    let sc = read_u32(payload, 0) as usize;
    if sc < 3 { return Err("invalid stream count".into()); }
    let f_end = 4usize.checked_add(sc).ok_or("table overflow")?;
    let r_end = sc.checked_mul(4).and_then(|n| f_end.checked_add(n)).ok_or("table overflow")?;
    let c_end = sc.checked_mul(4).and_then(|n| r_end.checked_add(n)).ok_or("table overflow")?;
    if payload.len() < c_end { return Err("truncated stream table".into()); }
    let budget = expected_raw_len.saturating_mul(4).saturating_add(256 * 1024).min(crate::zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES);
    let (flags, mut off, mut total_raw, mut meta) = (&payload[4..f_end], c_end, 0usize, Vec::with_capacity(sc));
    for (i, &flag) in flags.iter().enumerate() {
        if flag > 1 { return Err("invalid stream flag".into()); }
        let (rl, cl) = (read_u32(payload, f_end + i * 4) as usize, read_u32(payload, r_end + i * 4) as usize);
        total_raw = total_raw.checked_add(rl).ok_or("log total_raw overflow")?;
        if total_raw > budget { return Err("log cumulative stream size exceeds budget".into()); }
        let end = off.checked_add(cl).ok_or("stream offset overflow")?;
        if end > payload.len() { return Err("truncated stream payload".into()); }
        meta.push((flag, rl, off, end));
        off = end;
    }
    if off != payload.len() { return Err("trailing bytes in envelope".into()); }
    let mut streams = Vec::with_capacity(sc);
    for (flag, rl, st_off, end) in meta {
        let chunk = &payload[st_off..end];
        streams.push(match flag {
            0 if chunk.len() == rl => chunk.to_vec(),
            0 => return Err("raw stream length mismatch".into()),
            _ => crate::zstd_ffi::decompress(chunk, rl)?,
        });
    }
    Ok(streams)
}

fn push_checked(out: &mut Vec<u8>, src: &[u8], limit: usize) -> Result<(), String> {
    if out.len().checked_add(src.len()).is_none_or(|n| n > limit) {
        return Err("log decoded output exceeds expected_raw_len".into());
    }
    out.extend_from_slice(src);
    Ok(())
}

fn parse_template(tmpl: &[u8]) -> Result<(Vec<TPart<'_>>, Vec<SlotKind>), String> {
    let (mut parts, mut kinds, mut i, mut start) = (Vec::new(), Vec::new(), 0usize, 0usize);
    while i < tmpl.len() {
        if tmpl[i] != SENTINEL { i += 1; continue; }
        if i > start { parts.push(TPart::Lit(&tmpl[start..i])); }
        let kind = match *tmpl.get(i + 1).ok_or("truncated sentinel")? {
            TAG_INT => SlotKind::Int, TAG_PINT => SlotKind::PInt, TAG_IPV4 => SlotKind::Ipv4,
            _ => return Err("unknown sentinel tag".into()),
        };
        parts.push(TPart::Slot(kind)); kinds.push(kind);
        i += 2; start = i;
    }
    if start < tmpl.len() { parts.push(TPart::Lit(&tmpl[start..])); }
    Ok((parts, kinds))
}

pub fn decode_logs(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    let streams = unpack_streams(payload, expected_raw_len)?;
    let meta = &streams[0];
    if meta.len() != META_LEN || meta[0] != FORMAT_VER || meta[1] > 1 { return Err("invalid log metadata".into()); }
    let (has_nl, nrows, ntmpls) = (meta[1] == 1, read_u32(meta, 2) as usize, read_u32(meta, 6) as usize);
    if nrows == 0 || ntmpls == 0 || ntmpls > nrows || nrows > expected_raw_len.saturating_add(1) {
        return Err("invalid row or template count".into());
    }
    let raw_tmpls: Vec<&[u8]> = streams[1].split(|&b| b == b'\n').collect();
    if raw_tmpls.len() != ntmpls { return Err("template count mismatch".into()); }
    let (mut parsed, mut exp_streams) = (Vec::with_capacity(ntmpls), 3usize);
    for t in &raw_tmpls {
        let (parts, kinds) = parse_template(t)?;
        for k in &kinds {
            exp_streams = exp_streams.checked_add(match k { SlotKind::Int => 1, SlotKind::PInt => 2, SlotKind::Ipv4 => 4 }).ok_or("stream count overflow")?;
        }
        parsed.push((parts, kinds));
    }
    if streams.len() != exp_streams { return Err("slot stream count mismatch".into()); }
    let (mut pos, mut tids, mut counts) = (0usize, Vec::with_capacity(nrows), vec![0usize; ntmpls]);
    for _ in 0..nrows {
        let id = usize::try_from(read_leb128(&streams[2], &mut pos)?).map_err(|_| "id overflow")?;
        if id >= ntmpls { return Err("template id out of range".into()); }
        tids.push(id); counts[id] += 1;
    }
    if pos != streams[2].len() { return Err("trailing bytes in template ids".into()); }
    let (mut si, mut cols_by_t) = (3usize, Vec::with_capacity(ntmpls));
    for (tid, (_, kinds)) in parsed.iter().enumerate() {
        let (cnt, mut cols) = (counts[tid], Vec::with_capacity(kinds.len()));
        for &k in kinds {
            cols.push(match k {
                SlotKind::Int => { si += 1; SlotCol::Int { vals: decode_dod(&streams[si - 1], cnt)?, widths: Vec::new(), has_pad: false } }
                SlotKind::PInt => {
                    let widths = streams[si + 1].clone();
                    if widths.len() != cnt { return Err("width plane length mismatch".into()); }
                    si += 2; SlotCol::Int { vals: decode_dod(&streams[si - 2], cnt)?, widths, has_pad: true }
                }
                SlotKind::Ipv4 => {
                    if (0..4).any(|p| streams[si + p].len() != cnt) { return Err("ipv4 plane length mismatch".into()); }
                    si += 4; SlotCol::Ipv4([streams[si - 4].clone(), streams[si - 3].clone(), streams[si - 2].clone(), streams[si - 1].clone()])
                }
            });
        }
        cols_by_t.push(cols);
    }
    let (mut cursors, mut buf) = (vec![0usize; ntmpls], [0u8; 20]);
    let mut out = Vec::with_capacity(expected_raw_len.min(payload.len().saturating_mul(64).max(4096)));
    for (row, &tid) in tids.iter().enumerate() {
        if row > 0 { push_checked(&mut out, b"\n", expected_raw_len)?; }
        let (r, mut ci) = (cursors[tid], 0usize);
        cursors[tid] += 1;
        for part in &parsed[tid].0 {
            if let TPart::Lit(lit) = part { push_checked(&mut out, lit, expected_raw_len)?; continue; }
            match (part, &cols_by_t[tid][ci]) {
                (TPart::Slot(SlotKind::Int | SlotKind::PInt), SlotCol::Int { vals, widths, has_pad }) => {
                    let d = fmt_u64(vals[r], &mut buf);
                    if *has_pad && widths[r] > 0 {
                        let w = usize::from(widths[r]);
                        if !(2..=19).contains(&w) || d.len() >= w { return Err("invalid pad width".into()); }
                        let pad = w - d.len();
                        if out.len().checked_add(pad).is_none_or(|n| n > expected_raw_len) {
                            return Err("log decoded output exceeds expected_raw_len".into());
                        }
                        out.resize(out.len() + pad, b'0');
                    }
                    push_checked(&mut out, d, expected_raw_len)?;
                }
                (TPart::Slot(SlotKind::Ipv4), SlotCol::Ipv4(p)) => {
                    for (oct, plane) in p.iter().enumerate() {
                        if oct > 0 { push_checked(&mut out, b".", expected_raw_len)?; }
                        push_checked(&mut out, fmt_u64(u64::from(plane[r]), &mut buf), expected_raw_len)?;
                    }
                }
                _ => return Err("slot kind mismatch".into()),
            }
            ci += 1;
        }
    }
    if has_nl { push_checked(&mut out, b"\n", expected_raw_len)?; }
    if out.len() != expected_raw_len { return Err(format!("decoded length mismatch: got {}, expected {expected_raw_len}", out.len())); }
    Ok(out)
}

fn fmt_u64(mut v: u64, buf: &mut [u8; 20]) -> &[u8] {
    if v == 0 { return b"0"; }
    let mut i = buf.len();
    while v > 0 { i -= 1; buf[i] = b'0' + (v % 10) as u8; v /= 10; }
    &buf[i..]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn make_mixed_sample() -> Vec<u8> {
        let mut s = String::new();
        for i in 0..16 {
            s.push_str(&format!("10.0.0.{} - - [24/Dec/2026:12:40:{} +0000] \"GET /api/v1/item?id=007 HTTP/1.1\" 200 {} rt={}us\r\n", i + 1, 10 + i, 256 + i * 17, 100 + i * 3));
            s.push_str(&format!("Dec 24 12:40:{} ip-10-0-2-91 tarld[{}]: ver=1.2.3.4.5 big=12345678901234567890 offset={} peer=10.0.3.{}\n", 10 + i, 4100 + i, i * 4096, 100 + i));
            s.push_str(&format!("2026-12-24T12:40:{:02}.{:03}Z INFO gw pid={} req={} src=10.1.0.{} latency_us={} bytes={}\r\n", i % 60, i * 7, 1200 + i, 50000 + i, 20 + i, 50 + i * 2, 1024 + i * 9));
            if i % 4 == 0 { s.push_str("HEARTBEAT\n"); }
        }
        s.into_bytes()
    }

    #[test]
    fn mixed_logs_and_edge_tokens_round_trip() {
        let raw = make_mixed_sample();
        assert!(looks_like_cloud_log(&raw));
        let enc = encode_logs(&raw, 3).expect("should compress");
        assert!(enc.len() < raw.len());
        let dec = decode_logs(&enc, raw.len()).expect("should decode");
        assert_eq!(dec, raw);
        let text = String::from_utf8(dec).unwrap();
        assert!(text.contains("\r\n") && text.contains("ip-10-0-2-91") && text.contains("id=007"));
        assert!(text.contains("ver=1.2.3.4.5") && text.contains("big=12345678901234567890"));
        let raw_no_nl = &raw[..raw.len() - 2];
        let enc2 = encode_logs(raw_no_nl, 3).expect("should compress");
        assert_eq!(decode_logs(&enc2, raw_no_nl.len()).unwrap(), raw_no_nl);
    }

    #[test]
    fn bailouts_on_prose_json_and_sentinel() {
        let mut prose = Vec::new();
        for i in 0..20 {
            prose.extend_from_slice(format!("Chapter line number phrase {} unique words alpha.\n", (b'a' + i) as char).as_bytes());
        }
        assert!(!looks_like_cloud_log(&prose) && encode_logs(&prose, 3).is_none());
        assert!(!looks_like_cloud_log(&b"{\"ts\":1,\"msg\":\"ok\"}\n".repeat(20)));
        let mut with_sentinel = make_mixed_sample();
        with_sentinel[10] = SENTINEL;
        assert!(encode_logs(&with_sentinel, 3).is_none());
        assert!(encode_logs(&[0xff, 0xfe, 0x0a, 0x0a], 3).is_none());
        assert!(decode_logs(&[0, 1, 2], 10).is_err());
    }

    #[test]
    fn real_cloud_logs_corpus_under_80kb() {
        let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lab/corpus/cloud_logs.log"));
        if !path.exists() { return; }
        let raw = std::fs::read(path).expect("read cloud_logs.log");
        assert!(looks_like_cloud_log(&raw));
        let enc = encode_logs(&raw, 3).expect("encode cloud_logs.log");
        let dec = decode_logs(&enc, raw.len()).expect("decode cloud_logs.log");
        let sha_ok = crate::xxh64(&dec, 0) == crate::xxh64(&raw, 0) && dec == raw;
        let ratio_pct = (enc.len() as f64 * 100.0) / (raw.len() as f64);
        println!("cloud_logs.log: raw_len={} enc_len={} ratio_pct={:.3}% sha_ok={}", raw.len(), enc.len(), ratio_pct, sha_ok);
        assert!(sha_ok && enc.len() <= 80 * 1024);
    }
}
