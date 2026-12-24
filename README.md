# TARL — Hardware-Aware Indexed Archiver (Rust + Multi-Core + GPU)

`tarl` is a lossless, indexed, hardware-aware evolution of POSIX `tar` written in **Rust** with multi-core block parallelism, ontological columnar compression, entropy-probe `STORE` bypass, and opt-in **Metal 4** zero-copy GPU auto-probing on Apple Silicon.

> **History:** The initial pure ARM64 Assembly spike (`v0.1.0`) is preserved on Git tag `archive/asm-v0.1`. Based on three **Parabok** campaigns (`text-pt-ontology`, `structured-ontology`, `media-intelligence`) and the Apple M5 `hw-dispatch` campaign, the project pivoted to Rust for memory safety, 6-target portability, and heterogeneous CPU/GPU dispatch.

## Measured Evidence Highlights (Parabok, 100% Lossless)
- **Structured logs (`ONTOLOGY_COLUMNAR`):** **8,048 B vs 38,464 B (`zstd -3`, 4.78× smaller)** and **8,758 B vs 65,346 B (`lz4 -1`, 7.46× smaller)**.
- **Pre-compressed media (`STORE` bypass > 7.75 bpb):** Eliminates `zstd` bloat on H.264 MP4 (`40,808 B` vs `40,821 B`) with zero wasted CPU.
- **Multi-core scaling (Apple M5, 10 cores, 256 MiB × 1 MiB blocks):** `zstd -3` reaches **12.08 GB/s** (`5.83×` over single-core).
- **Apple M5 Metal 4 zero-copy GPU:** `dedup_fingerprint` hits **47.05 GB/s** (`2.69×` vs 10c CPU); `sad_motion_4k` runs **5.46×** faster than 10c CPU (and `5.0×` faster even after PCIe Gen4 copy overhead).
- **Auto-probe protects against bad GPU dispatch:** Naive GPU histogram (`entropy_4k`) spilled to local memory (`57.50 ms` vs `15.39 ms` on 10c CPU) and is kept on CPU automatically.

## Cargo Workspace
```text
Cargo.toml
crates/
  tarl-core/   TARL v1 framing, CRC32C, XXH64, content router, entropy probe, ONTOLOGY_COLUMNAR, ustar detector, libzstd FFI
  tarl-hw/     Multi-core worker pool, Apple M5 Metal 4 zero-copy compute bridge, runtime auto-probe
  tarl-cli/    CLI: create, list, extract, verify, probe, --version, --help
vault/
  00-Architecture/  Architecture, format spec, Parabok compression & hw-dispatch reports
  12-Scope-Docs/    Card Policy v2 scope documents
```

## Quickstart
```sh
cargo build --release
cargo test
./target/release/tarl probe
./target/release/tarl create archive.tarl ./my_dir
./target/release/tarl list archive.tarl
./target/release/tarl verify archive.tarl
./target/release/tarl extract archive.tarl -C ./out [single/entry]
```
