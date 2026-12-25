// End-to-end CLI test for v1.2 lossless RIFF/AVI (I420 + 5.1 24-bit PCM) GOP-parallel codec.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tipiti_bin() -> &'static str {
    env!("CARGO_BIN_EXE_tipiti")
}

fn temp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_v12_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn build_test_avi(w: u32, h: u32, n_frames: usize) -> Vec<u8> {
    let mut movi = b"movi".to_vec();
    let (fsz, ba) = ((w * h * 3 / 2) as usize, 18usize);
    let mut base_fr = vec![0u8; fsz];
    let mut s = 0x1357_9BDFu32;
    for (i, slot) in base_fr.iter_mut().enumerate() {
        s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *slot = (((i % w as usize) * 2 + (i / w as usize) * 3) as u8).wrapping_add((s >> 28) as u8);
    }
    for fi in 0..n_frames {
        let mut fr = base_fr.clone();
        for y in 4..(h as usize - 4) {
            for x in 4..(w as usize - 4) {
                s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let sx = (x + fi / 2).min(w as usize - 1);
                let sy = (y + fi / 3).min(h as usize - 1);
                fr[y * w as usize + x] = base_fr[sy * w as usize + sx].wrapping_add(((s >> 30) & 3) as u8);
            }
        }
        movi.extend_from_slice(b"00dc");
        movi.extend_from_slice(&(fr.len() as u32).to_le_bytes());
        movi.extend_from_slice(&fr);
        if fi % 2 == 0 {
            let mut pcm = Vec::with_capacity(400 * ba);
            for n in 0..400usize {
                let t = (fi * 400 + n) as f64 / 48000.0;
                let l = ((2.0 * std::f64::consts::PI * 220.0 * t).sin() * 1_500_000.0) as i32;
                let b = ((2.0 * std::f64::consts::PI * 110.0 * t).sin() * 800_000.0) as i32;
                for v in [l, l + 40, l / 2, b / 3, b, b - 30] { pcm.extend_from_slice(&v.to_le_bytes()[..3]); }
            }
            movi.extend_from_slice(b"01wb");
            movi.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
            movi.extend_from_slice(&pcm);
        }
    }
    let mut vs = b"strh\x38\x00\x00\x00vidsI420".to_vec();
    vs.resize(8 + 56, 0);
    vs.extend_from_slice(b"strf\x28\x00\x00\x00");
    vs.extend_from_slice(&40u32.to_le_bytes());
    vs.extend_from_slice(&w.to_le_bytes());
    vs.extend_from_slice(&h.to_le_bytes());
    vs.extend_from_slice(&1u16.to_le_bytes());
    vs.extend_from_slice(&12u16.to_le_bytes());
    vs.extend_from_slice(b"I420");
    vs.resize(vs.len() + 20, 0);
    let mut v_list = b"LIST".to_vec();
    v_list.extend_from_slice(&((4 + vs.len()) as u32).to_le_bytes());
    v_list.extend_from_slice(b"strl"); v_list.extend_from_slice(&vs);

    let mut aus = b"strh\x38\x00\x00\x00auds".to_vec();
    aus.resize(8 + 56, 0);
    aus.extend_from_slice(b"strf\x10\x00\x00\x00");
    aus.extend_from_slice(&1u16.to_le_bytes());
    aus.extend_from_slice(&6u16.to_le_bytes());
    aus.extend_from_slice(&48000u32.to_le_bytes());
    aus.extend_from_slice(&((48000 * ba) as u32).to_le_bytes());
    aus.extend_from_slice(&(ba as u16).to_le_bytes());
    aus.extend_from_slice(&24u16.to_le_bytes());
    let mut a_list = b"LIST".to_vec();
    a_list.extend_from_slice(&((4 + aus.len()) as u32).to_le_bytes());
    a_list.extend_from_slice(b"strl"); a_list.extend_from_slice(&aus);

    let mut hdrl = b"LIST".to_vec();
    hdrl.extend_from_slice(&((4 + v_list.len() + a_list.len()) as u32).to_le_bytes());
    hdrl.extend_from_slice(b"hdrl"); hdrl.extend_from_slice(&v_list); hdrl.extend_from_slice(&a_list);
    let mut movi_list = b"LIST".to_vec();
    movi_list.extend_from_slice(&(movi.len() as u32).to_le_bytes());
    movi_list.extend_from_slice(&movi);
    let idx1 = b"idx1\x08\x00\x00\x00CLI_TEST";
    let riff_sz = 4 + hdrl.len() + movi_list.len() + idx1.len();
    let mut out = Vec::with_capacity(8 + riff_sz);
    out.extend_from_slice(b"RIFF"); out.extend_from_slice(&(riff_sz as u32).to_le_bytes());
    out.extend_from_slice(b"AVI "); out.extend_from_slice(&hdrl);
    out.extend_from_slice(&movi_list); out.extend_from_slice(idx1);
    out
}

#[test]
fn cli_multi_gop_avi_inspect_create_verify_extract() {
    let dir = temp_dir("avi");
    let avi = build_test_avi(64, 48, 35);
    let src = dir.join("clip.avi");
    let arch = dir.join("clip.tipiti");
    let out = dir.join("out");
    fs::write(&src, &avi).unwrap();
    fs::create_dir_all(&out).unwrap();

    let insp = Command::new(tipiti_bin()).args(["inspect", src.to_str().unwrap()]).output().unwrap();
    assert!(insp.status.success());
    let insp_s = String::from_utf8_lossy(&insp.stdout);
    assert!(insp_s.contains("64x48 I420") && insp_s.contains("6ch 24-bit PCM"), "inspect:\n{insp_s}");

    let st = Command::new(tipiti_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--no-dedup"])
        .status().unwrap();
    assert!(st.success(), "create failed");

    let lst = Command::new(tipiti_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(lst.status.success());
    let lst_s = String::from_utf8_lossy(&lst.stdout);
    assert!(lst_s.contains("auto/vid"), "expected auto/vid in:\n{lst_s}");

    let vst = Command::new(tipiti_bin()).args(["verify", arch.to_str().unwrap()]).status().unwrap();
    assert!(vst.success(), "verify failed");

    let est = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .status().unwrap();
    assert!(est.success(), "extract failed");
    assert_eq!(fs::read(out.join("clip.avi")).unwrap(), avi);

    let arch_sz = fs::metadata(&arch).unwrap().len() as usize;
    let zraw = tipiti_core::zstd_ffi::compress(&avi, 3).unwrap().len();
    assert!(arch_sz < zraw, "archive {arch_sz} >= zstd {zraw}");
    let _ = fs::remove_dir_all(&dir);
}
