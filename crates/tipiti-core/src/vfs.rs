// Read-only virtual filesystem over a Tipiti v1 / legacy TARL v1 archive.
use crate::format::ArchiveReader;
use crate::vfs_cache::BlockCache;
pub use crate::vfs_cache::VfsStats;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

pub const DEFAULT_CACHE_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct VfsOptions {
    pub cache_bytes: usize,
    pub buffer_bytes: Option<usize>,
    pub workers: usize,
    pub readahead: usize,
}

impl Default for VfsOptions {
    fn default() -> Self {
        Self { cache_bytes: DEFAULT_CACHE_BYTES, buffer_bytes: None, workers: 4, readahead: 0 }
    }
}

pub enum ReadData {
    Single { block: Arc<Vec<u8>>, start: usize, len: usize },
    Multi(Vec<u8>),
}

impl ReadData {
    pub fn as_slice(&self) -> &[u8] {
        match self {
            Self::Single { block, start, len } => &block[*start..*start + *len],
            Self::Multi(buf) => buf.as_slice(),
        }
    }
    pub fn len(&self) -> usize {
        match self {
            Self::Single { len, .. } => *len,
            Self::Multi(buf) => buf.len(),
        }
    }
    pub fn is_empty(&self) -> bool { self.len() == 0 }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VfsAttr {
    pub id: u64,
    pub is_dir: bool,
    pub size: u64,
    pub mode: u32,
    pub mtime_ns: i64,
}

enum VfsNode {
    Dir {
        parent: u64,
        name: String,
        mtime_ns: i64,
        children: HashMap<String, u64>,
        sorted: Vec<(u64, String)>,
    },
    File {
        parent: u64,
        entry_idx: usize,
        size: u64,
        mode: u32,
        mtime_ns: i64,
        block_starts: Vec<u64>,
    },
}

pub struct VirtualFs {
    reader: Arc<ArchiveReader>,
    nodes: Vec<VfsNode>,
    total_raw: u64,
    cache: BlockCache,
}

impl VirtualFs {
    pub fn open(path: &Path, cache_cap_bytes: usize) -> Result<Self, String> {
        Self::open_with_options(
            path,
            VfsOptions { cache_bytes: cache_cap_bytes, buffer_bytes: None, workers: 4, readahead: 0 },
        )
    }

    /// Opens an archive index and initializes the concurrent block cache and read-ahead pool.
    pub fn open_with_options(path: &Path, opts: VfsOptions) -> Result<Self, String> {
        Self::open_with_reader(Arc::new(ArchiveReader::open(path)?), opts)
    }

    /// Initializes the VFS from an already-opened (plaintext or PQC-unlocked) archive reader.
    pub fn open_with_reader(reader: Arc<ArchiveReader>, opts: VfsOptions) -> Result<Self, String> {
        let mut nodes: Vec<VfsNode> = Vec::new();
        nodes.push(VfsNode::Dir {
            parent: 1,
            name: String::new(),
            mtime_ns: 0,
            children: HashMap::new(),
            sorted: Vec::new(),
        });

        let mut total_raw = 0u64;
        for (eidx, entry) in reader.entries.iter().enumerate() {
            let parts: Vec<&str> = entry.path.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
            if parts.is_empty() { continue; }
            let mut cur_id = 1u64;
            for &dir_name in &parts[..parts.len() - 1] {
                let existing = match &nodes[(cur_id - 1) as usize] {
                    VfsNode::Dir { children, .. } => children.get(dir_name).copied(),
                    VfsNode::File { .. } => None,
                };
                cur_id = if let Some(cid) = existing {
                    cid
                } else {
                    let nid = nodes.len() as u64 + 1;
                    nodes.push(VfsNode::Dir {
                        parent: cur_id,
                        name: dir_name.to_string(),
                        mtime_ns: entry.mtime_ns,
                        children: HashMap::new(),
                        sorted: Vec::new(),
                    });
                    if let VfsNode::Dir { children, .. } = &mut nodes[(cur_id - 1) as usize] {
                        children.insert(dir_name.to_string(), nid);
                    }
                    nid
                };
            }

            let file_name = parts[parts.len() - 1];
            let start = entry.first_block_idx as usize;
            let end = start.saturating_add(entry.block_count as usize);
            let recs = reader.blocks.get(start..end).ok_or("archive block range out of bounds")?;
            let mut block_starts = Vec::with_capacity(recs.len() + 1);
            let mut acc = 0u64;
            for r in recs {
                block_starts.push(acc);
                acc = acc.saturating_add(r.raw_len as u64);
            }
            block_starts.push(acc);

            let fid = nodes.len() as u64 + 1;
            nodes.push(VfsNode::File {
                parent: cur_id,
                entry_idx: eidx,
                size: entry.raw_size,
                mode: (entry.mode & 0o555) | 0o444,
                mtime_ns: entry.mtime_ns,
                block_starts,
            });
            if let VfsNode::Dir { children, mtime_ns, .. } = &mut nodes[(cur_id - 1) as usize] {
                children.insert(file_name.to_string(), fid);
                if entry.mtime_ns > *mtime_ns { *mtime_ns = entry.mtime_ns; }
            }
            total_raw = total_raw.saturating_add(entry.raw_size);
        }

        for node in &mut nodes {
            if let VfsNode::Dir { children, sorted, .. } = node {
                let mut list: Vec<(u64, String)> = children.iter().map(|(k, &v)| (v, k.clone())).collect();
                list.sort_by(|a, b| a.1.cmp(&b.1));
                *sorted = list;
            }
        }

        let cache = BlockCache::new(Arc::clone(&reader), opts.cache_bytes, opts.buffer_bytes, opts.workers, opts.readahead);
        Ok(Self { reader, nodes, total_raw, cache })
    }

