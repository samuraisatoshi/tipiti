// Zero-DOM byte-exact NDJSON codec (TJ2\x01): row templates, dedup hex, and line clustering.
use crate::ndjson_tokens::{
    FLAG_HAS_PERM, FLAG_TRAILING_NL, HexBytes, MAX_DEPTH, MAX_HEX_DICT, MAX_PATS, MAX_ROW_SLOTS, OP_EQ,
    OP_FALSE, OP_HEX, OP_LIT_STR, OP_NULL, OP_NUM, OP_TPL, OP_TPL_HEX, OP_TRUE, OP_TS,
    TJ2_MAGIC, auto_cluster_lines, find_embedded_hex, find_subslice, get_varint, is_delim,
    is_num_byte, is_utc_ts20, parse_lower_hex_exact, push_checked, push_lower_hex, put_varint,
    read_u32_le, scan_str_end, take_nul_slice, zigzag_dec, zigzag_enc,
};
use crate::zstd_ffi;
use std::collections::HashMap;

type PatKey<'a> = (u8, &'a [u8], &'a [u8], &'a [u8]);

struct EncState<'a> {
    streams: Vec<Vec<u8>>,
    hex_map: HashMap<HexBytes, u64>,
    hex_count: u64,
    pat_map: HashMap<PatKey<'a>, u64>,
    pat_count: u64,
    row_strs: Vec<&'a [u8]>,
    row_str_lens: u128,
    row_nums: Vec<&'a [u8]>,
    stack: Vec<u8>,
}

impl<'a> EncState<'a> {
    fn new(raw_len: usize) -> Self {
        let mut streams: Vec<Vec<u8>> = (0..10).map(|_| Vec::new()).collect();
        streams[0].reserve(raw_len / 2);
        streams[1].reserve(raw_len / 4);
        Self {
            streams, hex_map: HashMap::new(), hex_count: 0,
            pat_map: HashMap::new(), pat_count: 0,
            row_strs: Vec::with_capacity(MAX_ROW_SLOTS), row_str_lens: 0,
            row_nums: Vec::with_capacity(MAX_ROW_SLOTS),
            stack: Vec::with_capacity(MAX_DEPTH),
        }
    }

    fn intern_hex(&mut self, hex: HexBytes) -> Option<u64> {
        if let Some(&id) = self.hex_map.get(&hex) { return Some(id); }
        if self.hex_count as usize >= MAX_HEX_DICT { return None; }
        let id = self.hex_count;
        self.hex_count += 1;
        let len = hex.1 as usize;
        self.streams[4].push(hex.1);
        self.streams[4].extend_from_slice(&hex.0[..len]);
        self.hex_map.insert(hex, id);
        Some(id)
    }

    fn intern_pat(&mut self, tag: u8, pfx: &'a [u8], mid: &'a [u8], suf: &'a [u8]) -> Option<u64> {
        let key = (tag, pfx, mid, suf);
        if let Some(&id) = self.pat_map.get(&key) { return Some(id); }
        if self.pat_count as usize >= MAX_PATS { return None; }
        let id = self.pat_count;
        self.pat_count += 1;
        self.streams[7].push(tag);
        put_varint(&mut self.streams[7], pfx.len() as u64);
        self.streams[7].extend_from_slice(pfx);
        if (tag & 1) != 0 {
            put_varint(&mut self.streams[7], mid.len() as u64);
            self.streams[7].extend_from_slice(mid);
        }
        put_varint(&mut self.streams[7], suf.len() as u64);
        self.streams[7].extend_from_slice(suf);
        self.pat_map.insert(key, id);
        Some(id)
    }

