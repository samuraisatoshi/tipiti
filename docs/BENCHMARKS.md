# Tipiti v1.6.0 — Reproducible Benchmarks & Evidence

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

## 12. Broad Media Format Coverage & Opt-In Lossy Streaming (`v1.5.0`)

Lossless (`SHA-256` bit-exact) remains the default everywhere. Opt-in `--lossy near|high|balanced|streaming`, `--quality 1..100`, and `--lossy-scope all|video|image|audio` apply strictly to uncompressed media — **never** to logs, NDJSON, structs, binaries, or AI tensors (`protected=N`). Alpha channels in RGBA images (including IEEE-754 32-bit float OpenEXR alpha) remain **100% lossless** in every mode.

### 12.1 Broad Video Formats (`AVI`, `Y4M`, `MOV`, `MKV`) & Live Streaming Mount

**Real Xiph.org 3-clip broadcast suite** (`518.40 MB` pure `I420`: `pedestrian_area` 1080p 60f, `ducks_take_off` 720p 120f, `shields` 720p 120f — `enc == dec` zero drift):

| Preset / Reference | Original | Compressed | Space Saved | PSNR (Y / UV) | SSIM (Y) | Throughput (enc / dec) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tipiti `near` (`q92`, HEVC-`T8` DCT) | `518.40 MB` | `165.94 MB` | `67.99%` | `49.03 / 47.26 dB` | `0.99608` | `60.5 / 390.7 MB/s` *(8c)* |
| Tipiti `high` (`q82`, HEVC-`T8` DCT) | `518.40 MB` | `109.80 MB` | `78.82%` | `44.31 / 43.96 dB` | `0.98913` | `62.4 / 414.7 MB/s` *(8c)* |
| Tipiti `balanced` (`q68`, HEVC-`T8` DCT) | `518.40 MB` | `62.54 MB` | `87.94%` | `40.50 / 41.39 dB` | `0.97609` | `56.2 / 347.5 MB/s` *(8c)* |
| Tipiti `streaming` (`q52`, HEVC-`T8` DCT) | `518.40 MB` | `36.17 MB` | `93.02%` | `38.04 / 39.50 dB` | `0.96188` | `65.3 / 516.5 MB/s` *(8c)* |
| `libx264 fast CRF 18` *(ref)* | `518.40 MB` | `16.88 MB` | `96.74%` | `37.60 dB` | — | `142.7 / 903.7 MB/s` |
| `libx264 fast CRF 23` *(ref)* | `518.40 MB` | `6.59 MB` | `98.73%` | `35.36 dB` | — | `145.4 / 1,163.2 MB/s` |
| `libx264 fast CRF 28` *(ref)* | `518.40 MB` | `3.16 MB` | `99.39%` | `32.96 dB` | — | `171.1 / 1,455.8 MB/s` |

**Multi-format `tipiti` CLI + live loopback NFSv3 mount (`depth=16 × 1 MiB`):**

| File / Format | Original | Lossless (`auto/vid` / MDL) | Opt-In Lossy (`lossy/vid`) | Delta / Mount Cold Throughput |
| --- | ---: | ---: | ---: | --- |
| `video_1080p.avi` (120f `I420`) | `373.30 MB` | `11.91 MB` (`96.81%`, `42.9/224.0 MB/s`) | `bal`: `10.39 MB` (`97.22%`, `236.1/1,644.4 MB/s`) · `str`: **`7.54 MB` (`97.98%`)** | Cold mount: `172.9` → **`694.1 MB/s` (`4.0×` faster)** |
| `sample.y4m` (30f `420`) | `93.31 MB` | `2.90 MB` (`96.89%`, `18.6/104.2 MB/s`) | `bal`: `2.45 MB` (`97.37%`, `61.6/504.1 MB/s`) | `-0.45 MB`, `4.8×` faster verify |
| `sample_422p10.y4m` (30f 10-bit) | `248.83 MB` | `8.02 MB` (`96.78%`, `569.0/1,650.4 MB/s`) | `bal`: `2.67 MB` (`98.93%`, `193.4/1,653.9 MB/s`) | **`-5.35 MB` (`3.0×` smaller)** |
| `sample_v210.mov` (30f 10-bit) | `165.89 MB` | `6.71 MB` (`95.96%`, `zstd/raw` MDL) | `bal`: `2.69 MB` (`98.38%`, `105.9/691.7 MB/s`) | **`-4.02 MB` (`2.5×` smaller)** |
| `sample_raw.mkv` (30f `I420`) | `93.31 MB` | `2.90 MB` (`96.89%`, `17.6/97.4 MB/s`) | `bal`: `2.46 MB` (`97.37%`, `55.3/518.2 MB/s`) | `-0.44 MB`, `5.3×` faster verify |

