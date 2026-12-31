// Pure-std strict YAML config loader (explicit --config / TIPITI_CONFIG) and `tipiti config`.
use crate::config_hash::{ConfigChecksum, hex_encode, md5, parse_md5_hex, parse_sha256_hex, sha256};
use crate::profile::{
    BuiltinProfile, CompressionPolicy, DomainRule, DomainType, validate_block_size, validate_level,
};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use tipiti_core::{LossyConfig, LossyPreset, LossyScope, ResourceConfig, format_size, parse_size};

const MAX_CONFIG_BYTES: u64 = 4 * 1024 * 1024;

pub const SAMPLE_CONFIG: &str = "\
# Tipiti configuration (explicit via --config <file> or TIPITI_CONFIG).
# Schema & LLM agent guide: docs/CONFIG_YAML_SPEC.md
# Precedence: CLI flags > objective type rule > objective base > defaults > balanced.
defaults:
  objective: balanced       # fast | balanced | max-stream | archival
  page_size: auto           # auto or SIZE (e.g. 64M, 256M)
  dedup: true
  disk_headroom: 64M

objectives:
  cold-audit:               # write once, query via tipiti mount with reasonable seek
    base: max-stream        # level 15, block_size 4M
    dedup: false
    types:
      logs:    { level: 12, block_size: 4M }
      ndjson:  { level: 15, block_size: 4M }
      tensors: { level: 3,  block_size: 4M }
      binary:  { level: 9,  block_size: 16M }

  cold-archival:            # maximum cold density (accept slower encode, coarser seek)
    base: archival          # level 19, block_size 16M
    block_size: 32M
    dedup: false
    types:
      ndjson:  { level: 19, block_size: 32M }
      logs:    { level: 19, block_size: 16M }
      tensors: { level: 6,  block_size: 8M }

  streaming-origin:         # transcode farm / media preview over tipiti mount
    base: balanced
    types:
      video: { lossy: near }
      image: { lossy: near }
      audio: { level: 3 }

  random-db-mount:          # SQLite / DuckDB / Parquet queried via tipiti mount
    base: random-db         # level 1, block_size 64K, strictly lossless
    dedup: false
";

#[derive(Debug, Clone, Default)]
pub struct ScopeSection {
    pub base: Option<BuiltinProfile>,
    pub objective: Option<String>,
    pub level: Option<i32>,
    pub block_size: Option<usize>,
    pub page_size: Option<Option<usize>>,
    pub threads: Option<usize>,
    pub dedup: Option<bool>,
    pub disk_swap: Option<bool>,
    pub disk_headroom: Option<u64>,
    pub memory_limit: Option<u64>,
    pub ram_floor: Option<u64>,
    pub gpu_mem_limit: Option<u64>,
    pub use_gpu: Option<bool>,
    pub lossy_preset: Option<LossyPreset>,
    pub quality: Option<u8>,
    pub lossy_scope: Option<LossyScope>,
    pub types: HashMap<DomainType, DomainRule>,
}

#[derive(Debug, Clone, Default)]
pub struct YamlConfig {
    pub defaults: ScopeSection,
    pub objectives: HashMap<String, ScopeSection>,
}

fn strip_comment(line: &str) -> &str {
    let (mut quote, mut esc) = (None::<char>, false);
    for (i, ch) in line.char_indices() {
        if let Some(q) = quote {
            if esc { esc = false; }
            else if ch == '\\' && q == '"' { esc = true; }
            else if ch == q { quote = None; }
        } else {
            match ch {
                '\'' | '"' => quote = Some(ch),
                '#' => return &line[..i],
                _ => {}
            }
        }
    }
    line
}

fn unquote(s: &str) -> &str {
    let t = s.trim();
    if t.len() >= 2
        && ((t.starts_with('"') && t.ends_with('"')) || (t.starts_with('\'') && t.ends_with('\'')))
    {
        &t[1..t.len() - 1]
    } else {
        t
    }
}

fn split_kv(text: &str, lno: usize) -> Result<(&str, &str), String> {
    let Some((k, v)) = text.split_once(':') else {
        return Err(format!("config line {lno}: expected 'key: value', got '{text}'"));
    };
    let key = k.trim();
    if key.is_empty() {
        return Err(format!("config line {lno}: empty key"));
    }
    Ok((key, v.trim()))
}

