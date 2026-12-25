// Broad uncompressed image header probing: PNM 8/16, BMP 24/32, TGA 8/24/32, TIFF/DNG, DPX, EXR.
#[path = "image_demux_pro.rs"]
mod image_demux_pro;

use crate::image_pix::{ImageContainer, ImageMeta, ImagePixFmt};
use crate::raw16_codec::Raw16Mode;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

#[inline] fn r_u16_le(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
#[inline] fn r_u32_le(b: &[u8], o: usize) -> u32 { u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn r_i32_le(b: &[u8], o: usize) -> i32 { i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) }
#[inline] fn is_pnm_ws(b: u8) -> bool { matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0b | 0x0c) }

fn skip_pnm_ws_comments(raw: &[u8], mut pos: usize) -> usize {
    while pos < raw.len() {
        if is_pnm_ws(raw[pos]) { pos += 1; }
        else if raw[pos] == b'#' { while pos < raw.len() && raw[pos] != b'\n' && raw[pos] != b'\r' { pos += 1; } }
        else { break; }
    }
    pos
}

fn read_pnm_u32(raw: &[u8], pos: usize) -> Option<(u32, usize)> {
    let start = skip_pnm_ws_comments(raw, pos);
    let (mut cur, mut val) = (start, 0u32);
    while cur < raw.len() && raw[cur].is_ascii_digit() {
        val = val.checked_mul(10)?.checked_add(u32::from(raw[cur] - b'0'))?;
        cur += 1;
    }
    (cur > start).then_some((val, cur))
}

fn parse_pnm_image(head: &[u8], file_size: Option<u64>) -> Option<ImageMeta> {
    if head.len() < 4 || head[0] != b'P' || (!is_pnm_ws(head[2]) && head[2] != b'#') { return None; }
    let is_rgb = match head[1] { b'6' => true, b'5' => false, _ => return None };
    let (w, p1) = read_pnm_u32(head, 2)?;
    let (h, p2) = read_pnm_u32(head, p1)?;
    let (maxval, p3) = read_pnm_u32(head, p2)?;
    if p3 >= head.len() || !is_pnm_ws(head[p3]) || w < 1 || h < 1 || maxval == 0 || maxval > 65535 { return None; }
    let pix_fmt = match (is_rgb, maxval > 255) {
        (true, false) => ImagePixFmt::Rgb8, (false, false) => ImagePixFmt::Gray8,
        (true, true) => ImagePixFmt::Rgb16Be, (false, true) => ImagePixFmt::Gray16Be,
    };
    let pix_offset = (p3 + 1) as u64;
    let pix_len = pix_fmt.body_bytes(w as usize, h as usize, 0)? as u64;
    if let Some(fsz) = file_size && fsz != pix_offset.checked_add(pix_len)? { return None; }
    Some(ImageMeta {
        container: ImageContainer::Pnm, pix_fmt, width: w, height: h, row_stride: 0,
        top_down: true, pix_offset, pix_len, exr_y_min: 0, exr_ch_order: [0, 1, 2, 3],
    })
}

fn parse_bmp_image(head: &[u8], file_size: Option<u64>) -> Option<ImageMeta> {
    if head.len() < 54 || &head[0..2] != b"BM" { return None; }
    let pix_offset = u64::from(r_u32_le(head, 10));
    let dib_size = r_u32_le(head, 14);
    if dib_size < 40 || pix_offset < 14u64 + u64::from(dib_size) { return None; }
    let w_s = r_i32_le(head, 18);
    let h_s = r_i32_le(head, 22);
    let (planes, bpp, comp) = (r_u16_le(head, 26), r_u16_le(head, 28), r_u32_le(head, 30));
    if planes != 1 || !matches!(bpp, 24 | 32) || w_s < 8 || h_s.unsigned_abs() < 8 { return None; }
    let bgra_bf = comp == 3 && bpp == 32 && dib_size >= 56 && head.len() >= 70
        && r_u32_le(head, 54) == 0x00FF_0000 && r_u32_le(head, 58) == 0x0000_FF00
        && r_u32_le(head, 62) == 0x0000_00FF && r_u32_le(head, 66) == 0xFF00_0000;
    if comp != 0 && !bgra_bf { return None; }
    let (w, h) = (w_s as u32, h_s.unsigned_abs());
    let pix_fmt = if bpp == 24 { ImagePixFmt::Bgr8 } else { ImagePixFmt::Bgra8 };
    let stride = (w.checked_mul(u32::from(bpp / 8))?.checked_add(3)?) & !3;
    let pix_len = pix_fmt.body_bytes(w as usize, h as usize, stride)? as u64;
    if let Some(fsz) = file_size && pix_offset.checked_add(pix_len)? > fsz { return None; }
    Some(ImageMeta {
        container: ImageContainer::Bmp, pix_fmt, width: w, height: h, row_stride: stride,
        top_down: h_s < 0, pix_offset, pix_len, exr_y_min: 0, exr_ch_order: [0, 1, 2, 3],
    })
}

