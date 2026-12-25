// End-to-end tests for Sprint 2 broad video formats (AVI/Y4M/MOV/MKV) and opt-in lossy DCT.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tipiti_core::vfs::{VfsOptions, VirtualFs};

const BIN: &str = env!("CARGO_BIN_EXE_tipiti");

fn tmp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_v15_vid_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn run(args: &[&str]) -> std::process::Output {
    Command::new(BIN).args(args).output().expect("spawn tipiti")
}

fn synth_frame(len: usize, w: usize, fi: usize) -> Vec<u8> {
    (0..len).map(|i| (((i % w) * 3 + (i / w) * 2 + fi * 4) & 0xFF) as u8).collect()
}

fn build_avi(w: u32, h: u32, fcc: &[u8; 4], bc: u16, fsz: usize, n: usize) -> Vec<u8> {
    let mut movi = b"movi".to_vec();
    for fi in 0..n {
        movi.extend_from_slice(b"00dc");
        movi.extend_from_slice(&(fsz as u32).to_le_bytes());
        movi.extend_from_slice(&synth_frame(fsz, w as usize, fi));
    }
    let mut vs = b"strh\x38\x00\x00\x00vids".to_vec();
    vs.extend_from_slice(fcc);
    vs.resize(8 + 56, 0);
    vs.extend_from_slice(b"strf\x28\x00\x00\x00");
    vs.extend_from_slice(&40u32.to_le_bytes());
    vs.extend_from_slice(&w.to_le_bytes());
    vs.extend_from_slice(&h.to_le_bytes());
    vs.extend_from_slice(&1u16.to_le_bytes());
    vs.extend_from_slice(&bc.to_le_bytes());
    vs.extend_from_slice(fcc);
    vs.resize(vs.len() + 20, 0);
    let mut vl = b"LIST".to_vec();
    vl.extend_from_slice(&((4 + vs.len()) as u32).to_le_bytes());
    vl.extend_from_slice(b"strl");
    vl.extend_from_slice(&vs);
    let mut hdrl = b"LIST".to_vec();
    hdrl.extend_from_slice(&((4 + vl.len()) as u32).to_le_bytes());
    hdrl.extend_from_slice(b"hdrl");
    hdrl.extend_from_slice(&vl);
    let mut ml = b"LIST".to_vec();
    ml.extend_from_slice(&(movi.len() as u32).to_le_bytes());
    ml.extend_from_slice(&movi);
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&((4 + hdrl.len() + ml.len()) as u32).to_le_bytes());
    out.extend_from_slice(b"AVI ");
    out.extend_from_slice(&hdrl);
    out.extend_from_slice(&ml);
    out
}

fn build_y4m(w: usize, h: usize, ctag: &str, fsz: usize, n: usize) -> Vec<u8> {
    let mut out = format!("YUV4MPEG2 W{w} H{h} F25:1 Ip A0:0 C{ctag}\n").into_bytes();
    for fi in 0..n {
        out.extend_from_slice(b"FRAME\n");
        out.extend_from_slice(&synth_frame(fsz, w, fi));
    }
    out
}

fn atom(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut a = Vec::with_capacity(8 + body.len());
    a.extend_from_slice(&((8 + body.len()) as u32).to_be_bytes());
    a.extend_from_slice(tag);
    a.extend_from_slice(body);
    a
}

