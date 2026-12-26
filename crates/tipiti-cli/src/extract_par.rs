// Bounded-RAM parallel entry extraction with strict in-order output and XXH64 verification.
use std::io::Write;
use tipiti_core::format::{ALGO_MULTIPLANE, BlockRecord, decode_block};
use tipiti_core::{ArchiveEntry, ArchiveReader, Xxh64Hasher};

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
        let mut jobs = Vec::with_capacity(batch_end - idx);
        for rec in &recs[idx..batch_end] {
            let payload = reader.read_raw_block_at(rec)?;
            jobs.push((rec.clone(), payload));
        }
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
