// Bijective TGR2/GF2 ustar preprocessor (PP_TGR2 = 13): columnar headers, exact-dup dedup,
// 6-group sort, SGM1 on HTML/SGML, CRLF norm on codepages, and verified GIF GF2 lift.
use crate::checksum::xxh64;
use crate::ultra_sgm::{sgm_decode, sgm_encode};
use std::collections::HashMap;

const MAX_GIF_PIXELS: usize = 16_777_216;
const DUP_SEED2: u64 = 0x9E37_79B9_7F4A_7C15;

fn parse_octal(field: &[u8]) -> Option<usize> {
    let mut s = field;
    while let Some(&b) = s.first() {
        if b == b' ' || b == 0 { s = &s[1..]; } else { break; }
    }
    let mut val = 0usize;
    for &b in s {
        if b == b' ' || b == 0 { break; }
        if !(b'0'..=b'7').contains(&b) { return None; }
        val = val.checked_mul(8)?.checked_add((b - b'0') as usize)?;
    }
    Some(val)
}

fn cstr_bytes(field: &[u8]) -> &[u8] {
    let end = field.iter().position(|&b| b == 0).unwrap_or(field.len());
    &field[..end]
}

fn put_u32v(out: &mut Vec<u8>, mut v: u32) {
    while v >= 0x80 { out.push(((v as u8) & 0x7F) | 0x80); v >>= 7; }
    out.push(v as u8);
}

fn get_u32v(src: &[u8], pos: &mut usize) -> Result<u32, String> {
    let (mut res, mut sh) = (0u32, 0u32);
    loop {
        let b = *src.get(*pos).ok_or("TGR2 varint eof")?;
        *pos += 1;
        res |= u32::from(b & 0x7F) << sh;
        if b < 0x80 { return Ok(res); }
        sh += 7;
        if sh >= 35 { return Err("TGR2 varint ovf".into()); }
    }
}

fn push_blob(out: &mut Vec<u8>, b: &[u8]) -> Option<()> {
    let len = u32::try_from(b.len()).ok()?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(b);
    Some(())
}

fn pull_blob<'a>(src: &'a [u8], pos: &mut usize) -> Result<&'a [u8], String> {
    let end4 = pos.checked_add(4).ok_or("TGR2 blob ovf")?;
    let s = src.get(*pos..end4).ok_or("TGR2 blob len")?;
    let len = u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize;
    *pos = end4;
    let end = pos.checked_add(len).ok_or("TGR2 blob ovf")?;
    let b = src.get(*pos..end).ok_or("TGR2 blob eof")?;
    *pos = end;
    Ok(b)
}

fn ext_of(name: &[u8]) -> Vec<u8> {
    let lower: Vec<u8> = name.iter().map(|b| b.to_ascii_lowercase()).collect();
    let base = lower.iter().rposition(|&b| b == b'/').map_or(lower.as_slice(), |s| &lower[s + 1..]);
    base.iter().rposition(|&b| b == b'.').map_or_else(Vec::new, |d| base[d + 1..].to_vec())
}

fn classify_6(name: &[u8], payload: &[u8]) -> u8 {
    let ext = ext_of(name);
    if matches!(ext.as_slice(), b"c" | b"h" | b"cc" | b"cpp" | b"hpp" | b"s" | b"asm") { return 0; }
    if matches!(ext.as_slice(), b"html" | b"htm" | b"xhtml" | b"sgml" | b"xml" | b"xsl" | b"dtd" | b"svg") { return 1; }
    if ext == b"txt" && !payload.is_empty() {
        let head = &payload[..payload.len().min(2048)];
        let is_cp = head.windows(2).filter(|w| *w == b"0x").count() >= 4
            || (head.iter().filter(|&&b| b == b';').count() >= 12 && name.windows(7).any(|w| w == b"Unicode"));
        if is_cp { return 2; }
    }
    if matches!(
        ext.as_slice(),
        b"txt" | b"md" | b"rst" | b"doc" | b"man" | b"1" | b"2" | b"3" | b"5" | b"7" | b"8"
            | b"tex" | b"po" | b"pot" | b"csv" | b"log" | b"patch" | b"diff" | b"mod"
            | b"sh" | b"pl" | b"pm" | b"py" | b"awk" | b"m4" | b"in" | b"ac" | b"mk" | b"spec" | b"def"
    ) { return 3; }
    if ext == b"gif" { return 4; }
    if matches!(ext.as_slice(), b"png" | b"jpg" | b"jpeg" | b"bmp" | b"ico" | b"pdf" | b"o" | b"a" | b"so" | b"bin" | b"dat" | b"db") {
        return 5;
    }
    let sample = &payload[..payload.len().min(1024)];
    if sample.is_empty() { return 3; }
    let ok = sample.iter().filter(|&&b| (0x20..=0x7E).contains(&b) || matches!(b, b'\n' | b'\r' | b'\t')).count();
    if ok * 100 >= sample.len() * 90 { 3 } else { 5 }
}

