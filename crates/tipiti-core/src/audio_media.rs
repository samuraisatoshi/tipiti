// Unified AUD2 audio block envelope (broad lossless LPC/float + opt-in MDCT-1024 lossy).
use crate::audio_demux::{AudioSampleFmt, AudioTrackMeta};
use crate::audio_mdct::{decode_channels_mdct, encode_channels_mdct};
use crate::image_pix::{f32_to_ord, ord_to_f32};
use crate::zstd_ffi;

const ENVELOPE_MAGIC: &[u8; 4] = b"AUD2";
const ENVELOPE_VER: u8 = 1;
const HDR_LEN: usize = 20;
const FLAG_LOSSY: u8 = 1;
const FLAG_F32_LL: u8 = 2;

#[inline] fn r_u16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
#[inline] fn r_u32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_i32(b: &[u8], o: usize) -> i32 { i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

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
    if *pos + 9 > buf.len() { return Err("truncated AUD2 MDL header".into()); }
    let (flag, raw_len, comp_len) = (buf[*pos], r_u32(buf, *pos + 1) as usize, r_u32(buf, *pos + 5) as usize);
    *pos += 9;
    let end = pos.checked_add(comp_len).ok_or("AUD2 MDL overflow")?;
    if end > buf.len() { return Err("truncated AUD2 MDL payload".into()); }
    let sl = &buf[*pos..end];
    *pos = end;
    match flag {
        0 if comp_len == raw_len => Ok(sl.to_vec()),
        0 => Err("AUD2 raw MDL length mismatch".into()),
        1 => zstd_ffi::decompress(sl, raw_len),
        _ => Err("invalid AUD2 MDL flag".into()),
    }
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

fn ms_energy(a: &[i32], b: &[i32]) -> u64 {
    let mut e = 0u64;
    for i in 1..a.len() {
        e = e.saturating_add((i64::from(a[i]) - i64::from(a[i - 1])).unsigned_abs());
        e = e.saturating_add((i64::from(b[i]) - i64::from(b[i - 1])).unsigned_abs());
    }
    e
}

fn apply_ms(chans: &mut [Vec<i32>], l: usize, r: usize) -> bool {
    let raw_e = ms_energy(&chans[l], &chans[r]);
    let n = chans[l].len();
    let (mut m_v, mut s_v) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let side = chans[l][i].wrapping_sub(chans[r][i]);
        m_v.push(chans[r][i].wrapping_add(side >> 1));
        s_v.push(side);
    }
    if ms_energy(&m_v, &s_v) < raw_e { chans[l] = m_v; chans[r] = s_v; true } else { false }
}

fn read_sample_i32(b: &[u8], fmt: AudioSampleFmt) -> i32 {
    match fmt {
        AudioSampleFmt::U8 => i32::from(b[0]) - 128,
        AudioSampleFmt::I8 => i32::from(b[0] as i8),
        AudioSampleFmt::I16Le => i32::from(i16::from_le_bytes([b[0], b[1]])),
        AudioSampleFmt::I16Be => i32::from(i16::from_be_bytes([b[0], b[1]])),
        AudioSampleFmt::I24Le => ((u32::from(b[0]) | (u32::from(b[1]) << 8) | (u32::from(b[2]) << 16)) << 8) as i32 >> 8,
        AudioSampleFmt::I24Be => ((u32::from(b[2]) | (u32::from(b[1]) << 8) | (u32::from(b[0]) << 16)) << 8) as i32 >> 8,
        AudioSampleFmt::I32Le => i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        AudioSampleFmt::I32Be => i32::from_be_bytes([b[0], b[1], b[2], b[3]]),
        _ => 0,
    }
}

