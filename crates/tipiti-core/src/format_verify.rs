// Strict reserved-byte and physical block-header validation for Tipiti v1 / TPQE v1.
use crate::format::{BLOCK_HDR_SIZE, BlockRecord, FOOTER_SIZE, HEADER_SIZE};
use crate::format_crypto::{rd_u32, rd_u64};
use crate::source::ArchiveSource;

pub(crate) fn validate_header_reserved(hdr: &[u8; HEADER_SIZE], encrypted: bool) -> Result<(), String> {
    if hdr[10..12] != [0, 0] {
        return Err("non-zero reserved0 bytes in Tipiti header".into());
    }
    let res_start = if encrypted { 28 } else { 24 };
    if hdr[res_start..HEADER_SIZE].iter().any(|&b| b != 0) {
        return Err("non-zero reserved bytes in Tipiti header".into());
    }
    Ok(())
}

pub(crate) fn validate_footer_reserved(ftr: &[u8; FOOTER_SIZE]) -> Result<(), String> {
    if ftr[26..28] != [0, 0] {
        return Err("non-zero reserved bytes in Tipiti footer".into());
    }
    Ok(())
}

pub(crate) fn validate_index_reserved(bytes: &[u8], label: &str) -> Result<(), String> {
    if bytes.iter().any(|&b| b != 0) {
        return Err(format!("non-zero reserved bytes in {label}"));
    }
    Ok(())
}

pub(crate) fn validate_block_header(
    bh: &[u8; BLOCK_HDR_SIZE],
    rec: &BlockRecord,
    encrypted: bool,
) -> Result<(), String> {
    let raw_len = rd_u32(bh, 0)?;
    let comp_len = rd_u32(bh, 4)?;
    if comp_len != rec.comp_len {
        return Err(format!("block header comp_len mismatch at offset {}", rec.offset));
    }
    if encrypted {
        if raw_len != 0 || bh[8..BLOCK_HDR_SIZE].iter().any(|&b| b != 0) {
            return Err(format!("non-zero reserved fields in TPQE block header at offset {}", rec.offset));
        }
        return Ok(());
    }
    let xxh64 = rd_u64(bh, 8)?;
    if raw_len != rec.raw_len || xxh64 != rec.xxh64 || bh[16] != rec.transform_id || bh[17] != rec.algo_id {
        return Err(format!("block header metadata mismatch at offset {}", rec.offset));
    }
    if bh[18..20] != [0, 0] {
        return Err(format!("non-zero reserved block header flags at offset {}", rec.offset));
    }
    Ok(())
}

/// Validates every physical 20-byte block header and contiguous layout from `data_start` to `index_offset`.
pub(crate) fn verify_physical_blocks(
    source: &dyn ArchiveSource,
    data_start: u64,
    index_offset: u64,
    encrypted: bool,
    unique_recs: &[BlockRecord],
) -> Result<(), String> {
    let mut sorted: Vec<&BlockRecord> = unique_recs.iter().collect();
    sorted.sort_by_key(|r| r.offset);
    let mut cursor = data_start;
    let mut hdr_ranges = Vec::with_capacity(sorted.len());
    for rec in &sorted {
        let hdr_off = rec.offset.checked_sub(BLOCK_HDR_SIZE as u64).ok_or("block header underflow")?;
        if hdr_off != cursor {
            return Err(format!(
                "non-contiguous block layout at offset {} (expected {})",
                hdr_off, cursor
            ));
        }
        hdr_ranges.push((hdr_off, BLOCK_HDR_SIZE));
        cursor = rec.offset.checked_add(rec.comp_len as u64).ok_or("block layout overflow")?;
    }
    if cursor != index_offset {
        return Err(format!(
            "unverified trailing bytes before index (cursor={cursor}, index_offset={index_offset})"
        ));
    }
    let headers = source.read_ranges(&hdr_ranges)?;
    for (rec, raw_bh) in sorted.iter().zip(headers.iter()) {
        let bh: &[u8; BLOCK_HDR_SIZE] = raw_bh.as_slice().try_into().map_err(|_| "short block header")?;
        validate_block_header(bh, rec, encrypted)?;
    }
    Ok(())
}

