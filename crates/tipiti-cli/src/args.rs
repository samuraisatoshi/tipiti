// CLI flag parsing for tipiti inspect, create, extract, and verify commands.
use crate::config_hash::{ConfigChecksum, parse_md5_hex, parse_sha256_hex};
use crate::config_yaml;
use crate::crypto_cli::{CryptoCreateArgs, CryptoOpenArgs, parse_create_crypto_flag, parse_open_crypto_flag};
use crate::profile::{BuiltinProfile, CompressionPolicy, validate_block_size, validate_level};
use std::path::PathBuf;
use tipiti_core::{
    ALGO_CM_NEURAL, ALGO_EC_DAG_REPAIR, ALGO_LF_WT_BWT, ALGO_LOSSY, ALGO_MULTIPLANE, ALGO_PIC16_CM,
    ALGO_STORE, ALGO_VOL3D_NLMS,
    LossyConfig, LossyPreset, LossyScope, Raw16Mode, ResourceConfig, TRANSFORM_AUDIO_MEDIA,
    TRANSFORM_BIN_HOMOLOGY, TRANSFORM_IMAGE_MEDIA, TRANSFORM_LOG_TEMPLATE_COL,
    TRANSFORM_NDJSON_V2, TRANSFORM_ONTOLOGY_COLUMNAR, TRANSFORM_PCM_AUDIO, TRANSFORM_RAW16_MEDIA,
    TRANSFORM_STRUCT_AUTO, TRANSFORM_TENSOR_AUTO, TRANSFORM_TEXT_TEMPLATE_V2, TRANSFORM_ULTRA_PP,
    TRANSFORM_VIDEO_AVI, TRANSFORM_VIDEO_MEDIA, format_size, parse_size,
};

pub fn usage() -> &'static str {
    "Usage: tipiti <command> [options]\n\
     \n\
     Commands:\n\
       create <archive.tipiti> <path...>      Create an indexed Tipiti v1 archive (streaming)\n\
       inspect <file>                         Inspect container format, dtypes, and strategy\n\
       list <archive>                         List entries (Tipiti v1, legacy .tarl, ustar)\n\
       extract <archive> [-C dir] [entry...]  Extract archive safely with output limits\n\
       verify <archive.tipiti>                Verify CRC32C and block XXH64 in paged batches\n\
       mount <archive> [mnt] [options]        Mount archive read-only via loopback NFSv3\n\
       config <init|check|hash> ...         Generate, validate, or hash tipiti.yaml\n\
       index <build|info> ...                 Build or inspect .tipiti.idx search sidecar\n\
       search <archive|uri> <query...>        Block-pruned search (local & HTTP Range)\n\
       keygen [-o key] [--pub-from key]       Generate or export PQC hybrid identity\n\
       probe                                  Benchmark CPU multi-core vs GPU zero-copy\n\
     \n\
     Embedded help topics: agent, yaml, profiles, crypto, mount, format\n\
     \n\
     Resource, Profile, Lossy & Safety Flags:\n\
       --profile NAME         Profile (fast|balanced|max-stream|archival|random-db|ultra) or YAML objective\n\
       --objective NAME       Alias for --profile\n\
       --level N              Override zstd compression level 1..22\n\
       --block-size SIZE      Override independent block size (64K..128M, clamped to page)\n\
       --config PATH          Explicit YAML config file (or set TIPITI_CONFIG env var)\n\
       --config-sha256 HEX    Verify YAML config SHA-256 (or TIPITI_CONFIG_SHA256)\n\
       --config-md5 HEX       Verify YAML config MD5 (or TIPITI_CONFIG_MD5; legacy)\n\
       --recipient KEY|FILE   Encrypt for PQC hybrid recipient (ML-KEM-1024+X25519)\n\
       --identity FILE        Unlock encrypted archive with PQC identity (TIPITI_IDENTITY)\n\
       --passphrase-file FILE Passphrase file for Argon2id encrypt/unlock\n\
       --passphrase TEXT      Inline passphrase for Argon2id (or TIPITI_PASSPHRASE)\n\
       --encrypt              Enable Argon2id encryption using TIPITI_PASSPHRASE\n\
       --page-size SIZE       RAM page batch size (default: auto 16M/64M/256M by RAM)\n\
       --threads N            Limit worker threads for create/extract/verify (default: auto)\n\
       --memory-limit SIZE    Soft RAM budget for dedup index (min 16M)\n\
       --disk-swap            Persist global dedup index on disk with bounded RAM cache\n\
       --dedup / --no-dedup   Force enable or disable block deduplication\n\
       --disk-headroom SIZE   Free disk reserve required before writes (default 64M)\n\
       --max-output SIZE      Max bytes allowed during extract (default 1G)\n\
       --buffer-size SIZE     Mount streaming read-ahead buffer (default: auto)\n\
       --lossy PRESET         Opt-in lossy media mode (near|high|balanced|streaming)\n\
       --quality N            Opt-in lossy media quality 1..100 (default: 100 lossless)\n\
       --lossy-scope SCOPE    Limit lossy mode (all|video|image|audio; media only)\n\
       --raw-geom WxH:MODE    16-bit raw mode (rgb16/bayer16/gray16) for headerless .raw\n\
       --gpu / --no-gpu       Force or disable Metal 4 zero-copy chunk pre-filter\n\
       --allow-precompressed-archives  Store ZIP/GZ/XZ/ZST/7Z/RAR verbatim without error/warning\n\
       -V, --version          Show version information\n\
       -h, --help             Show this help message\n"
}