### 12.2 Broad Image Formats (`PPM`/`PGM`, `BMP`, `TGA`, `TIFF`, `DNG`, `DPX`, `OpenEXR`, `.raw`) — Alpha Always Lossless

Real-corpus `cinema_rgb16.raw` (`1024×768` RGB48) and `sensor_bayer14.raw` (`2048×1536` 14-bit Bayer), including real `ffmpeg`-encoded `TIFF` and 10-bit `DPX`. Every lossless file passed **100% SHA-256 parity**; every RGBA format had **`0` mismatched alpha bytes** in lossy mode.

| File / Format | Original | Lossless (`SHA-256` OK) | `--lossy balanced` (`q68`) | RGB PSNR | Alpha Diff |
| --- | ---: | ---: | ---: | ---: | ---: |
| `cinema_rgb8.ppm` (`P6` 8-bit) | `2.36 MB` | `0.37 MB` (`84.15%`, `auto/img`) | `0.01 MB` (`99.48%`, `lossy/img`) | `52.53 dB` | — |
| `cinema_rgb16.ppm` (`P6` 16-bit) | `4.72 MB` | `1.95 MB` (`58.74%`, `auto/r16`) | `0.01 MB` (`99.84%`, `lossy/img`) | `57.65 dB` | — |
| `cinema_rgb24.bmp` (24-bit) | `2.36 MB` | `0.37 MB` (`84.15%`, `auto/img`) | `0.01 MB` (`99.47%`, `lossy/img`) | `52.53 dB` | — |
| `cinema_rgba32.bmp` (32-bit BGRA) | `3.15 MB` | `0.38 MB` (`88.02%`, `auto/img`) | `0.02 MB` (`99.51%`, `lossy/img`) | `52.53 dB` | **`0`** |
| `cinema_rgba32.tga` (32-bit + v2 ftr) | `3.15 MB` | `0.38 MB` (`88.02%`, `auto/img`) | `0.02 MB` (`99.51%`, `lossy/img`) | `52.53 dB` | **`0`** |
| `cinema_rgb16.tiff` (`ffmpeg` raw) | `4.72 MB` | `1.95 MB` (`58.75%`, `auto/img`) | `0.01 MB` (`99.80%`, `lossy/img`) | `57.67 dB` | — |
| `cinema_rgba8.tiff` (8-bit RGBA) | `3.15 MB` | `0.38 MB` (`88.02%`, `auto/img`) | `0.02 MB` (`99.51%`, `lossy/img`) | `52.53 dB` | **`0`** |
| `sensor_bayer14.dng` (TIFF-EP CFA) | `6.29 MB` | `2.74 MB` (`56.45%`, `auto/img`) | `0.01 MB` (`99.84%`, `lossy/img`) | `45.02 dB` | — |
| `cinema_10bit.dpx` (`ffmpeg` 10-bit) | `3.15 MB` | `0.48 MB` (`84.70%`, `auto/img`) | `0.01 MB` (`99.74%`, `lossy/img`) | `57.01 dB` | — |
| `cinema_half_rgba.exr` (`HALF` RGBA) | `6.30 MB` | `1.08 MB` (`82.88%`, `auto/img`) | `0.31 MB` (`95.13%`, `lossy/img`)* | `54.04 dB` | **`0`** |
| `cinema_float_rgb.exr` (`FLOAT` RGB) | `9.45 MB` | `3.19 MB` (`66.22%`, `auto/img`) | `0.01 MB` (`99.88%`, `lossy/img`) | `54.06 dB` | — |
| `cinema_rgb16.raw` (`--raw-geom`) | `4.72 MB` | `1.95 MB` (`58.74%`, `auto/r16`) | `0.01 MB` (`99.84%`, `lossy/img`) | `57.65 dB` | — |