    fn try_tpl(&mut self, inner: &'a [u8]) -> Option<bool> {
        // Match structured URIs/ARNs containing ':' without spaces; keep "a/b" IDs in row_strs.
        let ilen = inner.len();
        if !(12..=240).contains(&ilen) { return Some(false); }
        let mut has_colon = false;
        for &b in inner {
            if b == b' ' { return Some(false); }
            has_colon |= b == b':';
        }
        if !has_colon { return Some(false); }
        let (mut best_len, mut best): (usize, Option<(u8, usize, usize, usize)>) = (0, None);
        for (idx, &cand) in self.row_strs.iter().enumerate() {
            let cl = cand.len();
            if cl <= best_len || cl > ilen { continue; }
            if let Some(pos) = find_subslice(inner, cand) {
                best_len = cl;
                best = Some((0u8, idx, pos, pos + cl));
            }
        }
        for (idx, &cand) in self.row_nums.iter().enumerate() {
            let cl = cand.len();
            if cl <= best_len || cl > ilen { continue; }
            if let Some(pos) = find_subslice(inner, cand) {
                best_len = cl;
                best = Some((2u8, idx, pos, pos + cl));
            }
        }
        let Some((is_num, arg_idx, a_st, a_ed)) = best else { return Some(false); };
        if let Some((h_st, h_ed, h_raw)) = find_embedded_hex(inner, a_ed) {
            let Some(pid) = self.intern_pat(1 | is_num, inner.get(..a_st)?, inner.get(a_ed..h_st)?, inner.get(h_ed..)?) else {
                return Some(false);
            };
            let Some(hid) = self.intern_hex(h_raw) else { return Some(false); };
            self.streams[0].push(OP_TPL_HEX);
            put_varint(&mut self.streams[8], pid);
            put_varint(&mut self.streams[9], arg_idx as u64);
            put_varint(&mut self.streams[5], hid);
            return Some(true);
        }
        let Some(pid) = self.intern_pat(is_num, inner.get(..a_st)?, b"", inner.get(a_ed..)?) else {
            return Some(false);
        };
        self.streams[0].push(OP_TPL);
        put_varint(&mut self.streams[8], pid);
        put_varint(&mut self.streams[9], arg_idx as u64);
        Some(true)
    }

    fn encode_line(&mut self, line: &'a [u8]) -> Option<()> {
        self.row_strs.clear(); self.row_str_lens = 0; self.row_nums.clear(); self.stack.clear();
        let mut i = 0usize;
        while let Some(&b) = line.get(i) {
            match b {
                b'"' => {
                    let end = scan_str_end(line, i)?;
                    let mut k = end;
                    while matches!(line.get(k), Some(b' ' | b'\t')) { k += 1; }
                    if self.stack.last() == Some(&b'{') && line.get(k) == Some(&b':') {
                        self.streams[0].extend_from_slice(line.get(i..end)?);
                    } else {
                        let inner = line.get(i + 1..end - 1)?;
                        let ilen = inner.len();
                        if (4..=96).contains(&ilen)
                            && (self.row_str_lens & (1u128 << ilen)) != 0
                            && let Some(idx) = self.row_strs.iter().position(|&r| r == inner)
                        {
                            self.streams[0].push(OP_EQ);
                            put_varint(&mut self.streams[6], idx as u64);
                        } else if let Some(h_raw) = parse_lower_hex_exact(inner) && let Some(hid) = self.intern_hex(h_raw) {
                            self.streams[0].push(OP_HEX);
                            put_varint(&mut self.streams[5], hid);
                            if self.row_strs.len() < MAX_ROW_SLOTS {
                                self.row_strs.push(inner);
                                self.row_str_lens |= 1u128 << ilen;
                            }
                        } else if is_utc_ts20(inner) {
                            self.streams[0].push(OP_TS);
                            self.streams[3].extend_from_slice(inner);
                        } else if !self.try_tpl(inner)? {
                            self.streams[0].push(OP_LIT_STR);
                            self.streams[1].extend_from_slice(inner);
                            self.streams[1].push(0);
                            if self.row_strs.len() < MAX_ROW_SLOTS && (3..=96).contains(&ilen) {
                                self.row_strs.push(inner);
                                self.row_str_lens |= 1u128 << ilen;
                            }
                        }
                    }
                    i = end;
                }
                b'-' | b'0'..=b'9' => {
                    let mut j = i + 1;
                    while line.get(j).is_some_and(|&c| is_num_byte(c)) { j += 1; }
                    let tok = line.get(i..j)?;
                    self.streams[0].push(OP_NUM);
                    self.streams[2].extend_from_slice(tok);
                    self.streams[2].push(0);
                    if self.row_nums.len() < MAX_ROW_SLOTS && (3..=32).contains(&tok.len()) {
                        self.row_nums.push(tok);
                    }
                    i = j;
                }
                b't' if line.get(i..i + 4) == Some(b"true") && is_delim(line.get(i + 4)) => {
                    self.streams[0].push(OP_TRUE); i += 4;
                }
                b'f' if line.get(i..i + 5) == Some(b"false") && is_delim(line.get(i + 5)) => {
                    self.streams[0].push(OP_FALSE); i += 5;
                }
                b'n' if line.get(i..i + 4) == Some(b"null") && is_delim(line.get(i + 4)) => {
                    self.streams[0].push(OP_NULL); i += 4;
                }
                b'{' | b'[' => {
                    if self.stack.len() >= MAX_DEPTH { return None; }
                    self.stack.push(b); self.streams[0].push(b); i += 1;
                }
                b'}' | b']' => {
                    let want = if b == b'}' { b'{' } else { b'[' };
                    if self.stack.pop() != Some(want) { return None; }
                    self.streams[0].push(b); i += 1;
                }
                b',' | b':' | b' ' | b'\t' | b'\r' => { self.streams[0].push(b); i += 1; }
                _ => return None,
            }
        }
        self.stack.is_empty().then_some(())
    }
}

