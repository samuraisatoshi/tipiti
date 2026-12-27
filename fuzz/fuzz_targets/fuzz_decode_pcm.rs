#![no_main]
use libfuzzer_sys::fuzz_target;
use tipiti_core::checksum::xxh64;
use tipiti_core::format::{ALGO_MULTIPLANE, BlockRecord, TRANSFORM_PCM_AUDIO, decode_block};

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 {
        return;
    }
    let ver = if (data[0] & 1) == 0 { 1u8 } else { 2u8 };
    let raw_len = u32::from(u16::from_le_bytes([data[1], data[2]]));
    let mut payload = Vec::with_capacity(data.len() - 2);
    payload.push(ver);
    payload.extend_from_slice(&data[3..]);
    let rec = BlockRecord {
        offset: 84,
        raw_len,
        comp_len: payload.len() as u32,
        xxh64: xxh64(&payload, 0),
        transform_id: TRANSFORM_PCM_AUDIO,
        algo_id: ALGO_MULTIPLANE,
    };
    let _ = decode_block(&rec, &payload);
});