fn build_mov(w: u16, h: u16, fcc: &[u8; 4], fsz: usize, n: usize) -> Vec<u8> {
    let ftyp = atom(b"ftyp", b"qt  \x00\x00\x00\x00qt  ");
    let mut mdat_body = Vec::with_capacity(fsz * n);
    for fi in 0..n { mdat_body.extend_from_slice(&synth_frame(fsz, w as usize, fi)); }
    let mdat = atom(b"mdat", &mdat_body);
    let mdat_data_off = (ftyp.len() + 8) as u32;

    let mut entry = vec![0u8; 86];
    entry[0..4].copy_from_slice(&86u32.to_be_bytes());
    entry[4..8].copy_from_slice(fcc);
    entry[14..16].copy_from_slice(&1u16.to_be_bytes());
    entry[32..34].copy_from_slice(&w.to_be_bytes());
    entry[34..36].copy_from_slice(&h.to_be_bytes());
    entry[82..84].copy_from_slice(&24u16.to_be_bytes());

    let mut stsd_b = vec![0u8; 8];
    stsd_b[4..8].copy_from_slice(&1u32.to_be_bytes());
    stsd_b.extend_from_slice(&entry);
    let mut stsz_b = vec![0u8; 12];
    stsz_b[4..8].copy_from_slice(&(fsz as u32).to_be_bytes());
    stsz_b[8..12].copy_from_slice(&(n as u32).to_be_bytes());
    let mut stsc_b = vec![0u8; 20];
    stsc_b[4..8].copy_from_slice(&1u32.to_be_bytes());
    stsc_b[8..12].copy_from_slice(&1u32.to_be_bytes());
    stsc_b[12..16].copy_from_slice(&(n as u32).to_be_bytes());
    stsc_b[16..20].copy_from_slice(&1u32.to_be_bytes());
    let mut stco_b = vec![0u8; 12];
    stco_b[4..8].copy_from_slice(&1u32.to_be_bytes());
    stco_b[8..12].copy_from_slice(&mdat_data_off.to_be_bytes());

    let mut stbl_b = Vec::new();
    stbl_b.extend_from_slice(&atom(b"stsd", &stsd_b));
    stbl_b.extend_from_slice(&atom(b"stsz", &stsz_b));
    stbl_b.extend_from_slice(&atom(b"stsc", &stsc_b));
    stbl_b.extend_from_slice(&atom(b"stco", &stco_b));
    let moov = atom(b"moov", &atom(b"trak", &atom(b"mdia", &atom(b"minf", &atom(b"stbl", &stbl_b)))));
    let mut out = Vec::with_capacity(ftyp.len() + mdat.len() + moov.len());
    out.extend_from_slice(&ftyp);
    out.extend_from_slice(&mdat);
    out.extend_from_slice(&moov);
    out
}

fn ebml_vint_size(n: usize) -> Vec<u8> {
    if n < 0x7F { vec![0x80 | n as u8] }
    else if n < 0x3FFF { vec![0x40 | (n >> 8) as u8, n as u8] }
    else { vec![0x20 | (n >> 16) as u8, (n >> 8) as u8, n as u8] }
}

fn ebml_el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&ebml_vint_size(body.len()));
    out.extend_from_slice(body);
    out
}

fn build_mkv_i420(w: u8, h: u8, n: usize) -> Vec<u8> {
    let fsz = (w as usize) * (h as usize) * 3 / 2;
    let header = ebml_el(&[0x1A, 0x45, 0xDF, 0xA3], &ebml_el(&[0x42, 0x82], b"matroska"));
    let colour = ebml_el(&[0x55, 0xB0], &ebml_el(&[0x2E, 0xB5, 0x24], b"I420"));
    let mut vid = ebml_el(&[0xB0], &[w]);
    vid.extend_from_slice(&ebml_el(&[0xBA], &[h]));
    vid.extend_from_slice(&colour);
    let mut te = ebml_el(&[0xD7], &[1]);
    te.extend_from_slice(&ebml_el(&[0x83], &[1]));
    te.extend_from_slice(&ebml_el(&[0x86], b"V_UNCOMPRESSED"));
    te.extend_from_slice(&ebml_el(&[0xE0], &vid));
    let tracks = ebml_el(&[0x16, 0x54, 0xAE, 0x6B], &ebml_el(&[0xAE], &te));
    let mut cluster_b = ebml_el(&[0xE7], &[0]);
    for fi in 0..n {
        let mut sb = vec![0x81u8, 0x00, fi as u8, 0x80];
        sb.extend_from_slice(&synth_frame(fsz, w as usize, fi));
        cluster_b.extend_from_slice(&ebml_el(&[0xA3], &sb));
    }
    let mut seg_b = tracks;
    seg_b.extend_from_slice(&ebml_el(&[0x1F, 0x43, 0xB6, 0x75], &cluster_b));
    let mut out = header;
    out.extend_from_slice(&ebml_el(&[0x18, 0x53, 0x80, 0x67], &seg_b));
    out
}

