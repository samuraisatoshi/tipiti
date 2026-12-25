// Regression tests verifying bounds checks prevent OOM/overflow on malformed Tipiti archives.
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use tipiti_core::checksum::crc32c;
use tipiti_core::format::{
    ALGO_STORE, ArchiveReader, ArchiveWriter, BlockRecord, FOOTER_MAGIC, FOOTER_SIZE,
    FORMAT_VERSION, HEADER_MAGIC, HEADER_SIZE, ReaderLimits, TRANSFORM_NONE, encode_block_framed,
};
use tipiti_core::router::ContentKind;

fn temp_path(name: &str) -> PathBuf {
    let ns = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("tipiti_bounds_{name}_{ns}.tipiti"))
}

fn write_crafted(name: &str, payload: &[u8], idx: &[u8], entry_count: u32, ftr_override: Option<(u64, u64)>) -> PathBuf {
    let path = temp_path(name);
    let mut bytes = Vec::with_capacity(HEADER_SIZE + payload.len() + idx.len() + FOOTER_SIZE);
    let mut hdr = [0u8; HEADER_SIZE];
    hdr[0..6].copy_from_slice(HEADER_MAGIC);
    hdr[8] = 20;
    hdr[9] = 1;
    let hcrc = crc32c(&hdr[0..20]);
    hdr[20..24].copy_from_slice(&hcrc.to_le_bytes());
    bytes.extend_from_slice(&hdr);
    bytes.extend_from_slice(payload);
    let (ioff, isz) = ftr_override.unwrap_or(((HEADER_SIZE + payload.len()) as u64, idx.len() as u64));
    bytes.extend_from_slice(idx);
    let mut ftr = [0u8; FOOTER_SIZE];
    ftr[0..8].copy_from_slice(&ioff.to_le_bytes());
    ftr[8..16].copy_from_slice(&isz.to_le_bytes());
    ftr[16..20].copy_from_slice(&entry_count.to_le_bytes());
    ftr[20..24].copy_from_slice(&crc32c(idx).to_le_bytes());
    ftr[24..26].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
    ftr[28..32].copy_from_slice(FOOTER_MAGIC);
    bytes.extend_from_slice(&ftr);
    fs::write(&path, bytes).unwrap();
    path
}

fn push_block_rec(idx: &mut Vec<u8>, offset: u64, raw_len: u32, comp_len: u32) {
    idx.extend_from_slice(&offset.to_le_bytes());
    idx.extend_from_slice(&raw_len.to_le_bytes());
    idx.extend_from_slice(&comp_len.to_le_bytes());
    idx.extend_from_slice(&0u64.to_le_bytes());
    idx.push(TRANSFORM_NONE);
    idx.push(ALGO_STORE);
    idx.extend_from_slice(&0u16.to_le_bytes());
}

fn push_entry_rec(idx: &mut Vec<u8>, po: u32, pl: u32, first_blk: u32, blk_count: u32) {
    idx.extend_from_slice(&po.to_le_bytes());
    idx.extend_from_slice(&pl.to_le_bytes());
    idx.extend_from_slice(&0o644u32.to_le_bytes());
    idx.extend_from_slice(&0i64.to_le_bytes());
    idx.extend_from_slice(&0u64.to_le_bytes());
    idx.extend_from_slice(&0u64.to_le_bytes());
    idx.extend_from_slice(&first_blk.to_le_bytes());
    idx.extend_from_slice(&blk_count.to_le_bytes());
    idx.push(TRANSFORM_NONE);
    idx.push(ALGO_STORE);
    idx.extend_from_slice(&0u16.to_le_bytes());
}

#[test]
fn test_rejects_absurd_bcount_without_oom() {
    let mut idx = Vec::new();
    idx.extend_from_slice(&u32::MAX.to_le_bytes());
    idx.extend_from_slice(&0u32.to_le_bytes());
    let path = write_crafted("bcount_max", &[], &idx, 0, None);
    let err = ArchiveReader::open(&path).err().expect("expected error");
    let _ = fs::remove_file(&path);
    assert!(err.contains("exceeds limit") || err.contains("truncated"), "unexpected err: {err}");
}

#[test]
fn test_rejects_comp_len_exceeding_file_size() {
    let payload = [0u8; 32];
    let mut idx = Vec::new();
    idx.extend_from_slice(&1u32.to_le_bytes());
    push_block_rec(&mut idx, 84, 12, u32::MAX);
    idx.extend_from_slice(&0u32.to_le_bytes());
    let path = write_crafted("comp_len_max", &payload, &idx, 0, None);
    let err1 = ArchiveReader::open(&path).err().expect("expected error");
    let _ = fs::remove_file(&path);
    assert!(err1.contains("exceeds limit") || err1.contains("bounds"), "unexpected err: {err1}");

    let mut idx2 = Vec::new();
    idx2.extend_from_slice(&1u32.to_le_bytes());
    push_block_rec(&mut idx2, 84, 12, 13);
    idx2.extend_from_slice(&0u32.to_le_bytes());
    let path2 = write_crafted("comp_len_past_idx", &payload, &idx2, 0, None);
    let err2 = ArchiveReader::open(&path2).err().expect("expected error");
    let _ = fs::remove_file(&path2);
    assert!(err2.contains("bounds"), "unexpected err: {err2}");
}

