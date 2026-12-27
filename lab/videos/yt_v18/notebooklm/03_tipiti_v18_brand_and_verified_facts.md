# Tipiti v1.8.0 — Brand Guidelines & Truth-Audited Facts Sheet (v2)

Every claim below has been directly verified against source code, benchmarks, and CI in `samuraisatoshi/tipiti` (`v1.8.0`).

---

## 1. Brand Identity (`docs/BRAND_GUIDELINES.md`)
- **Name:** **Tipiti** (*tepytí*, Old Tupi — woven cylindrical Amazonian cassava press).
- **Palette:** Canvas `#0A1424`, Header `#0D182B`, Card `#0E1B31`, Panel `#13233E`, Borders `#1E2E4A`/`#1E3354`, Ink `#F8FAFC`/`#CBD5E1`/`#94A3B8`, Accents `#1B3B6F` · `#0EA5E9` · `#10B981` · `#F5B041` · `#FDE68A` · `#F472B6` · `#E11D48`.
- **Ribbon:** `30% #1B3B6F · 20% #0EA5E9 · 18% #10B981 · 15% #F5B041 · 9% #F472B6 · 8% #E11D48`.

## 2. Verified Facts & Important Truth-Audit Distinctions
- **Shannon Entropy Thresholds (verified in source):**
  - Generic 4 KiB probe bypass: `ENTROPY_STORE_THRESHOLD = 7.75` bpb (`crates/tipiti-core/src/router.rs:4`).
  - Tensor/plane bypass: `PLANE_ENTROPY_STORE_THRESHOLD = 7.85` bpb (`crates/tipiti-core/src/tensor_codec.rs:6`).
- **Integrity Commands (accurate distinction):**
  - `tipiti verify <archive>` verifies **`CRC32C` header/footer + per-block `XXH64`** (`crates/tipiti-cli/src/args.rs:23`).
  - `SHA-256` is used for `--config-sha256`, `tipiti help --manifest`, and round-trip benchmark parity verification.
- **Mount Architecture (accurate distinction):**
  - `tipiti mount` exposes a **read-only loopback NFSv3 virtual volume** (no kernel extensions).
  - HTTP `206` byte-range video streaming is delivered by thin HTTP bridges reading from the loopback NFSv3 mount.
- **Audio `32-bit IEEE float`:** bit-exact lossless support (`auto/aud`, `WAV 32f` / `AIFC fl32`) where `FLAC` cannot encode. Do NOT quote synthetic QA tone ratios as real mastered music.
- **`GCS` (`gs://`) / `S3` (`s3://`) Direct Bucket Connect:** **ROADMAP (NOT shipped in `v1.8.0`)**. Always label as `ROADMAP · COMING NEXT`.
- **Real Internal Use Case:** **UKAR MCP** exports workspace databases natively as `.tipiti`; on space-constrained import hosts without room for both unpacked dump and live DB, import streams straight from `tipiti mount` without exploding to disk.

## 3. Verified `v1.8.0` Metrics (On-Screen Tables Only)
- **Linux `x86_64` Xeon 8T (`AVX2`, `102/102` SHA-256 OK):**
  - `archival` (`L19, 16M`) wins 5/6 (`loghub_openssh` `2.14 MB` / `32.68×`, `gharchive_ndjson` `3.37 MB` / `19.00×`, `smollm2_bf16` `171.20 MB`, `parakeet_mxfp4` `333.55 MB`, `qwen25_bf16` `628.02 MB`); honest miss on `silesia` (`50.91 MB` vs `xz -6` `47.21 MB`) and encode RSS peaks at `1,197.8 MiB` (`qwen25_bf16` 8T).
  - `max-stream` (`L15, 4M` seekable): `450.4–728.6 MB/s` 8T decode; beats `zstd -19`/`xz -6` on 5/6.
  - `qwen25_bf16` `balanced`: `663.07 MB` at `532.3 MB/s` (`47×` faster than `xz -6` `11.4 MB/s`).
  - `AVX2` aggregate tensor speedup (`36/36` byte-exact): `balanced` 8T enc `+16.2%` / dec `+16.9%`, `max-stream` 8T dec `+45.8%`, `archival` 8T dec `+20.9%`.
  - `TPQE v1` (`gharchive_64m.ndjson`, Xeon 8c): `+1,987 B` (`+0.045%`), `1T create +0.08%`, `1T extract +3.72%`, `8T extract +7.49%`.
- **Raspberry Pi 4 `aarch64` (`4T`):** `loghub_openssh` `48.0 MB/s` vs `zstd -19` `0.4 MB/s` (**`120×`** faster encode); `parakeet_mxfp4` 1T NEON decode `-21.8%`.
- **Apple M5 (`NEON` + Media + Mount):**
  - `rgb16bit` (15 real photos, `941.2 MB`): `661.3 MB` (`29.75%` saved, `-167.5 MB` vs `zstd -3`).
  - Xiph.org 3-clip lossless Y4M (`518.40 MB`): `228.78 MB` (`-5.58 MB` vs `FFV1 L3`); `ducks_720p50.y4m` cold NFSv3 mount **`243.1 MB/s`**.
  - `auto/pcm` v2 (`56` CC0-1.0 tracks, `255.34 MiB`, 1T, RFC 9639-inspired): `balanced v1` `128.41 MiB` → `max-stream v2` **`115.45 MiB`** (`-10.09%`, `< FLAC -8` on `52/56`) · `archival v2` **`115.33 MiB`** · `FLAC -8` `114.29 MiB`.
  - `BigBuckBunny-surround.wav` (5.1 24-bit, `515.3 MB`): `52.20%` saved.
  - Multi-client NFSv3 mount (6 readers): `1,120.1 MB/s` aggregate, `p50 = 0.05 ms`, `98.5%` cache hit, `peak_inflight 267 MiB`.
  - `64 MiB` NEON kernels: `bf16_split` `13.3×`, `f32_split` `10.7×`, `bf16_join` `9.8×`, `mxfp4_split` `9.1×`.

## 4. Install & Licensing
- **Homebrew (no clone needed):** `brew install samuraisatoshi/tap/tipiti` (prebuilt macOS ARM64, Linux `x86_64`, Linux `ARM64` / Raspberry Pi `>= 4`).
- **License:** `LicenseRef-Tipiti-MITNC-1.0` (free personal, research & commercial use + trademark reservation + optional Red Hat / Canonical-style Enterprise Support Subscriptions).
