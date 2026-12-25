# Tipiti v1.2.0 — Reproducible Benchmarks & Evidence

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
| `sample_24bit.wav` (440 Hz PCM) | `auto/pcm` | `1.44 MB` | `99.56%` | **`99.79%`** (`2.97 KB`) | `0.008s` / `0.004s` | OK | — |
| `embeddinggemma-300M-Q8_0.gguf` | `auto/tns` | `318.1 MiB` | `6.09%` | **`7.51%`** (`294.2 MiB`) | `0.671s` / `0.091s` | OK | **OK** |

*\*Because `kodim23_rgb16.ppm` was expanded from 8-bit PNG (repeating high/low bytes), Zero-Regret MDL automatically chose `zstd/raw` (`1.01 MB`), beating both 16-bit PNG (`1.20 MB` / `49.20%` saved) and `FFV1 L3` (`1.41 MB` / `40.43%` saved).*
*Note on `--max-output`:* `extract` enforces a `1G` default anti-zip-bomb guard; pass `--max-output 2G` (or `4G`) when extracting files/archives larger than `1 GiB`.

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

## 5. Public 16-bit Camera Photography (`imagecompression.info/test_images/rgb16bit.zip`)

Real high-resolution 16-bit camera images (including Hasselblad H3D II-39 and Leaf Aptus 65), verified with 100% SHA-256 round-trip parity:

| Photo / Bundle | Raw Size | Route | `zstd -T0 -3` | `PNG 16-bit` | `FFV1 L3` | **`tipiti v1.1.0`** | Create / Verify | Peak RSS |
|---|---:| :---: |---:|---:|---:|---:|---:|---:|
| `big_building.ppm` (Hasselblad) | `234.3 MB` | `auto/r16` | `2.94%` | `13.94%` | `26.22%` | **`27.30%`** (`170.4 MB`) | `59.7 / 587.7 MB/s` | `151.2 MiB` |
| `big_tree.ppm` (Leaf Aptus) | `166.2 MB` | `auto/r16` | `4.43%` | `12.20%` | `20.57%` | **`21.44%`** (`130.6 MB`) | `59.6 / 696.6 MB/s` | `151.0 MiB` |
| `leaves_iso_1600.ppm` | `36.1 MB` | `auto/r16` | `4.92%` | `11.47%` | `20.50%` | **`21.34%`** (`28.4 MB`) | `56.3 / 246.1 MB/s` | `154.6 MiB` |
| `flower_foveon.ppm` | `20.6 MB` | `auto/r16` | `19.60%` | `24.17%` | `39.00%` | **`41.16%`** (`12.1 MB`) | `61.4 / 123.3 MB/s` | `125.7 MiB` |
| `deer.ppm` | `64.1 MB` | `zstd/raw` | `16.85%` | `7.92%` | `10.97%` | **`16.80%`** (`53.3 MB`) | `49.7 / 1,525.2 MB/s` | `170.8 MiB` |
| `cathedral.ppm` | `36.1 MB` | `auto/r16` | `12.33%` | `16.08%` | `25.99%` | **`26.93%`** (`26.4 MB`) | `57.7 / 216.6 MB/s` | `152.8 MiB` |
| Full directory (15 files) | `941.2 MB` | `auto/r16` + `zstd/raw` | `11.94%` (`828.8 MB`) | — | — | **`29.75%`** (`661.3 MB`) | `62.9 / 622.7 MB/s` | `200.8 MiB` |

## 6. WAV/PCM Audio (`auto/pcm`) — Real Cinema 5.1 & Large Stress Tests