fn gif_lzw_decode(min_cs: u8, data: &[u8], max_out: usize) -> Option<Vec<u8>> {
    if !(2..=8).contains(&min_cs) { return None; }
    let (clear, eoi) = (1u32 << min_cs, (1u32 << min_cs) + 1);
    let (mut cs, mut dict_len) = ((min_cs as u32) + 1, eoi + 1);
    let (mut prefix, mut suffix) = (vec![0u16; 4096], vec![0u8; 4096]);
    let (mut bit_buf, mut bit_cnt, mut pos) = (0u64, 0u32, 0usize);
    let mut next_code = |width: u32| -> Option<u32> {
        while bit_cnt < width {
            bit_buf |= (*data.get(pos)? as u64) << bit_cnt;
            bit_cnt += 8; pos += 1;
        }
        let c = (bit_buf & ((1u64 << width) - 1)) as u32;
        bit_buf >>= width; bit_cnt -= width;
        Some(c)
    };
    let mut out = Vec::with_capacity(data.len().saturating_mul(3).min(max_out));
    let mut stack = Vec::with_capacity(256);
    let (mut prev, mut first_b) = (None::<u32>, 0u8);
    while let Some(code) = next_code(cs) {
        if code == clear { cs = (min_cs as u32) + 1; dict_len = eoi + 1; prev = None; continue; }
        if code == eoi { return Some(out); }
        stack.clear();
        if code < clear {
            stack.push(code as u8); first_b = code as u8;
        } else if code < dict_len {
            let mut k = code;
            while k >= clear {
                stack.push(suffix[k as usize]); k = prefix[k as usize] as u32;
                if stack.len() > 4096 { return None; }
            }
            stack.push(k as u8); first_b = k as u8;
        } else if code == dict_len && let Some(p) = prev {
            stack.push(first_b);
            let mut k = p;
            while k >= clear {
                stack.push(suffix[k as usize]); k = prefix[k as usize] as u32;
                if stack.len() > 4096 { return None; }
            }
            stack.push(k as u8); first_b = k as u8;
        } else { return None; }
        if out.len().checked_add(stack.len()).is_none_or(|n| n > max_out) { return None; }
        for &b in stack.iter().rev() { out.push(b); }
        if let Some(p) = prev && dict_len < 4096 {
            prefix[dict_len as usize] = p as u16;
            suffix[dict_len as usize] = first_b;
            dict_len += 1;
            if dict_len == (1u32 << cs) && cs < 12 { cs += 1; }
        }
        prev = Some(code);
    }
    None
}

