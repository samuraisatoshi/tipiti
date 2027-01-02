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
pub mod search_bloom;
pub mod search_index;
pub mod search_query;
pub mod search_tokenize;
pub mod source;
pub mod struct_codec;
pub mod tensor_codec;
pub mod tensor_parse;
pub mod tensor_simd;
mod tensor_safetensors;
pub mod text_template_v2;
mod text_tokens;
pub mod ultra_cm4;
pub mod ultra_cm5;
pub mod ultra_cm6;
mod ultra_cm_nn;
pub mod ultra_codec;
pub mod ultra_tgr;
pub mod ultra_dag_repair;
pub mod ultra_fmt2;
pub mod ultra_pic16;
pub mod ultra_wrt3;
mod ultra_dag_tok;
pub mod ultra_fmt1;
pub mod ultra_lf_wt;
pub mod ultra_preproc;
mod ultra_rc;
mod ultra_sais;
pub mod ultra_goc;
pub mod ultra_mrx;
mod ultra_mrx_cm;
pub mod ultra_mt16;
pub mod ultra_pil;
pub mod ultra_sgm;
pub mod ultra_slq;
pub mod ultra_tgr2;
pub mod ultra_vol3d;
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
    ALGO_CM_NEURAL, ALGO_EC_DAG_REPAIR, ALGO_LF_WT_BWT, ALGO_LOSSY, ALGO_MULTIPLANE, ALGO_PIC16_CM, ALGO_STORE, ALGO_VOL3D_NLMS,
    ALGO_ZSTD, ArchiveEntry, ArchiveReader, ArchiveWriter, BlockRecord, DEFAULT_BLOCK_SIZE,
    FOOTER_MAGIC, FOOTER_SIZE, FORMAT_VERSION, HEADER_MAGIC, HEADER_SIZE, PendingEntry,
    ReaderLimits, TRANSFORM_AUDIO_MEDIA, TRANSFORM_BIN_HOMOLOGY, TRANSFORM_IMAGE_MEDIA,
    TRANSFORM_LOG_TEMPLATE_COL, TRANSFORM_NDJSON_V2, TRANSFORM_NONE, TRANSFORM_ONTOLOGY_COLUMNAR,
    TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA, TRANSFORM_STRUCT_AUTO, TRANSFORM_TENSOR_AUTO,
    TRANSFORM_TEXT_TEMPLATE_V2, TRANSFORM_ULTRA_PP, TRANSFORM_VIDEO_AVI, TRANSFORM_VIDEO_MEDIA,
    encode_audio_media_block_framed, encode_avi_gop_block_framed, encode_bin_block_framed,
    encode_image_media_block_framed, encode_pcm_block_framed, encode_raw16_block_framed,
    encode_tensor_block_framed, encode_video_media_gop_framed, is_lossy_algo,
};
pub use ultra_codec::encode_ultra_block_framed;
pub use format_crypto::{ArchiveCipher, ArchiveFingerprint, FLAG_ENCRYPTED, FLAG_NON_NFS, MAX_CRYPTO_HEADER_BYTES};
pub use search_bloom::SplitBlockBloom;
pub use search_index::{
    FLAG_IDX_ENCRYPTED, FLAG_IDX_ZSTD, IDX_HEADER_SIZE, IDX_MAGIC, IndexedBlockMeta, SearchIndex,
    SearchIndexHeader, build_search_index,
};
pub use search_query::{
    CmpOp, PrunePlan, QueryClause, SearchExecOptions, SearchMatch, SearchQuery, SearchReport,
    SearchStats, execute_search, execute_search_with_options, parse_query_clauses, prune_blocks,
};
pub use search_tokenize::{IndexDocKind, parse_iso8601_millis};
pub use audio_demux::{AudioContainer, AudioSampleFmt, AudioTrackMeta, parse_audio_header_prefix, probe_audio_file};
pub use image_demux::{meta_from_raw_geom, parse_image_header_prefix, probe_image_file};
pub use image_pix::{ImageContainer, ImageMeta, ImagePixFmt};
pub use lossy::{LossyConfig, LossyPreset, LossyScope};
pub use video_demux::{VideoContainer, VideoTrackMeta, parse_video_header_prefix};
pub use video_pix::VideoPixFmt;
pub use pcm_codec::{WavPcmInfo, parse_wav_pcm_header};
pub use raw16_codec::{Raw16Mode, parse_pnm16_header};
pub use resources::{ResourceConfig, format_size, parse_size};
pub use router::{
    ContentKind, classify, detect_precompressed_archive_kind, detect_random_db_kind,
    is_ustar_archive, shannon_entropy, validate_entry_path,
};
pub use source::{ArchiveSource, FileSource};
pub use tensor_parse::TensorDtype;
pub use tensor_simd::active_tensor_simd;
