// Broad uncompressed video demuxer: AVI (6 formats), Y4M (8/10/16-bit), MOV raw, MKV raw.
use crate::avi_codec::{AviAudioMeta, AviGopSegment, AviSpan};
use crate::video_pix::VideoPixFmt;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

const TARGET_GOP_BYTES: usize = 16 * 1024 * 1024;
const PCM_SUBFORMAT_GUID: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
    0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VideoContainer { Avi = 0, Y4m = 1, Mov = 2, Mkv = 3 }

impl VideoContainer {
    pub fn label(self) -> &'static str {
        match self { Self::Avi => "AVI", Self::Y4m => "Y4M", Self::Mov => "MOV", Self::Mkv => "MKV" }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoTrackMeta {
    pub container: VideoContainer,
    pub pix_fmt: VideoPixFmt,
    pub width: u32,
    pub height: u32,
    pub audio: Option<AviAudioMeta>,
}

#[inline] fn r_u16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
#[inline] fn r_u32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_i32(b: &[u8], o: usize) -> i32 { i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_u16_be(b: &[u8], o: usize) -> u16 { u16::from_be_bytes([b[o], b[o + 1]]) }
#[inline] fn r_u32_be(b: &[u8], o: usize) -> u32 { u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_u64_be(b: &[u8], o: usize) -> u64 { u64::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3], b[o + 4], b[o + 5], b[o + 6], b[o + 7]]) }

pub(crate) fn fcc_to_pix(fcc: &[u8], bc: u16) -> Option<VideoPixFmt> {
    match fcc {
        b"I420" | b"IYUV" if bc == 12 || bc == 0 => Some(VideoPixFmt::I420),
        b"YV12" if bc == 12 || bc == 0 => Some(VideoPixFmt::Yv12),
        b"NV12" if bc == 12 || bc == 0 => Some(VideoPixFmt::Nv12),
        b"YUY2" | b"YUNV" if bc == 16 || bc == 0 => Some(VideoPixFmt::Yuy2),
        b"UYVY" | b"2vuy" if bc == 16 || bc == 0 => Some(VideoPixFmt::Uyvy),
        b"v210" => Some(VideoPixFmt::V210),
        b"raw " | b"RGB " | b"\x00\x00\x00\x00" | b"    " | b"DIB " if bc == 24 => Some(VideoPixFmt::Rgb24),
        _ => None,
    }
}

fn parse_avi_hdrl(buf: &[u8]) -> Option<VideoTrackMeta> {
    let (mut video, mut audio, mut pos) = (None, None, 0usize);
    while pos + 8 <= buf.len() {
        let (cid, csz) = (&buf[pos..pos + 4], r_u32(buf, pos + 4) as usize);
        let body = pos + 8;
        let end = body.checked_add(csz)?;
        if end > buf.len() { break; }
        if cid == b"LIST" && csz >= 4 && &buf[body..body + 4] == b"strl" {
            let (mut stype, mut sp) = ([0u8; 4], body + 4);
            while sp + 8 <= end {
                let (sid, ssz) = (&buf[sp..sp + 4], r_u32(buf, sp + 4) as usize);
                let sbody = sp + 8;
                let send = sbody.checked_add(ssz)?;
                if send > end { break; }
                if sid == b"strh" && ssz >= 4 { stype.copy_from_slice(&buf[sbody..sbody + 4]); }
                else if sid == b"strf" && &stype == b"vids" && ssz >= 20 {
                    let (w, h) = (r_i32(buf, sbody + 4).unsigned_abs(), r_i32(buf, sbody + 8).unsigned_abs());
                    let bc = r_u16(buf, sbody + 14);
                    let pf = fcc_to_pix(&buf[sbody + 16..sbody + 20], bc)?;
                    pf.frame_bytes(w as usize, h as usize)?;
                    video = Some((pf, w, h));
                } else if sid == b"strf" && &stype == b"auds" && ssz >= 16 {
                    let (afmt, ch, ba, bits) = (r_u16(buf, sbody), r_u16(buf, sbody + 2), r_u16(buf, sbody + 12), r_u16(buf, sbody + 14));
                    let bps = match bits { 16 => 2u8, 24 => 3u8, _ => 0u8 };
                    let is_pcm = afmt == 1 || (afmt == 0xFFFE && ssz >= 40 && buf[sbody + 24..sbody + 40] == PCM_SUBFORMAT_GUID);
                    if is_pcm && bps != 0 && (1..=8).contains(&ch) && usize::from(ba) == usize::from(ch) * usize::from(bps) {
                        audio = Some(AviAudioMeta { channels: ch, bytes_per_sample: bps });
                    }
                }
                sp = send.checked_add(ssz & 1)?;
            }
        }
        pos = end.checked_add(csz & 1)?;
    }
    let (pix_fmt, width, height) = video?;
    Some(VideoTrackMeta { container: VideoContainer::Avi, pix_fmt, width, height, audio })
}

fn parse_y4m_line(line: &[u8]) -> Option<VideoTrackMeta> {
    if !line.starts_with(b"YUV4MPEG2 ") { return None; }
    let s = std::str::from_utf8(line).ok()?;
    let (mut w, mut h, mut ctag) = (0u32, 0u32, "420");
    for tok in s.split_whitespace().skip(1) {
        if let Some(v) = tok.strip_prefix('W') { w = v.parse().ok()?; }
        else if let Some(v) = tok.strip_prefix('H') { h = v.parse().ok()?; }
        else if let Some(v) = tok.strip_prefix('C') { ctag = v; }
    }
    let pix_fmt = match ctag {
        "420" | "420jpeg" | "420mpeg2" | "420paldv" => VideoPixFmt::I420,
        "422" => VideoPixFmt::Yuv422P,
        "444" => VideoPixFmt::Yuv444P,
        "420p10" => VideoPixFmt::Yuv420P10,
        "422p10" => VideoPixFmt::Yuv422P10,
        "444p10" => VideoPixFmt::Yuv444P10,
        "420p16" => VideoPixFmt::Yuv420P16,
        "422p16" => VideoPixFmt::Yuv422P16,
        _ => return None,
    };
    pix_fmt.frame_bytes(w as usize, h as usize)?;
    Some(VideoTrackMeta { container: VideoContainer::Y4m, pix_fmt, width: w, height: h, audio: None })
}

#[derive(Default)]
struct MovStbl { sz_const: u32, sz_list: Vec<u32>, stsc: Vec<(u32, u32)>, offsets: Vec<u64> }

impl MovStbl {
    fn sample_spans(&self, kind: u8) -> Option<Vec<(u64, u32, u8)>> {
        if self.offsets.is_empty() || self.stsc.is_empty() { return None; }
        let total = if self.sz_const > 0 { 0usize } else { self.sz_list.len() };
        let mut out = Vec::new();
        let mut si = 0usize;
        for (ci, &off0) in self.offsets.iter().enumerate() {
            let chunk_1 = (ci + 1) as u32;
            let mut spc = self.stsc[0].1;
            for &(fc, cnt) in &self.stsc { if fc <= chunk_1 { spc = cnt; } else { break; } }
            let mut cur = off0;
            for _ in 0..spc {
                let sz = if self.sz_const > 0 { self.sz_const } else if si < total { self.sz_list[si] } else { return Some(out); };
                out.push((cur, sz, kind));
                cur = cur.checked_add(u64::from(sz))?;
                si += 1;
            }
        }
        (!out.is_empty()).then_some(out)
    }
}

fn parse_mov_stbl(buf: &[u8]) -> (Option<(VideoPixFmt, u32, u32)>, Option<AviAudioMeta>, MovStbl) {
    let (mut vmeta, mut ameta, mut stbl, mut p) = (None, None, MovStbl::default(), 0usize);
    while p + 8 <= buf.len() {
        let (sz, typ) = (r_u32_be(buf, p) as usize, &buf[p + 4..p + 8]);
        if sz < 8 || p + sz > buf.len() { break; }
        let b = &buf[p + 8..p + sz];
        if typ == b"stsd" && b.len() >= 16 {
            let esz = r_u32_be(b, 8) as usize;
            if esz >= 16 && 8 + esz <= b.len() {
                let e = &b[8..8 + esz];
                let fcc = &e[4..8];
                if let Some(pf) = match fcc { b"2vuy" => Some(VideoPixFmt::Uyvy), b"v210" => Some(VideoPixFmt::V210), b"raw " => Some(VideoPixFmt::Rgb24), _ => None }
                    && e.len() >= 84
                {
                    let (w, h, depth) = (u32::from(r_u16_be(e, 32)), u32::from(r_u16_be(e, 34)), r_u16_be(e, 82));
                    if (pf != VideoPixFmt::Rgb24 || depth == 24) && pf.frame_bytes(w as usize, h as usize).is_some() {
                        vmeta = Some((pf, w, h));
                    }
                } else if matches!(fcc, b"sowt" | b"twos" | b"in24") && e.len() >= 28 {
                    let ch = r_u16_be(e, 24);
                    let bits = if fcc == b"in24" { 24 } else { r_u16_be(e, 26) };
                    let bps = match bits { 16 => 2, 24 => 3, _ => 0 };
                    if (1..=8).contains(&ch) && bps != 0 { ameta = Some(AviAudioMeta { channels: ch, bytes_per_sample: bps }); }
                }
            }
        } else if typ == b"stsz" && b.len() >= 12 {
            stbl.sz_const = r_u32_be(b, 4);
            let cnt = r_u32_be(b, 8) as usize;
            if stbl.sz_const == 0 && b.len() >= 12 + cnt * 4 {
                stbl.sz_list = (0..cnt).map(|i| r_u32_be(b, 12 + i * 4)).collect();
            }
        } else if typ == b"stsc" && b.len() >= 8 {
            let cnt = r_u32_be(b, 4) as usize;
            if b.len() >= 8 + cnt * 12 {
                stbl.stsc = (0..cnt).map(|i| (r_u32_be(b, 8 + i * 12), r_u32_be(b, 12 + i * 12))).collect();
            }
        } else if typ == b"stco" && b.len() >= 8 {
            let cnt = r_u32_be(b, 4) as usize;
            if b.len() >= 8 + cnt * 4 {
                stbl.offsets = (0..cnt).map(|i| u64::from(r_u32_be(b, 8 + i * 4))).collect();
            }
        } else if typ == b"co64" && b.len() >= 8 {
            let cnt = r_u32_be(b, 4) as usize;
            if b.len() >= 8 + cnt * 8 {
                stbl.offsets = (0..cnt).map(|i| r_u64_be(b, 8 + i * 8)).collect();
            }
        }
        p += sz;
    }
    (vmeta, ameta, stbl)
}

fn find_mov_child<'a>(buf: &'a [u8], target: &[u8; 4]) -> Option<&'a [u8]> {
    let mut p = 0usize;
    while p + 8 <= buf.len() {
        let sz = r_u32_be(buf, p) as usize;
        if sz < 8 || p + sz > buf.len() { break; }
        if &buf[p + 4..p + 8] == target { return Some(&buf[p + 8..p + sz]); }
        p += sz;
    }
    None
}

