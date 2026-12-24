<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Content-Aware Lossless Compression Engine" width="760" />
</p>

# Tipiti

> **Name origin:** *tipiti* (*tepytí* in **Old Tupi**, a classical Indigenous language of Brazil from the Tupi-Guarani family, ancestor of Amazonian *Nheengatu*) is the woven cylindrical press used across Amazonas and Pará to squeeze out excess liquid while preserving the core substance intact — celebrated in traditional craft and the folkloric *Dança do Tipiti*.

**Tipiti** is a hardware-aware, random-access, lossless compression container written in pure Rust (`std` + system `libzstd` + optional OS GPU acceleration via Metal on macOS).
It automatically inspects content headers, routes each domain to a specialized reversible codec, bypasses incompressible planes directly to `STORE`, and enforces **Zero-Regret MDL** so output never exceeds input.

## Core Capabilities

- **AI Tensor Auto-Codec (`GGUF v2/v3`, `Safetensors`, `.npy`)**: Zero model-name hardcoding; detects extensionless blobs, separates exponents/mantissas/signs/scales (`BF16`, `F16`, `F32`, `Q8_0`, `MXFP4`, `Q4_0`, `Q4_1`, `Q4_K`, `Q5_K`, `Q6_K`), and bypasses high-entropy planes (`> 7.85 bpb`) to `STORE`.
- **Pro 16-bit RAW Media (`RGB48`, `Bayer RGGB`, `Gray16`)**: Signed `i32` reversible `YCoCg-R` / `Haar-G` lifting, hybrid 4-tap smooth / edge-MED prediction, and per-plane MDL between `k`-split Escape-255 + `zstd` and `Tile64` adaptive Golomb-Rice.
- **Plain-Text Cloud Logs (`LOG_TEMPLATE_COL`)**: Pure Rust template extraction with per-column zero-pad width promotion (`\x01P`), `i128` delta-of-delta ZigZag varints, and 4-plane IPv4 octets.
- **Structured NDJSON (`ONTOLOGY_COLUMNAR`)**: Schema-factored columnar encoding with line-aligned streaming blocks.
- **Giant-File Safety & Hardware Dispatch**: RAM-tiered paged streaming, 128-bit cross-file deduplication with `--disk-swap`, `--disk-headroom` (`ENOSPC`) guard, `--max-output` anti-zip-bomb guard, multi-core CPU parallelism, and Metal 4 zero-copy chunk pre-filtering on Apple Silicon.
- **Backwards Compatibility**: Indexed `tipiti v1` container (`TPTI\x00\x01` / `ITPT`), seamless read/list/verify/extract for legacy `.tarl` v1 (`TARL\x00\x01` / `LRAT`), and POSIX `ustar` listing.

## Measured Lossless Benchmarks (Apple M5, 10 cores)

All measurements passed **100% byte-exact SHA-256 round-trip parity**. Percentages show **Space Saved** (higher is better).

| Domain / File | Original | `zstd -T0 -3` | **`tipiti v0.5.0`** | Advantage over `zstd -3` |
|---|---:|---:|---:|---|
| Cloud logs `cloud_logs.log` (40k lines, `auto/log`) | `4.64 MB` | `639.2 KB` (`86.21%` saved) | **`53.1 KB` (`98.85%` saved)** | **`12.04×` smaller** (`47.8×` single-block) |
| Cinema RGB48 `cinema_rgb16.raw` (`auto/r16`) | `4.72 MB` | `4.55 MB` (`3.52%` saved) | **`1.95 MB` (`58.74%` saved)** | **`2.34×` smaller**, beats **`FFV1 L3`** (`2.01 MB`) & **`PNG16`** (`3.05 MB`) |
| Sensor Bayer 14-bit `sensor_bayer14.raw` (`auto/r16`) | `6.29 MB` | `5.33 MB` (`15.25%` saved) | **`2.74 MB` (`56.46%` saved)** | **`1.95×` smaller** |
| Safetensors `BF16` (256 MiB, `auto/tns`) | `256.0 MiB` | `195.1 MiB` (`23.77%` saved) | **`175.8 MiB` (`31.34%` saved)** | **`-19.4 MiB` smaller** (+32% saved) |
| GGUF `glm-ocr` (`BF16`+`F16`+`F32`, `auto/tns`) | `2.07 GiB` | `1.60 GiB` (`22.51%` saved) | **`1.56 GiB` (`24.70%` saved)** | **`-46.4 MiB` smaller** |
| GGUF `gpt-oss-20b` (`MXFP4`, `auto/tns`) | `11.28 GiB` | `10.68 GiB` (`5.33%` saved) | **`10.20 GiB` (`9.57%` saved)** | **`-489.4 MiB` smaller** (+80% saved) |

## Build, Test, and Usage

```sh
cargo build --release     # builds target/release/tipiti
cargo test                # runs full unit and integration suite

./target/release/tipiti inspect model.gguf
./target/release/tipiti create archive.tipiti path/to/files [--disk-swap] [--raw-geom WxH:rgb16|bayer16|gray16]
./target/release/tipiti list archive.tipiti
./target/release/tipiti verify archive.tipiti
./target/release/tipiti extract archive.tipiti -C out/ [entry...]
./target/release/tipiti probe
```
