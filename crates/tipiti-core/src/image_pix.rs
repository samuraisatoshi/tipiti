// Broad raw image pixel formats, reversible YCoCg-R / Bayer / IEEE-754 float order transforms.
use crate::raw16_codec::{ycocgr_fwd, ycocgr_inv};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ImageContainer {
    Pnm = 0, Bmp = 1, Tga = 2, Tiff = 3, Dng = 4, Dpx = 5, Exr = 6, Raw = 7,
}

impl ImageContainer {
    pub fn label(&self) -> &'static str {
        ["PNM", "BMP", "TGA", "TIFF", "DNG", "DPX", "EXR", "RAW"][*self as usize]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum ImagePixFmt {
    Gray8 = 0, Rgb8 = 1, Bgr8 = 2, Rgba8 = 3, Bgra8 = 4,
    Gray16Le = 5, Gray16Be = 6, Rgb16Le = 7, Rgb16Be = 8,
    Rgba16Le = 9, Rgba16Be = 10, Bayer16Le = 11, Bayer16Be = 12,
    Dpx10RgbBeA = 13, Dpx10RgbLeA = 14, Dpx10RgbBeB = 15, Dpx10RgbLeB = 16,
    ExrHalfGray = 17, ExrHalfRgb = 18, ExrHalfRgba = 19,
    ExrFloatGray = 20, ExrFloatRgb = 21, ExrFloatRgba = 22,
}

impl ImagePixFmt {
    pub fn id(self) -> u8 { self as u8 }
    pub fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            0 => Self::Gray8, 1 => Self::Rgb8, 2 => Self::Bgr8, 3 => Self::Rgba8, 4 => Self::Bgra8,
            5 => Self::Gray16Le, 6 => Self::Gray16Be, 7 => Self::Rgb16Le, 8 => Self::Rgb16Be,
            9 => Self::Rgba16Le, 10 => Self::Rgba16Be, 11 => Self::Bayer16Le, 12 => Self::Bayer16Be,
            13 => Self::Dpx10RgbBeA, 14 => Self::Dpx10RgbLeA, 15 => Self::Dpx10RgbBeB, 16 => Self::Dpx10RgbLeB,
            17 => Self::ExrHalfGray, 18 => Self::ExrHalfRgb, 19 => Self::ExrHalfRgba,
            20 => Self::ExrFloatGray, 21 => Self::ExrFloatRgb, 22 => Self::ExrFloatRgba,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        [
            "gray8", "rgb8", "bgr8", "rgba8", "bgra8", "gray16le", "gray16be", "rgb16le", "rgb16be",
            "rgba16le", "rgba16be", "bayer16le", "bayer16be", "dpx10bea", "dpx10lea", "dpx10beb",
            "dpx10leb", "exr_h_gray", "exr_h_rgb", "exr_h_rgba", "exr_f_gray", "exr_f_rgb", "exr_f_rgba",
        ][self as usize]
    }
    pub fn bit_depth(self) -> u8 {
        match self {
            Self::Gray8 | Self::Rgb8 | Self::Bgr8 | Self::Rgba8 | Self::Bgra8 => 8,
            Self::Dpx10RgbBeA | Self::Dpx10RgbLeA | Self::Dpx10RgbBeB | Self::Dpx10RgbLeB => 10,
            Self::ExrFloatGray | Self::ExrFloatRgb | Self::ExrFloatRgba => 32,
            _ => 16,
        }
    }
    pub fn has_alpha(self) -> bool {
        matches!(self, Self::Rgba8 | Self::Bgra8 | Self::Rgba16Le | Self::Rgba16Be | Self::ExrHalfRgba | Self::ExrFloatRgba)
    }
    pub fn is_bayer(self) -> bool { matches!(self, Self::Bayer16Le | Self::Bayer16Be) }
    pub fn is_exr(self) -> bool { (17..=22).contains(&(self as u8)) }
    pub fn is_float32(self) -> bool { matches!(self, Self::ExrFloatGray | Self::ExrFloatRgb | Self::ExrFloatRgba) }
    pub fn is_gray(self) -> bool {
        matches!(self, Self::Gray8 | Self::Gray16Le | Self::Gray16Be | Self::ExrHalfGray | Self::ExrFloatGray)
    }
    pub fn is_be(self) -> bool {
        matches!(self, Self::Gray16Be | Self::Rgb16Be | Self::Rgba16Be | Self::Bayer16Be | Self::Dpx10RgbBeA | Self::Dpx10RgbBeB)
    }
    pub fn exr_channels(self) -> usize {
        match self {
            Self::ExrHalfGray | Self::ExrFloatGray => 1,
            Self::ExrHalfRgb | Self::ExrFloatRgb => 3,
            Self::ExrHalfRgba | Self::ExrFloatRgba => 4,
            _ => 0,
        }
    }
    pub fn min_row_bytes(self, w: usize) -> Option<usize> {
        let bpp = match self {
            Self::Gray8 => 1, Self::Rgb8 | Self::Bgr8 => 3, Self::Rgba8 | Self::Bgra8 => 4,
            Self::Gray16Le | Self::Gray16Be | Self::Bayer16Le | Self::Bayer16Be => 2,
            Self::Rgb16Le | Self::Rgb16Be => 6, Self::Rgba16Le | Self::Rgba16Be => 8,
            Self::Dpx10RgbBeA | Self::Dpx10RgbLeA | Self::Dpx10RgbBeB | Self::Dpx10RgbLeB => 4,
            Self::ExrHalfGray => 2, Self::ExrHalfRgb => 6, Self::ExrHalfRgba => 8,
            Self::ExrFloatGray => 4, Self::ExrFloatRgb => 12, Self::ExrFloatRgba => 16,
        };
        let px = w.checked_mul(bpp)?;
        if self.is_exr() { px.checked_add(8) } else { Some(px) }
    }
    pub fn row_bytes(self, w: usize, row_stride: u32) -> Option<usize> {
        let min_r = self.min_row_bytes(w)?;
        if row_stride == 0 { Some(min_r) }
        else { (row_stride as usize >= min_r).then_some(row_stride as usize) }
    }
    pub fn body_bytes(self, w: usize, h: usize, row_stride: u32) -> Option<usize> {
        if w == 0 || h == 0 || (self.is_bayer() && (w < 2 || h < 2 || !w.is_multiple_of(2) || !h.is_multiple_of(2))) {
            return None;
        }
        self.row_bytes(w, row_stride)?.checked_mul(h)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageMeta {
    pub container: ImageContainer,
    pub pix_fmt: ImagePixFmt,
    pub width: u32,
    pub height: u32,
    pub row_stride: u32,
    pub top_down: bool,
    pub pix_offset: u64,
    pub pix_len: u64,
    pub exr_y_min: i32,
    pub exr_ch_order: [u8; 4],
}

pub struct ImagePlanes {
    pub w: usize,
    pub h: usize,
    pub bits: u8,
    pub is_bayer: bool,
    pub color: Vec<Vec<i32>>,
    pub alpha: Option<Vec<i32>>,
    pub f32_color: Option<Vec<Vec<u32>>>,
    pub alpha_f32: Option<Vec<u32>>,
}

#[inline] pub fn f16_to_ord(u: u16) -> u16 { if (u & 0x8000) != 0 { !u } else { u ^ 0x8000 } }
#[inline] pub fn ord_to_f16(o: u16) -> u16 { if (o & 0x8000) != 0 { o ^ 0x8000 } else { !o } }
#[inline] pub fn f32_to_ord(u: u32) -> u32 { if (u & 0x8000_0000) != 0 { !u } else { u ^ 0x8000_0000 } }
#[inline] pub fn ord_to_f32(o: u32) -> u32 { if (o & 0x8000_0000) != 0 { o ^ 0x8000_0000 } else { !o } }

/// Converts IEEE-754 binary32 bits to binary16 bits, clamping finite values > 65504.
pub fn f32_bits_to_f16_bits(u: u32) -> u16 {
    let sign = ((u >> 16) & 0x8000) as u16;
    let exp = ((u >> 23) & 0xFF) as i32;
    let mant = u & 0x007F_FFFF;
    if exp == 255 {
        return if mant != 0 { sign | 0x7E00 | ((mant >> 13).max(1) as u16) } else { sign | 0x7C00 };
    }
    let unb = exp - 127 + 15;
    if unb >= 31 { return sign | 0x7BFF; }
    if unb <= 0 {
        if unb < -10 { return sign; }
        let m = mant | 0x0080_0000;
        let sh = (14 - unb) as u32;
        return sign | (((m + (1u32 << (sh - 1))) >> sh) as u16);
    }
    let r = (mant + 0x0FFF + ((mant >> 13) & 1)) >> 13;
    if r >= 0x400 {
        if unb + 1 >= 31 { sign | 0x7BFF } else { sign | (((unb + 1) as u16) << 10) }
    } else {
        sign | ((unb as u16) << 10) | (r as u16)
    }
}

/// Converts IEEE-754 binary16 bits to binary32 bits.
pub fn f16_bits_to_f32_bits(h: u16) -> u32 {
    let sign = u32::from(h & 0x8000) << 16;
    let exp = u32::from((h >> 10) & 0x1F);
    let mant = u32::from(h & 0x03FF);
    if exp == 0 {
        if mant == 0 { return sign; }
        let (mut e, mut m) = (-14i32, mant);
        while (m & 0x0400) == 0 { m <<= 1; e -= 1; }
        return sign | (((e + 127) as u32) << 23) | ((m & 0x03FF) << 13);
    }
    if exp == 31 { return sign | 0x7F80_0000 | (mant << 13); }
    sign | ((exp + 112) << 23) | (mant << 13)
}

#[inline] fn r_u16(b: &[u8], be: bool) -> i32 {
    i32::from(if be { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) })
}
#[inline] fn w_u16(out: &mut [u8], v: i32, be: bool) {
    let b = if be { (v.clamp(0, 65535) as u16).to_be_bytes() } else { (v.clamp(0, 65535) as u16).to_le_bytes() };
    out[0..2].copy_from_slice(&b);
}
#[inline] fn r_u32(b: &[u8], be: bool) -> u32 {
    if be { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) }
}
#[inline] fn w_u32(out: &mut [u8], v: u32, be: bool) {
    out[0..4].copy_from_slice(&if be { v.to_be_bytes() } else { v.to_le_bytes() });
}

