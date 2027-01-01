// Content-type classifier, 4 KiB Shannon entropy probe, ustar detector, and path sanitizer.
use std::path::{Component, Path};

pub const ENTROPY_STORE_THRESHOLD: f32 = 7.75;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    PreCompressed,
    StructuredNdjson,
    CloudLog,
    Raw16Image,
    RawImage,
    RawVideoAvi,
    RawVideoMedia,
    PcmAudio,
    TextOrCode,
    Binary,
}

pub fn shannon_entropy(sample: &[u8]) -> f32 {
    if sample.is_empty() {
        return 0.0;
    }
    let mut hist = [0u32; 256];
    for &b in sample {
        hist[b as usize] += 1;
    }
    let inv = 1.0f32 / sample.len() as f32;
    let mut ent = 0.0f32;
    for &c in &hist {
        if c > 0 {
            let p = c as f32 * inv;
            ent -= p * p.log2();
        }
    }
    ent
}

pub fn is_precompressed_magic(head: &[u8]) -> bool {
    if detect_precompressed_archive_kind("", head).is_some() && !is_ustar_archive(head) {
        return true;
    }
    if head.len() >= 4
        && (head.starts_with(b"\x89PNG")
            || (head.len() >= 12 && head.starts_with(b"RIFF") && &head[8..12] == b"WEBP"))
    {
        return true;
    }
    if head.len() >= 3 && head.starts_with(b"\xFF\xD8\xFF") {
        return true;
    }
    head.len() >= 12 && &head[4..8] == b"ftyp"
}

/// Detects already-compressed archive containers (excludes compressed media formats).
pub fn detect_precompressed_archive_kind(_name: &str, head: &[u8]) -> Option<&'static str> {
    if head.len() >= 4 {
        if head.starts_with(b"PK\x03\x04") || head.starts_with(b"PK\x05\x06") {
            return Some("ZIP");
        }
        if head.starts_with(b"\xFD7zXZ") {
            return Some("XZ");
        }
        if head.starts_with(b"\x28\xB5\x2F\xFD") {
            return Some("ZSTD");
        }
        if head.starts_with(b"\x04\x22\x4D\x18") {
            return Some("LZ4");
        }
        if head.starts_with(b"BZh") && matches!(head.get(3), Some(b'1'..=b'9')) {
            return Some("BZIP2");
        }
    }
    if head.len() >= 6 && head.starts_with(b"\x37\x7A\xBC\xAF\x27\x1C") {
        return Some("7Z");
    }
    if head.len() >= 6 && head.starts_with(b"Rar!\x1A\x07") {
        return Some("RAR");
    }
    if head.len() >= 3 && head.starts_with(b"\x1F\x8B\x08") {
        return Some("GZIP");
    }
    if is_ustar_archive(head) {
        let scan = &head[..head.len().min(65_536)];
        let mut off = 512usize;
        while off + 4 <= scan.len() {
            let chunk = &scan[off..];
            if chunk.starts_with(b"PK\x03\x04") || chunk.starts_with(b"\x1F\x8B\x08") {
                return Some("TAR containing pre-compressed ZIP/GZIP streams");
            }
            if chunk.len() >= 256 && shannon_entropy(&chunk[..chunk.len().min(4096)]) > 7.80 {
                return Some("TAR containing pre-compressed ZIP/GZIP streams");
            }
            off += 512;
        }
    }
    None
}

pub fn is_ustar_archive(head: &[u8]) -> bool {
    head.len() >= 263 && (&head[257..263] == b"ustar\0" || &head[257..263] == b"ustar ")
}

/// Content-based NDJSON detector handling BOM, whitespace, CRLF, and oversized lines.
pub fn looks_like_ndjson(data: &[u8]) -> bool {
    let mut s = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    while let Some(&b) = s.first() {
        if matches!(b, b' ' | b'\t' | b'\r' | b'\n') { s = &s[1..]; } else { break; }
    }
    if !s.starts_with(b"{") { return false; }
    let window = s.get(..s.len().min(65_536)).unwrap_or(s);
    let mut valid_lines = 0usize;
    let mut saw_any = false;
    for raw_ln in window.split(|&b| b == b'\n') {
        let ln = raw_ln.trim_ascii();
        if ln.is_empty() { continue; }
        // Ignore a truncated trailing line inside the probe window.
        if !ln.ends_with(b"}") && saw_any && raw_ln.as_ptr() as usize + raw_ln.len() == window.as_ptr() as usize + window.len() {
            break;
        }
        if !ln.starts_with(b"{") || !ln.ends_with(b"}") { return false; }
        let inner = ln.get(1..ln.len() - 1).unwrap_or(b"").trim_ascii();
        if !inner.is_empty() && !inner.starts_with(b"\"") { return false; }
        if !inner.is_empty() && !inner.contains(&b':') { return false; }
        saw_any = true;
        valid_lines += 1;
        if valid_lines >= 12 { break; }
    }
    valid_lines >= 2
}

