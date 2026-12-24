// Tipiti v1 indexed binary container (reads legacy TARL v1 too).
use crate::checksum::{Xxh64Hasher, crc32c, xxh64};
use crate::columnar;
use crate::dedup::DedupRef;
use crate::log_template;
use crate::raw16_codec::{self, Raw16Mode};
use crate::router::{self, ContentKind};
use crate::tensor_codec;
use crate::tensor_parse::TensorDtype;
use crate::zstd_ffi;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const HEADER_MAGIC: &[u8; 6] = b"TPTI\x00\x01";
pub const LEGACY_HEADER_MAGIC: &[u8; 6] = b"TARL\x00\x01";
pub const FOOTER_MAGIC: &[u8; 4] = b"ITPT";
pub const LEGACY_FOOTER_MAGIC: &[u8; 4] = b"LRAT";
pub const HEADER_SIZE: usize = 64;
pub const BLOCK_HDR_SIZE: usize = 20;
pub const FOOTER_SIZE: usize = 32;
pub const FORMAT_VERSION: u16 = 1;
pub const DEFAULT_BLOCK_SIZE: usize = 1024 * 1024;

pub const ALGO_STORE: u8 = 0;
pub const ALGO_ZSTD: u8 = 1;
pub const ALGO_MULTIPLANE: u8 = 2;

pub const TRANSFORM_NONE: u8 = 0;
pub const TRANSFORM_ONTOLOGY_COLUMNAR: u8 = 3;
pub const TRANSFORM_RAW16_MEDIA: u8 = 4;
pub const TRANSFORM_TENSOR_AUTO: u8 = 7;
pub const TRANSFORM_LOG_TEMPLATE_COL: u8 = 8;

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

pub struct EncodedBlock {
    pub raw_len: u32,
    pub payload: Vec<u8>,
    pub xxh64: u64,
    pub transform_id: u8,
    pub algo_id: u8,
}

/// Encodes one independent block using content-type routing, entropy bypass, and MDL gate.
pub fn encode_block_framed(kind: ContentKind, raw: &[u8], zstd_level: i32) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "block exceeds 4 GiB")?;
    if kind == ContentKind::PreCompressed
        || (kind == ContentKind::Binary
            && raw.len() >= 4096
            && router::shannon_entropy(&raw[..4096]) > tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD)
    {
        return Ok(EncodedBlock {
            raw_len,
            payload: raw.to_vec(),
            xxh64: xxh64(raw, 0),
            transform_id: TRANSFORM_NONE,
            algo_id: ALGO_STORE,
        });
    }

    let mut best_payload: Option<Vec<u8>> = None;
    let mut best_t = TRANSFORM_NONE;
    let mut best_a = ALGO_STORE;
    let mut best_len = raw.len();

    if kind == ContentKind::CloudLog
        && let Some(log_env) = log_template::encode_logs(raw, zstd_level)
        && log_env.len() < best_len
    {
        best_len = log_env.len();
        best_payload = Some(log_env);
        best_t = TRANSFORM_LOG_TEMPLATE_COL;
        best_a = ALGO_MULTIPLANE;
    }

    if kind == ContentKind::StructuredNdjson
        && let Some(col) = columnar::encode_ndjson(raw)
        && let Ok(zcol) = zstd_ffi::compress(&col, zstd_level)
        && zcol.len() + 4 < best_len
    {
        let mut framed = Vec::with_capacity(4 + zcol.len());
        framed.extend_from_slice(&(col.len() as u32).to_le_bytes());
        framed.extend_from_slice(&zcol);
        best_len = framed.len();
        best_payload = Some(framed);
        best_t = TRANSFORM_ONTOLOGY_COLUMNAR;
        best_a = ALGO_ZSTD;
    }

    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
        && zraw.len() < best_len
    {
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }

    let payload = best_payload.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a })
}

