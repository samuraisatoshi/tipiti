// Unified VID2 GOP envelope (broad lossless + opt-in HEVC-T8 DCT lossy) for AVI/Y4M/MOV/MKV.
use crate::avi_codec::AviGopSegment;
use crate::pcm_codec;
use crate::video_ctx::VeCtx;
use crate::video_demux::VideoTrackMeta;
use crate::video_dct::{decode_gop_dct, encode_gop_dct};
use crate::video_mc::decode_frame_h5;
use crate::video_pix::{
    PlanarFrame, VideoPixFmt, pack_from_planar, pack_from_planar_lossy, unpack_to_planar,
    unpack_to_planar_lossy,
};
use crate::video_v6::{decode_gop_v6, encode_gop_v6};
use crate::zstd_ffi;

const ENVELOPE_MAGIC: &[u8; 4] = b"VID2";
const HDR_LEN: usize = 26;

#[inline] fn r_u32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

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
    if *pos + 9 > buf.len() { return Err("truncated VID2 MDL header".into()); }
    let (flag, raw_len, comp_len) = (buf[*pos], r_u32(buf, *pos + 1) as usize, r_u32(buf, *pos + 5) as usize);
    *pos += 9;
    let end = pos.checked_add(comp_len).ok_or("VID2 MDL overflow")?;
    if end > buf.len() { return Err("truncated VID2 MDL payload".into()); }
    let sl = &buf[*pos..end];
    *pos = end;
    match flag {
        0 if comp_len == raw_len => Ok(sl.to_vec()),
        0 => Err("VID2 raw MDL length mismatch".into()),
        1 => zstd_ffi::decompress(sl, raw_len),
        _ => Err("invalid VID2 MDL flag".into()),
    }
}

fn pf_to_i420(pf: &PlanarFrame) -> Vec<u8> {
    let mut out = Vec::with_capacity(pf.y.len() + pf.u.len() + pf.v.len());
    out.extend(pf.y.iter().map(|&s| s as u8));
    out.extend(pf.u.iter().map(|&s| s as u8));
    out.extend(pf.v.iter().map(|&s| s as u8));
    out
}

fn i420_to_pf(buf: &[u8], w: usize, h: usize) -> PlanarFrame {
    let (cw, ch, y_sz) = (w / 2, h / 2, w * h);
    let uv_sz = cw * ch;
    PlanarFrame {
        w, h, cw, ch, bits: 8,
        y: buf[..y_sz].iter().map(|&b| u16::from(b)).collect(),
        u: buf[y_sz..y_sz + uv_sz].iter().map(|&b| u16::from(b)).collect(),
        v: buf[y_sz + uv_sz..y_sz + 2 * uv_sz].iter().map(|&b| u16::from(b)).collect(),
    }
}

fn encode_planar_ll(frames: &[PlanarFrame], zstd_level: i32) -> Option<Vec<u8>> {
    let bits = frames[0].bits;
    let (mut hi, mut lo) = (Vec::new(), Vec::new());
    let encode_plane = |cur: &[u16], prev: Option<&[u16]>, pw: usize, ph: usize, hi: &mut Vec<u8>, lo: &mut Vec<u8>| {
        if let Some(pr) = prev {
            for i in 0..cur.len() {
                let d = cur[i].wrapping_sub(pr[i]);
                if bits == 8 { lo.push(d as u8); } else { lo.push(d as u8); hi.push((d >> 8) as u8); }
            }
        } else {
            for y in 0..ph {
                for x in 0..pw {
                    let pred = if x > 0 { cur[y * pw + x - 1] } else if y > 0 { cur[(y - 1) * pw] } else { 0 };
                    let d = cur[y * pw + x].wrapping_sub(pred);
                    if bits == 8 { lo.push(d as u8); } else { lo.push(d as u8); hi.push((d >> 8) as u8); }
                }
            }
        }
    };
    let mut prev: Option<&PlanarFrame> = None;
    for f in frames {
        encode_plane(&f.y, prev.map(|p| p.y.as_slice()), f.w, f.h, &mut hi, &mut lo);
        encode_plane(&f.u, prev.map(|p| p.u.as_slice()), f.cw, f.ch, &mut hi, &mut lo);
        encode_plane(&f.v, prev.map(|p| p.v.as_slice()), f.cw, f.ch, &mut hi, &mut lo);
        prev = Some(f);
    }
    let mut raw = Vec::with_capacity(hi.len() + lo.len());
    raw.extend_from_slice(&hi);
    raw.extend_from_slice(&lo);
    let comp = zstd_ffi::compress(&raw, zstd_level).ok()?;
    let mut out = Vec::with_capacity(5 + comp.len());
    out.push(1);
    out.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    out.extend_from_slice(&comp);
    Some(out)
}

