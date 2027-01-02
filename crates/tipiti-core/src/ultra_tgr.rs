// Reversible POSIX ustar TAR type-grouping preprocessor (TGR1, raw groups only).
// Groups member payloads by type while preserving exact headers, padding, and order.

const N_GROUPS: usize = 4;

fn read_u32_le(b: &[u8], o: usize) -> Result<u32, String> {
    let s = b.get(o..o + 4).ok_or("TGR1 truncated u32")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64_le(b: &[u8], o: usize) -> Result<u64, String> {
    let s = b.get(o..o + 8).ok_or("TGR1 truncated u64")?;
    Ok(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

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

fn classify_member(name: &[u8], payload: &[u8]) -> u8 {
    let lower: Vec<u8> = name.iter().map(|b| b.to_ascii_lowercase()).collect();
    if let Some(dot) = lower.iter().rposition(|&b| b == b'.') {
        let ext = &lower[dot + 1..];
        if matches!(
            ext,
            b"c" | b"h" | b"cc" | b"cpp" | b"hpp" | b"rs" | b"go" | b"py" | b"pl" | b"pm"
                | b"sh" | b"js" | b"ts" | b"java" | b"s" | b"asm" | b"mk" | b"m4" | b"in"
                | b"ac" | b"awk" | b"y" | b"l" | b"def" | b"spec" | b"patch" | b"diff"
        ) {
            return 0;
        }
        if matches!(
            ext,
            b"xml" | b"html" | b"htm" | b"xhtml" | b"sgml" | b"svg" | b"xsl" | b"dtd" | b"json" | b"yaml" | b"yml"
        ) {
            return 1;
        }
        if matches!(
            ext,
            b"txt" | b"md" | b"rst" | b"doc" | b"man" | b"1" | b"2" | b"3" | b"5" | b"7" | b"8"
                | b"tex" | b"po" | b"pot" | b"csv" | b"log"
        ) {
            return 2;
        }
        if matches!(
            ext,
            b"gif" | b"png" | b"jpg" | b"jpeg" | b"bmp" | b"ico" | b"pdf" | b"o" | b"a" | b"so" | b"bin" | b"dat" | b"db"
        ) {
            return 3;
        }
    }
    if payload.is_empty() { return 2; }
    let sample = &payload[..payload.len().min(1024)];
    let mut printable = 0usize;
    let mut angle = 0usize;
    for &b in sample {
        if (0x20..=0x7E).contains(&b) || b == b'\n' || b == b'\r' || b == b'\t' {
            printable += 1;
            if b == b'<' || b == b'>' { angle += 1; }
        }
    }
    if printable * 100 >= sample.len() * 90 {
        if angle * 20 >= sample.len() { 1 } else { 2 }
    } else {
        3
    }
}

fn is_zero_block(blk: &[u8]) -> bool {
    blk.iter().all(|&b| b == 0)
}

/// Encodes a POSIX ustar TAR into a bijective raw TGR1 stream (requires >= 4 members).
pub fn tar_group_encode(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 1024 || &data[257..262] != b"ustar" { return None; }
    let mut off = 0usize;
    let mut headers: Vec<&[u8]> = Vec::new();
    let mut payloads: Vec<(usize, u8)> = Vec::new();
    let mut sizes: Vec<usize> = Vec::new();

    while off + 512 <= data.len() {
        let hdr = &data[off..off + 512];
        if is_zero_block(hdr) { break; }
        if &hdr[257..262] != b"ustar" { return None; }
        let sz = parse_octal(&hdr[124..136])?;
        let p_start = off + 512;
        let p_end = p_start.checked_add(sz)?;
        let padded = sz.checked_add(511)? & !511;
        let next = p_start.checked_add(padded)?;
        if next > data.len() || p_end > data.len() { return None; }
        let name = cstr_bytes(&hdr[0..100]);
        let g = classify_member(name, &data[p_start..p_end]);
        headers.push(hdr);
        payloads.push((p_start, g));
        sizes.push(sz);
        off = next;
    }
    if headers.len() < 4 { return None; }
    let tail = &data[off..];
    let n_mem = headers.len();
    let n_mem_u32 = u32::try_from(n_mem).ok()?;
    let tail_u32 = u32::try_from(tail.len()).ok()?;

    let mut group_raw: [Vec<u8>; N_GROUPS] = std::array::from_fn(|_| Vec::new());
    for i in 0..n_mem {
        let (ps, g) = payloads[i];
        let padded = sizes[i].checked_add(511)? & !511;
        group_raw[g as usize].extend_from_slice(&data[ps..ps + padded]);
    }

    let mut out = Vec::with_capacity(data.len().saturating_add(1024));
    out.extend_from_slice(b"TGR1");
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    out.extend_from_slice(&n_mem_u32.to_le_bytes());
    out.extend_from_slice(&tail_u32.to_le_bytes());
    out.push(N_GROUPS as u8);
    for hdr in &headers { out.extend_from_slice(hdr); }
    for i in 0..n_mem {
        let sz_u32 = u32::try_from(sizes[i]).ok()?;
        out.extend_from_slice(&(i as u32).to_le_bytes());
        out.extend_from_slice(&sz_u32.to_le_bytes());
        out.push(payloads[i].1);
    }
    for raw in &group_raw {
        out.push(0u8);
        out.extend_from_slice(&(raw.len() as u64).to_le_bytes());
        out.extend_from_slice(raw);
    }
    out.extend_from_slice(tail);
    Some(out)
}

/// Strictly bounded bijective inverse of `tar_group_encode` (raw flag 0 only).
pub fn tar_group_decode(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 21 || &blob[..4] != b"TGR1" { return Err("bad TGR1 magic".into()); }
    let orig_len_u64 = read_u64_le(blob, 4)?;
    let orig_len = usize::try_from(orig_len_u64).map_err(|_| "TGR1 orig_len overflow")?;
    if orig_len > max_out { return Err("TGR1 exceeds output budget".into()); }
    let n_mem = read_u32_le(blob, 12)? as usize;
    let tail_len = read_u32_le(blob, 16)? as usize;
    let n_grp = blob[20] as usize;
    if n_grp != N_GROUPS { return Err("TGR1 bad group count".into()); }

    let mut cur = 21usize;
    let hdr_bytes = n_mem.checked_mul(512).ok_or("TGR1 hdr overflow")?;
    let hdr_end = cur.checked_add(hdr_bytes).ok_or("TGR1 hdr bounds")?;
    let hdrs = blob.get(cur..hdr_end).ok_or("TGR1 truncated headers")?;
    cur = hdr_end;

    let meta_bytes = n_mem.checked_mul(9).ok_or("TGR1 meta overflow")?;
    let meta_end = cur.checked_add(meta_bytes).ok_or("TGR1 meta bounds")?;
    if meta_end > blob.len() { return Err("TGR1 truncated meta".into()); }
    let mut meta: Vec<(usize, usize)> = Vec::with_capacity(n_mem);
    for i in 0..n_mem {
        let p = cur.checked_add(i.checked_mul(9).ok_or("TGR1 meta overflow")?).ok_or("TGR1 meta overflow")?;
        let oi = read_u32_le(blob, p)? as usize;
        let sz = read_u32_le(blob, p + 4)? as usize;
        let g = *blob.get(p + 8).ok_or("TGR1 truncated meta")? as usize;
        if oi != i || g >= N_GROUPS { return Err("TGR1 corrupt meta".into()); }
        meta.push((sz, g));
    }
    cur = meta_end;

    let mut group_raw: Vec<&[u8]> = Vec::with_capacity(N_GROUPS);
    for _ in 0..N_GROUPS {
        let flag = *blob.get(cur).ok_or("TGR1 truncated group hdr")?;
        if flag != 0 { return Err("TGR1 unsupported group flag".into()); }
        let gl_u64 = read_u64_le(blob, cur + 1)?;
        let gl = usize::try_from(gl_u64).map_err(|_| "TGR1 group len overflow")?;
        cur = cur.checked_add(9).ok_or("TGR1 group hdr overflow")?;
        let g_end = cur.checked_add(gl).ok_or("TGR1 group overflow")?;
        let data_g = blob.get(cur..g_end).ok_or("TGR1 truncated group data")?;
        cur = g_end;
        group_raw.push(data_g);
    }

    if cur.checked_add(tail_len) != Some(blob.len()) { return Err("TGR1 tail mismatch".into()); }
    let tail = &blob[cur..];

    let mut grp_pos = [0usize; N_GROUPS];
    let mut out = Vec::with_capacity(orig_len);
    for (i, &(sz, g)) in meta.iter().enumerate() {
        let h_start = i.checked_mul(512).ok_or("TGR1 hdr idx overflow")?;
        let h_end = h_start.checked_add(512).ok_or("TGR1 hdr idx overflow")?;
        out.extend_from_slice(hdrs.get(h_start..h_end).ok_or("TGR1 hdr slice")?);
        let padded = sz.checked_add(511).ok_or("TGR1 payload pad overflow")? & !511;
        let gp = grp_pos[g];
        let ge = gp.checked_add(padded).ok_or("TGR1 payload overflow")?;
        let slice = group_raw[g].get(gp..ge).ok_or("TGR1 payload underrun")?;
        if out.len().checked_add(slice.len()).is_none_or(|n| n > orig_len) {
            return Err("TGR1 length overflow".into());
        }
        out.extend_from_slice(slice);
        grp_pos[g] = ge;
    }
    for g in 0..N_GROUPS {
        if grp_pos[g] != group_raw[g].len() { return Err("TGR1 leftover group bytes".into()); }
    }
    if out.len().checked_add(tail.len()) != Some(orig_len) { return Err("TGR1 length mismatch".into()); }
    out.extend_from_slice(tail);
    Ok(out)
}

