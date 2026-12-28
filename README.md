<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Domain-Aware Archival Container over zstd + Read-Only NFSv3 Mount" width="760" />
</p>

# Tipiti

[English](README.md) · [Português](README.pt-BR.md)

> **Name origin:** *tipiti* (*tepytí* in **Old Tupi**, a classical Indigenous language of Brazil from the Tupi-Guarani family, ancestor of Amazonian *Nheengatu*) is the woven cylindrical press used across Amazonas and Pará to squeeze out excess liquid while preserving the core substance intact — celebrated in traditional craft and the folkloric *Dança do Tipiti*.

**Tipiti** is a **domain-aware archival container over `zstd`** with a built-in **read-only virtual NFSv3 mount (`tipiti mount`)**, written in pure Rust (`std` + system `libzstd` + optional Apple Silicon Metal 4).
It does not try to replace `zstd` as a generic byte compressor: Tipiti sits above `libzstd`, classifying files by magic bytes and Shannon entropy, applying reversible domain pre-transforms, compressing with `libzstd` (or bypassing to `STORE` via **Zero-Regret MDL**), and mounting archives directly over loopback NFSv3 with **zero extraction**.

## Highest-ROI Use Cases

1. **Cold Logs & Structured NDJSON (Observability & Long-Term Archival):** `LOG_TEMPLATE_COL`, `TEXT_TEMPLATE_V2`, `ONTOLOGY_COLUMNAR`, and zero-DOM `TJ2\x01` (`TRANSFORM_NDJSON_V2`) factor repeated templates, timestamps, IPv4 octets, UUID/hex IDs, and flat or deeply nested JSON schemas before `libzstd`. On public `loghub_openssh` (`70.02 MB`, Raspberry Pi 4 ARM64, [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §1.1), Tipiti shrinks logs to **`2.91 MB` (`95.84%` saved)** vs `4.88 MB` (`zstd -3`) and `3.30 MB` (`xz -6`), at **`123×` faster encode** than `zstd -19`. On public `gharchive_ndjson` (`63.98 MB`, Apple M5, §1.2), `TJ2\x01` packs nested JSON to **`4.19 MB` (`15.27×`, `93.45%` saved)** — beating `zstd -3` (`5.74 MB`) by **`-1.55 MB` (`-27.0%`)** at `219.0 / 1,417.3 MB/s` (8T) — and stays auditable in place via `tipiti mount` without extracting to disk.
2. **AI Checkpoints (`BF16` / `Safetensors` / `MXFP4` / `GGUF`):** `TENSOR_AUTO` parses `GGUF v2/v3`, `Safetensors`, and `.npy` headers automatically (zero model-name hardcoding), splits exponents, mantissas, signs, and scales before `libzstd`, and bypasses high-entropy quantized planes (`> 7.85 bpb`) directly to `STORE`. On public checkpoints ([docs/BENCHMARKS.md](docs/BENCHMARKS.md)), `smollm2_bf16` (`256.60 MB` Safetensors `BF16`) packs to **`180.77 MB` (`29.55%` saved)** — beating `zstd -3` (`200.70 MB`), `zstd -19` (`194.35 MB`), and `xz -6` (`182.28 MB`) at **`50×` faster encode** than `xz -6`; `parakeet_mxfp4` (`356.35 MB`) packs to **`334.27 MB`** (`-6.37 MB` vs best competitor, faster encode than `zstd -3`); and `gpt-oss-20b-MXFP4.gguf` (`11.28 GiB`) saves **`-489.4 MiB`** vs `zstd -3`.

## How It Works: Pipeline & Zero-Extract Mount

```text
Input Files ─▶ Router (magic bytes + Shannon entropy)
                  ├─▶ High-entropy / pre-compressed ───────────▶ Zero-Regret STORE
                  └─▶ Reversible Domain Pre-Transform          ─▶ libzstd (or domain coder)
                      (logs / NDJSON / tensors / RAW16 /          └─▶ MDL fallback to zstd/STORE
                       PCM / video / binaries / structs)               │
                                                                       ▼
                                                        Indexed TPTI v1 Container (.tipiti)
                                                                       │
                                                                       ▼
                                                  tipiti mount ──▶ Read-Only Loopback NFSv3
                                                   (random-access pread, zero extraction)
```

- **Magic-byte + entropy routing (`router.rs`):** Inspects file headers and measures Shannon entropy to classify each payload automatically without relying on hardcoded filenames.
- **Reversible domain pre-transforms:** Exposes domain structure (log templates, JSON columns, tensor bit-planes, image/video predictors, ARM64 BCJ + homology) so `libzstd` achieves stronger compression ratios.
- **`libzstd` + Zero-Regret MDL:** Every transformed block is compared against raw `libzstd` and `STORE`, keeping only the smallest lossless output so incompressible data never bloats.
- **Zero-extract `tipiti mount`:** Pure-Rust loopback NFSv3 server exposes the indexed `TPTI v1` archive as a read-only virtual disk with random-access `pread`, bounded-RAM LRU caching, and zero kernel extensions — inspect, audit, or stream files directly without unpacking the archive first.

## Core Capabilities

- **Plain-Text Cloud Logs (`LOG_TEMPLATE_COL`) & Generalized Text Templates (`TEXT_TEMPLATE_V2`)**: Template extraction with per-column zero-pad width promotion (`\x01P`), `i128` delta-of-delta ZigZag varints, 4-plane IPv4 octets, and 16 global typed streams extracting UUIDv4, hex IDs (`>=12` chars), repeated single-quoted enums, and integers.
- **Structured NDJSON (`ONTOLOGY_COLUMNAR` & `TJ2\x01` / `auto/jsn`)**: Schema-factored columnar encoding for flat JSON plus zero-DOM `TRANSFORM_NDJSON_V2` (`TJ2\x01`) for deeply nested heterogeneous JSON in `4 MiB` newline-aligned streaming blocks (with content-based `looks_like_ndjson` routing).
- **AI Tensor Auto-Codec (`GGUF v2/v3`, `Safetensors`, `.npy`)**: Zero model-name hardcoding; detects extensionless blobs, splits exponents/mantissas/signs/scales (`BF16`, `F16`, `F32`, `Q8_0`, `MXFP4`, `Q4_0`, `Q4_1`, `Q4_K`, `Q5_K`, `Q6_K`), and bypasses high-entropy planes (`> 7.85 bpb`) to `STORE`.
- **Read-Only Virtual Disk (`tipiti mount v1.4.0`)**: Pure-Rust zero-copy `Arc<Vec<u8>>` VFS + pipelined loopback NFSv3 (`RpcPool` fair round-robin, `write_vectored`, lock-free `pread`) with content-aware bidirectional streaming buffer (`--buffer-size SIZE|auto`), multi-playhead tracking (`4` cursors per `(client, file)`), unified core/RAM `DecodeBudget`, 4-slot oversized LRU, and `--max-clients` caps. Streams real public Xiph.org `ducks_720p50.y4m` at **`243.1 MB/s` cold** over loopback NFSv3 with zero extraction and zero kernel extensions (see [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §6 for the `v1.4.0` multi-client stress sweep).
- **Pro 16-bit RAW Media (`RGB48`, `Bayer RGGB`, `Gray16`)**: Signed `i32` reversible `YCoCg-R` / `Haar-G` lifting, hybrid 4-tap smooth / edge-MED prediction, and per-plane MDL between `k`-split Escape-255 + `zstd` and `Tile64` adaptive Golomb-Rice.
- **Binary Homology Codec (`BIN_HOMOLOGY` / `auto/bin`)**: Slice-aware ARM64 `B`/`BL`/`ADRP` BCJ (`Mach-O arm64`, `Fat Mach-O`, `ELF aarch64`) combined with a `v4zip`-inspired 4-stream columnar byte homology ontology (`tokens | snp_gaps | snp_muts | literals` + 4-byte phase-split literals MDL) in 16 MiB streaming windows with Zero-Regret MDL (`zstd -3` / `H1` / `H2` / `H3`) — saves **`-4.33 MB` (`-10.1%`)** vs `zstd -3` and **`-5.79 MB` (`-13.0%`)** vs `v1.2.0` across 24 binaries (`108.8 MB`, local macOS ARM64/Fat binary suite; see [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §8).
- **Lossless Broadcast Video (`VIDEO_AVI`/`VIDEO_MEDIA` / `auto/vid`, `v1.6.0`)**: Byte-exact RIFF/AVI and Y4M (`I420`/`YV12`/`NV12` + optional 16/24-bit PCM) GOP-parallel codec (`6..12` frames/GOP) with NEON/SSE2 border-padded half-pel ME/MC (`PaddedRef`/`HpelRef`), slice-parallel 64-bit Golomb-Rice LOCO-I (`TAG_V6_INTRA=7`), per-MB hybrid `INTER_ST` (`TAG_V6_INTER=8`), bounded-RAM parallel `tipiti extract`, and 100% backward-compatible legacy `VID1`/`VID2` H5 decoding — beats **`FFV1 L3`** across 3 real Xiph.org clips (`-5.58 MB` smaller, **`10×–16×` faster enc**, **`10×–24×` faster extract**, **`243.1 MB/s`** cold TCP NFSv3 streaming).
- **Lossless WAV/PCM Audio (`PCM_AUDIO` / `auto/pcm`)**: Standard PCM (`1`) and `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) 16/24-bit 1–8 channel streaming. `fast`/`balanced` use v1 (`Mid/Side`, fixed LPC `k=1..3`, byte-plane MDL) for speed; `max-stream`/`archival` add v2 adaptive per-frame LPC (`1..=12`) + partitioned Rice + 4-mode stereo + per-group MDL vs v1 (pure integer decode, inspired by IETF CELLAR [RFC 9639](https://www.rfc-editor.org/rfc/rfc9639)).
- **Fixed-Stride Binary Structs (`STRUCT_AUTO` / `auto/str`)**: Deterministic 32 KiB entropy probe detecting header offset, repeating stride (`4..=96 B`), and greedy modular delta vs `byte_planes` vs `store`.
- **Broad Media Formats & Opt-In Lossy Streaming (`v1.5.0`)**: Lossless default (`SHA-256` exact) across **video** (`AVI`, `Y4M` 8/10/16-bit, `MOV` `v210`/`2vuy`, `MKV` raw), **images** (`PPM`/`PGM` 8/16-bit, `BMP`, `TGA`, `TIFF`, `DNG` Bayer16, `DPX` 10/16-bit, `OpenEXR` `HALF`/`FLOAT`, `.raw`), and **audio** (`WAV` 8–32f, `RF64`, `AIFF`/`AIFC`, `CAF` 1–8 ch). Opt-in `--lossy near|high|balanced|streaming`, `--quality 1..100`, and `--lossy-scope all|video|image|audio` apply strictly to uncompressed media (non-media files remain 100% lossless; RGBA and OpenEXR float32 alpha stay bit-exact). On the public Xiph.org 3-clip suite (`518.40 MB`, [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §2.3), `near` saves `67.99%` (`49.03 dB` Y-PSNR, `0.996` SSIM) and `streaming` saves `93.02%` (`38.04 dB`, `516.5 MB/s` decode).
- **Giant-File Safety & Hardware Dispatch**: RAM-tiered paged streaming, 128-bit cross-file deduplication with `--disk-swap`, `--disk-headroom` (`ENOSPC`) guard, `--max-output` anti-zip-bomb guard, multi-core CPU parallelism, and Metal 4 zero-copy dedup fingerprinting (`56.05 GB/s` on Apple M5).
- **Backwards Compatibility & Security**: Writes `tipiti v1` (`TPTI\x00\x01` / `ITPT`), seamlessly reads legacy `.tarl` v1 (`TARL\x00\x01` / `LRAT`), and lists POSIX `ustar` archives. See [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) for the complete binary container specification and [SECURITY.md](SECURITY.md) for the disclosure policy and fuzzing posture.

## Storytelling & Overview (`v1.5.0`)

<p align="center">
  <a href="docs/assets/tipiti-v15-storytelling-en-US.mp4">
    <img src="docs/assets/tipiti-v15-storytelling-en-US.gif" alt="Tipiti v1.5.0 — Storytelling Overview for Creators & Industry" width="760" />
  </a>
  <br />
  <sub>Click to watch the full narrated HD video (<a href="docs/assets/tipiti-v15-storytelling-en-US.mp4"><code>en-US</code></a> · <a href="docs/assets/tipiti-v15-storytelling-pt-BR.mp4"><code>pt-BR</code></a>, 1280×720@30fps).</sub>
</p>

## Where Tipiti Fits — and Where It Doesn't

| Segment | Real Benefit / Honest Boundary |
| --- | --- |
| **Independent Creators & Researchers** *(free)* | Fit more 16-bit RAW photography (`29.75%` saved across the public 15-file `rgb16bit` suite), 5.1 24-bit cinema PCM (`52.20%` saved on `BigBuckBunny-surround.wav`), and lossless broadcast video (`-5.58 MB` vs `FFV1 L3` on Xiph.org Y4M) on the same SSD — open/play via `tipiti mount` with **zero extraction**. |
| **Hyperscale Cold Logs (`AWS`, `GCP`, `Azure`)** | On public `loghub_openssh` (`70.02 MB`), **`2.91 MB` (`95.84%` saved)** vs `4.88 MB` (`zstd -3`) and `3.30 MB` (`xz -6`), **`123×` faster encode** than `zstd -19` (Raspberry Pi 4 ARM64, 4T), and direct read-only compliance audit via `tipiti mount` without extracting/thawing. |
| **Cloud Drives (`iCloud`, `OneDrive`, `GDrive`, `Dropbox`)** | **Preview and play directly from resting `.tipiti` containers without decompressing to disk** (`HTTP 206`/`NFSv3`, bounded RAM). Already-compressed `HEIC`/`MP4` pass through `store/raw` (zero bloat), while project versions dedup on GPU (`56.05 GB/s` on Apple M5). |
| **Streaming Origins (`Netflix`, `YouTube`, `Spotify`)** | Beats `FFV1 L3` on public Xiph.org lossless video (`-5.58 MB`, `243.1 MB/s` cold NFSv3 on `ducks_720p50.y4m`), supports opt-in intra/block-DCT mezzanine presets (`near`: `49.03 dB` Y-PSNR), and handles 8–32-bit float PCM masters. |
| **AI Labs (checkpoints & fleets)** | On public `smollm2_bf16` (`256.60 MB`), **`180.77 MB` (`29.55%` saved)** — beating `zstd -3`, `zstd -19`, and `xz -6` at **`50×` faster encode** than `xz -6` (RPi 4 ARM64); saves `-6.37 MB` on public `parakeet_mxfp4` and **`-489.4 MiB`** on `gpt-oss-20b-MXFP4.gguf`. |
| **Last-Mile Consumer CDN (`AV1`, `HEVC`, `Opus`)** | **Keep existing codecs here.** Tipiti's intra/block-DCT modes optimize random-access mount speed, not inter-frame consumer bitrate, ASIC hardware decode, or hardware DRM (`Widevine`/`FairPlay`). Full technical gap analysis & middle-mile roadmap: **[Enterprise Evaluation Wiki](https://github.com/samuraisatoshi/tipiti/wiki)**. |

## Streaming Mount Topology & Demo (`v1.4.0`)

<p align="center">
  <a href="docs/assets/tipiti-v14-streaming-mount-en-US.mp4">
    <img src="docs/assets/tipiti-v14-streaming-mount-en-US.gif" alt="Tipiti v1.4.0 Multi-Client Streaming Mount Topology" width="760" />
  </a>
  <br />
  <sub>Click the preview above to open the full 32s HD MP4 (<a href="docs/assets/tipiti-v14-streaming-mount-en-US.mp4"><code>en-US</code></a> · <a href="docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4"><code>pt-BR</code></a>, 1280×720@30fps).</sub>
</p>

*Note: The `v1.4.0` walkthrough above uses a local multi-file demo bundle ([docs/BENCHMARKS.md](docs/BENCHMARKS.md) §6.2–§6.4); real public Xiph.org `ducks_720p50.y4m` streams at **`243.1 MB/s` cold NFSv3** in `v1.6.0` ([docs/BENCHMARKS.md](docs/BENCHMARKS.md) §2.1 / §6.1).*

- **Lossless 1080p Video (`auto/vid`, local demo):** Dual independent playheads (forward + reverse prefetch, `cancelled=0`), **`224.4 MB/s` cold (`2.88×` real-time)** / **`2,345 MB/s` warm**, **`1,120.1 MB/s`** aggregate across 6 concurrent clients (`misses=1`, single-flight).
- **16-bit RAW Media (`auto/r16`, local demo):** Parallel `RGB48` / `Bayer16` plane decode directly into zero-copy `Arc<Vec<u8>>` — **`599.9 MB/s` cold** / **`2,195.2 MB/s` warm**.
- **HTML Web Apps & HTTP `206` (local demo):** Serve `index.html` + live fMP4 video proxy (`286.1 fps`, `11.4×` real-time) directly from `.tipiti`; fair round-robin keeps light requests at **`p50 = 0.05 ms`** under heavy video flood.
- **Cold Log Streaming (`auto/log`, local demo):** Cold log containers stream directly over loopback NFSv3 with bounded RAM and zero extraction (`4.4 MiB` peak buffer in the `v1.4.0` local mount benchmark).

## Benchmarks (Public, Reproducible Corpora — 100% SHA-256 Parity)

Percentages show **Space Saved** (higher is better). Reproducible suite script: [benchmarks/run.sh](benchmarks/run.sh) ([benchmarks/README.md](benchmarks/README.md)). Full historical log (including local binaries, synthetic stress tests, and lossy presets): [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

### Reproducible Public Corpus Suite (Linux ARM64, Raspberry Pi 4 — `./benchmarks/run.sh`)

Verified byte-exact `SHA-256` (`--no-dedup`, `--page-size 64M`, 4× Cortex-A72, `7,819 MiB` RAM; competitors `2026-12-25`, `tipiti` post-`TJ2` `2026-12-26 @ c1267fb` + profiles `@ b851c31`; see [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §1.1 & §1.4):

| Public Corpus | Original | `zstd -3` *(baseline)* | `zstd -19` *(enc 4T)* | **`tipiti balanced`** *(default)* | **`Δ vs zstd -3`** | **`tipiti max-stream`** *(`L15, 4M`)* | **`tipiti archival`** *(`L19, 16M`)* |
|---|---:|---:|---:|---:|---:|---:|---:|
| `loghub_openssh` (SSH logs) | `70.02 MB` | `4.88 MB` (`126.3 MB/s`) | `2.86 MB` (`0.4 MB/s`) | **`2.91 MB`** (`48.0 / 160.3 MB/s`) | **`-1.97 MB`** (`-40.4%`) | **`2.42 MB`** (`9.3 / 162.5 MB/s`) | **`2.14 MB`** (`0.9 / 152.4 MB/s`) |
| `gharchive_ndjson` (`auto/jsn`) | `63.98 MB` | `5.74 MB` (`74.0 MB/s`) | `3.82 MB` (`1.6 MB/s`) | **`4.19 MB`** (`18.4 / 139.1 MB/s`) | **`-1.55 MB`** (`-27.0%`) | **`3.72 MB`** (`4.1 / 142.0 MB/s`) | **`3.37 MB`** (`2.6 / 143.4 MB/s`) |
| `smollm2_bf16` (`BF16`) | `256.60 MB` | `200.70 MB` (`84.2 MB/s`) | `194.35 MB` (`1.6 MB/s`) | **`180.77 MB`** (`28.8 / 135.6 MB/s`) | **`-19.93 MB`** (`-9.9%`) | — | — |
| `parakeet_mxfp4` (`MXFP4`) | `356.35 MB` | `341.44 MB` (`64.2 MB/s`) | `341.06 MB` (`2.0 MB/s`) | **`334.27 MB`** (`80.0 / 91.6 MB/s`) | **`-7.17 MB`** (`-2.1%`) | — | — |
| `silesia` (generic) | `202.14 MB` | `63.15 MB` (`25.1 MB/s`) | `50.39 MB` (`1.2 MB/s`) | **`63.10 MB`** (`18.0 / 165.3 MB/s`) | `-0.05 MB` (`0.0%`) | — | — |

*`gharchive_ndjson` full comparison (including `lz4`, `gzip`, `brotli`, `xz`, and `--block-size 32M`/`64M`, see [docs/BENCHMARKS.md](docs/BENCHMARKS.md) §1.4):* `balanced` (`4.19 MB`, `238.1 / 1,282.6 MB/s` M5 8T) already beats `lz4 -1` (`12.99 MB`), `gzip -6` (`9.08 MB`), and `zstd -3` (`5.74 MB`); **`max-stream` (`3.72 MB`, 17 seekable `4M` blocks)** beats `brotli -6` (`4.07 MB`), `xz -6` (`3.96 MB`), and **`zstd -19` (`3.82 MB`)**; and **`archival --block-size 64M` (`3.00 MB`, `21.32×`, M5 8T)** beats `zstd -19` by **`-21.5%`** at `787.2 MB/s` decode.

### Public Media & Large Model Corpora (Apple M5, 10 cores — 100% SHA-256 Parity)

| Public Corpus / Weight | Original | Reference Competitor | **`tipiti v1.6.0`** | Advantage / Notes |
|---|---:|---:|---:|---|
| Real Xiph.org Derf Y4M suite (3 clips, `auto/vid`) | `518.40 MB` | `FFV1 L3`: `234.38 MB` (`54.79%`) | **`228.78 MB` (`55.87%`)** | **`-5.58 MB` vs `FFV1 L3`** (`186–244 MB/s` enc, `288–515 MB/s` ext, `243.1 MB/s` cold NFSv3) |
| Real Xiph.org AVI + BigBuckBunny 5.1 (`auto/vid`) | `525.00 MB` | `FFV1 L3 + FLAC`: `236.01 MB` (`55.05%`) | **`225.31 MB` (`57.08%`)** | **`-10.69 MB` smaller** (`zstd -3`: `360.99 MB`) |
| `BigBuckBunny-surround.wav` (5.1 24-bit, `auto/pcm`) | `515.3 MB` | `zstd -3`: `386.8 MB` (`24.95%`) · `FLAC`: `231.3 MB` (`55.12%`) | **`246.3 MB` (`52.20%`)** | **`-140.5 MB` vs `zstd -3`** (within 2.9 pp of `FLAC`) |
| Public `rgb16bit` suite (15 photos, `imagecompression.info`) | `941.2 MB` | `zstd -3`: `828.8 MB` (`11.94%`) | **`661.3 MB` (`29.75%`)** | **`-167.5 MB` vs `zstd -3`** (`200.8 MiB` RSS); `big_building.ppm` beats `FFV1 L3` (`27.30%` vs `26.22%`) |
| Kodak `kodim23_rgb16.ppm` (expanded `P6`, MDL) | `2.36 MB` | `PNG16`: `1.20 MB` · `FFV1 L3`: `1.41 MB` | **`1.01 MB` (`57.35%`)** | Zero-Regret MDL selects `zstd/raw`, beating `PNG16` & `FFV1 L3` |
| `gpt-oss-20b-MXFP4.gguf` (GGUF `MXFP4`, `auto/tns`) | `11.28 GiB` | `zstd -3`: `10.68 GiB` (`5.33%`) | **`10.20 GiB` (`9.57%`)** | **`-489.4 MiB` smaller** |
| `glm-ocr` (GGUF `BF16`+`F16`+`F32`, `auto/tns`) | `2.07 GiB` | `zstd -3`: `1.60 GiB` (`22.51%`) | **`1.56 GiB` (`24.70%`)** | **`-46.4 MiB` smaller** |
| `embeddinggemma-300M-Q8_0.gguf` (GGUF `Q8_0`, `auto/tns`) | `318.1 MiB` | `zstd -3`: `298.7 MiB` (`6.09%`) | **`294.2 MiB` (`7.51%`)** | **`-4.5 MiB` smaller** (+ live `mount` verified) |

## Performance Trade-Offs & Speed Roadmap

### Current SIMD Status & Throughput Trade-Offs

In `v1.8.0`, explicit zero-dependency `std::arch` SIMD is implemented for **both** lossless video motion estimation / half-pel interpolation in [`crates/tipiti-core/src/video_simd.rs`](crates/tipiti-core/src/video_simd.rs) (`ARM64` NEON and baseline `x86_64` SSE2) **and** AI tensor pre-transforms (`BF16`/`F32`/`MXFP4` + stride-2/stride-4 byte-shuffle) in [`crates/tipiti-core/src/tensor_simd.rs`](crates/tipiti-core/src/tensor_simd.rs) and [`crates/tipiti-core/src/tensor_simd_x86.rs`](crates/tipiti-core/src/tensor_simd_x86.rs) (`ARM64` NEON, `x86_64` SSE2, and runtime-dispatched **`AVX2`**). All other domain pre-transforms (logs/NDJSON, 16-bit RAW, PCM audio, binary homology, structs, and DCT/MDCT) run in **scalar Rust** ahead of `libzstd` (which uses its own C/assembly routines in the final pass; Apple Silicon optionally uses Metal 4 for dedup fingerprinting).

| Domain | Pre-Transform Engine (`v1.8.0`) | Enc / Dec Throughput | Where Space Savings Pay Off |
| --- | --- | --- | --- |
| **Cold Logs (`auto/log`, `auto/tpl`)** | Scalar Rust + `libzstd` | `49.2 / 170.9 MB/s` *(RPi 4 4T, `loghub_openssh`)* | High ROI for cold archival (`123×` faster enc than `zstd -19`, beats `xz -6`) |
| **AI Checkpoints (`auto/tns`)** | `std::arch` NEON/SSE2/runtime `AVX2` (`tensor_simd*.rs`) + `libzstd` | `450–532 / 433–655 MB/s` *(Xeon 8T `AVX2`, `+16.2%` enc / `+16.9%`–`+45.8%` dec)* | High ROI (`47×` faster enc than `xz -6` on `qwen25_bf16`; M5 kernels `9.1×–13.3×`; RPi 4 up to `-21.8%` dec) |
| **Lossless Video (`auto/vid`)** | `std::arch` NEON/SSE2 (`video_simd.rs`) + slice-parallel | `186–244 / 288–515 MB/s` *(M5 10c, Xiph.org)* | Beats `FFV1 L3` in size and decode speed (`243.1 MB/s` cold NFSv3) |
| **PCM Audio (`auto/pcm` v1/v2)** | Scalar Rust (`v1` default; `v2` adaptive LPC + Rice in `max-stream`/`archival`) | `165.6 / 292.5` (v1) · `4.9 / 144.1 MiB/s` (v2) *(M5 1T, 56-track subset)* | `v2` saves `-10.09%` vs `v1` (beats `v1` `56/56`, `< FLAC -8` `52/56`) with independent seekable blocks |
| **16-bit RAW (`auto/r16`)** | Scalar Rust + `libzstd` | `~56–63 / 216–696 MB/s` *(M5 10c, `rgb16bit`)* | Strong space savings (`29.75%` vs `11.94%` `zstd -3`); encode CPU-bound by scalar lifting/MED |
| **Binaries (`auto/bin`)** | Scalar Rust + `libzstd` | `11.7 / 192.2 MB/s` *(M5 10c, local 24-bin suite)* | Best for cold release/artifact archival (`-10.1%` vs `zstd -3`), not hot build caches |
| **Nested NDJSON (`auto/jsn`, `TJ2\x01`)** | Scalar Rust + `libzstd` | `219.0 / 1,417.3 MB/s` *(M5 8T, `gharchive_ndjson`)* | **`-27.0%` smaller** than `zstd -3` (`15.27×` vs `11.15×`), near `brotli -6` |
| **Generic (`silesia`)** | Scalar MDL probe + `libzstd` | `18.2 / 165.8 MB/s` *(RPi 4 4T)* | Zero-Regret MDL adds encode overhead on generic bytes while matching `zstd -3` |

### SIMD Optimization Roadmap (`x86_64` AVX2/AVX-512 & `ARM64` NEON)

- **Structs & Tensor `AVX-512` (`struct_codec.rs`, `tensor_simd_x86.rs`):** Tensor `BF16`/`F32`/`MXFP4` + stride-2/4 NEON/SSE2/runtime `AVX2` landed in `v1.8.0` (`CD-111`/`CD-113`); extend with `AVX-512` dispatch and vectorize `struct_codec.rs` byte-plane shuffling.
- **Logs & Nested NDJSON (`log_template.rs`, `ndjson_codec.rs`):** SIMD delimiter/token scanning (`NEON`/`AVX2`) to accelerate scalar `TJ2\x01` and log-template ingest throughput on large fleets.
- **Media, Binaries & Video AVX2 (`raw16_codec.rs`, `pcm_codec.rs`, `pcm_lpc.rs`, `bin_homology.rs`, `video_simd.rs`):** Upgrade `video_simd.rs` beyond baseline SSE2 with runtime `AVX2`/`AVX-512` dispatch; vectorize 16-bit `YCoCg-R`/MED lifting, PCM ZigZag/LPC loops, and homology window scanning.

### Publishing `tipiti-core` as a Rust Library Crate

[`crates/tipiti-core`](crates/tipiti-core/Cargo.toml) is already OS/GPU-agnostic, carries zero external crates.io dependencies (`std` + system `libzstd`), enforces `#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic))]`, and exposes `ArchiveReader`, `ArchiveWriter`, `ReaderLimits`, `router::classify`, `vfs`, and domain codecs. The planned next step is to stabilize and document the public Rust API under SemVer (and evaluate an optional `vendored-zstd` build mode) so Rust storage, observability, and AI pipelines can embed `TPTI v1` containers and read-only VFS directly without spawning the CLI, under the terms of [LICENSE](LICENSE).

## Compression Profiles, Block Sizes & YAML Config

Choose your speed/density/seek trade-off explicitly with `--profile` (or override `--level 1..19` and `--block-size 64K..128M`, clamped to `--page-size`):

| Profile | Defaults | Best For | Trade-Off |
| --- | --- | --- | --- |
| `fast` | `level 1`, `block 1M` | Hot ingest, fine-grained seek | Fastest write, slightly larger archive |
| `balanced` *(default)* | `level 3`, `1M` (`4M` NDJSON, `16M` bin) | General use + `tipiti mount` | Balanced ratio, speed, and random access |
| `max-stream` | `level 15`, `block 4M` | Write once, mount/query many | Slower encode, beats `zstd -19` on logs/NDJSON with `4M` seek & fast decode |
| `archival` | `level 19`, `block 16M` *(up to `64M`)* | Cold backup / transfer | Maximum density (`-21.5%` vs `zstd -19` at `64M`), slower encode, coarse seek |

For recurring pipelines with per-type rules (`logs`, `ndjson`, `tensors`, `video`, `image`, `audio`, `binary`, `generic`), generate and pass an explicit YAML config (no auto-discovery; also supports `TIPITI_CONFIG` env var):

```sh
./target/release/tipiti config init tipiti.yaml
./target/release/tipiti config hash tipiti.yaml
./target/release/tipiti config check tipiti.yaml [--sha256 <HEX>] [--md5 <HEX>]
./target/release/tipiti create backup.tipiti /data --config tipiti.yaml --objective cold-audit [--config-sha256 <HEX>] [--config-md5 <HEX>]
# Precedence: CLI flags > objective type rule > objective base > defaults > balanced.
# Non-media lossy rules are rejected during validation. Prefer SHA-256 over legacy MD5.
```

Full strict YAML schema & LLM agent authoring manual: [docs/CONFIG_YAML_SPEC.md](docs/CONFIG_YAML_SPEC.md).

Standalone binaries also embed all agent documentation (`agent`, `yaml`, `profiles`, `crypto`, `mount`, `format`) with **build-time SHA-256 hashing and constant-time runtime verification** (plus hidden control/BiDi/zero-width filtering) to defend against binary/in-memory tampering and prompt injection:

```sh
./target/release/tipiti help                    # topic index + root manifest_sha256
./target/release/tipiti help yaml               # (or: ./target/release/tipiti --help yaml)
./target/release/tipiti help --manifest         # full per-topic SHA-256 table
./target/release/tipiti help yaml --expect-manifest <64-HEX>   # pin against binary swap
```

## Install (Homebrew & Prebuilt Binaries)

Install without cloning the repository or compiling Rust locally:

```sh
# macOS (Apple Silicon prebuilt; Intel builds from source) & Linux (x86_64 & ARM64 / Raspberry Pi >= 4 prebuilt)
brew install samuraisatoshi/tap/tipiti
tipiti --version
tipiti probe
```

Prebuilt release tarballs (`aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`) and `SHA256SUMS` are also published on [GitHub Releases](https://github.com/samuraisatoshi/tipiti/releases/latest).

## Build from Source, Test, and Usage

Requires **Rust `1.88+`** (`edition = "2024"`; install via [`rustup`](https://rustup.rs) — distro packages such as Debian 13 `rustc 1.85.1` are below MSRV) and system `libzstd` (`brew install zstd` on macOS, `sudo apt-get install libzstd-dev` on Ubuntu/Debian).

```sh
cargo build --release     # builds target/release/tipiti
cargo test --workspace    # runs full unit and integration suite

./target/release/tipiti inspect model.gguf
./target/release/tipiti create archive.tipiti path/to/files [--profile fast|balanced|max-stream|archival] [--level 1..19] [--block-size 4M] [--config tipiti.yaml --objective cold-audit] [--config-sha256 HEX] [--config-md5 HEX] [--disk-swap] [--raw-geom WxH:rgb16|bayer16|gray16] [--lossy near|high|balanced|streaming] [--quality 1..100] [--lossy-scope all|video|image|audio]
./target/release/tipiti config init [tipiti.yaml] [--force]
./target/release/tipiti config hash tipiti.yaml
./target/release/tipiti config check tipiti.yaml [--sha256 HEX] [--md5 HEX]
./target/release/tipiti list archive.tipiti
./target/release/tipiti verify archive.tipiti
./target/release/tipiti extract archive.tipiti -C out/ [entry...]
./target/release/tipiti mount archive.tipiti /tmp/my-mnt [--buffer-size auto|64M] [--cache-size 1G] [--workers 8] [--max-clients 64] [--serve-only]
./target/release/tipiti probe
```
> **RAW tip:** Headered RAW formats (`DNG`, `TIFF`, `PPM`, `PGM`, `EXR`, `DPX`) are auto-detected. Headerless `.raw` files need `--raw-geom WxH:MODE` (e.g. `4096x2160:rgb16le`) to enable the dedicated `auto/r16` codec.

## Post-Quantum Hybrid Encryption (`ML-KEM-1024` + `X25519` + `ChaCha20-Poly1305`)

Encrypt archives with **Compress-then-Encrypt** (`TPQE v1` envelope, per-block AEAD, zero on-disk block metadata, encrypted Central Index, and zero-extraction `tipiti mount` in RAM) using audited RustCrypto crates isolated in `crates/tipiti-crypto` (keeping `tipiti-core` at zero external dependencies):

```sh
./target/release/tipiti keygen -o backup.key > backup.pub      # mode 0600 identity + tipiti1pub:...
./target/release/tipiti create vault.tipiti /data --recipient backup.pub [--passphrase-file pass.txt]
./target/release/tipiti list vault.tipiti --identity backup.key
./target/release/tipiti verify vault.tipiti --identity backup.key
./target/release/tipiti extract vault.tipiti -C out/ --identity backup.key
./target/release/tipiti mount vault.tipiti /tmp/my-mnt --identity backup.key
```
Supports multiple `--recipient` keys/files, `Argon2id` passphrase fallback (`--passphrase-file` / `--encrypt` with `TIPITI_PASSPHRASE`), and `TIPITI_IDENTITY`. Default dedup is disabled when encrypting unless `--dedup` is passed explicitly.

## License

Source-Available License (Personal, Research & Solo Professional + `MITNC-1.0` Clause) & Commercial Licensing (`LicenseRef-Tipiti-MITNC-1.0`) — see [LICENSE](LICENSE):

- **Free for personal, research & independent solo professionals (plus 30-day company trial):** individuals — including academic/educational users, non-profits, and self-employed independent solo professionals (*profissional autônomo* / sole individual practitioners with no employees or partner team) — may use, modify, and distribute Tipiti free of charge in their own individual workflow. Commercial organizations may run a **single 30-day internal evaluation** (no production deployment, no live operational use, and no serving clients or end users).
- **Commercial License required after trial or for production:** companies, corporations, partnerships, multi-person studios or agencies, SaaS/cloud providers, managed services, government enterprises, and commercial products require a separate paid **Commercial License** (or must remove all copies after the 30-day trial). Optional Red Hat / Canonical Ubuntu-inspired **Enterprise Support Subscriptions** (production SLAs, LTS security backports, certified enterprise binaries, PQC/compliance attestation, custom codec engineering, indemnification, and official trademark licensing) are also available — contact [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net).
- **Trademark reservation:** the "Tipiti" name, logos, and official branding remain reserved; modified forks or third-party commercial distributions may not imply official origin or certification without written authorization.
- **`MITNC-1.0` (`NO CLAUDE`) anti-scraping/anti-training clause:** Section 4 bars Anthropic, PBC, its Affiliates, and associated crawlers/pipelines from scraping, ingesting, training on, or evaluating on the Work. Independent users and contributors **may** use their own chosen AI tools (including Claude/Opus with training opt-out enabled) for non-Anthropic purposes and contribute via PR (`inbound = outbound`, no separate CLA).