| Audio File | Raw Size | `zstd -T0 -3` | `FLAC` | **`tipiti v1.1.0`** | Create / Verify | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|
| `BigBuckBunny-surround.wav` (real 6-ch 24-bit, `596.5 s`) | `515.3 MB` | `24.95%` (`386.8 MB`) | **`55.12%`** (`231.3 MB`) | **`52.20%`** (`246.3 MB`) | `3.18 s` create | OK |
| `audio_250mb_stereo_24bit.wav` (2-ch 24-bit synthetic) | `262.1 MB` | `5.69%` | **`23.85%`** | **`21.65%`** (`205.3 MB`) | `211 / 1,701 MB/s` | `20.0 MiB` |
| `audio_1gb_51_24bit.wav` (6-ch 24-bit synthetic, `--max-output 2G`) | `1.05 GB` | `35.16%` | `36.82%` | **`48.64%`** (`539.2 MB`) | `165 / 2,130 MB/s` | `17.4 MiB` |

## 7. Generalized Text Templates (`auto/tpl`) & Binary Structs (`auto/str`)

| File / Domain | Route | Raw Size | `zstd -T0 -3` | `Tipiti v1.0.0` | **`tipiti v1.1.0`** | SHA-256 |
|---|---|---:|---:|---:|---:|---|
| `backend_uuid.log` (UUIDv4 + hex spans) | `auto/tpl` | `2.64 MB` | `66.09%` (`896.7 KB`) | `66.24%` (`892.5 KB`) | **`75.46%`** (`648.9 KB`) | OK |
| `orders_dump.sql` (quoted enums + UUIDs) | `auto/tpl` | `2.22 MB` | `72.40%` (`613.8 KB`) | `72.62%` (`608.8 KB`) | **`76.17%`** (`530.0 KB`) | OK |
| `iot_telemetry.bin` (64B hdr + 48B structs) | `auto/str` | `2.40 MB` | `36.11%` (`1.53 MB`) | `36.04%` (`1.54 MB`) | **`67.91%`** (`770.2 KB`) | OK |

## 8. Live Kernel VFS Mount (`tipiti mount`)

Verified directly through macOS 27.2.1 `/sbin/mount_nfs` over loopback `127.0.0.1` (`vers=3,tcp,ro`):
- `cloud_logs.log`, `cinema_rgb16.raw`, `kodim23_rgb16.ppm`, and `embeddinggemma-300M-Q8_0.gguf` all passed **100% SHA-256 match** read straight from the mounted virtual disk.
- Write attempts rejected with `Read-only file system` (`NFS3ERR_ROFS`).
- `SIGTERM` cleanly unmounted and stopped the loopback server (`exit code 0`).

## 9. Real Live-Action Broadcast Video (`auto/vid`) vs `FFV1 L3 + FLAC`

Real uncompressed `I420` `.avi` clips from **Xiph.org Derf's Collection** (`pedestrian_area_1080p25.y4m`, `ducks_take_off_420_720p50.y4m`, `720p50_shields_ter.y4m`) muxed with active **6-channel 24-bit 48 kHz** slices from mastered `BigBuckBunny-surround.flac`. Measured directly with the compiled Rust release binary (`target/release/tipiti`, `v1.2.0`, 10 CPU cores, `--no-dedup`). All 3 archives routed to `auto/vid` and passed **100% byte-exact SHA-256 `.avi` reconstruction** (`verify` + `extract --max-output 4G`).

| Real Video (`.avi` `I420` + 5.1 24-bit) | Original | `FFV1 L3 + FLAC` | **`Tipiti v1.2.0`** | Delta (Tipiti vs FFV1) | Encode / Decode |
| --- | ---: | ---: | ---: | --- | ---: |
| `pedestrian_area` (1080p, 60 fr) | `188.70 MB` (`188,700,510 B`) | `58.21 MB` (`69.15%` saved) | **`57.40 MB`** (`69.58%` saved) | **`-0.81 MB`** (`+0.43%`) | `23.42 / 46.06 MB/s` |
| `ducks_take_off` (720p, 120 fr) | `168.33 MB` (`168,334,710 B`) | `91.65 MB` (`45.55%` saved) | **`89.08 MB`** (`47.08%` saved) | **`-2.58 MB`** (`+1.53%`) | `39.31 / 30.47 MB/s` |
| `shields` (720p, 120 fr) | `167.97 MB` (`167,965,950 B`) | `86.15 MB` (`48.71%` saved) | **`78.84 MB`** (`53.06%` saved) | **`-7.30 MB`** (`+4.35%`) | `40.32 / 34.18 MB/s` |
| **Total (3 clips)** | **`525.00 MB`** (`525,001,170 B`) | **`236.01 MB`** (`55.05%` saved) | **`225.31 MB`** (`57.08%` saved) | **`-10.69 MB`** (`+2.04%`) | **`31.81 / 36.12 MB/s`** |

