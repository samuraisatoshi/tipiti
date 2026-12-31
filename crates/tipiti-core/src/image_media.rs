// Unified IMG2 image block envelope (broad lossless + opt-in HEVC-T8 DCT; alpha always lossless).
use crate::image_dct::{decode_color_planes_dct, encode_color_planes_dct};
use crate::image_pix::{
    ImageContainer, ImageMeta, ImagePixFmt, ImagePlanes, f32_to_ord, ord_to_f32, pack_image_body,
    unpack_image_body,
};
use crate::raw16_codec::{decode_plane, encode_plane_bits};
use crate::zstd_ffi;

const ENVELOPE_MAGIC: &[u8; 4] = b"IMG2";
const ENVELOPE_VER: u8 = 1;
const HDR_LEN: usize = 28;
const FLAG_LOSSY: u8 = 1;
const FLAG_ALPHA: u8 = 2;
const FLAG_F32_LL: u8 = 4;
const FLAG_TOP_DOWN: u8 = 8;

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
    if *pos + 9 > buf.len() { return Err("truncated IMG2 MDL header".into()); }
    let (flag, raw_len, comp_len) = (buf[*pos], r_u32(buf, *pos + 1) as usize, r_u32(buf, *pos + 5) as usize);
    *pos += 9;
    let end = pos.checked_add(comp_len).ok_or("IMG2 MDL overflow")?;
    if end > buf.len() { return Err("truncated IMG2 MDL payload".into()); }
    let sl = &buf[*pos..end];
    *pos = end;
    match flag {
        0 if comp_len == raw_len => Ok(sl.to_vec()),
        0 => Err("IMG2 raw MDL length mismatch".into()),
        1 => zstd_ffi::decompress(sl, raw_len),
        _ => Err("invalid IMG2 MDL flag".into()),
    }
}

fn enc_f32_plane(vals: &[u32], zstd_level: i32) -> Vec<u8> {
    let n = vals.len();
    let mut bp = vec![0u8; n * 4];
    let mut prev = 0u32;
    for (i, &v) in vals.iter().enumerate() {
        let ord = f32_to_ord(v);
        let d = ord.wrapping_sub(prev);
        prev = ord;
        bp[i] = (d >> 24) as u8;
        bp[n + i] = (d >> 16) as u8;
        bp[2 * n + i] = (d >> 8) as u8;
        bp[3 * n + i] = d as u8;
    }
    let mut out = Vec::new();
    push_mdl(&mut out, &bp, zstd_level);
    out
}

fn dec_f32_plane(blob: &[u8], n: usize) -> Result<Vec<u32>, String> {
    let mut pos = 0usize;
    let bp = pull_mdl(blob, &mut pos)?;
    if pos != blob.len() || bp.len() != n.checked_mul(4).ok_or("f32 plane overflow")? {
        return Err("invalid IMG2 f32 plane length".into());
    }
    let mut out = Vec::with_capacity(n);
    let mut prev = 0u32;
    for i in 0..n {
        let d = (u32::from(bp[i]) << 24) | (u32::from(bp[n + i]) << 16)
            | (u32::from(bp[2 * n + i]) << 8) | u32::from(bp[3 * n + i]);
        let ord = prev.wrapping_add(d);
        prev = ord;
        out.push(ord_to_f32(ord));
    }
    Ok(out)
}

fn pack_blobs(blobs: &[Vec<u8>]) -> Vec<u8> {
    let total = 1 + blobs.len() * 4 + blobs.iter().map(Vec::len).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.push(blobs.len() as u8);
    for b in blobs { out.extend_from_slice(&(b.len() as u32).to_le_bytes()); }
    for b in blobs { out.extend_from_slice(b); }
    out
}

fn split_blobs(blob: &[u8], expected: usize) -> Result<Vec<&[u8]>, String> {
    if blob.is_empty() || blob[0] as usize != expected { return Err("IMG2 plane count mismatch".into()); }
    let tbl_end = 1 + expected * 4;
    if tbl_end > blob.len() { return Err("truncated IMG2 plane table".into()); }
    let (mut out, mut pos) = (Vec::with_capacity(expected), tbl_end);
    for i in 0..expected {
        let ln = r_u32(blob, 1 + i * 4) as usize;
        let end = pos.checked_add(ln).ok_or("IMG2 plane overflow")?;
        if end > blob.len() { return Err("truncated IMG2 plane blob".into()); }
        out.push(&blob[pos..end]);
        pos = end;
    }
    if pos != blob.len() { return Err("trailing bytes in IMG2 plane table".into()); }
    Ok(out)
}

