// Byte-exact RIFF/AVI (I420 + optional PCM) GOP-segmented demuxer/remuxer.
use crate::pcm_codec;
use crate::video_ctx::VeCtx;
use crate::video_mc::decode_frame_h5;
use crate::video_simd::{HpelRef, PaddedRef};
use crate::video_v6::{TAG_V6_INTER, TAG_V6_INTRA, decode_frame_v6, encode_frame_v6_mdl};
use crate::zstd_ffi;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

const ENVELOPE_MAGIC: &[u8; 4] = b"VID1";
const TARGET_GOP_BYTES: usize = 16 * 1024 * 1024;
const PCM_SUBFORMAT_GUID: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
    0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AviVideoMeta { pub width: u32, pub height: u32 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AviAudioMeta { pub channels: u16, pub bytes_per_sample: u8 }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AviInfo { pub video: AviVideoMeta, pub audio: Option<AviAudioMeta> }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AviSpan { pub rel_off: u32, pub len: u32, pub kind: u8 }

#[derive(Debug, Clone)]
pub struct AviGopSegment { pub start: u64, pub end: u64, pub spans: Vec<AviSpan> }

#[inline]
fn r_u16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes(b[o..o + 2].try_into().unwrap()) }
#[inline]
fn r_u32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
#[inline]
fn r_i32(b: &[u8], o: usize) -> i32 { i32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }

fn parse_hdrl(buf: &[u8]) -> Option<AviInfo> {
    let (mut video, mut audio, mut pos) = (None, None, 0usize);
    while pos + 8 <= buf.len() {
        let cid = &buf[pos..pos + 4];
        let csz = r_u32(buf, pos + 4) as usize;
        let body = pos + 8;
        let end = body.checked_add(csz)?;
        if end > buf.len() { break; }
        if cid == b"LIST" && csz >= 4 && &buf[body..body + 4] == b"strl" {
            let (mut stype, mut sp) = ([0u8; 4], body + 4);
            while sp + 8 <= end {
                let sid = &buf[sp..sp + 4];
                let ssz = r_u32(buf, sp + 4) as usize;
                let sbody = sp + 8;
                let send = sbody.checked_add(ssz)?;
                if send > end { break; }
                if sid == b"strh" && ssz >= 4 {
                    stype.copy_from_slice(&buf[sbody..sbody + 4]);
                } else if sid == b"strf" {
                    if &stype == b"vids" && ssz >= 20 {
                        let w = r_i32(buf, sbody + 4).unsigned_abs();
                        let h = r_i32(buf, sbody + 8).unsigned_abs();
                        let bc = r_u16(buf, sbody + 14);
                        let fcc = &buf[sbody + 16..sbody + 20];
                        if (fcc == b"I420" || fcc == b"IYUV") && bc == 12 && w >= 16 && h >= 16 && w.is_multiple_of(2) && h.is_multiple_of(2) {
                            video = Some(AviVideoMeta { width: w, height: h });
                        } else { return None; }
                    } else if &stype == b"auds" && ssz >= 16 {
                        let afmt = r_u16(buf, sbody);
                        let ch = r_u16(buf, sbody + 2);
                        let ba = r_u16(buf, sbody + 12);
                        let bits = r_u16(buf, sbody + 14);
                        let bps = match bits { 16 => 2u8, 24 => 3u8, _ => 0u8 };
                        let is_pcm = afmt == 1 || (afmt == 0xFFFE && ssz >= 40 && buf[sbody + 24..sbody + 40] == PCM_SUBFORMAT_GUID);
                        if is_pcm && bps != 0 && (1..=8).contains(&ch) && usize::from(ba) == usize::from(ch) * usize::from(bps) {
                            audio = Some(AviAudioMeta { channels: ch, bytes_per_sample: bps });
                        }
                    }
                }
                sp = send.checked_add(ssz & 1)?;
            }
        }
        pos = end.checked_add(csz & 1)?;
    }
    Some(AviInfo { video: video?, audio })
}