*(Reference: blind `zstd -T0 -3` compressed the same `525.00 MB` to `360.99 MB`, `31.24%` saved.)*

## 10. Real Executables, Shared Libraries, Fat Mach-O & Non-Executable Binaries (`auto/bin`)

Measured directly with the compiled Rust release binary (`target/release/tipiti`, `v1.3.0`, `--no-dedup`) across **24 real-world binaries + incompressible control** (`108,794,466 B` total: Rust/C/C++/Go ARM64 executables, ARM64 `.dylib` libraries, Universal Fat Mach-O binaries, `.rlib`, TrueType fonts, Tesseract OCR data, SQLite DB, and a 2 MiB deterministic pseudo-random control). All 24 archives passed `verify` and **100% SHA-256 `extract` parity**.

| Group (files) | Original | `zstd -3` | Tipiti `v1.2.0` | **`Tipiti v1.3.0`** | Delta vs `zstd -3` | Delta vs `v1.2.0` | CLI enc / dec |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| ARM64 executables (9) | `51,021,218 B` | `18,050,430 B` | `18,243,482 B` | **`16,354,645 B`** | **`-1,695,785 B` (`-9.4%`)** | **`-1,888,837 B` (`-10.4%`)** | `11.3 / 212.3 MB/s` |
| ARM64 `.dylib` libs (6) | `30,947,616 B` | `12,668,487 B` | `13,215,645 B` | **`11,320,416 B`** | **`-1,348,071 B` (`-10.6%`)** | **`-1,895,229 B` (`-14.3%`)** | `11.4 / 241.0 MB/s` |
| Fat Mach-O universal (3) | `9,112,960 B` | `3,781,551 B` | `4,574,608 B` | **`2,774,029 B`** | **`-1,007,522 B` (`-26.6%`)** | **`-1,800,579 B` (`-39.4%`)** | `10.9 / 189.1 MB/s` |
| Non-executable (5) | `15,615,520 B` | `6,496,246 B` | `6,423,199 B` | **`6,213,881 B`** | **`-282,365 B` (`-4.4%`)** | **`-209,318 B` (`-3.3%`)** | `12.5 / 112.3 MB/s` |
| Random control (1) | `2,097,152 B` | `2,097,210 B` | `2,097,418 B` | **`2,097,414 B`** | `+204 B` (`store/raw`) | `-4 B` | `163.8 / 207.6 MB/s` |
| **Total (24)** | **`108,794,466 B`** | **`43,093,924 B`** | **`44,554,352 B`** | **`38,760,385 B`** | **`-4,333,539 B` (`-10.1%`)** | **`-5,793,967 B` (`-13.0%`)** | **`11.7 / 192.2 MB/s`** |