fn enc_alpha_lossless(planes: &ImagePlanes, fmt: ImagePixFmt, zstd_level: i32) -> Vec<u8> {
    let mut out = Vec::new();
    if let Some(af) = &planes.alpha_f32 {
        out.push(2);
        out.extend_from_slice(&enc_f32_plane(af, zstd_level));
    } else if let Some(a) = &planes.alpha {
        if let Some(pb) = encode_plane_bits(a, planes.w, planes.h, fmt.bit_depth(), zstd_level) {
            out.push(1);
            out.extend_from_slice(&pb);
        } else {
            out.push(0);
            let mut raw = Vec::with_capacity(a.len() * if fmt.bit_depth() == 8 { 1 } else { 2 });
            if fmt.bit_depth() == 8 { for &v in a { raw.push(v as u8); } }
            else { for &v in a { raw.extend_from_slice(&(v as u16).to_le_bytes()); } }
            push_mdl(&mut out, &raw, zstd_level);
        }
    }
    out
}

type DecodedAlpha = (Option<Vec<i32>>, Option<Vec<u32>>);
pub type EncodedImageMedia = Option<(Vec<u8>, Option<Vec<u8>>)>;

fn dec_alpha_lossless(blob: &[u8], w: usize, h: usize, fmt: ImagePixFmt) -> Result<DecodedAlpha, String> {
    let (&tag, rest) = blob.split_first().ok_or("empty IMG2 alpha blob")?;
    let n = w.checked_mul(h).ok_or("alpha size overflow")?;
    match tag {
        2 => Ok((None, Some(dec_f32_plane(rest, n)?))),
        1 => Ok((Some(decode_plane(rest, w, h)?), None)),
        0 => {
            let mut pos = 0usize;
            let raw = pull_mdl(rest, &mut pos)?;
            if pos != rest.len() { return Err("trailing bytes in raw alpha".into()); }
            if fmt.bit_depth() == 8 {
                if raw.len() != n { return Err("raw alpha8 length mismatch".into()); }
                Ok((Some(raw.into_iter().map(i32::from).collect()), None))
            } else {
                if raw.len() != n * 2 { return Err("raw alpha16 length mismatch".into()); }
                Ok((Some(raw.as_chunks::<2>().0.iter().map(|c| i32::from(u16::from_le_bytes(*c))).collect()), None))
            }
        }
        _ => Err("unknown IMG2 alpha tag".into()),
    }
}

