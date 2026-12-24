// TARL v1 domain core: framing, checksums, routing, columnar ontology, and libzstd.
pub mod checksum;
pub mod columnar;
pub mod format;
pub mod router;
pub mod zstd_ffi;

pub use checksum::{crc32c, xxh64};
pub use format::{
    ALGO_STORE, ALGO_ZSTD, ArchiveEntry, ArchiveReader, ArchiveWriter, BlockRecord,
    DEFAULT_BLOCK_SIZE, FOOTER_MAGIC, FOOTER_SIZE, FORMAT_VERSION, HEADER_MAGIC, HEADER_SIZE,
    TRANSFORM_NONE, TRANSFORM_ONTOLOGY_COLUMNAR,
};
pub use router::{ContentKind, classify, is_ustar_archive, shannon_entropy, validate_entry_path};