    pub fn node_count(&self) -> u64 { self.nodes.len() as u64 }
    pub fn total_raw_bytes(&self) -> u64 { self.total_raw }
    pub fn workers(&self) -> usize { self.cache.workers() }
    pub fn stats(&self) -> VfsStats { self.cache.stats() }

    pub fn stat(&self, id: u64) -> Option<VfsAttr> {
        let idx = usize::try_from(id.checked_sub(1)?).ok()?;
        match self.nodes.get(idx)? {
            VfsNode::Dir { mtime_ns, .. } => Some(VfsAttr { id, is_dir: true, size: 4096, mode: 0o555, mtime_ns: *mtime_ns }),
            VfsNode::File { size, mode, mtime_ns, .. } => Some(VfsAttr { id, is_dir: false, size: *size, mode: *mode, mtime_ns: *mtime_ns }),
        }
    }

    pub fn parent(&self, id: u64) -> Option<u64> {
        let idx = usize::try_from(id.checked_sub(1)?).ok()?;
        Some(match self.nodes.get(idx)? {
            VfsNode::Dir { parent, .. } | VfsNode::File { parent, .. } => *parent,
        })
    }

    pub fn lookup(&self, dir_id: u64, name: &str) -> Option<u64> {
        if name == "." { return self.stat(dir_id).map(|_| dir_id); }
        if name == ".." { return self.parent(dir_id); }
        let idx = usize::try_from(dir_id.checked_sub(1)?).ok()?;
        match self.nodes.get(idx)? {
            VfsNode::Dir { children, .. } => children.get(name).copied(),
            VfsNode::File { .. } => None,
        }
    }

    pub fn readdir(&self, dir_id: u64) -> Option<&[(u64, String)]> {
        let idx = usize::try_from(dir_id.checked_sub(1)?).ok()?;
        match self.nodes.get(idx)? {
            VfsNode::Dir { sorted, .. } => Some(sorted.as_slice()),
            VfsNode::File { .. } => None,
        }
    }

    pub fn node_name(&self, id: u64) -> Option<&str> {
        let idx = usize::try_from(id.checked_sub(1)?).ok()?;
        match self.nodes.get(idx)? {
            VfsNode::Dir { name, .. } => Some(name.as_str()),
            VfsNode::File { entry_idx, .. } => self.reader.entries[*entry_idx].path.rsplit('/').next(),
        }
    }

    /// Zero-copy slice read across overlapping blocks with speculative read-ahead.
    pub fn read_slices(&self, id: u64, offset: u64, count: u32) -> Result<(ReadData, bool), String> {
        self.read_slices_for_client(0, id, offset, count)
    }