fn parse_bool(raw: &str, lno: usize, key: &str) -> Result<bool, String> {
    match unquote(raw).to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" => Ok(true),
        "false" | "no" | "off" => Ok(false),
        other => Err(format!("config line {lno}: invalid bool '{other}' for '{key}'")),
    }
}

fn parse_i32_field(raw: &str, lno: usize, key: &str) -> Result<i32, String> {
    unquote(raw).parse::<i32>().map_err(|_| format!("config line {lno}: invalid integer '{raw}' for '{key}'"))
}

fn parse_usize_field(raw: &str, lno: usize, key: &str) -> Result<usize, String> {
    let n = unquote(raw).parse::<usize>().map_err(|_| format!("config line {lno}: invalid integer '{raw}' for '{key}'"))?;
    if n == 0 { return Err(format!("config line {lno}: '{key}' must be >= 1")); }
    Ok(n)
}

fn parse_domain_rule_map(entries: &[(&str, &str)], domain: DomainType, lno: usize) -> Result<DomainRule, String> {
    let (mut rule, mut preset, mut quality) = (DomainRule::default(), None, None);
    for &(k, v) in entries {
        match k {
            "level" => rule.level = Some(validate_level(parse_i32_field(v, lno, k)?).map_err(|e| format!("config line {lno}: {e}"))?),
            "block_size" => {
                let b = parse_size(unquote(v)).map_err(|e| format!("config line {lno}: {e}"))? as usize;
                rule.block_size = Some(validate_block_size(b).map_err(|e| format!("config line {lno}: {e}"))?);
            }
            "lossy" => {
                if !domain.is_media() {
                    return Err(format!("config line {lno}: lossy is forbidden on non-media type '{}'", domain.label()));
                }
                preset = Some(LossyPreset::parse(unquote(v)).map_err(|e| format!("config line {lno}: {e}"))?);
            }
            "quality" => {
                if !domain.is_media() {
                    return Err(format!("config line {lno}: quality is forbidden on non-media type '{}'", domain.label()));
                }
                let q = unquote(v).parse::<u8>().map_err(|_| format!("config line {lno}: invalid quality '{v}'"))?;
                quality = Some(q);
            }
            other => return Err(format!("config line {lno}: unknown type rule key '{other}'")),
        }
    }
    if preset.is_some() && quality.is_some() {
        return Err(format!("config line {lno}: cannot set both lossy and quality on '{}'", domain.label()));
    }
    if let Some(p) = preset {
        rule.lossy = Some(LossyConfig::from_preset(p, LossyScope::All));
    } else if let Some(q) = quality {
        rule.lossy = Some(LossyConfig::from_quality(q, LossyScope::All).map_err(|e| format!("config line {lno}: {e}"))?);
    }
    Ok(rule)
}

fn parse_inline_map(raw: &str, lno: usize) -> Result<Vec<(&str, &str)>, String> {
    let inner = raw.strip_prefix('{').and_then(|s| s.strip_suffix('}'))
        .ok_or_else(|| format!("config line {lno}: expected inline map '{{...}}'"))?.trim();
    if inner.is_empty() { return Ok(Vec::new()); }
    let mut out = Vec::new();
    for part in inner.split(',') {
        let p = part.trim();
        if p.is_empty() { continue; }
        out.push(split_kv(p, lno)?);
    }
    Ok(out)
}