fn decode_planar_ll(blob: &[u8], n_frames: usize, fmt: VideoPixFmt, w: usize, h: usize) -> Result<Vec<PlanarFrame>, String> {
    if blob.len() < 5 { return Err("truncated planar lossless payload".into()); }
    let raw_len = r_u32(blob, 1) as usize;
    let (cw, ch, bits) = { let (cw, ch) = fmt.chroma_dims(w, h); (cw, ch, fmt.bit_depth()) };
    let (y_sz, uv_sz) = (w * h, cw * ch);
    let per_fr = y_sz + 2 * uv_sz;
    let exp_samples = n_frames.checked_mul(per_fr).ok_or("sample count overflow")?;
    let exp_bytes = if bits == 8 { exp_samples } else { exp_samples.checked_mul(2).ok_or("byte overflow")? };
    if raw_len != exp_bytes { return Err("VID2 planar lossless size mismatch".into()); }
    let raw = zstd_ffi::decompress(&blob[5..], raw_len)?;
    let (hi, lo) = if bits == 8 { (&[][..], raw.as_slice()) } else { raw.split_at(exp_samples) };
    let mut idx = 0usize;
    let mut out = Vec::with_capacity(n_frames);
    let mask = if bits == 8 { 0xFFu16 } else { 0xFFFFu16 };
    let dec_plane = |prev: Option<&[u16]>, pw: usize, ph: usize, idx: &mut usize| -> Vec<u16> {
        let mut p = vec![0u16; pw * ph];
        if let Some(pr) = prev {
            for i in 0..p.len() {
                let d = if bits == 8 { u16::from(lo[*idx]) } else { u16::from(lo[*idx]) | (u16::from(hi[*idx]) << 8) };
                *idx += 1;
                p[i] = pr[i].wrapping_add(d) & mask;
            }
        } else {
            for y in 0..ph {
                for x in 0..pw {
                    let pred = if x > 0 { p[y * pw + x - 1] } else if y > 0 { p[(y - 1) * pw] } else { 0 };
                    let d = if bits == 8 { u16::from(lo[*idx]) } else { u16::from(lo[*idx]) | (u16::from(hi[*idx]) << 8) };
                    *idx += 1;
                    p[y * pw + x] = pred.wrapping_add(d) & mask;
                }
            }
        }
        p
    };
    for fi in 0..n_frames {
        let prev = if fi > 0 { Some(&out[fi - 1]) } else { None };
        let y = dec_plane(prev.map(|p: &PlanarFrame| p.y.as_slice()), w, h, &mut idx);
        let u = dec_plane(prev.map(|p: &PlanarFrame| p.u.as_slice()), cw, ch, &mut idx);
        let v = dec_plane(prev.map(|p: &PlanarFrame| p.v.as_slice()), cw, ch, &mut idx);
        out.push(PlanarFrame { w, h, cw, ch, bits, y, u, v });
    }
    Ok(out)
}

pub type EncodedVideoGop = (Vec<u8>, Option<Vec<u8>>);

