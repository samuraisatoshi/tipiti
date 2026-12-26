// Generalized template codec with 16 global typed streams (UUID, hex, quoted enums, IPv4, uint).
use crate::text_tokens::{
    SENTINEL, STREAM_COUNT, SlotKind, TAG_HEX, TAG_IPV4, TAG_PINT, TAG_QENUM, TAG_UINT, TAG_UUID,
    decode_dod, detect_quoted_enums, encode_dod, fmt_u64, hex_val, pack_streams, parse_hex_token,
    parse_ipv4, parse_quoted_enum, parse_uint, parse_uuid, push_hex, read_leb128, read_u32,
    unpack_streams, write_leb128,
};
use std::collections::HashMap;

const FORMAT_VER: u8 = 1;

pub fn has_structured_tokens(sample: &[u8]) -> bool {
    let s = &sample[..sample.len().min(32768)];
    if s.contains(&SENTINEL) || std::str::from_utf8(s).is_err() { return false; }
    for i in 0..s.len() {
        if parse_uuid(s, i).is_some() || parse_hex_token(s, i).is_some() { return true; }
    }
    detect_quoted_enums(s)
}

enum ColBuf {
    Uuid(Vec<[u8; 16]>),
    Hex(Vec<Vec<u8>>),
    QEnum(Vec<u32>),
    Ipv4([Vec<u8>; 4]),
    Int { vals: Vec<u64>, widths: Vec<u8>, has_pad: bool },
}

enum TokenVal { Uuid([u8; 16]), Hex(Vec<u8>), QEnum(u32), Ipv4([u8; 4]), Uint(u64, u8) }

fn new_col(kind: SlotKind) -> ColBuf {
    match kind {
        SlotKind::Uuid => ColBuf::Uuid(Vec::new()),
        SlotKind::Hex => ColBuf::Hex(Vec::new()),
        SlotKind::QEnum => ColBuf::QEnum(Vec::new()),
        SlotKind::Ipv4 => ColBuf::Ipv4([Vec::new(), Vec::new(), Vec::new(), Vec::new()]),
        SlotKind::Uint | SlotKind::PInt => ColBuf::Int { vals: Vec::new(), widths: Vec::new(), has_pad: false },
    }
}

struct Scanner { use_qenum: bool, qdict_map: HashMap<Vec<u8>, u32>, qdict_list: Vec<Vec<u8>> }

impl Scanner {
    fn intern_qenum(&mut self, tok: &[u8]) -> Option<u32> {
        if let Some(&id) = self.qdict_map.get(tok) { return Some(id); }
        let id = u32::try_from(self.qdict_list.len()).ok()?;
        self.qdict_map.insert(tok.to_vec(), id);
        self.qdict_list.push(tok.to_vec());
        Some(id)
    }

    fn scan_line(&mut self, line: &[u8], tmpl: &mut Vec<u8>, kinds: &mut Vec<SlotKind>, vals: &mut Vec<TokenVal>) -> Option<()> {
        tmpl.clear(); kinds.clear(); vals.clear();
        let mut i = 0;
        while i < line.len() {
            if let Some(u) = parse_uuid(line, i) {
                tmpl.extend_from_slice(&[SENTINEL, TAG_UUID]); kinds.push(SlotKind::Uuid); vals.push(TokenVal::Uuid(u)); i += 36;
            } else if self.use_qenum && line[i] == b'\'' && let Some(next) = parse_quoted_enum(line, i) {
                let id = self.intern_qenum(&line[i..next])?;
                tmpl.extend_from_slice(&[SENTINEL, TAG_QENUM]); kinds.push(SlotKind::QEnum); vals.push(TokenVal::QEnum(id)); i = next;
            } else if let Some(next) = parse_hex_token(line, i) {
                let mut raw_h = Vec::with_capacity((next - i) / 2);
                for j in (i..next).step_by(2) { raw_h.push((hex_val(line[j]) << 4) | hex_val(line[j + 1])); }
                tmpl.extend_from_slice(&[SENTINEL, TAG_HEX]); kinds.push(SlotKind::Hex); vals.push(TokenVal::Hex(raw_h)); i = next;
            } else if let Some((ip, next)) = parse_ipv4(line, i) {
                tmpl.extend_from_slice(&[SENTINEL, TAG_IPV4]); kinds.push(SlotKind::Ipv4); vals.push(TokenVal::Ipv4(ip)); i = next;
            } else if let Some((v, w, next)) = parse_uint(line, i) {
                tmpl.extend_from_slice(&[SENTINEL, TAG_UINT]); kinds.push(SlotKind::Uint); vals.push(TokenVal::Uint(v, w)); i = next;
            } else if line[i].is_ascii_digit() {
                let mut end = i;
                while end < line.len() && line[end].is_ascii_digit() { end += 1; }
                tmpl.extend_from_slice(&line[i..end]); i = end;
            } else { tmpl.push(line[i]); i += 1; }
        }
        Some(())
    }
}

