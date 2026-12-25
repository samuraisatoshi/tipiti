// Professional uncompressed image header parsers: TIFF, DNG/TIFF-EP, DPX, and OpenEXR.
use crate::image_pix::{ImageContainer, ImageMeta, ImagePixFmt};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

#[inline] fn r_u16(b: &[u8], o: usize, be: bool) -> u16 {
    if be { u16::from_be_bytes([b[o], b[o + 1]]) } else { u16::from_le_bytes([b[o], b[o + 1]]) }
}
#[inline] fn r_u32(b: &[u8], o: usize, be: bool) -> u32 {
    if be { u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) } else { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
}
#[inline] fn r_i32_le(b: &[u8], o: usize) -> i32 { i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_u32_le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }

enum TiffSrc<'a> { Slice(&'a [u8]), File(&'a mut File, u64) }

impl TiffSrc<'_> {
    fn read_at(&mut self, off: u64, len: usize) -> Option<Vec<u8>> {
        if len > 4 * 1024 * 1024 { return None; }
        match self {
            Self::Slice(b) => {
                let s = usize::try_from(off).ok()?;
                b.get(s..s.checked_add(len)?).map(|x| x.to_vec())
            }
            Self::File(f, fsz) => {
                if off.checked_add(len as u64)? > *fsz { return None; }
                let mut v = vec![0u8; len];
                f.seek(SeekFrom::Start(off)).ok()?;
                f.read_exact(&mut v).ok()?;
                Some(v)
            }
        }
    }
    fn file_size(&self) -> Option<u64> {
        match self { Self::Slice(_) => None, Self::File(_, fsz) => Some(*fsz) }
    }
}

fn read_int_array(src: &mut TiffSrc<'_>, ftype: u16, count: usize, val_bytes: &[u8], be: bool) -> Option<Vec<u64>> {
    let elem_sz = match ftype { 3 => 2usize, 4 | 13 => 4usize, _ => return None };
    if count == 0 || count > 65536 { return None; }
    let tot = count.checked_mul(elem_sz)?;
    let raw = if tot <= 4 { val_bytes[..tot].to_vec() } else { src.read_at(u64::from(r_u32(val_bytes, 0, be)), tot)? };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        out.push(if elem_sz == 2 { u64::from(r_u16(&raw, i * 2, be)) } else { u64::from(r_u32(&raw, i * 4, be)) });
    }
    Some(out)
}

