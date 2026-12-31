// `tipiti probe` command reporting live CPU, RAM, cgroup, governor plan, and GPU metrics.
use tipiti_core::{format_size, parse_size};
use tipiti_hw::governor::{GpuMode, UserLimits, compute_plan, sample_host};

pub fn cmd_probe(args: &[String]) -> Result<(), String> {
    let mut json_out = false;
    let mut gpu_mode = GpuMode::Auto;
    let mut max_gpu_mem: Option<u64> = None;
    let mut i = 0usize;
    while i < args.len() {
        match args[i].as_str() {
            "--json" => json_out = true,
            "--no-gpu" => gpu_mode = GpuMode::Off,
            "--gpu" => gpu_mode = GpuMode::Force,
            "--gpu-mem-limit" => {
                i += 1;
                let v = args.get(i).ok_or("--gpu-mem-limit requires a SIZE")?;
                max_gpu_mem = Some(parse_size(v)?);
            }
            other => return Err(format!("unknown flag '{other}' for probe (expected --json, --gpu, --no-gpu, --gpu-mem-limit SIZE)")),
        }
        i += 1;
    }
    let r = tipiti_hw::probe();
    let snap = sample_host();
    let plan = compute_plan(&snap, &UserLimits { gpu_mode, max_gpu_mem, ..Default::default() });
    let allow = plan.gpu_allowed && plan.effective_gpu_mem > 0;
    let d_dedup = if r.use_gpu_for_dedup && allow { "gpu-zerocopy" } else { "cpu" };
    let d_hash = if r.use_gpu_for_hash && allow { "gpu-zerocopy" } else { "cpu" };
    let d_xfm = if r.use_gpu_for_transform && allow { "gpu-zerocopy" } else { "cpu" };
    let simd = tipiti_core::active_tensor_simd();

    if json_out {
        let opt_u64 = |o: Option<u64>| o.map_or("null".to_string(), |v| v.to_string());
        let cg_cores = snap.cgroup_cores.map_or("null".to_string(), |v| v.to_string());
        let load = snap.load_avg_1m.map_or("null".to_string(), |v| format!("{v:.2}"));
        let gpu_name = r.gpu_name.as_deref().map_or("null".to_string(), |g| format!("\"{g}\""));
        let opt_ms = |o: Option<f64>| o.map_or("null".to_string(), |m| format!("{m:.2}"));
        let reason = plan.pressure_reason.as_deref().map_or("null".to_string(), |s| format!("\"{s}\""));
        println!(
            "{{\"host_cores\":{},\"cgroup_cores\":{cg_cores},\"quota_cores\":{},\"effective_threads\":{},\
              \"total_ram_bytes\":{},\"available_ram_bytes\":{},\"cgroup_ram_limit\":{},\"cgroup_ram_used\":{},\
              \"ram_floor_bytes\":{},\"effective_ram_budget\":{},\"auto_page_size\":{},\"auto_mount_cache\":{},\
              \"load_avg_1m\":{load},\"under_pressure\":{},\"pressure_reason\":{reason},\
              \"gpu_backend\":\"{}\",\"gpu_device\":{gpu_name},\"unified_memory\":{},\"gpu_max_working_set\":{},\
              \"gpu_allowed\":{},\"effective_gpu_mem\":{},\
              \"dedup_bytes\":{},\"dedup_cpu_ms\":{:.2},\"dedup_gpu_ms\":{},\"dedup_parity_ok\":{},\
              \"batch_hash_bytes\":{},\"batch_hash_cpu_ms\":{:.2},\"batch_hash_gpu_ms\":{},\"batch_hash_parity_ok\":{},\
              \"transform_bytes\":{},\"transform_cpu_ms\":{:.2},\"transform_gpu_ms\":{},\"transform_parity_ok\":{},\
              \"dispatch_dedup\":\"{d_dedup}\",\"dispatch_hash\":\"{d_hash}\",\"dispatch_transform\":\"{d_xfm}\",\"tensor_simd\":\"{simd}\"}}",
            snap.host_cores, plan.quota_cores, plan.effective_threads,
            snap.total_ram_bytes, snap.available_ram_bytes,
            opt_u64(snap.cgroup_ram_limit), opt_u64(snap.cgroup_ram_used),
            plan.ram_floor_bytes, plan.effective_ram_budget,
            plan.effective_page_size, plan.effective_mount_cache,
            plan.under_pressure, r.gpu_backend, r.unified_memory, r.gpu_max_working_set,
            plan.gpu_allowed, plan.effective_gpu_mem,
            r.dedup_bytes, r.dedup_cpu_ms, opt_ms(r.dedup_gpu_ms), r.dedup_parity_ok,
            r.batch_hash_bytes, r.batch_hash_cpu_ms, opt_ms(r.batch_hash_gpu_ms), r.batch_hash_parity_ok,
            r.transform_bytes, r.transform_cpu_ms, opt_ms(r.transform_gpu_ms), r.transform_parity_ok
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
        Some(g) => println!(
            "GPU device:     {} (backend={}, unified_memory={}, max_ws={}, allowed={}, budget={})",
            g, r.gpu_backend, r.unified_memory, format_size(r.gpu_max_working_set),
            plan.gpu_allowed, format_size(plan.effective_gpu_mem)
        ),
        None => println!("GPU device:     none (backend={})", r.gpu_backend),
    }
    let print_bench = |label: &str, bytes: usize, cpu_ms: f64, gpu_ms: Option<f64>, parity: bool| {
        if bytes == 0 { return; }
        let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
        println!("{label:<15} CPU {:.2} ms ({:.2} GB/s)", cpu_ms, gb / (cpu_ms / 1000.0).max(1e-9));
        if let Some(gm) = gpu_ms {
            println!("{:<15} GPU {:.2} ms ({:.2} GB/s, parity_ok={parity})", "", gm, gb / (gm / 1000.0).max(1e-9));
        }
    };
    print_bench("Dedup 64 MiB:", r.dedup_bytes, r.dedup_cpu_ms, r.dedup_gpu_ms, r.dedup_parity_ok);
    print_bench("XXH64 64 MiB:", r.batch_hash_bytes, r.batch_hash_cpu_ms, r.batch_hash_gpu_ms, r.batch_hash_parity_ok);
    print_bench("BF16  32 MiB:", r.transform_bytes, r.transform_cpu_ms, r.transform_gpu_ms, r.transform_parity_ok);
    println!(
        "Dispatch:       dedup={d_dedup} | hash={d_hash} | transform={d_xfm} | blocks=cpu-{}c | tensor_simd={simd}",
        plan.effective_threads
    );
    Ok(())
}

