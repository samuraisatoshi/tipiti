// TARL v1 domain core: framing, checksums, routing, dedup, resources, and libzstd.
pub mod checksum;
pub mod columnar;
pub mod dedup;
pub mod format;
pub mod resources;
pub mod router;
pub mod zstd_ffi;

pub use checksum::{Xxh64Hasher, crc32c, xxh64};
pub use dedup::{DedupKey, DedupRef, DedupStore};
pub use format::{
    ALGO_STORE, ALGO_ZSTD, ArchiveEntry, ArchiveReader, ArchiveWriter, BlockRecord,
    DEFAULT_BLOCK_SIZE, FOOTER_MAGIC, FOOTER_SIZE, FORMAT_VERSION, HEADER_MAGIC, HEADER_SIZE,
    PendingEntry, TRANSFORM_NONE, TRANSFORM_ONTOLOGY_COLUMNAR,
};
pub use resources::{ResourceConfig, format_size, parse_size};
pub use router::{ContentKind, classify, is_ustar_archive, shannon_entropy, validate_entry_path};
