// Pure-integer bijective SGM1 SGML/dictionary preprocessor (PP_SGM1 = 11).
// Compresses tag/tag-pairs, normalizes CRLF->LF, and emits causal <hw> self-stem tokens.
use std::collections::HashMap;

const ESC: u8 = 0xFF;
const SELF_LO: u8 = 0xFD;
const SELF_TI: u8 = 0xFE;

fn parse_hw_stem(raw_hw: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut clean: Vec<u8> = Vec::with_capacity(raw_hw.len());
    for &c in raw_hw {
        if c.is_ascii_alphabetic() { clean.push(c.to_ascii_lowercase()); }
        else if matches!(c, b'*' | b'`' | b'"' | b'\'' | b'-') {}
        else { return None; }
    }
    if clean.len() < 4 || clean.len() > 32 { return None; }
    let lo = clean.clone();
    let mut ti = clean;
    ti[0] = ti[0].to_ascii_uppercase();
    Some((lo, ti))
}

fn scan_hw(buf: &[u8], scan_pos: &mut usize, stem_lo: &mut Vec<u8>, stem_ti: &mut Vec<u8>) {
    while *scan_pos + 9 <= buf.len() {
        let Some(rel) = buf[*scan_pos..].windows(4).position(|w| w == b"<hw>") else {
            if buf.len() > 8 { *scan_pos = buf.len() - 8; }
            break;
        };
        let s = *scan_pos + rel + 4;
        let Some(rel2) = buf[s..].windows(5).position(|w| w == b"</hw>") else {
            *scan_pos = s - 4;
            break;
        };
        if let Some((lo, ti)) = parse_hw_stem(&buf[s..s + rel2]) {
            *stem_lo = lo; *stem_ti = ti;
        } else {
            stem_lo.clear(); stem_ti.clear();
        }
        *scan_pos = s + rel2 + 5;
    }
}

/// Strictly bijective SGM1 encoder for SGML/HTML dictionary corpora.
pub fn sgm_encode(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 16_384 || !data.windows(4).take(200_000).any(|w| w == b"<hw>" || w == b"</p>") {
        return None;
    }
    let (mut lf_cnt, mut crlf_cnt) = (0usize, 0usize);
    for i in 0..data.len() {
        if data[i] == b'\n' { lf_cnt += 1; if i > 0 && data[i - 1] == b'\r' { crlf_cnt += 1; } }
    }
    let norm_crlf = lf_cnt > 100 && crlf_cnt * 100 >= lf_cnt * 90;

    let mut freq: HashMap<&[u8], u32> = HashMap::with_capacity(4096);
    let mut i = 0usize;
    while i < data.len() {
        if data[i] == b'<' {
            let lim = (i + 32).min(data.len());
            if let Some(rel) = data[i..lim].iter().position(|&b| b == b'>') {
                let mut e = i + rel + 1;
                if e < data.len() && data[e] == b'<' {
                    let lim2 = (e + 20).min(data.len());
                    if let Some(rel2) = data[e..lim2].iter().position(|&b| b == b'>')
                        && (e + rel2 + 1) - i <= 40
                    { e += rel2 + 1; }
                }
                let tok = &data[i..e];
                if tok.len() >= 3 && !tok.contains(&b'\n') && !tok.contains(&b'\r') {
                    *freq.entry(tok).or_insert(0) += 1;
                }
                i = e; continue;
            }
        }
        i += 1;
    }
    let mut ranked: Vec<(&[u8], u64)> = freq.into_iter()
        .filter(|(t, c)| *c >= 32 && (*c as u64) * (t.len().saturating_sub(1) as u64) >= 512)
        .map(|(t, c)| (t, (c as u64) * (t.len().saturating_sub(1) as u64)))
        .collect();
    if ranked.len() < 4 { return None; }
    ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    ranked.truncate(120);

    let mut tag_map: HashMap<&[u8], u8> = HashMap::with_capacity(ranked.len() * 2);
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(b"SGM1");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.push(u8::from(norm_crlf));
    out.push(ranked.len() as u8);
    for (idx, &(tok, _)) in ranked.iter().enumerate() {
        out.push(tok.len() as u8);
        out.extend_from_slice(tok);
        tag_map.insert(tok, 0x80 + idx as u8);
    }

    let (mut stem_lo, mut stem_ti, mut hw_scan) = (Vec::new(), Vec::new(), 0usize);
    let mut i = 0usize;
    while i < data.len() {
        if norm_crlf && data[i] == b'\r' && i + 1 < data.len() && data[i + 1] == b'\n' {
            out.push(b'\n'); i += 2; continue;
        }
        if norm_crlf && (data[i] == b'\n' || data[i] == b'\r') {
            out.push(ESC); out.push(data[i]); i += 1; continue;
        }
        if data[i] == b'<' {
            let lim = (i + 32).min(data.len());
            if let Some(rel) = data[i..lim].iter().position(|&b| b == b'>') {
                let e1 = i + rel + 1;
                let mut matched = None;
                if e1 < data.len() && data[e1] == b'<' {
                    let lim2 = (e1 + 20).min(data.len());
                    if let Some(rel2) = data[e1..lim2].iter().position(|&b| b == b'>') {
                        let e2 = e1 + rel2 + 1;
                        if e2 - i <= 40 && let Some(&code) = tag_map.get(&data[i..e2]) {
                            matched = Some((code, e2));
                        }
                    }
                }
                if matched.is_none() && let Some(&code) = tag_map.get(&data[i..e1]) {
                    matched = Some((code, e1));
                }
                if let Some((code, end)) = matched {
                    out.push(code);
                    scan_hw(&data[..end], &mut hw_scan, &mut stem_lo, &mut stem_ti);
                    i = end; continue;
                }
            }
        }
        if !stem_lo.is_empty() && data[i].is_ascii_alphabetic() {
            let prev_ok = i == 0 || !data[i - 1].is_ascii_alphabetic();
            let sl = stem_lo.len();
            if prev_ok && i + sl <= data.len() && (i + sl == data.len() || !data[i + sl].is_ascii_alphabetic()) {
                let slice = &data[i..i + sl];
                if slice == stem_lo.as_slice() { out.push(SELF_LO); i += sl; continue; }
                if slice == stem_ti.as_slice() { out.push(SELF_TI); i += sl; continue; }
            }
        }
        let b = data[i];
        if b >= 0x80 { out.push(ESC); out.push(b); } else { out.push(b); }
        i += 1;
        if b == b'>' { scan_hw(&data[..i], &mut hw_scan, &mut stem_lo, &mut stem_ti); }
    }
    Some(out)
}

