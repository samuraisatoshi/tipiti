// Integration tests for auto/pcm v2 adaptive LPC + partitioned Rice codec.
use tipiti_core::pcm_codec::{decode_pcm_block, encode_pcm_block};

fn synth_interleaved(ch: u16, bps: u8, nframes: usize, mode: &str) -> Vec<u8> {
    let mut pcm = Vec::with_capacity(nframes * usize::from(ch) * usize::from(bps));
    let scale = if bps == 2 { 20_000.0 } else { 4_000_000.0 };
    let max_pos = if bps == 2 { i16::MAX as i32 } else { 8_388_607 };
    let min_neg = if bps == 2 { i16::MIN as i32 } else { -8_388_608 };
    let mut rng = 0x1234_5678_9ABC_DEF0u64;
    for f in 0..nframes {
        let t = f as f64 / 48_000.0;
        for c in 0..usize::from(ch) {
            let v: i32 = match mode {
                "silence" => 0,
                "dc" => if c % 2 == 0 { 1234 } else { -4321 },
                "impulse" => {
                    if f % 257 == 0 {
                        if (f + c) % 2 == 0 { max_pos } else { min_neg }
                    } else {
                        0
                    }
                }
                "noise" => {
                    rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    let u = (rng >> 32) as i32;
                    u.clamp(min_neg, max_pos)
                }
                "lfe_mix" if c == 3 => {
                    rng = rng.wrapping_mul(2862933555777941757).wrapping_add(3037000493);
                    (((rng >> 40) as i32) & 0x3FF) - 512
                }
                _ => {
                    let base = (2.0 * std::f64::consts::PI * (220.0 + (c as f64) * 3.0) * t).sin() * 0.55
                        + (2.0 * std::f64::consts::PI * 660.0 * t).sin() * 0.25
                        + (2.0 * std::f64::consts::PI * 1320.0 * t).sin() * 0.12;
                    let drift = if f > nframes / 2 {
                        (2.0 * std::f64::consts::PI * 330.0 * t).sin() * 0.08
                    } else {
                        0.0
                    };
                    ((base + drift) * scale).round() as i32
                }
            };
            let clamped = v.clamp(min_neg, max_pos);
            let bytes = clamped.to_le_bytes();
            pcm.extend_from_slice(&bytes[..usize::from(bps)]);
        }
    }
    pcm
}

#[test]
fn pcm_v2_roundtrip_1_to_8_channels_16_and_24_bit() {
    let hdr = b"RIFF\x24\x00\x00\x00WAVEfmt ";
    let tail = b"INFO";
    for bps in [2u8, 3u8] {
        for ch in [1u16, 2u16, 6u16, 8u16] {
            for mode in ["music", "silence", "dc", "impulse", "lfe_mix"] {
                let pcm = synth_interleaved(ch, bps, 4128, mode);
                let mut expected = Vec::with_capacity(hdr.len() + pcm.len() + tail.len());
                expected.extend_from_slice(hdr);
                expected.extend_from_slice(&pcm);
                expected.extend_from_slice(tail);

                let enc_v1 = encode_pcm_block(ch, bps, hdr, &pcm, tail, 3).expect("v1 encode");
                assert_eq!(enc_v1[0], 1, "level 3 must emit v1");
                assert_eq!(decode_pcm_block(&enc_v1, expected.len()).unwrap(), expected);

                let enc_v2 = encode_pcm_block(ch, bps, hdr, &pcm, tail, 15).expect("v2 encode");
                assert_eq!(decode_pcm_block(&enc_v2, expected.len()).unwrap(), expected);
                assert!(enc_v2.len() <= enc_v1.len(), "MDL must never lose to v1");
            }
        }
    }
}

#[test]
fn pcm_v2_short_blocks_and_profile_gating() {
    for nframes in [16usize, 31, 32, 33, 64, 4128] {
        let pcm = synth_interleaved(2, 3, nframes, "music");
        let enc_bal = encode_pcm_block(2, 3, b"", &pcm, b"", 3);
        if let Some(ref b) = enc_bal {
            assert_eq!(b[0], 1);
            assert!(b.len() < pcm.len());
            assert_eq!(decode_pcm_block(b, pcm.len()).unwrap(), pcm);
        }
        let enc_max = encode_pcm_block(2, 3, b"", &pcm, b"", 15);
        if let Some(ref m) = enc_max {
            assert!(m.len() < pcm.len());
            assert_eq!(decode_pcm_block(m, pcm.len()).unwrap(), pcm);
        }
        if nframes == 4128 {
            let b = enc_bal.expect("balanced 4128");
            let m = enc_max.expect("max-stream 4128");
            assert_eq!(m[0], 2, "expected v2 adaptive LPC on tonal 24-bit stereo");
            assert!(m.len() < b.len());
        }
    }
}

#[test]
fn pcm_v2_high_entropy_noise_and_lfe_mdl() {
    let noise = synth_interleaved(2, 2, 1024, "noise");
    if let Some(enc) = encode_pcm_block(2, 2, b"", &noise, b"", 19) {
        assert!(enc.len() < noise.len());
        assert_eq!(decode_pcm_block(&enc, noise.len()).unwrap(), noise);
    }

    let mix = synth_interleaved(6, 3, 4128, "lfe_mix");
    let enc = encode_pcm_block(6, 3, b"", &mix, b"", 15).expect("5.1 lfe mix");
    assert_eq!(decode_pcm_block(&enc, mix.len()).unwrap(), mix);
}

#[test]
fn pcm_v2_deterministic_malformed_fuzz_no_panic() {
    let mut seed = 0xCAFE_BABE_1337_5EEDu64;
    for _ in 0..2000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let len = ((seed >> 32) as usize) % 96;
        let mut buf = vec![2u8; len + 1];
        for b in &mut buf[1..] {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *b = (seed >> 48) as u8;
        }
        let expected = ((seed >> 16) as usize) % 256;
        let _ = decode_pcm_block(&buf, expected);
    }
}

