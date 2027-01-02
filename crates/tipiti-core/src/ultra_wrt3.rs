// WRT3: UTF-8 aware, case-folding dynamic word/space/tag dictionary preprocessor.
// Strictly bijective on UTF-8 and binary streams; safe bounded decoder for Tipiti ultra.
use std::collections::HashMap;

#[inline]
fn is_utf8_lead(b: u8) -> bool {
    matches!(b, 0xC3..=0xC5)
}

#[inline]
fn scan_word_end(data: &[u8], start: usize) -> usize {
    let (mut j, n) = (start, data.len());
    while j < n && j - start < 28 {
        let b = data[j];
        if b.is_ascii_alphabetic() {
            j += 1;
        } else if is_utf8_lead(b) && j + 1 < n && (0x80..=0xBF).contains(&data[j + 1]) {
            j += 2;
        } else {
            break;
        }
    }
    j
}

fn case_fold_ascii(w: &[u8]) -> (u8, Vec<u8>) {
    let (mut has_alpha, mut first_upper, mut first_seen) = (false, false, false);
    let (mut any_lower_after, mut any_upper_after) = (false, false);
    let mut low = Vec::with_capacity(w.len());
    for &b in w {
        if b.is_ascii_alphabetic() {
            has_alpha = true;
            let is_u = b.is_ascii_uppercase();
            if !first_seen { first_upper = is_u; first_seen = true; }
            else if is_u { any_upper_after = true; }
            else { any_lower_after = true; }
            low.push(b.to_ascii_lowercase());
        } else {
            low.push(b);
        }
    }
    if !has_alpha { return (3, low); }
    let mode = if !first_upper && !any_upper_after { 0 }
    else if first_upper && !any_upper_after { 1 }
    else if first_upper && !any_lower_after && w.len() >= 2 { 2 }
    else { 3 };
    (mode, low)
}

fn apply_case(lower: &[u8], mode: u8) -> Vec<u8> {
    let mut out = lower.to_vec();
    match mode {
        1 => {
            if let Some(b) = out.iter_mut().find(|c| c.is_ascii_alphabetic()) {
                *b = b.to_ascii_uppercase();
            }
        }
        2 => {
            for b in &mut out { if b.is_ascii_alphabetic() { *b = b.to_ascii_uppercase(); } }
        }
        _ => {}
    }
    out
}

