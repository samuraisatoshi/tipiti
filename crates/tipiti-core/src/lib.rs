// Tipiti v1 domain core: framing, checksums, routing, domain codecs, dedup, and libzstd.
pub mod checksum;
pub mod columnar;
pub mod dedup;
pub mod format;
pub mod log_template;
pub mod nfs3;
pub mod raw16_codec;
pub mod resources;
pub mod router;
pub mod tensor_codec;
pub mod tensor_parse;
mod tensor_safetensors;
pub mod vfs;
pub mod zstd_ffi;

pub use checksum::{Xxh64Hasher, crc32c, xxh64};
pub use dedup::{DedupKey, DedupRef, DedupStore};
pub use format::{
    ALGO_MULTIPLANE, ALGO_STORE, ALGO_ZSTD, ArchiveEntry, ArchiveReader, ArchiveWriter,
    BlockRecord, DEFAULT_BLOCK_SIZE, FOOTER_MAGIC, FOOTER_SIZE, FORMAT_VERSION, HEADER_MAGIC,
    HEADER_SIZE, PendingEntry, TRANSFORM_LOG_TEMPLATE_COL, TRANSFORM_NONE,
    TRANSFORM_ONTOLOGY_COLUMNAR, TRANSFORM_RAW16_MEDIA, TRANSFORM_TENSOR_AUTO,
    encode_raw16_block_framed, encode_tensor_block_framed,
};
pub use raw16_codec::{Raw16Mode, parse_pnm16_header};
pub use resources::{ResourceConfig, format_size, parse_size};
pub use router::{ContentKind, classify, is_ustar_archive, shannon_entropy, validate_entry_path};
pub use tensor_parse::TensorDtype;