/// Encodes one broad video GOP segment (lossless or opt-in HEVC-T8 DCT lossy).
pub fn encode_video_media_gop(
    meta: &VideoTrackMeta,
    seg: &AviGopSegment,
    raw: &[u8],
    lossy_q: Option<u8>,
    zstd_level: i32,
) -> Result<Option<EncodedVideoGop>, String> {
    let (w, h, fmt) = (meta.width as usize, meta.height as usize, meta.pix_fmt);
    let (mut skel, mut span_bytes, mut audio_joined) = (Vec::new(), Vec::with_capacity(seg.spans.len() * 9), Vec::new());
    let (mut frames, mut i420_slices, mut cursor) = (Vec::new(), Vec::new(), 0usize);
    let zero_copy_i420 = lossy_q.is_none() && fmt == VideoPixFmt::I420;

    for s in &seg.spans {
        let (off, len) = (s.rel_off as usize, s.len as usize);
        let end = off.checked_add(len).ok_or("VID2 span overflow")?;
        if off < cursor || end > raw.len() { return Err("VID2 span out of bounds".into()); }
        skel.extend_from_slice(&raw[cursor..off]);
        span_bytes.extend_from_slice(&s.rel_off.to_le_bytes());
        span_bytes.extend_from_slice(&s.len.to_le_bytes());
        span_bytes.push(s.kind);
        let data = &raw[off..end];
        if s.kind == 0 {
            if zero_copy_i420 {
                if data.len() != w * h * 3 / 2 { return Ok(None); }
                i420_slices.push(data);
            } else {
                let pf = if lossy_q.is_some() { unpack_to_planar_lossy(fmt, w, h, data)? } else { unpack_to_planar(fmt, w, h, data)? };
                if lossy_q.is_none() && pack_from_planar(fmt, &pf)? != data { return Ok(None); }
                frames.push(pf);
            }
        } else {
            audio_joined.extend_from_slice(data);
        }
        cursor = end;
    }
    skel.extend_from_slice(&raw[cursor..]);
    let n_frames = if zero_copy_i420 { i420_slices.len() } else { frames.len() };
    if n_frames == 0 { return Ok(None); }

    let (video_payload, rebuilt) = if let Some(q) = lossy_q {
        let (blob, rec_frames) = encode_gop_dct(&frames, q, zstd_level)?;
        let mut rbuf = raw.to_vec();
        let mut vi = 0usize;
        for s in &seg.spans {
            if s.kind == 0 {
                let packed = pack_from_planar_lossy(fmt, &rec_frames[vi])?;
                rbuf[s.rel_off as usize..s.rel_off as usize + s.len as usize].copy_from_slice(&packed);
                vi += 1;
            }
        }
        let mut vp = Vec::with_capacity(4 + blob.len());
        vp.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        vp.extend_from_slice(&blob);
        (vp, Some(rbuf))
    } else if zero_copy_i420 {
        (encode_gop_v6(&i420_slices, w, h, zstd_level)?, None)
    } else if matches!(fmt, VideoPixFmt::Yv12 | VideoPixFmt::Nv12) {
        let bufs: Vec<Vec<u8>> = frames.iter().map(pf_to_i420).collect();
        let refs: Vec<&[u8]> = bufs.iter().map(Vec::as_slice).collect();
        (encode_gop_v6(&refs, w, h, zstd_level)?, None)
    } else {
        let Some(vp) = encode_planar_ll(&frames, zstd_level) else { return Ok(None); };
        (vp, None)
    };

    let mut out = Vec::with_capacity(HDR_LEN + raw.len() / 2);
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.push(u8::from(lossy_q.is_some()));
    out.push(lossy_q.unwrap_or(0));
    out.push(fmt as u8);
    out.extend_from_slice(&meta.width.to_le_bytes());
    out.extend_from_slice(&meta.height.to_le_bytes());
    out.extend_from_slice(&(n_frames as u32).to_le_bytes());
    out.extend_from_slice(&(seg.spans.len() as u32).to_le_bytes());
    match meta.audio {
        Some(a) => { out.extend_from_slice(&a.channels.to_le_bytes()); out.push(a.bytes_per_sample); }
        None => { out.extend_from_slice(&0u16.to_le_bytes()); out.push(0); }
    }
    push_mdl(&mut out, &skel, zstd_level);
    push_mdl(&mut out, &span_bytes, zstd_level);
    if !audio_joined.is_empty() {
        let pcm_try = meta.audio.and_then(|a| pcm_codec::encode_pcm_block(a.channels, a.bytes_per_sample, &[], &audio_joined, &[], zstd_level));
        let z_try = zstd_ffi::compress(&audio_joined, zstd_level).ok().filter(|z| z.len() < audio_joined.len());
        match (pcm_try, z_try) {
            (Some(p), Some(z)) if p.len() <= z.len() => { out.push(2); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(p.len() as u32).to_le_bytes()); out.extend_from_slice(&p); }
            (Some(p), None) if p.len() < audio_joined.len() => { out.push(2); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(p.len() as u32).to_le_bytes()); out.extend_from_slice(&p); }
            (_, Some(z)) => { out.push(1); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(z.len() as u32).to_le_bytes()); out.extend_from_slice(&z); }
            _ => { out.push(0); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&(audio_joined.len() as u32).to_le_bytes()); out.extend_from_slice(&audio_joined); }
        }
    } else { out.push(0); out.extend_from_slice(&0u32.to_le_bytes()); out.extend_from_slice(&0u32.to_le_bytes()); }
    out.extend_from_slice(&video_payload);
    Ok((out.len() < raw.len()).then_some((out, rebuilt)))
}

