#![no_main]
use libfuzzer_sys::fuzz_target;
use std::fs;
use std::sync::OnceLock;
use tipiti_core::checksum::xxh64;
use tipiti_core::format::{ALGO_MULTIPLANE, BlockRecord, TRANSFORM_TENSOR_AUTO, decode_block};
use tipiti_core::tensor_parse;

fn temp_tensor() -> &'static std::path::PathBuf {
    static PATH: OnceLock<std::path::PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        std::env::temp_dir().join(format!("tipiti_fuzz_tns_{}.bin", std::process::id()))
    })
}

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 || data.len() > 1024 * 1024 {
        return;
    }
    let raw_len = u32::from(u16::from_le_bytes([data[1], data[2]]));
    let payload = &data[3..];
    let rec = BlockRecord {
        offset: 84,
        raw_len,
        comp_len: payload.len() as u32,
        xxh64: xxh64(payload, 0),
        transform_id: TRANSFORM_TENSOR_AUTO,
        algo_id: ALGO_MULTIPLANE,
    };
    let _ = decode_block(&rec, payload);

    let path = temp_tensor();
    if fs::write(path, &data[1..]).is_ok() {
        let _ = tensor_parse::inspect_file(path);
    }
});