fn write_sample_i32(v: i32, fmt: AudioSampleFmt, out: &mut Vec<u8>) {
    match fmt {
        AudioSampleFmt::U8 => out.push((v + 128).clamp(0, 255) as u8),
        AudioSampleFmt::I8 => out.push(v.clamp(-128, 127) as i8 as u8),
        AudioSampleFmt::I16Le => out.extend_from_slice(&(v as i16).to_le_bytes()),
        AudioSampleFmt::I16Be => out.extend_from_slice(&(v as i16).to_be_bytes()),
        AudioSampleFmt::I24Le => out.extend_from_slice(&v.to_le_bytes()[..3]),
        AudioSampleFmt::I24Be => { let b = v.to_be_bytes(); out.extend_from_slice(&b[1..4]); }
        AudioSampleFmt::I32Le => out.extend_from_slice(&v.to_le_bytes()),
        AudioSampleFmt::I32Be => out.extend_from_slice(&v.to_be_bytes()),
        _ => {}
    }
}

fn unpack_f64(pcm: &[u8], ch: usize, fmt: AudioSampleFmt) -> Vec<Vec<f64>> {
    let bps = usize::from(fmt.bytes_per_sample());
    let nframes = pcm.len() / (ch * bps);
    let mut chans = vec![Vec::with_capacity(nframes); ch];
    let scale = match fmt {
        AudioSampleFmt::U8 | AudioSampleFmt::I8 => 128.0,
        AudioSampleFmt::I16Le | AudioSampleFmt::I16Be => 32768.0,
        AudioSampleFmt::I24Le | AudioSampleFmt::I24Be => 8_388_608.0,
        AudioSampleFmt::I32Le | AudioSampleFmt::I32Be => 2_147_483_648.0,
        _ => 1.0,
    };
    for f in 0..nframes {
        let base = f * ch * bps;
        for (ci, dst) in chans.iter_mut().enumerate() {
            let sl = &pcm[base + ci * bps..base + (ci + 1) * bps];
            let v = match fmt {
                AudioSampleFmt::F32Le => { let fv = f32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]) as f64; if fv.is_finite() { fv } else { 0.0 } }
                AudioSampleFmt::F32Be => { let fv = f32::from_be_bytes([sl[0], sl[1], sl[2], sl[3]]) as f64; if fv.is_finite() { fv } else { 0.0 } }
                _ => f64::from(read_sample_i32(sl, fmt)) / scale,
            };
            dst.push(v);
        }
    }
    chans
}

fn pack_f64(chans: &[Vec<f64>], fmt: AudioSampleFmt) -> Vec<u8> {
    let (ch, nframes, bps) = (chans.len(), chans[0].len(), usize::from(fmt.bytes_per_sample()));
    let mut out = Vec::with_capacity(nframes * ch * bps);
    for f in 0..nframes {
        for c in chans {
            let v = c[f];
            match fmt {
                AudioSampleFmt::F32Le => out.extend_from_slice(&(v as f32).to_le_bytes()),
                AudioSampleFmt::F32Be => out.extend_from_slice(&(v as f32).to_be_bytes()),
                AudioSampleFmt::U8 => out.push((v * 128.0 + 128.0).round().clamp(0.0, 255.0) as u8),
                AudioSampleFmt::I8 => out.push((v * 128.0).round().clamp(-128.0, 127.0) as i8 as u8),
                AudioSampleFmt::I16Le | AudioSampleFmt::I16Be => write_sample_i32((v * 32768.0).round().clamp(-32768.0, 32767.0) as i32, fmt, &mut out),
                AudioSampleFmt::I24Le | AudioSampleFmt::I24Be => write_sample_i32((v * 8_388_608.0).round().clamp(-8_388_608.0, 8_388_607.0) as i32, fmt, &mut out),
                AudioSampleFmt::I32Le | AudioSampleFmt::I32Be => write_sample_i32((v * 2_147_483_648.0).round().clamp(-2_147_483_648.0, 2_147_483_647.0) as i32, fmt, &mut out),
            }
        }
    }
    out
}

pub type EncodedAudioMedia = Option<(Vec<u8>, Option<Vec<u8>>)>;

