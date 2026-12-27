// Lossless WAV/PCM audio codec (16/24-bit): v1 byte-plane MDL + v2 adaptive LPC/Rice.
use crate::pcm_lpc;
use crate::zstd_ffi;

const FORMAT_VER: u8 = 1;
const FORMAT_VER_V2: u8 = 2;
const PCM_V2_MIN_LEVEL: i32 = 10;
const MIN_FRAMES: usize = 16;
const MAX_CHANNELS: u16 = 8;
const PCM_SUBFORMAT_GUID: [u8; 16] = [
    0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00,
    0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavPcmInfo {
    pub channels: u16,
    pub bytes_per_sample: u8,
    pub header_len: usize,
    pub data_len: u64,
}

fn read_u16(b: &[u8], off: usize) -> u16 { u16::from_le_bytes([b[off], b[off + 1]]) }
fn read_u32(b: &[u8], off: usize) -> u32 { u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
fn read_i32(b: &[u8], off: usize) -> i32 { i32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }

/// Parses standard PCM (1) and WAVE_FORMAT_EXTENSIBLE (0xFFFE) 16/24-bit WAV headers.
pub fn parse_wav_pcm_header(head: &[u8]) -> Option<WavPcmInfo> {
    if head.len() < 44 || !head.starts_with(b"RIFF") || &head[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut fmt_info: Option<(u16, u8)> = None;
    while pos + 8 <= head.len() {
        let id = &head[pos..pos + 4];
        let csz = read_u32(head, pos + 4) as usize;
        let body = pos + 8;
        if id == b"fmt " {
            if csz < 16 || body.checked_add(csz).is_none_or(|e| e > head.len()) { return None; }
            let afmt = read_u16(head, body);
            let is_pcm = afmt == 1 || (afmt == 0xFFFE && csz >= 40 && head[body + 24..body + 40] == PCM_SUBFORMAT_GUID);
            if !is_pcm { return None; }
            let ch = read_u16(head, body + 2);
            let block_align = read_u16(head, body + 12);
            let bits = read_u16(head, body + 14);
            let bps = match bits { 16 => 2u8, 24 => 3u8, _ => return None };
            if !(1..=MAX_CHANNELS).contains(&ch) || usize::from(block_align) != usize::from(ch) * usize::from(bps) {
                return None;
            }
            fmt_info = Some((ch, bps));
        } else if id == b"data" {
            let (channels, bytes_per_sample) = fmt_info?;
            return Some(WavPcmInfo { channels, bytes_per_sample, header_len: body, data_len: csz as u64 });
        }
        pos = body.checked_add(csz)?.checked_add(csz & 1)?;
    }
    None
}

fn predict(order: usize, s: &[i32], n: usize) -> i32 {
    match order {
        1 => s[n - 1],
        2 => s[n - 1].wrapping_mul(2).wrapping_sub(s[n - 2]),
        _ => s[n - 1].wrapping_mul(3).wrapping_sub(s[n - 2].wrapping_mul(3)).wrapping_add(s[n - 3]),
    }
}

fn pick_order(samples: &[i32]) -> usize {
    let lim = samples.len().min(4096);
    if lim <= 3 { return 1; }
    let (mut best_k, mut best_cost) = (1usize, u64::MAX);
    for k in 1..=3 {
        let mut cost = 0u64;
        for n in k..lim {
            let r = i64::from(samples[n]) - i64::from(predict(k, samples, n));
            cost = cost.saturating_add(r.unsigned_abs());
        }
        if cost < best_cost { best_cost = cost; best_k = k; }
    }
    best_k
}

pub(crate) fn push_mdl(out: &mut Vec<u8>, data: &[u8], zstd_level: i32) -> Option<()> {
    let raw_len = u32::try_from(data.len()).ok()?;
    let (flag, payload) = if data.is_empty() { (0u8, Vec::new()) } else {
        match zstd_ffi::compress(data, zstd_level) {
            Ok(z) if z.len() < data.len() => (1u8, z),
            _ => (0u8, data.to_vec()),
        }
    };
    let comp_len = u32::try_from(payload.len()).ok()?;
    out.push(flag);
    out.extend_from_slice(&raw_len.to_le_bytes());
    out.extend_from_slice(&comp_len.to_le_bytes());
    out.extend_from_slice(&payload);
    Some(())
}

pub(crate) fn pull_mdl(buf: &[u8], pos: &mut usize) -> Result<Vec<u8>, String> {
    if *pos + 9 > buf.len() { return Err("truncated pcm MDL header".into()); }
    let (flag, raw_len, comp_len) = (buf[*pos], read_u32(buf, *pos + 1) as usize, read_u32(buf, *pos + 5) as usize);
    *pos += 9;
    let end = pos.checked_add(comp_len).ok_or("pcm stream overflow")?;
    if end > buf.len() { return Err("truncated pcm MDL payload".into()); }
    let chunk = &buf[*pos..end];
    *pos = end;
    match flag {
        0 if comp_len == raw_len => Ok(chunk.to_vec()),
        0 => Err("pcm raw stream length mismatch".into()),
        1 => zstd_ffi::decompress(chunk, raw_len),
        _ => Err("invalid pcm MDL flag".into()),
    }
}

fn ms_energy(a: &[i32], b: &[i32]) -> u64 {
    let mut e = 0u64;
    for i in 1..a.len() {
        e = e.saturating_add((i64::from(a[i]) - i64::from(a[i - 1])).unsigned_abs());
        e = e.saturating_add((i64::from(b[i]) - i64::from(b[i - 1])).unsigned_abs());
    }
    e
}

fn apply_ms_pair(chans: &mut [Vec<i32>], l_idx: usize, r_idx: usize) -> bool {
    let raw_e = ms_energy(&chans[l_idx], &chans[r_idx]);
    let n = chans[l_idx].len();
    let (mut m_tmp, mut s_tmp) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let side = chans[l_idx][i].wrapping_sub(chans[r_idx][i]);
        let mid = chans[r_idx][i].wrapping_add(side >> 1);
        m_tmp.push(mid);
        s_tmp.push(side);
    }
    if ms_energy(&m_tmp, &s_tmp) < raw_e {
        chans[l_idx] = m_tmp;
        chans[r_idx] = s_tmp;
        true
    } else {
        false
    }
}

pub(crate) fn encode_v1_channel(out: &mut Vec<u8>, s: &[i32], zstd_level: i32) -> Option<()> {
    let nframes = s.len();
    let order = pick_order(s).min(nframes);
    let nres = nframes - order;
    let mut zz = Vec::with_capacity(nres);
    let mut need_4 = false;
    for n in order..nframes {
        let r = s[n].wrapping_sub(predict(order, s, n));
        let z = ((r << 1) ^ (r >> 31)) as u32;
        if z >= (1 << 24) { need_4 = true; }
        zz.push(z);
    }
    let nplanes = if need_4 { 4usize } else { 3usize };
    out.push(order as u8);
    out.push(nplanes as u8);
    for &w in &s[..order] { out.extend_from_slice(&w.to_le_bytes()); }
    let mut plane = Vec::with_capacity(nres);
    for bi in 0..nplanes {
        plane.clear();
        let sh = bi * 8;
        for &z in &zz { plane.push((z >> sh) as u8); }
        push_mdl(out, &plane, zstd_level)?;
    }
    Some(())
}

pub(crate) fn decode_v1_channel(payload: &[u8], pos: &mut usize, nframes: usize) -> Result<Vec<i32>, String> {
    if *pos + 2 > payload.len() { return Err("truncated pcm channel header".into()); }
    let (order, nplanes) = (usize::from(payload[*pos]), usize::from(payload[*pos + 1]));
    *pos += 2;
    if !(1..=3).contains(&order) || !(3..=4).contains(&nplanes) || order > nframes {
        return Err("invalid pcm channel order or planes".into());
    }
    let mut s = vec![0i32; nframes];
    for slot in &mut s[..order] {
        if *pos + 4 > payload.len() { return Err("truncated pcm warmup".into()); }
        *slot = read_i32(payload, *pos);
        *pos += 4;
    }
    let nres = nframes - order;
    let mut pls = Vec::with_capacity(nplanes);
    for _ in 0..nplanes {
        let pl = pull_mdl(payload, pos)?;
        if pl.len() != nres { return Err("pcm plane length mismatch".into()); }
        pls.push(pl);
    }
    for i in 0..nres {
        let mut z = 0u32;
        for (bi, pl) in pls.iter().enumerate() { z |= u32::from(pl[i]) << (bi * 8); }
        let r = ((z >> 1) as i32) ^ (-((z & 1) as i32));
        let n = order + i;
        s[n] = predict(order, &s, n).wrapping_add(r);
    }
    Ok(s)
}

pub fn encode_pcm_block(
    channels: u16,
    bps: u8,
    hdr_prefix: &[u8],
    pcm: &[u8],
    tail: &[u8],
    zstd_level: i32,
) -> Option<Vec<u8>> {
    if !(bps == 2 || bps == 3) || !(1..=MAX_CHANNELS).contains(&channels) { return None; }
    let (ch, bsz) = (usize::from(channels), usize::from(bps));
    let frame_bytes = ch * bsz;
    if !pcm.len().is_multiple_of(frame_bytes) { return None; }
    let nframes = pcm.len() / frame_bytes;
    if nframes < MIN_FRAMES { return None; }

    let mut raw_chans = vec![Vec::with_capacity(nframes); ch];
    for f in 0..nframes {
        let base = f * frame_bytes;
        for (ci, dst) in raw_chans.iter_mut().enumerate() {
            let p = base + ci * bsz;
            let sample = if bsz == 2 {
                i32::from(i16::from_le_bytes([pcm[p], pcm[p + 1]]))
            } else {
                let raw = (u32::from(pcm[p]) | (u32::from(pcm[p + 1]) << 8) | (u32::from(pcm[p + 2]) << 16)) << 8;
                (raw as i32) >> 8
            };
            dst.push(sample);
        }
    }

    let v2_cand = if zstd_level >= PCM_V2_MIN_LEVEL {
        pcm_lpc::encode_pcm_v2(&raw_chans, bps, hdr_prefix, tail, zstd_level)
    } else {
        None
    };

    let mut chans = raw_chans;
    let mut ms_mask = 0u8;
    if ch >= 2 && apply_ms_pair(&mut chans, 0, 1) {
        ms_mask |= 1;
    }
    if ch >= 6 && apply_ms_pair(&mut chans, 4, 5) {
        ms_mask |= 2;
    }

    let mut out = Vec::with_capacity(hdr_prefix.len() + pcm.len() / 2 + tail.len());
    out.push(FORMAT_VER);
    out.push(channels as u8);
    out.push(bps);
    out.push(ms_mask);
    out.extend_from_slice(&u32::try_from(nframes).ok()?.to_le_bytes());
    push_mdl(&mut out, hdr_prefix, zstd_level)?;
    push_mdl(&mut out, tail, zstd_level)?;

    for s in &chans {
        encode_v1_channel(&mut out, s, zstd_level)?;
    }

    let best = match v2_cand {
        Some(v2) if v2.len() < out.len() => v2,
        _ => out,
    };
    let total_raw = hdr_prefix.len() + pcm.len() + tail.len();
    (best.len() < total_raw).then_some(best)
}

pub fn decode_pcm_block(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.is_empty() { return Err("invalid pcm block header".into()); }
    if payload[0] == FORMAT_VER_V2 {
        return pcm_lpc::decode_pcm_v2(payload, expected_raw_len);
    }
    if payload.len() < 8 || payload[0] != FORMAT_VER { return Err("invalid pcm block header".into()); }
    let (ch, bps, ms_mask) = (usize::from(payload[1]), usize::from(payload[2]), payload[3]);
    let nframes = read_u32(payload, 4) as usize;
    if !(1..=usize::from(MAX_CHANNELS)).contains(&ch) || !(bps == 2 || bps == 3) || (ms_mask & !3) != 0 {
        return Err("invalid pcm block parameters".into());
    }
    if ((ms_mask & 1) != 0 && ch < 2) || ((ms_mask & 2) != 0 && ch < 6) {
        return Err("invalid mid/side mask for channel count".into());
    }
    let mut pos = 8usize;
    let hdr = pull_mdl(payload, &mut pos)?;
    let tail = pull_mdl(payload, &mut pos)?;
    let pcm_len = nframes.checked_mul(ch).and_then(|n| n.checked_mul(bps)).ok_or("pcm size overflow")?;
    let total_len = hdr.len().checked_add(pcm_len).and_then(|n| n.checked_add(tail.len())).ok_or("pcm total overflow")?;
    if total_len != expected_raw_len {
        return Err(format!("pcm decoded length mismatch: {total_len} != {expected_raw_len}"));
    }

    let mut chans = Vec::with_capacity(ch);
    for _ in 0..ch {
        chans.push(decode_v1_channel(payload, &mut pos, nframes)?);
    }
    if pos != payload.len() { return Err("trailing bytes in pcm payload".into()); }

    for (bit, (l_idx, r_idx)) in [(1u8, (0usize, 1usize)), (2u8, (4usize, 5usize))] {
        if (ms_mask & bit) != 0 {
            let n = chans[l_idx].len();
            for i in 0..n {
                let (mid, side) = (chans[l_idx][i], chans[r_idx][i]);
                let r = mid.wrapping_sub(side >> 1);
                let l = r.wrapping_add(side);
                chans[l_idx][i] = l;
                chans[r_idx][i] = r;
            }
        }
    }

    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&hdr);
    for f in 0..nframes {
        for c in &chans {
            let b = c[f].to_le_bytes();
            out.extend_from_slice(&b[..bps]);
        }
    }
    out.extend_from_slice(&tail);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn make_wav(ch: u16, bps: u8, extensible: bool, pcm: &[u8], tail: &[u8]) -> Vec<u8> {
        let fmt_sz = if extensible { 40u32 } else { 16u32 };
        let riff_sz = 4 + 8 + fmt_sz + 8 + pcm.len() as u32 + tail.len() as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&riff_sz.to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&fmt_sz.to_le_bytes());
        out.extend_from_slice(&(if extensible { 0xFFFEu16 } else { 1u16 }).to_le_bytes());
        out.extend_from_slice(&ch.to_le_bytes());
        out.extend_from_slice(&48000u32.to_le_bytes());
        let ba = ch * u16::from(bps);
        out.extend_from_slice(&(48000u32 * u32::from(ba)).to_le_bytes());
        out.extend_from_slice(&ba.to_le_bytes());
        out.extend_from_slice(&(u16::from(bps) * 8).to_le_bytes());
        if extensible {
            out.extend_from_slice(&22u16.to_le_bytes());
            out.extend_from_slice(&(u16::from(bps) * 8).to_le_bytes());
            out.extend_from_slice(&3u32.to_le_bytes());
            out.extend_from_slice(&PCM_SUBFORMAT_GUID);
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(pcm);
        out.extend_from_slice(tail);
        out
    }

    #[test]
    fn header_parsing_and_multiharmonic_round_trip() {
        let mut pcm = Vec::new();
        for i in 0..8000usize {
            let t = i as f64 / 48000.0;
            let l = ((2.0 * std::f64::consts::PI * 220.0 * t).sin() * 2_000_000.0
                + (2.0 * std::f64::consts::PI * 660.0 * t).sin() * 800_000.0) as i32;
            let r = l + ((i % 13) as i32 - 6) * 100;
            pcm.extend_from_slice(&l.to_le_bytes()[..3]);
            pcm.extend_from_slice(&r.to_le_bytes()[..3]);
        }
        let wav = make_wav(2, 3, true, &pcm, b"LIST\x04\x00\x00\x00INFO");
        let info = parse_wav_pcm_header(&wav).expect("parse extensible 24-bit");
        assert_eq!((info.channels, info.bytes_per_sample), (2, 3));
        let end = info.header_len + info.data_len as usize;
        let enc = encode_pcm_block(2, 3, &wav[..info.header_len], &wav[info.header_len..end], &wav[end..], 3).unwrap();
        let zraw = zstd_ffi::compress(&wav, 3).unwrap();
        assert!(enc.len() < zraw.len(), "pcm {} >= zstd {}", enc.len(), zraw.len());
        assert_eq!(decode_pcm_block(&enc, wav.len()).unwrap(), wav);

        let pcm16: Vec<u8> = (0..4000i32).flat_map(|i| ((i * 37) as i16).to_le_bytes()).collect();
        let wav16 = make_wav(1, 2, false, &pcm16, b"");
        let i16h = parse_wav_pcm_header(&wav16).expect("parse 16-bit mono");
        let e16 = encode_pcm_block(1, 2, &wav16[..i16h.header_len], &pcm16, b"", 3).unwrap();
        assert_eq!(decode_pcm_block(&e16, wav16.len()).unwrap(), wav16);
    }

    #[test]
    fn real_sample_24bit_wav_round_trip() {
        let path = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../lab/multimedia/sample_24bit.wav"));
        if !path.exists() { return; }
        let raw = std::fs::read(path).expect("read wav");
        let info = parse_wav_pcm_header(&raw).expect("valid wav pcm");
        let end = info.header_len + info.data_len as usize;
        let enc = encode_pcm_block(info.channels, info.bytes_per_sample, &raw[..info.header_len], &raw[info.header_len..end], &raw[end..], 3).unwrap();
        let dec = decode_pcm_block(&enc, raw.len()).unwrap();
        assert_eq!(dec, raw);
        assert!(enc.len() < raw.len() / 20);
    }

    #[test]
    fn surround_51_24bit_mid_side_round_trip() {
        let mut pcm = Vec::with_capacity(4096 * 18);
        for i in 0..4096usize {
            let t = i as f64 / 48000.0;
            let f = ((2.0 * std::f64::consts::PI * 240.0 * t).sin() * 1_500_000.0) as i32;
            let b = ((2.0 * std::f64::consts::PI * 110.0 * t).sin() * 900_000.0) as i32;
            let s = [f, f + ((i % 7) as i32 - 3) * 40, f / 2, b / 3, b, b + ((i % 5) as i32 - 2) * 30];
            for v in s { pcm.extend_from_slice(&v.to_le_bytes()[..3]); }
        }
        let wav = make_wav(6, 3, true, &pcm, b"");
        let info = parse_wav_pcm_header(&wav).expect("parse 5.1 24-bit");
        let end = info.header_len + info.data_len as usize;
        let enc = encode_pcm_block(6, 3, &wav[..info.header_len], &wav[info.header_len..end], &wav[end..], 3).unwrap();
        assert_eq!(enc[3], 3, "expected both FL/FR and BL/BR mid/side enabled");
        assert_eq!(decode_pcm_block(&enc, wav.len()).unwrap(), wav);
    }
}