/// Encodes one image body (with optional prefix/trailer) into an IMG2 envelope.
pub fn encode_image_media_block(
    meta: &ImageMeta,
    prefix: &[u8],
    body: &[u8],
    trailer: &[u8],
    lossy_q: Option<u8>,
    zstd_level: i32,
) -> Result<EncodedImageMedia, String> {
    let lossy = lossy_q.is_some();
    let planes = unpack_image_body(meta, body, lossy)?;
    let f32_ll = !lossy && meta.pix_fmt.is_float32();
    let has_alpha = planes.alpha.is_some() || planes.alpha_f32.is_some();
    if !lossy && (meta.row_stride != 0 || matches!(meta.pix_fmt, ImagePixFmt::Dpx10RgbBeA | ImagePixFmt::Dpx10RgbLeA | ImagePixFmt::Dpx10RgbBeB | ImagePixFmt::Dpx10RgbLeB) || meta.pix_fmt.is_exr())
        && pack_image_body(meta, &planes, false)? != body
    {
        return Ok(None);
    }

    let (color_blob, rebuilt_opt) = if let Some(q) = lossy_q {
        let (cb, rec_color) = encode_color_planes_dct(&planes.color, planes.w, planes.h, planes.bits, q, meta.pix_fmt.is_exr(), zstd_level)?;
        let rp = ImagePlanes {
            w: planes.w, h: planes.h, bits: planes.bits, is_bayer: planes.is_bayer,
            color: rec_color, alpha: planes.alpha.clone(), f32_color: None, alpha_f32: planes.alpha_f32.clone(),
        };
        let rbody = pack_image_body(meta, &rp, true)?;
        let mut full = Vec::with_capacity(prefix.len() + rbody.len() + trailer.len());
        full.extend_from_slice(prefix); full.extend_from_slice(&rbody); full.extend_from_slice(trailer);
        if full.len() != prefix.len() + body.len() + trailer.len() { return Err("lossy rebuilt size mismatch".into()); }
        (cb, Some(full))
    } else if f32_ll {
        let fc = planes.f32_color.as_ref().ok_or("missing f32 color")?;
        let blobs: Vec<Vec<u8>> = fc.iter().map(|c| enc_f32_plane(c, zstd_level)).collect();
        (pack_blobs(&blobs), None)
    } else {
        let (pw, ph, bits) = (planes.w, planes.h, planes.bits);
        let opts: Vec<Option<Vec<u8>>> = if planes.color.len() > 1 && pw.saturating_mul(ph) >= 65_536 {
            std::thread::scope(|s| {
                let hs: Vec<_> = planes.color.iter().map(|p| s.spawn(move || encode_plane_bits(p, pw, ph, bits, zstd_level))).collect();
                hs.into_iter().map(|h| h.join().ok().flatten()).collect()
            })
        } else {
            planes.color.iter().map(|p| encode_plane_bits(p, pw, ph, bits, zstd_level)).collect()
        };
        let mut blobs = Vec::with_capacity(opts.len());
        for o in opts { match o { Some(b) => blobs.push(b), None => return Ok(None) } }
        (pack_blobs(&blobs), None)
    };

    let flags = if lossy { FLAG_LOSSY } else { 0 } | if has_alpha { FLAG_ALPHA } else { 0 }
        | if f32_ll { FLAG_F32_LL } else { 0 } | if meta.top_down { FLAG_TOP_DOWN } else { 0 };
    let mut out = Vec::with_capacity(HDR_LEN + color_blob.len() + 64);
    out.extend_from_slice(ENVELOPE_MAGIC);
    out.extend_from_slice(&[ENVELOPE_VER, flags, meta.pix_fmt.id(), lossy_q.unwrap_or(0)]);
    out.extend_from_slice(&meta.width.to_le_bytes());
    out.extend_from_slice(&meta.height.to_le_bytes());
    out.extend_from_slice(&meta.row_stride.to_le_bytes());
    out.extend_from_slice(&meta.exr_y_min.to_le_bytes());
    out.extend_from_slice(&meta.exr_ch_order);
    push_mdl(&mut out, prefix, zstd_level);
    push_mdl(&mut out, trailer, zstd_level);
    out.extend_from_slice(&(color_blob.len() as u32).to_le_bytes());
    out.extend_from_slice(&color_blob);
    if has_alpha {
        let ab = enc_alpha_lossless(&planes, meta.pix_fmt, zstd_level);
        out.extend_from_slice(&(ab.len() as u32).to_le_bytes());
        out.extend_from_slice(&ab);
    }
    let raw_total = prefix.len() + body.len() + trailer.len();
    if !lossy && out.len() >= raw_total { return Ok(None); }
    Ok(Some((out, rebuilt_opt)))
}

