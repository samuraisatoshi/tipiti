// TIDX v1 sidecar search index: inverted index + split-block Bloom + zone maps + TPQE v1 parity.
use crate::checksum::crc32c;
use crate::format::{ArchiveReader, BlockRecord, decode_block};
use crate::format_crypto::{ArchiveCipher, ArchiveFingerprint, rd_i64, rd_u16, rd_u32, rd_u64};
use crate::search_bloom::SplitBlockBloom;
use crate::search_tokenize::{IndexDocKind, extract_block_tokens};
use crate::zstd_ffi;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::thread;

pub const IDX_MAGIC: &[u8; 6] = b"TIDX\x00\x01";
pub const IDX_HEADER_SIZE: usize = 64;
pub const IDX_FORMAT_VERSION: u16 = 1;
pub const FLAG_IDX_ENCRYPTED: u16 = 0x0001;
pub const FLAG_IDX_ZSTD: u16 = 0x0002;
const MAX_INVERTED_TERMS: usize = 65_536;
const MAX_KEY_CARDINALITY: usize = 256;
pub const DEFAULT_MAX_IDX_BYTES: usize = 256 * 1024 * 1024;
pub const DEFAULT_MAX_IDX_RAW_BYTES: usize = 512 * 1024 * 1024;
const DEFAULT_MAX_IDX_BLOCKS: usize = 2_000_000;
const DEFAULT_MAX_IDX_FIELDS: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchIndexHeader {
    pub flags: u16,
    pub fingerprint: ArchiveFingerprint,
    pub indexed_block_count: u32,
    pub payload_raw_len: u32,
    pub payload_stored_len: u32,
    pub payload_crc32c: u32,
}

impl SearchIndexHeader {
    pub fn is_encrypted(&self) -> bool { (self.flags & FLAG_IDX_ENCRYPTED) != 0 }

