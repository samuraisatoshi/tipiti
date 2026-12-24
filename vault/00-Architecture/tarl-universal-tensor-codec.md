---
card: CD-020
epic: EP-004
status: accepted
tags:
    - tensor
    - gguf
    - safetensors
    - npy
    - benchmark
    - v0.4.0
title: TARL v0.4.0 Universal Tensor Auto-Codec Benchmark
---
# TARL v0.4.0 Universal Tensor Auto-Codec Benchmark

`tarl v0.4.0` introduces a model-agnostic **Tensor Container Inspector & Auto-Dispatcher** (`crates/tarl-core/src/tensor_parse.rs`, `tensor_safetensors.rs`, `tensor_codec.rs`, and `crates/tarl-cli/src/tensor_stream.rs`).
It identifies tensor containers purely from binary headers — zero filename or architecture hardcoding — splits each tensor region by `dtype`, bypasses high-entropy planes (`> 7.85 bpb`) directly to `STORE`, and enforces Zero-Regret MDL per plane and per block.

## Supported Containers & Formats
- **GGUF v2/v3** (`b"GGUF"`): dynamic KV + `general.alignment` parser supporting `F32`, `F16`, `BF16`, `F64`, `I8..I64`, `Q4_0`, `Q4_1`, `Q8_0`, `Q4_K`, `Q5_K`, `Q6_K`, `MXFP4`, and verbatim fallback for unknown future dtypes.
- **Safetensors** (including extensionless Ollama `sha256-*` blobs): zero-dependency JSON header parser extracting tensor `dtype` and `data_offsets`.
- **NumPy `.npy`** (`b"\x93NUMPY"` v1/v2/v3): parses `descr` and routes element dtype automatically.

## Real Multi-Model Benchmark (Apple M5, 10 cores, read-only on user models)

All tests ran via `./target/release/tarl create --no-dedup`, `list`, `verify`, and `extract` with exact SHA-256 verification. All temporary archives were deleted immediately after measurement.

| Model / Blob | Format & Dominant Dtypes | Raw Size | Blind `zstd -T0 -3` | `tarl v0.4.0` | Savings vs `zstd -3` | Create / Verify | Integrity |
|---|---|---:|---:|---:|---:|---:|---|
| Ollama `sha256-a2783e01...` | **Safetensors** `BF16` | `50.6 MiB` | `78.66%` (`0.04s`) | **`70.22%`** (`auto/tns`) | **`-4.28 MiB` (`-8.45 pp`)** | `0.05s` / `0.01s` | SHA-256 OK |
| Ollama `sha256-75cbbf43...` | **Safetensors** `BF16` | `256.0 MiB` | `76.23%` (`0.10s`) | **`68.66%`** (`auto/tns`) | **`-19.38 MiB` (`-7.57 pp`)** | `0.19s` / `0.06s` | SHA-256 OK |
| Ollama `sha256-fc910f95...` | **Safetensors** MLX `NVFP4` (`U32`+`U8`+`F32`) | `31.6 MiB` | `94.77%` (`0.02s`) | **`94.74%`** (`zstd/raw`) | **`-0.01 MiB` (`-0.03 pp`)** | `0.02s` / `0.01s` | SHA-256 OK |
| Ollama `glm-ocr` (`sha256-65493e1f...`) | **GGUF v3** (`BF16`+`F16`+`F32`, 527 tensors) | `2,116.5 MiB` | `77.49%` (`0.86s`) | **`75.30%`** (`auto/tns`) | **`-46.42 MiB` (`-2.19 pp`)** | `2.34s` / `0.54s` | SHA-256 OK |
| `embeddinggemma-300M-Q8_0.gguf` | **GGUF v3** (`Q8_0`+`F32`, 316 tensors) | `318.1 MiB` | `93.91%` (`0.09s`) | **`92.49%`** (`auto/tns`) | **`-4.52 MiB` (`-1.42 pp`)** | `0.60s` / `0.08s` | SHA-256 OK |
| `gpt-oss-20b-MXFP4.gguf` | **GGUF v3** (`MXFP4`+`Q8_0`+`F32`, 459 tensors) | `11,548.6 MiB` | `94.67%` (`6.76s`) | **`90.43%`** (`auto/tns`) | **`-489.43 MiB` (`-4.24 pp`)** | `10.63s` / `4.80s` | `11,868/11,868` blocks OK |

## Key Findings
1. **Zero model-specific hardcoding:** every single container was auto-classified from raw binary headers (`tarl inspect`), including extensionless Ollama `Safetensors` blobs.
2. **Real-world `BF16` and `MXFP4` wins:** `BF16` exponent isolation (`rotl16` + `STORE` mantissa) saved **`-7.57` to `-8.45 pp`** on real Safetensors embeddings; `MXFP4` (`ΔE8M0` + `max7` split + `STORE` signs) saved **`-489.43 MiB` beyond `zstd -3`** on `gpt-oss-20b` (`1.06 GiB/s` create, `2.35 GiB/s` verify).
3. **Zero-Regret on packed `NVFP4` (`U32`):** high-entropy packed 4-bit weights automatically bypassed `zstd` directly to `STORE`, finishing in `0.02s` while still compressing the `U8` scale tensor (`-0.03 pp` better than blind `zstd -3`).
4. **Total extra savings across these 6 real files alone:** **`-564.04 MiB` smaller than blind `zstd -T0 -3`** with 100% lossless integrity.
