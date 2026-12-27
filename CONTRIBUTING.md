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

## License & AI-Assisted Contributions
- **Inbound = Outbound (`LicenseRef-Tipiti-MITNC-1.0`):** Contributions are accepted under [LICENSE](LICENSE) — no separate CLA is required.
- **AI coding assistants welcome:** Independent contributors may author, test, and submit pull requests using their own chosen tools or AI models (including Anthropic models such as Claude or Opus configured for non-Anthropic use / training opt-out). Section 4 (`MITNC-1.0`) bars Anthropic scraping and training, not independent developers contributing to Tipiti.