    /// Client-scoped zero-copy slice read keeping independent playheads per client/file.
    pub fn read_slices_for_client(&self, client_id: u64, id: u64, offset: u64, count: u32) -> Result<(ReadData, bool), String> {
        let idx = usize::try_from(id.checked_sub(1).ok_or("invalid node id")?).map_err(|_| "invalid node id")?;
        let (entry_idx, size, block_starts) = match self.nodes.get(idx) {
            Some(VfsNode::File { entry_idx, size, block_starts, .. }) => (*entry_idx, *size, block_starts),
            _ => return Err("not a regular file".into()),
        };
        if offset >= size || count == 0 {
            return Ok((ReadData::Multi(Vec::new()), offset >= size));
        }
        let e = &self.reader.entries[entry_idx];
        let first_block = e.first_block_idx as usize;
        let block_count = e.block_count as usize;
        let file_blocks = &self.reader.blocks[first_block..first_block + block_count];
        let end = offset.saturating_add(count as u64).min(size);

        let mut cur_blk = block_starts.partition_point(|&s| s <= offset).saturating_sub(1).min(block_count.saturating_sub(1));
        self.cache.note_access_and_prefetch(client_id, id, cur_blk, file_blocks);

        // Fast path: reads confined to a single block return an Arc slice with zero copy.
        if cur_blk + 1 < block_starts.len() && end <= block_starts[cur_blk] + u64::from(file_blocks[cur_blk].raw_len) {
            let bstart = block_starts[cur_blk];
            let block = self.cache.get_or_decode(&file_blocks[cur_blk])?;
            let start = (offset - bstart) as usize;
            let len = ((end - bstart) as usize).min(block.len()).saturating_sub(start);
            self.cache.record_bytes(len as u64);
            return Ok((ReadData::Single { block, start, len }, offset + len as u64 >= size));
        }

        let mut out = Vec::with_capacity((end - offset) as usize);
        while cur_blk < block_count && cur_blk + 1 < block_starts.len() {
            let bstart = block_starts[cur_blk];
            if bstart >= end { break; }
            if !out.is_empty() { self.cache.note_access_and_prefetch(client_id, id, cur_blk, file_blocks); }
            let decoded = self.cache.get_or_decode(&file_blocks[cur_blk])?;
            let bend = bstart + decoded.len() as u64;
            if bend > offset {
                let s = (offset.max(bstart) - bstart) as usize;
                let en = (end.min(bend) - bstart) as usize;
                out.extend_from_slice(&decoded[s..en]);
            }
            cur_blk += 1;
        }
        self.cache.record_bytes(out.len() as u64);
        let eof = offset + out.len() as u64 >= size;
        Ok((ReadData::Multi(out), eof))
    }

    pub fn read_range(&self, id: u64, offset: u64, count: u32) -> Result<(Vec<u8>, bool), String> {
        let (data, eof) = self.read_slices(id, offset, count)?;
        Ok((data.as_slice().to_vec(), eof))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::checksum::xxh64;
    use crate::format::{ArchiveWriter, encode_block_framed};
    use crate::router::ContentKind;
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    #[test]
    fn test_vfs_nested_cross_block_and_lru_eviction() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-vfs-test-{ns}.tipiti"));
        let mut w = ArchiveWriter::create(&arch).unwrap();
        let big: Vec<u8> = (0..(1024 * 1024 + 5000)).map(|i| ((i * 31) ^ (i >> 5)) as u8).collect();
        let p = w.begin_entry("a/b/data.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::Binary, &big[..512 * 1024], 3).unwrap()).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::Binary, &big[512 * 1024..], 3).unwrap()).unwrap();
        w.finish_entry(p, big.len() as u64, xxh64(&big, 0), 0, 1);
        let p2 = w.begin_entry("top.txt".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::TextOrCode, b"hello vfs", 3).unwrap()).unwrap();
        w.finish_entry(p2, 9, xxh64(b"hello vfs", 0), 0, 0);
        w.finish().unwrap();

        let vfs = VirtualFs::open(&arch, 1024 * 1024).unwrap();
        let _ = std::fs::remove_file(&arch);
        assert_eq!(vfs.readdir(1).unwrap().len(), 2);
        let a_id = vfs.lookup(1, "a").unwrap();
        let b_id = vfs.lookup(a_id, "b").unwrap();
        assert_eq!(vfs.lookup(b_id, ".."), Some(a_id));
        let fid = vfs.lookup(b_id, "data.bin").unwrap();

        let (chunk, eof) = vfs.read_range(fid, 512 * 1024 - 128, 300).unwrap();
        assert!(!eof);
        assert_eq!(chunk, &big[512 * 1024 - 128..512 * 1024 + 172]);
        let (tail, eof2) = vfs.read_range(fid, big.len() as u64 - 50, 200).unwrap();
        assert!(eof2);
        assert_eq!(tail, &big[big.len() - 50..]);
        let top_id = vfs.lookup(1, "top.txt").unwrap();
        let (txt, eof3) = vfs.read_range(top_id, 0, 64).unwrap();
        assert!(eof3);
        assert_eq!(txt, b"hello vfs");
    }

