// Read-only virtual disk mount command powered by pipelined loopback NFSv3.
use std::fs;
use std::path::Path;
#[cfg(not(windows))]
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;
use tipiti_core::nfs3::Nfs3Server;
use tipiti_core::vfs::{VfsOptions, VirtualFs};
use tipiti_core::{ResourceConfig, format_size};

#[derive(Clone, Copy)]
enum HintOs {
    Linux,
    Macos,
    Windows,
}

fn current_hint_os() -> HintOs {
    if cfg!(target_os = "linux") {
        HintOs::Linux
    } else if cfg!(windows) {
        HintOs::Windows
    } else {
        HintOs::Macos
    }
}

fn nfs_opts(port: u16, linux: bool, nfs_ra: usize) -> String {
    if linux {
        format!("nolock,soft,intr,vers=3,tcp,rsize=1048576,actimeo=300,port={port},mountport={port},ro")
    } else {
        format!("nolocks,soft,intr,deadtimeout=5,vers=3,tcp,rsize=1048576,readahead={nfs_ra},acregmin=60,acregmax=300,acdirmin=60,acdirmax=300,port={port},mountport={port},ro")
    }
}

fn serve_only_hint(port: u16, os: HintOs, nfs_ra: usize) -> String {
    match os {
        HintOs::Linux => {
            format!("mount -t nfs -o {} 127.0.0.1:/tipiti-{port} <mnt>", nfs_opts(port, true, nfs_ra))
        }
        HintOs::Macos => {
            format!("mount_nfs -o {} 127.0.0.1:/tipiti-{port} <mnt>", nfs_opts(port, false, nfs_ra))
        }
        HintOs::Windows => {
            format!("mount -o anon,nolock,fileaccess=4 127.0.0.1:/tipiti-{port} Z:   (requires Windows Client for NFS or WSL2; SMB is not used)")
        }
    }
}

fn mount_nfs(port: u16, mnt: &Path, nfs_ra: usize) -> Result<(), String> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    let export = format!("127.0.0.1:/tipiti-{port}");
    #[cfg(target_os = "macos")]
    let status = Command::new("/sbin/mount_nfs")
        .args(["-o", &nfs_opts(port, false, nfs_ra), &export])
        .arg(mnt)
        .status()
        .map_err(|e| format!("failed to run /sbin/mount_nfs: {e}"))?;
    #[cfg(target_os = "linux")]
    let status = Command::new("mount")
        .args(["-t", "nfs", "-o", &nfs_opts(port, true, nfs_ra), &export])
        .arg(mnt)
        .status()
        .map_err(|e| format!("failed to run mount: {e}"))?;
    #[cfg(windows)]
    {
        let _ = (port, mnt, nfs_ra);
        Err("direct mount is unsupported on Windows (SMB is not used); use --serve-only for loopback TCP NFSv3 (Windows Client for NFS or WSL2)".into())
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        let _ = (port, mnt, nfs_ra);
        Err("direct mount unsupported on this OS; use --serve-only".into())
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        if !status.success() {
            return Err(format!("mount_nfs exited with status {status}"));
        }
        Ok(())
    }
}

fn unmount_nfs(mnt: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("/sbin/umount").arg(mnt).status();
    #[cfg(target_os = "linux")]
    let _ = Command::new("umount").arg(mnt).status();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = mnt;
}