fn parse_tga_image(name: &str, head: &[u8], file_size: Option<u64>, file: Option<&mut File>) -> Option<ImageMeta> {
    if head.len() < 18 || head[1] != 0 || head[3..8] != [0; 5] { return None; }
    let (id_len, img_type, w, h, bpp, desc) = (head[0] as u64, head[2], u32::from(r_u16_le(head, 12)), u32::from(r_u16_le(head, 14)), head[16], head[17]);
    let pix_fmt = match (img_type, bpp) {
        (2, 24) => ImagePixFmt::Bgr8, (2, 32) => ImagePixFmt::Bgra8, (3, 8) => ImagePixFmt::Gray8, _ => return None,
    };
    let alpha_bits = desc & 0x0F;
    if (desc & 0xC0) != 0 || w < 8 || h < 8 || w > 65536 || h > 65536 { return None; }
    if bpp == 32 && !matches!(alpha_bits, 0 | 8) { return None; }
    if bpp != 32 && alpha_bits != 0 { return None; }
    let pix_offset = 18u64 + id_len;
    let pix_len = pix_fmt.body_bytes(w as usize, h as usize, 0)? as u64;
    if let (Some(fsz), Some(f)) = (file_size, file) {
        let end = pix_offset.checked_add(pix_len)?;
        if fsz != end {
            if fsz < end + 26 { return None; }
            let mut sig = [0u8; 18];
            if f.seek(SeekFrom::Start(fsz - 18)).is_err() || f.read_exact(&mut sig).is_err() || &sig != b"TRUEVISION-XFILE.\0" {
                return None;
            }
        }
    } else if !name.to_ascii_lowercase().ends_with(".tga") {
        return None;
    }
    Some(ImageMeta {
        container: ImageContainer::Tga, pix_fmt, width: w, height: h, row_stride: 0,
        top_down: (desc & 0x20) != 0, pix_offset, pix_len, exr_y_min: 0, exr_ch_order: [0, 1, 2, 3],
    })
}

/// Maps explicit `--raw-geom` metadata into an `ImageMeta` for broad/lossy image streaming.
pub fn meta_from_raw_geom(w: u32, h: u32, mode: Raw16Mode, file_size: u64) -> Option<ImageMeta> {
    let pix_fmt = match mode {
        Raw16Mode::Rgb16Le => ImagePixFmt::Rgb16Le, Raw16Mode::Rgb16Be => ImagePixFmt::Rgb16Be,
        Raw16Mode::Bayer16Le => ImagePixFmt::Bayer16Le, Raw16Mode::Bayer16Be => ImagePixFmt::Bayer16Be,
        Raw16Mode::Gray16Le => ImagePixFmt::Gray16Le, Raw16Mode::Gray16Be => ImagePixFmt::Gray16Be,
    };
    let pix_len = pix_fmt.body_bytes(w as usize, h as usize, 0)? as u64;
    if file_size != pix_len { return None; }
    Some(ImageMeta {
        container: ImageContainer::Raw, pix_fmt, width: w, height: h, row_stride: 0,
        top_down: true, pix_offset: 0, pix_len, exr_y_min: 0, exr_ch_order: [0, 1, 2, 3],
    })
}

/// Fast prefix-only probe used by `router::classify` for uncompressed raw image formats.
pub fn parse_image_header_prefix(name: &str, head: &[u8]) -> Option<ImageMeta> {
    if let Some(m) = parse_pnm_image(head, None) { return Some(m); }
    if let Some(m) = parse_bmp_image(head, None) { return Some(m); }
    if let Some(m) = image_demux_pro::parse_dpx_image(head, None) { return Some(m); }
    if let Some(m) = image_demux_pro::parse_exr_image(head, None, None) { return Some(m); }
    if let Some(m) = image_demux_pro::parse_tiff_dng_prefix(head) { return Some(m); }
    parse_tga_image(name, head, None, None)
}