pub fn transform_label(t: u8) -> &'static str {
    match t {
        TRANSFORM_ONTOLOGY_COLUMNAR => "col",
        TRANSFORM_RAW16_MEDIA => "r16",
        TRANSFORM_TENSOR_AUTO => "tns",
        TRANSFORM_LOG_TEMPLATE_COL => "log",
        TRANSFORM_STRUCT_AUTO => "str",
        TRANSFORM_TEXT_TEMPLATE_V2 => "tpl",
        TRANSFORM_PCM_AUDIO => "pcm",
        TRANSFORM_VIDEO_AVI | TRANSFORM_VIDEO_MEDIA => "vid",
        TRANSFORM_IMAGE_MEDIA => "img",
        TRANSFORM_AUDIO_MEDIA => "aud",
        TRANSFORM_BIN_HOMOLOGY => "bin",
        TRANSFORM_NDJSON_V2 => "jsn",
        TRANSFORM_ULTRA_PP => "upp",
        _ => "raw",
    }
}

pub fn algo_label(a: u8) -> &'static str {
    match a {
        ALGO_STORE => "store",
        ALGO_MULTIPLANE => "auto",
        ALGO_LOSSY => "lossy",
        ALGO_LF_WT_BWT => "lfwt",
        ALGO_VOL3D_NLMS => "v3d",
        ALGO_EC_DAG_REPAIR => "edr",
        ALGO_CM_NEURAL => "cm4n",
        ALGO_PIC16_CM => "pc16",
        _ => "zstd",
    }
}

pub type RawGeom = (u32, u32, Raw16Mode);

pub struct CreateOpts {
    pub archive: PathBuf,
    pub inputs: Vec<PathBuf>,
    pub cfg: ResourceConfig,
    pub raw_geom: Option<RawGeom>,
    pub policy: CompressionPolicy,
    pub threads: Option<usize>,
    pub crypto: CryptoCreateArgs,
    pub cli_dedup_explicit: bool,
    pub build_index: bool,
    pub allow_precompressed_archives: bool,
}

