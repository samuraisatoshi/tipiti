// Pure-integer bijective PIL2 mode-0 PE32 pointer-lattice + parse-invariant x86-32 E8/E9 lift.
// Relocates HIGHLOW pointers (vtable +4 delta, else ImageBase delta) without hoist or Jcc lift.

#[derive(Clone, Copy)]
struct Sec { vrva: u32, vsz: u32, rptr: u32, rsz: u32, chars: u32 }

fn rd_u16(d: &[u8], off: usize) -> Option<u16> {
    let b = d.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn rd_u32(d: &[u8], off: usize) -> Option<u32> {
    let b = d.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn rva2off(secs: &[Sec], rva: u32, file_len: usize) -> Option<usize> {
    for s in secs {
        let span = s.vsz.max(s.rsz);
        if rva >= s.vrva && rva < s.vrva.saturating_add(span) {
            let off = s.rptr.checked_add(rva - s.vrva)? as usize;
            if off.checked_add(4)? <= file_len { return Some(off); }
        }
    }
    None
}

fn parse_pe32(d: &[u8]) -> Option<(u32, Vec<Sec>, usize, usize)> {
    if d.len() < 0x100 || d.get(0..2)? != b"MZ" { return None; }
    let pe = rd_u32(d, 0x3C)? as usize;
    if pe.checked_add(24 + 96 + 48)? > d.len() || d.get(pe..pe + 4)? != b"PE\0\0" { return None; }
    let (mach, nsec, optsz) = (rd_u16(d, pe + 4)?, rd_u16(d, pe + 6)? as usize, rd_u16(d, pe + 20)? as usize);
    if mach != 0x14C || nsec == 0 || nsec > 64 { return None; }
    let opt = pe + 24;
    if rd_u16(d, opt)? != 0x10B || optsz < 144 { return None; }
    let img_base = rd_u32(d, opt + 28)?;
    let reloc_rva = rd_u32(d, opt + 96 + 40)?;
    let reloc_sz = rd_u32(d, opt + 96 + 44)? as usize;
    let sec_off = opt.checked_add(optsz)?;
    if sec_off.checked_add(nsec.checked_mul(40)?)? > d.len() { return None; }
    let mut secs = Vec::with_capacity(nsec);
    for i in 0..nsec {
        let o = sec_off + i * 40;
        secs.push(Sec {
            vsz: rd_u32(d, o + 8)?, vrva: rd_u32(d, o + 12)?,
            rsz: rd_u32(d, o + 16)?, rptr: rd_u32(d, o + 20)?, chars: rd_u32(d, o + 36)?,
        });
    }
    let reloc_off = rva2off(&secs, reloc_rva, d.len())?;
    if reloc_off.checked_add(reloc_sz)? > d.len() { return None; }
    Some((img_base, secs, reloc_off, reloc_sz))
}

fn collect_relocs(d: &[u8], secs: &[Sec], roff: usize, rsz: usize) -> Vec<usize> {
    let mut raw = Vec::new();
    let (mut pos, end) = (roff, roff.saturating_add(rsz));
    while pos + 8 <= end {
        let (Some(page_rva), Some(blk_sz_u)) = (rd_u32(d, pos), rd_u32(d, pos + 4)) else { break; };
        let blk_sz = blk_sz_u as usize;
        if blk_sz < 8 || pos.checked_add(blk_sz).is_none_or(|e| e > end) { break; }
        let cnt = (blk_sz - 8) / 2;
        for k in 0..cnt {
            let Some(e) = rd_u16(d, pos + 8 + k * 2) else { break; };
            if (e >> 12) == 3
                && let Some(fo) = rva2off(secs, page_rva.wrapping_add(u32::from(e & 0xFFF)), d.len())
                && (fo < roff || fo >= end)
            { raw.push(fo); }
        }
        pos += blk_sz;
    }
    raw.sort_unstable();
    let mut clean = Vec::with_capacity(raw.len());
    for o in raw {
        if clean.last().is_none_or(|&prev: &usize| o >= prev.saturating_add(4)) { clean.push(o); }
    }
    clean
}

fn modrm_len(buf: &[u8], p: usize, a16: bool) -> Option<usize> {
    let m = *buf.get(p)?;
    let (md, rm) = (m >> 6, m & 7);
    if md == 3 { return Some(1); }
    if a16 { return Some(match md { 0 => if rm == 6 { 3 } else { 1 }, 1 => 2, _ => 3 }); }
    let (mut l, mut base) = (1usize, rm);
    if rm == 4 { let sib = *buf.get(p + 1)?; l += 1; base = sib & 7; }
    l += match md { 0 => if base == 5 { 4 } else { 0 }, 1 => 1, _ => 4 };
    Some(l)
}

fn x86_decode_len(buf: &[u8]) -> (usize, Option<usize>) {
    let (mut p, mut o16, mut a16) = (0usize, false, false);
    while p < buf.len() && p < 4 {
        match buf[p] {
            0x66 => { o16 = true; p += 1; }
            0x67 => { a16 = true; p += 1; }
            0xF0 | 0xF2 | 0xF3 | 0x2E | 0x36 | 0x3E | 0x26 | 0x64 | 0x65 => p += 1,
            _ => break,
        }
    }
    let Some(&op) = buf.get(p) else { return (1, None); };
    p += 1;
    let imm_sz = if o16 { 2 } else { 4 };
    if op == 0x0F {
        let Some(&op2) = buf.get(p) else { return (1, None); };
        p += 1;
        if (0x80..=0x8F).contains(&op2) && !o16 {
            return if p + 4 <= buf.len() { (p + 4, Some(p)) } else { (1, None) };
        }
        let ml = match op2 {
            0x10..=0x17 | 0x1F | 0x28..=0x2F | 0x40..=0x4F | 0x50..=0x6F | 0x7E..=0x7F
            | 0x90..=0x9F | 0xA3 | 0xA5 | 0xAB | 0xAD | 0xAF | 0xB0..=0xB7 | 0xBC..=0xBF
            | 0xC0..=0xC1 | 0xC3 | 0xD0..=0xFF => modrm_len(buf, p, a16),
            0x70..=0x73 | 0xA4 | 0xAC | 0xBA | 0xC2 | 0xC4..=0xC6 => modrm_len(buf, p, a16).map(|l| l + 1),
            0x05..=0x09 | 0x0B | 0x31 | 0x77 | 0xA0..=0xA2 | 0xA8..=0xAA | 0xC8..=0xCF => Some(0),
            _ => return (1, None),
        };
        return match ml { Some(l) if p + l <= buf.len() => (p + l, None), _ => (1, None) };
    }
    if (op == 0xE8 || op == 0xE9) && !o16 {
        return if p + 4 <= buf.len() { (p + 4, Some(p)) } else { (1, None) };
    }
    let extra = match op {
        0x00..=0x03 | 0x08..=0x0B | 0x10..=0x13 | 0x18..=0x1B | 0x20..=0x23 | 0x28..=0x2B
        | 0x30..=0x33 | 0x38..=0x3B | 0x63 | 0x84..=0x8B | 0x8D | 0x8F | 0xC4..=0xC5
        | 0xD0..=0xD3 | 0xD8..=0xDF | 0xFE..=0xFF => modrm_len(buf, p, a16),
        0x80 | 0x82..=0x83 | 0xC0..=0xC1 | 0xC6 | 0x6B => modrm_len(buf, p, a16).map(|l| l + 1),
        0x69 | 0x81 | 0xC7 => modrm_len(buf, p, a16).map(|l| l + imm_sz),
        0xF6 => buf.get(p).and_then(|&m| modrm_len(buf, p, a16).map(|l| l + usize::from((m >> 3) & 7 < 2))),
        0xF7 => buf.get(p).and_then(|&m| modrm_len(buf, p, a16).map(|l| l + if (m >> 3) & 7 < 2 { imm_sz } else { 0 })),
        0x04 | 0x0C | 0x14 | 0x1C | 0x24 | 0x2C | 0x34 | 0x3C | 0x6A | 0x70..=0x7F
        | 0xA8 | 0xB0..=0xB7 | 0xCD | 0xE0..=0xE7 | 0xEB => Some(1),
        0xC2 | 0xCA => Some(2), 0xC8 => Some(3),
        0x05 | 0x0D | 0x15 | 0x1D | 0x25 | 0x2D | 0x35 | 0x3D | 0x68 | 0xA9 | 0xB8..=0xBF => Some(imm_sz),
        0xA0..=0xA3 => Some(if a16 { 2 } else { 4 }),
        0x40..=0x5F | 0x90..=0x9F | 0xA4..=0xA7 | 0xAA..=0xAF | 0xC3 | 0xC9 | 0xCB | 0xCC
        | 0xF4..=0xF5 | 0xF8..=0xFD => Some(0),
        _ => return (1, None),
    };
    match extra { Some(l) if p + l <= buf.len() => (p + l, None), _ => (1, None) }
}

fn overlaps_reloc(relocs: &[usize], off: usize) -> bool {
    let idx = relocs.partition_point(|&r| r.saturating_add(4) <= off);
    idx < relocs.len() && relocs[idx] < off.saturating_add(4)
}

fn apply_e8e9(work: &mut [u8], secs: &[Sec], relocs: &[usize], encode: bool) {
    for s in secs {
        if (s.chars & 0x2000_0000) == 0 { continue; }
        let start = (s.rptr as usize).min(work.len());
        let end = start.saturating_add(s.rsz as usize).min(work.len());
        let mut p = start;
        while p < end {
            let (len, rel_opt) = x86_decode_len(&work[p..end]);
            if let Some(ro) = rel_opt && ro == 1 && (work[p] == 0xE8 || work[p] == 0xE9) {
                let fo = p + ro;
                if fo + 4 <= end && !overlaps_reloc(relocs, fo) {
                    let rva_end = s.vrva.wrapping_add((fo - start + 4) as u32);
                    let v = u32::from_le_bytes([work[fo], work[fo + 1], work[fo + 2], work[fo + 3]]);
                    let nv = if encode { v.wrapping_add(rva_end) } else { v.wrapping_sub(rva_end) };
                    work[fo..fo + 4].copy_from_slice(&nv.to_le_bytes());
                }
            }
            p += len.max(1);
        }
    }
}

/// Strictly bijective PIL2 mode-0 encoder (pointer-lattice + parse-invariant E8/E9 lift).
pub fn pil_encode(data: &[u8]) -> Option<Vec<u8>> {
    let (img_base, secs, roff, rsz) = parse_pe32(data)?;
    if rsz == 0 { return None; }
    let relocs = collect_relocs(data, &secs, roff, rsz);
    if relocs.len() < 100 { return None; }
    let mut work = data.to_vec();
    apply_e8e9(&mut work, &secs, &relocs, true);
    for i in (0..relocs.len()).rev() {
        let fo = relocs[i];
        let v = rd_u32(&work, fo)?;
        let nv = if i > 0 && relocs[i] == relocs[i - 1] + 4 {
            v.wrapping_sub(rd_u32(&work, relocs[i - 1])?)
        } else {
            v.wrapping_sub(img_base)
        };
        work[fo..fo + 4].copy_from_slice(&nv.to_le_bytes());
    }
    let mut out = Vec::with_capacity(data.len() + 17);
    out.extend_from_slice(b"PIL2");
    out.push(0u8);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(roff as u32).to_le_bytes());
    out.extend_from_slice(&(rsz as u32).to_le_bytes());
    out.extend_from_slice(&work);
    Some(out)
}

/// Strictly bounded inverse of `pil_encode` (`PIL2` mode 0).
pub fn pil_decode(blob: &[u8], max_out: usize) -> Result<Vec<u8>, String> {
    if blob.len() < 17 || &blob[..4] != b"PIL2" { return Err("bad PIL2 magic".into()); }
    if blob[4] != 0 { return Err("unsupported PIL2 mode".into()); }
    let orig_len = rd_u32(blob, 5).ok_or("PIL2 orig_len")? as usize;
    let roff = rd_u32(blob, 9).ok_or("PIL2 roff")? as usize;
    let rsz = rd_u32(blob, 13).ok_or("PIL2 rsz")? as usize;
    if orig_len > max_out || blob.len() != orig_len.saturating_add(17)
        || roff.checked_add(rsz).is_none_or(|e| e > orig_len)
    { return Err("PIL2 bounds mismatch".into()); }
    let mut work = blob[17..].to_vec();
    let (img_base, secs, _, _) = parse_pe32(&work).ok_or("PIL2 bad PE")?;
    let relocs = collect_relocs(&work, &secs, roff, rsz);
    for i in 0..relocs.len() {
        let fo = relocs[i];
        let v = rd_u32(&work, fo).ok_or("PIL2 reloc oob")?;
        let nv = if i > 0 && relocs[i] == relocs[i - 1] + 4 {
            let vp = rd_u32(&work, relocs[i - 1]).ok_or("PIL2 prev reloc oob")?;
            v.wrapping_add(vp)
        } else {
            v.wrapping_add(img_base)
        };
        work[fo..fo + 4].copy_from_slice(&nv.to_le_bytes());
    }
    apply_e8e9(&mut work, &secs, &relocs, false);
    Ok(work)
}