/// Encodes one tensor block using multi-plane auto-dispatch, entropy bypass, and MDL gate.
pub fn encode_tensor_block_framed(dtype: TensorDtype, raw: &[u8], zstd_level: i32) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "block exceeds 4 GiB")?;
    let is_generic = matches!(
        dtype,
        TensorDtype::I16 | TensorDtype::U16 | TensorDtype::I32 | TensorDtype::U32
            | TensorDtype::I64 | TensorDtype::U64 | TensorDtype::F64
    );
    let mp = tensor_codec::encode_tensor_payload(dtype, raw, zstd_level);
    if let Some(env) = mp {
        let try_raw = is_generic
            && env.len() * 100 > raw.len() * 92
            && raw.len() >= 4096
            && router::shannon_entropy(&raw[..4096]) <= tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD;
        if try_raw
            && let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
            && zraw.len() < env.len()
        {
            let h = xxh64(&zraw, 0);
            return Ok(EncodedBlock { raw_len, payload: zraw, xxh64: h, transform_id: TRANSFORM_NONE, algo_id: ALGO_ZSTD });
        }
        let h = xxh64(&env, 0);
        return Ok(EncodedBlock { raw_len, payload: env, xxh64: h, transform_id: TRANSFORM_TENSOR_AUTO, algo_id: ALGO_MULTIPLANE });
    }
    if raw.len() >= 4096 && router::shannon_entropy(&raw[..4096]) > tensor_codec::PLANE_ENTROPY_STORE_THRESHOLD {
        return Ok(EncodedBlock { raw_len, payload: raw.to_vec(), xxh64: xxh64(raw, 0), transform_id: TRANSFORM_NONE, algo_id: ALGO_STORE });
    }
    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
        && zraw.len() < raw.len()
    {
        let h = xxh64(&zraw, 0);
        return Ok(EncodedBlock { raw_len, payload: zraw, xxh64: h, transform_id: TRANSFORM_NONE, algo_id: ALGO_ZSTD });
    }
    Ok(EncodedBlock { raw_len, payload: raw.to_vec(), xxh64: xxh64(raw, 0), transform_id: TRANSFORM_NONE, algo_id: ALGO_STORE })
}

/// Encodes one 16-bit raw image frame or strip with Zero-Regret MDL against raw zstd.
pub fn encode_raw16_block_framed(
    mode: Raw16Mode,
    w: u32,
    h: u32,
    hdr_prefix: &[u8],
    pixels: &[u8],
    zstd_level: i32,
) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(hdr_prefix.len() + pixels.len()).map_err(|_| "block exceeds 4 GiB")?;
    let mut best_payload = raw16_codec::encode_raw16_frame(mode, w, h, hdr_prefix, pixels, zstd_level);
    let mut best_t = if best_payload.is_some() { TRANSFORM_RAW16_MEDIA } else { TRANSFORM_NONE };
    let mut best_a = if best_payload.is_some() { ALGO_MULTIPLANE } else { ALGO_STORE };
    let mut best_len = best_payload.as_ref().map(|p| p.len()).unwrap_or(raw_len as usize);

    let full = if hdr_prefix.is_empty() {
        None
    } else {
        let mut f = Vec::with_capacity(raw_len as usize);
        f.extend_from_slice(hdr_prefix);
        f.extend_from_slice(pixels);
        Some(f)
    };
    let raw_slice = full.as_deref().unwrap_or(pixels);
    if let Ok(zraw) = zstd_ffi::compress(raw_slice, zstd_level)
        && zraw.len() < best_len
    {
        best_len = zraw.len();
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }
    let _ = best_len;
    let payload = best_payload.unwrap_or_else(|| raw_slice.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock { raw_len, payload, xxh64: h, transform_id: best_t, algo_id: best_a })
}

