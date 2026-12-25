// End-to-end tests for Sprint 4A broad audio formats (WAV/RF64/AIFF/AIFC/CAF) and MDCT lossy.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tipiti_core::vfs::{VfsOptions, VirtualFs};

const BIN: &str = env!("CARGO_BIN_EXE_tipiti");
const NFRAMES: usize = 6144;

fn tmp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_v15_aud_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(BIN).args(args).output().expect("spawn tipiti")
}

fn synth_pcm(ch: usize, bits: u16, is_flt: bool, is_be: bool, wav_u8: bool) -> Vec<u8> {
    let mut out = Vec::new();
    for i in 0..NFRAMES {
        let t = i as f64 / 48000.0;
        for ci in 0..ch {
            let v = 0.5 * (2.0 * std::f64::consts::PI * (220.0 + ci as f64 * 55.0) * t).sin()
                + 0.15 * (2.0 * std::f64::consts::PI * 880.0 * t).sin();
            if is_flt {
                let b = v as f32;
                out.extend_from_slice(&if is_be { b.to_be_bytes() } else { b.to_le_bytes() });
            } else if bits == 8 {
                if wav_u8 { out.push((v * 100.0 + 128.0) as u8); }
                else { out.push((v * 100.0) as i8 as u8); }
            } else if bits == 16 {
                let s = (v * 20000.0) as i16;
                out.extend_from_slice(&if is_be { s.to_be_bytes() } else { s.to_le_bytes() });
            } else if bits == 24 {
                let s = (v * 4_000_000.0) as i32;
                if is_be { out.extend_from_slice(&s.to_be_bytes()[1..4]); }
                else { out.extend_from_slice(&s.to_le_bytes()[..3]); }
            } else {
                let s = (v * 1_000_000_000.0) as i32;
                out.extend_from_slice(&if is_be { s.to_be_bytes() } else { s.to_le_bytes() });
            }
        }
    }
    out
}

