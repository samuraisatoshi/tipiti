---
card: CD-024
epic: EP-004
status: accepted
tags:
    - v0.5.0
    - logs
    - raw16
    - ffv1
    - benchmark
    - swarm
title: TARL v0.5.0 Multi-Domain Codecs Audit & Benchmark
---
# TARL v0.5.0 Multi-Domain Codecs Audit & Benchmark

`tarl v0.5.0` completes the three high-ROI lossless domain codecs delivered by the `tarl-codecs-squad` (`SP-09` parallel specialists + `SP-10` integration and QA audit):
1. **Cloud Logs (`LOG_TEMPLATE_COL`, `CD-021`)**: pure Rust template extraction with per-column zero-pad width promotion (`\x01P`), `i128` delta-of-delta ZigZag varints, and 4-plane IPv4 octets.
2. **Pro RAW 16-bit Media (`RAW16_MEDIA`, `CD-022`)**: signed `i32` reversible `YCoCg-R` / `Haar-G` lifting, hybrid 4-tap smooth / edge-MED prediction (`THRESH = 256`), and per-plane Zero-Regret MDL between `k`-split Escape-255 + `zstd` and `Tile64` adaptive Golomb-Rice.
3. **Universal Tensors (`TENSOR_AUTO`, `CD-020`)**: self-describing `GGUF v2/v3`, `Safetensors`, and `.npy` multi-plane codec shipped in `v0.4.0`.

## End-to-End CLI Benchmark (Apple M5, 10 cores — Tamanho Final & Economia Real)

Every measurement ran via `./target/release/tarl create --no-dedup` → `list` → `verify` → `extract` with exact **SHA-256 parity** and immediate cleanup of temporary archives.

| Arquivo / Domínio | Original | `zstd -T0 -3` (Economia) | `tarl v0.5.0` (Economia) | Vantagem do `tarl` | Create / Verify | SHA-256 |
|---|---:|---:|---:|---|---:|---|
| `cloud_logs.log` (40k linhas, `auto/log`) | `4.64 MB` | `639.2 KB` (`86.21%`) | **`53.1 KB` (`98.85%`)** | **`12.04×` menor que `zstd -3`** (`9.22×` vs `zstd -9` `489.8 KB`) | `0.392s` / `0.011s` | OK |
| `cinema_rgb16.raw` (RGB48 16-bit, `auto/r16`) | `4.72 MB` | `4.55 MB` (`3.52%`) | **`1.95 MB` (`58.74%`)** | **`2.34×` menor que `zstd -3`**, **`-65 KB` melhor que `FFV1 L3`** (`2.01 MB` / `57.36%`), **`-1.10 MB` melhor que `PNG 16-bit`** (`3.05 MB` / `35.37%`) | `0.040s` / `0.015s` | OK |
| `cinema_rgb16.ppm` (auto-`P6` 16-bit, zero flags) | `4.72 MB` | `4.55 MB` (`3.51%`) | **`1.95 MB` (`58.74%`)** | Auto-detectado sem flags; mesma taxa do `.raw` | `0.040s` / `0.014s` | OK |
| `sensor_bayer14.raw` (RGGB 14-bit, `auto/r16`) | `6.29 MB` | `5.33 MB` (`15.25%`) | **`2.74 MB` (`56.46%`)** | **`1.95×` menor que `zstd -3`** (`1.88×` vs `zstd -9` `5.16 MB`) | `0.049s` / `0.027s` | OK |

*Nota técnica:* No teste unitário de bloco único (`4.64 MB` em 1 bloco), o `log_template.rs` com promoção de coluna `\x01P` atingiu **`13,376 B` (`99.71%` de economia, `47.8×` menor que `zstd -3`)**; no CLI padrão, o arquivo foi dividido em 5 blocos independentes de `1 MiB` para acesso aleatório e paralelismo (`53,101 B`, `12.04×` menor que `zstd -3`).
