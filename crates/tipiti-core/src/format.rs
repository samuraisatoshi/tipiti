// Tipiti v1 indexed binary container (reads legacy TARL v1 too).
pub use crate::block_codec::{
    EncodedBlock, decode_block, encode_audio_media_block_framed, encode_avi_gop_block_framed,
    encode_bin_block_framed, encode_block_framed, encode_image_media_block_framed,
    encode_pcm_block_framed, encode_raw16_block_framed, encode_tensor_block_framed,
    encode_video_media_gop_framed,
};
use crate::checksum::{Xxh64Hasher, crc32c};
use crate::dedup::DedupRef;
use crate::format_crypto::{
    ArchiveCipher, FLAG_ENCRYPTED, FLAG_NON_NFS, MAX_CRYPTO_HEADER_BYTES, build_block_aad, build_index_aad,
    rd_i64, rd_u16, rd_u32, rd_u64,
};
use crate::router;
use crate::source::{ArchiveSource, FileSource, read_window_or_source};
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub const HEADER_MAGIC: &[u8; 6] = b"TPTI\x00\x01";
pub const LEGACY_HEADER_MAGIC: &[u8; 6] = b"TARL\x00\x01";
pub const FOOTER_MAGIC: &[u8; 4] = b"ITPT";
pub const LEGACY_FOOTER_MAGIC: &[u8; 4] = b"LRAT";
pub const HEADER_SIZE: usize = 64;
pub const BLOCK_HDR_SIZE: usize = 20;
pub const BLOCK_REC_SIZE: usize = 28;
pub const ENTRY_REC_SIZE: usize = 48;
pub const FOOTER_SIZE: usize = 32;
pub const FORMAT_VERSION: u16 = 1;
pub const DEFAULT_BLOCK_SIZE: usize = 1024 * 1024;
pub const DEFAULT_MAX_INDEX_BYTES: u64 = 256 * 1024 * 1024;
pub const DEFAULT_MAX_BLOCK_COMP_LEN: u32 = 512 * 1024 * 1024;
pub const DEFAULT_MAX_BLOCK_RAW_LEN: u32 = 512 * 1024 * 1024;
pub const DEFAULT_MAX_BLOCKS: usize = 8_000_000;
pub const DEFAULT_MAX_ENTRIES: usize = 4_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReaderLimits {
    pub max_index_bytes: u64,
    pub max_block_comp_len: u32,
    pub max_block_raw_len: u32,
    pub max_blocks: usize,
    pub max_entries: usize,
}

impl Default for ReaderLimits {
    fn default() -> Self {
        Self {
            max_index_bytes: DEFAULT_MAX_INDEX_BYTES,
            max_block_comp_len: DEFAULT_MAX_BLOCK_COMP_LEN,
            max_block_raw_len: DEFAULT_MAX_BLOCK_RAW_LEN,
            max_blocks: DEFAULT_MAX_BLOCKS,
            max_entries: DEFAULT_MAX_ENTRIES,
        }
    }
}

fn validate_block_record(rec: &BlockRecord, file_len: u64, data_start: u64, index_offset: u64, limits: &ReaderLimits) -> Result<usize, String> {
    if rec.comp_len > limits.max_block_comp_len {
        return Err(format!("block comp_len {} exceeds limit {}", rec.comp_len, limits.max_block_comp_len));
    }
    if rec.raw_len > limits.max_block_raw_len {
        return Err(format!("block raw_len {} exceeds limit {}", rec.raw_len, limits.max_block_raw_len));
    }
    let min_off = data_start.saturating_add(BLOCK_HDR_SIZE as u64);
    let block_end = rec.offset.checked_add(rec.comp_len as u64).ok_or("block offset overflow")?;
    if rec.offset < min_off || block_end > index_offset || block_end > file_len {
        return Err("block offset or length out of archive bounds".into());
    }
    usize::try_from(rec.comp_len).map_err(|_| "block comp_len exceeds address space".into())
}

