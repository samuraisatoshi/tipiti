// TARL v1 indexed binary container: 64B header, 20B block frames, index, 32B footer.
use crate::checksum::{crc32c, xxh64};
use crate::columnar;
use crate::router::{self, ContentKind};
use crate::zstd_ffi;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const HEADER_MAGIC: &[u8; 6] = b"TARL\x00\x01";
pub const FOOTER_MAGIC: &[u8; 4] = b"LRAT";
pub const HEADER_SIZE: usize = 64;
pub const BLOCK_HDR_SIZE: usize = 20;
pub const FOOTER_SIZE: usize = 32;
pub const FORMAT_VERSION: u16 = 1;
pub const DEFAULT_BLOCK_SIZE: usize = 1024 * 1024;

pub const ALGO_STORE: u8 = 0;
pub const ALGO_ZSTD: u8 = 1;

pub const TRANSFORM_NONE: u8 = 0;
pub const TRANSFORM_ONTOLOGY_COLUMNAR: u8 = 3;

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

pub struct EncodedBlock {
    pub raw_len: u32,
    pub payload: Vec<u8>,
    pub xxh64: u64,
    pub transform_id: u8,
    pub algo_id: u8,
}

/// Encodes one independent block using content-type routing, entropy bypass, and MDL gate.
pub fn encode_block(kind: ContentKind, raw: &[u8], zstd_level: i32) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "block exceeds 4 GiB")?;

    // Fast entropy bypass for already-compressed media or high-entropy blocks.
    if kind == ContentKind::PreCompressed {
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

    // Candidate 1: ONTOLOGY_COLUMNAR + zstd for flat NDJSON.
    if kind == ContentKind::StructuredNdjson
        && let Some(col) = columnar::encode_ndjson(raw)
        && let Ok(zcol) = zstd_ffi::compress(&col, zstd_level)
        && zcol.len() < best_len
    {
        best_len = zcol.len();
        best_payload = Some(zcol);
        best_t = TRANSFORM_ONTOLOGY_COLUMNAR;
        best_a = ALGO_ZSTD;
    }

    // Candidate 2: raw zstd (Zero-Regret MDL compares against raw and columnar).
    if let Ok(zraw) = zstd_ffi::compress(raw, zstd_level)
        && zraw.len() < best_len
    {
        best_payload = Some(zraw);
        best_t = TRANSFORM_NONE;
        best_a = ALGO_ZSTD;
    }

    let payload = best_payload.unwrap_or_else(|| raw.to_vec());
    let h = xxh64(&payload, 0);
    Ok(EncodedBlock {
        raw_len,
        payload,
        xxh64: h,
        transform_id: best_t,
        algo_id: best_a,
    })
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
    let stage = match rec.algo_id {
        ALGO_STORE => payload.to_vec(),
        ALGO_ZSTD => zstd_ffi::decompress(payload, if rec.transform_id == TRANSFORM_NONE { rec.raw_len as usize } else { return decode_transformed_zstd(rec, payload); })?,
        other => return Err(format!("unsupported block algo_id {other}")),
    };
    if rec.transform_id == TRANSFORM_NONE {
        Ok(stage)
    } else if rec.transform_id == TRANSFORM_ONTOLOGY_COLUMNAR {
        columnar::decode_ndjson(&stage)
    } else {
        Err(format!("unsupported transform_id {}", rec.transform_id))
    }
}