#[test]
fn test_rejects_untrusted_block_record_in_read_raw_block_and_pread() {
    let path = temp_path("raw_block_guards");
    let mut w = ArchiveWriter::create(&path).unwrap();
    let pe = w.begin_entry("a.txt".into(), 0o644, 0).unwrap();
    let blk = encode_block_framed(ContentKind::TextOrCode, b"hello tipiti bounds", 3).unwrap();
    w.write_encoded_block(blk).unwrap();
    w.finish_entry(pe, 19, 0, TRANSFORM_NONE, ALGO_STORE);
    w.finish().unwrap();

    let mut r = ArchiveReader::open(&path).unwrap();
    let bad_records = [
        BlockRecord { offset: 84, raw_len: 10, comp_len: u32::MAX, xxh64: 0, transform_id: 0, algo_id: 0 },
        BlockRecord { offset: 0, raw_len: 10, comp_len: 4, xxh64: 0, transform_id: 0, algo_id: 0 },
        BlockRecord { offset: u64::MAX, raw_len: 10, comp_len: 4, xxh64: 0, transform_id: 0, algo_id: 0 },
        BlockRecord { offset: 84, raw_len: 10, comp_len: 1024, xxh64: 0, transform_id: 0, algo_id: 0 },
    ];
    for rec in &bad_records {
        assert!(r.read_raw_block(rec).is_err(), "read_raw_block accepted {rec:?}");
        assert!(r.read_raw_block_at(rec).is_err(), "read_raw_block_at accepted {rec:?}");
    }
    let _ = fs::remove_file(&path);
}

#[test]
fn test_rejects_footer_offset_overflow_and_absurd_entry_count() {
    let idx = [0u8; 8];
    let p1 = write_crafted("footer_ovf", &[], &idx, 0, Some((u64::MAX, 64)));
    let e1 = ArchiveReader::open(&p1).err().expect("expected overflow err");
    let _ = fs::remove_file(&p1);
    assert!(e1.contains("overflow"), "unexpected err: {e1}");

    let p2 = write_crafted("entry_max", &[], &idx, u32::MAX, None);
    let e2 = ArchiveReader::open(&p2).err().expect("expected entry limit err");
    let _ = fs::remove_file(&p2);
    assert!(e2.contains("exceeds limit") || e2.contains("truncated"), "unexpected err: {e2}");
}

#[test]
fn test_rejects_entry_block_range_and_path_bounds() {
    let mut idx = Vec::new();
    idx.extend_from_slice(&0u32.to_le_bytes());
    push_entry_rec(&mut idx, 0, 1, u32::MAX, 2);
    idx.extend_from_slice(&1u32.to_le_bytes());
    idx.push(b'a');
    let p1 = write_crafted("blk_range", &[], &idx, 1, None);
    let e1 = ArchiveReader::open(&p1).err().expect("expected range err");
    let _ = fs::remove_file(&p1);
    assert!(e1.contains("range"), "unexpected err: {e1}");

    let mut idx2 = Vec::new();
    idx2.extend_from_slice(&0u32.to_le_bytes());
    push_entry_rec(&mut idx2, 100, 50, 0, 0);
    idx2.extend_from_slice(&1u32.to_le_bytes());
    idx2.push(b'a');
    let p2 = write_crafted("path_oob", &[], &idx2, 1, None);
    let e2 = ArchiveReader::open(&p2).err().expect("expected path oob err");
    let _ = fs::remove_file(&p2);
    assert!(e2.contains("path offset"), "unexpected err: {e2}");
}

#[test]
fn test_open_with_limits_enforces_configurable_ceilings() {
    let path = temp_path("custom_limits");
    let mut w = ArchiveWriter::create(&path).unwrap();
    let pe = w.begin_entry("doc.bin".into(), 0o644, 0).unwrap();
    let b1 = encode_block_framed(ContentKind::Binary, &[1u8; 64], 3).unwrap();
    let b2 = encode_block_framed(ContentKind::Binary, &[2u8; 64], 3).unwrap();
    let min_comp = b1.payload.len().min(b2.payload.len()) as u32;
    w.write_encoded_block(b1).unwrap();
    w.write_encoded_block(b2).unwrap();
    w.finish_entry(pe, 128, 0, TRANSFORM_NONE, ALGO_STORE);
    w.finish().unwrap();

    assert!(ArchiveReader::open(&path).is_ok());
    let base = ReaderLimits::default();
    let cases = [
        ReaderLimits { max_index_bytes: 16, ..base },
        ReaderLimits { max_blocks: 1, ..base },
        ReaderLimits { max_entries: 0, ..base },
        ReaderLimits { max_block_comp_len: min_comp.saturating_sub(1), ..base },
        ReaderLimits { max_block_raw_len: 32, ..base },
    ];
    for lim in cases {
        assert!(ArchiveReader::open_with_limits(&path, lim).is_err(), "accepted {lim:?}");
    }
    let _ = fs::remove_file(&path);
}
