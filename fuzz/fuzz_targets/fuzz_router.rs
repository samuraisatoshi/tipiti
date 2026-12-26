#![no_main]
use libfuzzer_sys::fuzz_target;
use tipiti_core::router::{classify, is_ustar_archive, shannon_entropy, validate_entry_path};

const NAMES: &[&str] = &[
    "a.avi", "a.y4m", "a.mov", "a.mkv", "a.wav", "a.aiff", "a.caf", "a.ppm", "a.tiff",
    "a.exr", "a.dpx", "a.bmp", "a.tga", "a.ndjson", "a.log", "a.bin", "a.gguf", "a.safetensors",
];

fuzz_target!(|data: &[u8]| {
    let Some((&sel, body)) = data.split_first() else {
        return;
    };
    let name = NAMES[(sel as usize) % NAMES.len()];
    let _ = classify(name, body);
    let _ = shannon_entropy(body);
    let _ = is_ustar_archive(body);
    if let Ok(s) = std::str::from_utf8(body) {
        let _ = validate_entry_path(s);
    }
});