pub fn encode_text_v2(raw: &[u8], zstd_level: i32) -> Option<Vec<u8>> {
    if raw.contains(&SENTINEL) || std::str::from_utf8(raw).is_err() { return None; }
    let has_nl = raw.ends_with(b"\n");
    let lines: Vec<&[u8]> = (if has_nl { &raw[..raw.len() - 1] } else { raw }).split(|&b| b == b'\n').collect();
    if lines.len() < 8 { return None; }

    let mut scanner = Scanner { use_qenum: detect_quoted_enums(raw), qdict_map: HashMap::new(), qdict_list: Vec::new() };
    let mut tmpl_map: HashMap<Vec<u8>, usize> = HashMap::new();
    let mut templates: Vec<Vec<u8>> = Vec::new();
    let mut cols_by_t: Vec<Vec<ColBuf>> = Vec::new();
    let mut row_counts: Vec<u32> = Vec::new();
    let (mut tids, mut tbuf, mut kbuf, mut vbuf) = (Vec::with_capacity(lines.len()), Vec::new(), Vec::new(), Vec::new());

    for line in &lines {
        scanner.scan_line(line, &mut tbuf, &mut kbuf, &mut vbuf)?;
        let tid = match tmpl_map.get(&tbuf) {
            Some(&id) => id,
            None => {
                let id = templates.len();
                tmpl_map.insert(tbuf.clone(), id);
                templates.push(tbuf.clone());
                cols_by_t.push(kbuf.iter().map(|&k| new_col(k)).collect());
                row_counts.push(0u32);
                id
            }
        };
        tids.push(tid as u64);
        row_counts[tid] += 1;
        for (col, val) in cols_by_t[tid].iter_mut().zip(vbuf.drain(..)) {
            match (col, val) {
                (ColBuf::Uuid(vs), TokenVal::Uuid(u)) => vs.push(u),
                (ColBuf::Hex(vs), TokenVal::Hex(h)) => vs.push(h),
                (ColBuf::QEnum(vs), TokenVal::QEnum(id)) => vs.push(id),
                (ColBuf::Ipv4(ps), TokenVal::Ipv4(ip)) => { for p in 0..4 { ps[p].push(ip[p]); } }
                (ColBuf::Int { vals, widths, has_pad }, TokenVal::Uint(v, w)) => {
                    vals.push(v); widths.push(w); if w > 0 { *has_pad = true; }
                }
                _ => return None,
            }
        }
    }

    let mut streams: Vec<Vec<u8>> = (0..STREAM_COUNT).map(|_| Vec::new()).collect();
    streams[0].extend_from_slice(&[FORMAT_VER, u8::from(has_nl)]);
    streams[0].extend_from_slice(&u32::try_from(lines.len()).ok()?.to_le_bytes());
    streams[0].extend_from_slice(&u32::try_from(templates.len()).ok()?.to_le_bytes());
    for (i, t) in templates.iter().enumerate() { if i > 0 { streams[1].push(b'\n'); } streams[1].extend_from_slice(t); }
    for &id in &tids { write_leb128(&mut streams[2], u128::from(id)); }
    for (i, q) in scanner.qdict_list.iter().enumerate() { if i > 0 { streams[7].push(b'\n'); } streams[7].extend_from_slice(q); }

    for (tid, cols) in cols_by_t.iter().enumerate() {
        streams[3].extend_from_slice(&row_counts[tid].to_le_bytes());
        streams[3].extend_from_slice(&u16::try_from(cols.len()).ok()?.to_le_bytes());
        for col in cols {
            match col {
                ColBuf::Uuid(vs) => { streams[3].push(TAG_UUID); for u in vs { streams[4].extend_from_slice(u); } }
                ColBuf::Hex(vs) => {
                    streams[3].push(TAG_HEX);
                    for h in vs { streams[5].push(u8::try_from(h.len()).ok()?); streams[6].extend_from_slice(h); }
                }
                ColBuf::QEnum(vs) => { streams[3].push(TAG_QENUM); for &id in vs { write_leb128(&mut streams[8], u128::from(id)); } }
                ColBuf::Ipv4(ps) => { streams[3].push(TAG_IPV4); for p in 0..4 { streams[9 + p].extend_from_slice(&ps[p]); } }
                ColBuf::Int { vals, widths, has_pad } => {
                    if *has_pad { streams[3].push(TAG_PINT); streams[14].extend_from_slice(widths); encode_dod(vals, &mut streams[15]); }
                    else { streams[3].push(TAG_UINT); encode_dod(vals, &mut streams[13]); }
                }
            }
        }
    }
    let out = pack_streams(&streams, zstd_level)?;
    (out.len() < raw.len()).then_some(out)
}