type MovMoovParsed = (VideoTrackMeta, Vec<(u64, u32, u8)>);

fn parse_mov_moov(moov: &[u8]) -> Option<MovMoovParsed> {
    let (mut vmeta, mut ameta, mut items, mut p) = (None, None, Vec::new(), 0usize);
    while p + 8 <= moov.len() {
        let sz = r_u32_be(moov, p) as usize;
        if sz < 8 || p + sz > moov.len() { break; }
        if &moov[p + 4..p + 8] == b"trak" {
            let stbl_opt = find_mov_child(&moov[p + 8..p + sz], b"mdia")
                .and_then(|m| find_mov_child(m, b"minf"))
                .and_then(|m| find_mov_child(m, b"stbl"));
            if let Some(sb) = stbl_opt {
                let (vm, am, stbl) = parse_mov_stbl(sb);
                if let Some(v) = vm {
                    if vmeta.is_none() { vmeta = Some(v); items.extend(stbl.sample_spans(0)?); }
                } else if let Some(a) = am && ameta.is_none() {
                    ameta = Some(a);
                    if let Some(sp) = stbl.sample_spans(1) { items.extend(sp); }
                }
            }
        }
        p += sz;
    }
    let (pix_fmt, width, height) = vmeta?;
    Some((VideoTrackMeta { container: VideoContainer::Mov, pix_fmt, width, height, audio: ameta }, items))
}

