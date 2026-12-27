// Fuzz-style no-panic regression suite exercising every decoder, router, and demuxer.
use tipiti_core::checksum::xxh64;
use tipiti_core::format::{BlockRecord, decode_block};
use tipiti_core::router::classify;

struct XorShift64(u64);
impl XorShift64 {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn fill(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() & 0xFF) as u8).collect()
    }
}

fn check_decode(transform_id: u8, algo_id: u8, raw_len: u32, payload: &[u8]) {
    let rec = BlockRecord {
        offset: 84,
        raw_len,
        comp_len: payload.len() as u32,
        xxh64: xxh64(payload, 0),
        transform_id,
        algo_id,
    };
    let _ = decode_block(&rec, payload);
}

#[test]
fn test_decode_block_never_panics_on_corrupt_payloads() {
    let pairs: &[(u8, u8)] = &[
        (0, 0), (0, 1), (3, 1), (4, 2), (7, 2), (8, 2), (9, 2), (10, 2),
        (11, 2), (12, 2), (13, 2), (14, 2), (14, 3), (15, 2), (15, 3),
        (16, 2), (16, 3), (17, 2), (99, 2), (0, 99),
    ];
    let magics: &[&[u8]] = &[b"", b"VID1", b"VID2", b"IMG2", b"AUD2"];
    let raw_lens: &[u32] = &[0, 1, 16, 256, 65536];
    let mut rng = XorShift64(0x5449_5049_5449_0005);

    for &(tid, aid) in pairs {
        for &rl in raw_lens {
            check_decode(tid, aid, rl, &[]);
        }
        for len in [1usize, 2, 4, 8, 12, 16, 20, 24, 28, 32, 40] {
            let z = vec![0u8; len];
            let f = vec![0xFFu8; len];
            for &rl in &[0, 16, 256] {
                check_decode(tid, aid, rl, &z);
                check_decode(tid, aid, rl, &f);
            }
        }
        for &magic in magics {
            for extra in [0usize, 1, 4, 12, 20, 24, 32, 64] {
                let mut z = magic.to_vec();
                z.resize(magic.len() + extra, 0);
                let mut f = magic.to_vec();
                f.resize(magic.len() + extra, 0xFF);
                let mut p = magic.to_vec();
                p.extend_from_slice(&rng.fill(extra));
                for &rl in &[0, 1, 16, 256] {
                    check_decode(tid, aid, rl, &z);
                    check_decode(tid, aid, rl, &f);
                    check_decode(tid, aid, rl, &p);
                }
            }
        }
        for _ in 0..8 {
            let len = (rng.next() % 256) as usize;
            let buf = rng.fill(len);
            let rl = raw_lens[(rng.next() as usize) % raw_lens.len()];
            check_decode(tid, aid, rl, &buf);
        }
    }
}

#[test]
fn test_router_classify_and_demux_never_panic_on_truncated_inputs() {
    let names = [
        "a.avi", "a.y4m", "a.mov", "a.mkv", "a.wav", "a.aiff", "a.caf",
        "a.ppm", "a.tiff", "a.exr", "a.dpx", "a.bmp", "a.tga", "a.ndjson",
        "a.log", "a.bin", "a.gguf", "a.safetensors",
    ];
    let magics: &[&[u8]] = &[
        b"", b"RIFF", b"YUV4MPEG2", b"FORM", b"caff", b"II*\0", b"MM\0*",
        b"SDPX", b"BM", b"P6", b"GGUF", b"\x1a\x45\xdf\xa3", b"\x76\x2f\x31\x01",
    ];
    let mut rng = XorShift64(0xDEAD_BEEF_CAFE_BABE);

    for &name in &names {
        let _ = classify(name, &[]);
        for len in [1usize, 2, 3, 4, 8, 12, 16, 24, 32, 44, 64] {
            let z = vec![0u8; len];
            let f = vec![0xFFu8; len];
            let _ = classify(name, &z);
            let _ = classify(name, &f);
        }
        for &magic in magics {
            for extra in [0usize, 1, 4, 12, 24, 48, 64] {
                let mut z = magic.to_vec();
                z.resize(magic.len() + extra, 0);
                let mut f = magic.to_vec();
                f.resize(magic.len() + extra, 0xFF);
                let mut p = magic.to_vec();
                p.extend_from_slice(&rng.fill(extra));
                let _ = classify(name, &z);
                let _ = classify(name, &f);
                let _ = classify(name, &p);
            }
        }
        for _ in 0..4 {
            let len = (rng.next() % 128) as usize;
            let buf = rng.fill(len);
            let _ = classify(name, &buf);
        }
    }
}

