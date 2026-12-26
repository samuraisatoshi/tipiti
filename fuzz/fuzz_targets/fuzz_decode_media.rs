#![no_main]
use libfuzzer_sys::fuzz_target;
use tipiti_core::checksum::xxh64;
use tipiti_core::format::{
    ALGO_LOSSY, ALGO_MULTIPLANE, BlockRecord, TRANSFORM_AUDIO_MEDIA, TRANSFORM_IMAGE_MEDIA,
    TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA, TRANSFORM_VIDEO_AVI, TRANSFORM_VIDEO_MEDIA,
    decode_block,
};

const PAIRS: &[(u8, u8)] = &[
    (TRANSFORM_RAW16_MEDIA, ALGO_MULTIPLANE),
    (TRANSFORM_PCM_AUDIO, ALGO_MULTIPLANE),
    (TRANSFORM_VIDEO_AVI, ALGO_MULTIPLANE),
    (TRANSFORM_VIDEO_MEDIA, ALGO_MULTIPLANE),
    (TRANSFORM_VIDEO_MEDIA, ALGO_LOSSY),
    (TRANSFORM_IMAGE_MEDIA, ALGO_MULTIPLANE),
    (TRANSFORM_IMAGE_MEDIA, ALGO_LOSSY),
    (TRANSFORM_AUDIO_MEDIA, ALGO_MULTIPLANE),
    (TRANSFORM_AUDIO_MEDIA, ALGO_LOSSY),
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