/// Fast prefix probe for `classify` / `inspect` on the first <= 4 KiB.
pub fn parse_avi_header_prefix(head: &[u8]) -> Option<AviInfo> {
    if head.len() < 24 || &head[0..4] != b"RIFF" || &head[8..12] != b"AVI " { return None; }
    let mut pos = 12usize;
    while pos + 12 <= head.len() {
        let cid = &head[pos..pos + 4];
        let csz = r_u32(head, pos + 4) as usize;
        let body = pos + 8;
        if cid == b"LIST" && &head[body..body + 4] == b"hdrl" {
            let end = body.checked_add(csz)?.min(head.len());
            return parse_hdrl(&head[body + 4..end]);
        }
        pos = body.checked_add(csz)?.checked_add(csz & 1)?;
    }
    None
}

/// Streams chunk headers via seek to split a RIFF/AVI into contiguous byte-exact GOP segments.
pub fn scan_avi_gop_segments(file: &mut File, file_size: u64) -> Result<Option<(AviInfo, Vec<AviGopSegment>)>, String> {
    if file_size < 64 { return Ok(None); }
    let mut riff = [0u8; 12];
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.read_exact(&mut riff).map_err(|e| e.to_string())?;
    if &riff[0..4] != b"RIFF" || &riff[8..12] != b"AVI " { return Ok(None); }

    let mut pos = 12u64;
    let mut info: Option<AviInfo> = None;
    let mut items: Vec<(u64, u32, u8)> = Vec::new();
    let mut ch = [0u8; 8];
    let mut ltype = [0u8; 4];

    while pos + 8 <= file_size {
        file.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        file.read_exact(&mut ch).map_err(|e| e.to_string())?;
        let cid = &ch[0..4];
        let csz = r_u32(&ch, 4) as u64;
        let body = pos + 8;
        let Some(end) = body.checked_add(csz).filter(|&e| e <= file_size) else { return Ok(None); };
        if cid == b"LIST" && csz >= 4 {
            file.read_exact(&mut ltype).map_err(|e| e.to_string())?;
            if &ltype == b"hdrl" {
                let hlen = (csz - 4) as usize;
                if hlen > 4 * 1024 * 1024 { return Ok(None); }
                let mut hbuf = vec![0u8; hlen];
                file.read_exact(&mut hbuf).map_err(|e| e.to_string())?;
                info = parse_hdrl(&hbuf);
                if info.is_none() { return Ok(None); }
            } else if &ltype == b"movi" {
                let mut mp = body + 4;
                while mp + 8 <= end {
                    file.seek(SeekFrom::Start(mp)).map_err(|e| e.to_string())?;
                    file.read_exact(&mut ch).map_err(|e| e.to_string())?;
                    let mid = &ch[0..4];
                    let msz = r_u32(&ch, 4);
                    let mbody = mp + 8;
                    if mid == b"LIST" { mp = mbody + 4; continue; }
                    let Some(mend) = mbody.checked_add(u64::from(msz)).filter(|&e| e <= end) else { return Ok(None); };
                    if mid == b"00dc" || mid == b"00db" { items.push((mbody, msz, 0)); }
                    else if mid == b"01wb" { items.push((mbody, msz, 1)); }
                    mp = mend + (u64::from(msz) & 1);
                }
            }
        }
        pos = end + (csz & 1);
    }

    let Some(info) = info else { return Ok(None); };
    let fsz = (info.video.width as usize) * (info.video.height as usize) * 3 / 2;
    if items.is_empty() || !items.iter().any(|&(_, _, k)| k == 0) { return Ok(None); }
    for &(_, sz, k) in &items {
        if k == 0 && sz as usize != fsz { return Ok(None); }
    }
    items.sort_by_key(|x| x.0);
    let gop_frames = (TARGET_GOP_BYTES / fsz.max(1)).clamp(6, 12);

    let mut segs: Vec<AviGopSegment> = Vec::new();
    let (mut seg_start, mut vcount, mut cur_spans) = (0u64, 0usize, Vec::new());
    for (i, &(off, sz, kind)) in items.iter().enumerate() {
        let prev_end = cur_spans.last().map(|s: &AviSpan| seg_start + u64::from(s.rel_off) + u64::from(s.len)).unwrap_or(seg_start);
        if off < prev_end { return Ok(None); }
        let chunk_end = off + u64::from(sz);
        let rel = u32::try_from(off - seg_start).map_err(|_| "AVI segment offset overflow")?;
        cur_spans.push(AviSpan { rel_off: rel, len: sz, kind });
        if kind == 0 { vcount += 1; }
        let is_last = i + 1 == items.len();
        if !is_last && vcount >= gop_frames && (chunk_end - seg_start) <= u32::MAX as u64 {
            segs.push(AviGopSegment { start: seg_start, end: chunk_end, spans: std::mem::take(&mut cur_spans) });
            seg_start = chunk_end;
            vcount = 0;
        }
    }
    if file_size - seg_start > u32::MAX as u64 { return Ok(None); }
    segs.push(AviGopSegment { start: seg_start, end: file_size, spans: cur_spans });
    Ok(Some((info, segs)))
}

