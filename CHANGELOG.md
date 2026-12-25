# Changelog

All notable changes to **Tipiti** are documented here.

## [1.1.0] — 2026-12-24

### Added
- **Lossless WAV/PCM Audio (`PCM_AUDIO` / `auto/pcm`):** Fixed `RIFF` bypass bug (only `RIFF....WEBP` is skipped as pre-compressed, never `RIFF....WAVE`). Added standard PCM (`1`) and `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) 16/24-bit 1–8 channel streaming codec (`Mid/Side` stereo lifting + fixed LPC `k=1..3` + ZigZag byte-plane MDL).
  - `sample_24bit.wav` (`1.44 MB`): `-0.02%` (`v1.0.0`) → **`99.79%` saved** (`2,973 B`, `2.15×` smaller than `zstd -3`).
  - Real `BigBuckBunny-surround.wav` (`515.3 MB`, 6-ch 24-bit): **`52.20%` saved** vs `zstd -3` (`24.95%`) and mastered `FLAC` (`55.12%`).
  - `1.05 GB` 5.1 24-bit stress test: **`48.64%` saved** (`17.4 MiB` RSS), beating `FLAC` (`36.82%`) and `zstd -3` (`35.16%`).
- **Fixed-Stride Binary Struct Codec (`STRUCT_AUTO` / `auto/str`):** Deterministic 32 KiB entropy probe detects header offset, repeating stride (`4..=96 B`), and greedy modular deltas (`u64`/`u32`/`u16`) vs `byte_planes` vs `store` (`iot_telemetry.bin`: **`67.91%` saved** vs `zstd -3` `36.11%`).
- **Generalized Structured Text Templates (`TEXT_TEMPLATE_V2` / `auto/tpl`):** 16 global typed streams extracting UUIDv4, even lowercase hex (`>=12` chars), repeated single-quoted enums, IPv4, and DoD ZigZag integers (`backend_uuid.log`: **`75.46%`** vs `zstd -3` `66.09%`; `orders_dump.sql`: **`76.17%`** vs `zstd -3` `72.40%`).
- **Public 16-bit Photography Benchmarks (`imagecompression.info/rgb16bit`):** Beat `FFV1 L3`, `PNG 16-bit`, and `zstd -3` on all 6 tested real camera photos and achieved **`29.75%`** vs `11.94%` `zstd -3` across the full `941.2 MB` directory (`200.8 MiB` RSS).

### Changed
- **License:** Replaced `BSD 3-Clause` with `LicenseRef-Tipiti-NC-MITNC-1.0` (free for personal, independent professional, and research use; non-commercial copyleft; written commercial license required for commercial products; includes canonical `MITNC-1.0` *NO CLAUDE* clause).
- **Portable corpus test paths:** Replaced hardcoded absolute paths in unit tests with `env!("CARGO_MANIFEST_DIR")`.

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
