---
card: CD-018
epic: EP-004
status: accepted
tags:
    - parabok
    - llm
    - gguf
    - mxfp4
    - bayer
    - raw-media
    - domains
title: TARL Domain-by-Domain Codecs Research (5 Parabok Campaigns)
---
# TARL Domain-by-Domain Codecs Research (5 Parabok Campaigns)

Every measurement below achieved **100% lossless SHA-256 round-trip parity**.
All experiments ran outside Git under `.parabok/` and `lab/`.

## Unified Five-Domain Scoreboard

| Domain | Dataset | Blind Baseline | Best TARL Domain Approach | Measured Gain | Verdict |
|---|---|---|---|---|---|
| **1. Structured Logs** (`NDJSON`/`CSV`) | `telemetry.ndjson` (`257 KB`, 1,500 rows) | `zstd -3`: `38.5 KB` (`14.94%`) | `ONTOLOGY_COLUMNAR` + `zstd -3` | **`8.0 KB` (`3.13%`, `4.78×` smaller)** | **GO (implemented in `v0.3.0`)** |
| **2. Pro 16-bit RAW Media** (`Bayer RGGB` + `RGB48`) | `11.01 MB` (14-bit CFA + 16-bit cinema) | `zstd -3`: `9.88 MB` (`89.78%`) | Bayer split + green-pivot + 2D grad + ZigZag + MSB/LSB + `zstd -9` | **`5.42 MB` (`49.24%`, `1.82×` smaller; `-26%` vs 16-bit PNG; within `5.2 pp` of `FFV1`)** | **STRONG GO (high ROI)** |
| **3. Quantized LLM Weights** (`GGUF Q8_0`, `MXFP4`, `F32`) | `382.1 MB` real (`embeddinggemma` + `gpt-oss` MXFP4) | `zstd -3`: `378.3 MB` (`94.41%`) | Block-aware GGUF de-interleave (`34B`/`17B`/`4B`) + `zstd -3` | **`370.7 MB` (`92.51%`, `-7.63 MB` extra; `MXFP4` savings doubled `3.1% → 7.4%`)** | **GO (easy, fast Rust SIMD)** |
| **4. Natural Prose** (`PT-BR` Markdown) | `pt_test.txt` (`36.7 KB` held-out) | `zstd -3`: `14.9 KB` (`40.65%`) | `PT_TRIGRAM_126` + `lz4 -1`: `19.9 KB` (`54.31%`) | **`-7.9%` vs `lz4`**, **hurts `zstd` (`+5.3%`)** | **SKIP for `zstd`; optional for fast LZ** |
| **5. Pre-Compressed Media** (`MP4`/`JPEG`/`PNG`) | `sample_clip.mp4` (`40.8 KB` H.264) | `zstd -3`: `40.82 KB` (`+18 B` bloat) | 4 KiB entropy probe `STORE` bypass | **`40.81 KB`, zero wasted CPU** | **GO (implemented in `v0.3.0`)** |

## Campaign Detail — `llm-tensor-ontology` (382.1 MiB Real Local LLMs)

| Key | Approach | Total (B) | Ratio | `Q8_0` (318 MiB) | `MXFP4` (64 MiB) | Enc / Dec (ms) | Status |
|---|---|---:|---:|---:|---:|---:|---|
| H0 | Blind `zstd -T0 -3` | 378,303,786 | 94.411% | `313.27 MB` (`93.91%`) | `65.03 MB` (`96.91%`) | 1497 / 1398 | `on_frontier` |
| H1 | Blind `zstd -T0 -9` | 377,560,035 | 94.225% | `312.65 MB` (`93.72%`) | `64.91 MB` (`96.72%`) | 1470 / 1412 | `on_frontier` |
| H2 | Generic ZipNN 2-byte shuffle + `zstd -3` | 377,487,829 | 94.207% | `312.49 MB` (`93.68%`) | `65.00 MB` (`96.85%`) | 1802 / 1551 | `on_frontier` |
| **H3** | **GGUF Tensor Ontology de-interleave + `zstd -3`** | **370,672,472** | **92.506%** | **`308.51 MB` (`92.48%`)** | **`62.16 MB` (`92.63%`)** | 1698 / 1637 | **`on_frontier`** |
| H4 | Sign-magnitude bit-plane + `zstd -3` | 371,307,690 | 92.665% | `309.21 MB` (`92.69%`) | **`62.09 MB` (`92.53%`)** | 2924 / 2478 | `superseded` |
| H5 | Sign-magnitude bit-plane + `zstd -9` | 370,757,065 | 92.527% | `308.60 MB` (`92.51%`) | `62.16 MB` (`92.62%`) | 3251 / 2352 | `rejected` |