fn unpack_exr(meta: &ImageMeta, body: &[u8], lossy: bool) -> Result<ImagePlanes, String> {
    let (w, h, fmt) = (meta.width as usize, meta.height as usize, meta.pix_fmt);
    let (n, nch, is_f32) = (w * h, fmt.exr_channels(), fmt.is_float32());
    let (ch_sz, stride) = (if is_f32 { 4usize } else { 2usize }, fmt.row_bytes(w, meta.row_stride).ok_or("bad EXR stride")?);
    let mut chans: [Option<Vec<u32>>; 4] = [None, None, None, None];
    for slot in meta.exr_ch_order.iter().take(nch) {
        if (*slot as usize) < 4 { chans[*slot as usize] = Some(vec![0u32; n]); }
    }
    for y in 0..h {
        let row = &body[y * stride + 8..y * stride + 8 + nch * w * ch_sz];
        for (ci, &slot) in meta.exr_ch_order.iter().take(nch).enumerate() {
            let dst = chans[slot as usize].as_mut().ok_or("invalid EXR channel map")?;
            let src = &row[ci * w * ch_sz..(ci + 1) * w * ch_sz];
            if is_f32 {
                let (chunks, _) = src.as_chunks::<4>();
                for (x, c) in chunks.iter().enumerate() { dst[y * w + x] = u32::from_le_bytes(*c); }
            } else {
                let (chunks, _) = src.as_chunks::<2>();
                for (x, c) in chunks.iter().enumerate() { dst[y * w + x] = u32::from(u16::from_le_bytes(*c)); }
            }
        }
    }
    if is_f32 && !lossy {
        let f32_color = if fmt.is_gray() { vec![chans[0].take().ok_or("missing Y")?] }
                        else { vec![chans[0].take().ok_or("missing R")?, chans[1].take().ok_or("missing G")?, chans[2].take().ok_or("missing B")?] };
        return Ok(ImagePlanes { w, h, bits: 32, is_bayer: false, color: Vec::new(), alpha: None, f32_color: Some(f32_color), alpha_f32: chans[3].take() });
    }
    let to_ord = |v: u32| -> i32 {
        let h16 = if is_f32 { f32_bits_to_f16_bits(v) } else { v as u16 };
        i32::from(f16_to_ord(h16))
    };
    let color = if fmt.is_gray() {
        let yv = chans[0].as_ref().ok_or("missing Y")?;
        vec![yv.iter().map(|&v| to_ord(v)).collect()]
    } else {
        let (rv, gv, bv) = (chans[0].as_ref().ok_or("missing R")?, chans[1].as_ref().ok_or("missing G")?, chans[2].as_ref().ok_or("missing B")?);
        let (mut yp, mut cop, mut cgp) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
        for i in 0..n {
            let (yv, co, cg) = ycocgr_fwd(to_ord(rv[i]), to_ord(gv[i]), to_ord(bv[i]));
            yp.push(yv); cop.push(co); cgp.push(cg);
        }
        vec![yp, cop, cgp]
    };
    let alpha_f32 = if is_f32 { chans[3].take() } else { None };
    let alpha = if !is_f32 { chans[3].as_ref().map(|a| a.iter().map(|&v| i32::from(f16_to_ord(v as u16))).collect()) } else { None };
    Ok(ImagePlanes { w, h, bits: 16, is_bayer: false, color, alpha, f32_color: None, alpha_f32 })
}

