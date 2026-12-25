// Read-only virtual disk mount command powered by pipelined loopback NFSv3.
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;
use tipiti_core::nfs3::Nfs3Server;
use tipiti_core::vfs::{VfsOptions, VirtualFs};
use tipiti_core::{ResourceConfig, format_size};

fn nfs_opts(port: u16, linux: bool) -> String {
    if linux {
        format!("nolock,soft,intr,vers=3,tcp,rsize=1048576,actimeo=300,port={port},mountport={port},ro")
    } else {
        format!("nolocks,soft,intr,deadtimeout=5,vers=3,tcp,rsize=1048576,readahead=16,acregmin=60,acregmax=300,acdirmin=60,acdirmax=300,port={port},mountport={port},ro")
    }
}

fn mount_nfs(port: u16, mnt: &Path) -> Result<(), String> {
    let export = format!("127.0.0.1:/tipiti-{port}");
    #[cfg(target_os = "macos")]
    let status = Command::new("/sbin/mount_nfs")
        .args(["-o", &nfs_opts(port, false), &export])
        .arg(mnt)
        .status()
        .map_err(|e| format!("failed to run /sbin/mount_nfs: {e}"))?;
    #[cfg(target_os = "linux")]
    let status = Command::new("mount")
        .args(["-t", "nfs", "-o", &nfs_opts(port, true), &export])
        .arg(mnt)
        .status()
        .map_err(|e| format!("failed to run mount: {e}"))?;
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let status: std::process::ExitStatus = return Err("direct mount unsupported on this OS; use --serve-only".into());
    if !status.success() {
        return Err(format!("mount_nfs exited with status {status}"));
    }
    Ok(())
}

fn unmount_nfs(mnt: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("/sbin/umount").arg(mnt).status();
    #[cfg(target_os = "linux")]
    let _ = Command::new("umount").arg(mnt).status();
}

pub fn cmd_mount(raw_args: &[String]) -> Result<(), String> {
    let default_cache = ResourceConfig::default_mount_cache_bytes(tipiti_hw::total_ram_bytes());
    let default_workers = tipiti_hw::available_cores().clamp(2, 8);
    let opts = crate::args::parse_mount(raw_args, default_cache, default_workers)?;
    let vfs_opts = VfsOptions { cache_bytes: opts.cache_bytes, workers: opts.workers, readahead: opts.readahead };
    let vfs = VirtualFs::open_with_options(&opts.archive, vfs_opts)?;
    let files = vfs.node_count().saturating_sub(1);
    let raw_bytes = vfs.total_raw_bytes();
    let srv = Nfs3Server::bind(vfs, opts.port)?;
    let vfs_ref = srv.vfs();
    let port = srv.port();
    let stop = srv.shutdown_handle();
    let ra_label = if opts.readahead == 0 {
        format!("auto({})", (opts.workers * 2).clamp(4, 16))
    } else {
        opts.readahead.to_string()
    };

    tipiti_hw::install_stop_handler();
    let server_thread = thread::spawn(move || srv.serve());

    if opts.serve_only {
        println!(
            "serving {} ({} entries, {} raw) on 127.0.0.1:{} (ro NFSv3, cache={}, workers={}, readahead={})",
            opts.archive.display(), files, format_size(raw_bytes), port,
            format_size(opts.cache_bytes as u64), opts.workers, ra_label
        );
        println!("hint: mount_nfs -o {} 127.0.0.1:/tipiti-{port} <mnt>", nfs_opts(port, false));
    } else if let Some(mnt) = &opts.mountpoint {
        fs::create_dir_all(mnt).map_err(|e| format!("create mountpoint {}: {e}", mnt.display()))?;
        if let Err(e) = mount_nfs(port, mnt) {
            stop.store(true, Ordering::Relaxed);
            let _ = server_thread.join();
            return Err(e);
        }
        println!(
            "mounted {} -> {} ({} entries, {} raw, ro NFSv3 127.0.0.1:{}, cache={}, workers={}, readahead={})",
            opts.archive.display(), mnt.display(), files, format_size(raw_bytes), port,
            format_size(opts.cache_bytes as u64), opts.workers, ra_label
        );
    }

    while !tipiti_hw::stop_requested() {
        thread::sleep(Duration::from_millis(100));
    }

    if !opts.serve_only && let Some(mnt) = &opts.mountpoint {
        unmount_nfs(mnt);
    }
    stop.store(true, Ordering::Relaxed);
    server_thread.join().map_err(|_| "nfs3 server thread panicked")??;
    let st = vfs_ref.stats();
    let total = st.cache_hits + st.cache_misses + st.coalesced_waits;
    let hit_pct = if total > 0 { st.cache_hits as f64 * 100.0 / total as f64 } else { 0.0 };
    println!(
        "unmounted cleanly (served={}, hits={} [{:.1}%], misses={}, coalesced={}, prefetched={})",
        format_size(st.bytes_served), st.cache_hits, hit_pct, st.cache_misses, st.coalesced_waits, st.prefetch_completed
    );
    Ok(())
}