fn finalize_lossy(
    preset: Option<LossyPreset>,
    quality: Option<u8>,
    scope: Option<LossyScope>,
) -> Result<LossyConfig, String> {
    if preset.is_some() && quality.is_some() {
        return Err("cannot combine --lossy and --quality".into());
    }
    if preset.is_none() && quality.is_none() {
        if scope.is_some() {
            return Err("--lossy-scope requires --lossy or --quality".into());
        }
        return Ok(LossyConfig::lossless());
    }
    let eff_scope = scope.unwrap_or_default();
    if let Some(p) = preset {
        return Ok(LossyConfig::from_preset(p, eff_scope));
    }
    let Some(q) = quality else {
        return Ok(LossyConfig::lossless());
    };
    let cfg = LossyConfig::from_quality(q, eff_scope)?;
    if !cfg.is_enabled() && scope.is_some() {
        return Err("--lossy-scope cannot be used with --quality 100 (lossless)".into());
    }
    Ok(cfg)
}

pub struct ExtractOpts {
    pub archive: String,
    pub dest: PathBuf,
    pub wanted: Vec<String>,
    pub max_output: u64,
    pub disk_headroom: u64,
    pub threads: Option<usize>,
    pub crypto: CryptoOpenArgs,
    pub remote: crate::remote_cli::RemoteOpenArgs,
}

pub struct VerifyOpts {
    pub archive: String,
    pub page_size: usize,
    pub threads: Option<usize>,
    pub crypto: CryptoOpenArgs,
    pub remote: crate::remote_cli::RemoteOpenArgs,
}

pub struct MountOpts {
    pub archive: String,
    pub mountpoint: Option<PathBuf>,
    pub cache_bytes: usize,
    pub buffer_bytes: Option<usize>,
    pub workers: usize,
    pub readahead: usize,
    pub max_clients: usize,
    pub port: u16,
    pub serve_only: bool,
    pub crypto: CryptoOpenArgs,
    pub remote: crate::remote_cli::RemoteOpenArgs,
}

fn parse_threads(raw: &str) -> Result<usize, String> {
    let n: usize = raw.parse().map_err(|_| "invalid --threads (expected integer >= 1)")?;
    if n == 0 {
        return Err("--threads must be >= 1".into());
    }
    Ok(n)
}

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("{flag} requires a value"))
}

pub fn parse_raw_geom(spec: &str) -> Result<RawGeom, String> {
    let (dims, mode_s) = spec.split_once(':').ok_or("raw-geom must be WxH:MODE")?;
    let (ws, hs) = dims.split_once('x').or_else(|| dims.split_once('X')).ok_or("raw-geom dims must be WxH")?;
    let w: u32 = ws.parse().map_err(|_| "invalid raw-geom width")?;
    let h: u32 = hs.parse().map_err(|_| "invalid raw-geom height")?;
    if w == 0 || h == 0 {
        return Err("raw-geom dimensions must be positive".into());
    }
    let mode = match mode_s.to_ascii_lowercase().as_str() {
        "rgb16" | "rgb16le" => Raw16Mode::Rgb16Le,
        "rgb16be" => Raw16Mode::Rgb16Be,
        "bayer16" | "bayer16le" => Raw16Mode::Bayer16Le,
        "bayer16be" => Raw16Mode::Bayer16Be,
        "gray16" | "gray16le" => Raw16Mode::Gray16Le,
        "gray16be" => Raw16Mode::Gray16Be,
        other => return Err(format!("unknown raw-geom mode '{other}'")),
    };
    Ok((w, h, mode))
}

pub fn parse_inspect(args: &[String]) -> Result<(PathBuf, Option<RawGeom>, LossyConfig), String> {
    let (mut raw_geom, mut preset, mut quality, mut scope) = (None, None, None, None);
    let mut positional = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--raw-geom" => raw_geom = Some(parse_raw_geom(next_val(args, &mut i, "--raw-geom")?)?),
            "--lossy" => preset = Some(LossyPreset::parse(next_val(args, &mut i, "--lossy")?)?),
            "--quality" => {
                quality = Some(next_val(args, &mut i, "--quality")?.parse::<u8>().map_err(|_| "invalid --quality (expected 1..=100)")?);
            }
            "--lossy-scope" => scope = Some(LossyScope::parse(next_val(args, &mut i, "--lossy-scope")?)?),
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for inspect")),
            p => positional.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if positional.len() != 1 {
        return Err("usage: tipiti inspect <file> [--raw-geom WxH:MODE] [--lossy PRESET|--quality N] [--lossy-scope SCOPE]".into());
    }
    Ok((positional.remove(0), raw_geom, finalize_lossy(preset, quality, scope)?))
}