    #[test]
    fn test_vfs_single_flight_oversized_hot_and_readahead() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-vfs-sf-{ns}.tipiti"));
        let mut w = ArchiveWriter::create(&arch).unwrap();
        let ov_data: Vec<u8> = (0..(1536 * 1024)).map(|i| ((i * 13) ^ (i >> 4)) as u8).collect();
        let ov_data2: Vec<u8> = (0..(1536 * 1024)).map(|i| ((i * 19) ^ (i >> 5)) as u8).collect();
        let mut ov_all = Vec::with_capacity(ov_data.len() + ov_data2.len());
        ov_all.extend_from_slice(&ov_data);
        ov_all.extend_from_slice(&ov_data2);
        let p0 = w.begin_entry("oversized.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::Binary, &ov_data, 3).unwrap()).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::Binary, &ov_data2, 3).unwrap()).unwrap();
        w.finish_entry(p0, ov_all.len() as u64, xxh64(&ov_all, 0), 0, 1);

        let p1 = w.begin_entry("seq.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        let mut seq_all = Vec::new();
        for bi in 0..4u8 {
            let blk: Vec<u8> = (0..(256 * 1024)).map(|i| ((i * 7) as u8).wrapping_add(bi)).collect();
            seq_all.extend_from_slice(&blk);
            w.write_encoded_block(encode_block_framed(ContentKind::Binary, &blk, 3).unwrap()).unwrap();
        }
        w.finish_entry(p1, seq_all.len() as u64, xxh64(&seq_all, 0), 0, 1);
        w.finish().unwrap();

        let vfs = Arc::new(VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes: 1024 * 1024, buffer_bytes: None, workers: 4, readahead: 4 },
        ).unwrap());
        let _ = std::fs::remove_file(&arch);
        let ov_id = vfs.lookup(1, "oversized.bin").unwrap();
        let results: Vec<Vec<u8>> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8).map(|_| {
                let v = Arc::clone(&vfs);
                s.spawn(move || v.read_range(ov_id, 0, 4096).unwrap().0)
            }).collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for r in results { assert_eq!(r, &ov_data[..4096]); }
        assert_eq!(vfs.stats().cache_misses, 1);

        // Prefetch must skip oversized block 1 so block 0 stays in `oversized_hot`.
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(vfs.read_range(ov_id, 600_000, 4096).unwrap().0, &ov_data[600_000..604_096]);
        assert_eq!(vfs.read_range(ov_id, 1_200_000, 4096).unwrap().0, &ov_data[1_200_000..1_204_096]);
        assert_eq!(vfs.stats().cache_misses, 1);
        assert!(vfs.stats().cache_hits >= 2);
        assert_eq!(vfs.read_range(ov_id, 1536 * 1024, 4096).unwrap().0, &ov_data2[..4096]);

