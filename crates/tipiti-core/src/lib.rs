// Tipiti v1 domain core: framing, checksums, routing, domain codecs, dedup, and libzstd.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
pub mod audio_demux;
pub mod audio_mdct;
pub mod audio_media;
pub mod avi_codec;
pub mod bin_bcj;
pub mod bin_homology;
pub mod block_codec;
pub mod checksum;
pub mod columnar;
pub mod dct_t8;
pub mod dedup;
pub mod format;
pub mod format_crypto;
mod format_verify;
pub mod image_dct;
pub mod image_demux;
pub mod image_media;
pub mod image_pix;
pub mod log_template;
pub mod lossy;
pub mod ndjson_codec;
mod ndjson_tokens;
pub mod nfs3;
mod nfs3_pool;
pub mod pcm_codec;
mod pcm_lpc;
mod pcm_rice;
pub mod range_coder;
pub mod raw16_codec;
pub mod resources;
pub mod router;
pub mod source;
pub mod struct_codec;
pub mod tensor_codec;
pub mod tensor_parse;
pub mod tensor_simd;
mod tensor_safetensors;
pub mod text_template_v2;
mod text_tokens;
pub mod vfs;
mod vfs_cache;
mod vfs_stream;
mod video_ctx;
pub mod video_dct;
pub mod video_demux;
mod video_demux_mkv;
pub mod video_jls;
mod video_mc;
mod video_me;
pub mod video_media;
pub mod video_pix;
pub mod video_simd;
pub mod video_v6;
pub mod zstd_ffi;

pub use avi_codec::{AviInfo, parse_avi_header_prefix};
pub use checksum::{Xxh64Hasher, crc32c, xxh64};
pub use dedup::{DedupKey, DedupRef, DedupStore};
pub use format::{
    ALGO_LOSSY, ALGO_MULTIPLANE, ALGO_STORE, ALGO_ZSTD, ArchiveEntry, ArchiveReader, ArchiveWriter,
    BlockRecord, DEFAULT_BLOCK_SIZE, FOOTER_MAGIC, FOOTER_SIZE, FORMAT_VERSION, HEADER_MAGIC,
    HEADER_SIZE, PendingEntry, ReaderLimits, TRANSFORM_AUDIO_MEDIA, TRANSFORM_BIN_HOMOLOGY,
    TRANSFORM_IMAGE_MEDIA, TRANSFORM_LOG_TEMPLATE_COL, TRANSFORM_NDJSON_V2, TRANSFORM_NONE, TRANSFORM_ONTOLOGY_COLUMNAR,
    TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA, TRANSFORM_STRUCT_AUTO, TRANSFORM_TENSOR_AUTO,
    TRANSFORM_TEXT_TEMPLATE_V2, TRANSFORM_VIDEO_AVI, TRANSFORM_VIDEO_MEDIA,
    encode_audio_media_block_framed, encode_avi_gop_block_framed, encode_bin_block_framed,
    encode_image_media_block_framed, encode_pcm_block_framed, encode_raw16_block_framed,
    encode_tensor_block_framed, encode_video_media_gop_framed, is_lossy_algo,
};
pub use format_crypto::{ArchiveCipher, FLAG_ENCRYPTED, MAX_CRYPTO_HEADER_BYTES};
pub use audio_demux::{AudioContainer, AudioSampleFmt, AudioTrackMeta, parse_audio_header_prefix, probe_audio_file};
pub use image_demux::{meta_from_raw_geom, parse_image_header_prefix, probe_image_file};
pub use image_pix::{ImageContainer, ImageMeta, ImagePixFmt};
pub use lossy::{LossyConfig, LossyPreset, LossyScope};
pub use video_demux::{VideoContainer, VideoTrackMeta, parse_video_header_prefix};
pub use video_pix::VideoPixFmt;
pub use pcm_codec::{WavPcmInfo, parse_wav_pcm_header};
pub use raw16_codec::{Raw16Mode, parse_pnm16_header};
pub use resources::{ResourceConfig, format_size, parse_size};
pub use router::{ContentKind, classify, is_ustar_archive, shannon_entropy, validate_entry_path};
pub use source::{ArchiveSource, FileSource};
pub use tensor_parse::TensorDtype;
pub use tensor_simd::active_tensor_simd;