/// Full-file uncompressed image probe supporting EOF TIFF/DNG IFDs and TGA v2.0 footers.
pub fn probe_image_file(name: &str, file: &mut File, file_size: u64) -> Result<Option<ImageMeta>, String> {
    if file_size < 18 { return Ok(None); }
    let take = file_size.min(16384) as usize;
    let mut head = vec![0u8; take];
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    file.read_exact(&mut head).map_err(|e| e.to_string())?;
    if let Some(m) = parse_pnm_image(&head, Some(file_size)) { return Ok(Some(m)); }
    if let Some(m) = parse_bmp_image(&head, Some(file_size)) { return Ok(Some(m)); }
    if let Some(m) = image_demux_pro::parse_dpx_image(&head, Some(file_size)) { return Ok(Some(m)); }
    if let Some(m) = image_demux_pro::parse_exr_image(&head, Some(file_size), Some(file)) { return Ok(Some(m)); }
    if head.starts_with(b"II\x2A\x00") || head.starts_with(b"MM\x00\x2A") {
        return image_demux_pro::probe_tiff_dng_file(file, file_size);
    }
    Ok(parse_tga_image(name, &head, Some(file_size), Some(file)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_demux_all_formats_and_bailouts() {
        let dir = std::env::temp_dir().join("tipiti_img_demux_unit");
        let _ = std::fs::create_dir_all(&dir);
        // 1. PNM 8/16
        let mut p6 = b"P6\n16 12\n255\n".to_vec();
        p6.resize(p6.len() + 16 * 12 * 3, 0);
        assert_eq!(parse_image_header_prefix("a.ppm", &p6).unwrap().pix_fmt, ImagePixFmt::Rgb8);
        // 2. BMP 24 padded
        let mut bmp = vec![0u8; 54 + 40 * 10];
        bmp[0..2].copy_from_slice(b"BM");
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&13i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&(-10i32).to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        let bm = parse_image_header_prefix("a.bmp", &bmp).unwrap();
        assert_eq!((bm.row_stride, bm.top_down), (40, true));
        // 3. TGA with footer and non-.tga rejection
        let mut tga = vec![0u8; 18 + 16 * 12 * 4 + 26];
        tga[2] = 2; tga[12..14].copy_from_slice(&16u16.to_le_bytes());
        tga[14..16].copy_from_slice(&12u16.to_le_bytes()); tga[16] = 32; tga[17] = 0x28;
        let tlen = tga.len(); tga[tlen - 18..].copy_from_slice(b"TRUEVISION-XFILE.\0");
        assert!(parse_image_header_prefix("blob.bin", &tga).is_none());
        let tp = dir.join("ok.tga");
        std::fs::write(&tp, &tga).unwrap();
        let mut tf = File::open(&tp).unwrap();
        assert_eq!(probe_image_file("ok.tga", &mut tf, tga.len() as u64).unwrap().unwrap().pix_fmt, ImagePixFmt::Bgra8);
        // 4. EOF-IFD TIFF + compressed TIFF bailout
        let make_tiff = |comp: u16, eof_ifd: bool, bayer: bool| -> Vec<u8> {
            let (w, h, spp, bps) = if bayer { (16u32, 12u32, 1u16, 16u16) } else { (16, 12, 3, 16) };
            let px_len = w * h * u32::from(spp) * u32::from(bps / 8);
            let mut ifd = Vec::new();
            let push_e = |v: &mut Vec<u8>, tag: u16, ty: u16, cnt: u32, val: u32| {
                v.extend_from_slice(&tag.to_le_bytes()); v.extend_from_slice(&ty.to_le_bytes());
                v.extend_from_slice(&cnt.to_le_bytes()); v.extend_from_slice(&val.to_le_bytes());
            };
            let px_off = if eof_ifd { 8u32 } else { 180u32 };
            let ifd_off = if eof_ifd { 8 + px_len } else { 8 };
            let bps_off = ifd_off + 2 + 8 * 12 + 4;
            ifd.extend_from_slice(&8u16.to_le_bytes());
            push_e(&mut ifd, 256, 4, 1, w); push_e(&mut ifd, 257, 4, 1, h);
            push_e(&mut ifd, 258, 3, u32::from(spp), if spp == 1 { u32::from(bps) } else { bps_off });
            push_e(&mut ifd, 259, 3, 1, u32::from(comp));
            push_e(&mut ifd, 262, 3, 1, if bayer { 32803 } else { 2 });
            push_e(&mut ifd, 273, 4, 1, px_off); push_e(&mut ifd, 277, 3, 1, u32::from(spp));
            push_e(&mut ifd, 279, 4, 1, px_len); ifd.extend_from_slice(&0u32.to_le_bytes());
            let mut out = vec![0u8; 8]; out[0..4].copy_from_slice(b"II\x2A\x00"); out[4..8].copy_from_slice(&ifd_off.to_le_bytes());
            if eof_ifd {
                out.resize(8 + px_len as usize, 0); out.extend_from_slice(&ifd);
                if spp > 1 { for _ in 0..spp { out.extend_from_slice(&bps.to_le_bytes()); } }
            } else {
                out.extend_from_slice(&ifd);
                if spp > 1 { for _ in 0..spp { out.extend_from_slice(&bps.to_le_bytes()); } }
                out.resize(px_off as usize + px_len as usize, 0);
            }
            out
        };
        let t_eof = make_tiff(1, true, false);
        let tep = dir.join("eof.tiff"); std::fs::File::create(&tep).unwrap().write_all(&t_eof).unwrap();
        let mut tef = File::open(&tep).unwrap();
        assert_eq!(probe_image_file("eof.tiff", &mut tef, t_eof.len() as u64).unwrap().unwrap().pix_fmt, ImagePixFmt::Rgb16Le);
        assert!(parse_image_header_prefix("lzw.tiff", &make_tiff(5, false, false)).is_none());
        assert_eq!(parse_image_header_prefix("a.dng", &make_tiff(1, false, true)).unwrap().container, ImageContainer::Dng);
        // 5. DPX 10-bit SDPX + RLE bailout
        let mut dpx = vec![0u8; 1664 + 16 * 12 * 4];
        dpx[0..4].copy_from_slice(b"SDPX"); dpx[4..8].copy_from_slice(&1664u32.to_be_bytes());
        dpx[770..772].copy_from_slice(&1u16.to_be_bytes());
        dpx[772..776].copy_from_slice(&16u32.to_be_bytes()); dpx[776..780].copy_from_slice(&12u32.to_be_bytes());
        dpx[800] = 50; dpx[803] = 10; dpx[804..806].copy_from_slice(&1u16.to_be_bytes());
        assert_eq!(parse_image_header_prefix("f.dpx", &dpx).unwrap().pix_fmt, ImagePixFmt::Dpx10RgbBeA);
        dpx[806..808].copy_from_slice(&1u16.to_be_bytes());
        assert!(parse_image_header_prefix("f.dpx", &dpx).is_none());
        // 6. OpenEXR HALF + compressed ZIP bailout
        let mut exr = b"\x76\x2F\x31\x01\x02\x00\x00\x00".to_vec();
        let add_attr = |v: &mut Vec<u8>, k: &[u8], t: &[u8], data: &[u8]| {
            v.extend_from_slice(k); v.push(0); v.extend_from_slice(t); v.push(0);
            v.extend_from_slice(&(data.len() as u32).to_le_bytes()); v.extend_from_slice(data);
        };
        let mut ch = Vec::new();
        for name in [b"B", b"G", b"R"] { ch.extend_from_slice(name); ch.push(0); ch.extend_from_slice(&1i32.to_le_bytes()); ch.extend_from_slice(&[0; 4]); ch.extend_from_slice(&1i32.to_le_bytes()); ch.extend_from_slice(&1i32.to_le_bytes()); }
        ch.push(0);
        add_attr(&mut exr, b"channels", b"chlist", &ch);
        add_attr(&mut exr, b"compression", b"compression", &[0]);
        let mut dw = Vec::new(); for x in [0i32, 0, 15, 11] { dw.extend_from_slice(&x.to_le_bytes()); }
        add_attr(&mut exr, b"dataWindow", b"box2i", &dw);
        exr.push(0);
        let po = exr.len() + 12 * 8;
        for y in 0..12u64 { exr.extend_from_slice(&(po as u64 + y * (8 + 16 * 6)).to_le_bytes()); }
        for y in 0..12i32 { exr.extend_from_slice(&y.to_le_bytes()); exr.extend_from_slice(&(16 * 6u32).to_le_bytes()); exr.resize(exr.len() + 16 * 6, 0); }
        let em = parse_image_header_prefix("a.exr", &exr).unwrap();
        assert_eq!((em.pix_fmt, em.exr_ch_order), (ImagePixFmt::ExrHalfRgb, [2, 1, 0, 255]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
