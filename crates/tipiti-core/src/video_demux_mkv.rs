// EBML/Matroska (MKV) uncompressed video track probe and cluster block span scanner.
use crate::avi_codec::{AviAudioMeta, AviGopSegment};
use crate::video_demux::{VideoContainer, VideoTrackMeta, fcc_to_pix, split_spans_into_gops};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

fn read_ebml_id(buf: &[u8], pos: usize) -> Option<(u64, usize)> {
    let first = *buf.get(pos)?;
    if first == 0 { return None; }
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || pos + len > buf.len() { return None; }
    let mut v = 0u64;
    for i in 0..len { v = (v << 8) | u64::from(buf[pos + i]); }
    Some((v, len))
}

fn read_ebml_size(buf: &[u8], pos: usize) -> Option<(u64, usize)> {
    let first = *buf.get(pos)?;
    if first == 0 { return None; }
    let len = first.leading_zeros() as usize + 1;
    if len > 8 || pos + len > buf.len() { return None; }
    let mask = if len == 8 { 0u8 } else { 0xFFu8 >> len };
    let mut v = u64::from(first & mask);
    for i in 1..len { v = (v << 8) | u64::from(buf[pos + i]); }
    Some((v, len))
}

fn read_ebml_uint(buf: &[u8]) -> u64 {
    buf.iter().fold(0u64, |a, &b| (a << 8) | u64::from(b))
}

fn parse_mkv_tracks(buf: &[u8]) -> Option<(VideoTrackMeta, u64, Option<u64>)> {
    let (mut vmeta, mut v_tnum, mut ameta, mut a_tnum, mut p) = (None, 0u64, None, None, 0usize);
    while p < buf.len() {
        let (id, il) = read_ebml_id(buf, p)?;
        let (sz, sl) = read_ebml_size(buf, p + il)?;
        let body = p + il + sl;
        let end = body.checked_add(sz as usize)?;
        if end > buf.len() { break; }
        if id == 0xAE {
            let (mut tnum, mut ttype, mut cid, mut cpriv) = (0u64, 0u64, Vec::new(), Vec::new());
            let (mut w, mut h, mut fcc, mut ach, mut abits, mut tp) = (0u32, 0u32, Vec::new(), 0u16, 0u16, body);
            while tp < end {
                let (tid, til) = read_ebml_id(buf, tp)?;
                let (tsz, tsl) = read_ebml_size(buf, tp + til)?;
                let tb = tp + til + tsl;
                let te = tb.checked_add(tsz as usize)?.min(end);
                match tid {
                    0xD7 => tnum = read_ebml_uint(&buf[tb..te]),
                    0x83 => ttype = read_ebml_uint(&buf[tb..te]),
                    0x86 => cid = buf[tb..te].to_vec(),
                    0x63A2 => cpriv = buf[tb..te].to_vec(),
                    0xE0 => {
                        let mut vp = tb;
                        while vp < te {
                            let (vid, vil) = read_ebml_id(buf, vp)?;
                            let (vsz, vsl) = read_ebml_size(buf, vp + vil)?;
                            let vb = vp + vil + vsl;
                            let ve = vb.checked_add(vsz as usize)?.min(te);
                            match vid {
                                0xB0 => w = read_ebml_uint(&buf[vb..ve]) as u32,
                                0xBA => h = read_ebml_uint(&buf[vb..ve]) as u32,
                                0x2EB524 => fcc = buf[vb..ve].to_vec(),
                                0x55B0 => {
                                    let mut cp = vb;
                                    while cp < ve {
                                        let (cid2, cil2) = read_ebml_id(buf, cp)?;
                                        let (csz2, csl2) = read_ebml_size(buf, cp + cil2)?;
                                        let cb = cp + cil2 + csl2;
                                        let ce = cb.checked_add(csz2 as usize)?.min(ve);
                                        if cid2 == 0x2EB524 { fcc = buf[cb..ce].to_vec(); }
                                        cp = ce;
                                    }
                                }
                                _ => {}
                            }
                            vp = ve;
                        }
                    }
                    0xE1 => {
                        let mut ap = tb;
                        while ap < te {
                            let (aid, ail) = read_ebml_id(buf, ap)?;
                            let (asz, asl) = read_ebml_size(buf, ap + ail)?;
                            let ab = ap + ail + asl;
                            let ae = ab.checked_add(asz as usize)?.min(te);
                            match aid {
                                0x9F => ach = read_ebml_uint(&buf[ab..ae]) as u16,
                                0x6264 => abits = read_ebml_uint(&buf[ab..ae]) as u16,
                                _ => {}
                            }
                            ap = ae;
                        }
                    }
                    _ => {}
                }
                tp = te;
            }
            if ttype == 1 && vmeta.is_none() {
                let parsed = if cid == b"V_UNCOMPRESSED" {
                    let raw_fcc = if fcc.len() >= 4 { &fcc[..4] } else if cpriv.len() >= 4 { &cpriv[..4] } else { return None; };
                    Some((raw_fcc, if raw_fcc == b"RGB " { 24 } else { 0 }))
                } else if cid == b"V_MS/VFW/FOURCC" && cpriv.len() >= 20 {
                    Some((&cpriv[16..20], u16::from_le_bytes([cpriv[14], cpriv[15]])))
                } else {
                    None
                };
                if let Some((raw_fcc, bc)) = parsed {
                    let pf = fcc_to_pix(raw_fcc, bc)?;
                    pf.frame_bytes(w as usize, h as usize)?;
                    vmeta = Some((pf, w, h));
                    v_tnum = tnum;
                }
            } else if ttype == 2 && cid == b"A_PCM/INT/LIT" && ameta.is_none() {
                let bps = match abits { 16 => 2u8, 24 => 3u8, _ => 0u8 };
                if (1..=8).contains(&ach) && bps != 0 {
                    ameta = Some(AviAudioMeta { channels: ach, bytes_per_sample: bps });
                    a_tnum = Some(tnum);
                }
            }
        }
        p = end;
    }
    let (pix_fmt, width, height) = vmeta?;
    Some((VideoTrackMeta { container: VideoContainer::Mkv, pix_fmt, width, height, audio: ameta }, v_tnum, a_tnum))
}

