<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Domain-Aware Archival Container over zstd + Read-Only NFSv3 Mount" width="760" />
</p>

# Tipiti

[English](README.md) · [Português](README.pt-BR.md)

> **Name origin:** *tipiti* (*tepytí* in **Old Tupi**, a classical Indigenous language of Brazil from the Tupi-Guarani family, ancestor of Amazonian *Nheengatu*) is the woven cylindrical press used across Amazonas and Pará to squeeze out excess liquid while preserving the core substance intact — celebrated in traditional craft and the folkloric *Dança do Tipiti*.

**Tipiti** is a **domain-aware archival container over `zstd`** with a built-in **read-only virtual NFSv3 mount (`tipiti mount`)**, written in pure Rust (`std` + system `libzstd` + optional Apple Silicon Metal 4).
It does not try to replace `zstd` as a generic byte compressor: Tipiti sits above `libzstd`, classifying files by magic bytes and Shannon entropy, applying reversible domain pre-transforms, compressing with `libzstd` (or bypassing to `STORE` via **Zero-Regret MDL**), and mounting archives directly over loopback NFSv3 with **zero extraction**.

## Highest-ROI Use Cases

1. **Cold Logs & Structured NDJSON (Observability & Long-Term Archival):** `LOG_TEMPLATE_COL`, `TEXT_TEMPLATE_V2`, and `ONTOLOGY_COLUMNAR` factor repeated templates, timestamps, IPv4 octets, UUID/hex IDs, and flat JSON schemas into columnar streams before `libzstd`. On the public `loghub_openssh` corpus (`70.02 MB`, Raspberry Pi 4 ARM64, [docs/BENCHMARKS.md](docs/BENCHMARKS.md)), Tipiti shrinks logs to **`2.91 MB` (`95.84%` saved)** vs `4.88 MB` (`zstd -3`) and `3.30 MB` (`xz -6`), at **`123×` faster encode** than `zstd -19` — and stays auditable in place via `tipiti mount` without extracting to disk.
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
- **Structured NDJSON (`ONTOLOGY_COLUMNAR`)**: Schema-factored columnar encoding with newline-aligned streaming blocks.
- **AI Tensor Auto-Codec (`GGUF v2/v3`, `Safetensors`, `.npy`)**: Zero model-name hardcoding; detects extensionless blobs, splits exponents/mantissas/signs/scales (`BF16`, `F16`, `F32`, `Q8_0`, `MXFP4`, `Q4_0`, `Q4_1`, `Q4_K`, `Q5_K`, `Q6_K`), and bypasses high-entropy planes (`> 7.85 bpb`) to `STORE`.
- **Read-Only Virtual Disk (`tipiti mount v1.4.0`)**: Pure-Rust zero-copy `Arc<Vec<u8>>` VFS + pipelined loopback NFSv3 (`RpcPool` fair round-robin, `write_vectored`, lock-free `pread`) with content-aware bidirectional streaming buffer (`--buffer-size SIZE|auto`), multi-playhead tracking (`4` cursors per `(client, file)`), unified core/RAM `DecodeBudget`, 4-slot oversized LRU, and `--max-clients` caps. Streams 1080p lossless video at **`224.4 MB/s` cold / `2.34 GB/s` warm** and **`1,120.1 MB/s` across 6 concurrent clients** with zero extraction and zero kernel extensions.
- **Pro 16-bit RAW Media (`RGB48`, `Bayer RGGB`, `Gray16`)**: Signed `i32` reversible `YCoCg-R` / `Haar-G` lifting, hybrid 4-tap smooth / edge-MED prediction, and per-plane MDL between `k`-split Escape-255 + `zstd` and `Tile64` adaptive Golomb-Rice.
- **Binary Homology Codec (`BIN_HOMOLOGY` / `auto/bin`)**: Slice-aware ARM64 `B`/`BL`/`ADRP` BCJ (`Mach-O arm64`, `Fat Mach-O`, `ELF aarch64`) combined with a `v4zip`-inspired 4-stream columnar byte homology ontology (`tokens | snp_gaps | snp_muts | literals` + 4-byte phase-split literals MDL) in 16 MiB streaming windows with Zero-Regret MDL (`zstd -3` / `H1` / `H2` / `H3`) — saves **`-4.33 MB` (`-10.1%`)** vs `zstd -3` and **`-5.79 MB` (`-13.0%`)** vs `v1.2.0` across 24 real binaries (`108.8 MB`).
- **Lossless Broadcast Video (`VIDEO_AVI`/`VIDEO_MEDIA` / `auto/vid`, `v1.6.0`)**: Byte-exact RIFF/AVI and Y4M (`I420`/`YV12`/`NV12` + optional 16/24-bit PCM) GOP-parallel codec (`6..12` frames/GOP) with NEON/SSE2 border-padded half-pel ME/MC (`PaddedRef`/`HpelRef`), slice-parallel 64-bit Golomb-Rice LOCO-I (`TAG_V6_INTRA=7`), per-MB hybrid `INTER_ST` (`TAG_V6_INTER=8`), bounded-RAM parallel `tipiti extract`, and 100% backward-compatible legacy `VID1`/`VID2` H5 decoding — beats **`FFV1 L3`** across 3 real Xiph.org clips (`-5.58 MB` smaller, **`10×–16×` faster enc**, **`10×–24×` faster extract**, **`243.1 MB/s`** cold TCP NFSv3 streaming).
- **Lossless WAV/PCM Audio (`PCM_AUDIO` / `auto/pcm`)**: Standard PCM (`1`) and `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) 16/24-bit 1–8 channel streaming with reversible `Mid/Side` lifting on `FL/FR` and `BL/BR` (5.1 surround), fixed LPC (`k=1..3`), and ZigZag byte-plane MDL.
- **Fixed-Stride Binary Structs (`STRUCT_AUTO` / `auto/str`)**: Deterministic 32 KiB entropy probe detecting header offset, repeating stride (`4..=96 B`), and greedy modular delta vs `byte_planes` vs `store`.
- **Broad Media Formats & Opt-In Lossy Streaming (`v1.5.0`)**: Lossless default (`SHA-256` exact) across **video** (`AVI`, `Y4M` 8/10/16-bit, `MOV` `v210`/`2vuy`, `MKV` raw), **images** (`PPM`/`PGM` 8/16-bit, `BMP`, `TGA`, `TIFF`, `DNG` Bayer16, `DPX` 10/16-bit, `OpenEXR` `HALF`/`FLOAT`, `.raw`), and **audio** (`WAV` 8–32f, `RF64`, `AIFF`/`AIFC`, `CAF` 1–8 ch). Opt-in `--lossy near|high|balanced|streaming`, `--quality 1..100`, and `--lossy-scope all|video|image|audio` apply strictly to uncompressed media (non-media files remain 100% lossless; RGBA and OpenEXR float32 alpha stay bit-exact). Streams 1080p `lossy/vid` at **`694.1 MB/s` cold** (`4.0×` faster than lossless).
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
| **Independent Creators & Researchers** *(free)* | Fit more RAW 16-bit (`-29.75%`), `32-bit float` WAV (`-21.25%`, where `FLAC` fails), and mezzanine video (`near`: `-25.4%` vs `ProRes 422 HQ`) on the same SSD — open/play via `tipiti mount` with **zero extraction**. |
| **Hyperscale Cold Logs (`AWS`, `GCP`, `Azure`)** | **`14.3×` smaller than `gzip -6`**, **`12.0×` smaller than `zstd -3`**, **`4.75×` faster ingest**, and `909.5 MB/s` cold compliance audit via `mount` without gunzipping/thawing. |
| **Cloud Drives (`iCloud`, `OneDrive`, `GDrive`, `Dropbox`)** | **Preview and play directly from resting `.tipiti` containers without decompressing to disk** (`HTTP 206`/`NFSv3`, bounded RAM). Already-compressed `HEIC`/`MP4` pass through `store/raw` (zero bloat), while project versions dedup on GPU (`56 GB/s`). |
| **Streaming Origins (`Netflix`, `YouTube`, `Spotify`)** | Beats `FFV1 L3` & `ProRes 422 HQ` on mezzanine video, mounts at `1.12 GB/s` across 6 workers (zero NVMe staging), and handles `32-bit float` audio masters. |
| **AI Labs (`xAI`, checkpoints & fleets)** | `Safetensors BF16`: `-10%` smaller than `zstd -3`, beats `zstd -19` at **`188×` encode speed** (`995 MB/s`), and saves `-489.4 MiB` on `gpt-oss-20b MXFP4`. |
| **Last-Mile Consumer CDN (`AV1`, `HEVC`, `Opus`)** | **Keep existing codecs here.** Tipiti's intra/block-DCT modes optimize random-access mount speed, not inter-frame consumer bitrate, ASIC hardware decode, or hardware DRM (`Widevine`/`FairPlay`). Full technical gap analysis & middle-mile roadmap: **[Enterprise Evaluation Wiki](https://github.com/samuraisatoshi/tipiti/wiki)**. |

## Streaming Mount Topology & Demo (`v1.4.0`)

<p align="center">
  <a href="docs/assets/tipiti-v14-streaming-mount-en-US.mp4">
    <img src="docs/assets/tipiti-v14-streaming-mount-en-US.gif" alt="Tipiti v1.4.0 Multi-Client Streaming Mount Topology" width="760" />
  </a>
  <br />
  <sub>Click the preview above to open the full 32s HD MP4 (<a href="docs/assets/tipiti-v14-streaming-mount-en-US.mp4"><code>en-US</code></a> · <a href="docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4"><code>pt-BR</code></a>, 1280×720@30fps).</sub>
</p>

- **Lossless 1080p Video (`auto/vid`):** Dual independent playheads (forward + reverse prefetch, `cancelled=0`), **`224.4 MB/s` cold (`2.88×` real-time)** / **`2,345 MB/s` warm**, **`1,120.1 MB/s`** aggregate across 6 concurrent clients (`misses=1`, single-flight).
- **16-bit RAW Media (`auto/r16`):** Parallel `RGB48` / `Bayer16` plane decode directly into zero-copy `Arc<Vec<u8>>` — **`599.9 MB/s` cold** / **`2,195.2 MB/s` warm**.
- **HTML Web Apps & HTTP `206`:** Serve `index.html` + live fMP4 video proxy (`286.1 fps`, `11.4×` real-time) directly from `.tipiti`; fair round-robin keeps light requests at **`p50 = 0.05 ms`** under heavy video flood.
- **Real-Time Logs (`auto/log`):** `cloud_logs.log` (`4.64 MB → 53.1 KB`, `98.85%` saved) streams at **`909.5 MB/s` cold / `2,087.4 MB/s` warm** with `4.4 MiB` peak buffer.

## Benchmarks (Apple M5, 10 cores — 100% SHA-256 parity)

Percentages show **Space Saved** (higher is better). Full methodology and provenance live in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

| Domain / File | Original | `zstd -T0 -3` | **`tipiti v1.6.0`** | Advantage vs Competitor |
|---|---:|---:|---:|---|
| Real Xiph.org Y4M suite (`v1.6.0` SIMD, `auto/vid`) | `518.40 MB` | — | **`228.78 MB` (`55.87%`)** | **`-5.58 MB` vs `FFV1 L3`** (`186–244 MB/s` enc, **`288–515 MB/s` ext**, **`243.1 MB/s`** NFSv3) |
| 1080p `I420` AVI (`--lossy streaming`, `lossy/vid`) | `373.30 MB` | — | **`7.54 MB` (`97.98%`)** | Cold NFSv3 mount: **`694.1 MB/s`** (`4.0×` vs ll) |
| `cinema_rgb16.tiff` / `half_rgba.exr` (`auto/img` / `bal`) | `4.72 / 6.30 MB` | — | **`1.95 / 1.08 MB`** ll · **`0.01 / 0.31 MB`** bal | **`57.7 / 54.0 dB`**, **alpha `0` diff** |
| `studio_24.{rf64,aiff,caf}` / `5.1 CAF` (`auto/aud`) | `2.88 / 8.64 MB` | — | **`0.14 / 0.26 MB` (`95.0 / 97.0%`)** | Broadband MDCT `bal`: **`76.02%` (`38.3 dB`)** |
| 24 real binaries (ARM64/Fat/`.dylib`/fonts, `auto/bin`) | `108.8 MB` | `43.09 MB` (`60.39%`) | **`38.76 MB` (`64.37%`)** | **`-4.33 MB` vs `zstd -3`** / **`-5.79 MB` vs `v1.2.0`** |
| Real Xiph.org video suite (3 `.avi` `I420` + 5.1, `auto/vid`) | `525.00 MB` | `360.99 MB` (`31.24%`) | **`225.31 MB` (`57.08%`)** | Beats **`FFV1 L3 + FLAC`** (`236.01 MB`, **`-10.69 MB` smaller**) |
| Cloud logs `cloud_logs.log` (40k lines, `auto/log`) | `4.64 MB` | `639.2 KB` (`86.21%`) | **`53.1 KB` (`98.85%`)** | **`12.04×` smaller** (`47.8×` single-block) |
| UUID/hex logs `backend_uuid.log` (`auto/tpl`) | `2.64 MB` | `896.7 KB` (`66.09%`) | **`648.9 KB` (`75.46%`)** | **`-247.8 KB` smaller** (+9.37 pp) |
| Binary structs `iot_telemetry.bin` (`auto/str`) | `2.40 MB` | `1.53 MB` (`36.11%`) | **`770.2 KB` (`67.91%`)** | **`1.99×` smaller** (+31.80 pp) |
| Audio `sample_24bit.wav` (`auto/pcm`) | `1.44 MB` | `6.39 KB` (`99.56%`) | **`2.97 KB` (`99.79%`)** | **`2.15×` smaller** |
| Real 5.1 cinema `BigBuckBunny-surround.wav` (`auto/pcm`) | `515.3 MB` | `386.8 MB` (`24.95%`) | **`246.3 MB` (`52.20%`)** | **`-140.5 MB` smaller** (FLAC: `55.12%`) |
| Hasselblad 16-bit `big_building.ppm` (`auto/r16`) | `234.3 MB` | `227.4 MB` (`2.94%`) | **`170.4 MB` (`27.30%`)** | Beats **`FFV1 L3`** (`26.22%`) & **`PNG16`** (`13.94%`) |
| Public `rgb16bit` suite (15 files, `imagecompression.info`) | `941.2 MB` | `828.8 MB` (`11.94%`) | **`661.3 MB` (`29.75%`)** | **`2.49×` more saved** (`200.8 MiB` RSS) |
| Structured NDJSON `telemetry.ndjson` (`zstd/col`) | `257.5 KB` | `40.2 KB` (`84.40%`) | **`8.1 KB` (`96.85%`)** | **`4.95×` smaller** |
| Kodak photo `kodim23_rgb16.ppm` (auto `P6`, MDL) | `2.36 MB` | `1.01 MB` (`57.37%`) | **`1.01 MB` (`57.35%`)** | Beats **`PNG16`** (`1.20 MB`) & **`FFV1 L3`** (`1.41 MB`) |
| Cinema RGB48 `cinema_rgb16.raw` (`auto/r16`) | `4.72 MB` | `4.55 MB` (`3.52%`) | **`1.95 MB` (`58.74%`)** | **`2.34×` smaller**, beats **`FFV1 L3`** (`2.01 MB`) |
| Sensor Bayer 14-bit `sensor_bayer14.raw` (`auto/r16`) | `6.29 MB` | `5.33 MB` (`15.25%`) | **`2.74 MB` (`56.46%`)** | **`1.95×` smaller** |
| Safetensors `BF16` (256 MiB, `auto/tns`) | `256.0 MiB` | `195.1 MiB` (`23.77%`) | **`175.8 MiB` (`31.34%`)** | **`-19.4 MiB` smaller** (+32% saved) |
| GGUF `glm-ocr` (`BF16`+`F16`+`F32`, `auto/tns`) | `2.07 GiB` | `1.60 GiB` (`22.51%`) | **`1.56 GiB` (`24.70%`)** | **`-46.4 MiB` smaller** |
| GGUF `embeddinggemma-300M-Q8_0.gguf` (`auto/tns`) | `318.1 MiB` | `298.7 MiB` (`6.09%`) | **`294.2 MiB` (`7.51%`)** | **`-4.5 MiB` smaller** (+ live `mount` OK) |
| GGUF `gpt-oss-20b-MXFP4.gguf` (`auto/tns`) | `11.28 GiB` | `10.68 GiB` (`5.33%`) | **`10.20 GiB` (`9.57%`)** | **`-489.4 MiB` smaller** (+80% saved) |

## Build, Test, and Usage

Requires Rust stable (`edition = "2024"`) and system `libzstd` (`brew install zstd` on macOS, `sudo apt-get install libzstd-dev` on Ubuntu/Debian).

```sh
cargo build --release     # builds target/release/tipiti
cargo test --workspace    # runs full unit and integration suite

