// Streaming encoder for executables, shared libraries, Fat Mach-O, static archives, and fonts.
use crate::profile::{CompressionPolicy, DomainType};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use tipiti_core::bin_bcj::{self, BinFormat};
use tipiti_core::format::{EncodedBlock, encode_bin_block_framed};
use tipiti_core::{
    ALGO_MULTIPLANE, ALGO_STORE, ArchiveWriter, TRANSFORM_BIN_HOMOLOGY, TRANSFORM_NONE, Xxh64Hasher,
};

pub type StreamSummary = (u64, u64, (u8, u8));

fn is_macho_slice(f: &mut File, off: u64) -> bool {
    let mut magic = [0u8; 4];
    if f.seek(SeekFrom::Start(off)).is_err() || f.read_exact(&mut magic).is_err() {
        return false;
    }
    matches!(
        u32::from_le_bytes(magic),
        0xFEED_FACF | 0xCF_FA_ED_FE | 0xFEED_FACE | 0xCE_FA_ED_FE
    )
}

/// Streams recognized binary containers with ARM64-only BCJ slice alignment.
pub fn try_stream_binary(
    full_path: &Path,
    policy: &CompressionPolicy,
    page_size: usize,
    writer: &mut ArchiveWriter,
    cores: usize,
    archive_path: &Path,
    headroom: u64,
) -> Result<Option<StreamSummary>, String> {
    let bpol = policy.resolve(DomainType::Binary);
    let bin_block_size = bpol.effective_block_size(DomainType::Binary, page_size);
    let zstd_level = bpol.level;
    let mut f = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let file_size = f.metadata().map_err(|e| format!("stat {}: {e}", full_path.display()))?.len();
    if file_size < 4096 { return Ok(None); }
    let mut head = vec![0u8; file_size.min(4096) as usize];
    f.read_exact(&mut head).map_err(|e| format!("read {}: {e}", full_path.display()))?;
    let Some(fmt) = bin_bcj::detect_bin_format(&head) else { return Ok(None); };

    let mut arm64_ranges = bin_bcj::arm64_ranges_for_file(&head, file_size);
    if fmt == BinFormat::FatMachO {
        arm64_ranges.retain(|&(off, _)| is_macho_slice(&mut f, off));
    }
    f.seek(SeekFrom::Start(0)).map_err(|e| format!("rewind {}: {e}", full_path.display()))?;

    let mut hasher = Xxh64Hasher::new(0);
    let (mut first_meta, mut used_bin) = (None, false);
    let batch_cap = cores.clamp(1, 4);
    let mut offset = 0u64;

    while offset < file_size {
        let mut jobs = Vec::with_capacity(batch_cap);
        let mut est_bytes = 0u64;
        for _ in 0..batch_cap {
            if offset >= file_size { break; }
            let take = (file_size - offset).min(bin_block_size as u64) as usize;
            let mut raw = vec![0u8; take];
            f.read_exact(&mut raw).map_err(|e| format!("read {}: {e}", full_path.display()))?;
            hasher.update(&raw);
            let slices = bin_bcj::slices_in_block(&arm64_ranges, offset, take);
            offset += take as u64;
            est_bytes += take as u64;
            jobs.push((raw, slices));
        }
        tipiti_hw::check_disk_headroom(archive_path, est_bytes, headroom)?;
        let encoded: Vec<Result<EncodedBlock, String>> =
            tipiti_hw::parallel_map(jobs, cores, |(raw, slices)| {
                encode_bin_block_framed(&raw, &slices, zstd_level)
            });
        for r in encoded {
            let rec = writer.write_encoded_block(r?)?;
            if rec.transform_id == TRANSFORM_BIN_HOMOLOGY && rec.algo_id == ALGO_MULTIPLANE {
                used_bin = true;
                first_meta = Some((TRANSFORM_BIN_HOMOLOGY, ALGO_MULTIPLANE));
            } else if !used_bin && first_meta.is_none() {
                first_meta = Some((rec.transform_id, rec.algo_id));
            }
        }
    }
    Ok(Some((file_size, hasher.finish(), first_meta.unwrap_or((TRANSFORM_NONE, ALGO_STORE)))))
}
