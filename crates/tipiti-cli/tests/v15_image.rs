// End-to-end tests for Sprint 3 broad image formats, lossless alpha, and VFS mount reads.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tipiti_core::vfs::{VfsOptions, VirtualFs};

const BIN: &str = env!("CARGO_BIN_EXE_tipiti");

fn tmp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_v15_img_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(BIN).args(args).output().expect("spawn tipiti")
}

fn synth_px(w: usize, h: usize, bpp: usize, alpha: bool) -> Vec<u8> {
    let mut out = vec![0u8; w * h * bpp];
    for y in 0..h {
        for x in 0..w {
            let p = (y * w + x) * bpp;
            for c in 0..bpp {
                out[p + c] = if alpha && c == bpp - 1 { ((x * 13 + y * 29) & 0xFF) as u8 }
                             else { ((x * 3 + y * 5 + c * 17) & 0xFF) as u8 };
            }
        }
    }
    out
}

fn build_bmp(w: u32, h: u32, bpp: u16) -> Vec<u8> {
    let stride = ((w * u32::from(bpp / 8) + 3) & !3) as usize;
    let mut out = vec![0u8; 54 + stride * h as usize];
    out[0..2].copy_from_slice(b"BM");
    let flen = out.len() as u32;
    out[2..6].copy_from_slice(&flen.to_le_bytes());
    out[10..14].copy_from_slice(&54u32.to_le_bytes());
    out[14..18].copy_from_slice(&40u32.to_le_bytes());
    out[18..22].copy_from_slice(&(w as i32).to_le_bytes());
    out[22..26].copy_from_slice(&(-(h as i32)).to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes());
    out[28..30].copy_from_slice(&bpp.to_le_bytes());
    let px = synth_px(w as usize, h as usize, usize::from(bpp / 8), bpp == 32);
    let row_len = w as usize * usize::from(bpp / 8);
    for y in 0..h as usize { out[54 + y * stride..54 + y * stride + row_len].copy_from_slice(&px[y * row_len..(y + 1) * row_len]); }
    out
}

fn build_tga32(w: u16, h: u16) -> Vec<u8> {
    let mut out = vec![0u8; 18];
    out[2] = 2; out[12..14].copy_from_slice(&w.to_le_bytes());
    out[14..16].copy_from_slice(&h.to_le_bytes()); out[16] = 32; out[17] = 0x28;
    out.extend_from_slice(&synth_px(w as usize, h as usize, 4, true));
    let mut footer = [0u8; 26];
    footer[8..26].copy_from_slice(b"TRUEVISION-XFILE.\0");
    out.extend_from_slice(&footer);
    out
}

fn push_ifd(v: &mut Vec<u8>, tag: u16, ty: u16, cnt: u32, val: u32) {
    v.extend_from_slice(&tag.to_le_bytes()); v.extend_from_slice(&ty.to_le_bytes());
    v.extend_from_slice(&cnt.to_le_bytes()); v.extend_from_slice(&val.to_le_bytes());
}

fn build_tiff(w: u32, h: u32, spp: u16, bps: u16, comp: u16, eof_ifd: bool) -> Vec<u8> {
    let px = synth_px(w as usize, h as usize, usize::from(spp) * usize::from(bps / 8), spp == 4);
    let px_off = if eof_ifd { 8u32 } else { 180u32 };
    let ifd_off = if eof_ifd { 8 + px.len() as u32 } else { 8u32 };
    let bps_off = ifd_off + 2 + 8 * 12 + 4;
    let mut ifd = Vec::new();
    ifd.extend_from_slice(&8u16.to_le_bytes());
    push_ifd(&mut ifd, 256, 4, 1, w); push_ifd(&mut ifd, 257, 4, 1, h);
    push_ifd(&mut ifd, 258, 3, u32::from(spp), if spp == 1 { u32::from(bps) } else { bps_off });
    push_ifd(&mut ifd, 259, 3, 1, u32::from(comp)); push_ifd(&mut ifd, 262, 3, 1, 2);
    push_ifd(&mut ifd, 273, 4, 1, px_off); push_ifd(&mut ifd, 277, 3, 1, u32::from(spp));
    push_ifd(&mut ifd, 279, 4, 1, px.len() as u32); ifd.extend_from_slice(&0u32.to_le_bytes());
    let mut out = vec![0u8; 8];
    out[0..4].copy_from_slice(b"II\x2A\x00"); out[4..8].copy_from_slice(&ifd_off.to_le_bytes());
    if eof_ifd {
        out.extend_from_slice(&px); out.extend_from_slice(&ifd);
        if spp > 1 { for _ in 0..spp { out.extend_from_slice(&bps.to_le_bytes()); } }
    } else {
        out.extend_from_slice(&ifd);
        if spp > 1 { for _ in 0..spp { out.extend_from_slice(&bps.to_le_bytes()); } }
        out.resize(px_off as usize, 0); out.extend_from_slice(&px);
    }
    out
}