pub fn wrt3_encode(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 4096 { return None; }
    let mut hist = [0u64; 256];
    for &b in data { hist[b as usize] += 1; }
    let mut cands: Vec<(u64, u8)> = (0x80u8..=0xFF).map(|b| (hist[b as usize], b)).collect();
    for b in [
        0x01u8, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x0B, 0x0C, 0x0E, 0x0F, 0x10, 0x11,
        0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x1B, 0x1C, 0x1D, 0x1E, 0x1F, 0x7F,
    ] {
        cands.push((hist[b as usize], b));
    }
    cands.sort_unstable();

    let max_esc = (data.len() / 1500) as u64;
    let (esc, cap_b, upp_b) = (cands[0].1, cands[1].1, cands[2].1);
    if cands[2].0 > max_esc { return None; }
    let free: Vec<u8> = cands[3..].iter().take_while(|&&(c, _)| c <= max_esc).map(|&(_, b)| b).collect();
    if free.len() < 16 { return None; }
    let n_p2 = (free.len() / 6).clamp(4, 24).min(free.len().saturating_sub(4));
    let (p2_bytes, s1_bytes) = (&free[..n_p2], &free[n_p2..]);
    let max_dict = s1_bytes.len() + p2_bytes.len() * 256;

    let mut freq: HashMap<Vec<u8>, u32> = HashMap::new();
    let (mut i, n) = (0usize, data.len());
    while i < n {
        let b = data[i];
        if b == b'<' && i + 2 < n && (data[i + 1].is_ascii_alphabetic() || data[i + 1] == b'/') {
            let mut j = i + 1;
            while j < n && j - i < 28 && data[j] != b'>' && data[j] != b'\n' && data[j] != b' ' { j += 1; }
            if j < n && data[j] == b'>' && j - i >= 2 {
                *freq.entry(data[i..j + 1].to_vec()).or_insert(0) += 1;
                i = j + 1;
                continue;
            }
        }
        if b.is_ascii_alphabetic() || is_utf8_lead(b) {
            let j = scan_word_end(data, i);
            if j - i >= 3 {
                let (mode, mut low) = case_fold_ascii(&data[i..j]);
                if mode < 3 {
                    if j < n && data[j] == b' ' {
                        low.push(b' ');
                        *freq.entry(low).or_insert(0) += 1;
                        i = j + 1;
                        continue;
                    }
                    *freq.entry(low).or_insert(0) += 1;
                }
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }

    let mut ranked: Vec<(i64, Vec<u8>)> = freq
        .into_iter()
        .filter_map(|(w, c)| {
            if c < 5 { return None; }
            let save = (c as i64) * ((w.len() as i64) - 2) - (w.len() as i64 + 1);
            (save > 20).then_some((save, w))
        })
        .collect();
    if ranked.len() < 32 { return None; }
    ranked.sort_unstable_by_key(|b| std::cmp::Reverse(b.0));
    ranked.truncate(max_dict);

    let mut dict: Vec<Vec<u8>> = Vec::with_capacity(ranked.len());
    let mut map: HashMap<Vec<u8>, usize> = HashMap::with_capacity(ranked.len());
    for (_, w) in ranked {
        map.insert(w.clone(), dict.len());
        dict.push(w);
    }
    let mut is_res = [false; 256];
    is_res[esc as usize] = true; is_res[cap_b as usize] = true; is_res[upp_b as usize] = true;
    for &b in s1_bytes { is_res[b as usize] = true; }
    for &b in p2_bytes { is_res[b as usize] = true; }

    let emit_id = |out: &mut Vec<u8>, id: usize| {
        if id < s1_bytes.len() { out.push(s1_bytes[id]); }
        else {
            let k = id - s1_bytes.len();
            out.push(p2_bytes[k >> 8]);
            out.push((k & 0xFF) as u8);
        }
    };

    let mut enc = Vec::with_capacity(n);
    i = 0;
    while i < n {
        let b = data[i];
        if b == b'<' && i + 2 < n && (data[i + 1].is_ascii_alphabetic() || data[i + 1] == b'/') {
            let mut j = i + 1;
            while j < n && j - i < 28 && data[j] != b'>' && data[j] != b'\n' && data[j] != b' ' { j += 1; }
            if j < n && data[j] == b'>' && j - i >= 2
                && let Some(&id) = map.get(&data[i..j + 1])
            {
                emit_id(&mut enc, id);
                i = j + 1;
                continue;
            }
        }
        if b.is_ascii_alphabetic() || is_utf8_lead(b) {
            let j = scan_word_end(data, i);
            if j - i >= 3 {
                let (mode, low) = case_fold_ascii(&data[i..j]);
                if mode < 3 && apply_case(&low, mode) == data[i..j] {
                    if j < n && data[j] == b' ' {
                        let mut key_sp = low.clone();
                        key_sp.push(b' ');
                        if let Some(&id) = map.get(&key_sp) {
                            if mode == 1 { enc.push(cap_b); } else if mode == 2 { enc.push(upp_b); }
                            emit_id(&mut enc, id);
                            i = j + 1;
                            continue;
                        }
                    }
                    if let Some(&id) = map.get(&low) {
                        if mode == 1 { enc.push(cap_b); } else if mode == 2 { enc.push(upp_b); }
                        emit_id(&mut enc, id);
                        i = j;
                        continue;
                    }
                }
            }
            for &x in &data[i..j.max(i + 1)] {
                if is_res[x as usize] { enc.push(esc); }
                enc.push(x);
            }
            i = j.max(i + 1);
            continue;
        }
        if is_res[b as usize] { enc.push(esc); }
        enc.push(b);
        i += 1;
    }

    let nd_u32 = u32::try_from(dict.len()).ok()?;
    let mut out = Vec::with_capacity(enc.len() + dict.len() * 8 + 64);
    out.extend_from_slice(b"WRT3");
    out.push(esc); out.push(cap_b); out.push(upp_b);
    out.push(u8::try_from(s1_bytes.len()).ok()?);
    out.push(u8::try_from(p2_bytes.len()).ok()?);
    out.extend_from_slice(s1_bytes);
    out.extend_from_slice(p2_bytes);
    out.extend_from_slice(&nd_u32.to_le_bytes());
    for w in dict {
        out.push(u8::try_from(w.len()).ok()?);
        out.extend_from_slice(&w);
    }
    out.extend_from_slice(&enc);
    (out.len() + 64 < data.len()).then_some(out)
}

pub fn wrt3_decode(buf: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if buf.len() < 13 || &buf[..4] != b"WRT3" { return Err("bad WRT3 magic".into()); }
    let (esc, cap_b, upp_b) = (buf[4], buf[5], buf[6]);
    let (n_s1, n_p2) = (buf[7] as usize, buf[8] as usize);
    let mut p = 9usize;
    let hdr_end = p.checked_add(n_s1).and_then(|v| v.checked_add(n_p2)).and_then(|v| v.checked_add(4))
        .ok_or("WRT3 hdr overflow")?;
    if hdr_end > buf.len() { return Err("WRT3 truncated hdr".into()); }
    let mut lut = [0i16; 256];
    lut[esc as usize] = -1;
    lut[cap_b as usize] = -2;
    lut[upp_b as usize] = -3;
    for k in 0..n_s1 { lut[buf[p + k] as usize] = (k + 1) as i16; }
    p += n_s1;
    for k in 0..n_p2 { lut[buf[p + k] as usize] = -((k + 4) as i16); }
    p += n_p2;
    let nd = u32::from_le_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]]) as usize;
    p += 4;
    if nd > 65_536 { return Err("WRT3 dict too large".into()); }
    let mut dict: Vec<&[u8]> = Vec::with_capacity(nd);
    for _ in 0..nd {
        if p >= buf.len() { return Err("WRT3 truncated dict".into()); }
        let l = buf[p] as usize; p += 1;
        let end = p.checked_add(l).ok_or("WRT3 word overflow")?;
        if end > buf.len() { return Err("WRT3 truncated word".into()); }
        dict.push(&buf[p..end]); p = end;
    }
    let mut out = Vec::with_capacity((buf.len() - p).saturating_mul(2).min(max_out));
    let mut pending_case = 0u8;
    while p < buf.len() {
        let b = buf[p]; p += 1;
        let code = lut[b as usize];
        if code == 0 {
            if out.len() >= max_out { return Err("WRT3 output budget exceeded".into()); }
            out.push(b); pending_case = 0;
        } else if code == -1 {
            if p >= buf.len() { return Err("WRT3 dangling esc".into()); }
            if out.len() >= max_out { return Err("WRT3 output budget exceeded".into()); }
            out.push(buf[p]); p += 1; pending_case = 0;
        } else if code == -2 {
            pending_case = 1;
        } else if code == -3 {
            pending_case = 2;
        } else {
            let id = if code > 0 {
                (code - 1) as usize
            } else {
                let page = (-code - 4) as usize;
                if p >= buf.len() { return Err("WRT3 dangling p2".into()); }
                let idx = n_s1 + (page << 8) + (buf[p] as usize);
                p += 1;
                idx
            };
            let raw = dict.get(id).ok_or("WRT3 id OOB")?;
            if out.len().saturating_add(raw.len()) > max_out { return Err("WRT3 output budget exceeded".into()); }
            if pending_case == 0 { out.extend_from_slice(raw); }
            else { out.extend_from_slice(&apply_case(raw, pending_case)); pending_case = 0; }
        }
    }
    Ok(out)
}