/// Decodes an IMG2 block payload and verifies exact reconstructed byte length.
pub fn decode_image_media_block(payload: &[u8], expected_raw_len: usize) -> Result<Vec<u8>, String> {
    if payload.len() < HDR_LEN || &payload[0..4] != ENVELOPE_MAGIC || payload[4] != ENVELOPE_VER {
        return Err("invalid IMG2 envelope header".into());
    }
    let (flags, quality) = (payload[5], payload[7]);
    let (lossy, has_alpha, f32_ll, top_down) = (
        (flags & FLAG_LOSSY) != 0, (flags & FLAG_ALPHA) != 0,
        (flags & FLAG_F32_LL) != 0, (flags & FLAG_TOP_DOWN) != 0,
    );
    let fmt = ImagePixFmt::from_id(payload[6]).ok_or("unknown IMG2 pix_fmt")?;
    if lossy && !(1..=99).contains(&quality) { return Err("invalid IMG2 lossy quality".into()); }
    if has_alpha != fmt.has_alpha() { return Err("IMG2 alpha flag mismatch".into()); }
    if f32_ll && (lossy || !fmt.is_float32()) { return Err("invalid IMG2 f32_ll flag".into()); }
    let (w, h, row_stride, exr_y_min) = (r_u32(payload, 8), r_u32(payload, 12), r_u32(payload, 16), r_i32(payload, 20));
    let exr_ch_order: [u8; 4] = [payload[24], payload[25], payload[26], payload[27]];
    let body_len = fmt.body_bytes(w as usize, h as usize, row_stride).ok_or("invalid IMG2 geometry")?;
    let mut pos = HDR_LEN;
    let prefix = pull_mdl(payload, &mut pos)?;
    let trailer = pull_mdl(payload, &mut pos)?;
    if prefix.len().checked_add(body_len).and_then(|x| x.checked_add(trailer.len())) != Some(expected_raw_len) {
        return Err("IMG2 expected length mismatch".into());
    }
    if pos + 4 > payload.len() { return Err("truncated IMG2 color length".into()); }
    let clen = r_u32(payload, pos) as usize;
    pos += 4;
    let cend = pos.checked_add(clen).ok_or("IMG2 color overflow")?;
    if cend > payload.len() { return Err("truncated IMG2 color blob".into()); }
    let cblob = &payload[pos..cend];
    pos = cend;
    let ablob = if has_alpha {
        if pos + 4 > payload.len() { return Err("truncated IMG2 alpha length".into()); }
        let alen = r_u32(payload, pos) as usize;
        pos += 4;
        let aend = pos.checked_add(alen).ok_or("IMG2 alpha overflow")?;
        if aend != payload.len() { return Err("IMG2 alpha length mismatch".into()); }
        Some(&payload[pos..aend])
    } else {
        if pos != payload.len() { return Err("trailing bytes in IMG2 payload".into()); }
        None
    };

    let (pw, ph) = if fmt.is_bayer() { (w as usize / 2, h as usize / 2) } else { (w as usize, h as usize) };
    let nplanes = if fmt.is_bayer() { 4 } else if fmt.is_gray() { 1 } else { 3 };
    let bits = if fmt.is_float32() && lossy { 16 } else { fmt.bit_depth() };
    let (alpha, alpha_f32) = match ablob {
        Some(ab) => dec_alpha_lossless(ab, w as usize, h as usize, fmt)?,
        None => (None, None),
    };
    let (color, f32_color) = if lossy {
        (decode_color_planes_dct(cblob, nplanes, pw, ph, bits, quality, fmt.is_exr())?, None)
    } else if f32_ll {
        let sl = split_blobs(cblob, nplanes)?;
        let fc: Result<Vec<Vec<u32>>, String> = sl.into_iter().map(|b| dec_f32_plane(b, pw * ph)).collect();
        (Vec::new(), Some(fc?))
    } else {
        let sl = split_blobs(cblob, nplanes)?;
        let dec: Vec<Result<Vec<i32>, String>> = if sl.len() > 1 && pw.saturating_mul(ph) >= 65_536 {
            std::thread::scope(|s| {
                let hs: Vec<_> = sl.into_iter().map(|b| s.spawn(move || decode_plane(b, pw, ph))).collect();
                hs.into_iter().map(|hj| hj.join().unwrap_or_else(|_| Err("IMG2 decode panicked".into()))).collect()
            })
        } else {
            sl.into_iter().map(|b| decode_plane(b, pw, ph)).collect()
        };
        (dec.into_iter().collect::<Result<Vec<_>, _>>()?, None)
    };

    let meta = ImageMeta {
        container: ImageContainer::Raw, pix_fmt: fmt, width: w, height: h, row_stride,
        top_down, pix_offset: prefix.len() as u64, pix_len: body_len as u64, exr_y_min, exr_ch_order,
    };
    let planes = ImagePlanes { w: pw, h: ph, bits, is_bayer: fmt.is_bayer(), color, alpha, f32_color, alpha_f32 };
    let body = pack_image_body(&meta, &planes, lossy)?;
    let mut out = Vec::with_capacity(expected_raw_len);
    out.extend_from_slice(&prefix); out.extend_from_slice(&body); out.extend_from_slice(&trailer);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_body(fmt: ImagePixFmt, w: usize, h: usize, stride: u32) -> (ImageMeta, Vec<u8>) {
        let ord = if fmt.is_gray() { [0, 255, 255, 255] } else if fmt.has_alpha() { [3, 2, 1, 0] } else { [2, 1, 0, 255] };
        let m = ImageMeta { container: ImageContainer::Raw, pix_fmt: fmt, width: w as u32, height: h as u32, row_stride: stride, top_down: true, pix_offset: 12, pix_len: 0, exr_y_min: 0, exr_ch_order: ord };
        let rs = fmt.row_bytes(w, stride).unwrap();
        let mut body = vec![0u8; rs * h];
        for y in 0..h {
            if fmt.is_exr() {
                let dl = (fmt.exr_channels() * w * if fmt.is_float32() { 4 } else { 2 }) as u32;
                body[y * rs..y * rs + 4].copy_from_slice(&(y as i32).to_le_bytes());
                body[y * rs + 4..y * rs + 8].copy_from_slice(&dl.to_le_bytes());
                let px = &mut body[y * rs + 8..y * rs + rs];
                if fmt.is_float32() {
                    for (i, c) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() { *c = (((i % w + y) as f32) * 0.05).to_le_bytes(); }
                } else {
                    for (i, c) in px.as_chunks_mut::<2>().0.iter_mut().enumerate() { *c = (0x3800u16 + ((i % w) * 3 + y * 5) as u16).to_le_bytes(); }
                }
            } else {
                let valid = fmt.min_row_bytes(w).unwrap();
                for x in 0..valid { body[y * rs + x] = ((x * 5 + y * 7) & 0xFF) as u8; }
            }
        }
        (m, body)
    }

    #[test]
    fn test_img2_roundtrip_and_alpha_lossless_invariant() {
        let cases = [
            (ImagePixFmt::Bgr8, 33, 24, ((33 * 3 + 3) & !3) as u32),
            (ImagePixFmt::Bgra8, 32, 24, 0),
            (ImagePixFmt::Rgba16Le, 32, 24, 0),
            (ImagePixFmt::Bayer16Le, 32, 24, 0),
            (ImagePixFmt::Dpx10RgbBeA, 32, 24, 0),
            (ImagePixFmt::ExrHalfRgba, 32, 24, (8 + 32 * 8) as u32),
            (ImagePixFmt::ExrFloatRgba, 32, 24, (8 + 32 * 16) as u32),
        ];
        for (fmt, w, h, st) in cases {
            let (m, mut body) = mk_body(fmt, w, h, st);
            if matches!(fmt, ImagePixFmt::Dpx10RgbBeA) { for c in body.as_chunks_mut::<4>().0 { c[3] &= 0xFC; } }
            let (pfx, trl) = (b"HEADER123456", b"TRL");
            let total = pfx.len() + body.len() + trl.len();
            if let Some((enc, _)) = encode_image_media_block(&m, pfx, &body, trl, None, 3).unwrap() {
                let dec = decode_image_media_block(&enc, total).unwrap();
                assert_eq!(&dec[pfx.len()..pfx.len() + body.len()], body.as_slice(), "ll {}", fmt.label());
            }
            let (ls, reb) = encode_image_media_block(&m, pfx, &body, trl, Some(52), 3).unwrap().unwrap();
            let reb = reb.unwrap();
            assert_eq!(decode_image_media_block(&ls, total).unwrap(), reb, "ls {}", fmt.label());
            if fmt.has_alpha() {
                let orig_p = unpack_image_body(&m, &body, true).unwrap();
                let dec_p = unpack_image_body(&m, &reb[pfx.len()..pfx.len() + body.len()], true).unwrap();
                assert_eq!(dec_p.alpha, orig_p.alpha, "alpha altered {}", fmt.label());
                assert_eq!(dec_p.alpha_f32, orig_p.alpha_f32, "alpha_f32 altered {}", fmt.label());
            }
            assert!(decode_image_media_block(&ls[..ls.len() - 1], total).is_err());
        }
    }
    #[test]
    fn test_img2_8bit_sharp_edges_improvement_and_compat() {
        let (w, h) = (128usize, 128usize);
        let mut plane = vec![0i32; w * h];
        for y in 0..h {
            for x in 0..w {
                let diag = ((x + y) / 16) % 2 == 0;
                let base = if (x / 16 + y / 16) % 2 == 0 { 24 } else { 220 };
                let tex = ((x * 3 + y * 5) & 7) as i32;
                plane[y * w + x] = (if diag { base } else { (base + 90) % 256 } + tex).min(255);
            }
        }
        let legacy = crate::raw16_codec::encode_plane(&plane, w, h, 3).expect("legacy 8bit");
        let fixed = encode_plane_bits(&plane, w, h, 8, 3).expect("fixed 8bit");
        assert!(matches!(legacy[0], 0 | 1), "legacy tag expected");
        assert!(matches!(fixed[0], 2 | 3), "expected T16 tag 2/3, got {}", fixed[0]);
        assert!(fixed.len() < legacy.len(), "fixed {} >= legacy {}", fixed.len(), legacy.len());
        assert_eq!(decode_plane(&legacy, w, h).unwrap(), plane);
        assert_eq!(decode_plane(&fixed, w, h).unwrap(), plane);
        let raw_len = w * h;
        println!("8bit_edge: raw={raw_len}B legacy_t256={}B fixed_t16={}B delta={}B ({:.2}%)",
            legacy.len(), fixed.len(), fixed.len() as isize - legacy.len() as isize,
            (fixed.len() as f64 - legacy.len() as f64) * 100.0 / legacy.len() as f64);
    }
}