    pub fn encode(&self) -> [u8; IDX_HEADER_SIZE] {
        let mut h = [0u8; IDX_HEADER_SIZE];
        h[0..6].copy_from_slice(IDX_MAGIC);
        h[6..8].copy_from_slice(&self.flags.to_le_bytes());
        h[8..10].copy_from_slice(&IDX_FORMAT_VERSION.to_le_bytes());
        h[12..20].copy_from_slice(&self.fingerprint.file_len.to_le_bytes());
        h[20..24].copy_from_slice(&self.fingerprint.header_crc32c.to_le_bytes());
        h[24..28].copy_from_slice(&self.fingerprint.index_crc32c.to_le_bytes());
        h[28..32].copy_from_slice(&self.fingerprint.block_count.to_le_bytes());
        h[32..36].copy_from_slice(&self.fingerprint.entry_count.to_le_bytes());
        h[36..40].copy_from_slice(&self.indexed_block_count.to_le_bytes());
        h[40..44].copy_from_slice(&self.payload_raw_len.to_le_bytes());
        h[44..48].copy_from_slice(&self.payload_stored_len.to_le_bytes());
        h[48..52].copy_from_slice(&self.payload_crc32c.to_le_bytes());
        let hcrc = crc32c(&h[0..60]);
        h[60..64].copy_from_slice(&hcrc.to_le_bytes());
        h
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() < IDX_HEADER_SIZE { return Err("truncated TIDX header".into()); }
        let h = &bytes[..IDX_HEADER_SIZE];
        if &h[0..6] != IDX_MAGIC { return Err("invalid TIDX magic".into()); }
        if crc32c(&h[0..60]) != rd_u32(h, 60)? { return Err("TIDX header CRC32C mismatch".into()); }
        let flags = rd_u16(h, 6)?;
        if (flags & !(FLAG_IDX_ENCRYPTED | FLAG_IDX_ZSTD)) != 0 {
            return Err(format!("unsupported TIDX flags 0x{flags:04x}"));
        }
        let ver = rd_u16(h, 8)?;
        if ver != IDX_FORMAT_VERSION { return Err(format!("unsupported TIDX version {ver}")); }
        if h[10..12] != [0, 0] || h[52..60].iter().any(|&b| b != 0) {
            return Err("non-zero reserved bytes in TIDX header".into());
        }
        let fp = ArchiveFingerprint {
            file_len: rd_u64(h, 12)?,
            header_crc32c: rd_u32(h, 20)?,
            index_crc32c: rd_u32(h, 24)?,
            block_count: rd_u32(h, 28)?,
            entry_count: rd_u32(h, 32)?,
            encrypted: (flags & FLAG_IDX_ENCRYPTED) != 0,
        };
        Ok(Self {
            flags,
            fingerprint: fp,
            indexed_block_count: rd_u32(h, 36)?,
            payload_raw_len: rd_u32(h, 40)?,
            payload_stored_len: rd_u32(h, 44)?,
            payload_crc32c: rd_u32(h, 48)?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct IndexedBlockMeta {
    pub block_idx: u32,
    pub entry_idx: u32,
    pub doc_kind: IndexDocKind,
    pub ts_range: Option<(i64, i64)>,
    pub zones: Vec<(u32, i64, i64)>,
    pub bloom: SplitBlockBloom,
}

#[derive(Debug, Clone)]
pub struct SearchIndex {
    pub fingerprint: ArchiveFingerprint,
    pub field_names: Vec<String>,
    pub field_ids: HashMap<String, u32>,
    pub blocks: Vec<IndexedBlockMeta>,
    pub block_pos: HashMap<u32, usize>,
    pub inverted: BTreeMap<String, Vec<u32>>,
    pub exhaustive_keys: BTreeSet<String>,
}

fn write_str(out: &mut Vec<u8>, s: &str) -> Result<(), String> {
    let len = u16::try_from(s.len()).map_err(|_| "TIDX string exceeds u16 length")?;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

fn read_str(buf: &[u8], pos: &mut usize) -> Result<String, String> {
    let len = rd_u16(buf, *pos)? as usize;
    *pos += 2;
    let end = pos.checked_add(len).ok_or("TIDX string offset overflow")?;
    let s = buf.get(*pos..end).ok_or("truncated TIDX string")?;
    *pos = end;
    std::str::from_utf8(s).map(|v| v.to_string()).map_err(|_| "invalid UTF-8 in TIDX".into())
}

fn term_key_namespace(term: &str) -> Option<&str> {
    if term.starts_with("k:") { return Some("k:"); }
    term.split_once('=').map(|(k, _)| k)
}

impl SearchIndex {
    /// Serializes and compresses the index, enforcing AEAD encryption when archive is encrypted.
    pub fn to_bytes(&self, cipher: Option<&dyn ArchiveCipher>) -> Result<Vec<u8>, String> {
        if self.fingerprint.encrypted && cipher.is_none() {
            return Err("refusing to write plaintext .tipiti.idx for encrypted archive".into());
        }
        let mut raw = Vec::new();
        raw.extend_from_slice(&(self.field_names.len() as u32).to_le_bytes());
        for f in &self.field_names { write_str(&mut raw, f)?; }
        raw.extend_from_slice(&(self.exhaustive_keys.len() as u32).to_le_bytes());
        for k in &self.exhaustive_keys { write_str(&mut raw, k)?; }
        raw.extend_from_slice(&(self.blocks.len() as u32).to_le_bytes());
        for b in &self.blocks {
            raw.extend_from_slice(&b.block_idx.to_le_bytes());
            raw.extend_from_slice(&b.entry_idx.to_le_bytes());
            raw.push(b.doc_kind as u8);
            match b.ts_range {
                Some((mn, mx)) => {
                    raw.push(1);
                    raw.extend_from_slice(&mn.to_le_bytes());
                    raw.extend_from_slice(&mx.to_le_bytes());
                }
                None => raw.push(0),
            }
            raw.extend_from_slice(&(b.zones.len() as u16).to_le_bytes());
            for &(fid, mn, mx) in &b.zones {
                raw.extend_from_slice(&fid.to_le_bytes());
                raw.extend_from_slice(&mn.to_le_bytes());
                raw.extend_from_slice(&mx.to_le_bytes());
            }
            raw.extend_from_slice(&(b.bloom.len_bytes() as u32).to_le_bytes());
            raw.extend_from_slice(b.bloom.as_bytes());
        }
        raw.extend_from_slice(&(self.inverted.len() as u32).to_le_bytes());
        for (term, list) in &self.inverted {
            write_str(&mut raw, term)?;
            raw.extend_from_slice(&(list.len() as u32).to_le_bytes());
            let mut prev = 0u32;
            for &bi in list {
                let d = bi.saturating_sub(prev);
                raw.extend_from_slice(&d.to_le_bytes());
                prev = bi;
            }
        }
        let raw_len = u32::try_from(raw.len()).map_err(|_| "TIDX payload exceeds 4 GiB")?;
        let mut flags = 0u16;
        let mut payload = if let Ok(c) = zstd_ffi::compress(&raw, 6) {
            if c.len() < raw.len() { flags |= FLAG_IDX_ZSTD; c } else { raw }
        } else {
            raw
        };
        let mut hdr = SearchIndexHeader {
            flags,
            fingerprint: self.fingerprint,
            indexed_block_count: self.blocks.len() as u32,
            payload_raw_len: raw_len,
            payload_stored_len: 0,
            payload_crc32c: 0,
        };
        if self.fingerprint.encrypted {
            hdr.flags |= FLAG_IDX_ENCRYPTED;
            let c = cipher.ok_or("missing cipher for encrypted sidecar")?;
            let aad_hdr = hdr.encode();
            payload = c.encrypt_sidecar(&aad_hdr[..44], &payload)?;
        }
        let stored_len = u32::try_from(payload.len()).map_err(|_| "TIDX stored payload too large")?;
        hdr.payload_stored_len = stored_len;
        hdr.payload_crc32c = crc32c(&payload);
        let mut out = Vec::with_capacity(IDX_HEADER_SIZE + payload.len());
        out.extend_from_slice(&hdr.encode());
        out.extend_from_slice(&payload);
        Ok(out)
    }

    /// Parses and validates a TIDX sidecar with fail-closed drift and encryption checks.
    pub fn from_bytes(
        bytes: &[u8],
        expected: &ArchiveFingerprint,
        cipher: Option<&dyn ArchiveCipher>,
    ) -> Result<Self, String> {
        if bytes.len() > DEFAULT_MAX_IDX_BYTES {
            return Err("TIDX sidecar exceeds safety size limit".into());
        }
        let hdr = SearchIndexHeader::parse(bytes)?;
        if hdr.is_encrypted() != expected.encrypted {
            return Err(format!(
                "sidecar encryption mismatch: archive encrypted={}, index encrypted={}",
                expected.encrypted, hdr.is_encrypted()
            ));
        }
        if hdr.fingerprint != *expected {
            return Err(
                "sidecar index drift detected: archive fingerprint mismatch (rebuild with `tipiti index build`)".into(),
            );
        }
        let stored_end = IDX_HEADER_SIZE
            .checked_add(hdr.payload_stored_len as usize)
            .ok_or("TIDX payload length overflow")?;
        if stored_end != bytes.len() {
            return Err("TIDX file length does not match header payload size".into());
        }
        let payload_slice = &bytes[IDX_HEADER_SIZE..stored_end];
        if crc32c(payload_slice) != hdr.payload_crc32c {
            return Err("TIDX payload CRC32C mismatch".into());
        }
        let mut plain = if hdr.is_encrypted() {
            let c = cipher.ok_or("encrypted .tipiti.idx requires archive credentials")?;
            let aad_hdr = SearchIndexHeader {
                flags: hdr.flags,
                fingerprint: hdr.fingerprint,
                indexed_block_count: hdr.indexed_block_count,
                payload_raw_len: hdr.payload_raw_len,
                payload_stored_len: 0,
                payload_crc32c: 0,
            }.encode();
            c.decrypt_sidecar(&aad_hdr[..44], payload_slice)?
        } else {
            payload_slice.to_vec()
        };
        if (hdr.flags & FLAG_IDX_ZSTD) != 0 {
            if hdr.payload_raw_len as usize > DEFAULT_MAX_IDX_RAW_BYTES {
                return Err("TIDX raw payload exceeds safety limit".into());
            }
            plain = zstd_ffi::decompress(&plain, hdr.payload_raw_len as usize)?;
        }
        if plain.len() != hdr.payload_raw_len as usize {
            return Err("TIDX decompressed length mismatch".into());
        }
        Self::decode_payload(&plain, *expected)
    }

    fn decode_payload(buf: &[u8], fp: ArchiveFingerprint) -> Result<Self, String> {
        let mut p = 0usize;
        let nf = rd_u32(buf, p)? as usize;
        p += 4;
        if nf > DEFAULT_MAX_IDX_FIELDS { return Err("TIDX field count exceeds limit".into()); }
        let mut field_names = Vec::with_capacity(nf);
        let mut field_ids = HashMap::with_capacity(nf);
        for i in 0..nf {
            let name = read_str(buf, &mut p)?;
            field_ids.insert(name.clone(), i as u32);
            field_names.push(name);
        }
        let nek = rd_u32(buf, p)? as usize;
        p += 4;
        if nek > DEFAULT_MAX_IDX_FIELDS { return Err("TIDX exhaustive key count exceeds limit".into()); }
        let mut exhaustive_keys = BTreeSet::new();
        for _ in 0..nek { exhaustive_keys.insert(read_str(buf, &mut p)?); }

        let nb = rd_u32(buf, p)? as usize;
        p += 4;
        if nb > DEFAULT_MAX_IDX_BLOCKS { return Err("TIDX block count exceeds limit".into()); }
        let mut blocks = Vec::with_capacity(nb);
        let mut block_pos = HashMap::with_capacity(nb);
        for idx in 0..nb {
            let block_idx = rd_u32(buf, p)?;
            let entry_idx = rd_u32(buf, p + 4)?;
            let dk = IndexDocKind::from_u8(*buf.get(p + 8).ok_or("truncated TIDX doc kind")?)?;
            p += 9;
            let has_ts = *buf.get(p).ok_or("truncated TIDX ts flag")?;
            p += 1;
            let ts_range = if has_ts == 1 {
                let mn = rd_i64(buf, p)?;
                let mx = rd_i64(buf, p + 8)?;
                p += 16;
                Some((mn, mx))
            } else if has_ts == 0 { None } else {
                return Err("invalid TIDX ts flag".into());
            };
            let nz = rd_u16(buf, p)? as usize;
            p += 2;
            let mut zones = Vec::with_capacity(nz);
            for _ in 0..nz {
                let fid = rd_u32(buf, p)?;
                let mn = rd_i64(buf, p + 4)?;
                let mx = rd_i64(buf, p + 12)?;
                p += 20;
                if fid as usize >= nf { return Err("TIDX zone field id out of range".into()); }
                zones.push((fid, mn, mx));
            }
            let blen = rd_u32(buf, p)? as usize;
            p += 4;
            let bend = p.checked_add(blen).ok_or("TIDX bloom offset overflow")?;
            let bbytes = buf.get(p..bend).ok_or("truncated TIDX bloom")?.to_vec();
            p = bend;
            let bloom = SplitBlockBloom::from_bytes(bbytes)?;
            block_pos.insert(block_idx, idx);
            blocks.push(IndexedBlockMeta { block_idx, entry_idx, doc_kind: dk, ts_range, zones, bloom });
        }
        let ninv = rd_u32(buf, p)? as usize;
        p += 4;
        if ninv > MAX_INVERTED_TERMS { return Err("TIDX inverted term count exceeds limit".into()); }
        let mut inverted = BTreeMap::new();
        for _ in 0..ninv {
            let term = read_str(buf, &mut p)?;
            let count = rd_u32(buf, p)? as usize;
            p += 4;
            if count > nb { return Err("TIDX posting list exceeds indexed blocks".into()); }
            let mut list = Vec::with_capacity(count);
            let mut cur = 0u32;
            for _ in 0..count {
                cur = cur.checked_add(rd_u32(buf, p)?).ok_or("TIDX posting overflow")?;
                p += 4;
                list.push(cur);
            }
            inverted.insert(term, list);
        }
        if p != buf.len() { return Err("trailing bytes in TIDX payload".into()); }
        Ok(Self { fingerprint: fp, field_names, field_ids, blocks, block_pos, inverted, exhaustive_keys })
    }
}

struct BuiltBlock {
    meta: IndexedBlockMeta,
    inv_terms: Vec<String>,
    inv_overflow_keys: HashSet<String>,
    inv_overflowed_all: bool,
    zones_named: Vec<(String, i64, i64)>,
}

fn build_one_block(
    reader: &ArchiveReader,
    block_idx: u32,
    entry_idx: u32,
    path: &str,
    rec: &BlockRecord,
) -> Result<Option<BuiltBlock>, String> {
    let raw_payload = reader.read_raw_block_at(rec)?;
    let plain = decode_block(rec, &raw_payload)?;
    let Some(bt) = extract_block_tokens(path, &plain) else { return Ok(None); };
    let bloom = if bt.bloom_overflowed {
        SplitBlockBloom::new_allow_all()
    } else {
        let mut bf = SplitBlockBloom::new(bt.bloom_tokens.len().max(16));
        for tok in &bt.bloom_tokens { bf.insert(tok.as_bytes()); }
        bf
    };
    let ts_range = bt.ts_min_ms.zip(bt.ts_max_ms);
    let zones_named: Vec<(String, i64, i64)> = bt.numeric_zones
        .into_iter().map(|(k, (mn, mx))| (k, mn, mx)).collect();
    let inv_terms: Vec<String> = bt.inv_terms.into_iter().collect();
    Ok(Some(BuiltBlock {
        meta: IndexedBlockMeta { block_idx, entry_idx, doc_kind: bt.doc_kind, ts_range, zones: Vec::new(), bloom },
        inv_terms,
        inv_overflow_keys: bt.inv_overflow_keys,
        inv_overflowed_all: bt.inv_overflowed_all,
        zones_named,
    }))
}

/// Builds a 3-layer search index over all text/NDJSON/log/SQL blocks in `reader`.
pub fn build_search_index(reader: &ArchiveReader, threads: usize) -> Result<SearchIndex, String> {
    let mut jobs: Vec<(u32, u32, String, BlockRecord)> = Vec::new();
    for (eidx, entry) in reader.entries.iter().enumerate() {
        let start = entry.first_block_idx as usize;
        let end = start.checked_add(entry.block_count as usize).ok_or("entry block overflow")?;
        let recs = reader.blocks.get(start..end).ok_or("entry block out of range")?;
        for (bi, rec) in recs.iter().enumerate() {
            jobs.push(((start + bi) as u32, eidx as u32, entry.path.clone(), rec.clone()));
        }
    }
    let n_workers = threads.max(1).min(jobs.len().max(1));
    let chunk = jobs.len().div_ceil(n_workers);
    let mut built = Vec::new();
    if n_workers == 1 {
        for (bidx, eidx, path, rec) in &jobs {
            if let Some(bb) = build_one_block(reader, *bidx, *eidx, path, rec)? { built.push(bb); }
        }
    } else {
        let results: Vec<Result<Vec<BuiltBlock>, String>> = thread::scope(|s| {
            let handles: Vec<_> = jobs.chunks(chunk).map(|slice| {
                s.spawn(move || {
                    let mut local = Vec::new();
                    for (bidx, eidx, path, rec) in slice {
                        if let Some(bb) = build_one_block(reader, *bidx, *eidx, path, rec)? {
                            local.push(bb);
                        }
                    }
                    Ok::<Vec<BuiltBlock>, String>(local)
                })
            }).collect();
            handles.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("index worker panicked".into()))).collect()
        });
        for r in results { built.extend(r?); }
    }
    built.sort_by_key(|b| b.meta.block_idx);

    let mut field_names = Vec::new();
    let mut field_ids: HashMap<String, u32> = HashMap::new();
    let mut raw_inv: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    let mut key_distinct: HashMap<String, HashSet<String>> = HashMap::new();
    let mut overflow_keys: HashSet<String> = HashSet::new();
    let mut any_inv_overflow_all = false;
    let mut blocks = Vec::with_capacity(built.len());
    let mut block_pos = HashMap::with_capacity(built.len());

    for mut bb in built {
        if bb.inv_overflowed_all { any_inv_overflow_all = true; }
        overflow_keys.extend(bb.inv_overflow_keys);
        for (k, mn, mx) in bb.zones_named {
            let fid = if let Some(&id) = field_ids.get(&k) { id } else {
                let id = field_names.len() as u32;
                field_names.push(k.clone());
                field_ids.insert(k, id);
                id
            };
            bb.meta.zones.push((fid, mn, mx));
        }
        let bidx = bb.meta.block_idx;
        for term in bb.inv_terms {
            if let Some(ns) = term_key_namespace(&term) {
                if overflow_keys.contains(ns) { continue; }
                let set = key_distinct.entry(ns.to_string()).or_default();
                set.insert(term.clone());
                if set.len() > MAX_KEY_CARDINALITY {
                    overflow_keys.insert(ns.to_string());
                    continue;
                }
            }
            if raw_inv.len() < MAX_INVERTED_TERMS || raw_inv.contains_key(&term) {
                let list = raw_inv.entry(term).or_default();
                if list.last().copied() != Some(bidx) { list.push(bidx); }
            } else if let Some(ns) = term_key_namespace(&term) {
                overflow_keys.insert(ns.to_string());
            }
        }
        block_pos.insert(bidx, blocks.len());
        blocks.push(bb.meta);
    }

    let mut inverted = BTreeMap::new();
    for (term, list) in raw_inv {
        if let Some(ns) = term_key_namespace(&term)
            && overflow_keys.contains(ns) { continue; }
        inverted.insert(term, list);
    }
    let mut exhaustive_keys = BTreeSet::new();
    if !any_inv_overflow_all {
        for k in key_distinct.into_keys() {
            if !overflow_keys.contains(&k) { exhaustive_keys.insert(k); }
        }
    }
    Ok(SearchIndex { fingerprint: reader.fingerprint(), field_names, field_ids, blocks, block_pos, inverted, exhaustive_keys })
}