/// Encodes nested/heterogeneous NDJSON losslessly into a TJ2\x01 multi-plane envelope.
pub fn encode_ndjson_v2(raw: &[u8], zstd_level: i32) -> Option<Vec<u8>> {
    if raw.len() < 128 || raw.len() > zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES { return None; }
    if raw.iter().any(|&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r')) { return None; }
    let has_nl = raw.ends_with(b"\n");
    let body = if has_nl { raw.get(..raw.len() - 1)? } else { raw };
    let lines: Vec<&[u8]> = body.split(|&b| b == b'\n').collect();
    if lines.len() < 8 { return None; }
    let order = auto_cluster_lines(&lines);
    let mut st = EncState::new(raw.len());
    for idx in 0..lines.len() {
        if idx > 0 { st.streams[0].push(b'\n'); }
        let li = order.as_ref().and_then(|o| o.get(idx).copied()).unwrap_or(idx);
        st.encode_line(lines.get(li)?)?;
    }
    let mut hex_hdr = Vec::new();
    put_varint(&mut hex_hdr, st.hex_count);
    hex_hdr.extend_from_slice(&st.streams[4]);
    st.streams[4] = hex_hdr;
    let mut pat_hdr = Vec::new();
    put_varint(&mut pat_hdr, st.pat_count);
    pat_hdr.extend_from_slice(&st.streams[7]);
    st.streams[7] = pat_hdr;

    let mut flags = u8::from(has_nl);
    if let Some(ord) = order {
        flags |= FLAG_HAS_PERM;
        let mut pbuf = Vec::with_capacity(ord.len() * 2);
        let mut prev = 0i64;
        for o in ord {
            let cur = o as i64;
            put_varint(&mut pbuf, zigzag_enc(cur.wrapping_sub(prev)));
            prev = cur;
        }
        st.streams.push(pbuf);
    }
    let sc = u8::try_from(st.streams.len()).ok()?;
    let nlines = u32::try_from(lines.len()).ok()?;
    let mut out = Vec::with_capacity(10 + st.streams.len() * 9 + raw.len() / 8);
    out.extend_from_slice(TJ2_MAGIC);
    out.push(flags);
    out.extend_from_slice(&nlines.to_le_bytes());
    out.push(sc);
    let mut blobs = Vec::with_capacity(st.streams.len());
    for s in &st.streams {
        let rl = u32::try_from(s.len()).ok()?;
        let (flag, chosen) = match zstd_ffi::compress(s, zstd_level) {
            Ok(z) if z.len() < s.len() => (1u8, z),
            _ => (0u8, s.clone()),
        };
        let cl = u32::try_from(chosen.len()).ok()?;
        out.push(flag);
        out.extend_from_slice(&rl.to_le_bytes());
        out.extend_from_slice(&cl.to_le_bytes());
        blobs.push(chosen);
    }
    for b in blobs { out.extend_from_slice(&b); }
    (out.len() < raw.len()).then_some(out)
}

struct PatRef<'a> { tag: u8, pfx: &'a [u8], mid: &'a [u8], suf: &'a [u8] }

