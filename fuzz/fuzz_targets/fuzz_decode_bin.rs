#![no_main]
use libfuzzer_sys::fuzz_target;
use tipiti_core::bin_bcj;
use tipiti_core::checksum::xxh64;
use tipiti_core::format::{ALGO_MULTIPLANE, BlockRecord, TRANSFORM_BIN_HOMOLOGY, decode_block};

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 {
        return;
    }
    let raw_len = u32::from(u16::from_le_bytes([data[1], data[2]]));
    let payload = &data[3..];
    let _ = bin_bcj::local_arm64_slices(payload);
    let rec = BlockRecord {
        offset: 84,
        raw_len,
        comp_len: payload.len() as u32,
        xxh64: xxh64(payload, 0),
        transform_id: TRANSFORM_BIN_HOMOLOGY,
        algo_id: ALGO_MULTIPLANE,
    };
    let _ = decode_block(&rec, payload);
});