fn gif_lzw_encode(min_cs: u8, pixels: &[u8]) -> Option<Vec<u8>> {
    if !(2..=8).contains(&min_cs) { return None; }
    let (clear, eoi) = (1u32 << min_cs, (1u32 << min_cs) + 1);
    let (mut cs, mut dict_len) = ((min_cs as u32) + 1, eoi + 1);
    let mut table: HashMap<(u16, u8), u16> = HashMap::with_capacity(4096);
    let mut out = Vec::with_capacity(pixels.len() / 2 + 16);
    let (mut bit_buf, mut bit_cnt) = (0u64, 0u32);
    let emit = |c: u32, w: u32, buf: &mut u64, cnt: &mut u32, dst: &mut Vec<u8>| {
        *buf |= (c as u64) << *cnt; *cnt += w;
        while *cnt >= 8 { dst.push(*buf as u8); *buf >>= 8; *cnt -= 8; }
    };
    emit(clear, cs, &mut bit_buf, &mut bit_cnt, &mut out);
    if pixels.is_empty() {
        emit(eoi, cs, &mut bit_buf, &mut bit_cnt, &mut out);
        if bit_cnt > 0 { out.push(bit_buf as u8); }
        return Some(out);
    }
    let mut prefix = pixels[0] as u16;
    for &b in &pixels[1..] {
        if let Some(&next) = table.get(&(prefix, b)) {
            prefix = next;
        } else {
            emit(prefix as u32, cs, &mut bit_buf, &mut bit_cnt, &mut out);
            if dict_len < 4096 {
                table.insert((prefix, b), dict_len as u16);
                let old_len = dict_len;
                dict_len += 1;
                if old_len == (1u32 << cs) && cs < 12 { cs += 1; }
            } else {
                emit(clear, cs, &mut bit_buf, &mut bit_cnt, &mut out);
                table.clear(); cs = (min_cs as u32) + 1; dict_len = eoi + 1;
            }
            prefix = b as u16;
        }
    }
    emit(prefix as u32, cs, &mut bit_buf, &mut bit_cnt, &mut out);
    emit(eoi, cs, &mut bit_buf, &mut bit_cnt, &mut out);
    if bit_cnt > 0 { out.push(bit_buf as u8); }
    Some(out)
}

fn try_gif_lift(gif: &[u8]) -> Option<Vec<u8>> {
    if gif.len() < 32 || (&gif[..6] != b"GIF87a" && &gif[..6] != b"GIF89a") { return None; }
    let packed = *gif.get(10)?;
    let mut p = 13usize;
    if (packed & 0x80) != 0 { p = p.checked_add(3 * (1usize << ((packed & 7) + 1)))?; }
    while p < gif.len() && *gif.get(p)? == 0x21 {
        p = p.checked_add(2)?;
        loop {
            let l = *gif.get(p)? as usize; p = p.checked_add(1)?;
            if l == 0 { break; }
            p = p.checked_add(l)?;
        }
    }
    if gif.get(p) != Some(&0x2C) || p.checked_add(11)? > gif.len() { return None; }
    let w = u16::from_le_bytes([*gif.get(p + 5)?, *gif.get(p + 6)?]) as usize;
    let h = u16::from_le_bytes([*gif.get(p + 7)?, *gif.get(p + 8)?]) as usize;
    let ip = *gif.get(p + 9)?;
    let npix = w.checked_mul(h)?;
    if (ip & 0x40) != 0 || npix == 0 || npix > MAX_GIF_PIXELS { return None; }
    p = p.checked_add(10)?;
    if (ip & 0x80) != 0 { p = p.checked_add(3 * (1usize << ((ip & 7) + 1)))?; }
    let min_cs = *gif.get(p)?;
    let hdr_end = p.checked_add(1)?;
    let (mut q, mut lzw_raw, mut sub_lens) = (hdr_end, Vec::new(), Vec::new());
    while q < gif.len() {
        let l = *gif.get(q)? as usize; q = q.checked_add(1)?;
        if l == 0 { break; }
        let end = q.checked_add(l)?;
        lzw_raw.extend_from_slice(gif.get(q..end)?);
        sub_lens.push(l as u8); q = end;
    }
    let tail = gif.get(q..)?;
    let pixels = gif_lzw_decode(min_cs, &lzw_raw, npix)?;
    if pixels.len() != npix || gif_lzw_encode(min_cs, &pixels)? != lzw_raw { return None; }
    // Bijective 3-neighbor 2D palette-match rank + 0x00 zero-RLE (GF2).
    let mut ranked = Vec::with_capacity(npix);
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let a = if x > 0 { pixels[row + x - 1] } else { 0 };
            let b = if y > 0 { pixels[row - w + x] } else { a };
            let c = if x > 0 && y > 0 { pixels[row - w + x - 1] } else { b };
            let (mut preds, mut n_p) = ([0u8; 3], 0usize);
            for cand in [a, b, c] {
                if !preds[..n_p].contains(&cand) { preds[n_p] = cand; n_p += 1; }
            }
            let px = pixels[row + x];
            let code = if let Some(idx) = preds[..n_p].iter().position(|&q| q == px) {
                idx as u8
            } else {
                (n_p as u8) + px - preds[..n_p].iter().filter(|&&q| q < px).count() as u8
            };
            ranked.push(code);
        }
    }
    let (mut rle, mut ri) = (Vec::with_capacity(npix), 0usize);
    while ri < ranked.len() {
        if ranked[ri] == 0 {
            let mut run = 1usize;
            while ri + run < ranked.len() && ranked[ri + run] == 0 && run < 256 { run += 1; }
            rle.push(0); rle.push((run - 1) as u8); ri += run;
        } else { rle.push(ranked[ri]); ri += 1; }
    }
    let mut out = Vec::with_capacity(gif.len());
    out.extend_from_slice(b"GF2");
    out.push(min_cs);
    out.extend_from_slice(&(w as u16).to_le_bytes());
    out.extend_from_slice(&(h as u16).to_le_bytes());
    push_blob(&mut out, &gif[..hdr_end])?;
    push_blob(&mut out, &sub_lens)?;
    push_blob(&mut out, &rle)?;
    push_blob(&mut out, tail)?;
    Some(out)
}

