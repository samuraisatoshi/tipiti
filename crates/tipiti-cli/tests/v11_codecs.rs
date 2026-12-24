// End-to-end CLI tests for v1.1 deterministic codecs (text_template_v2 and struct_codec).
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

fn tipiti_bin() -> &'static str {
    env!("CARGO_BIN_EXE_tipiti")
}

fn temp_dir(tag: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let d = std::env::temp_dir().join(format!("tipiti_v11_{tag}_{ns}"));
    fs::create_dir_all(&d).unwrap();
    d
}

fn round_trip_cli(dir: &Path, name: &str, data: &[u8], expect_label: &str) {
    let src = dir.join(name);
    let arch = dir.join(format!("{name}.tipiti"));
    let out = dir.join("out");
    fs::write(&src, data).unwrap();
    fs::create_dir_all(&out).unwrap();

    let st = Command::new(tipiti_bin())
        .args(["create", arch.to_str().unwrap(), src.to_str().unwrap(), "--no-dedup"])
        .status()
        .unwrap();
    assert!(st.success(), "create failed for {name}");

    let lst = Command::new(tipiti_bin()).args(["list", arch.to_str().unwrap()]).output().unwrap();
    assert!(lst.status.success());
    let lst_str = String::from_utf8_lossy(&lst.stdout);
    assert!(lst_str.contains(expect_label), "expected {expect_label} in:\n{lst_str}");

    let vst = Command::new(tipiti_bin()).args(["verify", arch.to_str().unwrap()]).status().unwrap();
    assert!(vst.success(), "verify failed for {name}");

    let est = Command::new(tipiti_bin())
        .args(["extract", arch.to_str().unwrap(), "-C", out.to_str().unwrap()])
        .status()
        .unwrap();
    assert!(est.success(), "extract failed for {name}");
    assert_eq!(fs::read(out.join(name)).unwrap(), data);
}

#[test]
fn cli_uuid_hex_log_sql_and_binary_struct_round_trip() {
    let dir = temp_dir("all");

    let mut log = String::new();
    for i in 0..2000u64 {
        log.push_str(&format!(
            "2026-12-24T16:{:02}:{:02}.{:03}Z INFO api req={:08x}-1111-4222-8333-{:012x} span={:016x} ip=10.0.{}.{} GET /v2/orders status=200 ms={}\n",
            (i / 60) % 60, i % 60, (i * 7) % 1000, i, i * 19 + 5, i * 97 + 13, (i / 250) % 4, (i % 250) + 1, 10 + (i % 90)
        ));
    }
    round_trip_cli(&dir, "uuid.log", log.as_bytes(), "auto/tpl");

    let mut sql = String::from("CREATE TABLE orders (id INT, uid CHAR(36), region VARCHAR(12), state VARCHAR(12));\n");
    let regions = ["us-east-1", "sa-east-1", "eu-west-1"];
    let states = ["paid", "shipped", "pending"];
    for i in 0..2500u64 {
        sql.push_str(&format!(
            "INSERT INTO orders VALUES ({i},'{:08x}-aaaa-4bbb-8ccc-{:012x}','{}','{}',{});\n",
            i + 1, i * 13 + 9, regions[(i % 3) as usize], states[(i % 3) as usize], 100 + i
        ));
    }
    round_trip_cli(&dir, "orders.sql", sql.as_bytes(), "auto/tpl");

    let mut bin = vec![0u8; 64];
    bin[0..6].copy_from_slice(b"IOTB\x00\x01");
    bin[16..32].copy_from_slice(b"AMAZON-IOT-EDGE1");
    let (mut ts, mut temp, mut hum) = (1_766_592_000_000_000u64, 2400i16, 6500u16);
    for seq in 0..28000usize {
        ts = ts.wrapping_add(100_000 + (seq as u64 % 17));
        temp = temp.wrapping_add(((seq % 5) as i16) - 2);
        hum = hum.wrapping_add((seq % 7) as u16);
        bin.extend_from_slice(&ts.to_le_bytes());
        bin.extend_from_slice(&(1000u32 + (seq % 32) as u32).to_le_bytes());
        bin.extend_from_slice(&(seq as u32).to_le_bytes());
        bin.extend_from_slice(&temp.to_le_bytes());
        bin.extend_from_slice(&hum.to_le_bytes());
        bin.extend_from_slice(&(101325i32 + (seq % 11) as i32).to_le_bytes());
        bin.extend_from_slice(&[(seq % 4) as u8, (seq % 3) as u8, 0, 0]);
        bin.extend_from_slice(&(-3.11f32 + (seq as f32) * 1e-4).to_le_bytes());
        bin.extend_from_slice(&(-60.02f32 - (seq as f32) * 1e-4).to_le_bytes());
        bin.extend_from_slice(&(1024.5f64 + (seq as f64) * 0.01).to_le_bytes());
        bin.extend_from_slice(&(seq as u32).wrapping_mul(2654435761).to_le_bytes());
    }
    round_trip_cli(&dir, "telemetry.bin", &bin, "auto/str");

    // Multi-block (>1 MiB) WAVE_FORMAT_EXTENSIBLE 24-bit stereo WAV with trailing chunk.
    let nframes = 200_000usize;
    let mut pcm = Vec::with_capacity(nframes * 6);
    for i in 0..nframes {
        let t = i as f64 / 48000.0;
        let l = ((2.0 * std::f64::consts::PI * 220.0 * t).sin() * 2_000_000.0
            + (2.0 * std::f64::consts::PI * 660.0 * t).sin() * 700_000.0) as i32;
        let r = l + ((i % 17) as i32 - 8) * 120;
        pcm.extend_from_slice(&l.to_le_bytes()[..3]);
        pcm.extend_from_slice(&r.to_le_bytes()[..3]);
    }
    let tail = b"LIST\x08\x00\x00\x00INFOTEST";
    let mut wav = Vec::with_capacity(68 + pcm.len() + tail.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&((60 + pcm.len() + tail.len()) as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&40u32.to_le_bytes());
    wav.extend_from_slice(&0xFFFEu16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48000u32.to_le_bytes());
    wav.extend_from_slice(&(48000u32 * 6).to_le_bytes());
    wav.extend_from_slice(&6u16.to_le_bytes());
    wav.extend_from_slice(&24u16.to_le_bytes());
    wav.extend_from_slice(&22u16.to_le_bytes());
    wav.extend_from_slice(&24u16.to_le_bytes());
    wav.extend_from_slice(&3u32.to_le_bytes());
    wav.extend_from_slice(&[0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
    wav.extend_from_slice(&pcm);
    wav.extend_from_slice(tail);
    round_trip_cli(&dir, "studio_24bit.wav", &wav, "auto/pcm");

    let _ = fs::remove_dir_all(&dir);
}