fn build_wav(rf64: bool, afmt: u16, ch: u16, bits: u16, pcm: &[u8]) -> Vec<u8> {
    let mut out = if rf64 { b"RF64\xff\xff\xff\xffWAVEds64\x1c\x00\x00\x00".to_vec() } else { b"RIFF".to_vec() };
    if rf64 {
        out.extend_from_slice(&(36 + pcm.len() as u64).to_le_bytes());
        out.extend_from_slice(&(pcm.len() as u64).to_le_bytes());
        out.extend_from_slice(&(NFRAMES as u64).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
    } else {
        out.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes());
        out.extend_from_slice(b"WAVE");
    }
    out.extend_from_slice(b"fmt \x10\x00\x00\x00");
    out.extend_from_slice(&afmt.to_le_bytes());
    out.extend_from_slice(&ch.to_le_bytes());
    out.extend_from_slice(&48000u32.to_le_bytes());
    let ba = ch * (bits / 8);
    out.extend_from_slice(&(48000u32 * u32::from(ba)).to_le_bytes());
    out.extend_from_slice(&ba.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(if rf64 { u32::MAX } else { pcm.len() as u32 }).to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

fn build_aiff(comp: Option<&[u8; 4]>, ch: u16, bits: u16, pcm: &[u8]) -> Vec<u8> {
    let is_aifc = comp.is_some();
    let comm_sz = if is_aifc { 24u32 } else { 18u32 };
    let ssnd_sz = 8 + pcm.len() as u32;
    let form_sz = 4 + 8 + comm_sz + 8 + ssnd_sz;
    let mut out = b"FORM".to_vec();
    out.extend_from_slice(&form_sz.to_be_bytes());
    out.extend_from_slice(if is_aifc { b"AIFC" } else { b"AIFF" });
    out.extend_from_slice(b"COMM"); out.extend_from_slice(&comm_sz.to_be_bytes());
    out.extend_from_slice(&ch.to_be_bytes()); out.extend_from_slice(&(NFRAMES as u32).to_be_bytes());
    out.extend_from_slice(&bits.to_be_bytes());
    out.extend_from_slice(&[0x40, 0x0E, 0xBB, 0x80, 0, 0, 0, 0, 0, 0]);
    if let Some(c) = comp { out.extend_from_slice(c); out.extend_from_slice(&[1, 0]); }
    out.extend_from_slice(b"SSND"); out.extend_from_slice(&ssnd_sz.to_be_bytes());
    out.extend_from_slice(&[0; 8]); out.extend_from_slice(pcm);
    out
}

fn build_caf(flags: u32, ch: u32, bits: u32, pcm: &[u8]) -> Vec<u8> {
    let mut out = b"caff\x00\x01\x00\x00desc".to_vec();
    out.extend_from_slice(&32i64.to_be_bytes());
    out.extend_from_slice(&48000.0f64.to_be_bytes()); out.extend_from_slice(b"lpcm");
    out.extend_from_slice(&flags.to_be_bytes()); out.extend_from_slice(&(ch * (bits / 8)).to_be_bytes());
    out.extend_from_slice(&1u32.to_be_bytes()); out.extend_from_slice(&ch.to_be_bytes()); out.extend_from_slice(&bits.to_be_bytes());
    out.extend_from_slice(b"data"); out.extend_from_slice(&((pcm.len() + 4) as i64).to_be_bytes());
    out.extend_from_slice(&0u32.to_be_bytes()); out.extend_from_slice(pcm);
    out
}

#[test]
fn test_broad_audio_formats_lossless_lossy_and_vfs() {
    let dir = tmp_dir("all");
    let cases = vec![
        ("pcm8.wav", build_wav(false, 1, 2, 8, &synth_pcm(2, 8, false, false, true)), b"RIFF".as_slice()),
        ("pcm16.wav", build_wav(false, 1, 2, 16, &synth_pcm(2, 16, false, false, false)), b"RIFF"),
        ("pcm24.wav", build_wav(false, 1, 2, 24, &synth_pcm(2, 24, false, false, false)), b"RIFF"),
        ("pcm32i.wav", build_wav(false, 1, 2, 32, &synth_pcm(2, 32, false, false, false)), b"RIFF"),
        ("pcm32f.wav", build_wav(false, 3, 2, 32, &synth_pcm(2, 32, true, false, false)), b"RIFF"),
        ("big.rf64", build_wav(true, 1, 2, 24, &synth_pcm(2, 24, false, false, false)), b"RF64"),
        ("studio24.aiff", build_aiff(None, 2, 24, &synth_pcm(2, 24, false, true, false)), b"FORM"),
        ("sowt16.aifc", build_aiff(Some(b"sowt"), 2, 16, &synth_pcm(2, 16, false, false, false)), b"FORM"),
        ("float32.aifc", build_aiff(Some(b"fl32"), 2, 32, &synth_pcm(2, 32, true, true, false)), b"FORM"),
        ("master24.caf", build_caf(2, 2, 24, &synth_pcm(2, 24, false, false, false)), b"caff"),
        ("surround51.caf", build_caf(2, 6, 24, &synth_pcm(6, 24, false, false, false)), b"caff"),
    ];

    for (name, bytes, magic) in cases {
        let src = dir.join(name); fs::write(&src, &bytes).unwrap();
        let ll_a = dir.join(format!("{name}.ll.tipiti"));
        let ll_o = dir.join(format!("oll_{name}"));
        assert!(run(&["create", ll_a.to_str().unwrap(), src.to_str().unwrap()]).status.success(), "{name} ll create");
        assert!(run(&["verify", ll_a.to_str().unwrap()]).status.success(), "{name} ll verify");
        assert!(run(&["extract", ll_a.to_str().unwrap(), "-C", ll_o.to_str().unwrap()]).status.success(), "{name} ll extract");
        assert_eq!(fs::read(ll_o.join(name)).unwrap(), bytes, "{name} lossless mismatch");

        let ls_a = dir.join(format!("{name}.ls.tipiti"));
        let ls_o = dir.join(format!("ols_{name}"));
        let c2 = run(&["create", ls_a.to_str().unwrap(), src.to_str().unwrap(), "--lossy", "balanced"]);
        assert!(c2.status.success(), "{name} ls create: {}", String::from_utf8_lossy(&c2.stderr));
        let l2 = String::from_utf8_lossy(&run(&["list", ls_a.to_str().unwrap()]).stdout).into_owned();
        assert!(l2.contains("lossy/aud"), "{name} missing lossy/aud: {l2}");
        assert!(run(&["verify", ls_a.to_str().unwrap()]).status.success(), "{name} ls verify");
        assert!(run(&["extract", ls_a.to_str().unwrap(), "-C", ls_o.to_str().unwrap()]).status.success(), "{name} ls extract");
        let ext = fs::read(ls_o.join(name)).unwrap();
        assert_eq!(ext.len(), bytes.len(), "{name} lossy len mismatch");
        assert!(ext.starts_with(magic), "{name} magic broken");

        let vfs = VirtualFs::open_with_options(&ls_a, VfsOptions { cache_bytes: 32 * 1024 * 1024, buffer_bytes: None, workers: 2, readahead: 0 }).unwrap();
        let id = vfs.lookup(1, name).unwrap();
        assert_eq!(vfs.read_slices(id, 0, ext.len() as u32).unwrap().0.as_slice(), ext.as_slice(), "{name} VFS mismatch");
    }

    // Protection checks: FLAC, MP3, A-law WAV, and --lossy-scope video must stay lossless
    for (nm, data) in [
        ("x.flac", [b"fLaC".as_slice(), &vec![0x5Au8; 1024]].concat()),
        ("x.mp3", [b"ID3\x03".as_slice(), &vec![0xA5u8; 1024]].concat()),
        ("alaw.wav", build_wav(false, 6, 1, 8, &vec![0x33u8; 2048])),
    ] {
        let p = dir.join(nm); fs::write(&p, &data).unwrap();
        let a = dir.join(format!("{nm}.tipiti"));
        assert!(run(&["create", a.to_str().unwrap(), p.to_str().unwrap(), "--lossy", "streaming"]).status.success());
        assert!(!String::from_utf8_lossy(&run(&["list", a.to_str().unwrap()]).stdout).contains("lossy/"), "{nm} must stay lossless");
    }
    let sc_a = dir.join("scope.tipiti");
    assert!(run(&["create", sc_a.to_str().unwrap(), dir.join("pcm24.wav").to_str().unwrap(), "--lossy", "streaming", "--lossy-scope", "video"]).status.success());
    assert!(!String::from_utf8_lossy(&run(&["list", sc_a.to_str().unwrap()]).stdout).contains("lossy/"));

    let _ = fs::remove_dir_all(&dir);
}
