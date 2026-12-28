// End-to-end integration tests for tipiti v0.5.0 streaming, tensor auto-codec, dedup, and guards.
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tipiti_bin() -> &'static str {
    env!("CARGO_BIN_EXE_tipiti")
}

fn temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti-test-{label}-{nanos}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn make_incompressible_block(len: usize, seed: u64) -> Vec<u8> {
    let mut rng = seed;
    let mut out = vec![0u8; len];
    for b in &mut out {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        *b = rng as u8;
    }
    out
}

#[test]
fn test_version_help_and_usage_errors() {
    let v = Command::new(tipiti_bin()).arg("--version").output().unwrap();
    assert!(v.status.success());
    assert!(String::from_utf8_lossy(&v.stdout).contains(concat!("tipiti ", env!("CARGO_PKG_VERSION"))));

    let h = Command::new(tipiti_bin()).arg("--help").output().unwrap();
    assert!(h.status.success());
    let h_out = String::from_utf8_lossy(&h.stdout);
    assert!(h_out.contains("Usage: tipiti"));
    assert!(h_out.contains("--disk-swap"));
    assert!(h_out.contains("--max-output"));

    let empty = Command::new(tipiti_bin()).output().unwrap();
    assert_eq!(empty.status.code(), Some(2));

    let bad = Command::new(tipiti_bin()).arg("bogus").output().unwrap();
    assert_eq!(bad.status.code(), Some(1));
}