pub fn cmd_mount(raw_args: &[String]) -> Result<(), String> {
    let plan = tipiti_hw::governor::active_plan(&tipiti_hw::governor::UserLimits::default());
    let default_cache = plan.effective_mount_cache;
    let default_workers = plan.effective_threads.clamp(1, 8);
    let opts = crate::args::parse_mount(raw_args, default_cache, default_workers)?;
    let vfs_opts = VfsOptions {
        cache_bytes: opts.cache_bytes,
        buffer_bytes: opts.buffer_bytes,
        workers: opts.workers,
        readahead: opts.readahead,
    };
    let eff_buf = opts
        .buffer_bytes
        .unwrap_or_else(|| ResourceConfig::default_mount_buffer_bytes(opts.cache_bytes));
    let nfs_ra = (eff_buf / (1024 * 1024)).clamp(4, 64);
    let buf_label = match opts.buffer_bytes {
        Some(b) => format_size(b as u64),
        None => format!("auto(<={})", format_size(eff_buf as u64)),
    };
    let reader = Arc::new(crate::remote_cli::open_archive_target(&opts.archive, &opts.crypto, &opts.remote)?);
    if reader.is_non_nfs() {
        return Err("archive was created with --profile ultra (FLAG_NON_NFS) and cannot be mounted over NFSv3; use 'tipiti extract' or 'tipiti list' instead".into());
    }
    let shown = crate::remote_cli::display_target(&opts.archive);
    let enc_label = if reader.is_encrypted() { ", encrypted=pqc-hybrid" } else { "" };
    let vfs = VirtualFs::open_with_reader(reader, vfs_opts)?;
    let files = vfs.node_count().saturating_sub(1);
    let raw_bytes = vfs.total_raw_bytes();
    let srv = Nfs3Server::bind(vfs, opts.port)?.with_max_clients(opts.max_clients);
    let vfs_ref = srv.vfs();
    let port = srv.port();
    let stop = srv.shutdown_handle();
    let ra_label = if opts.readahead == 0 {
        "auto".to_string()
    } else {
        opts.readahead.to_string()
    };

    tipiti_hw::install_stop_handler();
    let server_thread = thread::spawn(move || srv.serve());

    if opts.serve_only {
        println!(
            "serving {} ({} entries, {} raw) on 127.0.0.1:{} (ro NFSv3{enc_label}, cache={}, buffer={}, workers={}, readahead={}, max_clients={})",
            shown, files, format_size(raw_bytes), port,
            format_size(opts.cache_bytes as u64), buf_label, opts.workers, ra_label, opts.max_clients
        );
        println!("hint: {}", serve_only_hint(port, current_hint_os(), nfs_ra));
    } else if let Some(mnt) = &opts.mountpoint {
        fs::create_dir_all(mnt).map_err(|e| format!("create mountpoint {}: {e}", mnt.display()))?;
        if let Err(e) = mount_nfs(port, mnt, nfs_ra) {
            stop.store(true, Ordering::Relaxed);
            let _ = server_thread.join();
            return Err(e);
        }
        println!(
            "mounted {} -> {} ({} entries, {} raw, ro NFSv3{enc_label} 127.0.0.1:{}, cache={}, buffer={}, workers={}, readahead={}, max_clients={})",
            shown, mnt.display(), files, format_size(raw_bytes), port,
            format_size(opts.cache_bytes as u64), buf_label, opts.workers, ra_label, opts.max_clients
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
        "unmounted cleanly (served={}, hits={} [{:.1}%], misses={}, coalesced={}, prefetched={}, cancelled={}, evictions={}, peak_buf={}, streams={}, decode_waits={}, peak_inflight={})",
        format_size(st.bytes_served), st.cache_hits, hit_pct, st.cache_misses,
        st.coalesced_waits, st.prefetch_completed, st.prefetch_cancelled,
        st.evictions, format_size(st.peak_cache_bytes as u64),
        st.active_streams, st.decode_waits, format_size(st.peak_inflight_bytes as u64)
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::serve_only_hint;

    #[test]
    fn serve_only_hint_matches_target_os() {
        let linux_hint = serve_only_hint(2049, super::HintOs::Linux, 16);
        assert!(linux_hint.starts_with("mount -t nfs -o nolock,"));
        assert!(!linux_hint.contains("mount_nfs"));
        assert!(!linux_hint.contains("nolocks"));
        assert!(!linux_hint.contains("deadtimeout"));
        assert!(!linux_hint.contains("readahead"));

        let mac_hint = serve_only_hint(2049, super::HintOs::Macos, 16);
        assert!(mac_hint.starts_with("mount_nfs -o nolocks,"));
        assert!(mac_hint.contains("deadtimeout=5"));
        assert!(mac_hint.contains("readahead=16"));

        let win_hint = serve_only_hint(2049, super::HintOs::Windows, 16);
        assert!(win_hint.contains("127.0.0.1:/tipiti-2049"));
        assert!(win_hint.contains("SMB is not used"));
    }
}
