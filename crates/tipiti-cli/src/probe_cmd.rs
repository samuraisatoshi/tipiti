// `tipiti probe` command reporting live CPU, RAM, cgroup, governor plan, and GPU metrics.
use tipiti_core::format_size;
use tipiti_hw::governor::{UserLimits, compute_plan, sample_host};

pub fn cmd_probe(args: &[String]) -> Result<(), String> {
    let mut json_out = false;
    for a in args {
        match a.as_str() {
            "--json" => json_out = true,
            other => return Err(format!("unknown flag '{other}' for probe (expected --json)")),
        }
    }
    let r = tipiti_hw::probe();
    let snap = sample_host();
    let plan = compute_plan(&snap, &UserLimits::default());
    let dispatch_dedup = if r.use_gpu_for_dedup && plan.gpu_allowed { "gpu-zerocopy" } else { "cpu" };
    let simd = tipiti_core::active_tensor_simd();

    if json_out {
        let cg_cores = snap.cgroup_cores.map_or("null".to_string(), |v| v.to_string());
        let cg_lim = snap.cgroup_ram_limit.map_or("null".to_string(), |v| v.to_string());
        let cg_used = snap.cgroup_ram_used.map_or("null".to_string(), |v| v.to_string());
        let load = snap.load_avg_1m.map_or("null".to_string(), |v| format!("{v:.2}"));
        let gpu_name = r.gpu_name.as_deref().map_or("null".to_string(), |g| format!("\"{g}\""));
        let gpu_ms = r.dedup_gpu_ms.map_or("null".to_string(), |m| format!("{m:.2}"));
        let reason = plan.pressure_reason.as_deref().map_or("null".to_string(), |s| format!("\"{s}\""));
        println!(
            "{{\"host_cores\":{},\"cgroup_cores\":{cg_cores},\"quota_cores\":{},\"effective_threads\":{},\
              \"total_ram_bytes\":{},\"available_ram_bytes\":{},\"cgroup_ram_limit\":{cg_lim},\"cgroup_ram_used\":{cg_used},\
              \"ram_floor_bytes\":{},\"effective_ram_budget\":{},\"auto_page_size\":{},\"auto_mount_cache\":{},\
              \"load_avg_1m\":{load},\"under_pressure\":{},\"pressure_reason\":{reason},\
              \"gpu_device\":{gpu_name},\"unified_memory\":{},\"gpu_allowed\":{},\"effective_gpu_mem\":{},\
              \"dedup_bytes\":{},\"dedup_cpu_ms\":{:.2},\"dedup_gpu_ms\":{gpu_ms},\"dedup_parity_ok\":{},\
              \"dispatch_dedup\":\"{dispatch_dedup}\",\"tensor_simd\":\"{simd}\"}}",
            snap.host_cores, plan.quota_cores, plan.effective_threads,
            snap.total_ram_bytes, snap.available_ram_bytes,
            plan.ram_floor_bytes, plan.effective_ram_budget,
            plan.effective_page_size, plan.effective_mount_cache,
            plan.under_pressure, r.unified_memory, plan.gpu_allowed, plan.effective_gpu_mem,
            r.dedup_bytes, r.dedup_cpu_ms, r.dedup_parity_ok
        );
        return Ok(());
    }

    println!("CPU cores:      {} (quota={}, auto_threads={})", snap.host_cores, plan.quota_cores, plan.effective_threads);
    if let Some(load) = snap.load_avg_1m {
        println!("Load avg (1m):  {load:.2} (pressure={})", plan.under_pressure);
    }
    println!(
        "System RAM:     {} total | {} available | {} floor | {} budget (auto page={}, cache={})",
        format_size(snap.total_ram_bytes),
        format_size(plan.effective_available_ram),
        format_size(plan.ram_floor_bytes),
        format_size(plan.effective_ram_budget),
        format_size(plan.effective_page_size as u64),
        format_size(plan.effective_mount_cache as u64),
    );
    if snap.cgroup_cores.is_some() || snap.cgroup_ram_limit.is_some() {
        println!("Cgroup limits:  cores={:?} | mem_max={:?} | mem_cur={:?}", snap.cgroup_cores, snap.cgroup_ram_limit, snap.cgroup_ram_used);
    }
    match &r.gpu_name {
        Some(g) => println!("GPU device:     {} (unified_memory={}, allowed={})", g, r.unified_memory, plan.gpu_allowed),
        None => println!("GPU device:     none"),
    }
    if r.dedup_bytes > 0 {
        let gb = r.dedup_bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        println!("Dedup 64 MiB:   CPU {:.2} ms ({:.2} GB/s)", r.dedup_cpu_ms, gb / (r.dedup_cpu_ms / 1000.0));
        if let Some(gm) = r.dedup_gpu_ms {
            println!("                GPU {:.2} ms ({:.2} GB/s, parity_ok={})", gm, gb / (gm / 1000.0), r.dedup_parity_ok);
        }
    }
    println!("Dispatch:       dedup={dispatch_dedup} | blocks=cpu-{}c | transpose=cpu-1c | tensor_simd={simd}", plan.effective_threads);
    Ok(())
}