#[test]
fn test_create_list_extract_verify_and_columnar_ndjson() {
    let root = temp_dir("e2e");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    let prose = "TARL evoluindo o POSIX tar com indice central e ontologia.\n".repeat(400);
    fs::write(src.join("notes.txt"), &prose).unwrap();

    let mut ndjson = String::new();
    let mut ts = 1_766_580_000_000_000_000i64;
    for i in 0..500 {
        ts += 10_000_000 + (i % 9) * 1000;
        let svc = ["tarl-api", "tarl-pack", "tarl-verify"][(i % 3) as usize];
        ndjson.push_str(&format!(
            "{{\"ts_ns\":{},\"service\":\"{}\",\"status\":200,\"lat\":{},\"trace\":\"tr-{:04x}\"}}\n",
            ts, svc, 400 + (i * 19) % 1000, i
        ));
    }
    fs::write(src.join("telemetry.ndjson"), &ndjson).unwrap();

    let mut mp4 = vec![0u8; 4096];
    mp4[4..8].copy_from_slice(b"ftyp");
    for (i, b) in mp4[12..].iter_mut().enumerate() {
        *b = ((i * 73) ^ (i >> 3)) as u8;
    }
    fs::write(src.join("clip.mp4"), &mp4).unwrap();

    let arch = root.join("bundle.tipiti");
    let cr = Command::new(tipiti_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success(), "create failed: {}", String::from_utf8_lossy(&cr.stderr));

    let ls = Command::new(tipiti_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(ls.status.success());
    let ls_out = String::from_utf8_lossy(&ls.stdout);
    assert!(ls_out.contains("zstd/col"), "expected NDJSON columnar transform in:\n{ls_out}");
    assert!(ls_out.contains("store/raw"), "expected MP4 store bypass in:\n{ls_out}");

    let vf = Command::new(tipiti_bin()).args(["verify", arch.to_str().unwrap()]).output().unwrap();
    assert!(vf.status.success(), "verify failed: {}", String::from_utf8_lossy(&vf.stderr));

    let ex = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap(), "telemetry.ndjson"])
        .output()
        .unwrap();
    assert!(ex.status.success(), "extract failed: {}", String::from_utf8_lossy(&ex.stderr));
    assert_eq!(fs::read_to_string(out.join("telemetry.ndjson")).unwrap(), ndjson);
    assert!(!out.join("notes.txt").exists(), "single-entry extract should skip other entries");

    let mut raw_arch = fs::read(&arch).unwrap();
    raw_arch[84] ^= 0x01;
    let corrupt = root.join("corrupt.tipiti");
    fs::write(&corrupt, &raw_arch).unwrap();
    let vfc = Command::new(tipiti_bin()).args(["verify", corrupt.to_str().unwrap()]).output().unwrap();
    assert!(!vfc.status.success(), "verify must reject corrupted block");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_paged_streaming_and_cross_file_dedup() {
    let root = temp_dir("dedup");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    // 2.5 MiB incompressible payload copied 3 times (7.5 MiB total raw).
    let payload = make_incompressible_block(2_560 * 1024, 0xCAFE_BABE_1234_5678);
    for name in ["a.bin", "b.bin", "c.bin"] {
        fs::write(src.join(name), &payload).unwrap();
    }

    let arch_dedup = root.join("dedup.tipiti");
    let cr = Command::new(tipiti_bin())
        .args(["create", arch_dedup.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M", "--memory-limit", "16M"])
        .output()
        .unwrap();
    assert!(cr.status.success(), "create dedup failed: {}", String::from_utf8_lossy(&cr.stderr));
    let sz_dedup = fs::metadata(&arch_dedup).unwrap().len();
    assert!(sz_dedup < (payload.len() as u64) + 64 * 1024, "expected dedup archive near 1 copy, got {sz_dedup}");

    let arch_nodedup = root.join("nodedup.tipiti");
    let cr2 = Command::new(tipiti_bin())
        .args(["create", arch_nodedup.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M", "--no-dedup"])
        .output()
        .unwrap();
    assert!(cr2.status.success());
    let sz_nodedup = fs::metadata(&arch_nodedup).unwrap().len();
    assert!(sz_dedup * 2 < sz_nodedup, "dedup ({sz_dedup}) must be < 50% of no-dedup ({sz_nodedup})");

    let vf = Command::new(tipiti_bin())
        .args(["verify", arch_dedup.to_str().unwrap(), "--page-size", "1M"])
        .output()
        .unwrap();
    assert!(vf.status.success(), "verify failed: {}", String::from_utf8_lossy(&vf.stderr));

    let ex = Command::new(tipiti_bin())
        .args(["extract", arch_dedup.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ex.status.success(), "extract failed: {}", String::from_utf8_lossy(&ex.stderr));
    for name in ["a.bin", "b.bin", "c.bin"] {
        assert_eq!(fs::read(out.join(name)).unwrap(), payload, "mismatch on {name}");
    }

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_disk_swap_cross_page_dedup_and_cleanup() {
    let root = temp_dir("swap");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    let payload = make_incompressible_block(2_048 * 1024, 0xDEAD_BEEF_9988_7766);
    fs::write(src.join("x.bin"), &payload).unwrap();
    fs::write(src.join("y.bin"), &payload).unwrap();

    let arch = root.join("swap.tipiti");
    let cr = Command::new(tipiti_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M", "--memory-limit", "16M", "--disk-swap"])
        .output()
        .unwrap();
    assert!(cr.status.success(), "create disk-swap failed: {}", String::from_utf8_lossy(&cr.stderr));
    let stdout = String::from_utf8_lossy(&cr.stdout);
    assert!(stdout.contains("swap=true"), "expected swap=true in: {stdout}");
    assert!(fs::metadata(&arch).unwrap().len() < (payload.len() as u64) + 64 * 1024);

    // Confirm zero leftover .tipiti-swap-*.tmp files.
    let leftovers: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tipiti-swap-"))
        .collect();
    assert!(leftovers.is_empty(), "leftover swap files found: {leftovers:?}");

    let ex = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ex.status.success());
    assert_eq!(fs::read(out.join("x.bin")).unwrap(), payload);
    assert_eq!(fs::read(out.join("y.bin")).unwrap(), payload);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_max_output_zip_bomb_guard() {
    let root = temp_dir("bomb");
    let src = root.join("zeros.bin");
    let out = root.join("out");
    fs::write(&src, vec![0u8; 200 * 1024]).unwrap();

    let arch = root.join("bomb.tipiti");
    let cr = Command::new(tipiti_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success());

    let ex = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap(), "--max-output", "64K"])
        .output()
        .unwrap();
    assert!(!ex.status.success(), "extract must fail when exceeding max-output");
    assert!(String::from_utf8_lossy(&ex.stderr).contains("max-output"));
    assert!(!out.join("zeros.bin").exists(), "partial output file must be removed");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_disk_headroom_guard() {
    let root = temp_dir("headroom");
    let src = root.join("tiny.txt");
    fs::write(&src, b"hello headroom guard\n").unwrap();
    let arch = root.join("blocked.tipiti");

    let cr = Command::new(tipiti_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--disk-headroom", "999T"])
        .output()
        .unwrap();
    assert!(!cr.status.success(), "create must fail when free disk < headroom");
    let err = String::from_utf8_lossy(&cr.stderr);
    assert!(err.contains("disk headroom") || err.contains("free disk space"), "unexpected stderr: {err}");
    assert!(!arch.exists(), "partial archive must not remain after headroom failure");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_streaming_ndjson_columnar_across_pages() {
    let root = temp_dir("ndjson_mp");
    let src = root.join("big.ndjson");
    let out = root.join("out");

    let mut ndjson = String::with_capacity(1_800_000);
    let mut ts = 1_766_580_000_000_000_000i64;
    for i in 0..22_000usize {
        ts += 10_000_000 + (i as i64 % 11) * 1000;
        let svc = ["tarl-api", "tarl-pack", "tarl-verify", "tarl-sync"][i % 4];
        ndjson.push_str(&format!(
            "{{\"ts_ns\":{},\"service\":\"{}\",\"status\":200,\"lat\":{},\"trace\":\"tr-{:06x}\"}}\n",
            ts, svc, 400 + (i * 19) % 1000, i
        ));
    }
    assert!(ndjson.len() > 1_500_000);
    fs::write(&src, &ndjson).unwrap();

    let arch = root.join("big.tipiti");
    let cr = Command::new(tipiti_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--page-size", "1M"])
        .output()
        .unwrap();
    assert!(cr.status.success(), "create failed: {}", String::from_utf8_lossy(&cr.stderr));

    let ls = Command::new(tipiti_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(String::from_utf8_lossy(&ls.stdout).contains("zstd/col"), "multi-page NDJSON must retain zstd/col");

    let ex = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(ex.status.success());
    assert_eq!(fs::read_to_string(out.join("big.ndjson")).unwrap(), ndjson);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_ustar_auto_detection() {
    let root = temp_dir("ustar");
    let mut tar_data = vec![0u8; 1024];
    tar_data[0..9].copy_from_slice(b"hello.txt");
    tar_data[124..135].copy_from_slice(b"00000000000");
    tar_data[257..263].copy_from_slice(b"ustar\0");
    let tar_path = root.join("legacy.tar");
    fs::write(&tar_path, &tar_data).unwrap();

    let ls = Command::new(tipiti_bin()).args(["list", tar_path.to_str().unwrap()]).output().unwrap();
    assert!(ls.status.success());
    let out = String::from_utf8_lossy(&ls.stdout);
    assert!(out.contains("detected POSIX ustar"));
    assert!(out.contains("hello.txt"));

    let _ = fs::remove_dir_all(&root);
}

fn push_gguf_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u64).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

#[test]
fn test_universal_tensor_inspect_create_verify_extract() {
    let root = temp_dir("tensors");
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).unwrap();

    let mut rng = 0x517C_C1B7_2722_0A95u64;
    let mut next_u64 = || { rng ^= rng << 13; rng ^= rng >> 7; rng ^= rng << 17; rng };

    // Synthetic BF16 payload (narrow exponents, random mantissa).
    let mut bf16 = Vec::with_capacity(8192);
    for _ in 0..4096 {
        let s = next_u64();
        let w = (((s & 1) as u16) << 15) | ((125 + ((s >> 1) % 3) as u16) << 7) | ((s >> 8) as u16 & 0x7F);
        bf16.extend_from_slice(&w.to_le_bytes());
    }
    let mut q8 = Vec::with_capacity(34 * 128);
    for i in 0..128 {
        q8.push((next_u64() & 0xFF) as u8);
        q8.push(0x3C);
        for j in 0..32 { q8.push(((i + j) % 19) as u8); }
    }
    let mut mx = Vec::with_capacity(17 * 128);
    for i in 0..128 {
        mx.push(120 + (i % 2) as u8);
        for _ in 0..16 { mx.push((next_u64() & 0x77) as u8); }
    }
    let mut f32b = Vec::with_capacity(4096);
    for _ in 0..1024 { f32b.extend_from_slice(&(1.0f32 + ((next_u64() % 100) as f32) * 0.01).to_le_bytes()); }
    let unk = vec![0xABu8; 256];

    // 1. GGUF v3 with BF16, Q8_0, MXFP4, F32, and unknown dtype 99.
    let mut gguf = Vec::new();
    gguf.extend_from_slice(b"GGUF");
    gguf.extend_from_slice(&3u32.to_le_bytes());
    gguf.extend_from_slice(&5u64.to_le_bytes());
    gguf.extend_from_slice(&1u64.to_le_bytes());
    push_gguf_str(&mut gguf, "general.architecture");
    gguf.extend_from_slice(&8u32.to_le_bytes());
    push_gguf_str(&mut gguf, "generic-test");
    let specs: [(&str, u64, u32, usize); 5] = [
        ("w_bf16", 4096, 30, bf16.len()),
        ("w_q8", 4096, 8, q8.len()),
        ("w_mx", 4096, 39, mx.len()),
        ("w_f32", 1024, 0, f32b.len()),
        ("w_unk", 256, 99, unk.len()),
    ];
    let mut rel = 0u64;
    for (name, elems, gt, blen) in specs {
        push_gguf_str(&mut gguf, name);
        gguf.extend_from_slice(&1u32.to_le_bytes());
        gguf.extend_from_slice(&elems.to_le_bytes());
        gguf.extend_from_slice(&gt.to_le_bytes());
        gguf.extend_from_slice(&rel.to_le_bytes());
        rel += blen as u64;
    }
    while gguf.len() % 32 != 0 { gguf.push(0); }
    for part in [&bf16, &q8, &mx, &f32b, &unk] { gguf.extend_from_slice(part); }
    let gguf_path = src.join("model.gguf");
    fs::write(&gguf_path, &gguf).unwrap();

    // 2. Extensionless Safetensors blob (BF16 + noisy U32 + low-entropy U8 scales).
    let u32_noise: Vec<u8> = (0..8192).map(|_| next_u64() as u8).collect();
    let u8_scales: Vec<u8> = (0..4096).map(|i| (i % 7) as u8).collect();
    let st_hdr = format!(
        r#"{{"__metadata__":{{"quant_type":"nvfp4"}},"a":{{"dtype":"BF16","shape":[4096],"data_offsets":[0,{}]}},"b":{{"dtype":"U32","shape":[2048],"data_offsets":[{},{}]}},"c":{{"dtype":"U8","shape":[4096],"data_offsets":[{},{}]}}}}"#,
        bf16.len(), bf16.len(), bf16.len() + u32_noise.len(), bf16.len() + u32_noise.len(), bf16.len() + u32_noise.len() + u8_scales.len()
    );
    let mut st = Vec::new();
    st.extend_from_slice(&(st_hdr.len() as u64).to_le_bytes());
    st.extend_from_slice(st_hdr.as_bytes());
    st.extend_from_slice(&bf16);
    st.extend_from_slice(&u32_noise);
    st.extend_from_slice(&u8_scales);
    let st_path = src.join("sha256-safetensorsblob");
    fs::write(&st_path, &st).unwrap();

    // 3. NumPy .npy F32 file.
    let nh = b"{'descr': '<f4', 'fortran_order': False, 'shape': (1024,), }     \n";
    let mut npy = vec![0x93, b'N', b'U', b'M', b'P', b'Y', 1, 0];
    npy.extend_from_slice(&(nh.len() as u16).to_le_bytes());
    npy.extend_from_slice(nh);
    npy.extend_from_slice(&f32b);
    let npy_path = src.join("weights.npy");
    fs::write(&npy_path, &npy).unwrap();

    let ig = Command::new(tipiti_bin()).args(["inspect", gguf_path.to_str().unwrap()]).output().unwrap();
    assert!(ig.status.success());
    let ig_out = String::from_utf8_lossy(&ig.stdout);
    assert!(ig_out.contains("GGUF v3") && ig_out.contains("MXFP4") && ig_out.contains("Q8_0") && ig_out.contains("UNKNOWN"));

    let ist = Command::new(tipiti_bin()).args(["inspect", st_path.to_str().unwrap()]).output().unwrap();
    assert!(ist.status.success());
    let ist_out = String::from_utf8_lossy(&ist.stdout);
    assert!(ist_out.contains("Safetensors") && ist_out.contains("BF16") && ist_out.contains("U32"));

    let arch = root.join("models.tipiti");
    let cr = Command::new(tipiti_bin()).args(["create", arch.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success(), "create failed: {}", String::from_utf8_lossy(&cr.stderr));

    let ls = Command::new(tipiti_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    let ls_out = String::from_utf8_lossy(&ls.stdout);
    assert!(ls_out.contains("auto/tns"), "expected auto/tns in:\n{ls_out}");

    let vf = Command::new(tipiti_bin()).args(["verify", arch.to_str().unwrap()]).output().unwrap();
    assert!(vf.status.success(), "verify failed: {}", String::from_utf8_lossy(&vf.stderr));

    let ex = Command::new(tipiti_bin()).args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()]).output().unwrap();
    assert!(ex.status.success(), "extract failed: {}", String::from_utf8_lossy(&ex.stderr));
    assert_eq!(fs::read(out.join("model.gguf")).unwrap(), gguf);
    assert_eq!(fs::read(out.join("sha256-safetensorsblob")).unwrap(), st);
    assert_eq!(fs::read(out.join("weights.npy")).unwrap(), npy);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_cloud_logs_and_raw16_auto_routing_and_corruption() {
    let root = temp_dir("v05_domains");
    let out = root.join("out");

    // 1. Plain-text cloud logs (auto-detected as auto/log).
    let mut logs = String::new();
    for i in 0..400u32 {
        logs.push_str(&format!(
            "2026-12-24T10:00:{:02}.{:03}Z [ip-10-0-2-91] GET /api/v1/items/{} from 192.168.1.{} status=200 ms={}\n",
            i % 60, (i * 17) % 1000, i, (i % 250) + 1, 10 + (i % 30)
        ));
    }
    let log_path = root.join("server.log");
    fs::write(&log_path, &logs).unwrap();
    let log_arch = root.join("logs.tipiti");
    let cr = Command::new(tipiti_bin()).args(["create", log_arch.to_str().unwrap(), log_path.to_str().unwrap()]).output().unwrap();
    assert!(cr.status.success(), "log create failed: {}", String::from_utf8_lossy(&cr.stderr));
    let ls = Command::new(tipiti_bin()).args(["list", log_arch.to_str().unwrap()]).output().unwrap();
    assert!(String::from_utf8_lossy(&ls.stdout).contains("auto/log"), "expected auto/log in: {}", String::from_utf8_lossy(&ls.stdout));
    assert!(fs::metadata(&log_arch).unwrap().len() * 5 < logs.len() as u64, "expected >5x log compression");
    let ex = Command::new(tipiti_bin()).args(["extract", log_arch.to_str().unwrap(), "-C", out.to_str().unwrap()]).output().unwrap();
    assert!(ex.status.success());
    assert_eq!(fs::read_to_string(out.join("server.log")).unwrap(), logs);

    // Corruption check on auto/log archive.
    let mut raw_log_arch = fs::read(&log_arch).unwrap();
    raw_log_arch[90] ^= 0x01;
    let bad_log = root.join("bad_log.tipiti");
    fs::write(&bad_log, &raw_log_arch).unwrap();
    assert!(!Command::new(tipiti_bin()).args(["verify", bad_log.to_str().unwrap()]).output().unwrap().status.success());

    // 2. Auto-detected 16-bit P6 PPM (auto/r16).
    let (w, h) = (64usize, 64usize);
    let mut ppm = format!("P6\n{w} {h}\n65535\n").into_bytes();
    for y in 0..h {
        for x in 0..w {
            let r = (10000 + x * 400 + y * 50) as u16;
            let g = r.saturating_add(120);
            let b = r.saturating_sub(80);
            ppm.extend_from_slice(&r.to_be_bytes());
            ppm.extend_from_slice(&g.to_be_bytes());
            ppm.extend_from_slice(&b.to_be_bytes());
        }
    }
    let ppm_path = root.join("frame.ppm");
    fs::write(&ppm_path, &ppm).unwrap();
    let ppm_arch = root.join("ppm.tipiti");
    let crp = Command::new(tipiti_bin()).args(["create", ppm_arch.to_str().unwrap(), ppm_path.to_str().unwrap()]).output().unwrap();
    assert!(crp.status.success(), "ppm create failed: {}", String::from_utf8_lossy(&crp.stderr));
    let lsp = Command::new(tipiti_bin()).args(["list", ppm_arch.to_str().unwrap()]).output().unwrap();
    assert!(String::from_utf8_lossy(&lsp.stdout).contains("auto/r16"), "expected auto/r16 in: {}", String::from_utf8_lossy(&lsp.stdout));
    let exp = Command::new(tipiti_bin()).args(["extract", ppm_arch.to_str().unwrap(), "-C", out.to_str().unwrap()]).output().unwrap();
    assert!(exp.status.success());
    assert_eq!(fs::read(out.join("frame.ppm")).unwrap(), ppm);

    // 3. Explicit --raw-geom Bayer 16-bit (auto/r16) + corruption detection.
    let mut bayer = Vec::with_capacity(w * h * 2);
    for y in 0..h {
        for x in 0..w {
            let v = (4000 + x * 120 + y * 80) as u16;
            bayer.extend_from_slice(&v.to_le_bytes());
        }
    }
    let bay_path = root.join("sensor.raw");
    fs::write(&bay_path, &bayer).unwrap();
    let bay_arch = root.join("bay.tipiti");
    let crb = Command::new(tipiti_bin())
        .args(["create", bay_arch.to_str().unwrap(), bay_path.to_str().unwrap(), "--raw-geom", "64x64:bayer16"])
        .output()
        .unwrap();
    assert!(crb.status.success(), "bayer create failed: {}", String::from_utf8_lossy(&crb.stderr));
    let lsb = Command::new(tipiti_bin()).args(["list", bay_arch.to_str().unwrap()]).output().unwrap();
    assert!(String::from_utf8_lossy(&lsb.stdout).contains("auto/r16"));
    let exb = Command::new(tipiti_bin()).args(["extract", bay_arch.to_str().unwrap(), "-C", out.to_str().unwrap()]).output().unwrap();
    assert!(exb.status.success());
    assert_eq!(fs::read(out.join("sensor.raw")).unwrap(), bayer);

    let mut raw_bay_arch = fs::read(&bay_arch).unwrap();
    raw_bay_arch[90] ^= 0x01;
    let bad_bay = root.join("bad_bay.tipiti");
    fs::write(&bad_bay, &raw_bay_arch).unwrap();
    assert!(!Command::new(tipiti_bin()).args(["verify", bad_bay.to_str().unwrap()]).output().unwrap().status.success());

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_legacy_tarl_v1_read_compatibility() {
    let root = temp_dir("legacy_tarl");
    let src = root.join("hello.txt");
    let payload = b"Legacy TARL v1 archive readable by Tipiti v0.5.0.\n";
    fs::write(&src, payload).unwrap();
    let modern = root.join("modern.tipiti");
    assert!(Command::new(tipiti_bin()).args(["create", modern.to_str().unwrap(), src.to_str().unwrap()]).output().unwrap().status.success());
    let mut bytes = fs::read(&modern).unwrap();
    bytes[0..6].copy_from_slice(b"TARL\x00\x01");
    let hcrc = tipiti_core::crc32c(&bytes[0..20]);
    bytes[20..24].copy_from_slice(&hcrc.to_le_bytes());
    let n = bytes.len();
    bytes[n - 4..n].copy_from_slice(b"LRAT");
    let legacy = root.join("legacy.tarl");
    fs::write(&legacy, &bytes).unwrap();
    assert!(Command::new(tipiti_bin()).args(["list", legacy.to_str().unwrap()]).output().unwrap().status.success());
    assert!(Command::new(tipiti_bin()).args(["verify", legacy.to_str().unwrap()]).output().unwrap().status.success());
    let out = root.join("out");
    assert!(Command::new(tipiti_bin()).args(["extract", legacy.to_str().unwrap(), "-C", out.to_str().unwrap()]).output().unwrap().status.success());
    assert_eq!(fs::read(out.join("hello.txt")).unwrap(), payload);
    let _ = fs::remove_dir_all(&root);
}
