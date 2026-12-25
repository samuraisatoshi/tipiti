// 128-bit raw block deduplication index with in-memory and disk-swap backends.
use crate::checksum::xxh64;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const DEDUP_SEED2: u64 = 0x9E37_79B9_7F4A_7C15;
const SLOT_SIZE: usize = 64;
const INITIAL_SWAP_CAP: u64 = 65_536;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DedupKey {
    pub h1: u64,
    pub h2: u64,
    pub raw_len: u32,
}

impl DedupKey {
    pub fn from_block(raw: &[u8]) -> Self {
        Self {
            h1: xxh64(raw, 0),
            h2: xxh64(raw, DEDUP_SEED2),
            raw_len: raw.len() as u32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DedupRef {
    pub offset: u64,
    pub comp_len: u32,
    pub payload_xxh64: u64,
    pub transform_id: u8,
    pub algo_id: u8,
}

fn encode_slot(key: DedupKey, val: DedupRef) -> [u8; SLOT_SIZE] {
    let mut s = [0u8; SLOT_SIZE];
    s[0] = 1; // used marker
    s[4..8].copy_from_slice(&key.raw_len.to_le_bytes());
    s[8..16].copy_from_slice(&key.h1.to_le_bytes());
    s[16..24].copy_from_slice(&key.h2.to_le_bytes());
    s[24..32].copy_from_slice(&val.offset.to_le_bytes());
    s[32..36].copy_from_slice(&val.comp_len.to_le_bytes());
    s[36..44].copy_from_slice(&val.payload_xxh64.to_le_bytes());
    s[44] = val.transform_id;
    s[45] = val.algo_id;
    s
}

fn decode_slot(s: &[u8; SLOT_SIZE]) -> Option<(DedupKey, DedupRef)> {
    if s[0] == 0 {
        return None;
    }
    let key = DedupKey {
        raw_len: u32::from_le_bytes([s[4], s[5], s[6], s[7]]),
        h1: u64::from_le_bytes([s[8], s[9], s[10], s[11], s[12], s[13], s[14], s[15]]),
        h2: u64::from_le_bytes([s[16], s[17], s[18], s[19], s[20], s[21], s[22], s[23]]),
    };
    let val = DedupRef {
        offset: u64::from_le_bytes([s[24], s[25], s[26], s[27], s[28], s[29], s[30], s[31]]),
        comp_len: u32::from_le_bytes([s[32], s[33], s[34], s[35]]),
        payload_xxh64: u64::from_le_bytes([s[36], s[37], s[38], s[39], s[40], s[41], s[42], s[43]]),
        transform_id: s[44],
        algo_id: s[45],
    };
    Some((key, val))
}

struct DiskSwapTable {
    file: File,
    path: PathBuf,
    capacity: u64,
    count: u64,
    cache: HashMap<DedupKey, DedupRef>,
    cache_cap: usize,
}

impl DiskSwapTable {
    fn create(dir: &Path, initial_cap: u64, cache_cap: usize) -> Result<Self, String> {
        let cap = initial_cap.max(64).next_power_of_two();
        let pid = std::process::id();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let base_dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
        let path = base_dir.join(format!(".tipiti-swap-{pid}-{nanos}.tmp"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|e| format!("create disk-swap {}: {e}", path.display()))?;
        file.set_len(cap * SLOT_SIZE as u64)
            .map_err(|e| format!("size disk-swap {}: {e}", path.display()))?;
        Ok(Self {
            file,
            path,
            capacity: cap,
            count: 0,
            cache: HashMap::new(),
            cache_cap,
        })
    }

    fn slot_index(&self, key: DedupKey) -> u64 {
        (key.h1 ^ key.h2.rotate_left(17)) & (self.capacity - 1)
    }

    fn get(&mut self, key: DedupKey) -> Result<Option<DedupRef>, String> {
        if let Some(&v) = self.cache.get(&key) {
            return Ok(Some(v));
        }
        let mut idx = self.slot_index(key);
        let mut buf = [0u8; SLOT_SIZE];
        let mask = self.capacity - 1;
        for _ in 0..self.capacity {
            self.file
                .seek(SeekFrom::Start(idx * SLOT_SIZE as u64))
                .map_err(|e| format!("disk-swap seek: {e}"))?;
            self.file
                .read_exact(&mut buf)
                .map_err(|e| format!("disk-swap read: {e}"))?;
            match decode_slot(&buf) {
                None => return Ok(None),
                Some((k, v)) if k == key => {
                    self.cache_put(k, v);
                    return Ok(Some(v));
                }
                Some(_) => idx = (idx + 1) & mask,
            }
        }
        Ok(None)
    }

    fn insert(&mut self, key: DedupKey, val: DedupRef) -> Result<(), String> {
        if self.count * 10 >= self.capacity * 6 {
            self.grow()?;
        }
        let inserted = Self::insert_raw(&mut self.file, self.capacity, key, val)?;
        if inserted {
            self.count += 1;
        }
        self.cache_put(key, val);
        Ok(())
    }

    fn insert_raw(file: &mut File, cap: u64, key: DedupKey, val: DedupRef) -> Result<bool, String> {
        let mask = cap - 1;
        let mut idx = (key.h1 ^ key.h2.rotate_left(17)) & mask;
        let mut buf = [0u8; SLOT_SIZE];
        for _ in 0..cap {
            file.seek(SeekFrom::Start(idx * SLOT_SIZE as u64))
                .map_err(|e| format!("disk-swap seek: {e}"))?;
            file.read_exact(&mut buf)
                .map_err(|e| format!("disk-swap read: {e}"))?;
            match decode_slot(&buf) {
                None => {
                    let encoded = encode_slot(key, val);
                    file.seek(SeekFrom::Start(idx * SLOT_SIZE as u64))
                        .map_err(|e| format!("disk-swap seek: {e}"))?;
                    file.write_all(&encoded)
                        .map_err(|e| format!("disk-swap write: {e}"))?;
                    return Ok(true);
                }
                Some((k, _)) if k == key => return Ok(false),
                Some(_) => idx = (idx + 1) & mask,
            }
        }
        Err("disk-swap hash table full".into())
    }

    fn grow(&mut self) -> Result<(), String> {
        let new_cap = self.capacity * 2;
        let new_path = self.path.with_extension("grow.tmp");
        let mut new_file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&new_path)
            .map_err(|e| format!("grow disk-swap: {e}"))?;
        if let Err(e) = new_file.set_len(new_cap * SLOT_SIZE as u64) {
            let _ = fs::remove_file(&new_path);
            return Err(format!("grow disk-swap set_len: {e}"));
        }

        let mut buf = [0u8; SLOT_SIZE];
        for i in 0..self.capacity {
            self.file
                .seek(SeekFrom::Start(i * SLOT_SIZE as u64))
                .map_err(|e| format!("grow seek: {e}"))?;
            self.file
                .read_exact(&mut buf)
                .map_err(|e| format!("grow read: {e}"))?;
            if let Some((k, v)) = decode_slot(&buf) {
                Self::insert_raw(&mut new_file, new_cap, k, v)?;
            }
        }
        let _ = fs::rename(&new_path, &self.path);
        self.file = new_file;
        self.capacity = new_cap;
        Ok(())
    }

    fn cache_put(&mut self, key: DedupKey, val: DedupRef) {
        if self.cache_cap == 0 {
            return;
        }
        if self.cache.len() >= self.cache_cap {
            self.cache.clear();
        }
        self.cache.insert(key, val);
    }
}

impl Drop for DiskSwapTable {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

enum Backend {
    Disabled,
    InMemory {
        map: HashMap<DedupKey, DedupRef>,
        max_entries: usize,
    },
    DiskSwap(DiskSwapTable),
}

pub struct DedupStore {
    backend: Backend,
}

impl DedupStore {
    pub fn disabled() -> Self {
        Self { backend: Backend::Disabled }
    }

    pub fn in_memory(max_entries: usize) -> Self {
        Self {
            backend: Backend::InMemory {
                map: HashMap::new(),
                max_entries,
            },
        }
    }

    pub fn disk_swap(dir: &Path, cache_cap: usize) -> Result<Self, String> {
        Ok(Self {
            backend: Backend::DiskSwap(DiskSwapTable::create(dir, INITIAL_SWAP_CAP, cache_cap)?),
        })
    }

    pub fn is_enabled(&self) -> bool {
        !matches!(self.backend, Backend::Disabled)
    }

    pub fn get(&mut self, key: DedupKey) -> Result<Option<DedupRef>, String> {
        match &mut self.backend {
            Backend::Disabled => Ok(None),
            Backend::InMemory { map, .. } => Ok(map.get(&key).copied()),
            Backend::DiskSwap(t) => t.get(key),
        }
    }

    pub fn insert(&mut self, key: DedupKey, val: DedupRef) -> Result<(), String> {
        match &mut self.backend {
            Backend::Disabled => Ok(()),
            Backend::InMemory { map, max_entries } => {
                if map.len() < *max_entries {
                    map.insert(key, val);
                }
                Ok(())
            }
            Backend::DiskSwap(t) => t.insert(key, val),
        }
    }

    #[cfg(test)]
    pub fn swap_path(&self) -> Option<&Path> {
        match &self.backend {
            Backend::DiskSwap(t) => Some(&t.path),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_disk_swap_grow_and_cleanup() {
        let dir = std::env::temp_dir().join(format!("tipiti-dedup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let swap_path: PathBuf;
        {
            let mut tbl = DiskSwapTable::create(&dir, 64, 16).unwrap();
            swap_path = tbl.path.clone();
            for i in 0..500u64 {
                let k = DedupKey { h1: i.wrapping_mul(11400714819323198485), h2: i ^ 0x55AA, raw_len: 1024 };
                let v = DedupRef { offset: i * 100, comp_len: 50, payload_xxh64: i + 7, transform_id: 0, algo_id: 1 };
                tbl.insert(k, v).unwrap();
            }
            for i in 0..500u64 {
                let k = DedupKey { h1: i.wrapping_mul(11400714819323198485), h2: i ^ 0x55AA, raw_len: 1024 };
                let got = tbl.get(k).unwrap().expect("key must exist");
                assert_eq!(got.offset, i * 100);
                assert_eq!(got.payload_xxh64, i + 7);
            }
            assert!(tbl.capacity > 64, "table should have grown");
        }
        assert!(!swap_path.exists(), "swap file must be deleted on drop");
        let _ = fs::remove_dir_all(&dir);
    }
}