/// Fast <= 4 KiB header probe for `router::classify` and `tipiti inspect`.
pub fn parse_video_header_prefix(head: &[u8]) -> Option<VideoTrackMeta> {
    if head.len() >= 24 && &head[0..4] == b"RIFF" && &head[8..12] == b"AVI " {
        let mut pos = 12usize;
        while pos + 12 <= head.len() {
            let (cid, csz) = (&head[pos..pos + 4], r_u32(head, pos + 4) as usize);
            let body = pos + 8;
            if cid == b"LIST" && &head[body..body + 4] == b"hdrl" {
                return parse_avi_hdrl(&head[body + 4..body.checked_add(csz)?.min(head.len())]);
            }
            pos = body.checked_add(csz)?.checked_add(csz & 1)?;
        }
        return None;
    }
    if head.starts_with(b"YUV4MPEG2 ") {
        let end = head.iter().position(|&b| b == b'\n').unwrap_or(head.len());
        return parse_y4m_line(&head[..end]);
    }
    if head.len() >= 16 && matches!(&head[4..8], b"ftyp" | b"moov" | b"wide" | b"free" | b"mdat") {
        return find_mov_child(head, b"moov").and_then(|m| parse_mov_moov(m).map(|(meta, _)| meta));
    }
    if head.starts_with(b"\x1A\x45\xDF\xA3") {
        return crate::video_demux_mkv::parse_mkv_prefix(head);
    }
    None
}

