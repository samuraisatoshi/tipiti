---
card: CD-015
epic: EP-004
status: accepted
tags:
    - llm
    - benchmark
    - ollama
    - magnitude
    - virtual-disk
    - vdisk
title: TARL v0.3.0 Real Multi-GB LLM Benchmark and Virtual Disk Architecture
---
# TARL v0.3.0 Real Multi-GB LLM Benchmark and Virtual Disk Architecture

Read-only benchmarks run on **Apple M5** (10 CPU cores: 4P+6E, 32 GiB Unified Memory, NVMe SSD) using `target/release/tarl` (`--page-size 64M --disk-swap`).
All temporary archives were deleted immediately after measurement (`0 bytes` leftover). No model files were modified.

## Measured Results Summary

| Dataset | Files | Raw Size | `tarl v0.3.0` Output | Ratio | Create Time / Speed | Create Peak RSS | `list` | `verify` (10c) | Verify RSS |
|---|---:|---:|---:|---:|---|---:|---:|---|---:|
| `embeddinggemma-300M-Q8_0.gguf` | 1 | 318.1 MiB (`333.6 MB`) | 298.9 MiB (`313.4 MB`) | 93.95% | `0.30 s` (`1.03 GB/s`) | 202.2 MiB | `6.0 ms` | `0.07 s` | 88.4 MiB |
| Magnitude cache blobs | 582 | 105.2 MiB (`110.4 MB`) | 27.3 MiB (`28.6 MB`) | **25.92%** | **`0.22 s`** | 111.5 MiB | `6.7 ms` | `0.05 s` | 39.6 MiB |
| `gpt-oss-20b-MXFP4.gguf` | 1 | **11.28 GiB (`12.11 GB`)** | **10.68 GiB (`11.46 GB`)** | **94.68%** | `11.76 s` (`0.96 GB/s`) | **215.6 MiB** | **`15.2 ms`** | `3.33 s` (`3.39 GB/s`) | **118.0 MiB** |
| Ollama blobs (4 LLMs) | 2,136 | **23.33 GiB (`25.05 GB`)** | **20.97 GiB (`22.52 GB`)** | **89.89%** | `23.19 s` (`1.01 GB/s`) | 1,167.6 MiB | **`11.9 ms`** | `6.10 s` (`3.83 GB/s`) | **111.4 MiB** |

*(Ollama models included: `gemma4:12b-mlx`, `gpt-oss:20b`, `glm-ocr:latest`, `embeddinggemma-2:latest`.)*

### Baseline Comparison
| Dataset | `tarl v0.3.0` | `zstd -T0 -3` (10c) | `zstd -3` (1c) | `lz4 -1` |
|---|---|---|---|---|
| `embeddinggemma-300M-Q8_0.gguf` | `313.4 MB` (`93.95%`, `0.30 s`) | `313.3 MB` (`93.91%`, `0.12 s` pipe) | `313.3 MB` (`93.91%`, `0.20 s` pipe) | `328.9 MB` (`98.58%`, `0.14 s` pipe) |
| Magnitude cache blobs (582 files) | `28.6 MB` (`25.92%`, **`0.22 s`**) | `26.3 MB` (`23.86%`, `0.26 s` pipe) | — | — |
| `gpt-oss-20b-MXFP4.gguf` (11.3 GiB) | `11.46 GB` (`94.68%`, `11.76 s` incl. disk write) | `11.46 GB` (`94.67%`, `5.00 s` pipe to null) | — | — |

*(Pipe baselines write zero bytes to disk and skip `XXH64` + `DedupStore` + central index.)*

### Random-Access Extraction & Integrity Proof
- **`embeddinggemma-300M-Q8_0.gguf` full extract:** `0.29 s`, **Peak RSS `8.09 MiB`**, SHA-256 identical.
- **Ollama 23.3 GiB archive — single-entry extract (`50.6 MiB` blob `sha256-a2783e...`):** **`59.7 ms`** (`0.85 GB/s`), **Peak RSS `9.05 MiB`**, SHA-256 identical — without scanning the other `22.5 GB`!
- **Magnitude cache dedup:** `14` exact block hits (`1.3 KiB` saved) automatically detected across `582` header blobs.

## Key Technical Discoveries
1. **Quantized LLMs are STILL compressible (`5–10%` saved!):**
   - `embeddinggemma-300M-Q8_0.gguf`: header `4.00 bpb`, mid-file tensor weights `7.55–7.57 bpb` (`-20 MB`).
   - `gpt-oss-20b-MXFP4.gguf`: header `3.34 bpb`, mid-file tensor weights `7.49–7.65 bpb` (**`-645 MB`**).
   - Full Ollama 23.3 GiB directory: **`-2.53 GB` saved** (`89.89%`).
   - Therefore **do not skip entire files by header entropy**; keep per-block entropy probing (`CD-017`) and explore FP16/BF16 exponent byte-plane shuffle for even higher LLM compression!
2. **Bounded-RAM streaming works at real scale:** An `11.3 GiB` archive packed in `215.6 MiB` Peak RSS (`53×` smaller than file size) and verified at `3.39–3.83 GB/s` in `111–118 MiB` Peak RSS.
3. **Create throughput gap identified:** `tarl create` runs at `~1.0 GB/s` vs `zstd -T0` pipe at `2.26 GB/s`. Main optimization targets: buffered/async disk writes and avoiding redundant double-hashing (`Xxh64Hasher` + `DedupKey`).

## Read-Only Virtual Disk Architecture (`EP-006` / `CD-016`, Release `v1.5.0`)
The `11.9 ms` `list` and `59.7 ms` single-blob extract on a **22.5 GB** archive directly validate **`tarl mount`** (read-only streaming virtual disk):
1. **O(1) Mount:** Read only the 32-byte footer `LRAT` and central index into memory (~1 MB per 30k blocks).
2. **On-Demand Block Decode:** For any POSIX `pread(entry, offset, len)`:
   - Compute `block_idx = offset / 1 MiB` (supports deduplicated shared offsets transparently).
   - Look up decoded block in a bounded **LRU cache** (`--cache-size`, default `128 MiB`).
   - On cache miss, seek directly to `BlockRecord.offset`, verify `block_xxh64`, decode 1 block, cache, and return the requested slice.
3. **Portability Backends:**
   - **macOS:** Loopback read-only NFSv3 server (`127.0.0.1`) or **FUSE-T** (zero kernel extension / SIP-safe!).
   - **Linux:** Native `fuse3` (`libfuse` / `fuser`).
   - **Windows:** WinFsp read-only filesystem driver.
4. **Realistic Fit:**
   - **Great for:** Cold/warm LLM model libraries (mount 100 GB of archived models, load one model on demand), scientific datasets (FASTA/FASTQ/NDJSON/CSV), backup browsing without doubling disk space.
   - **Honest limit for LLM inference:** Quantized `Q4`/`MXFP4` models only shrink ~5–10% on disk with generic `zstd`, whereas random mmap loading stays faster straight from uncompressed NVMe. Biggest win for LLMs comes when combined with **`CD-017` FP16/BF16 shuffle** or cold-archive multi-model libraries (especially MLX/BF16/safetensors!).