/// Encodes one audio chunk (with optional prefix/trailer) into an AUD2 envelope.
pub fn encode_audio_media_block(
    meta: &AudioTrackMeta,
    prefix: &[u8],
    pcm: &[u8],
    trailer: &[u8],
    lossy_q: Option<u8>,
    zstd_level: i32,
) -> Result<EncodedAudioMedia, String> {
    let (ch, bps, fmt) = (usize::from(meta.channels), usize::from(meta.sample_fmt.bytes_per_sample()), meta.sample_fmt);
    let fb = ch * bps;
    if !pcm.len().is_multiple_of(fb) { return Ok(None); }
    let nframes = pcm.len() / fb;
    if nframes < 16 { return Ok(None); }
    let lossy = lossy_q.is_some();
    let f32_ll = !lossy && fmt.is_float();

    let (audio_blob, rebuilt_opt) = if let Some(q) = lossy_q {
        let chans = unpack_f64(pcm, ch, fmt);
        let (cb, rec) = encode_channels_mdct(&chans, q, zstd_level)?;
        let rpcm = pack_f64(&rec, fmt);
        let mut full = Vec::with_capacity(prefix.len() + rpcm.len() + trailer.len());
        full.extend_from_slice(prefix); full.extend_from_slice(&rpcm); full.extend_from_slice(trailer);
        if full.len() != prefix.len() + pcm.len() + trailer.len() { return Err("lossy audio size mismatch".into()); }
        (cb, Some(full))
    } else if f32_ll {
        let mut ab = Vec::new();
        for ci in 0..ch {
            let mut bp = vec![0u8; nframes * 4];
            let mut prev = 0u32;
            for f in 0..nframes {
                let sl = &pcm[(f * ch + ci) * 4..(f * ch + ci + 1) * 4];
                let raw = if fmt.is_be() { u32::from_be_bytes([sl[0], sl[1], sl[2], sl[3]]) } else { u32::from_le_bytes([sl[0], sl[1], sl[2], sl[3]]) };
                let ord = f32_to_ord(raw);
                let d = ord.wrapping_sub(prev); prev = ord;
                bp[f] = (d >> 24) as u8; bp[nframes + f] = (d >> 16) as u8;
                bp[2 * nframes + f] = (d >> 8) as u8; bp[3 * nframes + f] = d as u8;
            }
            push_mdl(&mut ab, &bp, zstd_level);
        }
        (ab, None)
    } else {
        let mut chans = vec![Vec::with_capacity(nframes); ch];
        for f in 0..nframes {
            for (ci, dst) in chans.iter_mut().enumerate() {
                dst.push(read_sample_i32(&pcm[(f * ch + ci) * bps..], fmt));
            }
        }
        let mut ms_mask = 0u8;
        if ch >= 2 && apply_ms(&mut chans, 0, 1) { ms_mask |= 1; }
        if ch >= 6 && apply_ms(&mut chans, 4, 5) { ms_mask |= 2; }
        let mut ab = vec![ms_mask];
        for s in &chans {
            let order = pick_order(s);
            let nres = nframes - order;
            let (mut zz, mut max_z) = (Vec::with_capacity(nres), 0u32);
            for n in order..nframes {
                let r = s[n].wrapping_sub(predict(order, s, n));
                let z = ((r << 1) ^ (r >> 31)) as u32;
                max_z = max_z.max(z); zz.push(z);
            }
            let np = if max_z >= (1 << 24) { 4 } else if max_z >= (1 << 16) { 3 } else if max_z >= (1 << 8) { 2 } else { 1 };
            ab.push(order as u8); ab.push(np as u8);
            for &w in &s[..order] { ab.extend_from_slice(&w.to_le_bytes()); }
            let mut pl = Vec::with_capacity(nres);
            for bi in 0..np { pl.clear(); for &z in &zz { pl.push((z >> (bi * 8)) as u8); } push_mdl(&mut ab, &pl, zstd_level); }
        }
        (ab, None)
    };

    let flags = if lossy { FLAG_LOSSY } else { 0 } | if f32_ll { FLAG_F32_LL } else { 0 };
    let mut out = Vec::with_capacity(HDR_LEN + audio_blob.len() + 64);
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(&[ENVELOPE_VER, flags, fmt.id(), lossy_q.unwrap_or(0)]);
    out.extend_from_slice(&meta.channels.to_le_bytes());
    out.extend_from_slice(&meta.sample_rate.to_le_bytes());
    out.extend_from_slice(&(nframes as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    push_mdl(&mut out, prefix, zstd_level);
    push_mdl(&mut out, trailer, zstd_level);
    out.extend_from_slice(&(audio_blob.len() as u32).to_le_bytes());
    out.extend_from_slice(&audio_blob);
    let raw_total = prefix.len() + pcm.len() + trailer.len();
    if !lossy && out.len() >= raw_total { return Ok(None); }
    Ok(Some((out, rebuilt_opt)))
}

/// Decodes an AUD2 block payload and verifies exact reconstructed byte length.
pub fn decode_audio_media_block(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < HDR_LEN || &payload[0..4] != ENVELOPE_MAGIC || payload[4] != ENVELOPE_VER {
        return Err("invalid AUD2 envelope header".into());
    }
    let (flags, quality) = (payload[5], payload[7]);
    let (lossy, f32_ll) = ((flags & FLAG_LOSSY) != 0, (flags & FLAG_F32_LL) != 0);
    let fmt = AudioSampleFmt::from_id(payload[6]).ok_or("unknown AUD2 sample_fmt")?;
    let (ch, nframes) = (usize::from(r_u16(payload, 8)), r_u32(payload, 14) as usize);
    if !(1..=8).contains(&ch) || nframes == 0 || (lossy && !(1..=99).contains(&quality)) {
        return Err("invalid AUD2 parameters".into());
    }
    let mut pos = HDR_LEN;
    let prefix = pull_mdl(payload, &mut pos)?;
    let trailer = pull_mdl(payload, &mut pos)?;
    let pcm_len = nframes.checked_mul(ch).and_then(|n| n.checked_mul(usize::from(fmt.bytes_per_sample()))).ok_or("AUD2 size overflow")?;
    if prefix.len().checked_add(pcm_len).and_then(|x| x.checked_add(trailer.len())) != Some(expected_raw_len) {
        return Err("AUD2 expected length mismatch".into());
    }
    if pos + 4 > payload.len() { return Err("truncated AUD2 blob len".into()); }
    let alen = r_u32(payload, pos) as usize;
    pos += 4;
    if pos.checked_add(alen) != Some(payload.len()) { return Err("AUD2 blob length mismatch".into()); }
    let ab = &payload[pos..];

    let pcm = if lossy {
        pack_f64(&decode_channels_mdct(ab, ch, nframes)?, fmt)
    } else if f32_ll {
        let (mut p, mut out) = (0usize, vec![0u8; pcm_len]);
        for ci in 0..ch {
            let bp = pull_mdl(ab, &mut p)?;
            if bp.len() != nframes * 4 { return Err("AUD2 f32 plane length mismatch".into()); }
            let mut prev = 0u32;
            for f in 0..nframes {
                let d = (u32::from(bp[f]) << 24) | (u32::from(bp[nframes + f]) << 16)
                    | (u32::from(bp[2 * nframes + f]) << 8) | u32::from(bp[3 * nframes + f]);
                let ord = prev.wrapping_add(d); prev = ord;
                let u = ord_to_f32(ord);
                let dst = &mut out[(f * ch + ci) * 4..(f * ch + ci + 1) * 4];
                dst.copy_from_slice(&if fmt.is_be() { u.to_be_bytes() } else { u.to_le_bytes() });
            }
        }
        if p != ab.len() { return Err("trailing bytes in AUD2 f32".into()); }
        out
    } else {
        if ab.is_empty() { return Err("empty AUD2 integer blob".into()); }
        let (ms_mask, mut p) = (ab[0], 1usize);
        let mut chans = Vec::with_capacity(ch);
        for _ in 0..ch {
            if p + 2 > ab.len() { return Err("truncated AUD2 ch header".into()); }
            let (order, np) = (usize::from(ab[p]), usize::from(ab[p + 1])); p += 2;
            if !(1..=3).contains(&order) || !(1..=4).contains(&np) || order > nframes { return Err("bad AUD2 lpc".into()); }
            let mut s = vec![0i32; nframes];
            for slot in &mut s[..order] { if p + 4 > ab.len() { return Err("truncated AUD2 warmup".into()); } *slot = r_i32(ab, p); p += 4; }
            let nres = nframes - order;
            let mut pls = Vec::with_capacity(np);
            for _ in 0..np { let pl = pull_mdl(ab, &mut p)?; if pl.len() != nres { return Err("AUD2 plane mismatch".into()); } pls.push(pl); }
            for i in 0..nres {
                let mut z = 0u32;
                for (bi, pl) in pls.iter().enumerate() { z |= u32::from(pl[i]) << (bi * 8); }
                let r = ((z >> 1) as i32) ^ (-((z & 1) as i32));
                s[order + i] = predict(order, &s, order + i).wrapping_add(r);
            }
            chans.push(s);
        }
        if p != ab.len() { return Err("trailing bytes in AUD2 int".into()); }
        for (bit, (l, r)) in [(1u8, (0, 1)), (2u8, (4, 5))] {
            if (ms_mask & bit) != 0 && r < ch {
                for i in 0..nframes { let (m, s) = (chans[l][i], chans[r][i]); let rv = m.wrapping_sub(s >> 1); chans[l][i] = rv.wrapping_add(s); chans[r][i] = rv; }
            }
        }
        let mut out = Vec::with_capacity(pcm_len);
        for f in 0..nframes { for c in &chans { write_sample_i32(c[f], fmt, &mut out); } }
        out
    };
    let mut out = Vec::with_capacity(expected_raw_len);
    out.extend_from_slice(&prefix); out.extend_from_slice(&pcm); out.extend_from_slice(&trailer);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio_demux::AudioContainer;

    #[test]
    fn test_aud2_all_sample_formats_lossless_and_lossy() {
        for id in 0..=9u8 {
            let fmt = AudioSampleFmt::from_id(id).unwrap();
            let ch = if fmt == AudioSampleFmt::I24Le { 6u16 } else { 2u16 };
            let nframes = 4096usize;
            let mut chans = vec![Vec::with_capacity(nframes); usize::from(ch)];
            for i in 0..nframes {
                let t = i as f64 / 48000.0;
                for (ci, c) in chans.iter_mut().enumerate() {
                    c.push(0.5 * (2.0 * std::f64::consts::PI * (220.0 + ci as f64 * 40.0) * t).sin());
                }
            }
            let pcm = pack_f64(&chans, fmt);
            let m = AudioTrackMeta { container: AudioContainer::Wav, sample_fmt: fmt, channels: ch, sample_rate: 48000, data_offset: 8, data_len: pcm.len() as u64 };
            let total = 8 + pcm.len() + 4;
            if let Some((enc, _)) = encode_audio_media_block(&m, b"HDR12345", &pcm, b"TAIL", None, 3).unwrap() {
                assert_eq!(decode_audio_media_block(&enc, total).unwrap()[8..8 + pcm.len()], pcm[..], "ll {}", fmt.label());
            }
            let (ls, reb) = encode_audio_media_block(&m, b"HDR12345", &pcm, b"TAIL", Some(68), 3).unwrap().unwrap();
            assert_eq!(decode_audio_media_block(&ls, total).unwrap(), reb.unwrap(), "ls {}", fmt.label());
            assert!(decode_audio_media_block(&ls[..ls.len() - 1], total).is_err());
        }
    }
}
