// End-to-end tests for tipiti v1.3.0 auto/bin (ARM64 BCJ slices + 4-stream byte homology).
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tipiti_core::bin_homology;

fn tipiti_bin() -> &'static str {
    env!("CARGO_BIN_EXE_tipiti")
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti-v13-{label}-{nanos}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn synth_arm64_macho(nwords: usize) -> Vec<u8> {
    let mut out = vec![0u8; 32];
    out[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
    out[4..8].copy_from_slice(&0x0100_000Cu32.to_le_bytes());
    // Repeated function-like blocks with PC-relative BL/ADRP offsets and register SNPs.
    for i in 8..nwords {
        let f = i / 64;
        let off = i % 64;
        let w: u32 = match off {
            0 => 0xA9BF_7BFD,
            1 => 0x9100_03FD,
            4 => 0x9000_0000 | (((0x200u32.wrapping_sub((i >> 10) as u32)) & 3) << 29) | ((((0x200u32.wrapping_sub((i >> 10) as u32)) >> 2) & 0x7_FFFF) << 5),
            12 => 0x9400_0000 | ((0x1000u32.wrapping_sub(i as u32)) & 0x03FF_FFFF),
            20 => 0x9400_0000 | ((0x1800u32.wrapping_sub(i as u32)) & 0x03FF_FFFF),
            28 => 0x5280_0000 | ((f as u32 & 0x1F) << 5),
            36 => 0x1400_0000 | ((0x0400u32.wrapping_sub(i as u32)) & 0x03FF_FFFF),
            62 => 0xA8C1_7BFD,
            63 => 0xD65F_03C0,
            _ => 0xAA00_03E0 | (((off as u32) & 0x1F) << 16) | ((off as u32 + 1) & 0x1F),
        };
        out.extend_from_slice(&w.to_le_bytes());
    }
    out
}

fn synth_fat_macho(arm_body: &[u8]) -> Vec<u8> {
    let mut x86 = vec![0u8; 4096];
    x86[0..4].copy_from_slice(&0xFEED_FACFu32.to_le_bytes());
    x86[4..8].copy_from_slice(&0x0100_0007u32.to_le_bytes());
    for (i, b) in x86[8..].iter_mut().enumerate() {
        *b = ((i * 37) ^ (i >> 3)) as u8;
    }
    let off0 = 4096u32;
    let off1 = off0 + x86.len() as u32;
    let mut fat = vec![0u8; off1 as usize + arm_body.len()];
    fat[0..4].copy_from_slice(&0xCAFE_BABEu32.to_be_bytes());
    fat[4..8].copy_from_slice(&2u32.to_be_bytes());
    fat[8..12].copy_from_slice(&0x0100_0007u32.to_be_bytes());
    fat[16..20].copy_from_slice(&off0.to_be_bytes());
    fat[20..24].copy_from_slice(&(x86.len() as u32).to_be_bytes());
    fat[28..32].copy_from_slice(&0x0100_000Cu32.to_be_bytes());
    fat[36..40].copy_from_slice(&off1.to_be_bytes());
    fat[40..44].copy_from_slice(&(arm_body.len() as u32).to_be_bytes());
    fat[off0 as usize..off1 as usize].copy_from_slice(&x86);
    fat[off1 as usize..].copy_from_slice(arm_body);
    fat
}

#[test]
fn test_v13_arm64_and_fat_macho_round_trip_and_inspect() {
    let root = temp_dir("macho");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    let arm = synth_arm64_macho(4096);
    let fat = synth_fat_macho(&arm);
    let arm_path = src.join("app_arm64");
    let fat_path = src.join("app_fat");
    fs::write(&arm_path, &arm).unwrap();
    fs::write(&fat_path, &fat).unwrap();

    let insp = Command::new(tipiti_bin()).args(["inspect", arm_path.to_str().unwrap()]).output().unwrap();
    assert!(insp.status.success());
    let insp_txt = String::from_utf8_lossy(&insp.stdout);
    assert!(insp_txt.contains("Mach-O 64-bit arm64"));
    assert!(insp_txt.contains("BIN_HOMOLOGY"));

    let arch = root.join("bins.tipiti");
    let cr = Command::new(tipiti_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--no-dedup"])
        .output()
        .unwrap();
    assert!(cr.status.success(), "{}", String::from_utf8_lossy(&cr.stderr));

    let ls = Command::new(tipiti_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(ls.status.success());
    let ls_txt = String::from_utf8_lossy(&ls.stdout);
    assert!(ls_txt.contains("auto/bin"), "expected auto/bin route, got:\n{ls_txt}");

    let ver = Command::new(tipiti_bin()).args(["verify", arch.to_str().unwrap()]).output().unwrap();
    assert!(ver.status.success(), "{}", String::from_utf8_lossy(&ver.stderr));

    let ex = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ex.status.success(), "{}", String::from_utf8_lossy(&ex.stderr));
    assert_eq!(fs::read(out.join("app_arm64")).unwrap(), arm);
    assert_eq!(fs::read(out.join("app_fat")).unwrap(), fat);

    assert!(bin_homology::decode_bin_block(&[0, 1, 2], 128).is_err());
    let _ = fs::remove_dir_all(&root);
}
