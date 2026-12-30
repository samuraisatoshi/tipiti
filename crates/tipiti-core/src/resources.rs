// Resource governance policy: size parser and RAM-tiered streaming defaults.

pub const KIB: u64 = 1024;
pub const MIB: u64 = 1024 * KIB;
pub const GIB: u64 = 1024 * MIB;
pub const TIB: u64 = 1024 * GIB;

pub const MIN_PAGE_SIZE: u64 = MIB;
pub const MIN_MEMORY_LIMIT: u64 = 16 * MIB;
pub const DEFAULT_DISK_HEADROOM: u64 = 64 * MIB;
pub const DEFAULT_MAX_OUTPUT: u64 = GIB;

#[derive(Debug, Clone)]
pub struct ResourceConfig {
    pub page_size: usize,
    pub memory_limit: u64,
    pub disk_headroom: u64,
    pub max_output: u64,
    pub disk_swap: bool,
    pub dedup: bool,
    pub use_gpu: Option<bool>,
    pub gpu_mem_limit: Option<u64>,
}

impl ResourceConfig {
    /// Selects streaming page size and memory ceiling from total host RAM.
    pub fn from_ram(total_ram_bytes: u64) -> Self {
        let page_size = if total_ram_bytes <= 4 * GIB {
            16 * MIB
        } else if total_ram_bytes <= 12 * GIB {
            64 * MIB
        } else {
            256 * MIB
        };
        let memory_limit = (total_ram_bytes / 4).max(64 * MIB);
        Self {
            page_size: page_size as usize,
            memory_limit,
            disk_headroom: DEFAULT_DISK_HEADROOM,
            max_output: DEFAULT_MAX_OUTPUT,
            disk_swap: false,
            dedup: true,
            use_gpu: None,
            gpu_mem_limit: None,
        }
    }

    /// Builds streaming defaults constrained by the live hardware governor plan.
    pub fn from_governor(effective_ram_bytes: u64, ram_budget_bytes: u64, auto_page_size: usize) -> Self {
        let mut cfg = Self::from_ram(effective_ram_bytes);
        cfg.page_size = auto_page_size.max(MIN_PAGE_SIZE as usize);
        if ram_budget_bytes > 0 {
            cfg.memory_limit = (ram_budget_bytes / 2).max(64 * MIB).min(ram_budget_bytes.max(MIN_MEMORY_LIMIT));
        } else {
            cfg.memory_limit = MIN_MEMORY_LIMIT;
        }
        cfg
    }

    pub fn validate(&self) -> Result<(), String> {
        if (self.page_size as u64) < MIN_PAGE_SIZE {
            return Err(format!("page size must be at least 1M (got {} B)", self.page_size));
        }
        if self.memory_limit < MIN_MEMORY_LIMIT {
            return Err(format!("memory limit must be at least 16M (got {} B)", self.memory_limit));
        }
        if let Some(g) = self.gpu_mem_limit && g > 0 && g < MIN_MEMORY_LIMIT {
            return Err(format!("gpu-mem-limit must be 0 or at least 16M (got {g} B)"));
        }
        Ok(())
    }

    /// Maximum in-memory dedup entries derived from memory_limit (256 B budget per entry).
    pub fn max_in_memory_dedup_entries(&self) -> usize {
        let budget = (self.memory_limit / 4).max(MIB);
        (budget / 256).clamp(1024, 4_194_304) as usize
    }

    /// Small hot cache cap when `--disk-swap` is enabled.
    pub fn disk_swap_cache_entries(&self) -> usize {
        4096
    }

    /// RAM-tiered default cache size for `tipiti mount` (fits multi-frame 1080p GOPs).
    pub fn default_mount_cache_bytes(total_ram_bytes: u64) -> usize {
        let bytes = if total_ram_bytes <= 4 * GIB {
            128 * MIB
        } else if total_ram_bytes <= 8 * GIB {
            256 * MIB
        } else if total_ram_bytes <= 16 * GIB {
            512 * MIB
        } else {
            1024 * MIB
        };
        bytes as usize
    }