fn push_mdl(out: &mut Vec<u8>, data: &[u8], zstd_level: i32) {
    let (flag, payload) = if !data.is_empty() {
        match zstd_ffi::compress(data, zstd_level) {
            Ok(z) if z.len() < data.len() => (1u8, z),
            _ => (0u8, data.to_vec()),
        }
    } else { (0u8, Vec::new()) };
    out.push(flag);
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(&payload);
}

fn pull_mdl(buf: &[u8], pos: &mut usize) -> Result<Vec<u8>, String> {
    if *pos + 9 > buf.len() { return Err("truncated AVI MDL header".into()); }
    let (flag, raw_len, comp_len) = (buf[*pos], r_u32(buf, *pos + 1) as usize, r_u32(buf, *pos + 5) as usize);
    *pos += 9;
    let end = pos.checked_add(comp_len).ok_or("AVI MDL overflow")?;
    if end > buf.len() { return Err("truncated AVI MDL payload".into()); }
    let sl = &buf[*pos..end];
    *pos = end;
    match flag {
        0 if comp_len == raw_len => Ok(sl.to_vec()),
        0 => Err("AVI raw MDL length mismatch".into()),
        1 => zstd_ffi::decompress(sl, raw_len),
        _ => Err("invalid AVI MDL flag".into()),
    }
}

pub fn encode_avi_gop_block(info: &AviInfo, seg: &AviGopSegment, raw: &[u8], zstd_level: i32) -> Option<Vec<u8>> {
    let (w, h) = (info.video.width as usize, info.video.height as usize);
    let mut skel = Vec::new();
    let mut span_bytes = Vec::with_capacity(seg.spans.len() * 9);
    let mut audio_joined = Vec::new();
    let mut audio_lens: Vec<u32> = Vec::new();
    let mut v_blobs: Vec<Vec<u8>> = Vec::new();
    let (mut cursor, mut py, mut pu, mut pv) = (0usize, None::<HpelRef>, None::<PaddedRef>, None::<PaddedRef>);
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let total_v = seg.spans.iter().filter(|s| s.kind == 0).count();

    for s in &seg.spans {
        let (off, len) = (s.rel_off as usize, s.len as usize);
        let end = off.checked_add(len)?;
        if off < cursor || end > raw.len() { return None; }
        skel.extend_from_slice(&raw[cursor..off]);
        span_bytes.extend_from_slice(&s.rel_off.to_le_bytes());
        span_bytes.extend_from_slice(&s.len.to_le_bytes());
        span_bytes.push(s.kind);
        let data = &raw[off..end];
        if s.kind == 0 {
            let enc = encode_frame_v6_mdl(data, py.as_ref(), pu.as_ref(), pv.as_ref(), w, h, zstd_level).ok()?;
            v_blobs.push(enc);
            if v_blobs.len() < total_v {
                py = Some(HpelRef::build(&data[..y_sz], w, h));
                pu = Some(PaddedRef::build(&data[y_sz..y_sz + uv_sz], cw, ch));
                pv = Some(PaddedRef::build(&data[y_sz + uv_sz..], cw, ch));
            }
        } else {
            audio_lens.push(s.len);
            audio_joined.extend_from_slice(data);
        }
        cursor = end;
    }
    skel.extend_from_slice(&raw[cursor..]);

    let mut out = Vec::with_capacity(raw.len() / 2);
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(&info.video.width.to_le_bytes());
    out.extend_from_slice(&info.video.height.to_le_bytes());
    out.extend_from_slice(&(v_blobs.len() as u32).to_le_bytes());
    out.extend_from_slice(&(seg.spans.len() as u32).to_le_bytes());
    out.extend_from_slice(&(audio_lens.len() as u32).to_le_bytes());
    match info.audio {
        Some(a) => { out.extend_from_slice(&a.channels.to_le_bytes()); out.push(a.bytes_per_sample); }
        None => { out.extend_from_slice(&0u16.to_le_bytes()); out.push(0); }
    }
    push_mdl(&mut out, &skel, zstd_level);
    push_mdl(&mut out, &span_bytes, zstd_level);
    if !audio_joined.is_empty() {
        let pcm_try = info.audio.and_then(|a| pcm_codec::encode_pcm_block(a.channels, a.bytes_per_sample, &[], &audio_joined, &[], zstd_level));
        let z_try = zstd_ffi::compress(&audio_joined, zstd_level).ok();
        let best_z = z_try.filter(|z| z.len() < audio_joined.len());
        match (pcm_try, best_z) {
            (Some(p), Some(z)) if p.len() <= z.len() => { out.push(2); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(p.len() as u32).to_le_bytes()); out.extend_from_slice(&p); }
            (Some(p), None) if p.len() < audio_joined.len() => { out.push(2); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(p.len() as u32).to_le_bytes()); out.extend_from_slice(&p); }
            (_, Some(z)) => { out.push(1); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(z.len() as u32).to_le_bytes()); out.extend_from_slice(&z); }
            _ => { out.push(0); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&audio_joined); }
        }
    } else { out.push(0); out.extend_from_slice(&0u32.to_le_bytes()); out.extend_from_slice(&0u32.to_le_bytes()); }
    for vb in &v_blobs { out.extend_from_slice(&(vb.len() as u32).to_le_bytes()); out.extend_from_slice(vb); }
    (out.len() < raw.len()).then_some(out)
}