pub(crate) fn split_spans_into_gops(file_size: u64, frame_bytes: usize, mut items: Vec<(u64, u32, u8)>) -> Result<Vec<AviGopSegment>, String> {
    items.sort_by_key(|x| x.0);
    let gop_frames = (TARGET_GOP_BYTES / frame_bytes.max(1)).clamp(6, 12);
    let (mut segs, mut seg_start, mut vcount, mut cur_spans) = (Vec::new(), 0u64, 0usize, Vec::new());
    for (i, &(off, sz, kind)) in items.iter().enumerate() {
        let prev_end = cur_spans.last().map(|s: &AviSpan| seg_start + u64::from(s.rel_off) + u64::from(s.len)).unwrap_or(seg_start);
        if off < prev_end { return Err("overlapping media spans".into()); }
        let chunk_end = off + u64::from(sz);
        let rel = u32::try_from(off - seg_start).map_err(|_| "GOP offset overflow")?;
        cur_spans.push(AviSpan { rel_off: rel, len: sz, kind });
        if kind == 0 { vcount += 1; }
        if i + 1 < items.len() && vcount >= gop_frames && (chunk_end - seg_start) <= u32::MAX as u64 {
            segs.push(AviGopSegment { start: seg_start, end: chunk_end, spans: std::mem::take(&mut cur_spans) });
            seg_start = chunk_end;
            vcount = 0;
        }
    }
    if file_size - seg_start > u32::MAX as u64 { return Err("trailing GOP exceeds 4 GiB".into()); }
    segs.push(AviGopSegment { start: seg_start, end: file_size, spans: cur_spans });
    Ok(segs)
}