fn build_dng_subifd(w: u32, h: u32) -> Vec<u8> {
    let px = synth_px(w as usize, h as usize, 2, false);
    let sub_off = 160u32;
    let px_off = 320u32;
    let mut ifd0 = Vec::new();
    ifd0.extend_from_slice(&4u16.to_le_bytes());
    push_ifd(&mut ifd0, 256, 4, 1, 8); push_ifd(&mut ifd0, 257, 4, 1, 8);
    push_ifd(&mut ifd0, 330, 4, 1, sub_off); push_ifd(&mut ifd0, 50706, 1, 4, 0x0000_0401);
    ifd0.extend_from_slice(&0u32.to_le_bytes());
    let mut sub = Vec::new();
    sub.extend_from_slice(&8u16.to_le_bytes());
    push_ifd(&mut sub, 256, 4, 1, w); push_ifd(&mut sub, 257, 4, 1, h);
    push_ifd(&mut sub, 258, 3, 1, 16); push_ifd(&mut sub, 259, 3, 1, 1);
    push_ifd(&mut sub, 262, 3, 1, 32803); push_ifd(&mut sub, 273, 4, 1, px_off);
    push_ifd(&mut sub, 277, 3, 1, 1); push_ifd(&mut sub, 279, 4, 1, px.len() as u32);
    sub.extend_from_slice(&0u32.to_le_bytes());
    let mut out = vec![0u8; px_off as usize];
    out[0..4].copy_from_slice(b"II\x2A\x00"); out[4..8].copy_from_slice(&8u32.to_le_bytes());
    out[8..8 + ifd0.len()].copy_from_slice(&ifd0);
    out[sub_off as usize..sub_off as usize + sub.len()].copy_from_slice(&sub);
    out.extend_from_slice(&px);
    out
}

fn build_dpx(w: u32, h: u32, b10: bool) -> Vec<u8> {
    let mut out = vec![0u8; 1664];
    let be = b10;
    out[0..4].copy_from_slice(if be { b"SDPX" } else { b"XPDS" });
    let w32 = |v: &mut [u8], o: usize, x: u32| v[o..o + 4].copy_from_slice(&if be { x.to_be_bytes() } else { x.to_le_bytes() });
    let w16 = |v: &mut [u8], o: usize, x: u16| v[o..o + 2].copy_from_slice(&if be { x.to_be_bytes() } else { x.to_le_bytes() });
    w32(&mut out, 4, 1664); w16(&mut out, 770, 1); w32(&mut out, 772, w); w32(&mut out, 776, h);
    out[800] = 50; out[803] = if b10 { 10 } else { 16 }; w16(&mut out, 804, if b10 { 1 } else { 0 });
    if b10 {
        for y in 0..h { for x in 0..w {
            let r = (x * 11 + y * 5) & 0x3FF; let g = (x * 7 + y * 9) & 0x3FF; let b = (x * 3 + y * 13) & 0x3FF;
            out.extend_from_slice(&((r << 22) | (g << 12) | (b << 2)).to_be_bytes());
        }}
    } else {
        out.extend_from_slice(&synth_px(w as usize, h as usize, 6, false));
    }
    out
}

fn build_exr_rgba(w: usize, h: usize, is_f32: bool) -> Vec<u8> {
    let mut out = b"\x76\x2F\x31\x01\x02\x00\x00\x00".to_vec();
    let add = |v: &mut Vec<u8>, k: &[u8], t: &[u8], d: &[u8]| {
        v.extend_from_slice(k); v.push(0); v.extend_from_slice(t); v.push(0);
        v.extend_from_slice(&(d.len() as u32).to_le_bytes()); v.extend_from_slice(d);
    };
    let pt = if is_f32 { 2i32 } else { 1i32 };
    let mut ch = Vec::new();
    for nm in [b"A", b"B", b"G", b"R"] {
        ch.extend_from_slice(nm); ch.push(0); ch.extend_from_slice(&pt.to_le_bytes());
        ch.extend_from_slice(&[0; 4]); ch.extend_from_slice(&1i32.to_le_bytes()); ch.extend_from_slice(&1i32.to_le_bytes());
    }
    ch.push(0);
    add(&mut out, b"channels", b"chlist", &ch); add(&mut out, b"compression", b"compression", &[0]);
    let mut dw = Vec::new(); for x in [0i32, 0, w as i32 - 1, h as i32 - 1] { dw.extend_from_slice(&x.to_le_bytes()); }
    add(&mut out, b"dataWindow", b"box2i", &dw); out.push(0);
    let ch_sz = if is_f32 { 4 } else { 2 };
    let row_data = 4 * w * ch_sz;
    let po = out.len() + h * 8;
    for y in 0..h { out.extend_from_slice(&((po + y * (8 + row_data)) as u64).to_le_bytes()); }
    for y in 0..h {
        out.extend_from_slice(&(y as i32).to_le_bytes()); out.extend_from_slice(&(row_data as u32).to_le_bytes());
        for ci in 0..4usize {
            for x in 0..w {
                if is_f32 {
                    let fv = if ci == 0 { ((x * 7 + y * 13) % 100) as f32 * 0.01 } else { (x + y + ci * 5) as f32 * 0.02 };
                    out.extend_from_slice(&fv.to_le_bytes());
                } else {
                    let hv = if ci == 0 { 0x3C00u16.wrapping_add(((x + y) % 64) as u16) } else { 0x3800u16 + ((x * 3 + y * 5 + ci * 9) & 0x3FF) as u16 };
                    out.extend_from_slice(&hv.to_le_bytes());
                }
            }
        }
    }
    out
}