fn parse_hdict(buf: &[u8]) -> Result<Vec<&[u8]>, String> {
    let mut hp = 0usize;
    let hcnt = usize::try_from(get_varint(buf, &mut hp)?).map_err(|_| "hex count overflow")?;
    if hcnt > MAX_HEX_DICT { return Err("TJ2 hex dict exceeds limit".into()); }
    let mut hdict = Vec::with_capacity(hcnt.min(4096));
    for _ in 0..hcnt {
        let lb = *buf.get(hp).ok_or("truncated TJ2 hex len")? as usize;
        hp += 1;
        if !matches!(lb, 16 | 20 | 32) { return Err("invalid TJ2 hex entry length".into()); }
        let hend = hp.checked_add(lb).ok_or("TJ2 hex overflow")?;
        hdict.push(buf.get(hp..hend).ok_or("truncated TJ2 hex entry")?);
        hp = hend;
    }
    if hp != buf.len() { return Err("trailing bytes in TJ2 hex dict".into()); }
    Ok(hdict)
}

fn parse_pats(buf: &[u8]) -> Result<Vec<PatRef<'_>>, String> {
    let mut pp = 0usize;
    let pcnt = usize::try_from(get_varint(buf, &mut pp)?).map_err(|_| "pat count overflow")?;
    if pcnt > MAX_PATS { return Err("TJ2 pattern table exceeds limit".into()); }
    let mut pats = Vec::with_capacity(pcnt.min(1024));
    for _ in 0..pcnt {
        let tag = *buf.get(pp).ok_or("truncated TJ2 pat tag")?;
        pp += 1;
        if tag > 3 { return Err("invalid TJ2 pat tag".into()); }
        let pl = usize::try_from(get_varint(buf, &mut pp)?).map_err(|_| "pfx overflow")?;
        let pe = pp.checked_add(pl).ok_or("pfx end overflow")?;
        let pfx = buf.get(pp..pe).ok_or("truncated TJ2 pfx")?; pp = pe;
        let mid = if (tag & 1) != 0 {
            let ml = usize::try_from(get_varint(buf, &mut pp)?).map_err(|_| "mid overflow")?;
            let me = pp.checked_add(ml).ok_or("mid end overflow")?;
            let m = buf.get(pp..me).ok_or("truncated TJ2 mid")?; pp = me; m
        } else { b"" };
        let sl = usize::try_from(get_varint(buf, &mut pp)?).map_err(|_| "suf overflow")?;
        let se = pp.checked_add(sl).ok_or("suf end overflow")?;
        let suf = buf.get(pp..se).ok_or("truncated TJ2 suf")?; pp = se;
        pats.push(PatRef { tag, pfx, mid, suf });
    }
    if pp != buf.len() { return Err("trailing bytes in TJ2 pattern table".into()); }
    Ok(pats)
}