/// Unpacks an image body slice into reversible color planes and optional lossless alpha.
pub fn unpack_image_body(meta: &ImageMeta, body: &[u8], lossy: bool) -> Result<ImagePlanes, String> {
    let (w, h, fmt) = (meta.width as usize, meta.height as usize, meta.pix_fmt);
    let exp = fmt.body_bytes(w, h, meta.row_stride).ok_or("invalid image geometry")?;
    if body.len() != exp { return Err("image body length mismatch".into()); }
    if fmt.is_exr() { return unpack_exr(meta, body, lossy); }
    let (n, stride, be) = (w * h, fmt.row_bytes(w, meta.row_stride).ok_or("invalid image row stride")?, fmt.is_be());
    if fmt.is_bayer() {
        let (hw, hh) = (w / 2, h / 2);
        let (mut yp, mut cop, mut cgp, mut dgp) = (Vec::with_capacity(hw * hh), Vec::with_capacity(hw * hh), Vec::with_capacity(hw * hh), Vec::with_capacity(hw * hh));
        for y in 0..hh {
            let (r0, r1) = (&body[2 * y * stride..], &body[(2 * y + 1) * stride..]);
            for x in 0..hw {
                let c0 = 4 * x;
                let (r, g1, g2, b) = (r_u16(&r0[c0..], be), r_u16(&r0[c0 + 2..], be), r_u16(&r1[c0..], be), r_u16(&r1[c0 + 2..], be));
                let dg = g2 - g1;
                let (yv, co, cg) = ycocgr_fwd(r, g1 + (dg >> 1), b);
                yp.push(yv); cop.push(co); cgp.push(cg); dgp.push(dg);
            }
        }
        return Ok(ImagePlanes { w: hw, h: hh, bits: 16, is_bayer: true, color: vec![yp, cop, cgp, dgp], alpha: None, f32_color: None, alpha_f32: None });
    }
    if fmt.is_gray() {
        let mut yp = Vec::with_capacity(n);
        for y in 0..h {
            let row = &body[y * stride..];
            if fmt.bit_depth() == 8 { for &b in &row[..w] { yp.push(i32::from(b)); } }
            else { let (ch, _) = row[..w * 2].as_chunks::<2>(); for c in ch { yp.push(r_u16(c, be)); } }
        }
        return Ok(ImagePlanes { w, h, bits: fmt.bit_depth(), is_bayer: false, color: vec![yp], alpha: None, f32_color: None, alpha_f32: None });
    }
    let (mut yp, mut cop, mut cgp) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
    let mut ap = fmt.has_alpha().then(|| Vec::with_capacity(n));
    for y in 0..h {
        let row = &body[y * stride..];
        match fmt {
            ImagePixFmt::Rgb8 => for c in row[..w * 3].as_chunks::<3>().0 { let (a, b, d) = ycocgr_fwd(c[0].into(), c[1].into(), c[2].into()); yp.push(a); cop.push(b); cgp.push(d); },
            ImagePixFmt::Bgr8 => for c in row[..w * 3].as_chunks::<3>().0 { let (a, b, d) = ycocgr_fwd(c[2].into(), c[1].into(), c[0].into()); yp.push(a); cop.push(b); cgp.push(d); },
            ImagePixFmt::Rgba8 => for c in row[..w * 4].as_chunks::<4>().0 { let (a, b, d) = ycocgr_fwd(c[0].into(), c[1].into(), c[2].into()); yp.push(a); cop.push(b); cgp.push(d); if let Some(av) = ap.as_mut() { av.push(c[3].into()); } },
            ImagePixFmt::Bgra8 => for c in row[..w * 4].as_chunks::<4>().0 { let (a, b, d) = ycocgr_fwd(c[2].into(), c[1].into(), c[0].into()); yp.push(a); cop.push(b); cgp.push(d); if let Some(av) = ap.as_mut() { av.push(c[3].into()); } },
            ImagePixFmt::Rgb16Le | ImagePixFmt::Rgb16Be => for c in row[..w * 6].as_chunks::<6>().0 { let (a, b, d) = ycocgr_fwd(r_u16(&c[0..], be), r_u16(&c[2..], be), r_u16(&c[4..], be)); yp.push(a); cop.push(b); cgp.push(d); },
            ImagePixFmt::Rgba16Le | ImagePixFmt::Rgba16Be => for c in row[..w * 8].as_chunks::<8>().0 { let (a, b, d) = ycocgr_fwd(r_u16(&c[0..], be), r_u16(&c[2..], be), r_u16(&c[4..], be)); yp.push(a); cop.push(b); cgp.push(d); if let Some(av) = ap.as_mut() { av.push(r_u16(&c[6..], be)); } },
            ImagePixFmt::Dpx10RgbBeA | ImagePixFmt::Dpx10RgbLeA => for c in row[..w * 4].as_chunks::<4>().0 {
                let wd = r_u32(c, be);
                let (a, b, d) = ycocgr_fwd(((wd >> 22) & 0x3FF) as i32, ((wd >> 12) & 0x3FF) as i32, ((wd >> 2) & 0x3FF) as i32);
                yp.push(a); cop.push(b); cgp.push(d);
            },
            ImagePixFmt::Dpx10RgbBeB | ImagePixFmt::Dpx10RgbLeB => for c in row[..w * 4].as_chunks::<4>().0 {
                let wd = r_u32(c, be);
                let (a, b, d) = ycocgr_fwd(((wd >> 20) & 0x3FF) as i32, ((wd >> 10) & 0x3FF) as i32, (wd & 0x3FF) as i32);
                yp.push(a); cop.push(b); cgp.push(d);
            },
            _ => return Err("unsupported image pixel format".into()),
        }
    }
    Ok(ImagePlanes { w, h, bits: fmt.bit_depth(), is_bayer: false, color: vec![yp, cop, cgp], alpha: ap, f32_color: None, alpha_f32: None })
}