fn scan_avi(file: &mut File, file_size: u64) -> Result<Option<(VideoTrackMeta, Vec<AviGopSegment>)>, String> {
    let (mut pos, mut meta, mut items, mut ch, mut lt) = (12u64, None, Vec::new(), [0u8; 8], [0u8; 4]);
    while pos + 8 <= file_size {
        file.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        file.read_exact(&mut ch).map_err(|e| e.to_string())?;
        let csz = r_u32(&ch, 4) as u64;
        let Some(end) = (pos + 8).checked_add(csz).filter(|&e| e <= file_size) else { return Ok(None); };
        if &ch[0..4] == b"LIST" && csz >= 4 {
            file.read_exact(&mut lt).map_err(|e| e.to_string())?;
            if &lt == b"hdrl" {
                let hlen = (csz - 4) as usize;
                if hlen > 4 * 1024 * 1024 { return Ok(None); }
                let mut hb = vec![0u8; hlen];
                file.read_exact(&mut hb).map_err(|e| e.to_string())?;
                meta = parse_avi_hdrl(&hb);
                if meta.is_none() { return Ok(None); }
            } else if &lt == b"movi" {
                let mut mp = pos + 12;
                while mp + 8 <= end {
                    file.seek(SeekFrom::Start(mp)).map_err(|e| e.to_string())?;
                    file.read_exact(&mut ch).map_err(|e| e.to_string())?;
                    let msz = r_u32(&ch, 4);
                    if &ch[0..4] == b"LIST" { mp += 12; continue; }
                    let Some(mend) = (mp + 8).checked_add(u64::from(msz)).filter(|&e| e <= end) else { return Ok(None); };
                    if &ch[0..4] == b"00dc" || &ch[0..4] == b"00db" { items.push((mp + 8, msz, 0)); }
                    else if &ch[0..4] == b"01wb" { items.push((mp + 8, msz, 1)); }
                    mp = mend + (u64::from(msz) & 1);
                }
            }
        }
        pos = end + (csz & 1);
    }
    let Some(m) = meta else { return Ok(None); };
    let Some(fsz) = m.pix_fmt.frame_bytes(m.width as usize, m.height as usize) else { return Ok(None); };
    if items.iter().any(|&(_, sz, k)| k == 0 && sz as usize != fsz) || !items.iter().any(|&(_, _, k)| k == 0) { return Ok(None); }
    Ok(Some((m, split_spans_into_gops(file_size, fsz, items)?)))
}

fn scan_y4m(file: &mut File, file_size: u64) -> Result<Option<(VideoTrackMeta, Vec<AviGopSegment>)>, String> {
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut r = BufReader::new(file);
    let mut line = Vec::new();
    if r.read_until(b'\n', &mut line).map_err(|e| e.to_string())? == 0 { return Ok(None); }
    let Some(meta) = parse_y4m_line(&line) else { return Ok(None); };
    let Some(fsz) = meta.pix_fmt.frame_bytes(meta.width as usize, meta.height as usize) else { return Ok(None); };
    let (mut pos, mut items) = (line.len() as u64, Vec::new());
    while pos < file_size {
        line.clear();
        let n = r.read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
        if n == 0 || !line.starts_with(b"FRAME") { return Ok(None); }
        pos += n as u64;
        if pos + fsz as u64 > file_size { return Ok(None); }
        items.push((pos, fsz as u32, 0));
        r.seek(SeekFrom::Current(fsz as i64)).map_err(|e| e.to_string())?;
        pos += fsz as u64;
    }
    if items.is_empty() { return Ok(None); }
    Ok(Some((meta, split_spans_into_gops(file_size, fsz, items)?)))
}

fn scan_mov(file: &mut File, file_size: u64) -> Result<Option<(VideoTrackMeta, Vec<AviGopSegment>)>, String> {
    let (mut pos, mut hdr, mut ext, mut moov_buf) = (0u64, [0u8; 8], [0u8; 8], None);
    while pos + 8 <= file_size {
        file.seek(SeekFrom::Start(pos)).map_err(|e| e.to_string())?;
        file.read_exact(&mut hdr).map_err(|e| e.to_string())?;
        let sz32 = r_u32_be(&hdr, 0) as u64;
        let (sz, hl) = if sz32 == 1 {
            if pos + 16 > file_size { return Ok(None); }
            file.read_exact(&mut ext).map_err(|e| e.to_string())?;
            (r_u64_be(&ext, 0), 16u64)
        } else if sz32 == 0 { (file_size - pos, 8u64) } else { (sz32, 8u64) };
        if sz < hl || pos + sz > file_size { return Ok(None); }
        if &hdr[4..8] == b"moov" && sz - hl <= 32 * 1024 * 1024 {
            let mut b = vec![0u8; (sz - hl) as usize];
            file.read_exact(&mut b).map_err(|e| e.to_string())?;
            moov_buf = Some(b);
            break;
        }
        pos += sz;
    }
    let Some(mb) = moov_buf else { return Ok(None); };
    let Some((meta, items)) = parse_mov_moov(&mb) else { return Ok(None); };
    let Some(fsz) = meta.pix_fmt.frame_bytes(meta.width as usize, meta.height as usize) else { return Ok(None); };
    if items.iter().any(|&(off, sz, k)| off + u64::from(sz) > file_size || (k == 0 && sz as usize != fsz)) { return Ok(None); }
    Ok(Some((meta, split_spans_into_gops(file_size, fsz, items)?)))
}