pub(crate) fn parse_mkv_prefix(head: &[u8]) -> Option<VideoTrackMeta> {
    let (ebml_id, il) = read_ebml_id(head, 0)?;
    if ebml_id != 0x1A45DFA3 { return None; }
    let (es, sl) = read_ebml_size(head, il)?;
    let mut p = il + sl + es as usize;
    if p >= head.len() { return None; }
    let (sid, sil) = read_ebml_id(head, p)?;
    if sid != 0x18538067 { return None; }
    let (_, ssl) = read_ebml_size(head, p + sil)?;
    p += sil + ssl;
    while p < head.len() {
        let (id, idl) = read_ebml_id(head, p)?;
        let (sz, szl) = read_ebml_size(head, p + idl)?;
        let body = p + idl + szl;
        let end = body.checked_add(sz as usize)?;
        if id == 0x1654AE6B && end <= head.len() {
            return parse_mkv_tracks(&head[body..end]).map(|(m, _, _)| m);
        }
        p = end;
    }
    None
}

fn read_file_ebml_hdr(file: &mut File, pos: u64, file_size: u64) -> Option<(u64, u64, u64)> {
    if pos >= file_size { return None; }
    let take = (file_size - pos).min(16) as usize;
    let mut b = vec![0u8; take];
    file.seek(SeekFrom::Start(pos)).ok()?;
    file.read_exact(&mut b).ok()?;
    let (id, il) = read_ebml_id(&b, 0)?;
    let (sz, sl) = read_ebml_size(&b, il)?;
    Some((id, sz, (il + sl) as u64))
}

pub(crate) fn scan_mkv(file: &mut File, file_size: u64) -> Result<Option<(VideoTrackMeta, Vec<AviGopSegment>)>, String> {
    let Some((0x1A45DFA3, esz, ehl)) = read_file_ebml_hdr(file, 0, file_size) else { return Ok(None); };
    let seg_pos = ehl + esz;
    let Some((0x18538067, ssz, shl)) = read_file_ebml_hdr(file, seg_pos, file_size) else { return Ok(None); };
    let seg_end = if ssz == 0x00FF_FFFF_FFFF_FFFF { file_size } else { (seg_pos + shl + ssz).min(file_size) };
    let (mut p, mut track_info, mut items) = (seg_pos + shl, None, Vec::new());
    while p < seg_end {
        let Some((id, sz, hl)) = read_file_ebml_hdr(file, p, seg_end) else { break; };
        let body = p + hl;
        let end = if sz == 0x00FF_FFFF_FFFF_FFFF { seg_end } else { body.saturating_add(sz).min(seg_end) };
        if id == 0x1654AE6B && end - body <= 4 * 1024 * 1024 {
            let mut tb = vec![0u8; (end - body) as usize];
            file.seek(SeekFrom::Start(body)).map_err(|e| e.to_string())?;
            file.read_exact(&mut tb).map_err(|e| e.to_string())?;
            track_info = parse_mkv_tracks(&tb);
            if track_info.is_none() { return Ok(None); }
        } else if id == 0x1F43B675 {
            let Some((_, v_tn, a_tn)) = track_info else { return Ok(None); };
            let mut cp = body;
            while cp < end {
                let Some((cid, csz, chl)) = read_file_ebml_hdr(file, cp, end) else { break; };
                let cb = cp + chl;
                let ce = cb.saturating_add(csz).min(end);
                let blk_pos = if cid == 0xA3 { Some((cb, ce)) } else if cid == 0xA0 {
                    let mut gp = cb;
                    let mut found = None;
                    while gp < ce {
                        let Some((gid, gsz, ghl)) = read_file_ebml_hdr(file, gp, ce) else { break; };
                        if gid == 0xA1 { found = Some((gp + ghl, (gp + ghl + gsz).min(ce))); break; }
                        gp += ghl + gsz;
                    }
                    found
                } else { None };
                if let Some((bp, be)) = blk_pos {
                    let mut bh = [0u8; 11];
                    let take = (be - bp).min(11) as usize;
                    file.seek(SeekFrom::Start(bp)).map_err(|e| e.to_string())?;
                    file.read_exact(&mut bh[..take]).map_err(|e| e.to_string())?;
                    if let Some((tnum, vl)) = read_ebml_size(&bh[..take], 0) && bp + vl as u64 + 3 <= be {
                        let poff = bp + vl as u64 + 3;
                        let plen = (be - poff) as u32;
                        if tnum == v_tn { items.push((poff, plen, 0)); }
                        else if a_tn == Some(tnum) { items.push((poff, plen, 1)); }
                    }
                }
                cp = ce;
            }
        }
        p = end;
    }
    let Some((meta, _, _)) = track_info else { return Ok(None); };
    let Some(fsz) = meta.pix_fmt.frame_bytes(meta.width as usize, meta.height as usize) else { return Ok(None); };
    if items.iter().any(|&(_, sz, k)| k == 0 && sz as usize != fsz) || !items.iter().any(|&(_, _, k)| k == 0) { return Ok(None); }
    Ok(Some((meta, split_spans_into_gops(file_size, fsz, items)?)))
}