#[test]
fn test_broad_image_formats_alpha_lossless_and_vfs() {
    let dir = tmp_dir("all");
    let mut p6_8 = b"P6\n48 32\n255\n".to_vec(); p6_8.extend_from_slice(&synth_px(48, 32, 3, false));
    let mut p5_8 = b"P5\n48 32\n255\n".to_vec(); p5_8.extend_from_slice(&synth_px(48, 32, 1, false));
    let mut p6_16 = b"P6\n48 32\n65535\n".to_vec(); p6_16.extend_from_slice(&synth_px(48, 32, 6, false));
    type ImgCase<'a> = (&'a str, Vec<u8>, Option<(usize, usize, usize)>);
    let cases: Vec<ImgCase<'_>> = vec![
        ("rgb8.ppm", p6_8, None),
        ("gray8.pgm", p5_8, None),
        ("rgb16.ppm", p6_16, None),
        ("photo24.bmp", build_bmp(45, 32, 24), None),
        ("sprite32.bmp", build_bmp(48, 32, 32), Some((54, 4, 3))),
        ("tex32.tga", build_tga32(48, 32), Some((18, 4, 3))),
        ("scan16.tiff", build_tiff(48, 32, 3, 16, 1, true), None),
        ("rgba8.tiff", build_tiff(48, 32, 4, 8, 1, false), Some((180, 4, 3))),
        ("camera.dng", build_dng_subifd(48, 32), None),
        ("film10.dpx", build_dpx(48, 32, true), None),
        ("film16.dpx", build_dpx(48, 32, false), None),
        ("hdr_half.exr", build_exr_rgba(48, 32, false), None),
        ("hdr_float.exr", build_exr_rgba(48, 32, true), None),
    ];

    for (name, bytes, alpha_chk) in cases {
        let src = dir.join(name); fs::write(&src, &bytes).unwrap();
        let ll_a = dir.join(format!("{name}.ll.tipiti"));
        let ll_o = dir.join(format!("oll_{name}"));
        assert!(run(&["create", ll_a.to_str().unwrap(), src.to_str().unwrap()]).status.success(), "{name} ll create");
        assert!(run(&["verify", ll_a.to_str().unwrap()]).status.success(), "{name} ll verify");
        assert!(run(&["extract", ll_a.to_str().unwrap(), "-C", ll_o.to_str().unwrap()]).status.success(), "{name} ll extract");
        assert_eq!(fs::read(ll_o.join(name)).unwrap(), bytes, "{name} lossless mismatch");

        let ls_a = dir.join(format!("{name}.ls.tipiti"));
        let ls_o = dir.join(format!("ols_{name}"));
        let c2 = run(&["create", ls_a.to_str().unwrap(), src.to_str().unwrap(), "--lossy", "streaming"]);
        assert!(c2.status.success(), "{name} ls create: {}", String::from_utf8_lossy(&c2.stderr));
        let l2 = String::from_utf8_lossy(&run(&["list", ls_a.to_str().unwrap()]).stdout).into_owned();
        assert!(l2.contains("lossy/img"), "{name} missing lossy/img: {l2}");
        assert!(run(&["verify", ls_a.to_str().unwrap()]).status.success(), "{name} ls verify");
        assert!(run(&["extract", ls_a.to_str().unwrap(), "-C", ls_o.to_str().unwrap()]).status.success(), "{name} ls extract");
        let ext = fs::read(ls_o.join(name)).unwrap();
        assert_eq!(ext.len(), bytes.len(), "{name} lossy size mismatch");
        if let Some((off, stride, aoff)) = alpha_chk {
            for i in (off..off + 48 * 32 * stride).step_by(stride) {
                assert_eq!(ext[i + aoff], bytes[i + aoff], "{name} alpha changed at {i}");
            }
        }
        if name == "tex32.tga" { assert_eq!(&ext[ext.len() - 26..], &bytes[bytes.len() - 26..]); }
        if name.ends_with(".exr") {
            let mut f = fs::File::open(&src).unwrap();
            let m = tipiti_core::probe_image_file(name, &mut f, bytes.len() as u64).unwrap().unwrap();
            let o_p = tipiti_core::image_pix::unpack_image_body(&m, &bytes[m.pix_offset as usize..], true).unwrap();
            let d_p = tipiti_core::image_pix::unpack_image_body(&m, &ext[m.pix_offset as usize..], true).unwrap();
            assert_eq!(d_p.alpha, o_p.alpha, "{name} EXR half alpha changed");
            assert_eq!(d_p.alpha_f32, o_p.alpha_f32, "{name} EXR float alpha changed");
        }
        let vfs = VirtualFs::open_with_options(&ls_a, VfsOptions { cache_bytes: 32 * 1024 * 1024, buffer_bytes: None, workers: 2, readahead: 0 }).unwrap();
        let id = vfs.lookup(1, name).unwrap();
        assert_eq!(vfs.read_slices(id, 0, ext.len() as u32).unwrap().0.as_slice(), ext.as_slice(), "{name} VFS mismatch");
    }

    // --raw-geom lossless (auto/r16) and lossy (lossy/img)
    let raw_p = dir.join("raw16.raw");
    let mut raw_b = Vec::with_capacity(64 * 48 * 6);
    for y in 0..48u16 { for x in 0..64u16 {
        let base = (x * 97 + y * 53) & 0x7FFF;
        for d in [0u16, 123, 241] { raw_b.extend_from_slice(&base.wrapping_add(d).to_le_bytes()); }
    }}
    fs::write(&raw_p, &raw_b).unwrap();
    let r_ll = dir.join("raw.ll.tipiti");
    let r_ls = dir.join("raw.ls.tipiti");
    assert!(run(&["create", r_ll.to_str().unwrap(), raw_p.to_str().unwrap(), "--raw-geom", "64x48:rgb16le"]).status.success());
    let r_ll_list = String::from_utf8_lossy(&run(&["list", r_ll.to_str().unwrap()]).stdout).into_owned();
    assert!(r_ll_list.contains("r16"), "expected r16 in: {r_ll_list}");
    assert!(run(&["create", r_ls.to_str().unwrap(), raw_p.to_str().unwrap(), "--raw-geom", "64x48:rgb16le", "--lossy", "balanced"]).status.success());
    let r_ls_list = String::from_utf8_lossy(&run(&["list", r_ls.to_str().unwrap()]).stdout).into_owned();
    assert!(r_ls_list.contains("lossy/img"), "expected lossy/img in: {r_ls_list}");

    // Protection tests: PNG, compressed TIFF, and --lossy-scope video must stay lossless
    let png_p = dir.join("x.png");
    let mut png_b = b"\x89PNG\r\n\x1a\n".to_vec(); png_b.resize(1024, 0xAB);
    fs::write(&png_p, &png_b).unwrap();
    let png_a = dir.join("png.tipiti");
    assert!(run(&["create", png_a.to_str().unwrap(), png_p.to_str().unwrap(), "--lossy", "streaming"]).status.success());
    assert!(String::from_utf8_lossy(&run(&["list", png_a.to_str().unwrap()]).stdout).contains("store/raw"));

    let lzw_p = dir.join("lzw.tiff");
    fs::write(&lzw_p, build_tiff(32, 24, 3, 8, 5, false)).unwrap();
    let lzw_a = dir.join("lzw.tipiti");
    assert!(run(&["create", lzw_a.to_str().unwrap(), lzw_p.to_str().unwrap(), "--lossy", "streaming"]).status.success());
    assert!(!String::from_utf8_lossy(&run(&["list", lzw_a.to_str().unwrap()]).stdout).contains("lossy/"));

    let sc_a = dir.join("scope.tipiti");
    assert!(run(&["create", sc_a.to_str().unwrap(), dir.join("photo24.bmp").to_str().unwrap(), "--lossy", "streaming", "--lossy-scope", "video"]).status.success());
    assert!(!String::from_utf8_lossy(&run(&["list", sc_a.to_str().unwrap()]).stdout).contains("lossy/"));

    let _ = fs::remove_dir_all(&dir);
}
