// Read-only virtual disk mount command powered by loopback ONC-RPC / NFSv3.
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;
use tipiti_core::format_size;
use tipiti_core::nfs3::Nfs3Server;
use tipiti_core::vfs::VirtualFs;

fn mount_nfs(port: u16, mnt: &Path) -> Result<(), String> {
    let opts = format!("nolocks,vers=3,tcp,rsize=1048576,port={port},mountport={port},ro");
    #[cfg(target_os = "macos")]
    let status = Command::new("/sbin/mount_nfs")
        .args(["-o", &opts, "127.0.0.1:/"])
        .arg(mnt)
        .status()
        .map_err(|e| format!("failed to run /sbin/mount_nfs: {e}"))?;
    #[cfg(target_os = "linux")]
    let status = Command::new("mount")
        .args(["-t", "nfs", "-o", &opts.replace("nolocks", "nolock"), "127.0.0.1:/"])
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
    let opts = crate::args::parse_mount(raw_args)?;
    let vfs = VirtualFs::open(&opts.archive, opts.cache_bytes)?;
    let files = vfs.node_count().saturating_sub(1);
    let raw_bytes = vfs.total_raw_bytes();
    let srv = Nfs3Server::bind(vfs, opts.port)?;
    let port = srv.port();
    let stop = srv.shutdown_handle();

    tipiti_hw::install_stop_handler();
    let server_thread = thread::spawn(move || srv.serve());

    if opts.serve_only {
        println!(
            "serving {} ({} entries, {} raw) on 127.0.0.1:{} (read-only NFSv3, cache={})",
            opts.archive.display(), files, format_size(raw_bytes), port, format_size(opts.cache_bytes as u64)
        );
        println!("hint: mount_nfs -o nolocks,vers=3,tcp,rsize=1048576,port={port},mountport={port},ro 127.0.0.1:/ <mnt>");
    } else if let Some(mnt) = &opts.mountpoint {
        fs::create_dir_all(mnt).map_err(|e| format!("create mountpoint {}: {e}", mnt.display()))?;
        if let Err(e) = mount_nfs(port, mnt) {
            stop.store(true, Ordering::Relaxed);
            let _ = server_thread.join();
            return Err(e);
        }
        println!(
            "mounted {} -> {} ({} entries, {} raw, ro NFSv3 127.0.0.1:{})",
            opts.archive.display(), mnt.display(), files, format_size(raw_bytes), port
        );
    }

    while !tipiti_hw::stop_requested() {
        thread::sleep(Duration::from_millis(100));
    }

    if !opts.serve_only
        && let Some(mnt) = &opts.mountpoint
    {
        unmount_nfs(mnt);
    }
    stop.store(true, Ordering::Relaxed);
    let _ = server_thread.join().map_err(|_| "nfs3 server thread panicked")??;
    println!("unmounted cleanly");
    Ok(())
}