fn gif_unlift(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 8 || &blob[..3] != b"GF2" { return Err("bad GF2".into()); }
    let min_cs = blob[3];
    let w = u16::from_le_bytes([blob[4], blob[5]]) as usize;
    let h = u16::from_le_bytes([blob[6], blob[7]]) as usize;
    let npix = w.checked_mul(h).ok_or("GF2 dim ovf")?;
    if npix == 0 || npix > MAX_GIF_PIXELS { return Err("GF2 dim bounds".into()); }
    let mut pos = 8usize;
    let hdr = pull_blob(blob, &mut pos)?;
    let sub_lens = pull_blob(blob, &mut pos)?;
    let rle = pull_blob(blob, &mut pos)?;
    let tail = pull_blob(blob, &mut pos)?;
    if pos != blob.len() { return Err("GF2 framing mismatch".into()); }
    let (mut ranked, mut rp) = (Vec::with_capacity(npix), 0usize);
    while rp < rle.len() {
        let b = rle[rp]; rp += 1;
        if b == 0 {
            let cnt = (*rle.get(rp).ok_or("GF2 rle eof")? as usize) + 1; rp += 1;
            if ranked.len().checked_add(cnt).is_none_or(|n| n > npix) { return Err("GF2 rle ovf".into()); }
            ranked.resize(ranked.len() + cnt, 0);
        } else {
            if ranked.len() >= npix { return Err("GF2 pix ovf".into()); }
            ranked.push(b);
        }
    }
    if ranked.len() != npix { return Err("GF2 dim mismatch".into()); }
    let mut pixels = vec![0u8; npix];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let a = if x > 0 { pixels[row + x - 1] } else { 0 };
            let b = if y > 0 { pixels[row - w + x] } else { a };
            let c = if x > 0 && y > 0 { pixels[row - w + x - 1] } else { b };
            let (mut preds, mut n_p) = ([0u8; 3], 0usize);
            for cand in [a, b, c] {
                if !preds[..n_p].contains(&cand) { preds[n_p] = cand; n_p += 1; }
            }
            let code = ranked[row + x];
            pixels[row + x] = if (code as usize) < n_p {
                preds[code as usize]
            } else {
                let mut r = code - n_p as u8;
                let mut sorted = [0u8; 3];
                sorted[..n_p].copy_from_slice(&preds[..n_p]);
                sorted[..n_p].sort_unstable();
                for &q in &sorted[..n_p] { if q <= r { r += 1; } }
                r
            };
        }
    }
    let lzw = gif_lzw_encode(min_cs, &pixels).ok_or("GF2 lzw enc fail")?;
    let total = hdr.len().checked_add(lzw.len()).and_then(|v| v.checked_add(sub_lens.len()))
        .and_then(|v| v.checked_add(tail.len())).and_then(|v| v.checked_add(1)).ok_or("GF2 out ovf")?;
    if total > max_out { return Err("GF2 output budget".into()); }
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(hdr);
    let mut lp = 0usize;
    for &sl in sub_lens {
        let l = sl as usize;
        let end = lp.checked_add(l).ok_or("GF2 sub ovf")?;
        out.push(sl);
        out.extend_from_slice(lzw.get(lp..end).ok_or("GF2 sub eof")?);
        lp = end;
    }
    if lp != lzw.len() { return Err("GF2 lzw len mismatch".into()); }
    out.push(0); out.extend_from_slice(tail);
    Ok(out)
}