fn parse_tiff_ifd(src: &mut TiffSrc<'_>, ifd_off: u64, be: bool, has_dng_ver: &mut bool) -> Option<(Option<ImageMeta>, Vec<u64>)> {
    let cnt_b = src.read_at(ifd_off, 2)?;
    let n = usize::from(r_u16(&cnt_b, 0, be));
    if n > 4096 { return None; }
    let table = src.read_at(ifd_off + 2, n * 12)?;
    let (mut w, mut h, mut bps, mut comp, mut photo, mut spp, mut planar) = (0u32, 0u32, Vec::new(), 1u64, 0u64, 1u64, 1u64);
    let (mut strip_offs, mut strip_lens, mut sub_ifds) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..n {
        let e = &table[i * 12..i * 12 + 12];
        let (tag, ty, cnt, vb) = (r_u16(e, 0, be), r_u16(e, 2, be), r_u32(e, 4, be) as usize, &e[8..12]);
        match tag {
            256 => w = read_int_array(src, ty, 1, vb, be)?.first().copied()? as u32,
            257 => h = read_int_array(src, ty, 1, vb, be)?.first().copied()? as u32,
            258 => bps = read_int_array(src, ty, cnt, vb, be).unwrap_or_default(),
            259 => comp = read_int_array(src, ty, 1, vb, be)?.first().copied()?,
            262 => photo = read_int_array(src, ty, 1, vb, be)?.first().copied()?,
            273 => strip_offs = read_int_array(src, ty, cnt, vb, be).unwrap_or_default(),
            277 => spp = read_int_array(src, ty, 1, vb, be)?.first().copied()?,
            279 => strip_lens = read_int_array(src, ty, cnt, vb, be).unwrap_or_default(),
            284 => planar = read_int_array(src, ty, 1, vb, be)?.first().copied()?,
            330 => sub_ifds = read_int_array(src, ty, cnt, vb, be).unwrap_or_default(),
            50706 => *has_dng_ver = true,
            _ => {}
        }
    }
    let meta = (|| -> Option<ImageMeta> {
        if comp != 1 || planar != 1 || w == 0 || h == 0 || bps.is_empty() || strip_offs.is_empty() || strip_offs.len() != strip_lens.len() {
            return None;
        }
        let b0 = bps[0];
        if !matches!(b0, 8 | 16) || !bps.iter().all(|&x| x == b0) { return None; }
        let pix_fmt = match (photo, spp, b0, be) {
            (1, 1, 8, _) => ImagePixFmt::Gray8,
            (1, 1, 16, false) => ImagePixFmt::Gray16Le, (1, 1, 16, true) => ImagePixFmt::Gray16Be,
            (2, 3, 8, _) => ImagePixFmt::Rgb8, (2, 4, 8, _) => ImagePixFmt::Rgba8,
            (2, 3, 16, false) => ImagePixFmt::Rgb16Le, (2, 3, 16, true) => ImagePixFmt::Rgb16Be,
            (2, 4, 16, false) => ImagePixFmt::Rgba16Le, (2, 4, 16, true) => ImagePixFmt::Rgba16Be,
            (32803, 1, 16, false) => ImagePixFmt::Bayer16Le, (32803, 1, 16, true) => ImagePixFmt::Bayer16Be,
            _ => return None,
        };
        let pix_len = pix_fmt.body_bytes(w as usize, h as usize, 0)? as u64;
        let pix_offset = strip_offs[0];
        let mut cursor = pix_offset;
        for (&so, &sl) in strip_offs.iter().zip(&strip_lens) {
            if so != cursor || sl == 0 { return None; }
            cursor = cursor.checked_add(sl)?;
        }
        if cursor - pix_offset != pix_len { return None; }
        if let Some(fsz) = src.file_size() && cursor > fsz { return None; }
        let container = if *has_dng_ver || photo == 32803 { ImageContainer::Dng } else { ImageContainer::Tiff };
        Some(ImageMeta {
            container, pix_fmt, width: w, height: h, row_stride: 0,
            top_down: true, pix_offset, pix_len, exr_y_min: 0, exr_ch_order: [0, 1, 2, 3],
        })
    })();
    Some((meta, sub_ifds))
}

fn eval_tiff_src(src: &mut TiffSrc<'_>) -> Option<ImageMeta> {
    let hdr = src.read_at(0, 8)?;
    let be = match &hdr[0..4] { b"II\x2A\x00" => false, b"MM\x00\x2A" => true, _ => return None };
    let ifd0_off = u64::from(r_u32(&hdr, 4, be));
    let mut is_dng = false;
    let (m0, subs) = parse_tiff_ifd(src, ifd0_off, be, &mut is_dng)?;
    let mut best = m0;
    for sub in subs {
        if let Some((Some(mut ms), _)) = parse_tiff_ifd(src, sub, be, &mut is_dng) {
            if is_dng { ms.container = ImageContainer::Dng; }
            let cur_px = u64::from(ms.width) * u64::from(ms.height);
            let best_px = best.map(|b| u64::from(b.width) * u64::from(b.height)).unwrap_or(0);
            if cur_px >= best_px { best = Some(ms); }
        }
    }
    if let Some(ref mut b) = best && is_dng { b.container = ImageContainer::Dng; }
    best
}

pub(super) fn parse_tiff_dng_prefix(head: &[u8]) -> Option<ImageMeta> {
    let mut src = TiffSrc::Slice(head);
    eval_tiff_src(&mut src)
}

