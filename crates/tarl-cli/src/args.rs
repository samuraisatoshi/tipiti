// CLI flag parsing for tarl create, extract, and verify commands.
use std::path::PathBuf;
use tarl_core::{ResourceConfig, parse_size};

pub struct CreateOpts {
    pub archive: PathBuf,
    pub inputs: Vec<PathBuf>,
    pub cfg: ResourceConfig,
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

fn next_val<'a>(args: &'a [String], i: &mut usize, flag: &str) -> Result<&'a str, String> {
    *i += 1;
    args.get(*i)
        .map(|s| s.as_str())
        .ok_or_else(|| format!("{flag} requires a value"))
}

pub fn parse_create(args: &[String], mut cfg: ResourceConfig) -> Result<CreateOpts, String> {
    let mut positional = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--page-size" => cfg.page_size = parse_size(next_val(args, &mut i, "--page-size")?)? as usize,
            "--memory-limit" => cfg.memory_limit = parse_size(next_val(args, &mut i, "--memory-limit")?)?,
            "--disk-headroom" => cfg.disk_headroom = parse_size(next_val(args, &mut i, "--disk-headroom")?)?,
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
        return Err("usage: tarl create <archive.tarl> <path...> [options]".into());
    }
    let archive = positional.remove(0);
    Ok(CreateOpts { archive, inputs: positional, cfg })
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
        return Err("usage: tarl extract <archive.tarl> [-C dir] [--max-output SIZE] [entry...]".into());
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
        return Err("usage: tarl verify <archive.tarl> [--page-size SIZE]".into());
    }
    Ok(VerifyOpts { archive: positional.remove(0), page_size: page_size.max(1024 * 1024) })
}
