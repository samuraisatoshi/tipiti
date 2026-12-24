# TARL Architecture (Rust + Multi-Core CPU + Heterogeneous GPU)

## Strategic Pivot from `archive/asm-v0.1`
The pure Assembly spike (`archive/asm-v0.1`) proved minimal host binaries work, but Parabok measurements showed:
- The biggest compression wins come from **indexed framing**, **entropy `STORE` bypass**, and **`ONTOLOGY_COLUMNAR`** (`4.78×–7.46×` smaller than `zstd`/`lz4`).
- The biggest throughput wins come from **10+ CPU core block parallelism** (`5.83×` speedup on Apple M5) and **selective zero-copy GPU dispatch** (`Metal 4` hitting `47.1 GB/s` dedup and `5.46×` 4K motion search).
- Writing complex untrusted archive parsers in pure Assembly multiplies cost and memory-safety risk by `5×–10×`.

## Hexagonal Crate Boundaries
- **`crates/tarl-core`** (domain core): pure TARL v1 framing (64B header, 16B block headers, central index, 32B footer `LRAT`), `CRC32C`, `XXH64`, Shannon entropy probe, magic-byte content router, `ONTOLOGY_COLUMNAR` NDJSON codec, `ustar`/PAX detection, safe path validation, and thin `libzstd` FFI compression adapter.
- **`crates/tarl-hw`** (hardware adapter): multi-core block worker pool (`std::thread::scope`), optional macOS **Metal 4** zero-copy compute bridge (`MTLResourceStorageModeShared`), and runtime auto-probe selecting CPU vs GPU per workload.
- **`crates/tarl-cli`** (CLI adapter): `create`, `list`, `extract`, `verify`, `probe`, `--version`, and `--help`.

## Heterogeneous Dispatch Policy
See `vault/00-Architecture/tarl-hw-dispatch-research.md` for measured Apple M5 break-even numbers:
- Small inputs (`< 1 MiB`): 1-core CPU.
- Memory-bound byte-plane transpose: 1-core streaming CPU.
- Independent block compression & 4 KiB entropy probes: multi-core CPU worker pool.
- Massive dedup fingerprinting (`>= 16 MiB` unified memory) and 4K motion estimation: Metal 4 zero-copy GPU (or batched double-buffered Vulkan/CUDA on discrete GPUs).

## Security Invariants
- Reject absolute paths (`/foo`), drive prefixes (`C:\`), NUL bytes, and parent traversal (`..`) during extraction.
- Verify header `CRC32C`, footer magic `LRAT`, index `CRC32C`, and per-block `XXH64` before trusting extracted bytes.
- Never silently overwrite corrupted output.

## Portability
- Tier-1 targets compile via Cargo across `darwin`, `linux`, and `windows` on `arm64` and `x86_64`.
- GPU bridges stay behind conditional OS flags (`#[cfg(target_os = "macos")]` for Metal; Vulkan/CUDA planned for Linux/Windows).
