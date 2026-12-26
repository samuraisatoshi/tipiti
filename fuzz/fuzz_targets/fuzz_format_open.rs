#![no_main]
use libfuzzer_sys::fuzz_target;
use std::fs;
use std::sync::OnceLock;
use tipiti_core::format::{ArchiveReader, ReaderLimits, decode_block};

fn temp_archive() -> &'static std::path::PathBuf {
    static PATH: OnceLock<std::path::PathBuf> = OnceLock::new();
    PATH.get_or_init(|| {
        std::env::temp_dir().join(format!("tipiti_fuzz_fmt_{}.tipiti", std::process::id()))
    })
}

fuzz_target!(|data: &[u8]| {
    if data.len() > 1024 * 1024 {
        return;
    }
    let path = temp_archive();
    if fs::write(path, data).is_err() {
        return;
    }
    let limits = ReaderLimits {
        max_index_bytes: 1024 * 1024,
        max_block_comp_len: 2 * 1024 * 1024,
        max_block_raw_len: 2 * 1024 * 1024,
        max_blocks: 2048,
        max_entries: 2048,
    };
    if let Ok(mut reader) = ArchiveReader::open_with_limits(path, limits) {
        let recs: Vec<_> = reader.blocks.iter().take(8).cloned().collect();
        for rec in &recs {
            let _ = reader.read_raw_block_at(rec);
            if let Ok(payload) = reader.read_raw_block(rec) {
                let _ = decode_block(rec, &payload);
            }
        }
    }
});