pub const ALGO_STORE: u8 = 0;
pub const ALGO_ZSTD: u8 = 1;
pub const ALGO_MULTIPLANE: u8 = 2;
pub const ALGO_LOSSY: u8 = 3;
pub const ALGO_LF_WT_BWT: u8 = 4; pub const ALGO_VOL3D_NLMS: u8 = 5; pub const ALGO_EC_DAG_REPAIR: u8 = 6; pub const ALGO_CM_NEURAL: u8 = 7; pub const ALGO_PIC16_CM: u8 = 8;

pub const TRANSFORM_NONE: u8 = 0;
pub const TRANSFORM_ONTOLOGY_COLUMNAR: u8 = 3;
pub const TRANSFORM_RAW16_MEDIA: u8 = 4;
pub const TRANSFORM_TENSOR_AUTO: u8 = 7;
pub const TRANSFORM_LOG_TEMPLATE_COL: u8 = 8;
pub const TRANSFORM_STRUCT_AUTO: u8 = 9;
pub const TRANSFORM_TEXT_TEMPLATE_V2: u8 = 10;
pub const TRANSFORM_PCM_AUDIO: u8 = 11;
pub const TRANSFORM_VIDEO_AVI: u8 = 12;
pub const TRANSFORM_BIN_HOMOLOGY: u8 = 13;
pub const TRANSFORM_VIDEO_MEDIA: u8 = 14;
pub const TRANSFORM_IMAGE_MEDIA: u8 = 15;
pub const TRANSFORM_AUDIO_MEDIA: u8 = 16;
pub const TRANSFORM_NDJSON_V2: u8 = 17;
pub const TRANSFORM_ULTRA_PP: u8 = 18;

pub fn is_lossy_algo(algo_id: u8) -> bool {
    algo_id == ALGO_LOSSY
}

#[derive(Debug, Clone)]
pub struct BlockRecord {
    pub offset: u64,
    pub raw_len: u32,
    pub comp_len: u32,
    pub xxh64: u64,
    pub transform_id: u8,
    pub algo_id: u8,
}

#[derive(Debug, Clone)]
pub struct ArchiveEntry {
    pub path: String,
    pub mode: u32,
    pub mtime_ns: i64,
    pub raw_size: u64,
    pub content_xxh64: u64,
    pub first_block_idx: u32,
    pub block_count: u32,
    pub transform_id: u8,
    pub algo_id: u8,
}

pub struct PendingEntry {
    path: String,
    mode: u32,
    mtime_ns: i64,
    first_block_idx: u32,
}

pub struct ArchiveWriter {
    file: File,
    cursor: u64,
    cipher: Option<Arc<dyn ArchiveCipher>>,
    pub blocks: Vec<BlockRecord>,
    entries: Vec<ArchiveEntry>,
}

impl ArchiveWriter {
    pub fn create(path: &Path) -> Result<Self, String> { Self::create_with_options(path, None, false) }
    pub fn create_with_cipher(path: &Path, cipher: Option<Arc<dyn ArchiveCipher>>) -> Result<Self, String> { Self::create_with_options(path, cipher, false) }
    pub fn create_with_options(path: &Path, cipher: Option<Arc<dyn ArchiveCipher>>, non_nfs: bool) -> Result<Self, String> {
        let mut file = File::create(path).map_err(|e| format!("create archive: {e}"))?;
        let mut hdr = [0u8; HEADER_SIZE];
        hdr[0..6].copy_from_slice(HEADER_MAGIC);
        let mut flags = if non_nfs { FLAG_NON_NFS } else { 0 };
        let crypto_len = if let Some(ref c) = cipher {
            let len = c.header_bytes().len();
            if len == 0 || len > MAX_CRYPTO_HEADER_BYTES { return Err("invalid crypto header length".into()); }
            flags |= FLAG_ENCRYPTED;
            hdr[24..28].copy_from_slice(&(len as u32).to_le_bytes());
            len
        } else { 0 };
        hdr[6..8].copy_from_slice(&flags.to_le_bytes());
        hdr[8] = 20; hdr[9] = ALGO_ZSTD;
        let now_ns = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
        hdr[12..20].copy_from_slice(&now_ns.to_le_bytes());
        let hcrc = crc32c(&hdr[0..20]);
        hdr[20..24].copy_from_slice(&hcrc.to_le_bytes());
        file.write_all(&hdr).map_err(|e| format!("write header: {e}"))?;
        if let Some(ref c) = cipher { file.write_all(c.header_bytes()).map_err(|e| format!("write crypto header: {e}"))?; }
        Ok(Self { file, cursor: (HEADER_SIZE + crypto_len) as u64, cipher, blocks: Vec::new(), entries: Vec::new() })
    }