/// Decodes and verifies a single block payload against its stored XXH64.
pub fn decode_block(rec: &BlockRecord, payload: &[u8]) -> Result<Vec<u8>, String> {
    let actual = xxh64(payload, 0);
    if actual != rec.xxh64 {
        return Err(format!(
            "block XXH64 mismatch at offset {}: got {:016x}, expected {:016x}",
            rec.offset, actual, rec.xxh64
        ));
    }
    match rec.algo_id {
        ALGO_STORE => Ok(payload.to_vec()),
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_TENSOR_AUTO => {
            tensor_codec::decode_tensor_payload(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_LOG_TEMPLATE_COL => {
            log_template::decode_logs(payload, rec.raw_len as usize)
        }
        ALGO_MULTIPLANE if rec.transform_id == TRANSFORM_RAW16_MEDIA => {
            raw16_codec::decode_raw16_frame(payload, rec.raw_len as usize)
        }
        ALGO_ZSTD if rec.transform_id == TRANSFORM_NONE => {
            zstd_ffi::decompress(payload, rec.raw_len as usize)
        }
        ALGO_ZSTD => {
            if payload.len() < 4 {
                return Err("truncated transformed payload".into());
            }
            let stage_len = u32::from_le_bytes(payload[0..4].try_into().unwrap()) as usize;
            let stage = zstd_ffi::decompress(&payload[4..], stage_len)?;
            match rec.transform_id {
                TRANSFORM_ONTOLOGY_COLUMNAR => columnar::decode_ndjson(&stage),
                other => Err(format!("unsupported transform_id {other}")),
            }
        }
        other => Err(format!("unsupported block algo_id {other}")),
    }
}

pub struct ArchiveWriter {
    file: File,
    cursor: u64,
    pub blocks: Vec<BlockRecord>,
    entries: Vec<ArchiveEntry>,
}

impl ArchiveWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        let mut file = File::create(path).map_err(|e| format!("create archive: {e}"))?;
        let mut hdr = [0u8; HEADER_SIZE];
        hdr[0..6].copy_from_slice(HEADER_MAGIC);
        hdr[8] = 20;
        hdr[9] = ALGO_ZSTD;
        let now_ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        hdr[12..20].copy_from_slice(&now_ns.to_le_bytes());
        let hcrc = crc32c(&hdr[0..20]);
        hdr[20..24].copy_from_slice(&hcrc.to_le_bytes());
        file.write_all(&hdr).map_err(|e| format!("write header: {e}"))?;
        Ok(Self { file, cursor: HEADER_SIZE as u64, blocks: Vec::new(), entries: Vec::new() })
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
        let comp_len = blk.payload.len() as u32;
        let mut bh = [0u8; BLOCK_HDR_SIZE];
        bh[0..4].copy_from_slice(&blk.raw_len.to_le_bytes());
        bh[4..8].copy_from_slice(&comp_len.to_le_bytes());
        bh[8..16].copy_from_slice(&blk.xxh64.to_le_bytes());
        bh[16] = blk.transform_id;
        bh[17] = blk.algo_id;
        self.file.write_all(&bh).map_err(|e| format!("write block header: {e}"))?;
        self.file.write_all(&blk.payload).map_err(|e| format!("write block payload: {e}"))?;
        let rec = BlockRecord {
            offset: self.cursor + BLOCK_HDR_SIZE as u64,
            raw_len: blk.raw_len,
            comp_len,
            xxh64: blk.xxh64,
            transform_id: blk.transform_id,
            algo_id: blk.algo_id,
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
    file: File,
    pub blocks: Vec<BlockRecord>,
    pub entries: Vec<ArchiveEntry>,
}

impl ArchiveReader {
    /// Opens a Tipiti v1 (or legacy TARL v1) archive reading only header, footer, and index.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| format!("open archive: {e}"))?;
        let total = file.metadata().map_err(|e| format!("stat archive: {e}"))?.len();
        if total < (HEADER_SIZE + FOOTER_SIZE) as u64 {
            return Err("archive too small for Tipiti v1".into());
        }

        let mut hdr = [0u8; HEADER_SIZE];
        file.read_exact(&mut hdr).map_err(|e| format!("read header: {e}"))?;
        let h_ok = &hdr[0..6] == HEADER_MAGIC || &hdr[0..6] == LEGACY_HEADER_MAGIC;
        if !h_ok {
            return Err("invalid Tipiti v1 header magic".into());
        }
        let expected_hcrc = u32::from_le_bytes(hdr[20..24].try_into().unwrap());
        if crc32c(&hdr[0..20]) != expected_hcrc {
            return Err("Tipiti v1 header CRC32C mismatch".into());
        }

        file.seek(SeekFrom::End(-(FOOTER_SIZE as i64))).map_err(|e| format!("seek footer: {e}"))?;
        let mut ftr = [0u8; FOOTER_SIZE];
        file.read_exact(&mut ftr).map_err(|e| format!("read footer: {e}"))?;
        let is_new = &hdr[0..6] == HEADER_MAGIC && &ftr[28..32] == FOOTER_MAGIC;
        let is_leg = &hdr[0..6] == LEGACY_HEADER_MAGIC && &ftr[28..32] == LEGACY_FOOTER_MAGIC;
        if !is_new && !is_leg {
            return Err("invalid Tipiti v1 footer magic".into());
        }
        let version = u16::from_le_bytes(ftr[24..26].try_into().unwrap());
        if version != FORMAT_VERSION {
            return Err(format!("unsupported Tipiti format version {version}"));
        }
        let index_offset = u64::from_le_bytes(ftr[0..8].try_into().unwrap());
        let index_size = u64::from_le_bytes(ftr[8..16].try_into().unwrap());
        let entry_count = u32::from_le_bytes(ftr[16..20].try_into().unwrap()) as usize;
        let expected_icrc = u32::from_le_bytes(ftr[20..24].try_into().unwrap());
        if index_offset + index_size + FOOTER_SIZE as u64 != total {
            return Err("corrupt archive footer offsets".into());
        }
        file.seek(SeekFrom::Start(index_offset)).map_err(|e| format!("seek index: {e}"))?;
        let mut idx = vec![0u8; index_size as usize];
        file.read_exact(&mut idx).map_err(|e| format!("read index: {e}"))?;
        if crc32c(&idx) != expected_icrc {
            return Err("Tipiti v1 index CRC32C mismatch".into());
        }

        let mut p = 0usize;
        if p + 4 > idx.len() {
            return Err("truncated block count".into());
        }
        let bcount = u32::from_le_bytes(idx[p..p + 4].try_into().unwrap()) as usize;
        p += 4;
        let mut blocks = Vec::with_capacity(bcount);
        for _ in 0..bcount {
            if p + 28 > idx.len() {
                return Err("truncated block record".into());
            }
            blocks.push(BlockRecord {
                offset: u64::from_le_bytes(idx[p..p + 8].try_into().unwrap()),
                raw_len: u32::from_le_bytes(idx[p + 8..p + 12].try_into().unwrap()),
                comp_len: u32::from_le_bytes(idx[p + 12..p + 16].try_into().unwrap()),
                xxh64: u64::from_le_bytes(idx[p + 16..p + 24].try_into().unwrap()),
                transform_id: idx[p + 24],
                algo_id: idx[p + 25],
            });
            p += 28;
        }

        let entry_rec_size = 48usize;
        let pool_len_off = p + entry_count * entry_rec_size;
        if pool_len_off + 4 > idx.len() {
            return Err("truncated entry table".into());
        }
        let pool_len = u32::from_le_bytes(idx[pool_len_off..pool_len_off + 4].try_into().unwrap()) as usize;
        let pool_start = pool_len_off + 4;
        if pool_start + pool_len > idx.len() {
            return Err("truncated path pool".into());
        }
        let pool = &idx[pool_start..pool_start + pool_len];

        let mut entries = Vec::with_capacity(entry_count);
        for _ in 0..entry_count {
            let po = u32::from_le_bytes(idx[p..p + 4].try_into().unwrap()) as usize;
            let pl = u32::from_le_bytes(idx[p + 4..p + 8].try_into().unwrap()) as usize;
            let mode = u32::from_le_bytes(idx[p + 8..p + 12].try_into().unwrap());
            let mtime_ns = i64::from_le_bytes(idx[p + 12..p + 20].try_into().unwrap());
            let raw_size = u64::from_le_bytes(idx[p + 20..p + 28].try_into().unwrap());
            let content_xxh64 = u64::from_le_bytes(idx[p + 28..p + 36].try_into().unwrap());
            let first_block_idx = u32::from_le_bytes(idx[p + 36..p + 40].try_into().unwrap());
            let block_count = u32::from_le_bytes(idx[p + 40..p + 44].try_into().unwrap());
            let transform_id = idx[p + 44];
            let algo_id = idx[p + 45];
            p += entry_rec_size;
            if po + pl > pool.len() {
                return Err("path offset out of bounds".into());
            }
            let path = std::str::from_utf8(&pool[po..po + pl]).map_err(|e| e.to_string())?.to_string();
            router::validate_entry_path(&path)?;
            entries.push(ArchiveEntry {
                path, mode, mtime_ns, raw_size, content_xxh64,
                first_block_idx, block_count, transform_id, algo_id,
            });
        }
        Ok(Self { file, blocks, entries })
    }

    pub fn read_raw_block(&mut self, rec: &BlockRecord) -> Result<Vec<u8>, String> {
        self.file.seek(SeekFrom::Start(rec.offset)).map_err(|e| format!("seek block: {e}"))?;
        let mut buf = vec![0u8; rec.comp_len as usize];
        self.file.read_exact(&mut buf).map_err(|e| format!("read block: {e}"))?;
        Ok(buf)
    }

    /// Streams one entry block-by-block to `writer`, enforcing `remaining_budget` and XXH64.
    pub fn extract_entry_streaming<W: Write>(
        &mut self,
        entry: &ArchiveEntry,
        writer: &mut W,
        remaining_budget: &mut u64,
    ) -> Result<u64, String> {
        let start = entry.first_block_idx as usize;
        let end = start + entry.block_count as usize;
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