fn pack_exr(meta: &ImageMeta, planes: &ImagePlanes, lossy: bool) -> Result<Vec<u8>, String> {
    let (w, h, fmt) = (meta.width as usize, meta.height as usize, meta.pix_fmt);
    let (n, nch, is_f32) = (w * h, fmt.exr_channels(), fmt.is_float32());
    let (ch_sz, stride) = (if is_f32 { 4usize } else { 2usize }, fmt.row_bytes(w, meta.row_stride).ok_or("bad EXR stride")?);
    let mut chans: [Option<Vec<u32>>; 4] = [None, None, None, None];
    if is_f32 && !lossy {
        let fc = planes.f32_color.as_ref().ok_or("missing f32 color")?;
        if fmt.is_gray() { chans[0] = Some(fc[0].clone()); }
        else { chans[0] = Some(fc[0].clone()); chans[1] = Some(fc[1].clone()); chans[2] = Some(fc[2].clone()); }
        if let Some(a) = &planes.alpha_f32 { chans[3] = Some(a.clone()); }
    } else {
        let from_ord = |v: i32| -> u32 {
            let h16 = ord_to_f16(v.clamp(0, 65535) as u16);
            if is_f32 { f16_bits_to_f32_bits(h16) } else { u32::from(h16) }
        };
        if fmt.is_gray() {
            chans[0] = Some(planes.color[0].iter().map(|&v| from_ord(v)).collect());
        } else {
            let (mut rv, mut gv, mut bv) = (Vec::with_capacity(n), Vec::with_capacity(n), Vec::with_capacity(n));
            for i in 0..n {
                let (r, g, b) = ycocgr_inv(planes.color[0][i], planes.color[1][i], planes.color[2][i]);
                rv.push(from_ord(r)); gv.push(from_ord(g)); bv.push(from_ord(b));
            }
            chans[0] = Some(rv); chans[1] = Some(gv); chans[2] = Some(bv);
        }
        if is_f32 { chans[3] = planes.alpha_f32.clone(); }
        else if let Some(a) = &planes.alpha { chans[3] = Some(a.iter().map(|&v| u32::from(ord_to_f16(v.clamp(0, 65535) as u16))).collect()); }
    }
    let row_data_len = (nch * w * ch_sz) as u32;
    let mut out = vec![0u8; h * stride];
    for y in 0..h {
        let ro = y * stride;
        out[ro..ro + 4].copy_from_slice(&(meta.exr_y_min + y as i32).to_le_bytes());
        out[ro + 4..ro + 8].copy_from_slice(&row_data_len.to_le_bytes());
        for (ci, &slot) in meta.exr_ch_order.iter().take(nch).enumerate() {
            let src = chans[slot as usize].as_ref().ok_or("missing EXR plane")?;
            let dst = &mut out[ro + 8 + ci * w * ch_sz..ro + 8 + (ci + 1) * w * ch_sz];
            if is_f32 {
                for (x, c) in dst.as_chunks_mut::<4>().0.iter_mut().enumerate() { *c = src[y * w + x].to_le_bytes(); }
            } else {
                for (x, c) in dst.as_chunks_mut::<2>().0.iter_mut().enumerate() { *c = (src[y * w + x] as u16).to_le_bytes(); }
            }
        }
    }
    Ok(out)
}