    pub fn begin_entry(&self, entry_path: String, mode: u32, mtime_ns: i64) -> Result<PendingEntry, String> {
        router::validate_entry_path(&entry_path)?;
        Ok(PendingEntry {
            path: entry_path,
            mode,
            mtime_ns,
            first_block_idx: self.blocks.len() as u32,
        })
    }

    pub fn write_encoded_block(&mut self, blk: EncodedBlock) -> Result<BlockRecord, String> {
        let payload_offset = self.cursor + BLOCK_HDR_SIZE as u64;
        let mut bh = [0u8; BLOCK_HDR_SIZE];
        let (stored, comp_len) = if let Some(ref c) = self.cipher {
            let aad = build_block_aad(payload_offset, blk.raw_len, blk.transform_id, blk.algo_id);
            let ct = c.encrypt_block(payload_offset, &aad, &blk.payload)?;
            let cl = u32::try_from(ct.len()).map_err(|_| "encrypted block exceeds 4 GiB")?;
            bh[4..8].copy_from_slice(&cl.to_le_bytes());
            (ct, cl)
        } else {
            let cl = blk.payload.len() as u32;
            bh[0..4].copy_from_slice(&blk.raw_len.to_le_bytes());
            bh[4..8].copy_from_slice(&cl.to_le_bytes());
            bh[8..16].copy_from_slice(&blk.xxh64.to_le_bytes());
            bh[16] = blk.transform_id;
            bh[17] = blk.algo_id;
            (blk.payload, cl)
        };
        self.file.write_all(&bh).map_err(|e| format!("write block header: {e}"))?;
        self.file.write_all(&stored).map_err(|e| format!("write block payload: {e}"))?;
        let rec = BlockRecord {
            offset: payload_offset, raw_len: blk.raw_len, comp_len,
            xxh64: blk.xxh64, transform_id: blk.transform_id, algo_id: blk.algo_id,
        };
        self.blocks.push(rec.clone());
        self.cursor += BLOCK_HDR_SIZE as u64 + comp_len as u64;
        Ok(rec)
    }

    /// Appends a zero-byte deduplicated block record pointing to an earlier payload offset.
    pub fn write_dedup_ref(&mut self, raw_len: u32, dref: DedupRef) -> BlockRecord {
        let rec = BlockRecord {
            offset: dref.offset,
            raw_len,
            comp_len: dref.comp_len,
            xxh64: dref.payload_xxh64,
            transform_id: dref.transform_id,
            algo_id: dref.algo_id,
        };
        self.blocks.push(rec.clone());
        rec
    }

    pub fn finish_entry(&mut self, pending: PendingEntry, raw_size: u64, content_hash: u64, first_t: u8, first_a: u8) {
        let block_count = self.blocks.len() as u32 - pending.first_block_idx;
        self.entries.push(ArchiveEntry {
            path: pending.path,
            mode: pending.mode,
            mtime_ns: pending.mtime_ns,
            raw_size,
            content_xxh64: content_hash,
            first_block_idx: pending.first_block_idx,
            block_count,
            transform_id: first_t,
            algo_id: first_a,
        });
    }

