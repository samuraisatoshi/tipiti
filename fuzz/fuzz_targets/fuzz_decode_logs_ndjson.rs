#![no_main]
use libfuzzer_sys::fuzz_target;
use tipiti_core::checksum::xxh64;
use tipiti_core::format::{
    ALGO_MULTIPLANE, ALGO_ZSTD, BlockRecord, TRANSFORM_LOG_TEMPLATE_COL, TRANSFORM_NDJSON_V2,
    TRANSFORM_ONTOLOGY_COLUMNAR, TRANSFORM_STRUCT_AUTO, TRANSFORM_TEXT_TEMPLATE_V2, decode_block,
};

const PAIRS: &[(u8, u8)] = &[
    (TRANSFORM_LOG_TEMPLATE_COL, ALGO_MULTIPLANE),
    (TRANSFORM_TEXT_TEMPLATE_V2, ALGO_MULTIPLANE),
    (TRANSFORM_ONTOLOGY_COLUMNAR, ALGO_ZSTD),
    (TRANSFORM_NDJSON_V2, ALGO_MULTIPLANE),
    (TRANSFORM_STRUCT_AUTO, ALGO_MULTIPLANE),
];

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 {
        return;
    }
    let (tid, aid) = PAIRS[(data[0] as usize) % PAIRS.len()];
    let raw_len = u32::from(u16::from_le_bytes([data[1], data[2]]));
    let payload = &data[3..];
    let rec = BlockRecord {
        offset: 84,
        raw_len,
        comp_len: payload.len() as u32,
        xxh64: xxh64(payload, 0),
        transform_id: tid,
        algo_id: aid,
    };
    let _ = decode_block(&rec, payload);
});
