// Canonical uncompressed video pixel formats and planar packing/unpacking converters.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VideoPixFmt {
    I420 = 0,
    Yv12 = 1,
    Nv12 = 2,
    Yuy2 = 3,
    Uyvy = 4,
    Yuv422P = 5,
    Yuv444P = 6,
    Rgb24 = 7,
    Yuv420P10 = 8,
    Yuv422P10 = 9,
    Yuv444P10 = 10,
    V210 = 11,
    Yuv420P16 = 12,
    Yuv422P16 = 13,
}

impl VideoPixFmt {
    pub fn from_id(id: u8) -> Option<Self> {
        Some(match id {
            0 => Self::I420,
            1 => Self::Yv12,
            2 => Self::Nv12,
            3 => Self::Yuy2,
            4 => Self::Uyvy,
            5 => Self::Yuv422P,
            6 => Self::Yuv444P,
            7 => Self::Rgb24,
            8 => Self::Yuv420P10,
            9 => Self::Yuv422P10,
            10 => Self::Yuv444P10,
            11 => Self::V210,
            12 => Self::Yuv420P16,
            13 => Self::Yuv422P16,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::I420 => "i420",
            Self::Yv12 => "yv12",
            Self::Nv12 => "nv12",
            Self::Yuy2 => "yuy2",
            Self::Uyvy => "uyvy",
            Self::Yuv422P => "yuv422p",
            Self::Yuv444P => "yuv444p",
            Self::Rgb24 => "rgb24",
            Self::Yuv420P10 => "yuv420p10",
            Self::Yuv422P10 => "yuv422p10",
            Self::Yuv444P10 => "yuv444p10",
            Self::V210 => "v210",
            Self::Yuv420P16 => "yuv420p16",
            Self::Yuv422P16 => "yuv422p16",
        }
    }

    pub fn bit_depth(self) -> u8 {
        match self {
            Self::Yuv420P10 | Self::Yuv422P10 | Self::Yuv444P10 | Self::V210 => 10,
            Self::Yuv420P16 | Self::Yuv422P16 => 16,
            _ => 8,
        }
    }

    pub fn chroma_dims(self, w: usize, h: usize) -> (usize, usize) {
        match self {
            Self::I420 | Self::Yv12 | Self::Nv12 | Self::Yuv420P10 | Self::Yuv420P16 => (w / 2, h / 2),
            Self::Yuy2 | Self::Uyvy | Self::Yuv422P | Self::Yuv422P10 | Self::V210 | Self::Yuv422P16 => (w / 2, h),
            Self::Yuv444P | Self::Yuv444P10 | Self::Rgb24 => (w, h),
        }
    }

    pub fn frame_bytes(self, w: usize, h: usize) -> Option<usize> {
        if w < 16 || h < 16 {
            return None;
        }
        let sub_w = !matches!(self, Self::Yuv444P | Self::Yuv444P10 | Self::Rgb24);
        let sub_h = matches!(self, Self::I420 | Self::Yv12 | Self::Nv12 | Self::Yuv420P10 | Self::Yuv420P16);
        if (sub_w && !w.is_multiple_of(2)) || (sub_h && !h.is_multiple_of(2)) {
            return None;
        }
        let px = w.checked_mul(h)?;
        match self {
            Self::I420 | Self::Yv12 | Self::Nv12 => px.checked_mul(3).map(|v| v / 2),
            Self::Yuy2 | Self::Uyvy | Self::Yuv422P => px.checked_mul(2),
            Self::Yuv444P | Self::Rgb24 => px.checked_mul(3),
            Self::Yuv420P10 | Self::Yuv420P16 => px.checked_mul(3),
            Self::Yuv422P10 | Self::Yuv422P16 => px.checked_mul(4),
            Self::Yuv444P10 => px.checked_mul(6),
            Self::V210 => w.div_ceil(48).checked_mul(128)?.checked_mul(h),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanarFrame {
    pub w: usize,
    pub h: usize,
    pub cw: usize,
    pub ch: usize,
    pub bits: u8,
    pub y: Vec<u16>,
    pub u: Vec<u16>,
    pub v: Vec<u16>,
}

fn unpack_u16_le(src: &[u8], out: &mut [u16], mask: u16) {
    for (dst, ch) in out.iter_mut().zip(src.as_chunks::<2>().0.iter()) {
        *dst = u16::from_le_bytes([ch[0], ch[1]]) & mask;
    }
}

fn pack_u16_le(src: &[u16], out: &mut [u8], maxv: u16) {
    for (&s, ch) in src.iter().zip(out.as_chunks_mut::<2>().0.iter_mut()) {
        ch.copy_from_slice(&s.min(maxv).to_le_bytes());
    }
}

/// Unpacks raw pixel bytes into planar `u16` samples (`Rgb24` keeps raw R/G/B planes).
pub fn unpack_to_planar(fmt: VideoPixFmt, w: usize, h: usize, raw: &[u8]) -> Result<PlanarFrame, String> {
    let expected = fmt.frame_bytes(w, h).ok_or("invalid video dimensions for format")?;
    if raw.len() != expected {
        return Err(format!("video frame size mismatch: got {}, expected {expected}", raw.len()));
    }
    let (cw, ch) = fmt.chroma_dims(w, h);
    let (y_sz, uv_sz, bits) = (w * h, cw * ch, fmt.bit_depth());
    let (mut y, mut u, mut v) = (vec![0u16; y_sz], vec![0u16; uv_sz], vec![0u16; uv_sz]);

    match fmt {
        VideoPixFmt::I420 | VideoPixFmt::Yuv422P | VideoPixFmt::Yuv444P => {
            for (d, &b) in y.iter_mut().zip(&raw[..y_sz]) { *d = u16::from(b); }
            for (d, &b) in u.iter_mut().zip(&raw[y_sz..y_sz + uv_sz]) { *d = u16::from(b); }
            for (d, &b) in v.iter_mut().zip(&raw[y_sz + uv_sz..]) { *d = u16::from(b); }
        }
        VideoPixFmt::Yv12 => {
            for (d, &b) in y.iter_mut().zip(&raw[..y_sz]) { *d = u16::from(b); }
            for (d, &b) in v.iter_mut().zip(&raw[y_sz..y_sz + uv_sz]) { *d = u16::from(b); }
            for (d, &b) in u.iter_mut().zip(&raw[y_sz + uv_sz..]) { *d = u16::from(b); }
        }
        VideoPixFmt::Nv12 => {
            for (d, &b) in y.iter_mut().zip(&raw[..y_sz]) { *d = u16::from(b); }
            for (i, ch) in raw[y_sz..].as_chunks::<2>().0.iter().enumerate() {
                u[i] = u16::from(ch[0]);
                v[i] = u16::from(ch[1]);
            }
        }
        VideoPixFmt::Yuy2 => {
            for (i, q) in raw.as_chunks::<4>().0.iter().enumerate() {
                y[i * 2] = u16::from(q[0]);
                u[i] = u16::from(q[1]);
                y[i * 2 + 1] = u16::from(q[2]);
                v[i] = u16::from(q[3]);
            }
        }
        VideoPixFmt::Uyvy => {
            for (i, q) in raw.as_chunks::<4>().0.iter().enumerate() {
                u[i] = u16::from(q[0]);
                y[i * 2] = u16::from(q[1]);
                v[i] = u16::from(q[2]);
                y[i * 2 + 1] = u16::from(q[3]);
            }
        }
        VideoPixFmt::Rgb24 => {
            for (i, p) in raw.as_chunks::<3>().0.iter().enumerate() {
                y[i] = u16::from(p[0]);
                u[i] = u16::from(p[1]);
                v[i] = u16::from(p[2]);
            }
        }
        VideoPixFmt::Yuv420P10 | VideoPixFmt::Yuv422P10 | VideoPixFmt::Yuv444P10 => {
            unpack_u16_le(&raw[..y_sz * 2], &mut y, 0x03FF);
            unpack_u16_le(&raw[y_sz * 2..(y_sz + uv_sz) * 2], &mut u, 0x03FF);
            unpack_u16_le(&raw[(y_sz + uv_sz) * 2..], &mut v, 0x03FF);
        }
        VideoPixFmt::Yuv420P16 | VideoPixFmt::Yuv422P16 => {
            unpack_u16_le(&raw[..y_sz * 2], &mut y, 0xFFFF);
            unpack_u16_le(&raw[y_sz * 2..(y_sz + uv_sz) * 2], &mut u, 0xFFFF);
            unpack_u16_le(&raw[(y_sz + uv_sz) * 2..], &mut v, 0xFFFF);
        }
        VideoPixFmt::V210 => {
            let stride = w.div_ceil(48) * 128;
            for row in 0..h {
                let rbuf = &raw[row * stride..(row + 1) * stride];
                let (yo, uo) = (row * w, row * cw);
                let mut x = 0usize;
                let mut bo = 0usize;
                while x < w {
                    let w0 = u32::from_le_bytes([rbuf[bo], rbuf[bo + 1], rbuf[bo + 2], rbuf[bo + 3]]);
                    let w1 = u32::from_le_bytes([rbuf[bo + 4], rbuf[bo + 5], rbuf[bo + 6], rbuf[bo + 7]]);
                    let w2 = u32::from_le_bytes([rbuf[bo + 8], rbuf[bo + 9], rbuf[bo + 10], rbuf[bo + 11]]);
                    let w3 = u32::from_le_bytes([rbuf[bo + 12], rbuf[bo + 13], rbuf[bo + 14], rbuf[bo + 15]]);
                    bo += 16;
                    let ys = [w0 >> 10, w1, w1 >> 20, w2 >> 10, w3, w3 >> 20];
                    let us = [w0, w1 >> 10, w2 >> 20];
                    let vs = [w0 >> 20, w2, w3 >> 10];
                    for k in 0..6 {
                        if x + k < w { y[yo + x + k] = (ys[k] & 0x3FF) as u16; }
                    }
                    for k in 0..3 {
                        if x / 2 + k < cw {
                            u[uo + x / 2 + k] = (us[k] & 0x3FF) as u16;
                            v[uo + x / 2 + k] = (vs[k] & 0x3FF) as u16;
                        }
                    }
                    x += 6;
                }
            }
        }
    }
    Ok(PlanarFrame { w, h, cw, ch, bits, y, u, v })
}

/// Unpacks raw pixel bytes for lossy DCT coding (`Rgb24` uses full-range BT.601 YCbCr).
pub fn unpack_to_planar_lossy(fmt: VideoPixFmt, w: usize, h: usize, raw: &[u8]) -> Result<PlanarFrame, String> {
    let mut f = unpack_to_planar(fmt, w, h, raw)?;
    if fmt == VideoPixFmt::Rgb24 {
        for i in 0..(w * h) {
            let (r, g, b) = (i32::from(f.y[i]), i32::from(f.u[i]), i32::from(f.v[i]));
            f.y[i] = ((77 * r + 150 * g + 29 * b + 128) >> 8).clamp(0, 255) as u16;
            f.u[i] = (((-43 * r - 85 * g + 128 * b + 128) >> 8) + 128).clamp(0, 255) as u16;
            f.v[i] = (((128 * r - 107 * g - 21 * b + 128) >> 8) + 128).clamp(0, 255) as u16;
        }
    }
    Ok(f)
}

/// Packs planar `u16` samples back into the original uncompressed format.
pub fn pack_from_planar(fmt: VideoPixFmt, f: &PlanarFrame) -> Result<Vec<u8>, String> {
    let expected = fmt.frame_bytes(f.w, f.h).ok_or("invalid planar dimensions")?;
    let (y_sz, uv_sz) = (f.w * f.h, f.cw * f.ch);
    if f.y.len() != y_sz || f.u.len() != uv_sz || f.v.len() != uv_sz {
        return Err("planar buffer length mismatch".into());
    }
    let mut out = vec![0u8; expected];
    match fmt {
        VideoPixFmt::I420 | VideoPixFmt::Yuv422P | VideoPixFmt::Yuv444P => {
            for (d, &s) in out[..y_sz].iter_mut().zip(&f.y) { *d = s.min(255) as u8; }
            for (d, &s) in out[y_sz..y_sz + uv_sz].iter_mut().zip(&f.u) { *d = s.min(255) as u8; }
            for (d, &s) in out[y_sz + uv_sz..].iter_mut().zip(&f.v) { *d = s.min(255) as u8; }
        }
        VideoPixFmt::Yv12 => {
            for (d, &s) in out[..y_sz].iter_mut().zip(&f.y) { *d = s.min(255) as u8; }
            for (d, &s) in out[y_sz..y_sz + uv_sz].iter_mut().zip(&f.v) { *d = s.min(255) as u8; }
            for (d, &s) in out[y_sz + uv_sz..].iter_mut().zip(&f.u) { *d = s.min(255) as u8; }
        }
        VideoPixFmt::Nv12 => {
            for (d, &s) in out[..y_sz].iter_mut().zip(&f.y) { *d = s.min(255) as u8; }
            for (i, ch) in out[y_sz..].as_chunks_mut::<2>().0.iter_mut().enumerate() {
                ch[0] = f.u[i].min(255) as u8;
                ch[1] = f.v[i].min(255) as u8;
            }
        }
        VideoPixFmt::Yuy2 => {
            for (i, q) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                q[0] = f.y[i * 2].min(255) as u8;
                q[1] = f.u[i].min(255) as u8;
                q[2] = f.y[i * 2 + 1].min(255) as u8;
                q[3] = f.v[i].min(255) as u8;
            }
        }
        VideoPixFmt::Uyvy => {
            for (i, q) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                q[0] = f.u[i].min(255) as u8;
                q[1] = f.y[i * 2].min(255) as u8;
                q[2] = f.v[i].min(255) as u8;
                q[3] = f.y[i * 2 + 1].min(255) as u8;
            }
        }
        VideoPixFmt::Rgb24 => {
            for (i, p) in out.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                p[0] = f.y[i].min(255) as u8;
                p[1] = f.u[i].min(255) as u8;
                p[2] = f.v[i].min(255) as u8;
            }
        }
        VideoPixFmt::Yuv420P10 | VideoPixFmt::Yuv422P10 | VideoPixFmt::Yuv444P10 => {
            pack_u16_le(&f.y, &mut out[..y_sz * 2], 1023);
            pack_u16_le(&f.u, &mut out[y_sz * 2..(y_sz + uv_sz) * 2], 1023);
            pack_u16_le(&f.v, &mut out[(y_sz + uv_sz) * 2..], 1023);
        }
        VideoPixFmt::Yuv420P16 | VideoPixFmt::Yuv422P16 => {
            pack_u16_le(&f.y, &mut out[..y_sz * 2], 65535);
            pack_u16_le(&f.u, &mut out[y_sz * 2..(y_sz + uv_sz) * 2], 65535);
            pack_u16_le(&f.v, &mut out[(y_sz + uv_sz) * 2..], 65535);
        }
        VideoPixFmt::V210 => {
            let stride = f.w.div_ceil(48) * 128;
            for row in 0..f.h {
                let rbuf = &mut out[row * stride..(row + 1) * stride];
                let (yo, uo) = (row * f.w, row * f.cw);
                let (mut x, mut bo) = (0usize, 0usize);
                while x < f.w {
                    let gv = |src: &[u16], i: usize, lim: usize| -> u32 {
                        if i < lim { u32::from(src[i].min(1023)) } else { 0 }
                    };
                    let w0 = gv(&f.u, uo + x / 2, uo + f.cw) | (gv(&f.y, yo + x, yo + f.w) << 10) | (gv(&f.v, uo + x / 2, uo + f.cw) << 20);
                    let w1 = gv(&f.y, yo + x + 1, yo + f.w) | (gv(&f.u, uo + x / 2 + 1, uo + f.cw) << 10) | (gv(&f.y, yo + x + 2, yo + f.w) << 20);
                    let w2 = gv(&f.v, uo + x / 2 + 1, uo + f.cw) | (gv(&f.y, yo + x + 3, yo + f.w) << 10) | (gv(&f.u, uo + x / 2 + 2, uo + f.cw) << 20);
                    let w3 = gv(&f.y, yo + x + 4, yo + f.w) | (gv(&f.v, uo + x / 2 + 2, uo + f.cw) << 10) | (gv(&f.y, yo + x + 5, yo + f.w) << 20);
                    rbuf[bo..bo + 4].copy_from_slice(&w0.to_le_bytes());
                    rbuf[bo + 4..bo + 8].copy_from_slice(&w1.to_le_bytes());
                    rbuf[bo + 8..bo + 12].copy_from_slice(&w2.to_le_bytes());
                    rbuf[bo + 12..bo + 16].copy_from_slice(&w3.to_le_bytes());
                    bo += 16;
                    x += 6;
                }
            }
        }
    }
    Ok(out)
}

/// Packs lossy DCT planar output (`Rgb24` converts full-range BT.601 YCbCr back to RGB).
pub fn pack_from_planar_lossy(fmt: VideoPixFmt, f: &PlanarFrame) -> Result<Vec<u8>, String> {
    if fmt != VideoPixFmt::Rgb24 {
        return pack_from_planar(fmt, f);
    }
    let mut rgb = f.clone();
    for i in 0..(f.w * f.h) {
        let y = i32::from(f.y[i]);
        let cb = i32::from(f.u[i]) - 128;
        let cr = i32::from(f.v[i]) - 128;
        rgb.y[i] = (y + ((359 * cr + 128) >> 8)).clamp(0, 255) as u16;
        rgb.u[i] = (y - ((88 * cb + 183 * cr + 128) >> 8)).clamp(0, 255) as u16;
        rgb.v[i] = (y + ((454 * cb + 128) >> 8)).clamp(0, 255) as u16;
    }
    pack_from_planar(fmt, &rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_pixel_formats_roundtrip() {
        let all = [
            VideoPixFmt::I420, VideoPixFmt::Yv12, VideoPixFmt::Nv12, VideoPixFmt::Yuy2,
            VideoPixFmt::Uyvy, VideoPixFmt::Yuv422P, VideoPixFmt::Yuv444P, VideoPixFmt::Rgb24,
            VideoPixFmt::Yuv420P10, VideoPixFmt::Yuv422P10, VideoPixFmt::Yuv444P10,
            VideoPixFmt::V210, VideoPixFmt::Yuv420P16, VideoPixFmt::Yuv422P16,
        ];
        for &fmt in &all {
            for &(w, h) in &[(48usize, 32usize), (52usize, 24usize)] {
                let (cw, ch) = fmt.chroma_dims(w, h);
                let bits = fmt.bit_depth();
                let mask = if bits == 8 { 255u16 } else if bits == 10 { 1023u16 } else { 65535u16 };
                let y = (0..(w * h)).map(|i| ((i * 37 + 13) as u16) & mask).collect();
                let u = (0..(cw * ch)).map(|i| ((i * 19 + 7) as u16) & mask).collect();
                let v = (0..(cw * ch)).map(|i| ((i * 29 + 3) as u16) & mask).collect();
                let pf = PlanarFrame { w, h, cw, ch, bits, y, u, v };
                let packed = pack_from_planar(fmt, &pf).unwrap();
                assert_eq!(packed.len(), fmt.frame_bytes(w, h).unwrap(), "fmt={}", fmt.label());
                let back = unpack_to_planar(fmt, w, h, &packed).unwrap();
                assert_eq!(back, pf, "roundtrip failed for {} {w}x{h}", fmt.label());
            }
        }
        let rgb = [120u8, 180, 90].repeat(16 * 16);
        let lp = unpack_to_planar_lossy(VideoPixFmt::Rgb24, 16, 16, &rgb).unwrap();
        let rb = pack_from_planar_lossy(VideoPixFmt::Rgb24, &lp).unwrap();
        assert!(rgb.iter().zip(&rb).all(|(&a, &b)| (i32::from(a) - i32::from(b)).abs() <= 2));
    }
}
