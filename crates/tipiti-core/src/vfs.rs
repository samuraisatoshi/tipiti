// Read-only virtual filesystem over a Tipiti v1 / legacy TARL v1 archive with LRU block cache.
use crate::format::{ArchiveReader, BlockRecord, decode_block};
use std::collections::HashMap;
use std::path::Path;

pub const DEFAULT_CACHE_BYTES: usize = 64 * 1024 * 1024;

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
    reader: ArchiveReader,
    nodes: Vec<VfsNode>,
    total_raw: u64,
    cache_cap: usize,
    cache_bytes: usize,
    tick: u64,
    cache: HashMap<(u64, u32), (u64, Vec<u8>)>,
}

impl VirtualFs {
    /// Opens an archive index and builds the in-memory read-only directory tree.
    pub fn open(path: &Path, cache_cap_bytes: usize) -> Result<Self, String> {
        let reader = ArchiveReader::open(path)?;
        let mut nodes: Vec<VfsNode> = Vec::new();
        // Index 0 corresponds to node ID 1 (root directory).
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
            if parts.is_empty() {
                continue;
            }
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
                if entry.mtime_ns > *mtime_ns {
                    *mtime_ns = entry.mtime_ns;
                }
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

        Ok(Self {
            reader,
            nodes,
            total_raw,
            cache_cap: cache_cap_bytes.max(1024 * 1024),
            cache_bytes: 0,
            tick: 0,
            cache: HashMap::new(),
        })
    }

    pub fn node_count(&self) -> u64 {
        self.nodes.len() as u64
    }

    pub fn total_raw_bytes(&self) -> u64 {
        self.total_raw
    }

    pub fn stat(&self, id: u64) -> Option<VfsAttr> {
        let idx = usize::try_from(id.checked_sub(1)?).ok()?;
        match self.nodes.get(idx)? {
            VfsNode::Dir { mtime_ns, .. } => Some(VfsAttr {
                id,
                is_dir: true,
                size: 4096,
                mode: 0o555,
                mtime_ns: *mtime_ns,
            }),
            VfsNode::File { size, mode, mtime_ns, .. } => Some(VfsAttr {
                id,
                is_dir: false,
                size: *size,
                mode: *mode,
                mtime_ns: *mtime_ns,
            }),
        }
    }

    pub fn parent(&self, id: u64) -> Option<u64> {
        let idx = usize::try_from(id.checked_sub(1)?).ok()?;
        Some(match self.nodes.get(idx)? {
            VfsNode::Dir { parent, .. } | VfsNode::File { parent, .. } => *parent,
        })
    }