fn set_scope_field(sec: &mut ScopeSection, key: &str, val: &str, lno: usize) -> Result<(), String> {
    let uv = unquote(val);
    match key {
        "base" => sec.base = Some(BuiltinProfile::parse(uv).map_err(|e| format!("config line {lno}: {e}"))?),
        "objective" | "profile" => sec.objective = Some(uv.to_string()),
        "level" => sec.level = Some(validate_level(parse_i32_field(val, lno, key)?).map_err(|e| format!("config line {lno}: {e}"))?),
        "block_size" => {
            let b = parse_size(uv).map_err(|e| format!("config line {lno}: {e}"))? as usize;
            sec.block_size = Some(validate_block_size(b).map_err(|e| format!("config line {lno}: {e}"))?);
        }
        "page_size" => {
            sec.page_size = Some(if uv.eq_ignore_ascii_case("auto") { None } else {
                Some(parse_size(uv).map_err(|e| format!("config line {lno}: {e}"))? as usize)
            });
        }
        "threads" => sec.threads = Some(parse_usize_field(val, lno, key)?),
        "dedup" => sec.dedup = Some(parse_bool(val, lno, key)?),
        "disk_swap" => sec.disk_swap = Some(parse_bool(val, lno, key)?),
        "disk_headroom" => sec.disk_headroom = Some(parse_size(uv).map_err(|e| format!("config line {lno}: {e}"))?),
        "memory_limit" => sec.memory_limit = Some(parse_size(uv).map_err(|e| format!("config line {lno}: {e}"))?),
        "ram_floor" => sec.ram_floor = Some(parse_size(uv).map_err(|e| format!("config line {lno}: {e}"))?),
        "gpu_mem_limit" => sec.gpu_mem_limit = Some(parse_size(uv).map_err(|e| format!("config line {lno}: {e}"))?),
        "gpu" => sec.use_gpu = Some(parse_bool(val, lno, key)?),
        "lossy" => sec.lossy_preset = Some(LossyPreset::parse(uv).map_err(|e| format!("config line {lno}: {e}"))?),
        "quality" => sec.quality = Some(uv.parse::<u8>().map_err(|_| format!("config line {lno}: invalid quality '{uv}'"))?),
        "lossy_scope" => sec.lossy_scope = Some(LossyScope::parse(uv).map_err(|e| format!("config line {lno}: {e}"))?),
        other => return Err(format!("config line {lno}: unknown key '{other}'")),
    }
    Ok(())
}

fn merge_domain_rule(dst: &mut DomainRule, src: DomainRule) {
    if src.level.is_some() { dst.level = src.level; }
    if src.block_size.is_some() { dst.block_size = src.block_size; }
    if src.lossy.is_some() { dst.lossy = src.lossy; }
}

fn parse_scope_lossy(sec: &ScopeSection, label: &str) -> Result<Option<LossyConfig>, String> {
    if sec.lossy_preset.is_some() && sec.quality.is_some() {
        return Err(format!("config '{label}': cannot combine lossy and quality"));
    }
    let scope = sec.lossy_scope.unwrap_or_default();
    if let Some(p) = sec.lossy_preset {
        return Ok(Some(LossyConfig::from_preset(p, scope)));
    }
    if let Some(q) = sec.quality {
        return Ok(Some(LossyConfig::from_quality(q, scope)?));
    }
    Ok(None)
}