fn norm_crlf(b: &[u8]) -> (bool, Vec<u8>) {
    let (mut lf, mut crlf) = (0usize, 0usize);
    for i in 0..b.len() { if b[i] == b'\n' { lf += 1; if i > 0 && b[i - 1] == b'\r' { crlf += 1; } } }
    if lf < 50 || crlf * 100 < lf * 90 { return (false, b.to_vec()); }
    let (mut out, mut i) = (Vec::with_capacity(b.len() - crlf), 0usize);
    while i < b.len() {
        if b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n' { out.push(b'\n'); i += 2; continue; }
        let ch = b[i];
        if ch == 0x1A { out.push(0x1A); out.push(0); }
        else if ch == b'\r' { out.push(0x1A); out.push(1); }
        else if ch == b'\n' { out.push(0x1A); out.push(2); }
        else { out.push(ch); }
        i += 1;
    }
    (true, out)
}

fn unnorm_crlf(b: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    let (mut out, mut i) = (Vec::with_capacity(b.len().min(max_out)), 0usize);
    while i < b.len() {
        let ch = b[i]; i += 1;
        if ch == 0x1A {
            let e = *b.get(i).ok_or("CRLF esc eof")?; i += 1;
            let lit = match e { 0 => 0x1A, 1 => b'\r', 2 => b'\n', _ => return Err("bad CRLF esc".into()) };
            if out.len() >= max_out { return Err("CRLF output budget".into()); }
            out.push(lit);
        } else if ch == b'\n' {
            if out.len().checked_add(2).is_none_or(|n| n > max_out) { return Err("CRLF output budget".into()); }
            out.extend_from_slice(b"\r\n");
        } else {
            if out.len() >= max_out { return Err("CRLF output budget".into()); }
            out.push(ch);
        }
    }
    Ok(out)
}