fn decode_transformed_zstd(rec: &BlockRecord, payload: &[u8]) -> Result<Vec<u8>, String> {
    // Store raw columnar length prefix? No: use zstd frame content size or dynamic bound.
    // To stay exact without extra crate, prefix transformed zstd payload with u32 raw_col_len.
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

/// Same as encode_block, but prefixes stage byte length for transformed zstd blocks.
pub fn encode_block_framed(kind: ContentKind, raw: &[u8], zstd_level: i32) -> Result<EncodedBlock, String> {
    let raw_len = u32::try_from(raw.len()).map_err(|_| "block exceeds 4 GiB")?;
    if kind == ContentKind::PreCompressed {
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
    Ok(EncodedBlock {
        raw_len,
        payload,
        xxh64: h,
        transform_id: best_t,
        algo_id: best_a,
    })
}

pub struct ArchiveWriter {
    file: File,
    cursor: u64,
    blocks: Vec<BlockRecord>,
    entries: Vec<ArchiveEntry>,
}

impl ArchiveWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        let mut file = File::create(path).map_err(|e| format!("create archive: {e}"))?;
        let mut hdr = [0u8; HEADER_SIZE];
        hdr[0..6].copy_from_slice(HEADER_MAGIC);
        hdr[8] = 20; // 2^20 = 1 MiB default block size
        hdr[9] = ALGO_ZSTD;
        let now_ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0);
        hdr[12..20].copy_from_slice(&now_ns.to_le_bytes());
        let hcrc = crc32c(&hdr[0..20]);
        hdr[20..24].copy_from_slice(&hcrc.to_le_bytes());
        file.write_all(&hdr).map_err(|e| format!("write header: {e}"))?;
        Ok(Self {
            file,
            cursor: HEADER_SIZE as u64,
            blocks: Vec::new(),
            entries: Vec::new(),
        })
    }

    pub fn add_entry_blocks(
        &mut self,
        entry_path: String,
        mode: u32,
        mtime_ns: i64,
        raw_size: u64,
        content_hash: u64,
        encoded_blocks: Vec<EncodedBlock>,
    ) -> Result<(), String> {
        router::validate_entry_path(&entry_path)?;
        let first_block_idx = self.blocks.len() as u32;
        let block_count = encoded_blocks.len() as u32;
        let first_t = encoded_blocks.first().map(|b| b.transform_id).unwrap_or(TRANSFORM_NONE);
        let first_a = encoded_blocks.first().map(|b| b.algo_id).unwrap_or(ALGO_STORE);

        for blk in encoded_blocks {
            let comp_len = blk.payload.len() as u32;
            let mut bh = [0u8; BLOCK_HDR_SIZE];
            bh[0..4].copy_from_slice(&blk.raw_len.to_le_bytes());
            bh[4..8].copy_from_slice(&comp_len.to_le_bytes());
            bh[8..16].copy_from_slice(&blk.xxh64.to_le_bytes());
            bh[16] = blk.transform_id;
            bh[17] = blk.algo_id;
            self.file.write_all(&bh).map_err(|e| format!("write block header: {e}"))?;
            self.file.write_all(&blk.payload).map_err(|e| format!("write block payload: {e}"))?;
            self.blocks.push(BlockRecord {
                offset: self.cursor + BLOCK_HDR_SIZE as u64,
                raw_len: blk.raw_len,
                comp_len,
                xxh64: blk.xxh64,
                transform_id: blk.transform_id,
                algo_id: blk.algo_id,
            });
            self.cursor += BLOCK_HDR_SIZE as u64 + comp_len as u64;
        }

        self.entries.push(ArchiveEntry {
            path: entry_path,
            mode,
            mtime_ns,
            raw_size,
            content_xxh64: content_hash,
            first_block_idx,
            block_count,
            transform_id: first_t,
            algo_id: first_a,
        });
        Ok(())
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
    /// Opens a TARL v1 archive reading only header, footer, and central index.
    pub fn open(path: &Path) -> Result<Self, String> {
        let mut file = File::open(path).map_err(|e| format!("open archive: {e}"))?;
        let total = file.metadata().map_err(|e| format!("stat archive: {e}"))?.len();
        if total < (HEADER_SIZE + FOOTER_SIZE) as u64 {
            return Err("archive too small for TARL v1".into());
        }

        let mut hdr = [0u8; HEADER_SIZE];
        file.read_exact(&mut hdr).map_err(|e| format!("read header: {e}"))?;
        if &hdr[0..6] != HEADER_MAGIC {
            return Err("invalid TARL v1 header magic".into());
        }
        let expected_hcrc = u32::from_le_bytes(hdr[20..24].try_into().unwrap());
        if crc32c(&hdr[0..20]) != expected_hcrc {
            return Err("TARL v1 header CRC32C mismatch".into());
        }

        file.seek(SeekFrom::End(-(FOOTER_SIZE as i64))).map_err(|e| format!("seek footer: {e}"))?;
        let mut ftr = [0u8; FOOTER_SIZE];
        file.read_exact(&mut ftr).map_err(|e| format!("read footer: {e}"))?;
        if &ftr[28..32] != FOOTER_MAGIC {
            return Err("invalid TARL v1 footer magic".into());
        }
        let version = u16::from_le_bytes(ftr[24..26].try_into().unwrap());
        if version != FORMAT_VERSION {
            return Err(format!("unsupported TARL format version {version}"));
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
            return Err("TARL v1 index CRC32C mismatch".into());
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
                path,
                mode,
                mtime_ns,
                raw_size,
                content_xxh64,
                first_block_idx,
                block_count,
                transform_id,
                algo_id,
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

    pub fn extract_entry(&mut self, entry: &ArchiveEntry) -> Result<Vec<u8>, String> {
        let mut out = Vec::with_capacity(entry.raw_size as usize);
        let start = entry.first_block_idx as usize;
        let end = start + entry.block_count as usize;
        let recs: Vec<BlockRecord> = self.blocks.get(start..end).ok_or("block range out of bounds")?.to_vec();
        for rec in &recs {
            let payload = self.read_raw_block(rec)?;
            let dec = decode_block(rec, &payload)?;
            out.extend_from_slice(&dec);
        }
        let actual_h = xxh64(&out, 0);
        if actual_h != entry.content_xxh64 {
            return Err(format!("entry '{}' content XXH64 mismatch", entry.path));
        }
        Ok(out)
    }
}
