// Pre-compressed archive container guard: prompts users to unpack before recompressing.
use std::fs::File;
use std::io::Read;
use std::path::Path;
use tipiti_core::detect_precompressed_archive_kind;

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
    let Some(kind) = detect_precompressed_archive_kind(rel, &buf[..n]) else {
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