pub fn parse_yaml(content: &str) -> Result<YamlConfig, String> {
    let mut cfg = YamlConfig::default();
    let (mut top, mut cur_obj, mut in_types, mut cur_dom) = ("", String::new(), false, None::<DomainType>);
    let (mut obj_indent, mut types_indent, mut dom_indent) = (0usize, 0usize, 0usize);

    for (idx, raw_line) in content.lines().enumerate() {
        let lno = idx + 1;
        let clean = strip_comment(raw_line).trim_end();
        if clean.trim().is_empty() { continue; }
        let indent = clean.len() - clean.trim_start_matches(' ').len();
        if clean[..].starts_with('\t') || clean.trim_start_matches(' ').starts_with('\t') {
            return Err(format!("config line {lno}: tabs are not allowed in YAML indentation"));
        }
        let body = clean.trim();
        let (key, val) = split_kv(body, lno)?;

        if indent == 0 {
            in_types = false; cur_dom = None; cur_obj.clear();
            match key {
                "defaults" => {
                    if !val.is_empty() { return Err(format!("config line {lno}: 'defaults' must be a mapping")); }
                    top = "defaults";
                }
                "objectives" | "profiles" => {
                    if !val.is_empty() { return Err(format!("config line {lno}: '{key}' must be a mapping")); }
                    top = "objectives";
                }
                other => return Err(format!("config line {lno}: unknown top-level key '{other}'")),
            }
            continue;
        }
        if top.is_empty() {
            return Err(format!("config line {lno}: unexpected indentation before top-level section"));
        }
        if top == "defaults" {
            if in_types && indent > types_indent {
                if let Some(d) = cur_dom && indent > dom_indent {
                    let rule = parse_domain_rule_map(&[(key, val)], d, lno)?;
                    merge_domain_rule(cfg.defaults.types.entry(d).or_default(), rule);
                    continue;
                }
                cur_dom = None;
                let d = DomainType::parse(key).map_err(|e| format!("config line {lno}: {e}"))?;
                if val.is_empty() {
                    cur_dom = Some(d); dom_indent = indent;
                } else {
                    let pairs = parse_inline_map(val, lno)?;
                    let rule = parse_domain_rule_map(&pairs, d, lno)?;
                    merge_domain_rule(cfg.defaults.types.entry(d).or_default(), rule);
                }
                continue;
            }
            in_types = false; cur_dom = None;
            if key == "types" && val.is_empty() { in_types = true; types_indent = indent; }
            else { set_scope_field(&mut cfg.defaults, key, val, lno)?; }
            continue;
        }
        // top == "objectives"
        if cur_obj.is_empty() || indent <= obj_indent {
            if !val.is_empty() { return Err(format!("config line {lno}: objective '{key}' must be a mapping")); }
            if cfg.objectives.contains_key(key) {
                return Err(format!("config line {lno}: duplicate objective '{key}'"));
            }
            cfg.objectives.insert(key.to_string(), ScopeSection::default());
            cur_obj = key.to_string(); obj_indent = indent; in_types = false; cur_dom = None;
            continue;
        }
        let sec = cfg.objectives.get_mut(&cur_obj).ok_or_else(|| format!("config line {lno}: missing objective"))?;
        if in_types && indent > types_indent {
            if let Some(d) = cur_dom && indent > dom_indent {
                let rule = parse_domain_rule_map(&[(key, val)], d, lno)?;
                merge_domain_rule(sec.types.entry(d).or_default(), rule);
                continue;
            }
            cur_dom = None;
            let d = DomainType::parse(key).map_err(|e| format!("config line {lno}: {e}"))?;
            if val.is_empty() {
                cur_dom = Some(d); dom_indent = indent;
            } else {
                let pairs = parse_inline_map(val, lno)?;
                let rule = parse_domain_rule_map(&pairs, d, lno)?;
                merge_domain_rule(sec.types.entry(d).or_default(), rule);
            }
            continue;
        }
        in_types = false; cur_dom = None;
        if key == "types" && val.is_empty() { in_types = true; types_indent = indent; }
        else { set_scope_field(sec, key, val, lno)?; }
    }
    Ok(cfg)
}

pub fn read_config_bytes(path: &Path) -> Result<Vec<u8>, String> {
    let f = fs::File::open(path).map_err(|e| format!("read config {}: {e}", path.display()))?;
    let mut buf = Vec::new();
    f.take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("read config {}: {e}", path.display()))?;
    if buf.len() as u64 > MAX_CONFIG_BYTES {
        return Err(format!("config {} exceeds {} byte limit", path.display(), MAX_CONFIG_BYTES));
    }
    Ok(buf)
}

pub fn load_config_verified(path: &Path, checksum: &ConfigChecksum) -> Result<(YamlConfig, [u8; 32], [u8; 16]), String> {
    let bytes = read_config_bytes(path)?;
    let (sha, digest_md5) = checksum.verify_bytes(&bytes, path)?;
    let text = String::from_utf8(bytes).map_err(|_| format!("config {} is not valid UTF-8", path.display()))?;
    Ok((parse_yaml(&text)?, sha, digest_md5))
}