/// Packs color planes and optional lossless alpha back into exact container body layout.
pub fn pack_image_body(meta: &ImageMeta, planes: &ImagePlanes, lossy: bool) -> Result<Vec<u8>, String> {
    let (w, h, fmt) = (meta.width as usize, meta.height as usize, meta.pix_fmt);
    if fmt.is_exr() { return pack_exr(meta, planes, lossy); }
    let (stride, be) = (fmt.row_bytes(w, meta.row_stride).ok_or("invalid stride")?, fmt.is_be());
    let mut out = vec![0u8; stride * h];
    if fmt.is_bayer() {
        let (hw, hh) = (w / 2, h / 2);
        for y in 0..hh {
            let (r0, r1) = (2 * y * stride, (2 * y + 1) * stride);
            for x in 0..hw {
                let (i, c0) = (y * hw + x, 4 * x);
                let (r, gm, b) = ycocgr_inv(planes.color[0][i], planes.color[1][i], planes.color[2][i]);
                let dg = planes.color[3][i];
                let g1 = gm - (dg >> 1);
                w_u16(&mut out[r0 + c0..], r, be); w_u16(&mut out[r0 + c0 + 2..], g1, be);
                w_u16(&mut out[r1 + c0..], g1 + dg, be); w_u16(&mut out[r1 + c0 + 2..], b, be);
            }
        }
        return Ok(out);
    }
    if fmt.is_gray() {
        for y in 0..h {
            let row = &mut out[y * stride..];
            if fmt.bit_depth() == 8 { for x in 0..w { row[x] = planes.color[0][y * w + x].clamp(0, 255) as u8; } }
            else { for x in 0..w { w_u16(&mut row[x * 2..], planes.color[0][y * w + x], be); } }
        }
        return Ok(out);
    }
    let ap = planes.alpha.as_deref();
    for y in 0..h {
        let row = &mut out[y * stride..];
        for x in 0..w {
            let i = y * w + x;
            let (r, g, b) = ycocgr_inv(planes.color[0][i], planes.color[1][i], planes.color[2][i]);
            let a = ap.map(|s| s[i]).unwrap_or(0);
            match fmt {
                ImagePixFmt::Rgb8 => row[x * 3..x * 3 + 3].copy_from_slice(&[r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8]),
                ImagePixFmt::Bgr8 => row[x * 3..x * 3 + 3].copy_from_slice(&[b.clamp(0, 255) as u8, g.clamp(0, 255) as u8, r.clamp(0, 255) as u8]),
                ImagePixFmt::Rgba8 => row[x * 4..x * 4 + 4].copy_from_slice(&[r.clamp(0, 255) as u8, g.clamp(0, 255) as u8, b.clamp(0, 255) as u8, a.clamp(0, 255) as u8]),
                ImagePixFmt::Bgra8 => row[x * 4..x * 4 + 4].copy_from_slice(&[b.clamp(0, 255) as u8, g.clamp(0, 255) as u8, r.clamp(0, 255) as u8, a.clamp(0, 255) as u8]),
                ImagePixFmt::Rgb16Le | ImagePixFmt::Rgb16Be => { w_u16(&mut row[x * 6..], r, be); w_u16(&mut row[x * 6 + 2..], g, be); w_u16(&mut row[x * 6 + 4..], b, be); }
                ImagePixFmt::Rgba16Le | ImagePixFmt::Rgba16Be => { w_u16(&mut row[x * 8..], r, be); w_u16(&mut row[x * 8 + 2..], g, be); w_u16(&mut row[x * 8 + 4..], b, be); w_u16(&mut row[x * 8 + 6..], a, be); }
                ImagePixFmt::Dpx10RgbBeA | ImagePixFmt::Dpx10RgbLeA => {
                    let wd = ((r.clamp(0, 1023) as u32) << 22) | ((g.clamp(0, 1023) as u32) << 12) | ((b.clamp(0, 1023) as u32) << 2);
                    w_u32(&mut row[x * 4..], wd, be);
                }
                ImagePixFmt::Dpx10RgbBeB | ImagePixFmt::Dpx10RgbLeB => {
                    let wd = ((r.clamp(0, 1023) as u32) << 20) | ((g.clamp(0, 1023) as u32) << 10) | (b.clamp(0, 1023) as u32);
                    w_u32(&mut row[x * 4..], wd, be);
                }
                _ => return Err("unsupported image pixel format".into()),
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_meta(fmt: ImagePixFmt, w: u32, h: u32, stride: u32) -> ImageMeta {
        let ord = if fmt.is_gray() { [0, 255, 255, 255] } else if fmt.has_alpha() { [3, 2, 1, 0] } else { [2, 1, 0, 255] };
        ImageMeta { container: ImageContainer::Raw, pix_fmt: fmt, width: w, height: h, row_stride: stride, top_down: true, pix_offset: 0, pix_len: 0, exr_y_min: 5, exr_ch_order: ord }
    }

    #[test]
    fn test_all_pixel_formats_and_float_bijection() {
        for v in 0..=65535u16 { assert_eq!(ord_to_f16(f16_to_ord(v)), v); }
        assert_eq!(f16_bits_to_f32_bits(f32_bits_to_f16_bits(1.5f32.to_bits())), 1.5f32.to_bits());
        assert_eq!(f32_bits_to_f16_bits(100_000.0f32.to_bits()), 0x7BFF);
        for id in 0..=22u8 {
            let fmt = ImagePixFmt::from_id(id).unwrap();
            let (w, h) = if fmt == ImagePixFmt::Bgr8 { (13u32, 10u32) } else { (16, 12) };
            let stride = if fmt == ImagePixFmt::Bgr8 { (w * 3 + 3) & !3 } else { 0 };
            let m = mk_meta(fmt, w, h, stride);
            let rs = fmt.row_bytes(w as usize, stride).unwrap();
            let mut body = vec![0u8; rs * h as usize];
            for y in 0..h as usize {
                if fmt.is_exr() {
                    let dl = (fmt.exr_channels() * w as usize * if fmt.is_float32() { 4 } else { 2 }) as u32;
                    body[y * rs..y * rs + 4].copy_from_slice(&(5 + y as i32).to_le_bytes());
                    body[y * rs + 4..y * rs + 8].copy_from_slice(&dl.to_le_bytes());
                    let px = &mut body[y * rs + 8..y * rs + rs];
                    if fmt.is_float32() {
                        for (i, c) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() { *c = (((i + y) as f32) * 0.25).to_le_bytes(); }
                    } else {
                        for (i, c) in px.as_chunks_mut::<2>().0.iter_mut().enumerate() { *c = (0x3800u16.wrapping_add((i * 13 + y * 7) as u16)).to_le_bytes(); }
                    }
                } else if matches!(fmt, ImagePixFmt::Dpx10RgbBeA | ImagePixFmt::Dpx10RgbLeA) {
                    for (x, c) in body[y * rs..y * rs + w as usize * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let wd = ((((x * 23 + y * 5) & 0x3FF) as u32) << 22) | ((((x * 11 + y * 9) & 0x3FF) as u32) << 12) | ((((x * 3 + y * 17) & 0x3FF) as u32) << 2);
                        w_u32(c, wd, fmt.is_be());
                    }
                } else if matches!(fmt, ImagePixFmt::Dpx10RgbBeB | ImagePixFmt::Dpx10RgbLeB) {
                    for (x, c) in body[y * rs..y * rs + w as usize * 4].as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let wd = ((((x * 23 + y * 5) & 0x3FF) as u32) << 20) | ((((x * 11 + y * 9) & 0x3FF) as u32) << 10) | (((x * 3 + y * 17) & 0x3FF) as u32);
                        w_u32(c, wd, fmt.is_be());
                    }
                } else {
                    let valid = fmt.min_row_bytes(w as usize).unwrap();
                    for x in 0..valid { body[y * rs + x] = ((x * 17 + y * 31) & 0xFF) as u8; }
                }
            }
            let pl = unpack_image_body(&m, &body, false).unwrap();
            assert_eq!(pack_image_body(&m, &pl, false).unwrap(), body, "fmt={}", fmt.label());
            if fmt == ImagePixFmt::ExrFloatRgba {
                let mut lp = unpack_image_body(&m, &body, true).unwrap();
                let orig_a = lp.alpha_f32.clone();
                lp.color[0].fill(0x3C00);
                let out = pack_image_body(&m, &lp, true).unwrap();
                assert_eq!(unpack_image_body(&m, &out, true).unwrap().alpha_f32, orig_a);
            }
        }
    }
}
