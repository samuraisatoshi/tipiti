# Changelog

All notable changes to **Tipiti** are documented here.

## [1.0.0] — 2026-12-24

First public release of **Tipiti** (*tepytí*, Old Tupi woven Amazonian press).

### Added
- **Read-only virtual disk (`tipiti mount`, `CD-016`):** Pure-Rust virtual filesystem (`vfs.rs`) with bounded LRU block cache and loopback-only ONC-RPC / MOUNT v3 + NFSv3 server (`nfs3.rs`), zero external crates and zero kernel extensions. Verified live on macOS 27.2.1 with 100% SHA-256 parity and `NFS3ERR_ROFS` enforcement.
- **Evidence benchmarks (`docs/BENCHMARKS.md`, `CD-026`):** Real Kodak `kodim23` 16-bit `P6`, cinema RGB48, 14-bit Bayer RGGB, 1080p H.264 MP4, 24-bit WAV, 40k cloud logs, NDJSON, and real local LLMs (`embeddinggemma`, `glm-ocr`, `gpt-oss-20b`, Safetensors `BF16` & `NVFP4`).
- **Release & CI/CD (`CD-027`):** BSD-3-Clause license, bilingual `README.md` / `README.pt-BR.md`, `CONTRIBUTING.md`, release notes, and GitHub Actions workflows for Linux & macOS.

## [0.5.0] — 2026-12-24
- **Tipiti rebrand (`CD-025`):** Renamed crates (`tipiti-core`, `tipiti-hw`, `tipiti-cli`), binary (`tipiti`), native symbols (`tipiti_hw_*`), container magic (`TPTI\x00\x01` / `ITPT`) with legacy `.tarl` (`TARL\x00\x01` / `LRAT`) read compatibility, and Amazon/Pará folkloric SVGs (`docs/assets/tipiti-logo.svg`, `tipiti-banner.svg`).
- **Cloud Logs (`LOG_TEMPLATE_COL`, `CD-021`):** Pure Rust template extractor with per-column zero-pad promotion (`\x01P`), `i128` delta-of-delta ZigZag varints, and 4-plane IPv4 octets (`12.04×` smaller than `zstd -3` in CLI; `47.8×` single-block).
- **Pro 16-bit RAW Media (`RAW16_MEDIA`, `CD-022`):** Signed `i32` reversible `YCoCg-R` / `Haar-G` lifting, hybrid 4-tap smooth / edge-MED predictor, and per-plane MDL between `k`-split Escape-255 + `zstd` and `Tile64` adaptive Golomb-Rice (beats `FFV1 level 3` on RGB48).

## [0.4.0] — 2026-12-24
- **Universal Tensor Auto-Codec (`CD-020`):** Model-agnostic inspector (`tipiti inspect`) and multi-plane codec for `GGUF v2/v3`, `Safetensors` (including extensionless blobs), and NumPy `.npy` with per-plane entropy `STORE` bypass (`> 7.85 bpb`).

## [0.3.0] — 2026-12-24
- Bounded-RAM paged streaming, 128-bit cross-file deduplication with `--disk-swap`, `--disk-headroom` (`ENOSPC`) guard, and `--max-output` anti-zip-bomb guard.

## [0.2.0] — 2026-12-24
- Pivoted to a zero-external-crate Rust Cargo workspace linking system `libzstd` and Apple Silicon Metal 4 zero-copy dedup pre-filter.

## [0.1.0] — 2026-12-24
- Initial pure ARM64 Assembly prototype preserved on Git tag `archive/asm-v0.1`.