pub(super) fn probe_tiff_dng_file(file: &mut File, file_size: u64) -> Result<Option<ImageMeta>, String> {
    let mut src = TiffSrc::File(file, file_size);
    Ok(eval_tiff_src(&mut src))
}

pub(super) fn parse_dpx_image(head: &[u8], file_size: Option<u64>) -> Option<ImageMeta> {
    if head.len() < 1664 { return None; }
    let be = match &head[0..4] { b"SDPX" => true, b"XPDS" => false, _ => return None };
    let img_off = r_u32(head, 4, be);
    let num_elem = r_u16(head, 770, be);
    let (w, h) = (r_u32(head, 772, be), r_u32(head, 776, be));
    if num_elem != 1 || w < 1 || h < 1 { return None; }
    let (desc, bdepth, pack, enc) = (head[800], head[803], r_u16(head, 804, be), r_u16(head, 806, be));
    if enc != 0 { return None; }
    let elem_off = r_u32(head, 808, be);
    let eol_pad = r_u32(head, 812, be);
    let pix_offset = u64::from(if elem_off != 0 && elem_off != u32::MAX { elem_off } else { img_off });
    if pix_offset < 1664 { return None; }
    let (pix_fmt, row_stride) = match (desc, bdepth, pack, be) {
        (50, 10, 1, true) => (ImagePixFmt::Dpx10RgbBeA, w.checked_mul(4)?.checked_add(eol_pad)?),
        (50, 10, 1, false) => (ImagePixFmt::Dpx10RgbLeA, w.checked_mul(4)?.checked_add(eol_pad)?),
        (50, 10, 2, true) => (ImagePixFmt::Dpx10RgbBeB, w.checked_mul(4)?.checked_add(eol_pad)?),
        (50, 10, 2, false) => (ImagePixFmt::Dpx10RgbLeB, w.checked_mul(4)?.checked_add(eol_pad)?),
        (6, 8, 0, _) => (ImagePixFmt::Gray8, w.checked_add(eol_pad)?),
        (50, 8, 0, _) => (ImagePixFmt::Rgb8, w.checked_mul(3)?.checked_add(eol_pad)?),
        (51, 8, 0, _) => (ImagePixFmt::Rgba8, w.checked_mul(4)?.checked_add(eol_pad)?),
        (6, 16, 0, true) => (ImagePixFmt::Gray16Be, w.checked_mul(2)?.checked_add(eol_pad)?),
        (6, 16, 0, false) => (ImagePixFmt::Gray16Le, w.checked_mul(2)?.checked_add(eol_pad)?),
        (50, 16, 0, true) => (ImagePixFmt::Rgb16Be, w.checked_mul(6)?.checked_add(eol_pad)?),
        (50, 16, 0, false) => (ImagePixFmt::Rgb16Le, w.checked_mul(6)?.checked_add(eol_pad)?),
        (51, 16, 0, true) => (ImagePixFmt::Rgba16Be, w.checked_mul(8)?.checked_add(eol_pad)?),
        (51, 16, 0, false) => (ImagePixFmt::Rgba16Le, w.checked_mul(8)?.checked_add(eol_pad)?),
        _ => return None,
    };
    let pix_len = pix_fmt.body_bytes(w as usize, h as usize, row_stride)? as u64;
    if let Some(fsz) = file_size && pix_offset.checked_add(pix_len)? > fsz { return None; }
    Some(ImageMeta {
        container: ImageContainer::Dpx, pix_fmt, width: w, height: h, row_stride,
        top_down: true, pix_offset, pix_len, exr_y_min: 0, exr_ch_order: [0, 1, 2, 3],
    })
}

fn cstr_end(b: &[u8], start: usize) -> Option<usize> {
    b[start..].iter().position(|&x| x == 0).map(|d| start + d)
}

