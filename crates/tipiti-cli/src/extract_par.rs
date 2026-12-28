// Bounded-RAM parallel entry extraction with XXH64 verification and atomic temp-file rollback.
use std::fs::{self, File};
use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use tipiti_core::format::{ALGO_MULTIPLANE, BlockRecord, decode_block};
use tipiti_core::{ArchiveEntry, ArchiveReader, Xxh64Hasher, validate_entry_path};

pub fn file_mode(meta: &fs::Metadata) -> u32 {
    #[cfg(unix)]
    { meta.permissions().mode() }
    #[cfg(not(unix))]
    { let _ = meta; 0o100644 }
}

pub struct AtomicExtractTx {
    created_dirs: Vec<PathBuf>,
    staged: Vec<(PathBuf, PathBuf, u32, String, u64)>,
}

impl AtomicExtractTx {
    pub fn new(dest: &Path) -> Result<Self, String> {
        let mut tx = Self { created_dirs: Vec::new(), staged: Vec::new() };
        tx.ensure_dir_tracked(dest)?;
        Ok(tx)
    }

    fn ensure_dir_tracked(&mut self, dir: &Path) -> Result<(), String> {
        let mut cur = PathBuf::new();
        for comp in dir.components() {
            cur.push(comp.as_os_str());
            if matches!(comp, Component::RootDir | Component::Prefix(_) | Component::CurDir) {
                continue;
            }
            if !cur.exists() {
                fs::create_dir(&cur).map_err(|e| format!("create_dir {}: {e}", cur.display()))?;
                self.created_dirs.push(cur.clone());
            }
        }
        Ok(())
    }

    /// Creates a unique temp file beside `final_path`, tracking it for commit or rollback.
    pub fn stage_entry(&mut self, dest: &Path, rel: &str, idx: usize, mode: u32) -> Result<(File, PathBuf), String> {
        validate_entry_path(rel)?;
        let final_path = dest.join(rel);
        if let Some(parent) = final_path.parent() {
            self.ensure_dir_tracked(parent)?;
        }
        let parent = final_path.parent().unwrap_or(dest);
        let tmp_name = format!(".tipiti-part-{}-{}", std::process::id(), idx);
        let tmp_path = parent.join(tmp_name);
        let file = File::create(&tmp_path).map_err(|e| format!("create temp {}: {e}", tmp_path.display()))?;
        self.staged.push((tmp_path.clone(), final_path, mode, rel.to_string(), 0));
        Ok((file, tmp_path))
    }

    pub fn record_written(&mut self, written: u64) {
        if let Some(last) = self.staged.last_mut() {
            last.4 = written;
        }
    }

    pub fn commit(self) -> Result<Vec<(String, u64)>, String> {
        let mut summary = Vec::with_capacity(self.staged.len());
        let mut iter = self.staged.into_iter();
        while let Some((tmp, final_path, mode, rel, written)) = iter.next() {
            if let Err(e) = fs::rename(&tmp, &final_path) {
                let _ = fs::remove_file(&tmp);
                for (rem_tmp, _, _, _, _) in iter {
                    let _ = fs::remove_file(&rem_tmp);
                }
                for dir in self.created_dirs.into_iter().rev() {
                    let _ = fs::remove_dir(dir);
                }
                return Err(format!("commit {}: {e}", final_path.display()));
            }
            #[cfg(unix)]
            let _ = fs::set_permissions(&final_path, fs::Permissions::from_mode(mode & 0o777));
            #[cfg(not(unix))]
            let _ = mode;
            summary.push((rel, written));
        }
        Ok(summary)
    }

    pub fn rollback(self) {
        for (tmp, _, _, _, _) in self.staged {
            let _ = fs::remove_file(tmp);
        }
        for dir in self.created_dirs.into_iter().rev() {
            let _ = fs::remove_dir(dir);
        }
    }
}