    /// Default streaming read-ahead buffer derived from the mount cache ceiling.
    pub fn default_mount_buffer_bytes(cache_bytes: usize) -> usize {
        (cache_bytes / 2)
            .clamp((16 * MIB) as usize, (512 * MIB) as usize)
            .min(cache_bytes)
    }
}

/// Parses binary human sizes (`K`, `M`, `G`, `T`, optional `B`/`iB`) or plain byte counts.
pub fn parse_size(raw: &str) -> Result<u64, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("empty size value".into());
    }
    let split_at = s
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(s.len());
    if split_at == 0 {
        return Err(format!("invalid size '{raw}'"));
    }
    let num: u64 = s[..split_at]
        .parse()
        .map_err(|_| format!("invalid integer in size '{raw}'"))?;
    let suffix = s[split_at..].trim().to_ascii_lowercase();
    let mult = match suffix.as_str() {
        "" | "b" => 1u64,
        "k" | "kb" | "kib" => KIB,
        "m" | "mb" | "mib" => MIB,
        "g" | "gb" | "gib" => GIB,
        "t" | "tb" | "tib" => TIB,
        _ => return Err(format!("unknown size suffix in '{raw}' (use K, M, G, T)")),
    };
    num.checked_mul(mult)
        .ok_or_else(|| format!("size overflow for '{raw}'"))
}

pub fn format_size(bytes: u64) -> String {
    if bytes >= TIB && bytes.is_multiple_of(TIB) {
        format!("{} TiB", bytes / TIB)
    } else if bytes >= GIB && bytes.is_multiple_of(GIB) {
        format!("{} GiB", bytes / GIB)
    } else if bytes >= MIB {
        format!("{:.1} MiB", bytes as f64 / MIB as f64)
    } else if bytes >= KIB {
        format!("{:.1} KiB", bytes as f64 / KIB as f64)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_size_variants() {
        assert_eq!(parse_size("0").unwrap(), 0);
        assert_eq!(parse_size("512").unwrap(), 512);
        assert_eq!(parse_size("64K").unwrap(), 64 * KIB);
        assert_eq!(parse_size("16m").unwrap(), 16 * MIB);
        assert_eq!(parse_size("2GiB").unwrap(), 2 * GIB);
        assert_eq!(parse_size("1T").unwrap(), TIB);
        assert!(parse_size("").is_err());
        assert!(parse_size("10X").is_err());
        assert!(parse_size("abc").is_err());
    }

    #[test]
    fn test_ram_tiering() {
        let low = ResourceConfig::from_ram(4 * GIB);
        assert_eq!(low.page_size as u64, 16 * MIB);
        let mid = ResourceConfig::from_ram(8 * GIB);
        assert_eq!(mid.page_size as u64, 64 * MIB);
        let high = ResourceConfig::from_ram(32 * GIB);
        assert_eq!(high.page_size as u64, 256 * MIB);
        assert!(high.validate().is_ok());
        assert_eq!(ResourceConfig::default_mount_cache_bytes(4 * GIB) as u64, 128 * MIB);
        assert_eq!(ResourceConfig::default_mount_cache_bytes(8 * GIB) as u64, 256 * MIB);
        assert_eq!(ResourceConfig::default_mount_cache_bytes(16 * GIB) as u64, 512 * MIB);
        assert_eq!(ResourceConfig::default_mount_cache_bytes(32 * GIB) as u64, 1024 * MIB);
        assert_eq!(ResourceConfig::default_mount_buffer_bytes((128 * MIB) as usize) as u64, 64 * MIB);
        assert_eq!(ResourceConfig::default_mount_buffer_bytes((256 * MIB) as usize) as u64, 128 * MIB);
        assert_eq!(ResourceConfig::default_mount_buffer_bytes((512 * MIB) as usize) as u64, 256 * MIB);
        assert_eq!(ResourceConfig::default_mount_buffer_bytes((1024 * MIB) as usize) as u64, 512 * MIB);
    }
}