#[test]
fn test_fuzz_baseline_regressions_no_oom_no_panic() {
    // 1. fuzz_decode_logs_ndjson OOM (zstd expected size > frame header / limit)
    let logs_oom: &[u8] = &[190, 63, 190, 190, 0, 190, 190, 74];
    check_decode(3, 1, u32::from(u16::from_le_bytes([logs_oom[1], logs_oom[2]])), &logs_oom[3..]);
    // 2. fuzz_decode_tensors OOM (untrusted plane raw_len before zstd header check)
    let tns_oom: &[u8] = &[
        10, 117, 117, 1, 1, 2, 255, 255, 255, 226, 0, 8, 213, 1, 1, 1, 117,
        0, 0, 156, 0, 0, 0, 0, 0, 0, 17, 37, 124, 111, 111, 111, 65, 96,
    ];
    check_decode(7, 2, u32::from(u16::from_le_bytes([tns_oom[1], tns_oom[2]])), &tns_oom[3..]);
    // 3. fuzz_decode_bin OOM (untrusted stage_len before zstd header check)
    let bin_oom: &[u8] = &[1, 0, 7, 4, 20, 4, 4, 44, 1, 4, 248, 0, 210, 0, 0, 0, 0];
    check_decode(13, 2, u32::from(u16::from_le_bytes([bin_oom[1], bin_oom[2]])), &bin_oom[3..]);
    // 4. fuzz_decode_media VID2 w*h*3/2 multiply overflow in decode_frame_h5
    let mut vid_ovf = b"VID2\0\0\0\0\0\0".to_vec();
    vid_ovf.extend_from_slice(&[0xcc, 0xcd, 0xcd, 0xcd, 0x88, 0x98, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    check_decode(14, 2, 0x88ff, &vid_ovf);
    assert!(tipiti_core::zstd_ffi::decompress(&[0x28, 0xb5, 0x2f, 0xfd, 0, 0], usize::MAX).is_err());
    // 5. pcm_codec OOM when declared nframes exceeds expected_raw_len
    let mut pcm_oom = vec![1u8, 8, 3, 0, 0xFF, 0xFF, 0xFF, 0x0F];
    pcm_oom.extend_from_slice(&[0u8; 16]);
    check_decode(11, 2, 64, &pcm_oom);
    // 6. bin_homology OOM when n_snps exceeds expected_raw_len
    let mut snp_oom = vec![0u8, 0x60, 0x00, 0x00, 0x6D];
    snp_oom.extend_from_slice(&[0u8; 32]);
    check_decode(13, 2, 64, &snp_oom);
}

#[test]
fn test_multistream_cumulative_budget_regressions() {
    let run = |tid: u8, aid: u8, raw_len: u32, payload: &[u8]| {
        let rec = BlockRecord {
            offset: 84,
            raw_len,
            comp_len: payload.len() as u32,
            xxh64: xxh64(payload, 0),
            transform_id: tid,
            algo_id: aid,
        };
        decode_block(&rec, payload)
    };
    let hundred_mb = (100u32 * 1024 * 1024).to_le_bytes();

    // 1. log_template cumulative budget rejection (10 x 100 MiB)
    let mut log_bomb = Vec::new();
    log_bomb.extend_from_slice(&10u32.to_le_bytes());
    log_bomb.extend_from_slice(&[1u8; 10]);
    for _ in 0..10 { log_bomb.extend_from_slice(&hundred_mb); }
    for _ in 0..10 { log_bomb.extend_from_slice(&4u32.to_le_bytes()); }
    for _ in 0..10 { log_bomb.extend_from_slice(&[0x28, 0xb5, 0x2f, 0xfd]); }
    assert!(run(4, 2, 64, &log_bomb).is_err());

    // 2. log_template incremental output amplification rejection (10,000B x 500 rows)
    let mut meta = vec![1u8, 0u8];
    meta.extend_from_slice(&500u32.to_le_bytes());
    meta.extend_from_slice(&1u32.to_le_bytes());
    let big_tmpl = vec![b'A'; 10_000];
    let ids = vec![0u8; 500];
    let mut log_amp = Vec::new();
    log_amp.extend_from_slice(&3u32.to_le_bytes());
    log_amp.extend_from_slice(&[0u8; 3]);
    for l in [meta.len(), big_tmpl.len(), ids.len()] {
        log_amp.extend_from_slice(&(l as u32).to_le_bytes());
    }
    for l in [meta.len(), big_tmpl.len(), ids.len()] {
        log_amp.extend_from_slice(&(l as u32).to_le_bytes());
    }
    log_amp.extend_from_slice(&meta);
    log_amp.extend_from_slice(&big_tmpl);
    log_amp.extend_from_slice(&ids);
    assert!(run(4, 2, 64, &log_amp).is_err());

    // 3a. text_template_v2 cumulative budget rejection (16 x 100 MiB)
    let mut tpl_bomb = Vec::new();
    for _ in 0..16 {
        tpl_bomb.push(1);
        tpl_bomb.extend_from_slice(&hundred_mb);
        tpl_bomb.extend_from_slice(&4u32.to_le_bytes());
        tpl_bomb.extend_from_slice(&[0x28, 0xb5, 0x2f, 0xfd]);
    }
    assert!(run(8, 2, 64, &tpl_bomb).is_err());

    // 3b. text_template_v2 template row count mismatch (nr=0 vs tids=[0])
    let mut t2_meta = vec![1u8, 0u8];
    t2_meta.extend_from_slice(&1u32.to_le_bytes());
    t2_meta.extend_from_slice(&1u32.to_le_bytes());
    let mut t2_col = Vec::new();
    t2_col.extend_from_slice(&0u32.to_le_bytes());
    t2_col.extend_from_slice(&0u16.to_le_bytes());
    let mut t2_streams: [&[u8]; 16] = [&[]; 16];
    t2_streams[0] = &t2_meta;
    t2_streams[1] = b"x";
    t2_streams[2] = &[0u8];
    t2_streams[3] = &t2_col;
    let mut t2_payload = Vec::new();
    for st in t2_streams {
        t2_payload.push(0);
        t2_payload.extend_from_slice(&(st.len() as u32).to_le_bytes());
        t2_payload.extend_from_slice(&(st.len() as u32).to_le_bytes());
        t2_payload.extend_from_slice(st);
    }
    assert!(run(8, 2, 1, &t2_payload).is_err());

    // 4. tensor_codec cumulative plane budget rejection (8 x 100 MiB)
    let mut tns_bomb = vec![1u8, 1u8, 8u8, 0u8];
    tns_bomb.extend_from_slice(&32u32.to_le_bytes());
    tns_bomb.extend_from_slice(&0u32.to_le_bytes());
    for _ in 0..8 {
        tns_bomb.push(1);
        tns_bomb.extend_from_slice(&hundred_mb);
        tns_bomb.extend_from_slice(&4u32.to_le_bytes());
    }
    for _ in 0..8 { tns_bomb.extend_from_slice(&[0x28, 0xb5, 0x2f, 0xfd]); }
    assert!(run(7, 2, 64, &tns_bomb).is_err());

    // 5. struct_codec hdr stream raw_len mismatch before decompress
    let mut str_bomb = vec![1u8];
    str_bomb.extend_from_slice(&0u32.to_le_bytes());
    str_bomb.extend_from_slice(&4u16.to_le_bytes());
    str_bomb.extend_from_slice(&16u32.to_le_bytes());
    str_bomb.extend_from_slice(&1u16.to_le_bytes());
    str_bomb.extend_from_slice(&0u16.to_le_bytes());
    str_bomb.extend_from_slice(&4u16.to_le_bytes());
    str_bomb.push(0);
    str_bomb.push(1);
    str_bomb.extend_from_slice(&hundred_mb);
    str_bomb.extend_from_slice(&4u32.to_le_bytes());
    str_bomb.extend_from_slice(&[0x28, 0xb5, 0x2f, 0xfd]);
    assert!(run(9, 2, 64, &str_bomb).is_err());

    // 6. pcm_codec v2 OOM, unary flood, invalid group mode, and trailing bytes
    let mut pcm2_oom = vec![2u8, 8, 3, 0, 0xFF, 0xFF, 0xFF, 0x0F];
    pcm2_oom.extend_from_slice(&[0u8; 20]);
    assert!(run(11, 2, 64, &pcm2_oom).is_err());
    let mut pcm2_bad = vec![2u8, 1, 2, 0, 16, 0, 0, 0];
    for _ in 0..2 {
        pcm2_bad.push(0);
        pcm2_bad.extend_from_slice(&0u32.to_le_bytes());
        pcm2_bad.extend_from_slice(&0u32.to_le_bytes());
    }
    pcm2_bad.push(1);
    pcm2_bad.extend_from_slice(&16u32.to_le_bytes());
    pcm2_bad.extend_from_slice(&[0u8; 16]);
    assert!(run(11, 2, 32, &pcm2_bad).is_err());
    let mut pcm2_mode = pcm2_bad[..26].to_vec();
    pcm2_mode.push(9);
    pcm2_mode.extend_from_slice(&0u32.to_le_bytes());
    assert!(run(11, 2, 32, &pcm2_mode).is_err());
}