*\*`cinema_half_rgba.exr` gradient alpha is preserved lossless (~0.29 MB of 0.31 MB). Preset ladders: `cinema_rgb16.tiff` (`near` `0.39%` / `65.93 dB`, `bal` `0.20%` / `57.67 dB`, `str` `0.19%` / `52.89 dB`); `cinema_half_rgba.exr` (`near` `5.06%` / `61.21 dB`, `bal` `4.87%` / `54.04 dB`, `str` `4.85%` / `50.34 dB`). Live 5-image NFSv3 mount (`23.61 MB`): lossless `6.63 MB` (`268.5 MB/s`) vs balanced `0.35 MB` (`268.1 MB/s`), 100% SHA-256 OK.*

### 12.3 Broad Audio Formats (`WAV`, `RF64`, `AIFF`, `AIFC`, `CAF`) — Lossless LPC/Float vs Opt-In MDCT-1024

| File / Format (48 kHz) | Original | Lossless (`auto/pcm` / `auto/aud`) | `--lossy balanced` (`q68`) | SNR (`bal`) | Enc / Ver (lossless) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `studio_16.wav` (2ch 16-bit) | `1.92 MB` | `0.07 MB` (`96.51%`, `auto/pcm`) | `0.59 MB` (`69.25%`) | `38.55 dB` | `99.1 / 136.2 MB/s` |
| `studio_24.wav` (2ch 24-bit) | `2.88 MB` | `0.22 MB` (`92.49%`, `auto/pcm`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `157.5 / 278.4 MB/s` |
| `studio_32f.wav` (2ch float32) | `3.84 MB` | `0.25 MB` (`93.57%`, `auto/aud`) | `0.38 MB` (`90.05%`) | `38.55 dB` | `378.6 / 439.6 MB/s` |
| `studio_24.rf64` (2ch 24-bit) | `2.88 MB` | `0.14 MB` (`94.97%`, `auto/aud`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `232.2 / 282.5 MB/s` |
| `studio_24.aiff` (2ch 24-bit BE) | `2.88 MB` | `0.14 MB` (`94.97%`, `auto/aud`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `197.5 / 212.1 MB/s` |
| `studio_32f.aifc` (2ch `fl32`) | `3.84 MB` | `0.25 MB` (`93.57%`, `auto/aud`) | `0.38 MB` (`90.05%`) | `38.55 dB` | `391.9 / 443.1 MB/s` |
| `studio_24.caf` (2ch 24-bit) | `2.88 MB` | `0.14 MB` (`94.97%`, `auto/aud`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `209.4 / 238.3 MB/s` |
| `surround51_24.caf` (6ch 5.1) | `8.64 MB` | `0.26 MB` (`96.99%`, `auto/aud`) | `0.64 MB` (`92.56%`) | `38.87 dB` | `387.4 / 570.6 MB/s` |
| `sample_24bit.wav` (pure sine) | `1.44 MB` | `0.003 MB` (`99.79%`, `auto/pcm`) | `0.06 MB` (`95.96%`) | `38.84 dB` | `116.7 / 133.7 MB/s` |
| `broadband_24.wav` *(pink + tones)* | `2.88 MB` | `2.08 MB` (`27.68%`, `zstd -3`: `1.15%`) | **`0.69 MB` (`76.02%`)** | **`38.27 dB`** | — |

*`broadband_24.wav` MDCT-1024 preset ladder: `near` (`q92`) `1.12 MB` (`61.26%` saved, **`53.54 dB`**), `high` (`q82`) `0.89 MB` (`69.20%`, **`45.65 dB`**), `balanced` (`q68`) `0.69 MB` (`76.02%`, **`38.27 dB`**), `streaming` (`q52`) `0.43 MB` (`85.05%`, **`31.19 dB`**). On clean harmonic stems, lossless LPC (`3–7.5%`, `0.21%`) already outperforms fixed-band MDCT, so lossless remains recommended for clean stems while MDCT targets broadband/noisy/foley tracks. Live 5-track studio NFSv3 mount (`21.12 MB`): lossless `1.01 MB` (`363.6 MB/s`) vs balanced `2.16 MB` (`225.4 MB/s`).*

### 12.4 Non-Media Lossless Protection Contract

- Verified by `crates/tipiti-cli/tests/lossy_contract.rs`: logs, NDJSON, text/code, binary structs, executables, and AI tensors are **never** altered even under `--lossy streaming` (`protected=N` reported on `create`).
- Pre-compressed formats (`MP4`/`H.264`/`HEVC`/`AV1`, `PNG`, `JPEG`, `WebP`, `FLAC`, `MP3`, `OGG`, A-law WAV, RLE TGA/DPX, compressed TIFF/EXR) stay `store/raw` or `zstd/raw`.

## 13. v1.6.0 — SIMD & Slice-Parallel Lossless Video (Real Xiph.org Suite)

Architecture verified with Spock formal spec (`lab/specs/TipitiVideoV6.tla`, `tlc-rs 0.3.0`: `9,952` states generated, `3,648` distinct, depth `17`, `0` errors across all 7 invariants). Zero new external Rust crates. Implemented via `video_simd.rs` (NEON/SSE2 border-padded half-pel ME/MC, single-plane `PaddedRef` on decode), `video_jls.rs` (64-bit Golomb-Rice LOCO-I), `video_v6.rs` (4-slice `TAG_V6_INTRA=7` + per-MB hybrid `TAG_V6_INTER=8` with zero-ME chroma reuse), and `extract_par.rs` (bounded-RAM parallel `tipiti extract`), keeping 100% backward compatibility with `v1.2–v1.5` `VID1`/`VID2` H5 archives.

Measured on **Apple M5** (10 cores: 4P+6E) using `target/release/tipiti` `1.6.0` vs `ffmpeg -c:v ffv1 -level 3 -g 1` and `Tipiti v1.5.0`:

| File | Original | `FFV1 L3` | `Tipiti v1.5.0` | **`Tipiti v1.6.0`** | Delta vs `FFV1 L3` | Enc MB/s | Extract MB/s | Verify MB/s | SHA-256 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| `ducks_720p50.y4m` (120fr) | `165.89 MB` | `91.10 MB` (`186.3 / 223.1 MB/s`) | `87.95 MB` (`18.2 / 21.3 MB/s`) | **`90.80 MB`** (`45.26%`) | **`-0.29 MB`** | **`186.1`** | **`514.6`** (`2.31×` FFV1) | **`527.3`** | OK |
| `shields_720p50.y4m` (120fr) | `165.89 MB` | `85.72 MB` (`198.9 / 275.0 MB/s`) | `77.88 MB` (`22.9 / 24.4 MB/s`) | **`79.80 MB`** (`51.89%`) | **`-5.91 MB`** | **`244.4`** (`1.23×` FFV1) | **`288.3`** (`1.05×` FFV1) | **`329.6`** | OK |
| `pedestrian_1080p25.y4m` (60fr) | `186.62 MB` | `57.56 MB` (`307.9 / 341.2 MB/s`) | `56.44 MB` (`13.1 / 31.7 MB/s`) | **`58.18 MB`** (`68.83%`) | `+0.62 MB` | **`211.4`** | **`329.3`** | **`300.9`** | OK |
| **Total (3 Y4M clips)** | **`518.40 MB`** | **`234.38 MB`** | **`222.27 MB`** | **`228.78 MB`** (`55.87%`) | **`-5.58 MB`** | **`10×–16×` vs v1.5** | **`10×–24×` vs v1.5** | **`~7.0×` vs v1.5** | **100% OK** |
| `ducks_720p50.avi` (`VID1`) | `165.90 MB` | — | — | **`90.81 MB`** (`45.26%`) | — | `185.2` | `265.7` | `282.5` | OK |

- **Live TCP NFSv3 cold-stream (`tipiti mount --serve-only`, `127.0.0.1:49161`):** `ducks_720p50.y4m` (`165.89 MB`) streamed in **`0.682 s` (`243.1 MB/s`, `sha256_ok=true`, `97.6%` cache hit, `peak_inflight=79.1 MiB`)** — faster than `FFV1 L3` software decode (`223.1 MB/s`) and **`6.5×`** faster than `v1.5.0` cold mount (`37.4 MB/s`).
- **Metal 4 GPU vs NEON CPU ME micro-benchmark (9 pairs `ducks_720p50`):** 1-core NEON diamond + precomputed `vrhaddq_u8` half-pel ran in **`8.38 ms` (`0.93 ms/pair`)** vs Apple M5 Metal 4 full `17×17` search `9.96 ms` (`1.11 ms/pair`, `0` mismatches), confirming CPU SIMD as the optimal zero-overhead default for 720p/1080p.
- **Backward compatibility:** Verified `verify` + SHA-256 `extract` on `v1.4.0`/`v1.5.0` archives (`ducks_lossless.tipiti`, `ducks_balanced.tipiti`, `stream_demo.tipiti`).

## 14. Linux ARM64 (Raspberry Pi 4) Public Corpus Benchmark (`v1.6.0`)

Executed on **Raspberry Pi 4 Model B Rev 1.5** (`Linux aarch64`, 4× Cortex-A72 cores, `7,819 MiB` RAM, Debian GNU/Linux `6.18.60+rpt-rpi-v8`, `rustc 1.100.1`) via `./benchmarks/run.sh --profile rpi4 --threads 1,4 --strict-tools` (`--no-dedup`, `--page-size 64M`). Full reproduction instructions live in [benchmarks/README.md](../benchmarks/README.md) and [benchmarks/run.sh](../benchmarks/run.sh). All **65/65 runs passed byte-exact `SHA-256` verification**.

| Public Corpus | Original | `zstd -3` | `zstd -19` | `xz -6` (4T) | **`tipiti v1.6.0`** | Tipiti Enc / Dec (1T · 4T) | Tipiti Max RSS (1T · 4T) | Notes |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | --- |
| `loghub_openssh` (Zenodo SSH logs) | `70.02 MB` | `4.88 MB` (`93.03%`) | `2.86 MB` (`95.92%`) | `3.30 MB` (`95.29%`) | **`2.91 MB` (`95.84%`)** | `22.0 / 101.3` · `49.2 / 170.9 MB/s` | `138.1 / 6.1` · `144.0 / 12.9 MiB` | Beats `xz -6` (`-0.39 MB`) & `zstd -3` (`-1.97 MB`); **`123×` faster enc** than `zstd -19` at 4T (`0.4 MB/s`) and `2.2×` lower RSS (`144` vs `319 MiB`) |
| `smollm2_bf16` (Safetensors `BF16`) | `256.60 MB` | `200.70 MB` (`21.78%`) | `194.35 MB` (`24.26%`) | `182.28 MB` (`28.96%`) | **`180.77 MB` (`29.55%`)** | `35.2 / 89.4` · `28.9 / 133.9 MB/s` | `70.6 / 5.5` · `122.9 / 13.7 MiB` | **#1 smallest across all 7 tools**, **`50×` faster enc** than `xz -6` at 1T (`0.7 MB/s`), `4.7×` lower RSS at 4T (`122.9` vs `572.4 MiB`) |
| `parakeet_mxfp4` (GGUF `MXFP4`) | `356.35 MB` | `341.44 MB` (`4.19%`) | `341.06 MB` (`4.29%`) | `343.00 MB` (`3.75%`) | **`334.27 MB` (`6.20%`)** | `60.9 / 63.5` · `80.2 / 92.0 MB/s` | `72.3 / 6.0` · `138.5 / 14.4 MiB` | **#1 smallest by `-6.37 MB`**, and **faster enc than `zstd -3`** at both 1T (`44.7 MB/s`) and 4T (`64.2 MB/s`) |
| `silesia` (generic Zero-Regret) | `202.14 MB` | `63.15 MB` (`68.76%`) | `50.39 MB` (`75.07%`) | `47.20 MB` (`76.65%`) | **`63.10 MB` (`68.78%`)** | `16.1 / 127.8` · `18.2 / 165.8 MB/s` | `142.1 / 5.5` · `208.8 / 12.6 MiB` | Beats `zstd -3` with zero bloat |
| `gharchive_ndjson` (64 MiB slice) | `63.98 MB` | **`5.74 MB` (`91.03%`)** | `3.82 MB` (`94.03%`) | `3.96 MB` (`93.82%`) | `6.62 MB` (`89.65%`) | `57.2 / 190.2` · `56.8 / 216.7 MB/s` | `136.1 / 4.1` · `138.8 / 7.9 MiB` | Deeply nested JSON falls back to 1 MiB blocks (`+0.88 MB` vs `zstd -3` streaming) — tracked for nested-key columnar support |

*Locale fix:* `export LC_ALL=C` and `export LC_NUMERIC=C` were added to `benchmarks/run.sh` after this run so `awk` emits decimal dots (`.`) inside JSON output even on non-English locales (`pt_BR.UTF-8`).