/// Decodes a TJ2\x01 payload back to exact original NDJSON bytes with strict bounds checks.
pub fn decode_ndjson_v2(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if expected_raw_len > zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES {
        return Err("TJ2 expected_raw_len exceeds limit".into());
    }
    if payload.len() < 10 || payload.get(..4) != Some(TJ2_MAGIC) { return Err("invalid TJ2 magic".into()); }
    let flags = *payload.get(4).ok_or("truncated TJ2 flags")?;
    if flags & !(FLAG_TRAILING_NL | FLAG_HAS_PERM) != 0 { return Err("invalid TJ2 flags".into()); }
    let (has_nl, has_perm) = ((flags & FLAG_TRAILING_NL) != 0, (flags & FLAG_HAS_PERM) != 0);
    let nlines = read_u32_le(payload, 5)? as usize;
    let sc = *payload.get(9).ok_or("truncated TJ2 stream count")? as usize;
    if sc != (if has_perm { 11 } else { 10 }) || nlines > expected_raw_len.saturating_add(1) {
        return Err("invalid TJ2 stream count or line count".into());
    }
    let tbl_end = 10usize.checked_add(sc.checked_mul(9).ok_or("TJ2 table overflow")?).ok_or("TJ2 table overflow")?;
    if tbl_end > payload.len() { return Err("truncated TJ2 stream table".into()); }
    let budget = expected_raw_len.saturating_mul(2).saturating_add(256 * 1024).min(zstd_ffi::MAX_ZSTD_DECOMPRESS_BYTES);
    let (mut meta, mut total_raw, mut off) = (Vec::with_capacity(sc), 0usize, tbl_end);
    for i in 0..sc {
        let base = 10 + i * 9;
        let flag = *payload.get(base).ok_or("truncated TJ2 flag")?;
        if flag > 1 { return Err("invalid TJ2 stream flag".into()); }
        let (rl, cl) = (read_u32_le(payload, base + 1)? as usize, read_u32_le(payload, base + 5)? as usize);
        total_raw = total_raw.checked_add(rl).ok_or("TJ2 total_raw overflow")?;
        if total_raw > budget { return Err("TJ2 cumulative stream size exceeds budget".into()); }
        let end = off.checked_add(cl).ok_or("TJ2 stream end overflow")?;
        if end > payload.len() { return Err("truncated TJ2 stream payload".into()); }
        meta.push((flag, rl, off, end)); off = end;
    }
    if off != payload.len() { return Err("trailing bytes in TJ2 payload".into()); }
    let mut s: Vec<Vec<u8>> = Vec::with_capacity(sc);
    for (flag, rl, st_off, end) in meta {
        let raw_slice = payload.get(st_off..end).ok_or("TJ2 payload slice OOB")?;
        if flag == 1 {
            s.push(zstd_ffi::decompress(raw_slice, rl)?);
        } else {
            if raw_slice.len() != rl { return Err("TJ2 raw stream length mismatch".into()); }
            s.push(raw_slice.to_vec());
        }
    }
    if !s[3].len().is_multiple_of(20) { return Err("invalid TJ2 timestamp stream length".into()); }
    let cbuf_cap = expected_raw_len.min(total_raw.saturating_mul(2).max(65_536));
    let mut cbuf = Vec::with_capacity(cbuf_cap);
    let mut spans: Vec<(usize, usize)> = if has_perm { Vec::with_capacity(nlines.min(4096)) } else { Vec::new() };
    let line_st = {
        let hdict = parse_hdict(&s[4])?;
        let pats = parse_pats(&s[7])?;
        let (mut vp, mut np, mut tp, mut hip, mut ep, mut trp, mut tap): (usize, usize, usize, usize, usize, usize, usize) =
            (0, 0, 0, 0, 0, 0, 0);
        let (mut row_strs, mut row_nums) = (Vec::with_capacity(MAX_ROW_SLOTS), Vec::with_capacity(MAX_ROW_SLOTS));
        let (mut line_st, mut sp, skel) = (0usize, 0usize, &s[0]);
        while let Some(&b) = skel.get(sp) {
            match b {
                b'"' => {
                    let end = scan_str_end(skel, sp).ok_or("unterminated key in TJ2 skel")?;
                    push_checked(&mut cbuf, skel.get(sp..end).ok_or("skel key OOB")?, expected_raw_len)?;
                    sp = end;
                }
                b'\n' => {
                    if has_perm { spans.push((line_st, cbuf.len())); }
                    push_checked(&mut cbuf, b"\n", expected_raw_len)?;
                    line_st = cbuf.len(); row_strs.clear(); row_nums.clear(); sp += 1;
                }
                OP_EQ => {
                    let idx = usize::try_from(get_varint(&s[6], &mut ep)?).map_err(|_| "eq idx overflow")?;
                    let &(rs, re) = row_strs.get(idx).ok_or("TJ2 eq index out of bounds")?;
                    if re < rs || re > cbuf.len() || cbuf.len().checked_add(re - rs + 2).is_none_or(|n| n > expected_raw_len) {
                        return Err("TJ2 eq span out of bounds".into());
                    }
                    cbuf.push(b'"'); cbuf.extend_from_within(rs..re); cbuf.push(b'"'); sp += 1;
                }
                OP_LIT_STR => {
                    let v = take_nul_slice(&s[1], &mut vp)?;
                    push_checked(&mut cbuf, b"\"", expected_raw_len)?;
                    let st_pos = cbuf.len();
                    push_checked(&mut cbuf, v, expected_raw_len)?;
                    if row_strs.len() < MAX_ROW_SLOTS && (3..=96).contains(&v.len()) { row_strs.push((st_pos, cbuf.len())); }
                    push_checked(&mut cbuf, b"\"", expected_raw_len)?; sp += 1;
                }
                OP_HEX => {
                    let hid = usize::try_from(get_varint(&s[5], &mut hip)?).map_err(|_| "hex idx overflow")?;
                    let raw_h = hdict.get(hid).ok_or("TJ2 hex id out of bounds")?;
                    if cbuf.len().checked_add(raw_h.len() * 2 + 2).is_none_or(|n| n > expected_raw_len) { return Err("TJ2 output limit".into()); }
                    cbuf.push(b'"');
                    let st_pos = cbuf.len();
                    push_lower_hex(&mut cbuf, raw_h);
                    if row_strs.len() < MAX_ROW_SLOTS { row_strs.push((st_pos, cbuf.len())); }
                    cbuf.push(b'"'); sp += 1;
                }
                OP_TS => {
                    let te = tp.checked_add(20).ok_or("ts overflow")?;
                    let tv = s[3].get(tp..te).ok_or("truncated TJ2 timestamp")?; tp = te;
                    push_checked(&mut cbuf, b"\"", expected_raw_len)?;
                    push_checked(&mut cbuf, tv, expected_raw_len)?;
                    push_checked(&mut cbuf, b"\"", expected_raw_len)?; sp += 1;
                }
                OP_NUM => {
                    let nv = take_nul_slice(&s[2], &mut np)?;
                    let st_pos = cbuf.len();
                    push_checked(&mut cbuf, nv, expected_raw_len)?;
                    if row_nums.len() < MAX_ROW_SLOTS && (3..=32).contains(&nv.len()) { row_nums.push((st_pos, cbuf.len())); }
                    sp += 1;
                }
                OP_TPL | OP_TPL_HEX => {
                    let pid = usize::try_from(get_varint(&s[8], &mut trp)?).map_err(|_| "pat idx overflow")?;
                    let pat = pats.get(pid).ok_or("TJ2 pat id out of bounds")?;
                    let want_hex = (pat.tag & 1) != 0;
                    if want_hex != (b == OP_TPL_HEX) { return Err("TJ2 pat opcode mismatch".into()); }
                    let aidx = usize::try_from(get_varint(&s[9], &mut tap)?).map_err(|_| "arg idx overflow")?;
                    let &(as_, ae) = (if (pat.tag & 2) != 0 { &row_nums } else { &row_strs }).get(aidx).ok_or("TJ2 tpl arg OOB")?;
                    if ae < as_ || ae > cbuf.len() { return Err("TJ2 tpl arg span OOB".into()); }
                    push_checked(&mut cbuf, b"\"", expected_raw_len)?;
                    push_checked(&mut cbuf, pat.pfx, expected_raw_len)?;
                    if cbuf.len().checked_add(ae - as_).is_none_or(|n| n > expected_raw_len) { return Err("TJ2 output limit".into()); }
                    cbuf.extend_from_within(as_..ae);
                    if want_hex {
                        let hid = usize::try_from(get_varint(&s[5], &mut hip)?).map_err(|_| "tpl hex idx overflow")?;
                        let raw_h = hdict.get(hid).ok_or("TJ2 tpl hex id OOB")?;
                        push_checked(&mut cbuf, pat.mid, expected_raw_len)?;
                        if cbuf.len().checked_add(raw_h.len() * 2).is_none_or(|n| n > expected_raw_len) { return Err("TJ2 output limit".into()); }
                        push_lower_hex(&mut cbuf, raw_h);
                    }
                    push_checked(&mut cbuf, pat.suf, expected_raw_len)?;
                    push_checked(&mut cbuf, b"\"", expected_raw_len)?; sp += 1;
                }
                OP_TRUE => { push_checked(&mut cbuf, b"true", expected_raw_len)?; sp += 1; }
                OP_FALSE => { push_checked(&mut cbuf, b"false", expected_raw_len)?; sp += 1; }
                OP_NULL => { push_checked(&mut cbuf, b"null", expected_raw_len)?; sp += 1; }
                b'{' | b'}' | b'[' | b']' | b',' | b':' | b' ' | b'\t' | b'\r' => { push_checked(&mut cbuf, &[b], expected_raw_len)?; sp += 1; }
                _ => return Err(format!("invalid TJ2 skel byte 0x{b:02x}")),
            }
        }
        if vp != s[1].len() || np != s[2].len() || tp != s[3].len()
            || hip != s[5].len() || ep != s[6].len() || trp != s[8].len() || tap != s[9].len()
        {
            return Err("trailing bytes in TJ2 value/ref streams".into());
        }
        line_st
    };
    if !has_perm {
        drop(s);
        if has_nl { push_checked(&mut cbuf, b"\n", expected_raw_len)?; }
        if cbuf.len() != expected_raw_len { return Err(format!("TJ2 length mismatch: {} != {expected_raw_len}", cbuf.len())); }
        return Ok(cbuf);
    }
    let perm_stream = s.pop().ok_or("missing TJ2 perm stream")?;
    drop(s);
    spans.push((line_st, cbuf.len()));
    if spans.len() != nlines { return Err("TJ2 clustered line count mismatch".into()); }
    let (mut pmp, mut prev, mut inv, mut seen) = (0usize, 0i64, vec![0usize; nlines], vec![false; nlines]);
    for k in 0..nlines {
        let d = zigzag_dec(get_varint(&perm_stream, &mut pmp)?);
        let orig = usize::try_from(prev.wrapping_add(d)).map_err(|_| "TJ2 perm overflow")?;
        prev = orig as i64;
        let slot = seen.get_mut(orig).ok_or("TJ2 perm out of bounds")?;
        if *slot { return Err("TJ2 perm duplicate index".into()); }
        *slot = true;
        if let Some(iv) = inv.get_mut(orig) { *iv = k; }
    }
    if pmp != perm_stream.len() { return Err("trailing bytes in TJ2 perm stream".into()); }
    drop(perm_stream);
    drop(seen);
    let out_cap = cbuf.len().saturating_add(usize::from(has_nl)).min(expected_raw_len);
    let mut out = Vec::with_capacity(out_cap);
    for (i, &k) in inv.iter().enumerate() {
        if i > 0 { push_checked(&mut out, b"\n", expected_raw_len)?; }
        let &(ls, le) = spans.get(k).ok_or("TJ2 span OOB")?;
        push_checked(&mut out, cbuf.get(ls..le).ok_or("TJ2 cbuf span OOB")?, expected_raw_len)?;
    }
    if has_nl { push_checked(&mut out, b"\n", expected_raw_len)?; }
    if out.len() != expected_raw_len { return Err(format!("TJ2 length mismatch: {} != {expected_raw_len}", out.len())); }
    Ok(out)
}
