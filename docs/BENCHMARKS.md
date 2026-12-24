# Tipiti v1.0.0 — Reproducible Benchmarks & Evidence

All measurements ran on **Apple M5** (10 CPU cores, 10 GPU cores Metal 4, 32 GiB unified memory, macOS 27.2.1, `rustc 1.100.1`, `libzstd 1.5.7`, `ffmpeg 8.1.2`).
Every compressed archive passed **100% byte-exact SHA-256 round-trip parity**. Percentages show **Space Saved** (higher is better).

## 1. Full Multi-Domain & Multimedia Matrix (`tipiti` CLI + Live `tipiti mount`)

Source provenance:
- `cloud_logs.log` (40,000 mixed Nginx/microservice/syslog lines) and `telemetry.ndjson` (1,500 structured rows): local corpora.
- `kodim23.png`: public-domain Kodak Lossless True Color photo (`http://r0k.us/graphics/kodak/kodak/kodim23.png`).
- `kodim23_rgb16.ppm`: `kodim23.png` expanded to 16-bit big-endian `P6` (`rgb48be`) via `ffmpeg`, plus `PNG 16-bit` and `FFV1 level 3` references.
- `cinema_rgb16.raw` (`1024×768` true 16-bit RGB48) and `sensor_bayer14.raw` (`2048×1536` 14-bit RGGB Bayer): local RAW corpora.
- `sample_1080p.mp4` (`1920×1080` 30fps H.264) and `sample_24bit.wav` (`48 kHz` stereo 24-bit PCM sine wave): generated with `ffmpeg`.
- `embeddinggemma-300M-Q8_0.gguf`, Safetensors blobs, `glm-ocr`, and `gpt-oss-20b-MXFP4.gguf`: real local AI models (read-only).

| File / Domain | Tipiti Route | Raw Size | `zstd -T0 -3` Saved | **`tipiti` Saved** (Final Size) | Create / Verify | SHA-256 | Live `mount` |
|---|---|---:|---:|---:|---:|---|---|
| `cloud_logs.log` (40k lines) | `auto/log` | `4.64 MB` | `86.21%` | **`98.85%`** (`53.1 KB`) | `0.013s` / `0.007s` | OK | **OK** |
| `telemetry.ndjson` (1.5k rows) | `zstd/col` | `257.5 KB` | `84.40%` | **`96.85%`** (`8.1 KB`) | `0.006s` / `0.005s` | OK | — |
| `kodim23_rgb16.ppm` (Kodak `P6`)* | `zstd/raw` (MDL) | `2.36 MB` | `57.37%` | **`57.35%`** (`1.01 MB`) | `0.034s` / `0.006s` | OK | **OK** |
| `cinema_rgb16.raw` (true RGB48) | `auto/r16` | `4.72 MB` | `3.52%` | **`58.74%`** (`1.95 MB`) | `0.047s` / `0.015s` | OK | **OK** |
| `sensor_bayer14.raw` (14-bit RGGB) | `auto/r16` | `6.29 MB` | `15.25%` | **`56.46%`** (`2.74 MB`) | `0.053s` / `0.029s` | OK | — |
| `kodim23.png` (pre-compressed) | `store/raw` | `557.6 KB` | `-0.01%` | **`-0.04%`** (`557.8 KB`) | `0.005s` / `0.004s` | OK | — |
| `sample_1080p.mp4` (H.264) | `store/raw` | `1.71 MB` | `0.03%` | **`-0.02%`** (`1.71 MB`) | `0.006s` / `0.004s` | OK | — |
| `sample_24bit.wav` (440 Hz PCM)** | `store/raw` | `1.44 MB` | `99.56%` | **`-0.02%`** (`1.44 MB`) | `0.005s` / `0.004s` | OK | — |
| `embeddinggemma-300M-Q8_0.gguf` | `auto/tns` | `318.1 MiB` | `6.09%` | **`7.51%`** (`294.2 MiB`) | `0.671s` / `0.091s` | OK | **OK** |

