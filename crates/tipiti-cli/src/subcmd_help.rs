// Focused per-subcommand -h / --help text (exit 0) for Tipiti CLI ergonomics.

pub fn has_help_flag(args: &[String]) -> bool {
    for a in args {
        if a == "--" {
            return false;
        }
        if a == "-h" || a == "--help" {
            return true;
        }
    }
    false
}

pub fn subcommand_help(cmd: &str) -> Option<&'static str> {
    let text = match cmd {
        "create" => "\
Usage: tipiti create <archive.tipiti> <path...> [options]

Create an indexed, streaming Tipiti v1 archive with ontology-aware transforms.

Options:
  --profile, --objective NAME   fast | balanced (default) | max-stream | archival | random-db | ultra | YAML objective
  --level N                     Override zstd level (1..=22)
  --block-size SIZE             Independent block size (64K..=128M, clamped to page)
  --config PATH                 Explicit tipiti.yaml (or TIPITI_CONFIG)
  --config-sha256 HEX           Verify YAML config SHA-256 (or TIPITI_CONFIG_SHA256)
  --config-md5 HEX              Verify YAML config MD5 (legacy)
  --recipient KEY|FILE          Encrypt for PQC hybrid recipient (ML-KEM-1024+X25519)
  --passphrase-file FILE        Passphrase file for Argon2id encryption
  --passphrase TEXT             Inline passphrase (or TIPITI_PASSPHRASE with --encrypt)
  --encrypt                     Enable Argon2id encryption from TIPITI_PASSPHRASE
  --raw-geom WxH:MODE           Headerless 16-bit .raw mode (rgb16|bayer16|gray16, le|be)
  --lossy PRESET | --quality N  Opt-in lossy media only (near|high|balanced|streaming, 1..=100)
  --lossy-scope SCOPE           all | video | image | audio (media only)
  --page-size SIZE              RAM batch size (default: auto)
  --threads N                   Worker thread limit (default: auto)
  --memory-limit SIZE           Soft RAM budget for dedup index (min 16M)
  --disk-swap                   Persist global dedup index on disk
  --dedup / --no-dedup          Force enable or disable block deduplication
  --disk-headroom SIZE          Free disk reserve required (default: 64M)
  --gpu / --no-gpu              Force or disable GPU zero-copy offload (Metal 4 / OpenCL)
  --gpu-mem-limit SIZE          Cap GPU offload memory budget (0 or min 16M)
  -h, --help                    Show this help message

Note: Headered RAW formats (DNG, TIFF, PPM, PGM, EXR, DPX) auto-detect.
      Headerless .raw files require --raw-geom WxH:MODE for dedicated RAW16 compression.
More: tipiti help profiles | tipiti help yaml | tipiti help crypto
",
        "inspect" => "\
Usage: tipiti inspect <file> [--raw-geom WxH:MODE] [--lossy PRESET|--quality N] [--lossy-scope SCOPE]

Inspect file format, entropy, container metadata, or planned Tipiti codec strategy.
Detects TPTI v1 / legacy TARL v1 / TPQE v1 encrypted archives without leaking filenames.

Options:
  --raw-geom WxH:MODE           Preview RAW16 codec strategy for headerless .raw files
  --lossy PRESET | --quality N  Preview opt-in lossy media policy
  --lossy-scope SCOPE           all | video | image | audio
  -h, --help                    Show this help message
",
        "list" => "\
Usage: tipiti list <archive> [--identity FILE] [--passphrase-file FILE] [--passphrase TEXT]

List archive entries (Tipiti v1, legacy .tarl v1, or POSIX ustar) from the central index.

Options:
  --identity FILE         Unlock TPQE v1 archive with PQC identity (or TIPITI_IDENTITY)
  --passphrase-file FILE  Unlock with Argon2id passphrase file
  --passphrase TEXT       Unlock with inline passphrase (or TIPITI_PASSPHRASE)
  -h, --help              Show this help message
",
        "extract" => "\
Usage: tipiti extract <archive.tipiti> [-C dir] [options] [entry...]

Extract entries atomically to temp files; rolls back all new files/dirs on any error.

Options:
  -C DIR                  Destination directory (default: .)
  --max-output SIZE       Max extracted bytes allowed (default: 1G)
  --disk-headroom SIZE    Free disk reserve required (default: 64M)
  --threads N             Worker thread limit (default: auto)
  --identity FILE         Unlock TPQE v1 archive with PQC identity (or TIPITI_IDENTITY)
  --passphrase-file FILE  Unlock with Argon2id passphrase file
  --passphrase TEXT       Unlock with inline passphrase (or TIPITI_PASSPHRASE)
  -h, --help              Show this help message
",
        "verify" => "\
Usage: tipiti verify <archive.tipiti> [options]

Verify header/footer reserved bytes, CRC32C, every 20-byte block header, contiguous
layout, per-block XXH64 checksums, and full decode (plus TPQE v1 AEAD when encrypted).

Options:
  --page-size SIZE        RAM batch size (default: auto)
  --threads N             Worker thread limit (default: auto)
  --identity FILE         Unlock TPQE v1 archive with PQC identity (or TIPITI_IDENTITY)
  --passphrase-file FILE  Unlock with Argon2id passphrase file
  --passphrase TEXT       Unlock with inline passphrase (or TIPITI_PASSPHRASE)
  -h, --help              Show this help message
",
        "mount" => "\
Usage: tipiti mount <archive.tipiti> [mountpoint] [options]

Mount archive read-only via loopback NFSv3 (zero extraction, decrypts TPQE v1 in RAM).

Options:
  --serve-only            Expose loopback NFSv3 without calling OS mount
  --cache-size SIZE       RAM LRU cache cap (default: auto)
  --buffer-size SIZE|auto Streaming read-ahead buffer target (default: auto)
  --workers N             Parallel decode worker count (default: auto)
  --readahead N           Prefetch block count override (default: 0 = auto)
  --max-clients N         Max concurrent NFSv3 clients (default: 64)
  --port PORT             Fixed loopback TCP port (default: 0 = ephemeral)
  --identity FILE         Unlock TPQE v1 archive with PQC identity (or TIPITI_IDENTITY)
  --passphrase-file FILE  Unlock with Argon2id passphrase file
  --passphrase TEXT       Unlock with inline passphrase (or TIPITI_PASSPHRASE)
  --remote-timeout SECS   HTTP Range timeout for https://, s3://, gs:// URIs
  --remote-retries N      Retry count for transient remote HTTP errors
  --remote-concurrency N  Parallel range fetch concurrency (1..=32)
  --allow-insecure-http   Allow non-loopback plain http:// URIs
  --no-sign-request       Skip AWS SigV4 / GCS OAuth2 signing for public buckets
  --s3-endpoint URL       Custom S3-compatible endpoint (R2/MinIO/OCI)
  --s3-region REGION      Override AWS signing region
  --s3-path-style         Use path-style S3 bucket URLs
  -h, --help              Show this help message
More: tipiti help mount
",
        "config" => "\
Usage: tipiti config <init|check|hash> [path] [options]

Generate, strictly validate, or compute SHA-256/MD5 checksums for tipiti.yaml.
More: tipiti help yaml
",
        "keygen" => "\
Usage: tipiti keygen [-o keyfile] [--force] | --pub-from keyfile

Generate a PQC hybrid identity (ML-KEM-1024 + X25519, mode 0600) or export its public key.
More: tipiti help crypto
",
        "index" => "\
Usage: tipiti index <build|info> [options]

Build or inspect a TIDX v1 sidecar search index (.tipiti.idx) with inverted index,
split-block Bloom filters, and timestamp/numeric zone maps. Encrypts with TPQE v1
automatically when the archive is encrypted.

Subcommands:
  build <archive.tipiti> [-o <out.idx>] [--threads N] [--identity FILE|--passphrase*]
  info <file.tipiti.idx> [--archive <archive.tipiti>] [--identity FILE|--passphrase*]
  -h, --help  Show this help message
",
        "search" => "\
Usage: tipiti search <archive|uri> <query...> [options]

Search logs, NDJSON, JSON-LD, and SQL text dumps without full extraction.
Supports local archives and remote https://, s3://, and gs:// HTTP Range URIs.

Options:
  --index PATH|URI        Explicit sidecar index path or URI (default: <archive>.idx)
  --since ISO-8601        Lower timestamp bound (inclusive, via zone maps)
  --until ISO-8601        Upper timestamp bound (inclusive, via zone maps)
  --entry SUBSTR          Filter archive entry path
  --limit N               Stop after N matching lines
  --count                 Print total match count only
  --json                  Emit NDJSON matches
  --stats                 Print pruning and byte-read telemetry to stderr
  --no-index              Bypass sidecar index and scan all blocks
  --threads N             Max parallel decode threads (default: adaptive governor / TIPITI_THREADS)
  --memory-limit SIZE     Cap in-flight decode memory (e.g. 64M, 256M)
  --identity FILE         Unlock TPQE v1 archive and sidecar (or TIPITI_IDENTITY)
  --passphrase-file FILE  Unlock with Argon2id passphrase file
  --passphrase TEXT       Unlock with inline passphrase (or TIPITI_PASSPHRASE)
  --remote-timeout SECS   HTTP Range timeout for remote URIs
  --allow-insecure-http   Allow non-loopback plain http:// URIs
  --no-sign-request       Skip AWS SigV4 / GCS OAuth2 signing
  --s3-endpoint URL       Custom S3-compatible endpoint
  --s3-region REGION      Override AWS signing region
  --s3-path-style         Use path-style S3 bucket URLs
  -h, --help              Show this help message
",
        "probe" => "\
Usage: tipiti probe [--json] [--gpu|--no-gpu] [--gpu-mem-limit SIZE]

Benchmark CPU multi-core vs GPU zero-copy dispatch (Metal 4 / OpenCL) and active SIMD kernels.

Options:
  --json                  Emit machine-readable host, cgroup, governor, and GPU telemetry
  --gpu / --no-gpu        Force or disable GPU dispatch in the governor plan
  --gpu-mem-limit SIZE    Cap GPU offload memory budget (0 or min 16M)
  -h, --help              Show this help message
",
        _ => return None,
    };
    Some(text)
}