pub fn classify(name: &str, data: &[u8]) -> ContentKind {
    if crate::avi_codec::parse_avi_header_prefix(data).is_some() {
        return ContentKind::RawVideoAvi;
    }
    if crate::video_demux::parse_video_header_prefix(data).is_some() {
        return ContentKind::RawVideoMedia;
    }
    if is_precompressed_magic(data) {
        return ContentKind::PreCompressed;
    }
    if crate::pcm_codec::parse_wav_pcm_header(data).is_some()
        || crate::audio_demux::parse_audio_header_prefix(data).is_some()
    {
        return ContentKind::PcmAudio;
    }
    if crate::raw16_codec::parse_pnm16_header(data).is_some() {
        return ContentKind::Raw16Image;
    }
    if crate::image_demux::parse_image_header_prefix(name, data).is_some() {
        return ContentKind::RawImage;
    }
    let sample = &data[..data.len().min(4096)];
    if sample.len() >= 256 && shannon_entropy(sample) > ENTROPY_STORE_THRESHOLD {
        return ContentKind::PreCompressed;
    }
    if data.starts_with(b"P6") {
        return ContentKind::RawImage;
    }
    let lower = name.to_ascii_lowercase();
    let trimmed = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data).trim_ascii_start();
    if looks_like_ndjson(data)
        || ((lower.ends_with(".ndjson") || lower.ends_with(".jsonl")) && trimmed.starts_with(b"{"))
    {
        return ContentKind::StructuredNdjson;
    }
    if !sample.is_empty() && sample.iter().all(|&b| b == b'\n' || b == b'\r' || b == b'\t' || b >= 0x20) {
        if crate::log_template::looks_like_cloud_log(sample) {
            return ContentKind::CloudLog;
        }
        return ContentKind::TextOrCode;
    }
    ContentKind::Binary
}

/// Detects random-access binary database containers (`sqlite3`, `duckdb`, `parquet`).
pub fn detect_random_db_kind(head: &[u8]) -> Option<&'static str> {
    if head.starts_with(b"SQLite format 3\0") {
        return Some("sqlite3");
    }
    if head.len() >= 12 && &head[8..12] == b"DUCK" {
        return Some("duckdb");
    }
    if head.starts_with(b"PAR1") {
        return Some("parquet");
    }
    None
}

/// Validates archive entry paths to prevent path traversal and absolute writes.
pub fn validate_entry_path(raw: &str) -> Result<(), String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("empty or NUL-containing archive path".into());
    }
    if raw.starts_with('/') || raw.starts_with('\\') {
        return Err(format!("absolute path rejected: {raw}"));
    }
    let bytes = raw.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return Err(format!("drive-prefixed path rejected: {raw}"));
    }
    for comp in Path::new(raw).components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("unsafe path traversal rejected: {raw}"));
            }
            Component::CurDir | Component::Normal(_) => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_path_validation() {
        assert!(validate_entry_path("dir/file.txt").is_ok());
        assert!(validate_entry_path("../evil").is_err());
        assert!(validate_entry_path("a/../../evil").is_err());
        assert!(validate_entry_path("/etc/passwd").is_err());
        assert!(validate_entry_path("C:\\Windows\\system32").is_err());
        assert!(validate_entry_path("bad\0name").is_err());
    }

    #[test]
    fn test_ustar_and_magic_detection() {
        let mut tar_hdr = vec![0u8; 512];
        tar_hdr[257..263].copy_from_slice(b"ustar\0");
        assert!(is_ustar_archive(&tar_hdr));
        assert!(is_precompressed_magic(b"\x89PNG\r\n\x1a\n"));
        assert!(is_precompressed_magic(b"\x00\x00\x00\x18ftypisom"));
        assert!(is_precompressed_magic(b"RIFF\x10\x00\x00\x00WEBP"));
        assert!(!is_precompressed_magic(b"RIFF\x10\x00\x00\x00WAVEfmt "));
        let mut wav = b"RIFF\x24\x00\x00\x00WAVEfmt \x10\x00\x00\x00\x01\x00\x02\x00\x80\xbb\x00\x00\x00e\x04\x00\x06\x00\x18\x00data\x00\x00\x00\x00".to_vec();
        wav.extend(std::iter::repeat_n(0u8, 512));
        assert_eq!(classify("audio.wav", &wav), ContentKind::PcmAudio);
        let avi = crate::avi_codec::build_synth_avi(64, 48, 2);
        assert_eq!(classify("clip.avi", &avi), ContentKind::RawVideoAvi);
    }
}
