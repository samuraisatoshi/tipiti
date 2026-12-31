// Compiles native OS probes (Unix), Metal 4 shim (macOS), or links kernel32 (Windows).
use std::env;

fn main() {
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR missing");
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    if target_os == "windows" {
        println!("cargo:rustc-link-lib=kernel32");
        return;
    }

    if target_os == "linux" {
        println!("cargo:rustc-link-lib=dl");
    }

    if env::var_os("CARGO_CFG_UNIX").is_some() {
        let obj = format!("{out_dir}/sys_os.o");
        let lib = format!("{out_dir}/libtipiti_sys_os.a");
        let status = std::process::Command::new("cc")
            .args(["-O2", "-c", "native/sys_os.c", "-o", &obj])
            .status()
            .expect("failed to run cc for sys_os.c");
        assert!(status.success(), "cc failed on native/sys_os.c");
        let ar = std::process::Command::new("ar")
            .args(["rcs", &lib, &obj])
            .status()
            .expect("failed to run ar for libtipiti_sys_os.a");
        assert!(ar.success(), "ar failed on libtipiti_sys_os.a");
        println!("cargo:rustc-link-search=native={out_dir}");
        println!("cargo:rustc-link-lib=static=tipiti_sys_os");
        println!("cargo:rerun-if-changed=native/sys_os.c");
    }

    if target_os == "macos" {
        let obj = format!("{out_dir}/metal_probe.o");
        let lib = format!("{out_dir}/libtipiti_metal_probe.a");
        let status = std::process::Command::new("clang")
            .args(["-O3", "-fobjc-arc", "-c", "native/metal_probe.m", "-o", &obj])
            .status()
            .expect("failed to run clang for metal_probe.m");
        assert!(status.success(), "clang failed on native/metal_probe.m");
        let ar = std::process::Command::new("ar")
            .args(["rcs", &lib, &obj])
            .status()
            .expect("failed to run ar for libtipiti_metal_probe.a");
        assert!(ar.success(), "ar failed on libtipiti_metal_probe.a");
        println!("cargo:rustc-link-search=native={out_dir}");
        println!("cargo:rustc-link-lib=static=tipiti_metal_probe");
        println!("cargo:rustc-link-lib=framework=Metal");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=objc");
        println!("cargo:rerun-if-changed=native/metal_probe.m");
    }
}