pub fn parse_create(args: &[String], mut cfg: ResourceConfig) -> Result<CreateOpts, String> {
    let mut positional = Vec::new();
    let (mut raw_geom, mut preset, mut quality, mut scope, mut threads) = (None, None, None, None, None);
    let (mut profile_name, mut cli_level, mut cli_block, mut config_path) = (None, None, None, None::<PathBuf>);
    let (mut cfg_sha256, mut cfg_md5, mut crypto) = (None, None, CryptoCreateArgs::default());
    let (mut cli_page, mut cli_mem, mut cli_hdr, mut cli_dedup, mut cli_swap, mut cli_gpu, mut cli_index, mut cli_allow_pc) =
        (false, false, false, false, false, false, false, false);
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--profile" | "--objective" => profile_name = Some(next_val(args, &mut i, "--profile")?.to_string()),
            "--level" => {
                let raw = next_val(args, &mut i, "--level")?;
                let l: i32 = raw.parse().map_err(|_| "invalid --level (expected 1..=19)")?;
                cli_level = Some(validate_level(l)?);
            }
            "--block-size" => {
                let b = parse_size(next_val(args, &mut i, "--block-size")?)? as usize;
                cli_block = Some(validate_block_size(b)?);
            }
            "--config" => config_path = Some(PathBuf::from(next_val(args, &mut i, "--config")?)),
            "--config-sha256" => cfg_sha256 = Some(parse_sha256_hex(next_val(args, &mut i, "--config-sha256")?)?),
            "--config-md5" => cfg_md5 = Some(parse_md5_hex(next_val(args, &mut i, "--config-md5")?)?),
            f @ ("--recipient" | "--passphrase" | "--passphrase-file") => {
                let v = next_val(args, &mut i, f)?;
                parse_create_crypto_flag(f, Some(v), &mut crypto)?;
            }
            "--encrypt" => { parse_create_crypto_flag("--encrypt", None, &mut crypto)?; }
            "--page-size" => { cfg.page_size = parse_size(next_val(args, &mut i, "--page-size")?)? as usize; cli_page = true; }
            "--threads" => threads = Some(parse_threads(next_val(args, &mut i, "--threads")?)?),
            "--memory-limit" => { cfg.memory_limit = parse_size(next_val(args, &mut i, "--memory-limit")?)?; cli_mem = true; }
            "--disk-headroom" => { cfg.disk_headroom = parse_size(next_val(args, &mut i, "--disk-headroom")?)?; cli_hdr = true; }
            "--raw-geom" => raw_geom = Some(parse_raw_geom(next_val(args, &mut i, "--raw-geom")?)?),
            "--lossy" => preset = Some(LossyPreset::parse(next_val(args, &mut i, "--lossy")?)?),
            "--quality" => {
                quality = Some(next_val(args, &mut i, "--quality")?.parse::<u8>().map_err(|_| "invalid --quality (expected 1..=100)")?);
            }
            "--lossy-scope" => scope = Some(LossyScope::parse(next_val(args, &mut i, "--lossy-scope")?)?),
            "--disk-swap" => { cfg.disk_swap = true; cli_swap = true; }
            "--dedup" => { cfg.dedup = true; cli_dedup = true; }
            "--no-dedup" => { cfg.dedup = false; cli_dedup = true; }
            "--gpu" => { cfg.use_gpu = Some(true); cli_gpu = true; }
            "--no-gpu" => { cfg.use_gpu = Some(false); cli_gpu = true; }
            "--gpu-mem-limit" => {
                cfg.gpu_mem_limit = Some(parse_size(next_val(args, &mut i, "--gpu-mem-limit")?)?);
            }
            "--index" => { cli_index = true; }
            "--allow-precompressed-archives" => { cli_allow_pc = true; }
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for create")),
            p => positional.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if cfg_sha256.is_none() && let Ok(v) = std::env::var("TIPITI_CONFIG_SHA256") && !v.trim().is_empty() {
        cfg_sha256 = Some(parse_sha256_hex(&v)?);
    }
    if cfg_md5.is_none() && let Ok(v) = std::env::var("TIPITI_CONFIG_MD5") && !v.trim().is_empty() {
        cfg_md5 = Some(parse_md5_hex(&v)?);
    }
    let checksum = ConfigChecksum { sha256: cfg_sha256, md5: cfg_md5 };
    let env_cfg = config_path.or_else(|| {
        std::env::var_os("TIPITI_CONFIG").filter(|v| !v.is_empty()).map(PathBuf::from)
    });
    if env_cfg.is_none() && checksum.is_set() {
        return Err("--config-sha256/--config-md5 requires --config <path> or TIPITI_CONFIG".into());
    }
    let cli_threads = threads.is_some();
    let mut policy = if let Some(path) = env_cfg {
        let yaml = config_yaml::load_config_verified(&path, &checksum)?.0;
        config_yaml::apply_config(
            &yaml, profile_name.as_deref(), &mut cfg, &mut threads,
            cli_page, cli_threads, cli_mem, cli_hdr, cli_dedup, cli_swap, cli_gpu,
        )?
    } else if let Some(name) = profile_name.as_deref() {
        CompressionPolicy::from_builtin(BuiltinProfile::parse(name)?)
    } else {
        CompressionPolicy::default()
    };
    cfg.validate()?;
    let cli_lossy_set = preset.is_some() || quality.is_some() || scope.is_some();
    let lossy = finalize_lossy(preset, quality, scope)?;
    policy.cli_level = cli_level;
    policy.cli_block_size = cli_block;
    if policy.is_ultra && cli_lossy_set && lossy.is_enabled() {
        return Err("cannot enable lossy mode with --profile ultra (ultra is strictly lossless)".into());
    }
    if cli_lossy_set { policy.cli_lossy = Some(lossy); }
    if positional.len() < 2 {
        return Err("usage: tipiti create <archive.tipiti> <path...> [options]".into());
    }
    let archive = positional.remove(0);
    Ok(CreateOpts { archive, inputs: positional, cfg, raw_geom, policy, threads, crypto, cli_dedup_explicit: cli_dedup, build_index: cli_index, allow_precompressed_archives: cli_allow_pc })
}