*\*Because `kodim23_rgb16.ppm` was expanded from 8-bit PNG (repeating high/low bytes), Zero-Regret MDL automatically chose `zstd/raw` (`1.01 MB`), beating both 16-bit PNG (`1.20 MB` / `49.20%` saved) and `FFV1 L3` (`1.41 MB` / `40.43%` saved).*
*\*\*Known `v1.0.0` limitation:* the 4 KiB byte-level entropy probe (`> 7.85 bpb`) misclassified the pure 24-bit periodic sine wave as incompressible and bypassed `zstd`. Adding a dedicated `PCM_24` audio codec and multi-stride periodicity check is planned for `v1.1.0`.

## 2. True 16-bit RAW Media vs Industry Lossless Codecs

| Dataset | Raw Size | `zstd -T0 -3` | `PNG 16-bit` | `FFV1 level 3` | **`tipiti v1.0.0`** |
|---|---:|---:|---:|---:|---:|
| `cinema_rgb16.raw` (`1024×768` RGB48) | `4.72 MB` | `4.55 MB` (`3.52%`) | `3.05 MB` (`35.37%`) | `2.01 MB` (`57.36%`) | **`1.95 MB` (`58.74%`)** |
| `kodim23_rgb16.ppm` (Kodak `P6` 16-bit) | `2.36 MB` | `1.01 MB` (`57.37%`) | `1.20 MB` (`49.20%`) | `1.41 MB` (`40.43%`) | **`1.01 MB` (`57.35%`)** |

## 3. Real Local LLM Model Suite (Read-Only, `tarl` / `tipiti` Auto-Codec)

| Model / Blob | Detected Format | Raw Size | `zstd -T0 -3` Saved | **`tipiti` Saved** | Extra Savings vs `zstd -3` |
|---|---|---:|---:|---:|---:|
| Ollama `sha256-a2783e01...` | Safetensors `BF16` | `50.6 MiB` | `21.34%` | **`29.78%`** (`35.5 MiB`) | **`-4.28 MiB`** |
| Ollama `sha256-75cbbf43...` | Safetensors `BF16` | `256.0 MiB` | `23.77%` | **`31.34%`** (`175.8 MiB`) | **`-19.38 MiB`** |
| Ollama `sha256-fc910f95...` | Safetensors MLX `NVFP4` | `31.6 MiB` | `5.23%` | **`5.26%`** (`30.0 MiB`) | `-0.01 MiB` (zero bloat) |
| Ollama `glm-ocr` | GGUF v3 (`BF16`+`F16`+`F32`) | `2.07 GiB` | `22.51%` | **`24.70%`** (`1.56 GiB`) | **`-46.42 MiB`** |
| `embeddinggemma-300M-Q8_0.gguf` | GGUF v3 (`Q8_0`+`F32`) | `318.1 MiB` | `6.09%` | **`7.51%`** (`294.2 MiB`) | **`-4.52 MiB`** |
| `gpt-oss-20b-MXFP4.gguf` | GGUF v3 (`MXFP4`+`Q8_0`+`F32`) | `11.28 GiB` | `5.33%` | **`9.57%`** (`10.20 GiB`) | **`-489.43 MiB`** |

## 4. Hardware Auto-Probe (`tipiti probe`)

- **CPU:** 10 cores (Apple M5) — `12.08 GB/s` peak multi-core `zstd -3` block throughput.
- **GPU (Metal 4 zero-copy unified memory):** 64 MiB dedup fingerprinting at **`56.05 GB/s`** (`1.12 ms` vs `9.10 ms` 10-core CPU, `parity_ok=true`).
- **Single-block cloud log record (`log_template.rs` unit test):** `4,635,819 B` → **`13,376 B`** (`99.71%` saved, `47.8×` smaller than `zstd -3`) via per-column zero-pad width promotion (`\x01P`).

## 5. Live Kernel VFS Mount (`tipiti mount`)

Verified directly through macOS 27.2.1 `/sbin/mount_nfs` over loopback `127.0.0.1` (`vers=3,tcp,ro`):
- `cloud_logs.log`, `cinema_rgb16.raw`, `kodim23_rgb16.ppm`, and `embeddinggemma-300M-Q8_0.gguf` all passed **100% SHA-256 match** read straight from the mounted virtual disk.
- Write attempts rejected with `Read-only file system` (`NFS3ERR_ROFS`).
- `SIGTERM` cleanly unmounted and stopped the loopback server (`exit code 0`).
