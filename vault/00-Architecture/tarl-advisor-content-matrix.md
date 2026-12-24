---
card: CD-019
epic: EP-004
status: accepted
tags:
    - advisor
    - parabok
    - ffv1
    - mxfp4
    - clp
    - logs
    - raw-media
title: TARL Advisor Content-Context Matrix (7 Parabok Campaigns)
---
# TARL Advisor Content-Context Matrix (7 Parabok Campaigns)

Three specialist advisors (Media/Signal, AI/Scientific Tensors, Cloud/Logs/Binaries) audited content contexts to identify where **domain-specific lossless transforms** decisively beat generic `zstd`.
Every measured result below passed **100% lossless SHA-256 round-trip parity**.

## Complete Measured Scoreboard (Build vs Skip)

| Content Context | Dataset | Blind `zstd -3` | Best Specific Transform | Gain vs `zstd -3` | Decision |
|---|---|---:|---:|---|---|
| **Plain-Text Cloud Logs** (Nginx, syslog, K8s/app) | `4.64 MB` (`40,000` lines) | `639.2 KB` (`13.79%`) | **`LOG_TEMPLATE_COL` + `zstd -9` (`H4`)** | **`65.7 KB` (`1.42%`, `9.73×` smaller; `7.45×` vs `zstd -9`)** | **BUILD (Priority 1)** |
| **Structured Logs** (`NDJSON`) | `257.5 KB` (`1,500` rows) | `38.5 KB` (`14.94%`) | **`ONTOLOGY_COLUMNAR` + `zstd -3`** | **`8.0 KB` (`3.13%`, `4.78×` smaller)** | **DONE (`v0.3.0`)** |
| **16-bit Cinema RGB48 RAW** | `4.72 MB` (`1024×768`) | `4.55 MB` (`96.49%`) | **`YCoCg-R` + Hybrid 4-tap/MED + `k`-Split Esc-255 (`H5`/`H6`)** | **`1.95 MB` (`41.26%`, `2.34×` smaller; beats `FFV1 L3` `42.64%` and `PNG16` `64.63%`)** | **BUILD (Priority 2)** |
| **14-bit Bayer RGGB Camera RAW** | `6.29 MB` (`2048×1536`) | `5.33 MB` (`84.75%`) | **`Haar-G + YCoCg-R` + Hybrid 4-tap/MED + MDL `Tile64` Rice (`H6`)** | **`2.74 MB` (`43.54%`, `1.95×` smaller; `-6.74 pp` vs `H4`)** | **BUILD (Priority 2)** |
| **Quantized LLM `MXFP4` (`GGUF`)** | `67.1 MB` real (`gpt-oss-20b`) | `65.0 MB` (`96.91%`) | **`ΔE8M0` + `max(mag) ∈ {6,7}` split + `STORE` signs (`H6`)** | **`61.5 MB` (`91.65%`, `2.70×` more savings; `0.65 pp` from Shannon floor)** | **BUILD (Priority 3)** |
| **Quantized LLM `Q8_0` (`GGUF`)** | `333.6 MB` real (`embeddinggemma`) | `313.3 MB` (`93.91%`) | **`34 B` block de-interleave (`H3`)** | **`308.5 MB` (`92.48%`, `-4.76 MB` extra vs ZipNN 2-byte)** | **BUILD (Priority 3)** |
| **Pre-Compressed Media** (`MP4`/`JPEG`/`PNG`) | `40.8 KB` H.264 | `40.82 KB` (`+18 B`) | **4 KiB entropy probe `STORE` bypass** | Zero bloat, zero wasted CPU | **DONE (`v0.3.0`)** |
| **Prose / Source Code** (`PT-BR` Markdown) | `36.7 KB` held-out | `14.9 KB` (`40.65%`) | `PT_TRIGRAM_126` (`+5.3%` worse on `zstd`) | Hurts `zstd`; only `-7.9%` vs `lz4` | **SKIP (use solid `zstd`)** |

## High-Potential Untested Patterns Recommended by Advisors (Next Wave)
- **Cloud / Enterprise:**
  - **CSV / TSV** (extend `columnar.rs`): expected `2.5×–6.0×` vs `zstd -3` (**Low** complexity).
  - **SQL dumps** (`COPY` / bulk `INSERT`): expected `2.0×–5.0×` vs `zstd -3` (**Low–Med** complexity).
  - **Executables (`ELF`/`Mach-O`/`PE`)**: `BCJ_EXEC` (`transform_id = 6`, `ARM64`/`x86_64` call filters) expected `-10%` to `-22%` (**Low** complexity).
- **AI & Scientific Tensors:**
  - **Unquantized `BF16` / `FP16` (`Safetensors` / `GGUF`)**: `rotl16(w, 1)` isolating exponent byte + `STORE` mantissa; expected **`-18 to -25 pp` (BF16)** and **`-10 to -16 pp` (FP16)** at `2–3×` faster speed!
  - **`GGUF Q4_K` / `Q6_K`**: non-power-of-2 superblock de-interleave (`144 B` / `210 B`); expected `-3 to -6 pp`.
  - **Smooth Scientific Floats (`.npy`/`HDF5`/`Zarr`)**: IEEE-754 monotonic int map + delta + byte transpose; expected `1.6×–3.5×`.
- **Media / Audio:**
  - **24-bit Uncompressed PCM/WAV**: Mid-Side + fixed integer LPC + Rice; expected `1.7×–2.6×` (matching FLAC).
  - **10/12-bit Packed Cinema RAW**: bit-unpack + `YCoCg-R` + hybrid predictor; expected `1.9×–3.2×`.

## Explicit Low-ROI / Do-Not-Build Contexts
- **Source code & natural prose** — sort by extension + solid `zstd` + FastCDC dedup (never AST/fixed-trigram preprocessors before `zstd`).
- **Pre-compressed containers** (`ZIP`, `DOCX`, `JAR`, `Parquet`, `PDF`, `MP4`, `JPEG`, `PNG`) — keep 4 KiB entropy `STORE` bypass + FastCDC dedup.
- **Proprietary design files** (`PSD`/`PSB`, `FIG`, `SKETCH`) — use **FastCDC chunk dedup** across versions rather than brittle format rewriters.
- **SQLite B-tree rewriting** — brittle bit-exactness; use **4 KiB page-aligned dedup** + `zstd`.
- **Global video temporal delta without per-tile fallback** — hurts on high-motion scenes (`+17.4%` worse on `testsrc2` vs `zstd`); always gate per `16×16` block via SAD/MDL.

## Key Engineering Traps Caught by Advisors
1. **Do NOT use modulo-`u16` arithmetic** for 16-bit RAW lifting/prediction — use signed `i32` (`YCoCg-R` + Hybrid 4-tap/MED).
2. **Do NOT over-shift `k`** before `zstd` Canonical Huffman (causes `+5.4 pp` bloat from the 1-bit/symbol Huffman floor).
3. **Do NOT apply ZigZag sign-bit splitting to `Q8_0`** (`H4` lost `+0.21 pp` to `H3` because it broke `-128..127` symmetry).
4. **Do NOT run `zstd -9` on whitened residuals or spend CPU on incompressible sign/mantissa bit-planes** — dispatch them directly to `STORE`.
5. **Regex traps in `LOG_TEMPLATE_COL`:** Never match `"-0"` inside tokens like `ip-10-0-2-91`; enforce strict unsigned canonical integer checks.