#[allow(clippy::too_many_arguments)]
pub fn apply_config(
    yaml: &YamlConfig,
    selected_name: Option<&str>,
    cfg: &mut ResourceConfig,
    threads: &mut Option<usize>,
    cli_page: bool,
    cli_threads: bool,
    cli_mem: bool,
    cli_headroom: bool,
    cli_dedup: bool,
    cli_swap: bool,
    cli_gpu: bool,
) -> Result<CompressionPolicy, String> {
    let d = &yaml.defaults;
    let obj_name = selected_name.or(d.objective.as_deref());
    let (mut policy, obj_sec) = match obj_name {
        Some(name) => {
            if let Some(sec) = yaml.objectives.get(name) {
                let base = sec.base.or(d.base).unwrap_or(BuiltinProfile::Balanced);
                let mut pol = CompressionPolicy::from_builtin(base);
                pol.label = name.to_string();
                pol.is_custom = true;
                (pol, Some(sec))
            } else if let Ok(bp) = BuiltinProfile::parse(name) {
                (CompressionPolicy::from_builtin(bp), None)
            } else {
                return Err(format!("objective/profile '{name}' not found in config or built-in profiles"));
            }
        }
        None => {
            let base = d.base.unwrap_or(BuiltinProfile::Balanced);
            (CompressionPolicy::from_builtin(base), None)
        }
    };
    let apply_res = |s: &ScopeSection, cfg: &mut ResourceConfig, th: &mut Option<usize>| {
        if !cli_page && let Some(Some(p)) = s.page_size { cfg.page_size = p; }
        if !cli_threads && let Some(t) = s.threads { *th = Some(t); }
        if !cli_mem && let Some(m) = s.memory_limit { cfg.memory_limit = m; }
        if !cli_headroom && let Some(h) = s.disk_headroom { cfg.disk_headroom = h; }
        if !cli_dedup && let Some(dd) = s.dedup { cfg.dedup = dd; }
        if !cli_swap && let Some(sw) = s.disk_swap { cfg.disk_swap = sw; }
        if !cli_gpu && let Some(g) = s.use_gpu { cfg.use_gpu = Some(g); }
        if cfg.gpu_mem_limit.is_none() && let Some(gm) = s.gpu_mem_limit { cfg.gpu_mem_limit = Some(gm); }
    };
    apply_res(d, cfg, threads);
    if let Some(l) = d.level { policy.base_level = l; policy.is_custom = true; }
    if let Some(b) = d.block_size { policy.base_block_size = Some(b); policy.is_custom = true; }
    if let Some(lo) = parse_scope_lossy(d, "defaults")? { policy.base_lossy = lo; }
    for (&dom, rule) in &d.types {
        merge_domain_rule(policy.per_domain.entry(dom).or_default(), rule.clone());
        policy.is_custom = true;
    }
    if let Some(sec) = obj_sec {
        apply_res(sec, cfg, threads);
        if let Some(l) = sec.level { policy.base_level = l; }
        if let Some(b) = sec.block_size { policy.base_block_size = Some(b); }
        if let Some(lo) = parse_scope_lossy(sec, &policy.label)? { policy.base_lossy = lo; }
        for (&dom, rule) in &sec.types {
            merge_domain_rule(policy.per_domain.entry(dom).or_default(), rule.clone());
        }
    }
    Ok(policy)
}