    pub fn lookup(&self, dir_id: u64, name: &str) -> Option<u64> {
        if name == "." {
            return self.stat(dir_id).map(|_| dir_id);
        }
        if name == ".." {
            return self.parent(dir_id);
        }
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
            VfsNode::File { entry_idx, .. } => {
                self.reader.entries[*entry_idx].path.rsplit('/').next()
            }
        }
    }

    fn fetch_block(&mut self, rec: BlockRecord) -> Result<Vec<u8>, String> {
        let key = (rec.offset, rec.comp_len);
        self.tick = self.tick.wrapping_add(1);
        let now = self.tick;
        if let Some((last_used, data)) = self.cache.get_mut(&key) {
            *last_used = now;
            return Ok(data.clone());
        }
        let payload = self.reader.read_raw_block(&rec)?;
        let dec = decode_block(&rec, &payload)?;
        if dec.len() <= self.cache_cap {
            while self.cache_bytes + dec.len() > self.cache_cap && !self.cache.is_empty() {
                let oldest_key = self
                    .cache
                    .iter()
                    .min_by_key(|(_, (t, _))| *t)
                    .map(|(&k, _)| k);
                if let Some(ok) = oldest_key
                    && let Some((_, evicted)) = self.cache.remove(&ok)
                {
                    self.cache_bytes -= evicted.len();
                } else {
                    break;
                }
            }
            self.cache_bytes += dec.len();
            self.cache.insert(key, (now, dec.clone()));
        }
        Ok(dec)
    }

    /// Reads [offset, offset+count) decoding only overlapping compressed blocks.
    pub fn read_range(&mut self, id: u64, offset: u64, count: u32) -> Result<(Vec<u8>, bool), String> {
        let idx = usize::try_from(id.checked_sub(1).ok_or("invalid node id")?).map_err(|_| "invalid node id")?;
        let (entry_idx, size, block_starts_len, first_block, block_count) = match self.nodes.get(idx) {
            Some(VfsNode::File { entry_idx, size, block_starts, .. }) => {
                let e = &self.reader.entries[*entry_idx];
                (*entry_idx, *size, block_starts.len(), e.first_block_idx as usize, e.block_count as usize)
            }
            _ => return Err("not a regular file".into()),
        };
        let _ = entry_idx;
        if offset >= size || count == 0 {
            return Ok((Vec::new(), offset >= size));
        }
        let end = offset.saturating_add(count as u64).min(size);
        let target_len = (end - offset) as usize;
        let mut out = Vec::with_capacity(target_len);

        // Locate first overlapping block via prefix-sum binary search.
        let mut cur_blk = {
            let bs = match &self.nodes[idx] {
                VfsNode::File { block_starts, .. } => block_starts,
                _ => unreachable!(),
            };
            let pos = bs.partition_point(|&s| s <= offset);
            pos.saturating_sub(1).min(block_count.saturating_sub(1))
        };
        while cur_blk < block_count && cur_blk + 1 < block_starts_len {
            let bstart = match &self.nodes[idx] {
                VfsNode::File { block_starts, .. } => block_starts[cur_blk],
                _ => unreachable!(),
            };
            if bstart >= end {
                break;
            }
            let rec = self.reader.blocks[first_block + cur_blk].clone();
            let decoded = self.fetch_block(rec)?;
            let bend = bstart + decoded.len() as u64;
            if bend > offset {
                let s = (offset.max(bstart) - bstart) as usize;
                let e = (end.min(bend) - bstart) as usize;
                out.extend_from_slice(&decoded[s..e]);
            }
            cur_blk += 1;
        }
        let eof = offset + out.len() as u64 >= size;
        Ok((out, eof))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{ArchiveWriter, encode_block_framed};
    use crate::router::ContentKind;
    use crate::checksum::xxh64;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn test_vfs_nested_cross_block_and_lru_eviction() {
        let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let arch = std::env::temp_dir().join(format!("tipiti-vfs-test-{ns}.tipiti"));
        let mut w = ArchiveWriter::create(&arch).unwrap();

        let big: Vec<u8> = (0..(1024 * 1024 + 5000)).map(|i| ((i * 31) ^ (i >> 5)) as u8).collect();
        let p = w.begin_entry("a/b/data.bin".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        let b1 = encode_block_framed(ContentKind::Binary, &big[..512 * 1024], 3).unwrap();
        let b2 = encode_block_framed(ContentKind::Binary, &big[512 * 1024..], 3).unwrap();
        w.write_encoded_block(b1).unwrap();
        w.write_encoded_block(b2).unwrap();
        w.finish_entry(p, big.len() as u64, xxh64(&big, 0), 0, 1);

        let p2 = w.begin_entry("top.txt".into(), 0o644, 1_700_000_000_000_000_000).unwrap();
        let b3 = encode_block_framed(ContentKind::TextOrCode, b"hello vfs", 3).unwrap();
        w.write_encoded_block(b3).unwrap();
        w.finish_entry(p2, 9, xxh64(b"hello vfs", 0), 0, 0);
        w.finish().unwrap();

        let mut vfs = VirtualFs::open(&arch, 1024 * 1024).unwrap();
        let _ = std::fs::remove_file(&arch);
        assert_eq!(vfs.readdir(1).unwrap().len(), 2);
        let a_id = vfs.lookup(1, "a").unwrap();
        let b_id = vfs.lookup(a_id, "b").unwrap();
        assert_eq!(vfs.lookup(b_id, ".."), Some(a_id));
        let fid = vfs.lookup(b_id, "data.bin").unwrap();

        // Cross-block unaligned read spanning the 512 KiB boundary.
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
}
