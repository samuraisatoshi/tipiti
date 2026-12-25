// CLI flag parsing for tipiti inspect, create, extract, and verify commands.
use std::path::PathBuf;
use tipiti_core::{Raw16Mode, ResourceConfig, format_size, parse_size};

pub type RawGeom = (u32, u32, Raw16Mode);

pub struct CreateOpts {
    pub archive: PathBuf,
    pub inputs: Vec<PathBuf>,
    pub cfg: ResourceConfig,
    pub raw_geom: Option<RawGeom>,
}

pub struct ExtractOpts {
    pub archive: PathBuf,
    pub dest: PathBuf,
    pub wanted: Vec<String>,
    pub max_output: u64,
    pub disk_headroom: u64,
}

pub struct VerifyOpts {
    pub archive: PathBuf,
    pub page_size: usize,
}

pub struct MountOpts {
    pub archive: PathBuf,
    pub mountpoint: Option<PathBuf>,
    pub cache_bytes: usize,
    pub buffer_bytes: Option<usize>,
    pub workers: usize,
    pub readahead: usize,
    pub max_clients: usize,
    pub port: u16,
    pub serve_only: bool,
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

pub fn parse_inspect(args: &[String]) -> Result<(PathBuf, Option<RawGeom>), String> {
    let mut raw_geom = None;
    let mut positional = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--raw-geom" => raw_geom = Some(parse_raw_geom(next_val(args, &mut i, "--raw-geom")?)?),
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for inspect")),
            p => positional.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if positional.len() != 1 {
        return Err("usage: tipiti inspect <file> [--raw-geom WxH:MODE]".into());
    }
    Ok((positional.remove(0), raw_geom))
}

pub fn parse_create(args: &[String], mut cfg: ResourceConfig) -> Result<CreateOpts, String> {
    let mut positional = Vec::new();
    let mut raw_geom = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--page-size" => cfg.page_size = parse_size(next_val(args, &mut i, "--page-size")?)? as usize,
            "--memory-limit" => cfg.memory_limit = parse_size(next_val(args, &mut i, "--memory-limit")?)?,
            "--disk-headroom" => cfg.disk_headroom = parse_size(next_val(args, &mut i, "--disk-headroom")?)?,
            "--raw-geom" => raw_geom = Some(parse_raw_geom(next_val(args, &mut i, "--raw-geom")?)?),
            "--disk-swap" => cfg.disk_swap = true,
            "--no-dedup" => cfg.dedup = false,
            "--gpu" => cfg.use_gpu = Some(true),
            "--no-gpu" => cfg.use_gpu = Some(false),
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for create")),
            p => positional.push(PathBuf::from(p)),
        }
        i += 1;
    }
    cfg.validate()?;
    if positional.len() < 2 {
        return Err("usage: tipiti create <archive.tipiti> <path...> [options]".into());
    }
    let archive = positional.remove(0);
    Ok(CreateOpts { archive, inputs: positional, cfg, raw_geom })
}

pub fn parse_extract(args: &[String], cfg: &ResourceConfig) -> Result<ExtractOpts, String> {
    let mut dest = PathBuf::from(".");
    let mut max_output = cfg.max_output;
    let mut disk_headroom = cfg.disk_headroom;
    let mut positional = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "-C" => dest = PathBuf::from(next_val(args, &mut i, "-C")?),
            "--max-output" => max_output = parse_size(next_val(args, &mut i, "--max-output")?)?,
            "--disk-headroom" => disk_headroom = parse_size(next_val(args, &mut i, "--disk-headroom")?)?,
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for extract")),
            p => positional.push(p.to_string()),
        }
        i += 1;
    }
    if positional.is_empty() {
        return Err("usage: tipiti extract <archive.tipiti> [-C dir] [--max-output SIZE] [entry...]".into());
    }
    let archive = PathBuf::from(positional.remove(0));
    Ok(ExtractOpts { archive, dest, wanted: positional, max_output, disk_headroom })
}

pub fn parse_verify(args: &[String], cfg: &ResourceConfig) -> Result<VerifyOpts, String> {
    let mut page_size = cfg.page_size;
    let mut positional = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--page-size" => page_size = parse_size(next_val(args, &mut i, "--page-size")?)? as usize,
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for verify")),
            p => positional.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if positional.len() != 1 {
        return Err("usage: tipiti verify <archive.tipiti> [--page-size SIZE]".into());
    }
    Ok(VerifyOpts { archive: positional.remove(0), page_size: page_size.max(1024 * 1024) })
}

pub fn parse_mount(args: &[String], default_cache: usize, default_workers: usize) -> Result<MountOpts, String> {
    let mut cache_bytes = default_cache;
    let mut cache_explicit = false;
    let mut buffer_bytes: Option<usize> = None;
    let mut workers = default_workers;
    let mut readahead = 0usize;
    let mut max_clients = 64usize;
    let mut port = 0u16;
    let mut serve_only = false;
    let mut positional = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--cache-size" => {
                cache_bytes = parse_size(next_val(args, &mut i, "--cache-size")?)? as usize;
                cache_explicit = true;
            }
            "--buffer-size" => {
                let raw = next_val(args, &mut i, "--buffer-size")?;
                if raw.eq_ignore_ascii_case("auto") || raw.trim() == "0" {
                    buffer_bytes = None;
                } else {
                    let b = parse_size(raw)? as usize;
                    if b < 1024 * 1024 {
                        return Err("--buffer-size must be at least 1M or 'auto'".into());
                    }
                    buffer_bytes = Some(b);
                }
            }
            "--workers" => workers = next_val(args, &mut i, "--workers")?.parse().map_err(|_| "invalid --workers")?,
            "--readahead" => readahead = next_val(args, &mut i, "--readahead")?.parse().map_err(|_| "invalid --readahead")?,
            "--max-clients" => max_clients = next_val(args, &mut i, "--max-clients")?.parse().map_err(|_| "invalid --max-clients")?,
            "--port" => port = next_val(args, &mut i, "--port")?.parse().map_err(|_| "invalid --port")?,
            "--serve-only" => serve_only = true,
            f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for mount")),
            p => positional.push(PathBuf::from(p)),
        }
        i += 1;
    }
    if positional.is_empty() || positional.len() > 2 {
        return Err("usage: tipiti mount <archive.tipiti> [mountpoint] [--serve-only] [--cache-size SIZE] [--buffer-size SIZE|auto] [--workers N] [--readahead N] [--max-clients N] [--port PORT]".into());
    }
    cache_bytes = cache_bytes.max(1024 * 1024);
    if let Some(buf) = buffer_bytes {
        if cache_explicit && buf > cache_bytes {
            return Err(format!(
                "--buffer-size ({}) cannot exceed --cache-size ({})",
                format_size(buf as u64), format_size(cache_bytes as u64)
            ));
        }
        if !cache_explicit && buf.saturating_mul(2) > cache_bytes {
            cache_bytes = buf.saturating_mul(2);
        }
    }
    let archive = positional.remove(0);
    let mountpoint = positional.pop();
    if !serve_only && mountpoint.is_none() {
        return Err("mountpoint is required unless --serve-only is set".into());
    }
    Ok(MountOpts {
        archive, mountpoint, cache_bytes, buffer_bytes,
        workers: workers.clamp(1, 16), readahead, max_clients: max_clients.clamp(1, 512), port, serve_only,
    })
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
}