pub fn decode_avi_gop_block(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < 27 || &payload[0..4] != ENVELOPE_MAGIC { return Err("invalid AVI video envelope".into()); }
    let (w, h) = (r_u32(payload, 4) as usize, r_u32(payload, 8) as usize);
    let n_frames = r_u32(payload, 12) as usize;
    let n_spans = r_u32(payload, 16) as usize;
    let mut pos = 27usize;
    let skel = pull_mdl(payload, &mut pos)?;
    let span_bytes = pull_mdl(payload, &mut pos)?;
    if span_bytes.len() != n_spans * 9 { return Err("AVI span table length mismatch".into()); }

    if pos + 9 > payload.len() { return Err("truncated AVI audio header".into()); }
    let (a_mode, a_raw_len, a_comp_len) = (payload[pos], r_u32(payload, pos + 1) as usize, r_u32(payload, pos + 5) as usize);
    pos += 9;
    let a_end = pos.checked_add(a_comp_len).ok_or("AVI audio overflow")?;
    if a_end > payload.len() { return Err("truncated AVI audio payload".into()); }
    let audio = match a_mode {
        0 if a_comp_len == a_raw_len => payload[pos..a_end].to_vec(),
        1 => zstd_ffi::decompress(&payload[pos..a_end], a_raw_len)?,
        2 => pcm_codec::decode_pcm_block(&payload[pos..a_end], a_raw_len)?,
        _ => return Err("invalid AVI audio mode".into()),
    };
    pos = a_end;

    let (mut ctx, mut py, mut pu, mut pv) = (VeCtx::new(), None::<PaddedRef>, None::<PaddedRef>, None::<PaddedRef>);
    let (y_sz, cw, ch) = (w * h, w / 2, h / 2);
    let uv_sz = cw * ch;
    let mut out = vec![0u8; expected_raw_len];
    let (mut cursor, mut spos, mut apos, mut vi) = (0usize, 0usize, 0usize, 0usize);
    let mut prev_vid: Option<(usize, usize)> = None;
    for i in 0..n_spans {
        let base = i * 9;
        let (off, len, kind) = (r_u32(&span_bytes, base) as usize, r_u32(&span_bytes, base + 4) as usize, span_bytes[base + 8]);
        let span_end = off.checked_add(len).filter(|&e| e <= expected_raw_len).ok_or("AVI span out of bounds")?;
        let gap = off.checked_sub(cursor).ok_or("AVI span overlap")?;
        if spos + gap > skel.len() { return Err("AVI skeleton gap out of bounds".into()); }
        out[cursor..off].copy_from_slice(&skel[spos..spos + gap]);
        spos += gap;
        if kind == 0 {
            if vi >= n_frames { return Err("AVI extra video span".into()); }
            if pos + 4 > payload.len() { return Err("truncated AVI frame length".into()); }
            let flen = r_u32(payload, pos) as usize;
            pos += 4;
            let fend = pos.checked_add(flen).ok_or("AVI frame overflow")?;
            if fend > payload.len() { return Err("truncated AVI frame payload".into()); }
            let fblob = &payload[pos..fend];
            let fr = if matches!(fblob.first(), Some(&TAG_V6_INTRA) | Some(&TAG_V6_INTER)) {
                decode_frame_v6(fblob, py.as_ref(), pu.as_ref(), pv.as_ref(), w, h)?
            } else {
                let prev = prev_vid.map(|(s, e)| &out[s..e]);
                decode_frame_h5(&mut ctx, fblob, prev, w, h, vi == 0)?
            };
            if fr.len() != len { return Err("AVI video frame length mismatch".into()); }
            pos = fend;
            if vi + 1 < n_frames {
                let next_tag = payload.get(pos + 4).copied();
                let next_flags = payload.get(pos + 5).copied().unwrap_or(0);
                if next_tag == Some(TAG_V6_INTER) {
                    py = Some(PaddedRef::build(&fr[..y_sz], w, h));
                    if (next_flags & 1) != 0 {
                        pu = Some(PaddedRef::build(&fr[y_sz..y_sz + uv_sz], cw, ch));
                        pv = Some(PaddedRef::build(&fr[y_sz + uv_sz..], cw, ch));
                    } else { pu = None; pv = None; }
                } else { py = None; pu = None; pv = None; }
            }
            out[off..span_end].copy_from_slice(&fr);
            prev_vid = Some((off, span_end));
            vi += 1;
        } else {
            if apos + len > audio.len() { return Err("AVI audio slice out of bounds".into()); }
            out[off..span_end].copy_from_slice(&audio[apos..apos + len]);
            apos += len;
        }
        cursor = span_end;
    }
    if vi != n_frames || pos != payload.len() { return Err("trailing bytes in AVI video payload".into()); }
    let rem = expected_raw_len - cursor;
    if spos + rem != skel.len() { return Err("AVI skeleton tail mismatch".into()); }
    out[cursor..].copy_from_slice(&skel[spos..]);
    Ok(out)
}