/// Strictly bijective TGR2/GF2 encoder for POSIX ustar archives.
pub fn tgr2_encode(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 1024 || data.get(257..262) != Some(b"ustar") { return None; }
    let (mut off, mut headers, mut members) = (0usize, Vec::<&[u8]>::new(), Vec::<(usize, usize, u8, Vec<u8>)>::new());
    while let Some(hdr) = data.get(off..off.checked_add(512)?) {
        if hdr.iter().all(|&b| b == 0) { break; }
        if &hdr[257..262] != b"ustar" { return None; }
        let sz = parse_octal(&hdr[124..136])?;
        let p_start = off.checked_add(512)?;
        let p_end = p_start.checked_add(sz)?;
        let padded = sz.checked_add(511)? & !511;
        let next = p_start.checked_add(padded)?;
        let payload = data.get(p_start..p_end)?;
        if next > data.len() { return None; }
        let name = cstr_bytes(&hdr[0..100]);
        members.push((p_start, sz, classify_6(name, payload), ext_of(name)));
        headers.push(hdr); off = next;
    }
    let n = headers.len();
    if n < 4 { return None; }
    let trailer = data.get(off..)?;
    let mut hdr_trans = Vec::with_capacity(n * 512);
    for col in 0..512 { for h in &headers { hdr_trans.push(h[col]); } }

    let mut seen: HashMap<(u64, u64, usize), Vec<usize>> = HashMap::new();
    let (mut dup_of, mut unique_idxs) = (vec![-1i32; n], Vec::new());
    for (i, &(ps, sz, _, _)) in members.iter().enumerate() {
        if sz == 0 { continue; }
        let pay = &data[ps..ps + sz];
        let key = (xxh64(pay, 0), xxh64(pay, DUP_SEED2), sz);
        let bucket = seen.entry(key).or_default();
        if let Some(&orig_i) = bucket.iter().find(|&&j| &data[members[j].0..members[j].0 + members[j].1] == pay) {
            dup_of[i] = orig_i as i32;
        } else { bucket.push(i); unique_idxs.push(i); }
    }
    unique_idxs.sort_by(|&a, &b| {
        members[a].2.cmp(&members[b].2).then_with(|| members[a].3.cmp(&members[b].3))
            .then_with(|| cstr_bytes(&headers[a][0..100]).cmp(cstr_bytes(&headers[b][0..100])))
    });
    let (mut pad_flags, mut raw_pads) = (vec![0u8; n], Vec::new());
    for (i, &(ps, sz, _, _)) in members.iter().enumerate() {
        let padded = (sz + 511) & !511;
        let pad = &data[ps + sz..ps + padded];
        if !pad.iter().all(|&b| b == 0) { pad_flags[i] = 1; raw_pads.extend_from_slice(pad); }
    }
    let mut order_meta = Vec::new();
    let mut g_bufs: [Vec<u8>; 6] = std::array::from_fn(|_| Vec::new());
    for &idx in &unique_idxs {
        let (ps, sz, grp, _) = members[idx];
        let pay = &data[ps..ps + sz];
        let (xform, xbuf) = if grp == 4 {
            try_gif_lift(pay).map_or_else(|| (0u8, pay.to_vec()), |g2| (1u8, g2))
        } else if grp == 2 {
            let (flag, b) = norm_crlf(pay); (u8::from(flag) * 2, b)
        } else { (0u8, pay.to_vec()) };
        put_u32v(&mut order_meta, idx as u32);
        order_meta.push(grp); order_meta.push(xform);
        put_u32v(&mut order_meta, u32::try_from(xbuf.len()).ok()?);
        g_bufs[grp as usize].extend_from_slice(&xbuf);
    }
    let mut g1_sgm = 0u8;
    if g_bufs[1].len() >= 16_384 && let Some(s) = sgm_encode(&g_bufs[1]) && s.len() < g_bufs[1].len() {
        g_bufs[1] = s; g1_sgm = 1;
    }
    let mut dup_blob = Vec::with_capacity(n * 2);
    for &d in &dup_of { put_u32v(&mut dup_blob, if d < 0 { 0 } else { (d as u32) + 1 }); }

    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(b"TGR2");
    out.extend_from_slice(&u32::try_from(data.len()).ok()?.to_le_bytes());
    out.extend_from_slice(&u32::try_from(n).ok()?.to_le_bytes());
    out.extend_from_slice(&u32::try_from(unique_idxs.len()).ok()?.to_le_bytes());
    out.push(g1_sgm);
    push_blob(&mut out, &hdr_trans)?; push_blob(&mut out, &dup_blob)?;
    push_blob(&mut out, &pad_flags)?; push_blob(&mut out, &raw_pads)?;
    push_blob(&mut out, &order_meta)?;
    for g in &g_bufs { push_blob(&mut out, g)?; }
    push_blob(&mut out, trailer)?;
    Some(out)
}

