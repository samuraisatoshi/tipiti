# TARL Architecture (Rust + Multi-Core CPU + Heterogeneous GPU)

## Strategic Pivot from `archive/asm-v0.1`
The pure Assembly spike (`archive/asm-v0.1`) proved minimal host binaries work, but Parabok measurements showed:
- The biggest compression wins come from **indexed framing**, **entropy `STORE` bypass**, and **`ONTOLOGY_COLUMNAR`** (`4.78×–7.46×` smaller than `zstd`/`lz4`).
- The biggest throughput wins come from **10+ CPU core block parallelism** (`5.83×` speedup on Apple M5) and **selective zero-copy GPU dispatch** (`Metal 4` hitting `47.1 GB/s` dedup and `5.46×` 4K motion search).
- Writing complex untrusted archive parsers in pure Assembly multiplies cost and memory-safety risk by `5×–10×`.

## Hexagonal Crate Boundaries
- **`crates/tarl-core`** (domain core): pure TARL v1 framing (64B header, 20B block headers, central index, 32B footer `LRAT`), one-shot and streaming `Xxh64Hasher`, `CRC32C`, Shannon entropy probe, magic-byte content router, `ONTOLOGY_COLUMNAR` NDJSON codec, 128-bit `DedupStore` (in-memory and 64B-slot `--disk-swap`), `ResourceConfig` RAM-tiering and size parser, `ustar`/PAX detection, safe path validation, and thin `libzstd` FFI adapter.
- **`crates/tarl-hw`** (hardware adapter): multi-core block worker pool (`std::thread::scope`), Unix RAM and `statvfs` free-disk probes (`native/sys_os.c`), optional macOS **Metal 4** zero-copy compute bridge (`MTLResourceStorageModeShared`), and runtime auto-probe selecting CPU vs GPU per workload.
- **`crates/tarl-cli`** (CLI adapter): bounded-RAM streaming `create`, index-only `list`, safe budget-checked `extract`, deduplicated paged `verify`, `probe`, `--version`, and `--help`.

## Resource Governance (`v0.3.0`, inspired by `v4zip`)
- **Auto-tiered paging:** `16 MiB` (`<= 4 GiB` RAM), `64 MiB` (`4..12 GiB` RAM), `256 MiB` (`> 12 GiB` RAM), overridable via `--page-size` and `--memory-limit`.
- **Cross-file & intra-file block dedup:** 128-bit raw keys `(xxh64(seed=0), xxh64(seed=SEED2), raw_len)` reuse existing payload offsets with zero format break; `--disk-swap` persists 64-byte hash slots on disk with a small hot cache and removes temp files on `Drop`.
- **Disk headroom & anti-zip-bomb guards:** `--disk-headroom` (default `64 MiB`) checks `statvfs` before writes and cleans up partial archives on error; `--max-output` (default `1 GiB`) stops streaming extraction block-by-block and removes partial output files.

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
