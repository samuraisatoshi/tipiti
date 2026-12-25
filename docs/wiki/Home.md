# Tipiti v1.5.0 — Enterprise Evaluation Wiki

Welcome to the technical evaluation wiki for **Tipiti v1.5.0** — a content-aware compression container and zero-extraction read-only virtual disk (`tipiti mount` over loopback NFSv3), built in Rust with **zero external crates** (system `libzstd` + optional Apple Silicon Metal 4).

> **Language / Idioma:** **English (EN-US)** · [Português (PT-BR)](pt-BR/Home.md)

## Core Evaluation Document

- **[Enterprise Infrastructure Evaluation (EN-US)](Enterprise-Infrastructure-Evaluation.md)** — Full reproducible benchmarks against `ProRes 422 HQ`, `FFV1 L3`, `libx264`, `libx265 (HEVC)`, `SVT-AV1`, `VP9`, `FLAC`, `Opus`, `AAC`, `JPEG XL`, `PNG 16-bit`, `lz4`, `gzip`, `zstd (-1/-3/-19)`, `brotli`, `xz`, and `ZipNN` byte-2 baselines; parametric TCO models; `tipiti mount` architecture; formal verification (`tlc-rs`); 2-week PoC playbook; and commercial licensing terms.

## Reading Paths by Engineering Team

| Organization Profile | Primary Workloads to Evaluate | Jump to Section |
| --- | --- | --- |
| **Netflix / YouTube** (Video, IMF, Transcode Farms) | Uncompressed mezzanine video (`AVI`/`Y4M`/`MOV`/`MKV`), 16-bit RAW/VFX (`TIFF`/`DNG`/`DPX`/`OpenEXR`), zero-extraction transcode mount, CDN/edge logs | [Executive Fit Matrix](Enterprise-Infrastructure-Evaluation.md#1-executive-fit-matrix-where-tipiti-wins-vs-where-to-keep-existing-codecs) · [Track A](Enterprise-Infrastructure-Evaluation.md#31-track-a--mezzanine--delivery-video-netflix--youtube) · [Track C](Enterprise-Infrastructure-Evaluation.md#33-track-c--16-bit-raw--vfx-imagery-netflix-imf--studios) · [TCO: Video](Enterprise-Infrastructure-Evaluation.md#41-netflix--youtube--mezzanine-archive-transcode-farm-mount--edge-logs) |
| **Spotify** (Audio Masters, Stems, Observability) | 24-bit & **32-bit IEEE float** masters (`WAV`/`RF64`/`AIFF`/`AIFC`/`CAF`), 5.1 surround stems, broadband MDCT-1024 lossy, playback/service logs | [Track B](Enterprise-Infrastructure-Evaluation.md#32-track-b--master--streaming-audio-spotify) · [Track D](Enterprise-Infrastructure-Evaluation.md#34-track-d--cloud-logs-ndjson-uuid-logs--binary-structs-all-teams) · [TCO: Audio](Enterprise-Infrastructure-Evaluation.md#42-spotify--32-bit-float--24-bit-masters-stems--observability-logs) |
| **xAI** (Foundation Models, Clusters, Fleet) | `Safetensors BF16` / `GGUF` (`Q8_0`/`MXFP4`) checkpoints, GPU cluster logs, structured telemetry, ARM64/Fat Mach-O binary distribution | [Track D](Enterprise-Infrastructure-Evaluation.md#34-track-d--cloud-logs-ndjson-uuid-logs--binary-structs-all-teams) · [Track E](Enterprise-Infrastructure-Evaluation.md#35-track-e--ai-model-checkpoints-xai) · [TCO: AI](Enterprise-Infrastructure-Evaluation.md#43-xai--model-checkpoints-cluster-logs--binary-distribution) |
| **Cloud Drives** (`iCloud`, `OneDrive`, `GDrive`, `Dropbox`) | **Zero-extraction preview & playback** directly from resting `.tipiti` containers, mixed `HEIC`/`MP4` (`store/raw`) + `RAW`/`WAV 32f`/`SQL`, GPU dedup (`56 GB/s`) | [Fit Matrix](Enterprise-Infrastructure-Evaluation.md#1-executive-fit-matrix-where-tipiti-wins-vs-where-to-keep-existing-codecs) · [§4.4 Cloud Drives](Enterprise-Infrastructure-Evaluation.md#44-cloud-drives--consumerpro-storage-apple-icloud-microsoft-onedrive-google-drive-dropbox) |
| **Cold Log Archives** (`AWS`, `GCP`, `Azure`) | Compliance/SIEM log retention vs `gzip -6` / `zstd -3` (`14.3×` / `12.0×` smaller, `4.75×` faster ingest, zero-extraction `909 MB/s` audit mount) | [Track D](Enterprise-Infrastructure-Evaluation.md#34-track-d--cloud-logs-ndjson-uuid-logs--binary-structs-all-teams) · [§4.5 Cold Logs](Enterprise-Infrastructure-Evaluation.md#45-hyperscale-cold-logs--compliance-archives-aws-gcp-azure) |
| **Platform / SRE / Security** | Supply chain (zero external Rust crates), anti-zip-bomb guards, non-media lossless contract, Spock proof (`tlc-rs`), honest last-mile limits & middle-mile roadmap | [Architecture](Enterprise-Infrastructure-Evaluation.md#2-architecture--streaming-scale-tipiti-mount-nfsv3) · [Safety & Formal Specs](Enterprise-Infrastructure-Evaluation.md#5-safety-supply-chain--formal-verification) · [§5.1 Limits & Roadmap](Enterprise-Infrastructure-Evaluation.md#51-honest-last-mile-limitations--middle-mile-engineering-roadmap) · [2-Week PoC](Enterprise-Infrastructure-Evaluation.md#6-2-week-production-poc-playbook) · [Licensing](Enterprise-Infrastructure-Evaluation.md#7-commercial-licensing--enterprise-terms) |

## Repository References

- [Full Reproducible Benchmarks (`docs/BENCHMARKS.md`)](../BENCHMARKS.md)
- [Release Notes `v1.5.0`](../releases/v1.5.0.md)
- [License (`LICENSE` — MITNC-1.0 + Commercial Clause)](../../LICENSE)
- Commercial Licensing Contact: [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net)
- Animated Streaming Mount Architecture (`v1.4.0`): [EN-US MP4](../assets/tipiti-v14-streaming-mount-en-US.mp4) · [PT-BR MP4](../assets/tipiti-v14-streaming-mount-pt-BR.mp4)
- Storytelling Video (`v1.5.0`, Indie & Industry Segments): [EN-US MP4](../assets/tipiti-v15-storytelling-en-US.mp4) · [PT-BR MP4](../assets/tipiti-v15-storytelling-pt-BR.mp4)

*Note: This `docs/wiki/` directory is formatted in GitHub Wiki style and ready to mirror directly into `samuraisatoshi/tipiti.wiki.git` once the Wiki tab is initialized on GitHub.*