    pub fn finish(mut self) -> Result<(u64, usize), String> {
        let mut idx = Vec::new();
        idx.extend_from_slice(&(self.blocks.len() as u32).to_le_bytes());
        for b in &self.blocks {
            idx.extend_from_slice(&b.offset.to_le_bytes());
            idx.extend_from_slice(&b.raw_len.to_le_bytes());
            idx.extend_from_slice(&b.comp_len.to_le_bytes());
            idx.extend_from_slice(&b.xxh64.to_le_bytes());
            idx.push(b.transform_id);
            idx.push(b.algo_id);
            idx.extend_from_slice(&0u16.to_le_bytes());
        }
        let mut path_pool = Vec::new();
        for e in &self.entries {
            let po = path_pool.len() as u32;
            let pb = e.path.as_bytes();
            path_pool.extend_from_slice(pb);
            idx.extend_from_slice(&po.to_le_bytes());
            idx.extend_from_slice(&(pb.len() as u32).to_le_bytes());
            idx.extend_from_slice(&e.mode.to_le_bytes());
            idx.extend_from_slice(&e.mtime_ns.to_le_bytes());
            idx.extend_from_slice(&e.raw_size.to_le_bytes());
            idx.extend_from_slice(&e.content_xxh64.to_le_bytes());
            idx.extend_from_slice(&e.first_block_idx.to_le_bytes());
            idx.extend_from_slice(&e.block_count.to_le_bytes());
            idx.push(e.transform_id);
            idx.push(e.algo_id);
            idx.extend_from_slice(&0u16.to_le_bytes());
        }
        idx.extend_from_slice(&(path_pool.len() as u32).to_le_bytes());
        idx.extend_from_slice(&path_pool);

        let index_offset = self.cursor;
        if let Some(ref c) = self.cipher {
            let iaad = build_index_aad(index_offset, self.entries.len() as u32);
            idx = c.encrypt_index(&iaad, &idx)?;
        }
        let index_size = idx.len() as u64;
        let index_crc = crc32c(&idx);
        self.file.write_all(&idx).map_err(|e| format!("write index: {e}"))?;

        let mut ftr = [0u8; FOOTER_SIZE];
        ftr[0..8].copy_from_slice(&index_offset.to_le_bytes());
        ftr[8..16].copy_from_slice(&index_size.to_le_bytes());
        ftr[16..20].copy_from_slice(&(self.entries.len() as u32).to_le_bytes());
        ftr[20..24].copy_from_slice(&index_crc.to_le_bytes());
        ftr[24..26].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        ftr[28..32].copy_from_slice(FOOTER_MAGIC);
        self.file.write_all(&ftr).map_err(|e| format!("write footer: {e}"))?;
        self.file.flush().map_err(|e| format!("flush archive: {e}"))?;
        Ok((index_offset + index_size + FOOTER_SIZE as u64, self.entries.len()))
    }
}

pub struct ArchiveReader {
    source: Arc<dyn ArchiveSource>,
    file_len: u64,
    data_start: u64,
    index_offset: u64,
    header_crc32c: u32,
    index_crc32c: u32,
    limits: ReaderLimits,
    cipher: Option<Arc<dyn ArchiveCipher>>, non_nfs: bool,
    pub blocks: Vec<BlockRecord>,
    pub entries: Vec<ArchiveEntry>,
}

impl ArchiveReader {
    pub fn fingerprint(&self) -> crate::format_crypto::ArchiveFingerprint {
        crate::format_crypto::ArchiveFingerprint {
            file_len: self.file_len,
            header_crc32c: self.header_crc32c,
            index_crc32c: self.index_crc32c,
            block_count: self.blocks.len() as u32,
            entry_count: self.entries.len() as u32,
            encrypted: self.cipher.is_some(),
        }
    }
    pub fn cipher(&self) -> Option<&Arc<dyn ArchiveCipher>> { self.cipher.as_ref() }

    pub fn is_encrypted(&self) -> bool { self.cipher.is_some() }
    pub fn is_non_nfs(&self) -> bool { self.non_nfs }
    pub fn is_remote(&self) -> bool { self.source.is_remote() }