pub fn parse_list(args: &[String]) -> Result<(String, CryptoOpenArgs, crate::remote_cli::RemoteOpenArgs), String> {
    let (mut crypto, mut remote, mut pos) = (CryptoOpenArgs::default(), crate::remote_cli::RemoteOpenArgs::default(), Vec::new());
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            f @ ("--identity" | "--passphrase" | "--passphrase-file") => {
                parse_open_crypto_flag(f, next_val(args, &mut i, f)?, &mut crypto)?;
            }
            f if crate::remote_cli::parse_remote_flag(f, args, &mut i, &mut remote)? => {}
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for list")),
            p => pos.push(p.to_string()),
        }
        i += 1;
    }
    if pos.len() != 1 { return Err("usage: tipiti list <archive|uri> [--identity FILE] [--passphrase-file FILE]".into()); }
    Ok((pos.remove(0), crypto, remote))
}

pub fn parse_extract(args: &[String], cfg: &ResourceConfig) -> Result<ExtractOpts, String> {
    let (mut dest, mut max_output, mut disk_headroom) = (PathBuf::from("."), cfg.max_output, cfg.disk_headroom);
    let (mut threads, mut crypto, mut remote, mut positional) = (None, CryptoOpenArgs::default(), crate::remote_cli::RemoteOpenArgs::default(), Vec::new());
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-C" => dest = PathBuf::from(next_val(args, &mut i, "-C")?),
            "--max-output" => max_output = parse_size(next_val(args, &mut i, "--max-output")?)?,
            "--disk-headroom" => disk_headroom = parse_size(next_val(args, &mut i, "--disk-headroom")?)?,
            "--threads" => threads = Some(parse_threads(next_val(args, &mut i, "--threads")?)?),
            f @ ("--identity" | "--passphrase" | "--passphrase-file") => {
                parse_open_crypto_flag(f, next_val(args, &mut i, f)?, &mut crypto)?;
            }
            f if crate::remote_cli::parse_remote_flag(f, args, &mut i, &mut remote)? => {}
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for extract")),
            p => positional.push(p.to_string()),
        }
        i += 1;
    }
    if positional.is_empty() {
        return Err("usage: tipiti extract <archive.tipiti|uri> [-C dir] [--max-output SIZE] [entry...]".into());
    }
    let archive = positional.remove(0);
    Ok(ExtractOpts { archive, dest, wanted: positional, max_output, disk_headroom, threads, crypto, remote })
}