Notable per-file wins (`Tipiti v1.3.0` vs `Tipiti v1.2.0` / `zstd -3`):
- `sqlite3_fat` (`6,534,336 B`): `3,641,592 B` (`v1.2.0`) / `3,089,146 B` (`zstd -3`) → **`2,124,883 B`** (`auto/bin`, **`-1,516,709 B`** vs `v1.2.0`, **`-964,263 B`** vs `zstd -3`).
- `libx265.dylib` (`7,476,432 B`): `2,122,137 B` (`v1.2.0` `auto/str` bug) / `1,652,857 B` (`zstd -3`) → **`1,161,877 B`** (`auto/bin`, **`-960,260 B`** vs `v1.2.0`).
- `cmake` (`14,081,864 B`): `4,224,186 B` (`v1.2.0`) / `4,140,801 B` (`zstd -3`) → **`3,543,135 B`** (`auto/bin`, **`-597,666 B`** vs `zstd -3`).
- `btop` (`1,244,152 B`): `502,156 B` (`v1.2.0`) / `500,897 B` (`zstd -3`) / `416,514 B` (`zstd -19`) → **`409,262 B`** (`auto/bin`, beats even `zstd -19`).
- `rg` (`6,589,088 B`): `1,926,997 B` (`v1.2.0`) / `1,882,543 B` (`zstd -3`) → **`1,699,730 B`** (`auto/bin`, **`-182,813 B`** vs `zstd -3`).
- `go` (`16,087,906 B`): `6,439,120 B` (`v1.2.0`) / `6,395,981 B` (`zstd -3`) → **`6,012,619 B`** (`auto/bin`, **`-383,362 B`** vs `zstd -3`).

## 11. High-Throughput Multi-Client Streaming Mount (`tipiti mount v1.4.0`)

Measured on Apple M5 (10 cores, 32 GiB RAM) over loopback NFSv3 TCP (`--serve-only`, `depth=16 × 1 MiB`) with **100% SHA-256 parity** and zero disk extraction. Animated architecture walkthrough: [`docs/assets/tipiti-v14-streaming-mount-en-US.mp4`](assets/tipiti-v14-streaming-mount-en-US.mp4) ([GIF preview](assets/tipiti-v14-streaming-mount-en-US.gif)) · Portuguese edition: [`docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4`](assets/tipiti-v14-streaming-mount-pt-BR.mp4).

### 11.1 `v1.3.0` vs `v1.4.0` Cold & Warm Streaming

| File (Route) | Original | Compressed | `v1.3.0` (64M, `d=1`) | `v1.3.0` (1G, `d=1`) | **`v1.4.0` (1G auto, `d=16`)** | Gain vs `v1.3.0` (1G) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `video_1080p.avi` (`auto/vid`, cold) | `373.30 MB` | `17.40 MB` *(bundle, 4.44%)* | `1.31 MB/s` *(10 MiB win)* | `96.13 MB/s` | **`220.21 MB/s`** *(sweep: `224.41`)* | **`2.29×`** (`168×` vs 64M) |
| `video_1080p.avi` (`auto/vid`, warm) | `373.30 MB` | idem | `1.41 MB/s` *(10 MiB win)* | `432.99 MB/s` | **`2,270.82 MB/s`** *(sweep: `2,344.90`)* | **`5.24×`** (`1,610×` vs 64M) |
| `cinema_rgb16.ppm` (`auto/r16`, cold) | `4.72 MB` | idem | `321.19 MB/s` | `312.02 MB/s` | **`599.86 MB/s`** *(7.9 ms)* | **`1.92×`** |
| `cinema_rgb16.ppm` (`auto/r16`, warm) | `4.72 MB` | idem | `1,378.28 MB/s` | `1,385.33 MB/s` | **`2,195.17 MB/s`** *(2.1 ms)* | **`1.58×`** |
| `cmake` (`auto/bin`, cold) | `14.08 MB` | idem | `420.38 MB/s` | `416.50 MB/s` | **`506.74 MB/s`** *(27.8 ms)* | **`1.22×`** |
| `cmake` (`auto/bin`, warm) | `14.08 MB` | idem | `1,178.11 MB/s` | `1,168.70 MB/s` | **`2,135.81 MB/s`** *(6.6 ms)* | **`1.83×`** |
| `cloud_logs.log` (`auto/log`, cold / warm) | `4.64 MB` | `53.1 KB` *(98.85% saved)* | — | — | **`909.50 / 2,087.42 MB/s`** *(5.1 / 2.2 ms)* | `peak_buf=4.4 MiB` |