enum DecCol { Uuid(usize), Hex(usize, Vec<usize>), QEnum(usize), Ipv4(usize), Uint(Vec<u64>), PInt(Vec<u64>, usize) }

fn ensure_room(out: &[u8], add: usize, limit: usize) -> Result<(), String> {
    if out.len().checked_add(add).is_none_or(|n| n > limit) {
        return Err("template v2 decoded output exceeds expected_raw_len".into());
    }
    Ok(())
}

pub fn decode_text_v2(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    let s = unpack_streams(payload, expected_raw_len)?;
    if s[0].len() != 10 || s[0][0] != FORMAT_VER || s[0][1] > 1 { return Err("invalid template v2 metadata".into()); }
    let (has_nl, nrows, ntmpls) = (s[0][1] == 1, read_u32(&s[0], 2) as usize, read_u32(&s[0], 6) as usize);
    if nrows == 0 || ntmpls == 0 || ntmpls > nrows || nrows > expected_raw_len.saturating_add(1) {
        return Err("invalid template v2 counts".into());
    }
    let tmpls: Vec<&[u8]> = s[1].split(|&b| b == b'\n').collect();
    if tmpls.len() != ntmpls { return Err("template count mismatch".into()); }
    let qdict: Vec<&[u8]> = if s[7].is_empty() { Vec::new() } else { s[7].split(|&b| b == b'\n').collect() };

    let (mut tpos, mut tids, mut counts) = (0usize, Vec::with_capacity(nrows), vec![0usize; ntmpls]);
    for _ in 0..nrows {
        let id = usize::try_from(read_leb128(&s[2], &mut tpos)?).map_err(|_| "tid overflow")?;
        if id >= ntmpls { return Err("tid out of range".into()); }
        tids.push(id);
        counts[id] += 1;
    }
    if tpos != s[2].len() { return Err("trailing template ids".into()); }
    let (mut qpos, mut qids) = (0usize, Vec::new());
    while qpos < s[8].len() {
        let id = usize::try_from(read_leb128(&s[8], &mut qpos)?).map_err(|_| "qid overflow")?;
        if id >= qdict.len() { return Err("qenum id out of range".into()); }
        qids.push(id);
    }

    let (mut mpos, mut u_off, mut hl_off, mut hb_off, mut q_off, mut ip_off, mut upos, mut pw_off, mut ppos):
        (usize, usize, usize, usize, usize, usize, usize, usize, usize) = (0, 0, 0, 0, 0, 0, 0, 0, 0);
    let mut cols_by_t: Vec<Vec<DecCol>> = Vec::with_capacity(ntmpls);
    for &expected_nr in &counts {
        if mpos + 6 > s[3].len() { return Err("truncated col meta".into()); }
        let nr = read_u32(&s[3], mpos) as usize;
        if nr != expected_nr { return Err("template row count mismatch".into()); }
        let nc = u16::from_le_bytes([s[3][mpos + 4], s[3][mpos + 5]]) as usize;
        mpos += 6;
        if mpos + nc > s[3].len() { return Err("truncated col tags".into()); }
        let mut cols = Vec::with_capacity(nc);
        for _ in 0..nc {
            let kind = SlotKind::from_tag(s[3][mpos])?;
            mpos += 1;
            cols.push(match kind {
                SlotKind::Uuid => {
                    let st = u_off;
                    u_off = u_off.checked_add(nr.checked_mul(16).ok_or("uuid overflow")?).ok_or("uuid overflow")?;
                    if u_off > s[4].len() { return Err("truncated uuid stream".into()); }
                    DecCol::Uuid(st)
                }
                SlotKind::Hex => {
                    let (st, mut offs) = (hl_off, Vec::with_capacity(nr));
                    for _ in 0..nr {
                        let ln = *s[5].get(hl_off).ok_or("truncated hex len")? as usize;
                        hl_off += 1; offs.push(hb_off);
                        hb_off = hb_off.checked_add(ln).ok_or("hex overflow")?;
                        if hb_off > s[6].len() { return Err("truncated hex stream".into()); }
                    }
                    DecCol::Hex(st, offs)
                }
                SlotKind::QEnum => {
                    let st = q_off; q_off = q_off.checked_add(nr).ok_or("qenum overflow")?;
                    if q_off > qids.len() { return Err("truncated qenum ids".into()); }
                    DecCol::QEnum(st)
                }
                SlotKind::Ipv4 => {
                    let st = ip_off; ip_off = ip_off.checked_add(nr).ok_or("ip overflow")?;
                    if (0..4).any(|p| ip_off > s[9 + p].len()) { return Err("truncated ip stream".into()); }
                    DecCol::Ipv4(st)
                }
                SlotKind::Uint => {
                    if nr > s[13].len() - upos { return Err("truncated int slot stream".into()); }
                    let mut vs = Vec::with_capacity(nr);
                    decode_dod(&s[13], &mut upos, nr, &mut vs)?;
                    DecCol::Uint(vs)
                }
                SlotKind::PInt => {
                    let st = pw_off; pw_off = pw_off.checked_add(nr).ok_or("pad width overflow")?;
                    if pw_off > s[14].len() { return Err("truncated pad widths".into()); }
                    if nr > s[15].len() - ppos { return Err("truncated int slot stream".into()); }
                    let mut vs = Vec::with_capacity(nr);
                    decode_dod(&s[15], &mut ppos, nr, &mut vs)?;
                    DecCol::PInt(vs, st)
                }
            });
        }
        cols_by_t.push(cols);
    }
    if mpos != s[3].len() || upos != s[13].len() || ppos != s[15].len() { return Err("trailing bytes in typed streams".into()); }

    let (mut cursors, mut dbuf) = (vec![0usize; ntmpls], [0u8; 20]);
    let mut out = Vec::with_capacity(expected_raw_len.min(payload.len().saturating_mul(64).max(4096)));
    for (row, &tid) in tids.iter().enumerate() {
        if row > 0 { ensure_room(&out, 1, expected_raw_len)?; out.push(b'\n'); }
        let (r, mut i, mut ci, tmpl) = (cursors[tid], 0usize, 0usize, tmpls[tid]);
        cursors[tid] += 1;
        while i < tmpl.len() {
            if tmpl[i] != SENTINEL { ensure_room(&out, 1, expected_raw_len)?; out.push(tmpl[i]); i += 1; continue; }
            if i + 1 >= tmpl.len() || ci >= cols_by_t[tid].len() { return Err("corrupt template sentinel".into()); }
            match &cols_by_t[tid][ci] {
                DecCol::Uuid(st) => {
                    ensure_room(&out, 36, expected_raw_len)?;
                    let u = &s[4][st + r * 16..st + r * 16 + 16];
                    push_hex(&mut out, &u[0..4]); out.push(b'-');
                    push_hex(&mut out, &u[4..6]); out.push(b'-');
                    push_hex(&mut out, &u[6..8]); out.push(b'-');
                    push_hex(&mut out, &u[8..10]); out.push(b'-');
                    push_hex(&mut out, &u[10..16]);
                }
                DecCol::Hex(st, offs) => {
                    let hlen = s[5][st + r] as usize;
                    ensure_room(&out, hlen.saturating_mul(2), expected_raw_len)?;
                    push_hex(&mut out, &s[6][offs[r]..offs[r] + hlen]);
                }
                DecCol::QEnum(st) => {
                    let qv = qdict[qids[st + r]];
                    ensure_room(&out, qv.len(), expected_raw_len)?;
                    out.extend_from_slice(qv);
                }
                DecCol::Ipv4(st) => {
                    for p in 0..4 {
                        let d = fmt_u64(u64::from(s[9 + p][st + r]), &mut dbuf);
                        ensure_room(&out, d.len() + usize::from(p > 0), expected_raw_len)?;
                        if p > 0 { out.push(b'.'); }
                        out.extend_from_slice(d);
                    }
                }
                DecCol::Uint(vs) => {
                    let d = fmt_u64(vs[r], &mut dbuf);
                    ensure_room(&out, d.len(), expected_raw_len)?;
                    out.extend_from_slice(d);
                }
                DecCol::PInt(vs, st) => {
                    let (w, d) = (s[14][st + r] as usize, fmt_u64(vs[r], &mut dbuf));
                    if w > 19 { return Err("invalid pad width".into()); }
                    let pad = w.saturating_sub(d.len());
                    ensure_room(&out, pad + d.len(), expected_raw_len)?;
                    if pad > 0 { out.resize(out.len() + pad, b'0'); }
                    out.extend_from_slice(d);
                }
            }
            ci += 1; i += 2;
        }
    }
    if has_nl { ensure_room(&out, 1, expected_raw_len)?; out.push(b'\n'); }
    if out.len() != expected_raw_len { return Err(format!("template v2 length mismatch: {} != {expected_raw_len}", out.len())); }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_hex_logs_and_sql_enums_round_trip() {
        let mut logs = String::new();
        for i in 0..200u64 {
            logs.push_str(&format!(
                "2026-12-24T16:{:02}:{:02}.{:03}Z INFO api req={:08x}-1111-4222-8333-{:012x} span={:016x} ip=10.0.1.{} status=200 ms={}\r\n",
                i / 60, i % 60, (i * 7) % 1000, i, i * 31 + 7, i * 97 + 13, (i % 250) + 1, 10 + (i % 90)
            ));
        }
        let raw_logs = logs.into_bytes();
        assert!(has_structured_tokens(&raw_logs));
        let enc = encode_text_v2(&raw_logs, 3).expect("encode uuid logs");
        assert_eq!(decode_text_v2(&enc, raw_logs.len()).unwrap(), raw_logs);

        let mut sql = String::from("CREATE TABLE orders (id INT, uid CHAR(36), region VARCHAR(12), state VARCHAR(12));\n");
        let (regions, states) = (["us-east-1", "sa-east-1", "eu-west-1"], ["paid", "shipped", "pending"]);
        for i in 0..250u64 {
            sql.push_str(&format!(
                "INSERT INTO orders VALUES ({i},'{:08x}-aaaa-4bbb-8ccc-{:012x}','{}','{}',{});\n",
                i + 1, i * 13 + 9, regions[(i % 3) as usize], states[(i % 3) as usize], 100 + i
            ));
        }
        let raw_sql = sql.as_bytes();
        assert!(has_structured_tokens(raw_sql));
        let enc_s = encode_text_v2(raw_sql, 3).expect("encode sql");
        assert!(enc_s.len() < crate::zstd_ffi::compress(raw_sql, 3).unwrap().len());
        assert_eq!(decode_text_v2(&enc_s, raw_sql.len()).unwrap(), raw_sql);
        let no_nl = &raw_sql[..raw_sql.len() - 1];
        assert_eq!(decode_text_v2(&encode_text_v2(no_nl, 3).unwrap(), no_nl.len()).unwrap(), no_nl);
    }

    #[test]
    fn prose_sentinel_and_corrupt_bailout() {
        let prose = b"The quick brown fox jumps over the lazy dog.\n".repeat(20);
        assert!(!has_structured_tokens(&prose));
        let mut bad = prose.clone();
        bad[5] = SENTINEL;
        assert!(encode_text_v2(&bad, 3).is_none());
        assert!(decode_text_v2(&[0, 1, 2], 10).is_err());
    }
}