./target/release/tipiti inspect model.gguf
./target/release/tipiti create archive.tipiti path/to/files [--disk-swap] [--raw-geom WxH:rgb16|bayer16|gray16] [--lossy near|high|balanced|streaming] [--quality 1..100] [--lossy-scope all|video|image|audio]
./target/release/tipiti list archive.tipiti
./target/release/tipiti verify archive.tipiti
./target/release/tipiti extract archive.tipiti -C out/ [entry...]
./target/release/tipiti mount archive.tipiti /tmp/my-mnt [--buffer-size auto|64M] [--cache-size 1G] [--workers 8] [--max-clients 64] [--serve-only]
./target/release/tipiti probe
```

## License

Source-Available Commercial & Non-Commercial Copyleft License (`LicenseRef-Tipiti-NC-MITNC-1.0`) — see [LICENSE](LICENSE):

- **Personal, independent professional (self-service), and research use:** free of charge for personal use, research, and self-service use in an independent professional's own practice (excluding delivering commercial services, consulting deployments, or reselling/supplying to commercial companies).
- **90-day internal non-production technical evaluation:** commercial entities (excluding Excluded Parties under Section 4) may read, compile, audit, and benchmark Tipiti internally on isolated test environments for up to 90 calendar days free of charge (strictly no production, customer traffic, or redistribution).
- **Non-commercial distribution inside another product:** allowed if the incorporating product is also released as open source under the same license.
- **Commercial use, royalties, and patent reservation:** commercial production, products, services, streaming/VOD/OTT/CDN/cloud storage/cold log archival/AI infrastructure, and commercial derivative works of the software require a separate prior written Commercial License (including applicable fees or royalties). All patent rights are expressly reserved. Contact: [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net).
- **MITNC-1.0 (`NO CLAUDE`) clause:** Section 4 excludes Anthropic, PBC, its Affiliates, and associated systems/models from accessing, copying, training on, evaluating on, or otherwise using the Work.