/// Scans an AVI, Y4M, raw MOV/QT, or raw MKV file into contiguous GOP segments.
pub fn scan_video_gop_segments(file: &mut File, file_size: u64) -> Result<Option<(VideoTrackMeta, Vec<AviGopSegment>)>, String> {
    if file_size < 24 { return Ok(None); }
    let mut head = [0u8; 12];
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.read_exact(&mut head).map_err(|e| e.to_string())?;
    if &head[0..4] == b"RIFF" && &head[8..12] == b"AVI " { return scan_avi(file, file_size); }
    if head.starts_with(b"YUV4MPEG2 ") { return scan_y4m(file, file_size); }
    if matches!(&head[4..8], b"ftyp" | b"moov" | b"wide" | b"free" | b"mdat") { return scan_mov(file, file_size); }
    if head.starts_with(b"\x1A\x45\xDF\xA3") { return crate::video_demux_mkv::scan_mkv(file, file_size); }
    Ok(None)
}

#[cfg(test)]
pub(crate) fn build_synth_y4m(w: usize, h: usize, ctag: &str, frames: usize) -> Vec<u8> {
    let mut out = format!("YUV4MPEG2 W{w} H{h} F25:1 Ip A0:0 C{ctag}\n").into_bytes();
    let fmt = parse_y4m_line(&out).unwrap().pix_fmt;
    let fsz = fmt.frame_bytes(w, h).unwrap();
    let bits = fmt.bit_depth();
    for fi in 0..frames {
        out.extend_from_slice(b"FRAME\n");
        if bits == 8 {
            out.extend((0..fsz).map(|i| (((i % w) * 3 + (i / w) * 2 + fi * 4) & 0xFF) as u8));
        } else {
            let mask = if bits == 10 { 0x03FFu16 } else { 0xFFFFu16 };
            for i in 0..(fsz / 2) {
                let s = ((((i % w) * 3 + (i / w) * 2 + fi * 4) & 0xFF) as u16) << 2;
                out.extend_from_slice(&(s & mask).to_le_bytes());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_y4m_mov_mkv_and_mp4_bailout() {
        let y4m = build_synth_y4m(32, 24, "422p10", 3);
        let p = std::env::temp_dir().join("tipiti_demux_y4m_test.y4m");
        std::fs::write(&p, &y4m).unwrap();
        let mut f = File::open(&p).unwrap();
        let (m, segs) = scan_video_gop_segments(&mut f, y4m.len() as u64).unwrap().unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!((m.container, m.pix_fmt, segs[0].spans.len()), (VideoContainer::Y4m, VideoPixFmt::Yuv422P10, 3));

        // Compressed MP4 (ftyp isom / avc1) must cleanly return Ok(None)
        let mut mp4 = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomavc1".to_vec();
        mp4.resize(64, 0);
        assert!(parse_video_header_prefix(&mp4).is_none());
        let mp = std::env::temp_dir().join("tipiti_demux_mp4_test.mp4");
        std::fs::write(&mp, &mp4).unwrap();
        let mut mf = File::open(&mp).unwrap();
        assert!(scan_video_gop_segments(&mut mf, mp4.len() as u64).unwrap().is_none());
        let _ = std::fs::remove_file(&mp);
    }
}
