// Locates system libzstd on macOS (Homebrew) and Linux without external crates.
use std::path::Path;

fn main() {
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