pub fn parse_verify(args: &[String], cfg: &ResourceConfig) -> Result<VerifyOpts, String> {
    let (mut page_size, mut threads, mut crypto, mut remote, mut positional) = (cfg.page_size, None, CryptoOpenArgs::default(), crate::remote_cli::RemoteOpenArgs::default(), Vec::new());
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--page-size" => page_size = parse_size(next_val(args, &mut i, "--page-size")?)? as usize,
            "--threads" => threads = Some(parse_threads(next_val(args, &mut i, "--threads")?)?),
            f @ ("--identity" | "--passphrase" | "--passphrase-file") => {
                parse_open_crypto_flag(f, next_val(args, &mut i, f)?, &mut crypto)?;
            }
            f if crate::remote_cli::parse_remote_flag(f, args, &mut i, &mut remote)? => {}
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for verify")),
            p => positional.push(p.to_string()),
        }
        i += 1;
    }
    if positional.len() != 1 {
        return Err("usage: tipiti verify <archive.tipiti|uri> [--page-size SIZE]".into());
    }
    Ok(VerifyOpts { archive: positional.remove(0), page_size: page_size.max(1024 * 1024), threads, crypto, remote })
}

pub fn parse_mount(args: &[String], default_cache: usize, default_workers: usize) -> Result<MountOpts, String> {
    let mut cache_bytes = default_cache;
    let mut cache_explicit = false;
    let mut buffer_bytes: Option<usize> = None;
    let (mut workers, mut readahead, mut max_clients, mut port, mut serve_only) = (default_workers, 0usize, 64usize, 0u16, false);
    let (mut crypto, mut remote, mut positional) = (CryptoOpenArgs::default(), crate::remote_cli::RemoteOpenArgs::default(), Vec::new());
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--cache-size" => { cache_bytes = parse_size(next_val(args, &mut i, "--cache-size")?)? as usize; cache_explicit = true; }
            "--buffer-size" => {
                let raw = next_val(args, &mut i, "--buffer-size")?;
                if raw.eq_ignore_ascii_case("auto") || raw.trim() == "0" { buffer_bytes = None; }
                else {
                    let b = parse_size(raw)? as usize;
                    if b < 1024 * 1024 { return Err("--buffer-size must be at least 1M or 'auto'".into()); }
                    buffer_bytes = Some(b);
                }
            }
            "--workers" => workers = next_val(args, &mut i, "--workers")?.parse().map_err(|_| "invalid --workers")?,
            "--readahead" => readahead = next_val(args, &mut i, "--readahead")?.parse().map_err(|_| "invalid --readahead")?,
            "--max-clients" => max_clients = next_val(args, &mut i, "--max-clients")?.parse().map_err(|_| "invalid --max-clients")?,
            "--port" => port = next_val(args, &mut i, "--port")?.parse().map_err(|_| "invalid --port")?,
            "--serve-only" => serve_only = true,
            f @ ("--identity" | "--passphrase" | "--passphrase-file") => {
                parse_open_crypto_flag(f, next_val(args, &mut i, f)?, &mut crypto)?;
            }
            f if crate::remote_cli::parse_remote_flag(f, args, &mut i, &mut remote)? => {}
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for mount")),
            p => positional.push(p.to_string()),
        }
        i += 1;
    }
    if positional.is_empty() || positional.len() > 2 {
        return Err("usage: tipiti mount <archive.tipiti|uri> [mountpoint] [--serve-only] [--cache-size SIZE] [--buffer-size SIZE|auto] [--workers N] [--readahead N] [--max-clients N] [--port PORT]".into());
    }
    cache_bytes = cache_bytes.max(1024 * 1024);
    if let Some(buf) = buffer_bytes {
        if cache_explicit && buf > cache_bytes {
            return Err(format!("--buffer-size ({}) cannot exceed --cache-size ({})", format_size(buf as u64), format_size(cache_bytes as u64)));
        }
        if !cache_explicit && buf.saturating_mul(2) > cache_bytes { cache_bytes = buf.saturating_mul(2); }
    }
    let archive = positional.remove(0);
    let mountpoint = positional.pop().map(PathBuf::from);
    if !serve_only && mountpoint.is_none() { return Err("mountpoint is required unless --serve-only is set".into()); }
    Ok(MountOpts { archive, mountpoint, cache_bytes, buffer_bytes, workers: workers.clamp(1, 16), readahead, max_clients: max_clients.clamp(1, 512), port, serve_only, crypto, remote })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sv(xs: &[&str]) -> Vec<String> { xs.iter().map(|s| (*s).into()).collect() }

    #[test]
    fn test_parse_mount_buffer_size_options() {
        let mib = 1024 * 1024;
        let o1 = parse_mount(&sv(&["a.tipiti", "--serve-only", "--buffer-size", "64M"]), 512 * mib, 4).unwrap();
        assert_eq!(o1.buffer_bytes, Some(64 * mib));
        assert_eq!(o1.cache_bytes, 512 * mib);

        let o2 = parse_mount(&sv(&["a.tipiti", "--serve-only", "--buffer-size", "auto"]), 512 * mib, 4).unwrap();
        assert_eq!(o2.buffer_bytes, None);

        let o3 = parse_mount(&sv(&["a.tipiti", "--serve-only", "--buffer-size", "1G", "--max-clients", "12"]), 512 * mib, 4).unwrap();
        assert_eq!(o3.buffer_bytes, Some(1024 * mib));
        assert_eq!(o3.cache_bytes, 2048 * mib);
        assert_eq!(o3.max_clients, 12);

        assert!(parse_mount(&sv(&["a.tipiti", "--serve-only", "--buffer-size", "256M", "--cache-size", "128M"]), 512 * mib, 4).is_err());
        assert!(parse_mount(&sv(&["a.tipiti", "--serve-only", "--buffer-size", "512K"]), 512 * mib, 4).is_err());
    }

    #[test]
    fn test_parse_lossy_flags_and_labels() {
        let base = ResourceConfig::from_ram(8 * 1024 * 1024 * 1024);
        let c0 = parse_create(&sv(&["a.tipiti", "in.txt"]), base.clone()).unwrap();
        assert!(!c0.policy.any_lossy_enabled());
        let c1 = parse_create(&sv(&["a.tipiti", "in.avi", "--lossy", "streaming", "--lossy-scope", "video"]), base.clone()).unwrap();
        assert_eq!(c1.policy.resolve(crate::profile::DomainType::Video).lossy.video_quality(), Some(52));
        assert_eq!(c1.policy.resolve(crate::profile::DomainType::Image).lossy.image_quality(), None);
        let c2 = parse_create(&sv(&["a.tipiti", "in.avi", "--quality", "100"]), base.clone()).unwrap();
        assert!(!c2.policy.any_lossy_enabled());
        let cp = parse_create(&sv(&["a.tipiti", "in.log", "--profile", "archival", "--level", "12", "--block-size", "2M"]), base.clone()).unwrap();
        assert_eq!(cp.policy.label, "archival");
        assert_eq!(cp.policy.resolve(crate::profile::DomainType::Logs).level, 12);
        assert_eq!(cp.policy.resolve(crate::profile::DomainType::Logs).block_size, Some(2 * 1024 * 1024));
        assert!(parse_create(&sv(&["a.tipiti", "in.log", "--profile", "bogus"]), base.clone()).is_err());
        assert!(parse_create(&sv(&["a.tipiti", "in.log", "--level", "23"]), base.clone()).is_err());
        let up = parse_create(&sv(&["u.tipiti", "in.txt", "--profile", "ultra"]), base.clone()).unwrap();
        assert!(up.policy.is_ultra && up.policy.resolve(crate::profile::DomainType::Generic).level == 22);
        assert!(parse_create(&sv(&["u.tipiti", "in.avi", "--profile", "ultra", "--quality", "80"]), base.clone()).is_err());
        assert!(parse_create(&sv(&["a.tipiti", "in.log", "--block-size", "16K"]), base.clone()).is_err());
        assert_eq!(parse_create(&sv(&["a.tipiti", "in.txt", "--threads", "1"]), base.clone()).unwrap().threads, Some(1));
        assert_eq!(parse_extract(&sv(&["a.tipiti", "--threads", "4"]), &base).unwrap().threads, Some(4));
        assert_eq!(parse_verify(&sv(&["a.tipiti", "--threads", "2"]), &base).unwrap().threads, Some(2));
        assert!(parse_create(&sv(&["a.tipiti", "in.txt", "--threads", "0"]), base.clone()).is_err());
        assert!(parse_create(&sv(&["a.tipiti", "in.avi", "--quality", "0"]), base.clone()).is_err());
        assert!(parse_create(&sv(&["a.tipiti", "in.avi", "--quality", "101"]), base.clone()).is_err());
        assert!(parse_create(&sv(&["a.tipiti", "in.avi", "--lossy", "high", "--quality", "80"]), base.clone()).is_err());
        assert!(parse_create(&sv(&["a.tipiti", "in.avi", "--lossy-scope", "video"]), base.clone()).is_err());
        assert!(parse_create(&sv(&["a.tipiti", "in.avi", "--quality", "100", "--lossy-scope", "video"]), base).is_err());
        let (_, _, l) = parse_inspect(&sv(&["clip.avi", "--lossy", "balanced"])).unwrap();
        assert_eq!(l.summary_label(), "q68(scope=all)");
        assert_eq!(algo_label(ALGO_LOSSY), "lossy");
        assert_eq!(algo_label(ALGO_LF_WT_BWT), "lfwt");
        assert_eq!(algo_label(ALGO_VOL3D_NLMS), "v3d");
        assert_eq!(algo_label(ALGO_EC_DAG_REPAIR), "edr");
        assert_eq!(algo_label(ALGO_CM_NEURAL), "cm4n");
        assert_eq!(algo_label(ALGO_PIC16_CM), "pc16");
        assert_eq!(transform_label(TRANSFORM_VIDEO_MEDIA), "vid");
        assert_eq!(transform_label(TRANSFORM_IMAGE_MEDIA), "img");
        assert_eq!(transform_label(TRANSFORM_AUDIO_MEDIA), "aud");
        assert_eq!(transform_label(TRANSFORM_ULTRA_PP), "upp");
    }
}