#[cfg(test)]
pub(crate) fn build_synth_avi(w: u32, h: u32, n_frames: usize) -> Vec<u8> {
    let mut movi = b"movi".to_vec();
    let (fsz, ba) = ((w * h * 3 / 2) as usize, 18usize);
    let mut base_fr = vec![0u8; fsz];
    let mut s = 0xCAFE_BABEu32;
    for (i, slot) in base_fr.iter_mut().enumerate() {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *slot = (((i % w as usize) * 2 + (i / w as usize) * 3) as u8).wrapping_add((s >> 28) as u8);
    }
    for fi in 0..n_frames {
        let mut fr = base_fr.clone();
        for y in 4..(h as usize - 4) {
            for x in 4..(w as usize - 4) {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let sx = (x + fi / 2).min(w as usize - 1);
                let sy = (y + fi / 3).min(h as usize - 1);
                fr[y * w as usize + x] = base_fr[sy * w as usize + sx].wrapping_add(((s >> 30) & 3) as u8);
            }
        }
        movi.extend_from_slice(b"00dc");
        movi.extend_from_slice(&(fr.len() as u32).to_le_bytes());
        movi.extend_from_slice(&fr);
        if fi % 2 == 0 {
            let mut pcm = Vec::with_capacity(400 * ba);
            for n in 0..400usize {
                let t = (fi * 400 + n) as f64 / 48000.0;
                let l = ((2.0 * std::f64::consts::PI * 220.0 * t).sin() * 1_500_000.0) as i32;
                let b = ((2.0 * std::f64::consts::PI * 110.0 * t).sin() * 800_000.0) as i32;
                for v in [l, l + 40, l / 2, b / 3, b, b - 30] { pcm.extend_from_slice(&v.to_le_bytes()[..3]); }
            }
            movi.extend_from_slice(b"01wb");
            movi.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
            movi.extend_from_slice(&pcm);
        }
    }
    let mut vs = b"strh\x38\x00\x00\x00vidsI420".to_vec();
    vs.resize(8 + 56, 0);
    vs.extend_from_slice(b"strf\x28\x00\x00\x00");
    vs.extend_from_slice(&40u32.to_le_bytes());
    vs.extend_from_slice(&w.to_le_bytes());
    vs.extend_from_slice(&h.to_le_bytes());
    vs.extend_from_slice(&1u16.to_le_bytes());
    vs.extend_from_slice(&12u16.to_le_bytes());
    vs.extend_from_slice(b"I420");
    vs.resize(vs.len() + 20, 0);
    let mut v_list = b"LIST".to_vec();
    v_list.extend_from_slice(&((4 + vs.len()) as u32).to_le_bytes());
    v_list.extend_from_slice(b"strl"); v_list.extend_from_slice(&vs);

    let mut aus = b"strh\x38\x00\x00\x00auds".to_vec();
    aus.resize(8 + 56, 0);
    aus.extend_from_slice(b"strf\x10\x00\x00\x00");
    aus.extend_from_slice(&1u16.to_le_bytes());
    aus.extend_from_slice(&6u16.to_le_bytes());
    aus.extend_from_slice(&48000u32.to_le_bytes());
    aus.extend_from_slice(&((48000 * ba) as u32).to_le_bytes());
    aus.extend_from_slice(&(ba as u16).to_le_bytes());
    aus.extend_from_slice(&24u16.to_le_bytes());
    let mut a_list = b"LIST".to_vec();
    a_list.extend_from_slice(&((4 + aus.len()) as u32).to_le_bytes());
    a_list.extend_from_slice(b"strl"); a_list.extend_from_slice(&aus);

    let mut hdrl = b"LIST".to_vec();
    hdrl.extend_from_slice(&((4 + v_list.len() + a_list.len()) as u32).to_le_bytes());
    hdrl.extend_from_slice(b"hdrl"); hdrl.extend_from_slice(&v_list); hdrl.extend_from_slice(&a_list);
    let mut movi_list = b"LIST".to_vec();
    movi_list.extend_from_slice(&(movi.len() as u32).to_le_bytes());
    movi_list.extend_from_slice(&movi);
    let idx1 = b"idx1\x08\x00\x00\x00TESTDATA";
    let riff_sz = 4 + hdrl.len() + movi_list.len() + idx1.len();
    let mut out = Vec::with_capacity(8 + riff_sz);
    out.extend_from_slice(b"RIFF"); out.extend_from_slice(&(riff_sz as u32).to_le_bytes());
    out.extend_from_slice(b"AVI "); out.extend_from_slice(&hdrl);
    out.extend_from_slice(&movi_list); out.extend_from_slice(idx1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_gop_avi_scan_encode_decode_byte_exact() {
        let avi = build_synth_avi(64, 48, 35);
        assert!(parse_avi_header_prefix(&avi).is_some());
        let path = std::env::temp_dir().join("tipiti_avi_unit_test.avi");
        std::fs::write(&path, &avi).unwrap();
        let mut f = File::open(&path).unwrap();
        let (info, segs) = scan_avi_gop_segments(&mut f, avi.len() as u64).unwrap().unwrap();
        assert!(segs.len() >= 2, "35 frames should split into >= 2 GOP segments");
        let (mut rebuilt, mut total_comp) = (Vec::new(), 0usize);
        for seg in &segs {
            let raw = &avi[seg.start as usize..seg.end as usize];
            let enc = encode_avi_gop_block(&info, seg, raw, 3).unwrap();
            total_comp += enc.len();
            rebuilt.extend_from_slice(&decode_avi_gop_block(&enc, raw.len()).unwrap());
        }
        let _ = std::fs::remove_file(&path);
        assert_eq!(rebuilt, avi);
        assert!(total_comp < zstd_ffi::compress(&avi, 3).unwrap().len());
    }
}