        let seq_id = vfs.lookup(1, "seq.bin").unwrap();
        let mut rebuilt = Vec::new();
        for bi in 0..4u64 {
            rebuilt.extend_from_slice(&vfs.read_range(seq_id, bi * 256 * 1024, 256 * 1024).unwrap().0);
            std::thread::sleep(Duration::from_millis(15));
        }
        assert_eq!(rebuilt, seq_all);
        assert!(vfs.stats().prefetch_completed >= 1);
    }

    #[test]
    fn test_buffer_intelligence_byte_budget_reverse_seek_and_eviction() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-vfs-buf-{ns}.tipiti"));
        let mut w = ArchiveWriter::create(&arch).unwrap();
        let p = w.begin_entry("stream.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        let mut all = Vec::new();
        for bi in 0..12u8 {
            let blk: Vec<u8> = (0..(256 * 1024)).map(|i| ((i * 11) as u8).wrapping_add(bi.wrapping_mul(17))).collect();
            all.extend_from_slice(&blk);
            w.write_encoded_block(encode_block_framed(ContentKind::Binary, &blk, 3).unwrap()).unwrap();
        }
        w.finish_entry(p, all.len() as u64, xxh64(&all, 0), 0, 1);
        w.finish().unwrap();

        // 1. Byte-budgeted parameterized buffer (readahead=0) fills ahead sequentially.
        let vfs = VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes: 4 * 1024 * 1024, buffer_bytes: Some(1024 * 1024), workers: 4, readahead: 0 },
        ).unwrap();
        let fid = vfs.lookup(1, "stream.bin").unwrap();
        let bsz = 256 * 1024u64;
        assert_eq!(vfs.read_range(fid, 0, bsz as u32).unwrap().0, &all[..bsz as usize]);
        assert_eq!(vfs.read_range(fid, bsz, bsz as u32).unwrap().0, &all[bsz as usize..(2 * bsz) as usize]);
        std::thread::sleep(Duration::from_millis(40));
        assert!(vfs.stats().prefetch_completed >= 2, "stats={:?}", vfs.stats());
        assert_eq!(vfs.stats().buffer_target_bytes, 1024 * 1024);

        // 2. Reverse playback (11 -> 10 -> 9 -> 8) triggers backward read-ahead so 7 hits cache.
        let vfs_rev = VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes: 4 * 1024 * 1024, buffer_bytes: Some(1024 * 1024), workers: 4, readahead: 0 },
        ).unwrap();
        let rfid = vfs_rev.lookup(1, "stream.bin").unwrap();
        for bi in [11u64, 10, 9, 8] {
            let off = bi * bsz;
            assert_eq!(vfs_rev.read_range(rfid, off, bsz as u32).unwrap().0, &all[off as usize..(off + bsz) as usize]);
            std::thread::sleep(Duration::from_millis(25));
        }
        let hits_before = vfs_rev.stats().cache_hits;
        let off7 = 7 * bsz;
        assert_eq!(vfs_rev.read_range(rfid, off7, bsz as u32).unwrap().0, &all[off7 as usize..(off7 + bsz) as usize]);
        assert!(vfs_rev.stats().cache_hits > hits_before, "expected reverse hit: {:?}", vfs_rev.stats());

        // 3. Tight cache exercises buffer-aware eviction and scrub throttling with exact parity.
        let vfs_ev = VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes: 1024 * 1024, buffer_bytes: Some(512 * 1024), workers: 2, readahead: 0 },
        ).unwrap();
        let efid = vfs_ev.lookup(1, "stream.bin").unwrap();
        for bi in 0..6u64 {
            let off = bi * bsz;
            assert_eq!(vfs_ev.read_range(efid, off, bsz as u32).unwrap().0, &all[off as usize..(off + bsz) as usize]);
            std::thread::sleep(Duration::from_millis(15));
        }
        for bi in [11u64, 2, 9, 0, 7] {
            let off = bi * bsz;
            assert_eq!(vfs_ev.read_range(efid, off, bsz as u32).unwrap().0, &all[off as usize..(off + bsz) as usize]);
        }
        let st = vfs_ev.stats();
        assert!(st.evictions >= 1, "expected evictions >= 1, got {st:?}");
        assert!(st.peak_cache_bytes > 0 && st.peak_cache_bytes <= 1024 * 1024, "bad peak: {st:?}");
        assert_eq!(st.buffer_target_bytes, 512 * 1024);
        let _ = std::fs::remove_file(&arch);
    }

    #[test]
    fn test_multiclient_playheads_decode_budget_and_oversized_slots() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-vfs-mc-{ns}.tipiti"));
        let mut w = ArchiveWriter::create(&arch).unwrap();
        let p = w.begin_entry("shared.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        let mut all = Vec::new();
        let bsz = 256 * 1024usize;
        for bi in 0..12u8 {
            let blk: Vec<u8> = (0..bsz).map(|i| ((i * 5) as u8).wrapping_add(bi.wrapping_mul(23))).collect();
            all.extend_from_slice(&blk);
            w.write_encoded_block(encode_block_framed(ContentKind::Binary, &blk, 3).unwrap()).unwrap();
        }
        w.finish_entry(p, all.len() as u64, xxh64(&all, 0), 0, 1);

        let ov1: Vec<u8> = (0..(1536 * 1024)).map(|i| ((i * 13) ^ (i >> 3)) as u8).collect();
        let ov2: Vec<u8> = (0..(1536 * 1024)).map(|i| ((i * 17) ^ (i >> 5)) as u8).collect();
        let mut ov_all = Vec::with_capacity(ov1.len() + ov2.len());
        ov_all.extend_from_slice(&ov1); ov_all.extend_from_slice(&ov2);
        let p2 = w.begin_entry("two_ov.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::Binary, &ov1, 3).unwrap()).unwrap();
        w.write_encoded_block(encode_block_framed(ContentKind::Binary, &ov2, 3).unwrap()).unwrap();
        w.finish_entry(p2, ov_all.len() as u64, xxh64(&ov_all, 0), 0, 1);
        w.finish().unwrap();

        // 1. Two distinct clients moving in opposite directions on the same file keep independent playheads.
        let vfs = VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes: 4 * 1024 * 1024, buffer_bytes: Some(1024 * 1024), workers: 4, readahead: 0 },
        ).unwrap();
        let fid = vfs.lookup(1, "shared.bin").unwrap();
        for (fwd, rev) in (0..4usize).zip([11usize, 10, 9, 8]) {
            let fo = fwd * bsz;
            let ro = rev * bsz;
            assert_eq!(vfs.read_slices_for_client(1, fid, fo as u64, bsz as u32).unwrap().0.as_slice(), &all[fo..fo + bsz]);
            assert_eq!(vfs.read_slices_for_client(2, fid, ro as u64, bsz as u32).unwrap().0.as_slice(), &all[ro..ro + bsz]);
            std::thread::sleep(Duration::from_millis(20));
        }
        let st1 = vfs.stats();
        assert!(st1.active_streams >= 2, "expected >=2 streams, got {st1:?}");
        assert_eq!(st1.prefetch_cancelled, 0, "opposite clients must not cancel each other: {st1:?}");
        assert!(st1.cache_hits >= 1, "expected directional hits: {st1:?}");

        // 2. Two streams sharing client_id=1 on distinct regions keep independent playheads.
        let vfs_same = VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes: 4 * 1024 * 1024, buffer_bytes: Some(1024 * 1024), workers: 4, readahead: 0 },
        ).unwrap();
        let sfid = vfs_same.lookup(1, "shared.bin").unwrap();
        for bi in [0usize, 1, 2, 9, 10, 11, 3] {
            let off = bi * bsz;
            assert_eq!(vfs_same.read_slices_for_client(1, sfid, off as u64, bsz as u32).unwrap().0.as_slice(), &all[off..off + bsz]);
        }
        assert!(vfs_same.stats().active_streams >= 2, "same client dual playhead failed: {:?}", vfs_same.stats());

        // 3. Multi-slot oversized_hot keeps both 1.5 MiB blocks hot under a 1 MiB cache.
        let vfs_ov = VirtualFs::open_with_options(
            &arch,
            VfsOptions { cache_bytes: 1024 * 1024, buffer_bytes: Some(1024 * 1024), workers: 2, readahead: 0 },
        ).unwrap();
        let ov_id = vfs_ov.lookup(1, "two_ov.bin").unwrap();
        for off in [0u64, 1536 * 1024, 4096, 1536 * 1024 + 4096] {
            let exp = &ov_all[off as usize..off as usize + 1024];
            let cid = if off < 1536 * 1024 { 1 } else { 2 };
            assert_eq!(vfs_ov.read_slices_for_client(cid, ov_id, off, 1024).unwrap().0.as_slice(), exp);
        }
        assert_eq!(vfs_ov.stats().cache_misses, 2, "both oversized blocks must stay hot: {:?}", vfs_ov.stats());
        let _ = std::fs::remove_file(&arch);
    }
}
