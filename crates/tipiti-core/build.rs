// Locates system/static libzstd on macOS, Linux, and Windows without external crates.
use std::env;
use std::path::{Path, PathBuf};

fn link_windows_zstd() {
    let arch_triplet = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        _ => "x64",
    };
    let force_static = env::var("ZSTD_STATIC").as_deref() == Ok("1");
    if let Ok(dir) = env::var("ZSTD_LIB_DIR")
        && !dir.is_empty()
    {
        let p = Path::new(&dir);
        let lib = env::var("ZSTD_LIB_NAME").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
            if p.join("zstd_static.lib").exists() {
                "zstd_static".into()
            } else {
                "zstd".into()
            }
        });
        println!("cargo:rustc-link-search=native={dir}");
        if force_static || lib == "zstd_static" {
            println!("cargo:rustc-link-lib=static={lib}");
        } else {
            println!("cargo:rustc-link-lib={lib}");
        }
        return;
    }
    if let Ok(vcpkg_root) = env::var("VCPKG_ROOT")
        && !vcpkg_root.is_empty()
    {
        let root = PathBuf::from(vcpkg_root).join("installed");
        let candidates = [
            (root.join(format!("{arch_triplet}-windows-static")).join("lib"), true),
            (root.join(format!("{arch_triplet}-windows")).join("lib"), false),
        ];
        for (dir, is_static) in candidates {
            if dir.join("zstd_static.lib").exists() {
                println!("cargo:rustc-link-search=native={}", dir.display());
                println!("cargo:rustc-link-lib=static=zstd_static");
                return;
            }
            if dir.join("zstd.lib").exists() {
                println!("cargo:rustc-link-search=native={}", dir.display());
                if is_static || force_static {
                    println!("cargo:rustc-link-lib=static=zstd");
                } else {
                    println!("cargo:rustc-link-lib=zstd");
                }
                return;
            }
        }
    }
    println!("cargo:rustc-link-lib=zstd");
}

fn main() {
    for var in ["ZSTD_LIB_DIR", "ZSTD_LIB_NAME", "ZSTD_STATIC", "VCPKG_ROOT"] {
        println!("cargo:rerun-if-env-changed={var}");
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        link_windows_zstd();
        return;
    }
    let candidates = [
        "/opt/homebrew/opt/zstd/lib",
        "/usr/local/opt/zstd/lib",
        "/usr/lib/aarch64-linux-gnu",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib",
    ];
    for dir in candidates {
        if Path::new(dir).join("libzstd.a").exists()
            || Path::new(dir).join("libzstd.dylib").exists()
            || Path::new(dir).join("libzstd.so").exists()
        {
            println!("cargo:rustc-link-search=native={dir}");
            break;
        }
    }
    println!("cargo:rustc-link-lib=zstd");
}