fn push_checked(out: &mut Vec<u8>, bytes: &[u8], max_out: usize) -> Result<(), String> {
    if out.len().checked_add(bytes.len()).is_none_or(|n| n > max_out) {
        return Err("SGM1 exceeds output budget".into());
    }
    out.extend_from_slice(bytes);
    Ok(())
}

/// Strictly bounded inverse of `sgm_encode` (`SGM1`).
pub fn sgm_decode(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 10 || &blob[..4] != b"SGM1" { return Err("bad SGM1 magic".into()); }
    let orig_len = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    if orig_len > max_out { return Err("SGM1 exceeds output budget".into()); }
    let norm_crlf = blob[8] != 0;
    let n_tags = blob[9] as usize;
    if n_tags > 120 { return Err("SGM1 too many tags".into()); }
    let mut pos = 10usize;
    let mut dict: Vec<&[u8]> = Vec::with_capacity(n_tags);
    for _ in 0..n_tags {
        let l = *blob.get(pos).ok_or("SGM1 dict len eof")? as usize;
        pos = pos.checked_add(1).ok_or("SGM1 pos ovf")?;
        let end = pos.checked_add(l).ok_or("SGM1 dict ovf")?;
        dict.push(blob.get(pos..end).ok_or("SGM1 dict tok eof")?);
        pos = end;
    }
    let mut out = Vec::with_capacity(orig_len);
    let (mut stem_lo, mut stem_ti, mut hw_scan) = (Vec::new(), Vec::new(), 0usize);
    while pos < blob.len() {
        let b = blob[pos]; pos += 1;
        match b {
            ESC => {
                let lit = *blob.get(pos).ok_or("SGM1 esc eof")?; pos += 1;
                push_checked(&mut out, &[lit], orig_len)?;
            }
            SELF_LO => {
                if stem_lo.is_empty() { return Err("SGM1 empty stem_lo".into()); }
                push_checked(&mut out, &stem_lo, orig_len)?;
            }
            SELF_TI => {
                if stem_ti.is_empty() { return Err("SGM1 empty stem_ti".into()); }
                push_checked(&mut out, &stem_ti, orig_len)?;
            }
            0x80..=0xF7 => {
                let tok = *dict.get((b - 0x80) as usize).ok_or("SGM1 bad tag id")?;
                push_checked(&mut out, tok, orig_len)?;
                scan_hw(&out, &mut hw_scan, &mut stem_lo, &mut stem_ti);
            }
            b'\n' if norm_crlf => push_checked(&mut out, b"\r\n", orig_len)?,
            b'>' => {
                push_checked(&mut out, b">", orig_len)?;
                scan_hw(&out, &mut hw_scan, &mut stem_lo, &mut stem_ti);
            }
            _ => push_checked(&mut out, &[b], orig_len)?,
        }
    }
    if out.len() != orig_len { return Err("SGM1 length mismatch".into()); }
    Ok(out)
}