/// Extracts one archive entry decoding batches in parallel while keeping RAM bounded by `page_size`.
pub fn extract_entry_parallel<W: Write>(
    reader: &ArchiveReader,
    entry: &ArchiveEntry,
    writer: &mut W,
    remaining_budget: &mut u64,
    cores: usize,
    page_size: usize,
) -> Result<u64, String> {
    let start = entry.first_block_idx as usize;
    let end = start.checked_add(entry.block_count as usize).ok_or("block range overflow")?;
    let recs: &[BlockRecord] = reader.blocks.get(start..end).ok_or("block range out of bounds")?;
    let mut hasher = Xxh64Hasher::new(0);
    let (mut written, mut idx) = (0u64, 0usize);
    let decode_budget = page_size.clamp(1, 64 * 1024 * 1024);
    let max_batch = cores.max(1);

    while idx < recs.len() {
        let mut batch_end = idx;
        let mut batch_raw = 0usize;
        let mut batch_work = 0usize;
        while batch_end < recs.len() && (batch_end - idx) < max_batch {
            let rec = &recs[batch_end];
            let rl = rec.raw_len as usize;
            let est_mem = if rec.algo_id == ALGO_MULTIPLANE { rl.saturating_mul(2) } else { rl };
            if batch_end > idx && batch_work.saturating_add(est_mem) > decode_budget {
                break;
            }
            if rl as u64 > (*remaining_budget).saturating_sub(batch_raw as u64) {
                return Err(format!(
                    "extraction stopped: max-output limit exceeded while extracting '{}'",
                    entry.path
                ));
            }
            batch_raw = batch_raw.saturating_add(rl);
            batch_work = batch_work.saturating_add(est_mem);
            batch_end += 1;
        }
        let payloads = reader.read_raw_blocks_batch(&recs[idx..batch_end])?;
        let jobs: Vec<_> = recs[idx..batch_end].iter().cloned().zip(payloads).collect();
        let decoded: Vec<Result<Vec<u8>, String>> =
            tipiti_hw::parallel_map(jobs, cores, |(r, p)| decode_block(&r, &p));
        for dec in decoded {
            let data = dec?;
            if data.len() as u64 > *remaining_budget {
                return Err(format!(
                    "extraction stopped: max-output limit exceeded while extracting '{}'",
                    entry.path
                ));
            }
            writer.write_all(&data).map_err(|e| format!("write output '{}': {e}", entry.path))?;
            hasher.update(&data);
            *remaining_budget -= data.len() as u64;
            written += data.len() as u64;
        }
        idx = batch_end;
    }
    if hasher.finish() != entry.content_xxh64 {
        return Err(format!("entry '{}' content XXH64 mismatch", entry.path));
    }
    Ok(written)
}

/// Verifies unique physical blocks in paged, batched reads across `cores` worker threads.
pub fn verify_unique_blocks_parallel(
    reader: &ArchiveReader,
    unique_recs: &[BlockRecord],
    cores: usize,
    page_size: usize,
) -> Result<(), String> {
    let mut batch_recs = Vec::new();
    let mut batch_bytes = 0usize;
    for rec in unique_recs {
        batch_bytes = batch_bytes.saturating_add(rec.comp_len as usize);
        batch_recs.push(rec.clone());
        if batch_bytes >= page_size {
            let recs = std::mem::take(&mut batch_recs);
            batch_bytes = 0;
            let payloads = reader.read_raw_blocks_batch(&recs)?;
            let jobs: Vec<_> = recs.into_iter().zip(payloads).collect();
            let results: Vec<Result<(), String>> =
                tipiti_hw::parallel_map(jobs, cores, |(r, p)| decode_block(&r, &p).map(|_| ()));
            for r in results { r?; }
        }
    }
    if !batch_recs.is_empty() {
        let payloads = reader.read_raw_blocks_batch(&batch_recs)?;
        let jobs: Vec<_> = batch_recs.into_iter().zip(payloads).collect();
        let results: Vec<Result<(), String>> =
            tipiti_hw::parallel_map(jobs, cores, |(r, p)| decode_block(&r, &p).map(|_| ()));
        for r in results { r?; }
    }
    Ok(())
}