    /// Opens a Tipiti v1 (or legacy TARL v1) archive using default safety limits.
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with_limits(path, ReaderLimits::default())
    }

    /// Opens an archive enforcing `limits` before any untrusted heap allocation.
    pub fn open_with_limits(path: &Path, limits: ReaderLimits) -> Result<Self, String> {
        Self::open_with_cipher_opener(path, limits, |_, _| {
            Err("archive is encrypted (PQC); provide --identity <keyfile> or --passphrase-file <path>".into())
        })
    }

    /// Opens a plaintext or encrypted local archive invoking `opener` only when `FLAG_ENCRYPTED` is set.
    pub fn open_with_cipher_opener<F>(path: &Path, limits: ReaderLimits, opener: F) -> Result<Self, String>
    where
        F: FnOnce(&[u8; HEADER_SIZE], &[u8]) -> Result<Arc<dyn ArchiveCipher>, String>,
    {
        let src: Arc<dyn ArchiveSource> = Arc::new(FileSource::open(path)?);
        Self::open_source_with_cipher_opener(src, limits, opener)
    }

    /// Opens any byte-range `ArchiveSource` (local file or remote HTTP Range) with safety limits.
    pub fn open_source_with_cipher_opener<F>(
        source: Arc<dyn ArchiveSource>,
        limits: ReaderLimits,
        opener: F,
    ) -> Result<Self, String>
    where
        F: FnOnce(&[u8; HEADER_SIZE], &[u8]) -> Result<Arc<dyn ArchiveCipher>, String>,
    {
        let total = source.len();
        if total < (HEADER_SIZE + FOOTER_SIZE) as u64 { return Err("archive too small for Tipiti v1".into()); }
        let boot = source.bootstrap_head_tail(8192, 65536)?;
        let head_win = boot.as_ref().map(|(h, _)| (0u64, h.as_slice()));
        let tail_win = boot.as_ref().and_then(|(h, t)| {
            if !t.is_empty() { Some((total.saturating_sub(t.len() as u64), t.as_slice())) }
            else if h.len() as u64 == total { Some((0u64, h.as_slice())) } else { None }
        });

        let hdr_vec = read_window_or_source(source.as_ref(), 0, HEADER_SIZE, head_win)?;
        let hdr: [u8; HEADER_SIZE] = hdr_vec.try_into().map_err(|_| "short header")?;
        if &hdr[0..6] != HEADER_MAGIC && &hdr[0..6] != LEGACY_HEADER_MAGIC {
            return Err("invalid Tipiti v1 header magic".into());
        }
        let header_crc32c = rd_u32(&hdr, 20)?;
        if crc32c(&hdr[0..20]) != header_crc32c { return Err("Tipiti v1 header CRC32C mismatch".into()); }
        let flags = rd_u16(&hdr, 6)?;
        if (flags & !(FLAG_ENCRYPTED | FLAG_NON_NFS)) != 0 { return Err(format!("unsupported Tipiti header flags 0x{flags:04x}")); }
        let (is_enc, non_nfs) = ((flags & FLAG_ENCRYPTED) != 0, (flags & FLAG_NON_NFS) != 0);
        crate::format_verify::validate_header_reserved(&hdr, is_enc)?;
        let (data_start, cipher) = if is_enc {
            let clen = rd_u32(&hdr, 24)? as usize;
            if clen == 0 || clen > MAX_CRYPTO_HEADER_BYTES { return Err("invalid crypto header length".into()); }
            let min_total = (HEADER_SIZE as u64).saturating_add(clen as u64).saturating_add(FOOTER_SIZE as u64);
            if min_total > total { return Err("truncated crypto header".into()); }
            let chdr = read_window_or_source(source.as_ref(), HEADER_SIZE as u64, clen, head_win)?;
            (HEADER_SIZE as u64 + clen as u64, Some(opener(&hdr, &chdr)?))
        } else { (HEADER_SIZE as u64, None) };

        let ftr_vec = read_window_or_source(source.as_ref(), total - FOOTER_SIZE as u64, FOOTER_SIZE, tail_win)?;
        let ftr: [u8; FOOTER_SIZE] = ftr_vec.try_into().map_err(|_| "short footer")?;
        let is_new = &hdr[0..6] == HEADER_MAGIC && &ftr[28..32] == FOOTER_MAGIC;
        let is_leg = &hdr[0..6] == LEGACY_HEADER_MAGIC && &ftr[28..32] == LEGACY_FOOTER_MAGIC;
        if !is_new && !is_leg { return Err("invalid Tipiti v1 footer magic".into()); }
        if rd_u16(&ftr, 24)? != FORMAT_VERSION { return Err(format!("unsupported Tipiti format version {}", rd_u16(&ftr, 24)?)); }
        crate::format_verify::validate_footer_reserved(&ftr)?;
        let (index_offset, index_size) = (rd_u64(&ftr, 0)?, rd_u64(&ftr, 8)?);
        let (entry_count, expected_icrc) = (rd_u32(&ftr, 16)? as usize, rd_u32(&ftr, 20)?);
        let index_end = index_offset.checked_add(index_size).and_then(|v| v.checked_add(FOOTER_SIZE as u64))
            .ok_or("archive footer offset overflow")?;
        if index_offset < data_start || index_end != total { return Err("corrupt archive footer offsets".into()); }
        if index_size > limits.max_index_bytes {
            return Err(format!("archive index size {index_size} exceeds limit {}", limits.max_index_bytes));
        }
        let idx_len = usize::try_from(index_size).map_err(|_| "archive index size exceeds address space")?;
        let mut idx = read_window_or_source(source.as_ref(), index_offset, idx_len, tail_win)?;
        if crc32c(&idx) != expected_icrc { return Err("Tipiti v1 index CRC32C mismatch".into()); }
        if let Some(ref c) = cipher {
            idx = c.decrypt_index(&build_index_aad(index_offset, entry_count as u32), &idx)?;
        }

        let mut p = 0usize;
        if idx.len() < 4 { return Err("truncated block count".into()); }
        let bcount = rd_u32(&idx, p)? as usize;
        p += 4;
        if bcount > limits.max_blocks {
            return Err(format!("archive block count {bcount} exceeds limit {}", limits.max_blocks));
        }
        let blocks_end = bcount.checked_mul(BLOCK_REC_SIZE).and_then(|n| p.checked_add(n))
            .ok_or("block table size overflow")?;
        if blocks_end > idx.len() { return Err("truncated block table".into()); }
        let mut blocks = Vec::with_capacity(bcount);
        for _ in 0..bcount {
            let rec = BlockRecord {
                offset: rd_u64(&idx, p)?, raw_len: rd_u32(&idx, p + 8)?,
                comp_len: rd_u32(&idx, p + 12)?, xxh64: rd_u64(&idx, p + 16)?,
                transform_id: *idx.get(p + 24).ok_or("truncated block record")?,
                algo_id: *idx.get(p + 25).ok_or("truncated block record")?,
            };
            crate::format_verify::validate_index_reserved(&idx[p + 26..p + 28], "block record")?;
            validate_block_record(&rec, total, data_start, index_offset, &limits)?;
            blocks.push(rec);
            p += BLOCK_REC_SIZE;
        }
        if entry_count > limits.max_entries {
            return Err(format!("archive entry count {entry_count} exceeds limit {}", limits.max_entries));
        }
        let pool_len_off = entry_count.checked_mul(ENTRY_REC_SIZE).and_then(|n| p.checked_add(n))
            .ok_or("entry table size overflow")?;
        if pool_len_off.checked_add(4).is_none_or(|v| v > idx.len()) { return Err("truncated entry table".into()); }
        let pool_len = rd_u32(&idx, pool_len_off)? as usize;
        let pool_start = pool_len_off + 4;
        let pool_end = pool_start.checked_add(pool_len).ok_or("path pool size overflow")?;
        if pool_end > idx.len() { return Err("truncated path pool".into()); }
        let pool = &idx[pool_start..pool_end];
        let mut entries = Vec::with_capacity(entry_count);
        for _ in 0..entry_count {
            let (po, pl) = (rd_u32(&idx, p)? as usize, rd_u32(&idx, p + 4)? as usize);
            let (mode, mtime_ns) = (rd_u32(&idx, p + 8)?, rd_i64(&idx, p + 12)?);
            let (raw_size, content_xxh64) = (rd_u64(&idx, p + 20)?, rd_u64(&idx, p + 28)?);
            let (first_block_idx, block_count) = (rd_u32(&idx, p + 36)?, rd_u32(&idx, p + 40)?);
            let transform_id = *idx.get(p + 44).ok_or("truncated entry record")?;
            let algo_id = *idx.get(p + 45).ok_or("truncated entry record")?;
            crate::format_verify::validate_index_reserved(&idx[p + 46..p + 48], "entry record")?;
            p += ENTRY_REC_SIZE;
            let path_bytes = pool.get(po..po.checked_add(pl).ok_or("path offset overflow")?)
                .ok_or("path offset out of bounds")?;
            let end_blk = (first_block_idx as usize).checked_add(block_count as usize)
                .ok_or("entry block range overflow")?;
            if end_blk > blocks.len() { return Err("entry block range out of bounds".into()); }
            let path = std::str::from_utf8(path_bytes).map_err(|e| e.to_string())?.to_string();
            router::validate_entry_path(&path)?;
            entries.push(ArchiveEntry {
                path, mode, mtime_ns, raw_size, content_xxh64,
                first_block_idx, block_count, transform_id, algo_id,
            });
        }
        Ok(Self { source, file_len: total, data_start, index_offset, header_crc32c, index_crc32c: expected_icrc, limits, cipher, non_nfs, blocks, entries })
    }
    /// Validates all 20-byte physical block headers and contiguous layout before payload decode.
    pub fn verify_physical_blocks(&self, unique_recs: &[BlockRecord]) -> Result<(), String> {
        crate::format_verify::verify_physical_blocks(
            self.source.as_ref(), self.data_start, self.index_offset, self.is_encrypted(), unique_recs,
        )
    }

    fn validate_block_bounds(&self, rec: &BlockRecord) -> Result<usize, String> {
        validate_block_record(rec, self.file_len, self.data_start, self.index_offset, &self.limits)
    }

    pub fn read_raw_block(&mut self, rec: &BlockRecord) -> Result<Vec<u8>, String> {
        self.read_raw_block_at(rec)
    }

    /// Lock-free positional read for concurrent VFS workers (`pread` locally or HTTP Range remotely).
    pub fn read_raw_block_at(&self, rec: &BlockRecord) -> Result<Vec<u8>, String> {
        let comp_len = self.validate_block_bounds(rec)?;
        let mut buf = vec![0u8; comp_len];
        self.source.read_exact_at(rec.offset, &mut buf)?;
        if let Some(ref c) = self.cipher {
            let aad = build_block_aad(rec.offset, rec.raw_len, rec.transform_id, rec.algo_id);
            return c.decrypt_block(rec.offset, &aad, &buf);
        }
        Ok(buf)
    }

    /// Reads multiple block payloads in one source batch (coalesced parallel HTTP Ranges remotely).
    pub fn read_raw_blocks_batch(&self, recs: &[BlockRecord]) -> Result<Vec<Vec<u8>>, String> {
        let mut ranges = Vec::with_capacity(recs.len());
        for rec in recs { ranges.push((rec.offset, self.validate_block_bounds(rec)?)); }
        let mut payloads = self.source.read_ranges(&ranges)?;
        if let Some(ref c) = self.cipher {
            for (rec, buf) in recs.iter().zip(payloads.iter_mut()) {
                let aad = build_block_aad(rec.offset, rec.raw_len, rec.transform_id, rec.algo_id);
                *buf = c.decrypt_block(rec.offset, &aad, buf)?;
            }
        }
        Ok(payloads)
    }

    /// Streams one entry block-by-block to `writer`, enforcing `remaining_budget` and XXH64.
    pub fn extract_entry_streaming<W: Write>(
        &mut self,
        entry: &ArchiveEntry,
        writer: &mut W,
        remaining_budget: &mut u64,
    ) -> Result<u64, String> {
        let start = entry.first_block_idx as usize;
        let end = start.checked_add(entry.block_count as usize).ok_or("block range overflow")?;
        let recs: Vec<BlockRecord> = self.blocks.get(start..end).ok_or("block range out of bounds")?.to_vec();
        let mut hasher = Xxh64Hasher::new(0);
        let mut written = 0u64;

        for rec in &recs {
            let bsize = rec.raw_len as u64;
            if bsize > *remaining_budget {
                return Err(format!(
                    "extraction stopped: max-output limit exceeded while extracting '{}'",
                    entry.path
                ));
            }
            let payload = self.read_raw_block(rec)?;
            let dec = decode_block(rec, &payload)?;
            if dec.len() as u64 > *remaining_budget {
                return Err(format!(
                    "extraction stopped: max-output limit exceeded while extracting '{}'",
                    entry.path
                ));
            }
            writer.write_all(&dec).map_err(|e| format!("write output '{}': {e}", entry.path))?;
            hasher.update(&dec);
            *remaining_budget -= dec.len() as u64;
            written += dec.len() as u64;
        }
        if hasher.finish() != entry.content_xxh64 {
            return Err(format!("entry '{}' content XXH64 mismatch", entry.path));
        }
        Ok(written)
    }
}