/// Decodes a VID2 GOP payload back to exact container bytes (`raw_len`).
pub fn decode_video_media_gop(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < HDR_LEN || &payload[0..4] != ENVELOPE_MAGIC { return Err("invalid VID2 video envelope".into()); }
    let (flags, quality) = (payload[4], payload[5]);
    let fmt = VideoPixFmt::from_id(payload[6]).ok_or("unknown VID2 pixel format")?;
    let (w, h) = (r_u32(payload, 7) as usize, r_u32(payload, 11) as usize);
    let (n_frames, n_spans) = (r_u32(payload, 15) as usize, r_u32(payload, 19) as usize);
    if w == 0 || h == 0 || w > 16384 || h > 16384 || !w.is_multiple_of(2) || !h.is_multiple_of(2) {
        return Err("invalid VID2 dimensions".into());
    }
    if n_frames > 10_000 || n_spans > 100_000 {
        return Err("VID2 frame/span count exceeds limit".into());
    }
    let mut pos = HDR_LEN;
    let skel = pull_mdl(payload, &mut pos)?;
    let span_bytes = pull_mdl(payload, &mut pos)?;
    if n_spans.checked_mul(9).is_none_or(|b| span_bytes.len() != b) { return Err("VID2 span table mismatch".into()); }
    if pos + 9 > payload.len() { return Err("truncated VID2 audio header".into()); }
    let (a_mode, a_raw_len, a_comp_len) = (payload[pos], r_u32(payload, pos + 1) as usize, r_u32(payload, pos + 5) as usize);
    pos += 9;
    let a_end = pos.checked_add(a_comp_len).ok_or("VID2 audio overflow")?;
    if a_end > payload.len() { return Err("truncated VID2 audio payload".into()); }
    let audio = match a_mode {
        0 if a_comp_len == a_raw_len => payload[pos..a_end].to_vec(),
        1 => zstd_ffi::decompress(&payload[pos..a_end], a_raw_len)?,
        2 => pcm_codec::decode_pcm_block(&payload[pos..a_end], a_raw_len)?,
        _ => return Err("invalid VID2 audio mode".into()),
    };
    pos = a_end;
    let vp = &payload[pos..];

    let is_lossy = (flags & 1) != 0;
    let mut raw_i420: Option<Vec<Vec<u8>>> = None;
    let frames = if is_lossy {
        if vp.len() < 4 { return Err("truncated VID2 lossy blob".into()); }
        let blen = r_u32(vp, 0) as usize;
        if 4 + blen != vp.len() { return Err("VID2 lossy length mismatch".into()); }
        let (cw, ch) = fmt.chroma_dims(w, h);
        decode_gop_dct(&vp[4..], n_frames, w, h, cw, ch, fmt.bit_depth(), quality)?
    } else if vp.first() == Some(&0) {
        let (mut ctx, mut vp_pos, mut prev, mut out) = (VeCtx::new(), 1usize, None::<Vec<u8>>, Vec::with_capacity(n_frames));
        for fi in 0..n_frames {
            if vp_pos + 4 > vp.len() { return Err("truncated VID2 H5 frame".into()); }
            let flen = r_u32(vp, vp_pos) as usize;
            vp_pos += 4;
            if vp_pos + flen > vp.len() { return Err("truncated VID2 H5 payload".into()); }
            let fr = decode_frame_h5(&mut ctx, &vp[vp_pos..vp_pos + flen], prev.as_deref(), w, h, fi == 0)?;
            vp_pos += flen;
            out.push(i420_to_pf(&fr, w, h));
            prev = Some(fr);
        }
        if vp_pos != vp.len() { return Err("trailing VID2 H5 bytes".into()); }
        out
    } else if vp.first() == Some(&1) {
        decode_planar_ll(vp, n_frames, fmt, w, h)?
    } else if vp.first() == Some(&2) {
        let decoded = decode_gop_v6(vp, n_frames, w, h)?;
        if fmt == VideoPixFmt::I420 {
            raw_i420 = Some(decoded);
            Vec::new()
        } else {
            decoded.iter().map(|b| i420_to_pf(b, w, h)).collect()
        }
    } else {
        return Err("invalid VID2 video mode".into());
    };

    let mut out = vec![0u8; expected_raw_len];
    let (mut cursor, mut spos, mut apos, mut vi) = (0usize, 0usize, 0usize, 0usize);
    for i in 0..n_spans {
        let base = i * 9;
        let (off, len, kind) = (r_u32(&span_bytes, base) as usize, r_u32(&span_bytes, base + 4) as usize, span_bytes[base + 8]);
        let end = off.checked_add(len).filter(|&e| e <= expected_raw_len).ok_or("VID2 span out of bounds")?;
        let gap = off.checked_sub(cursor).ok_or("VID2 span overlap")?;
        if spos + gap > skel.len() { return Err("VID2 skeleton gap overflow".into()); }
        out[cursor..off].copy_from_slice(&skel[spos..spos + gap]);
        spos += gap;
        if kind == 0 {
            if let Some(ref ri) = raw_i420 {
                if vi >= ri.len() { return Err("VID2 extra video span".into()); }
                if ri[vi].len() != len { return Err("VID2 video span length mismatch".into()); }
                out[off..end].copy_from_slice(&ri[vi]);
            } else {
                if vi >= frames.len() { return Err("VID2 extra video span".into()); }
                let packed = if is_lossy { pack_from_planar_lossy(fmt, &frames[vi])? } else { pack_from_planar(fmt, &frames[vi])? };
                if packed.len() != len { return Err("VID2 video span length mismatch".into()); }
                out[off..end].copy_from_slice(&packed);
            }
            vi += 1;
        } else {
            if apos + len > audio.len() { return Err("VID2 audio slice overflow".into()); }
            out[off..end].copy_from_slice(&audio[apos..apos + len]);
            apos += len;
        }
        cursor = end;
    }
    if vi != n_frames || spos + (expected_raw_len - cursor) != skel.len() { return Err("VID2 tail mismatch".into()); }
    out[cursor..].copy_from_slice(&skel[spos..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::video_demux::{build_synth_y4m, scan_video_gop_segments};
    use std::fs::File;

    #[test]
    fn test_vid2_y4m_lossless_and_lossy_parity() {
        for ctag in ["420", "422p10"] {
            let y4m = build_synth_y4m(64, 48, ctag, 4);
            let p = std::env::temp_dir().join(format!("tipiti_vid2_{ctag}.y4m"));
            std::fs::write(&p, &y4m).unwrap();
            let mut f = File::open(&p).unwrap();
            let (meta, segs) = scan_video_gop_segments(&mut f, y4m.len() as u64).unwrap().unwrap();
            let _ = std::fs::remove_file(&p);
            let seg = &segs[0];
            let (ll_enc, _) = encode_video_media_gop(&meta, seg, &y4m, None, 3).unwrap().unwrap();
            let ll_dec = decode_video_media_gop(&ll_enc, y4m.len()).unwrap();
            assert_eq!(ll_dec, y4m, "lossless mismatch {ctag}");

            let (ls_enc, ls_rebuilt) = encode_video_media_gop(&meta, seg, &y4m, Some(68), 3).unwrap().unwrap();
            let ls_dec = decode_video_media_gop(&ls_enc, y4m.len()).unwrap();
            assert_eq!(ls_dec, ls_rebuilt.unwrap(), "lossy drift {ctag}");
            assert!(ls_enc.len() < y4m.len());
        }
    }
}