*(224.41 MB/s cold equals **2.88× real-time** 1080p25 `I420` playback at `77.8 MB/s`. Live HTTP `206` bridge with `ffmpeg` proxy transcoding ran `/video_1080p.avi` at **`208.38 MB/s` cold / `1,426.45 MB/s` warm** and `/live_lossless.mp4` fMP4 at **`286.1 fps` (`11.4×` real-time)**.)*

### 11.2 Parameterized `--buffer-size` Sweep, Reverse Playback & Oversized Hot-Slot (`video_1080p.avi`)

| Mode / Configuration | Cold | Warm | Hits | Misses | Prefetched | Evictions | Peak Buffer |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `--buffer-size auto` *(cache 1 GiB)* | **`224.41 MB/s`** *(1,663.5 ms)* | **`2,344.90 MB/s`** *(159.2 ms)* | `690` (`95.8%`) | `1` | `3` | `0` | `356.0 MiB` |
| `--buffer-size 32M` *(cache 1 GiB)* | `119.42 MB/s` *(3,125.8 ms)* | `2,206.48 MB/s` *(169.2 ms)* | `680` (`94.4%`) | `4` | `0` | `0` | `356.0 MiB` |
| `--buffer-size 128M` *(cache 1 GiB)* | `218.37 MB/s` *(1,709.5 ms)* | `2,226.87 MB/s` *(167.6 ms)* | `687` (`95.4%`) | `1` | `3` | `0` | `356.0 MiB` |
| `--buffer-size 256M` *(cache 1 GiB)* | `212.98 MB/s` *(1,752.7 ms)* | `2,168.72 MB/s` *(172.1 ms)* | `690` (`95.8%`) | `1` | `3` | `0` | `356.0 MiB` |
| `--cache-size 256M --buffer-size 128M` | **`204.26 MB/s`** *(1,827.5 ms)* | — | `320` (`88.9%`) | `1` | `3` | **`2`** | **`178.0 MiB`** |
| Reverse (`GOP 3→2→1→0`, `256M`) | `[818.01, 750.68, 0.49, 0.37]` ms | — | `2` (`50.0%`) | `2` | `2` | `0` | `356.0 MiB` |
| Oversized GOP (`--cache-size 32M`, 10 MiB) | `13.42 MB/s` *(781.1 ms, `10.2×` vs `v1.3.0`)* | — | `9` (`90.0%`) | `1` | `0` | `0` | hot-slot |

### 11.3 Multi-Client Concurrency, Fairness & Resource Caps

| Scenario | Total Volume | Result | `VfsStats` Highlights |
| --- | ---: | --- | --- |
| 6 concurrent clients on same 1080p AVI | `2.24 GB` *(SHA-256 ok)* | **`1,120.12 MB/s`** aggregate *(1,847.5–1,853.0 ms/client)* | `hits=2,128 [98.5%]`, `misses=1`, `coalesced=31`, `streams=6`, `peak_inflight=267.0 MiB` |
| 2 opposite playheads on same AVI (`0→1` vs `3→2`) | `1.0 MiB` reads | fwd `[916.63, 0.14]` ms / rev `[977.37, 0.21]` ms | `streams=2`, **`cancelled=0`**, `misses=2`, `prefetched=2` |
| Fairness (*flooder* AVI vs light HTML+MP4) | 20 light reads | **`p50 = 0.05 ms`** *(19/20 in `0.04–0.47 ms`)* | `streams=4`, `decode_waits=1`, `hits=341 [89.7%]` |
| Tight cap (`256M` cache / `128M` buf / `4` workers) × 4 | `1.49 GB` *(SHA-256 ok)* | **`700.41 MB/s`** aggregate *(2,090.7–2,095.9 ms/client)* | **`peak_buf=178.0 MiB`**, **`peak_inflight=178.0 MiB`**, `misses=1`, `evictions=2` |