pub(super) fn parse_exr_image(head: &[u8], file_size: Option<u64>, file: Option<&mut File>) -> Option<ImageMeta> {
    if head.len() < 16 || &head[0..4] != b"\x76\x2F\x31\x01" || head[4] != 2 { return None; }
    let flags = u32::from_le_bytes([0, head[5], head[6], head[7]]);
    if (flags & ((1 << 9) | (1 << 11) | (1 << 12))) != 0 { return None; }
    let (mut pos, mut comp, mut dw, mut ch_order, mut seen_mask, mut ch_type, mut nch) = (8usize, None, None, [255u8; 4], 0u8, None, 0usize);
    while pos < head.len() {
        if head[pos] == 0 { pos += 1; break; }
        let ne = cstr_end(head, pos)?;
        let name = &head[pos..ne];
        let te = cstr_end(head, ne + 1)?;
        if te + 5 > head.len() { return None; }
        let asz = r_u32_le(head, te + 1) as usize;
        let abody = te + 5;
        let aend = abody.checked_add(asz)?;
        if aend > head.len() { return None; }
        let data = &head[abody..aend];
        if name == b"compression" && asz == 1 {
            comp = Some(data[0]);
        } else if name == b"dataWindow" && asz == 16 {
            dw = Some((r_i32_le(data, 0), r_i32_le(data, 4), r_i32_le(data, 8), r_i32_le(data, 12)));
        } else if name == b"channels" {
            let mut cp = 0usize;
            while cp < data.len() {
                if data[cp] == 0 { break; }
                let ce = cstr_end(data, cp)?;
                let cname = &data[cp..ce];
                if ce + 17 > data.len() || nch >= 4 { return None; }
                let (pt, xs, ys) = (r_i32_le(data, ce + 1), r_i32_le(data, ce + 9), r_i32_le(data, ce + 13));
                if !matches!(pt, 1 | 2) || xs != 1 || ys != 1 { return None; }
                if let Some(prev) = ch_type && prev != pt { return None; }
                ch_type = Some(pt);
                let slot = match cname { b"R" | b"Y" => 0u8, b"G" => 1u8, b"B" => 2u8, b"A" => 3u8, _ => return None };
                if (seen_mask & (1 << slot)) != 0 { return None; }
                seen_mask |= 1 << slot;
                ch_order[nch] = slot;
                nch += 1;
                cp = ce + 17;
            }
        }
        pos = aend;
    }
    if comp != Some(0) { return None; }
    let (xmin, ymin, xmax, ymax) = dw?;
    if xmax < xmin || ymax < ymin { return None; }
    let (w, h) = ((xmax - xmin + 1) as u32, (ymax - ymin + 1) as u32);
    let pix_fmt = match (ch_type?, seen_mask) {
        (1, 0b0001) => ImagePixFmt::ExrHalfGray, (1, 0b0111) => ImagePixFmt::ExrHalfRgb, (1, 0b1111) => ImagePixFmt::ExrHalfRgba,
        (2, 0b0001) => ImagePixFmt::ExrFloatGray, (2, 0b0111) => ImagePixFmt::ExrFloatRgb, (2, 0b1111) => ImagePixFmt::ExrFloatRgba,
        _ => return None,
    };
    let pix_offset = (pos as u64).checked_add(u64::from(h).checked_mul(8)?)?;
    let row_stride = pix_fmt.min_row_bytes(w as usize)? as u32;
    let pix_len = pix_fmt.body_bytes(w as usize, h as usize, row_stride)? as u64;
    if let Some(fsz) = file_size {
        if pix_offset.checked_add(pix_len)? > fsz { return None; }
        if let Some(f) = file {
            let mut sh = [0u8; 8];
            if f.seek(SeekFrom::Start(pix_offset)).is_err() || f.read_exact(&mut sh).is_err() { return None; }
            if r_i32_le(&sh, 0) != ymin || r_u32_le(&sh, 4) != row_stride - 8 { return None; }
        }
    }
    Some(ImageMeta {
        container: ImageContainer::Exr, pix_fmt, width: w, height: h, row_stride,
        top_down: true, pix_offset, pix_len, exr_y_min: ymin, exr_ch_order: ch_order,
    })
}