#[test]
fn test_broad_video_lossless_lossy_and_vfs_mount() {
    let dir = tmp_dir("all");
    let cases: Vec<(&str, Vec<u8>, &[u8], &str)> = vec![
        ("i420.avi", build_avi(64, 48, b"I420", 12, 64 * 48 * 3 / 2, 5), b"RIFF", "streaming"),
        ("yuy2.avi", build_avi(64, 48, b"YUY2", 16, 64 * 48 * 2, 5), b"RIFF", "balanced"),
        ("c420.y4m", build_y4m(64, 48, "420", 64 * 48 * 3 / 2, 5), b"YUV4", "balanced"),
        ("c422p10.y4m", build_y4m(64, 48, "422p10", 64 * 48 * 4, 5), b"YUV4", "high"),
        ("v210.mov", build_mov(48, 32, b"v210", 128 * 32, 5), b"\x00\x00\x00\x14ftyp", "balanced"),
        ("u2vuy.mov", build_mov(64, 48, b"2vuy", 64 * 48 * 2, 5), b"\x00\x00\x00\x14ftyp", "balanced"),
        ("raw.mkv", build_mkv_i420(64, 48, 5), b"\x1A\x45\xDF\xA3", "streaming"),
    ];

    for (name, bytes, magic, preset) in cases {
        let src = dir.join(name);
        fs::write(&src, &bytes).unwrap();

        let ll_arch = dir.join(format!("{name}.ll.tipiti"));
        let ll_out = dir.join(format!("out_ll_{name}"));
        let c1 = run(&["create", ll_arch.to_str().unwrap(), src.to_str().unwrap()]);
        assert!(c1.status.success(), "{name} ll create: {}", String::from_utf8_lossy(&c1.stderr));
        let v1 = run(&["verify", ll_arch.to_str().unwrap()]);
        assert!(v1.status.success(), "{name} ll verify: {}", String::from_utf8_lossy(&v1.stderr));
        let e1 = run(&["extract", ll_arch.to_str().unwrap(), "-C", ll_out.to_str().unwrap()]);
        assert!(e1.status.success(), "{name} ll extract: {}", String::from_utf8_lossy(&e1.stderr));
        assert_eq!(fs::read(ll_out.join(name)).unwrap(), bytes, "{name} lossless mismatch");

        let ls_arch = dir.join(format!("{name}.ls.tipiti"));
        let ls_out = dir.join(format!("out_ls_{name}"));
        let c2 = run(&["create", ls_arch.to_str().unwrap(), src.to_str().unwrap(), "--lossy", preset]);
        assert!(c2.status.success(), "{name} ls create: {}", String::from_utf8_lossy(&c2.stderr));
        let list2 = String::from_utf8_lossy(&run(&["list", ls_arch.to_str().unwrap()]).stdout).into_owned();
        assert!(list2.contains("lossy/vid"), "{name} list missing lossy/vid: {list2}");
        let v2 = run(&["verify", ls_arch.to_str().unwrap()]);
        assert!(v2.status.success(), "{name} ls verify: {}", String::from_utf8_lossy(&v2.stderr));
        let e2 = run(&["extract", ls_arch.to_str().unwrap(), "-C", ls_out.to_str().unwrap()]);
        assert!(e2.status.success(), "{name} ls extract: {}", String::from_utf8_lossy(&e2.stderr));
        let ext = fs::read(ls_out.join(name)).unwrap();
        assert_eq!(ext.len(), bytes.len(), "{name} lossy size mismatch");
        assert!(ext.starts_with(magic), "{name} lossy magic broken");

        let vfs = VirtualFs::open_with_options(&ls_arch, VfsOptions {
            cache_bytes: 64 * 1024 * 1024, buffer_bytes: None, workers: 2, readahead: 0,
        }).unwrap();
        let id = vfs.lookup(1, name).unwrap();
        let (read_back, _) = vfs.read_slices(id, 0, ext.len() as u32).unwrap();
        assert_eq!(read_back.as_slice(), ext.as_slice(), "{name} VFS read mismatch");
    }

    let _ = fs::remove_dir_all(&dir);
}