pub fn cmd_config(args: &[String]) -> Result<(), String> {
    match args.first().map(|s| s.as_str()) {
        Some("init") => {
            let (mut path, mut force) = (PathBuf::from("tipiti.yaml"), false);
            for a in &args[1..] {
                match a.as_str() {
                    "--force" => force = true,
                    f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for config init")),
                    p => path = PathBuf::from(p),
                }
            }
            if path.exists() && !force {
                return Err(format!("{} already exists (pass --force to overwrite)", path.display()));
            }
            fs::write(&path, SAMPLE_CONFIG).map_err(|e| format!("write {}: {e}", path.display()))?;
            println!("wrote sample config to {}", path.display());
            Ok(())
        }
        Some("check") => {
            let (mut path, mut exp_sha, mut exp_md5) = (None::<String>, None, None);
            let mut i = 1usize;
            while i < args.len() {
                match args[i].as_str() {
                    "--sha256" | "--config-sha256" => {
                        i += 1;
                        let v = args.get(i).ok_or("--sha256 requires a hex digest")?;
                        exp_sha = Some(parse_sha256_hex(v)?);
                    }
                    "--md5" | "--config-md5" => {
                        i += 1;
                        let v = args.get(i).ok_or("--md5 requires a hex digest")?;
                        exp_md5 = Some(parse_md5_hex(v)?);
                    }
                    f if f.starts_with('-') => return Err(format!("unknown flag '{f}' for config check")),
                    p if path.is_none() => path = Some(p.to_string()),
                    _ => return Err("usage: tipiti config check <path> [--sha256 HEX] [--md5 HEX]".into()),
                }
                i += 1;
            }
            let path = path.ok_or("usage: tipiti config check <path> [--sha256 HEX] [--md5 HEX]")?;
            if exp_sha.is_none() && let Ok(v) = std::env::var("TIPITI_CONFIG_SHA256") && !v.trim().is_empty() {
                exp_sha = Some(parse_sha256_hex(&v)?);
            }
            if exp_md5.is_none() && let Ok(v) = std::env::var("TIPITI_CONFIG_MD5") && !v.trim().is_empty() {
                exp_md5 = Some(parse_md5_hex(&v)?);
            }
            let checksum = ConfigChecksum { sha256: exp_sha, md5: exp_md5 };
            let (yaml, got_sha, got_md5) = load_config_verified(Path::new(&path), &checksum)?;
            let mut names: Vec<&String> = yaml.objectives.keys().collect();
            names.sort();
            println!("OK: {} ({} objectives)", path, names.len());
            println!("  sha256: {}", hex_encode(&got_sha));
            println!("  md5:    {}", hex_encode(&got_md5));
            for n in names {
                let s = &yaml.objectives[n];
                let base = s.base.map_or("balanced", |b| b.label());
                let lvl = s.level.map_or_else(|| "-".into(), |l| l.to_string());
                let blk = s.block_size.map_or_else(|| "auto".into(), |b| format_size(b as u64));
                println!("  {n}: base={base}, level={lvl}, block={blk}, types={}", s.types.len());
            }
            Ok(())
        }
        Some("hash") => {
            let path = args.get(1).ok_or("usage: tipiti config hash <path>")?;
            let bytes = read_config_bytes(Path::new(path))?;
            println!("sha256:{}", hex_encode(&sha256(&bytes)));
            println!("md5:{}", hex_encode(&md5(&bytes)));
            Ok(())
        }
        _ => Err("usage: tipiti config <init [path] [--force] | check <path> [--sha256 HEX] [--md5 HEX] | hash <path>>".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_config_parses_and_resolves_precedence() {
        let yaml = parse_yaml(SAMPLE_CONFIG).expect("sample YAML must parse");
        let mut cfg = ResourceConfig::from_ram(8 * 1024 * 1024 * 1024);
        let mut threads = None;
        let mut pol = apply_config(
            &yaml, Some("cold-audit"), &mut cfg, &mut threads,
            false, false, false, false, false, false, false,
        ).unwrap();
        assert!(!cfg.dedup);
        assert_eq!(pol.resolve(DomainType::Ndjson).level, 15);
        assert_eq!(pol.resolve(DomainType::Tensors).level, 3);
        assert_eq!(pol.resolve(DomainType::Logs).level, 12);
        pol.cli_level = Some(19);
        assert_eq!(pol.resolve(DomainType::Tensors).level, 19);
    }

    #[test]
    fn rejects_tabs_unknown_keys_bad_ranges_and_non_media_lossy() {
        assert!(parse_yaml("defaults:\n\tlevel: 3\n").unwrap_err().contains("line 2"));
        assert!(parse_yaml("defaults:\n  bogus: 1\n").unwrap_err().contains("line 2"));
        assert!(parse_yaml("defaults:\n  level: 25\n").unwrap_err().contains("line 2"));
        assert!(parse_yaml("defaults:\n  block_size: 4K\n").unwrap_err().contains("line 2"));
        let bad_lossy = "objectives:\n  x:\n    types:\n      ndjson: { lossy: near }\n";
        assert!(parse_yaml(bad_lossy).unwrap_err().contains("non-media"));
        let bad_q = "objectives:\n  x:\n    types:\n      logs:\n        quality: 50\n";
        assert!(parse_yaml(bad_q).unwrap_err().contains("non-media"));
    }
}