/// Strictly bounded inverse of `tgr2_encode` (`TGR2` / `GF2`).
pub fn tgr2_decode(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 17 || &blob[..4] != b"TGR2" { return Err("bad TGR2 magic".into()); }
    let orig_len = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]) as usize;
    let n = u32::from_le_bytes([blob[8], blob[9], blob[10], blob[11]]) as usize;
    let n_uniq = u32::from_le_bytes([blob[12], blob[13], blob[14], blob[15]]) as usize;
    let g1_sgm = blob[16] != 0;
    if orig_len > max_out || n > max_out / 512 + 1 || n_uniq > n { return Err("TGR2 header bounds".into()); }
    let hdr_bytes = n.checked_mul(512).ok_or("TGR2 hdr ovf")?;
    let mut pos = 17usize;
    let hdr_trans = pull_blob(blob, &mut pos)?;
    let dup_blob = pull_blob(blob, &mut pos)?;
    let pad_flags = pull_blob(blob, &mut pos)?;
    let raw_pads = pull_blob(blob, &mut pos)?;
    let order_meta = pull_blob(blob, &mut pos)?;
    let mut g_slices: [Vec<u8>; 6] = std::array::from_fn(|_| Vec::new());
    for g in &mut g_slices { *g = pull_blob(blob, &mut pos)?.to_vec(); }
    let trailer = pull_blob(blob, &mut pos)?;
    if pos != blob.len() || hdr_trans.len() != hdr_bytes || pad_flags.len() != n {
        return Err("TGR2 framing mismatch".into());
    }
    if g1_sgm { g_slices[1] = sgm_decode(&g_slices[1], orig_len)?; }
    let mut headers = vec![[0u8; 512]; n];
    #[allow(clippy::needless_range_loop)]
    for col in 0..512 {
        let base = col * n;
        for i in 0..n { headers[i][col] = hdr_trans[base + i]; }
    }
    let (mut dup_of, mut pd) = (vec![-1i32; n], 0usize);
    for (i, d) in dup_of.iter_mut().enumerate() {
        let v = get_u32v(dup_blob, &mut pd)?;
        if v > 0 {
            let target = (v - 1) as usize;
            if target >= i { return Err("TGR2 invalid dup ref".into()); }
            *d = target as i32;
        }
    }
    let mut payloads: Vec<Vec<u8>> = vec![Vec::new(); n];
    let (mut pm, mut g_pos) = (0usize, [0usize; 6]);
    for _ in 0..n_uniq {
        let idx = get_u32v(order_meta, &mut pm)? as usize;
        let grp = *order_meta.get(pm).ok_or("TGR2 grp eof")? as usize; pm += 1;
        let xform = *order_meta.get(pm).ok_or("TGR2 xform eof")?; pm += 1;
        let len = get_u32v(order_meta, &mut pm)? as usize;
        if idx >= n || grp >= 6 { return Err("TGR2 meta bounds".into()); }
        let end = g_pos[grp].checked_add(len).ok_or("TGR2 g ovf")?;
        let raw = g_slices[grp].get(g_pos[grp]..end).ok_or("TGR2 g slice eof")?;
        g_pos[grp] = end;
        payloads[idx] = match xform {
            1 => gif_unlift(raw, orig_len)?,
            2 => unnorm_crlf(raw, orig_len)?,
            0 => raw.to_vec(),
            _ => return Err("TGR2 bad xform".into()),
        };
    }
    let (mut out, mut pp) = (Vec::with_capacity(orig_len), 0usize);
    for i in 0..n {
        let hdr = &headers[i];
        if out.len().checked_add(512).is_none_or(|v| v > orig_len) { return Err("TGR2 out ovf".into()); }
        out.extend_from_slice(hdr);
        let sz = parse_octal(&hdr[124..136]).ok_or("TGR2 bad size")?;
        let pay = if dup_of[i] >= 0 { &payloads[dup_of[i] as usize] } else { &payloads[i] };
        if pay.len() != sz || out.len().checked_add(sz).is_none_or(|v| v > orig_len) {
            return Err("TGR2 member len mismatch".into());
        }
        out.extend_from_slice(pay);
        let padded = sz.checked_add(511).ok_or("TGR2 pad ovf")? & !511;
        let pad_len = padded - sz;
        if out.len().checked_add(pad_len).is_none_or(|v| v > orig_len) { return Err("TGR2 pad out ovf".into()); }
        if pad_flags[i] != 0 {
            let pe = pp.checked_add(pad_len).ok_or("TGR2 pad ovf")?;
            out.extend_from_slice(raw_pads.get(pp..pe).ok_or("TGR2 pad eof")?); pp = pe;
        } else { out.resize(out.len() + pad_len, 0); }
    }
    if out.len().checked_add(trailer.len()) != Some(orig_len) { return Err("TGR2 len mismatch".into()); }
    out.extend_from_slice(trailer);
    Ok(out)
}