**Insight:** Generic 2-byte shuffle (ZipNN-style for FP16/BF16) barely helps modern quantized blocks because `Q8_0` uses `34 B` strides and `MXFP4` uses `17 B` strides. Exact GGUF block de-interleaving **doubles** real `MXFP4` savings (`3.09% → 7.38%`), projecting `~500+ MB` extra savings on an `11.3 GiB` model — and sign-magnitude shines even slightly further on `MXFP4` alone.

## Campaign Detail — `media-raw-16bit` (14-bit Bayer RGGB + 16-bit RGB48)

| Key | Approach | Total (B) | Ratio | Bayer 14-bit (`6.29 MB`) | RGB48 16-bit (`4.72 MB`) | Enc / Dec (ms) | Status |
|---|---|---:|---:|---:|---:|---:|---|
| H0 | Blind `zstd -T0 -3` | 9,884,996 | 89.782% | `5.33 MB` (`84.75%`) | `4.55 MB` (`96.49%`) | 65 / 46 | `on_frontier` |
| *(ref)* | Blind `zstd -T0 -9` (uncached) | 9,703,664 | 88.135% | `5.16 MB` (`81.94%`) | `4.55 MB` (`96.40%`) | — | baseline |
| H2 | Simple 16-bit MSB/LSB split + `zstd -3` | 6,169,630 | 56.036% | `3.43 MB` (`54.59%`) | `2.74 MB` (`57.96%`) | 68 / **17** | `on_frontier` |
| **H3** | **Pro RAW Ontology + `zstd -3`** | **5,450,026** | **49.500%** | **`3.19 MB` (`50.65%`)** | **`2.26 MB` (`47.97%`)** | 133 / 147 | **`on_frontier`** |
| **H4** | **Pro RAW Ontology + `zstd -9`** | **5,420,770** | **49.235%** | **`3.16 MB` (`50.28%`)** | **`2.26 MB` (`47.85%`)** | 152 / 145 | **`on_frontier`** |
| *(ref)* | **16-bit `PNG` (`ffmpeg`)** | — | — | N/A | `3.05 MB` (`64.63%`) | — | industry ref |
| *(ref)* | **`FFV1 level 3` (`ffmpeg`)** | — | — | N/A | `2.01 MB` (`42.64%`) | — | industry ref |

*(Note: stale cached Parabok entry `780bbbb4dad9` was rejected and replaced by the uncached `zstd -9` measurement above.)*

**Insight:** A ~25-line lossless prototype beat blind `zstd -3` by **1.82×**, crushed **16-bit PNG by -26%**, and came within **5.2 percentage points of `FFV1 level 3`** — without context modeling, range coding, or MED yet! Even simple MSB/LSB byte-plane splitting (`H2`) cut raw size to **56%** at **17 ms decode** (`617 MB/s` in Python!).

## Recommended TARL Domain Expansion Order
1. **Keep & optimize Structured Logs (`ONTOLOGY_COLUMNAR`):** already delivers `4.8×–7.5×` over `zstd`/`lz4`.
2. **Add Pro RAW 16-bit Codec (`IMG_BAYER16_2D` / `IMG_RGB16_2D`):** massive real-world win (`1.8×–2.0×` over `zstd`, beats `PNG 16-bit`), trivial to vectorize with Rust + NEON/AVX2.
3. **Add GGUF Block-Aware Tensor Codec (`LLM_GGUF_DEINT`):** clean, fast, exact de-interleave (`34B` `Q8_0`, `17B` `MXFP4`, `4B` `F32`, plus `2B` `FP16`/`BF16`), doubles `MXFP4` savings over blind `zstd`.
4. **Add `tarl mount` (`EP-006` / `CD-016`):** turns all three winning domains into a single instant-mount read-only virtual disk.
