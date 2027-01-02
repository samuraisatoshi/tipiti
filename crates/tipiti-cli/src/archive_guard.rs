// Pre-compressed archive container guard: prompts users to unpack before recompressing.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use tipiti_core::{detect_precompressed_archive_kind, is_ustar_archive};

const MAX_TAR_MEMBERS: usize = 256;
const MAX_TAR_SCAN_BYTES: u64 = 64 * 1024 * 1024;

fn parse_octal_size(field: &[u8]) -> Option<u64> {
    let mut s = field;
    while let Some(&b) = s.first() {
        if b == b' ' || b == 0 { s = &s[1..]; } else { break; }
    }
    while let Some(&b) = s.last() {
        if b == b' ' || b == 0 { s = &s[..s.len() - 1]; } else { break; }
    }
    if s.is_empty() { return Some(0); }
    let mut val = 0u64;
    for &b in s {
        if !(b'0'..=b'7').contains(&b) { return None; }
        val = val.checked_mul(8)?.checked_add(u64::from(b - b'0'))?;
    }
    Some(val)
}

fn detect_tar_embedded_compressed(file: &mut File, head: &[u8]) -> Option<&'static str> {
    if !is_ustar_archive(head) {
        return None;
    }
    let (mut off, mut hdr, mut sample) = (0u64, [0u8; 512], [0u8; 4096]);
    for _ in 0..MAX_TAR_MEMBERS {
        if off >= MAX_TAR_SCAN_BYTES || file.seek(SeekFrom::Start(off)).is_err() {
            break;
        }
        if file.read_exact(&mut hdr).is_err() || hdr.iter().all(|&b| b == 0) {
            break;
        }
        let Some(size) = parse_octal_size(&hdr[124..136]) else {
            break;
        };
        let typeflag = hdr[156];
        if (typeflag == 0 || typeflag == b'0') && size >= 16 {
            let want = (size.min(sample.len() as u64)) as usize;
            if file.read_exact(&mut sample[..want]).is_ok() {
                let sl = &sample[..want];
                if !is_ustar_archive(sl) && detect_precompressed_archive_kind("", sl).is_some() {
                    return Some("TAR containing pre-compressed ZIP/GZIP streams");
                }
            }
        }
        let padded = size.saturating_add(511) / 512 * 512;
        off = off.saturating_add(512).saturating_add(padded);
    }
    None
}

fn unpack_hint(kind: &str, rel: &str) -> String {
    match kind {
        "ZIP" => format!("unzip {rel} -d ./unpacked"),
        "GZIP" => format!("gunzip -k {rel}"),
        "XZ" => format!("xz -dk {rel}"),
        "ZSTD" => format!("zstd -d {rel}"),
        "LZ4" => format!("lz4 -d {rel}"),
        "BZIP2" => format!("bunzip2 -k {rel}"),
        "7Z" => format!("7z x {rel}"),
        "RAR" => format!("unrar x {rel}"),
        _ => format!("tar -xf {rel}"),
    }
}

/// Checks whether an input is a pre-compressed archive container (not media).
pub fn check_precompressed_input(
    rel: &str,
    full_path: &Path,
    is_ultra: bool,
    allow_precompressed: bool,
) -> Result<(), String> {
    if allow_precompressed {
        return Ok(());
    }
    let mut file = File::open(full_path).map_err(|e| format!("open {}: {e}", full_path.display()))?;
    let mut buf = [0u8; 65_536];
    let n = file.read(&mut buf).map_err(|e| format!("read {}: {e}", full_path.display()))?;
    let kind = detect_precompressed_archive_kind(rel, &buf[..n])
        .or_else(|| detect_tar_embedded_compressed(&mut file, &buf[..n]));
    let Some(kind) = kind else {
        return Ok(());
    };
    let hint = unpack_hint(kind, rel);
    if is_ultra {
        return Err(format!(
            "'{rel}' is already compressed ({kind}). Tipiti does not recompress archive containers; \
             unpack it first ({hint}) for maximum compression, or pass --allow-precompressed-archives to store verbatim."
        ));
    }
    eprintln!(
        "tipiti: warning: '{rel}' is already compressed ({kind}); unpack it first ({hint}) \
         for better compression, or pass --allow-precompressed-archives to silence this warning (storing verbatim)."
    );
    Ok(())
}

