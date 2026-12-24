// Compiles the native Objective-C Metal 4 probe shim on macOS only.
fn main() {
    #[cfg(target_os = "macos")]
    {
        let out_dir = std::env::var("OUT_DIR").expect("OUT_DIR missing");
        let obj = format!("{out_dir}/metal_probe.o");
        let lib = format!("{out_dir}/libtarl_metal_probe.a");
        let status = std::process::Command::new("clang")
            .args(["-O3", "-fobjc-arc", "-c", "native/metal_probe.m", "-o", &obj])
            .status()
            .expect("failed to run clang for metal_probe.m");
        assert!(status.success(), "clang failed on native/metal_probe.m");
        let ar_status = std::process::Command::new("ar")
            .args(["rcs", &lib, &obj])
            .status()
            .expect("failed to run ar for libtarl_metal_probe.a");
        assert!(ar_status.success(), "ar failed on libtarl_metal_probe.a");
        println!("cargo:rustc-link-search=native={out_dir}");
        println!("cargo:rustc-link-lib=static=tarl_metal_probe");
        println!("cargo:rustc-link-lib=framework=Metal");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=objc");
        println!("cargo:rerun-if-changed=native/metal_probe.m");
    }
}
