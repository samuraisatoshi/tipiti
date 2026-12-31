// Live available-RAM, Linux cgroup v1/v2, and CPU-load adaptive hardware governor.
use std::fs;

const MIB: u64 = 1024 * 1024;
const GIB: u64 = 1024 * MIB;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GpuMode {
    #[default]
    Auto,
    Force,
    Off,
}

impl GpuMode {
    pub fn from_opt_bool(v: Option<bool>) -> Self {
        match v {
            Some(true) => Self::Force,
            Some(false) => Self::Off,
            None => Self::Auto,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct HostSnapshot {
    pub host_cores: usize,
    pub cgroup_cores: Option<usize>,
    pub total_ram_bytes: u64,
    pub available_ram_bytes: u64,
    pub cgroup_ram_limit: Option<u64>,
    pub cgroup_ram_used: Option<u64>,
    pub load_avg_1m: Option<f64>,
}

#[derive(Debug, Clone, Default)]
pub struct UserLimits {
    pub max_threads: Option<usize>,
    pub max_ram: Option<u64>,
    pub ram_floor: Option<u64>,
    pub max_gpu_mem: Option<u64>,
    pub gpu_mode: GpuMode,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GovernorPlan {
    pub host_cores: usize,
    pub quota_cores: usize,
    pub effective_threads: usize,
    pub effective_ram_bytes: u64,
    pub effective_available_ram: u64,
    pub ram_floor_bytes: u64,
    pub effective_ram_budget: u64,
    pub effective_page_size: usize,
    pub effective_mount_cache: usize,
    pub gpu_allowed: bool,
    pub effective_gpu_mem: u64,
    pub under_pressure: bool,
    pub pressure_reason: Option<String>,
}

pub fn parse_meminfo_available(content: &str) -> Option<u64> {
    for line in content.lines() {
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return kb.checked_mul(1024);
        }
    }
    None
}

pub fn parse_cgroup_v2_cpu(content: &str) -> Option<usize> {
    let mut parts = content.split_whitespace();
    let quota = parts.next()?;
    if quota == "max" { return None; }
    let q: u64 = quota.parse().ok()?;
    let p: u64 = parts.next()?.parse().ok()?;
    if q == 0 || p == 0 { return None; }
    Some(q.div_ceil(p).max(1) as usize)
}

pub fn parse_cgroup_v1_cpu(quota_s: &str, period_s: &str) -> Option<usize> {
    let q: i64 = quota_s.trim().parse().ok()?;
    let p: i64 = period_s.trim().parse().ok()?;
    if q <= 0 || p <= 0 { return None; }
    Some(((q as u64).div_ceil(p as u64)).max(1) as usize)
}

pub fn parse_cgroup_mem_limit(content: &str) -> Option<u64> {
    let t = content.trim();
    if t.is_empty() || t == "max" { return None; }
    let v: u64 = t.parse().ok()?;
    // Ignore kernel sentinel values (~u64::MAX / 2^62) indicating unlimited cgroup v1 memory.
    if v == 0 || v >= (1u64 << 60) { return None; }
    Some(v)
}

fn read_cgroup_limits() -> (Option<usize>, Option<u64>, Option<u64>) {
    if !cfg!(target_os = "linux") {
        return (None, None, None);
    }
    let cg_cores = fs::read_to_string("/sys/fs/cgroup/cpu.max")
        .ok()
        .and_then(|s| parse_cgroup_v2_cpu(&s))
        .or_else(|| {
            let q = fs::read_to_string("/sys/fs/cgroup/cpu/cpu.cfs_quota_us").ok()?;
            let p = fs::read_to_string("/sys/fs/cgroup/cpu/cpu.cfs_period_us").ok()?;
            parse_cgroup_v1_cpu(&q, &p)
        });
    let cg_mem_lim = fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .and_then(|s| parse_cgroup_mem_limit(&s))
        .or_else(|| {
            fs::read_to_string("/sys/fs/cgroup/memory/memory.limit_in_bytes")
                .ok()
                .and_then(|s| parse_cgroup_mem_limit(&s))
        });
    let cg_mem_cur = fs::read_to_string("/sys/fs/cgroup/memory.current")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .or_else(|| {
            fs::read_to_string("/sys/fs/cgroup/memory/memory.usage_in_bytes")
                .ok()
                .and_then(|s| s.trim().parse::<u64>().ok())
        });
    (cg_cores, cg_mem_lim, cg_mem_cur)
}

pub fn sample_host() -> HostSnapshot {
    let host_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let total_ram_bytes = crate::total_ram_bytes();
    let available_ram_bytes = crate::available_ram_bytes();
    let (cgroup_cores, cgroup_ram_limit, cgroup_ram_used) = read_cgroup_limits();
    let load_avg_1m = crate::load_avg_1m();
    HostSnapshot {
        host_cores,
        cgroup_cores,
        total_ram_bytes,
        available_ram_bytes,
        cgroup_ram_limit,
        cgroup_ram_used,
        load_avg_1m,
    }
}

/// Computes an invariant-preserving resource plan matching TipitiHwGovernor.tla.
pub fn compute_plan(snap: &HostSnapshot, user: &UserLimits) -> GovernorPlan {
    let host_cores = snap.host_cores.max(1);
    let quota_cores = snap.cgroup_cores.map(|c| c.clamp(1, host_cores)).unwrap_or(host_cores);
    let effective_ram_bytes = snap
        .cgroup_ram_limit
        .map(|lim| lim.min(snap.total_ram_bytes.max(1)))
        .unwrap_or(snap.total_ram_bytes.max(1));
    let cg_free = match (snap.cgroup_ram_limit, snap.cgroup_ram_used) {
        (Some(lim), Some(used)) => Some(lim.saturating_sub(used)),
        _ => None,
    };
    let effective_available_ram = cg_free
        .map(|f| f.min(snap.available_ram_bytes))
        .unwrap_or(snap.available_ram_bytes)
        .min(effective_ram_bytes);

    let default_floor = (effective_ram_bytes / 16).clamp(128 * MIB, GIB).min(effective_ram_bytes / 2);
    let ram_floor_bytes = user.ram_floor.unwrap_or(default_floor).min(effective_ram_bytes);
    let usable = effective_available_ram.saturating_sub(ram_floor_bytes);
    let ram_cap = user.max_ram.map(|u| u.min(effective_ram_bytes)).unwrap_or(effective_ram_bytes);
    let effective_ram_budget = ram_cap.min(usable);

    let base_threads = match user.max_threads {
        Some(u) if u >= 1 => quota_cores.min(u),
        _ => quota_cores,
    };
    let (effective_threads, under_pressure, pressure_reason) = if effective_available_ram <= ram_floor_bytes {
        (1, true, Some("available-ram-floor".to_string()))
    } else if user.max_threads.is_none()
        && let Some(load) = snap.load_avg_1m
        && load > quota_cores as f64
    {
        let backoff = (quota_cores as f64 - (load - quota_cores as f64)).round().max(1.0) as usize;
        (backoff.clamp(1, quota_cores), true, Some(format!("high-cpu-load({load:.2})")))
    } else {
        (base_threads.max(1), false, None)
    };

    let auto_page = if effective_ram_bytes <= 4 * GIB || usable < 256 * MIB {
        16 * MIB
    } else if effective_ram_bytes <= 12 * GIB || usable < GIB {
        64 * MIB
    } else {
        256 * MIB
    };
    let effective_page_size = if effective_ram_budget > 0 {
        auto_page.min((effective_ram_budget / 2).max(MIB)).max(MIB)
    } else {
        16 * MIB
    } as usize;

    let tier_cache = if effective_ram_bytes <= 4 * GIB {
        128 * MIB
    } else if effective_ram_bytes <= 8 * GIB {
        256 * MIB
    } else if effective_ram_bytes <= 16 * GIB {
        512 * MIB
    } else {
        GIB
    };
    let effective_mount_cache = if effective_ram_budget > 0 {
        tier_cache.min(effective_ram_budget).max(16 * MIB)
    } else {
        16 * MIB
    } as usize;

    let gpu_allowed = user.gpu_mode != GpuMode::Off && effective_available_ram > ram_floor_bytes;
    let effective_gpu_mem = if !gpu_allowed {
        0
    } else {
        user.max_gpu_mem.unwrap_or(usable).min(usable)
    };

    GovernorPlan {
        host_cores,
        quota_cores,
        effective_threads,
        effective_ram_bytes,
        effective_available_ram,
        ram_floor_bytes,
        effective_ram_budget,
        effective_page_size,
        effective_mount_cache,
        gpu_allowed,
        effective_gpu_mem,
        under_pressure,
        pressure_reason,
    }
}

pub fn active_plan(user: &UserLimits) -> GovernorPlan {
    let mut u = user.clone();
    if u.max_threads.is_none()
        && let Ok(v) = std::env::var("TIPITI_THREADS")
        && let Ok(n) = v.trim().parse::<usize>()
        && n >= 1
    {
        u.max_threads = Some(n);
    }
    compute_plan(&sample_host(), &u)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_linux_meminfo_and_cgroups() {
        assert_eq!(parse_meminfo_available("MemTotal: 8000 kB\nMemAvailable: 2048 kB\n"), Some(2048 * 1024));
        assert_eq!(parse_cgroup_v2_cpu("200000 100000\n"), Some(2));
        assert_eq!(parse_cgroup_v2_cpu("max 100000\n"), None);
        assert_eq!(parse_cgroup_v1_cpu("150000", "100000"), Some(2));
        assert_eq!(parse_cgroup_v1_cpu("-1", "100000"), None);
        assert_eq!(parse_cgroup_mem_limit("536870912\n"), Some(536870912));
        assert_eq!(parse_cgroup_mem_limit("max\n"), None);
        assert_eq!(parse_cgroup_mem_limit("9223372036854771712\n"), None);
    }

    #[test]
    fn honors_user_caps_cgroup_floor_and_load_backoff() {
        let snap = HostSnapshot {
            host_cores: 16,
            cgroup_cores: Some(4),
            total_ram_bytes: 32 * GIB,
            available_ram_bytes: 16 * GIB,
            cgroup_ram_limit: Some(8 * GIB),
            cgroup_ram_used: Some(2 * GIB),
            load_avg_1m: Some(1.0),
        };
        let p = compute_plan(&snap, &UserLimits { max_threads: Some(2), max_ram: Some(2 * GIB), max_gpu_mem: Some(512 * MIB), ..Default::default() });
        assert_eq!(p.quota_cores, 4);
        assert_eq!(p.effective_threads, 2);
        assert_eq!(p.effective_ram_budget, 2 * GIB);
        assert_eq!(p.effective_gpu_mem, 512 * MIB);
        assert!(p.gpu_allowed && !p.under_pressure);

        // Low available RAM drops threads to 1, RAM budget to 0, and disables GPU.
        let low = HostSnapshot { available_ram_bytes: 200 * MIB, ..snap.clone() };
        let pl = compute_plan(&low, &UserLimits { ram_floor: Some(512 * MIB), ..Default::default() });
        assert_eq!(pl.effective_threads, 1);
        assert_eq!(pl.effective_ram_budget, 0);
        assert!(!pl.gpu_allowed && pl.effective_gpu_mem == 0 && pl.under_pressure);

        // High load backs off auto threads without violating floor.
        let busy = HostSnapshot { load_avg_1m: Some(6.0), ..snap };
        let pb = compute_plan(&busy, &UserLimits::default());
        assert_eq!(pb.effective_threads, 2);
        assert!(pb.under_pressure);
    }
}

