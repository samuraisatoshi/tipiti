# Contributing to Tipiti

Thank you for contributing to **Tipiti**.

## Engineering Rules
- **Zero external Rust crates:** Core uses `std` only, linking system `libzstd` and optional OS GPU backends (`Metal` on macOS).
- **File size limit:** Every Rust source file under `crates/*/src/*.rs` must be **540 lines or fewer**.
- **Comment limit:** Keep comments concise (2 lines maximum).
- **Zero-Regret MDL:** Every domain transform must never emit output larger than raw input.
- **Safety & integrity:** Enforce path-traversal rejection, `CRC32C` header/index verification, and per-block `XXH64` integrity checks.
- **Backwards compatibility:** Preserve read compatibility with legacy `.tarl` v1 (`TARL\x00\x01` / `LRAT`) and POSIX `ustar` archives.

## Prerequisites
- Rust stable toolchain (`edition = "2024"`)
- System `libzstd` (`brew install zstd` on macOS, `sudo apt-get install libzstd-dev` on Debian/Ubuntu)

## Local Verification Gates
```sh
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release
wc -l crates/*/src/*.rs
```

Open pull requests against `dev` using focused topic branches (`feature/<topic>` or `fix/<defect>`).

## License, CLA & AI-Assisted Contributions
- **100% OSI Open Source (`AGPL-3.0-only`):** Tipiti is licensed under [LICENSE](LICENSE), with optional commercial exceptions and enterprise support under [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md).
- **Contributor License Agreement (`CLA.md`):** Contributors retain their copyright and agree to [CLA.md](CLA.md) so Tipiti can remain dual-licensed. Include `I agree to the Tipiti CLA (CLA.md).` in your first pull request.
- **AI coding assistants welcome:** You may author, test, and submit pull requests using your own chosen tools or AI assistants, provided you review the code, pass all verification gates, and hold the right to submit it under [CLA.md](CLA.md).
