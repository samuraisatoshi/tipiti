# Tipiti v1.8.0 — YouTube Video Script & Storyboard (`en-US`, Revised Summary-First Edition)

**Target Length:** ~6 to 7 minutes (crisp narrative pacing; exact numbers live on screen for pausing — voiceover never recites raw benchmark tables or digit-by-digit strings).  
**Visual Identity:** Strictly follow Tipiti's Visual Communication Manual (`docs/BRAND_GUIDELINES.md`): Deep Amazonian Night background (`#0A1424`), cards (`#0E1B31` / `#13233E`), Tapajós Cyan (`#0EA5E9`), Amazon Emerald (`#10B981`), Arumã Gold (`#F5B041`), Boto Pink (`#F472B6`), Urucum Crimson (`#E11D48`), and the 6-segment Amazonian top ribbon (`30/20/18/15/9/8%`).

---

## Chapter 1 — Squeeze the Excess (Opening & Logo → Banner Morph)

### Beat 1.1 — The Central Question
- **Visual Direction:** Clean `#0A1424` canvas showing five heterogeneous data streams floating gently: 4K video, 16-bit RAW photography, 32-bit float audio, cloud logs, and AI tensors.
- **Spoken Narration:**
  > Every day we move massive amounts of 4K video, RAW photography, studio audio, cloud logs, and AI models. How do you compress all of that tightly without losing the essence—or the ability to open any piece instantly?

### Beat 1.2 — Logo → Banner Morph
- **Visual Direction:** Smooth 5-phase cubic *smoothstep* morph from `tipiti-logo.svg` to `tipiti-banner.svg`: diagonal *arumã* ribbons tighten → emblem slides left & scales → `#0D182B` banner frame expands → 6-segment top ribbon sweeps → 5-strand *Dança do Tipiti* braid converges → `TIPITI` wordmark reveals.
- **Spoken Narration:**
  > Meet Tipiti—a content-aware, zero-extraction archival container written in pure Rust over libzstd.

### Beat 1.3 — The Meaning of *Tipiti* (*tepytí*)
- **Visual Direction:** Animated woven cylindrical Amazonian press squeezing droplets of excess redundancy outward while keeping the glowing emerald core intact, paired with Old Tupi etymology and Pará *Dança do Tipiti* ribbon cues.
- **Spoken Narration:**
  > In Old Tupi, *tepytí* is the woven Amazonian press that squeezes out excess liquid while keeping the solid cassava core intact. That single metaphor defines the entire project: braid diverse data tightly, discard only redundancy, and keep every byte faithful.

---

## Chapter 2 — Content Ontology & Access Without Exploding the Archive

### Beat 2.1 — Why One-Size-Fits-All Fails
- **Visual Direction:** Five distinct data cards feeding into a red "Blind Compressor" funnel, highlighting wasted space, wasted CPU re-compressing `MP4`/`HEIC`, and forced full decompression.
- **Spoken Narration:**
  > Traditional compressors treat every file with the exact same assumptions. Video frames, neural weights, structured logs, and nested JSON all get dumped into one blind soup of bytes—and they even waste CPU trying to re-compress files that are already packed.

### Beat 2.2 — Content Ontology Router & Zero-Regret MDL
- **Visual Direction:** Router hub fanning out to 7 specialist routes (`auto/log`, `auto/jsn TJ2`, `auto/tns NEON/SSE2/AVX2`, `auto/vid`, `auto/r16`, `auto/pcm v1/v2`, `auto/bin`) feeding a **Zero-Regret MDL Gate** (`MP4/HEIC → store/raw`, `CRC32C + XXH64 + SHA-256`).
- **Spoken Narration:**
  > Tipiti looks inside each file first and routes it to a specialist codec built for that exact shape. Then a Zero-Regret gate checks the result: if the transform does not actually shrink the block, it falls right back to standard compression or raw pass-through with zero bloat.

### Beat 2.3 — Retrieval Without Exploding the Archive (`tipiti mount`)
- **Visual Direction:** Split comparison. Top (Crimson): `.tar.zst`/`.tar.xz` — reading 2 MB inside a 50 GB blob forces full scratch-NVMe extraction. Bottom (Emerald/Cyan): `TPTI v1` Central Index + independent blocks → `tipiti mount` (NFSv3 loopback) decoding only the requested block in RAM.
- **Spoken Narration:**
  > Classic archives lock your data inside an ice block: grab a tiny slice from the middle, and you have to unpack everything to scratch disk first. Tipiti indexes independent blocks behind a Central Index, so `tipiti mount` turns the compressed archive into a read-only virtual volume and decodes only the exact blocks you ask for in memory.

### Beat 2.4 — Post-Quantum Security Without Breaking Mount (`TPQE v1`)
- **Visual Direction:** KPI cards (`+0.045%` size on 64 MB, `+0.08%` 1T create, `+3.72%` 1T extract) above the 4-layer stack (`ML-KEM-1024`, `X25519`, `Argon2id`, `ChaCha20-Poly1305`) and encrypted Central Index note.
- **Spoken Narration:**
  > Wrapping a backup in an external encryption tool destroys random access. Tipiti encrypts block by block using post-quantum hybrid cryptography, hides filenames inside an encrypted index, and adds barely a fraction of a percent in size—while letting `tipiti mount` decrypt strictly in memory.

---

## Chapter 3 — Trade-offs & `tipiti.yaml` Policy

### Beat 3.1 — The Three-Way Trade-off Triangle
- **Visual Direction:** Interactive triangle connecting **CPU Speed**, **Low RAM & Fine Seek**, and **Compression Density**, with animated `max-stream` marker hovering near the sweet spot.
- **Spoken Narration:**
  > Compression always lives inside a three-way trade-off: speed, memory, and density. No single preset wins every axis at once—so Tipiti makes those trade-offs explicit and measurable.

### Beat 3.2 — Four Profiles (Pause to Read Exact Xeon 8T Data)
- **Visual Direction:** Horizontal bar charts for `qwen25_bf16` (`942.3 MB`) and `loghub_openssh` (`70.0 MB`) on Linux Xeon 8T `AVX2` (`102/102` SHA-256 OK), plus honest `silesia` caveat (`50.9 MB` vs `xz -6` `47.2 MB`).
- **Spoken Narration:**
  > On screen, you can pause to inspect every benchmark across our eight-core Xeon suite. Here is the takeaway: our archival profile wins five of six public corpora, while max-stream keeps fast random seeking and still beats heavy monolithic compressors. The one honest miss is generic mixed data, where Tipiti trades a few megabytes to keep independent seekable blocks.

### Beat 3.3 — Per-Type Policies With `tipiti.yaml`
- **Visual Direction:** Clean `tipiti.yaml` code card (`logs`, `ndjson`, `tensors`, `video`, `image`, `audio`), `$ tipiti config check tipiti.yaml --sha256 <HEX>`, and rules panel (explicit loading only, constant-time SHA-256 pin, non-media lossy rejection, embedded SHA-256-verified `tipiti help yaml`).
- **Spoken Narration:**
  > Better yet, `tipiti.yaml` lets you assign the exact policy per file type: aggressive compression for cold logs, fast balanced passes for neural weights, and strict lossless guards for everything non-media. It never silently loads hidden configs, validates before running, and supports tamper pinning.

### Beat 3.4 — Bridge to Five Real-World Personas
- **Visual Direction:** 5 numbered cards transitioning smoothly across the brand ribbon palette.
- **Spoken Narration:**
  > Now let us see what this means for five very different worlds—the problem each persona faces, and how Tipiti answers it.

---

## Chapter 4 — Persona 1: Photographers, Videomakers & Independent Creators

### Beat 4.1 — The Problem
- **Visual Direction:** 3 pain cards: Full Cards on Location, Slow Cloud Transport, Extract Just to Review.
- **Spoken Narration:**
  > First: independent photographers, filmmakers, and sound designers. On location, cards fill up fast, portable SSDs are expensive, and uploading raw shoots takes hours—only to unpack everything again just to review one clip.

### Beat 4.2 — The Answer (Pause for Exact Numbers)
- **Visual Direction:** Verified KPI cards (`rgb16bit` `29.75%` saved / `-167.5 MB` vs `zstd -3`; Xiph lossless `-5.58 MB` vs `FFV1 L3`; `243 MB/s` cold NFSv3 mount; `PCM v2` `-10.09%` vs v1 on 56 tracks; opt-in `--lossy near` vs `ProRes 422 HQ`, `alpha_diff = 0`).
- **Spoken Narration:**
  > Across real sixteen-bit RAW photos, lossless broadcast video, and multitrack audio, Tipiti beats generic compressors decisively—even edging FFV1 on lossless video and saving roughly ten percent more on audio with our adaptive codec. You can pause here for the exact figures, and every lossless mode is bit-exact.

### Beat 4.3 — Preview Without a Scratch Drive + Open License
- **Visual Direction:** Terminal workflow (`tipiti create`, `tipiti mount`, open clip in place) paired with `LicenseRef-Tipiti-MITNC-1.0` card.
- **Spoken Narration:**
  > With `tipiti mount`, creators scrub footage and audition tracks straight from the archive without needing a second scratch drive. Best of all, personal, research, and commercial use are free under our open-source license.

---

## Chapter 5 — Persona 2: Data Analytics, Streaming & Cold Storage

### Beat 5.1 — The Problem
- **Visual Direction:** Three frozen "ice-block" cards: `.gz / .zst / .xz`, Ad-Hoc Queries, Backfills & Audits.
- **Spoken Narration:**
  > Second: data analytics, streaming pipelines, and cold storage teams. Standard compressed archives behave like ice blocks—every ad-hoc query or backfill forces you to thaw gigabytes before reading a single event.

### Beat 5.2 — The Answer (`TJ2` NDJSON & Cold Logs)
- **Visual Direction:** Ratio bar chart for `gharchive_ndjson` (`zstd -3` `11.15×` → `balanced` `15.27×` → `max-stream` `17.18×` → `archival` `19.00×` → `64M` `21.32×`) plus `loghub_openssh` `32.68×`.
- **Spoken Narration:**
  > Tipiti's structured NDJSON codec understands nested JSON shapes without losing a byte. It dramatically out-compresses standard zstd while staying seekable—and shrinks cold SSH logs down to a tiny fraction of their original size.

### Beat 5.3 — Dynamic Multi-Client Querying
- **Visual Direction:** 6 animated concurrent worker bars sharing one resting archive (`1.12 GB/s` aggregate, `p50 0.05 ms`, `98.5%` cache hit, bounded `peak_inflight 267 MiB`).
- **Spoken Narration:**
  > Multiple analytics workers can mount and query the same resting archive concurrently under strict memory caps, keeping light ad-hoc reads nearly instantaneous even beside heavy sequential streams.

---

## Chapter 6 — Persona 3: Audio & Video Streaming Origins (Spotify, Apple Music, Netflix, YouTube)

### Beat 6.1 — The Honest Architecture Boundary
- **Visual Direction:** Split panel. Emerald left: Upstream Master Archive, Dynamic Decompression, Pre-Release Vault. Gold right: Last-Mile Delivery (`Opus`/`AAC`/`Vorbis`, `AV1`/`HEVC`/`VP9`, Hardware ASIC/NVDEC, DRM & HLS/DASH).
- **Spoken Narration:**
  > Third: audio and video streaming platforms like Spotify, Apple Music, Netflix, and YouTube. Keep Opus, AAC, and AV1 for the final hop to user devices. Where Tipiti shines is upstream—right before delivery, where master archives live and dynamic transcode happens.

### Beat 6.2 — Master Audio Storage & 32-bit Float
- **Visual Direction:** `auto/pcm` v2 bar chart across 56 unique CC0-1.0 tracks (`balanced v1` `128.41 MiB` vs `max-stream v2` `115.45 MiB` vs `archival v2` `115.33 MiB` vs `FLAC -8` `114.29 MiB`), KPI cards for `32-bit IEEE float` (unsupported by FLAC) and `BigBuckBunny-surround.wav` (`52.20%` saved), plus IETF CELLAR (`RFC 9639`) attribution.
- **Spoken Narration:**
  > On studio masters, our adaptive audio codec closes the gap with FLAC while keeping seekable blocks—and handles thirty-two-bit float masters that FLAC cannot even encode.

### Beat 6.3 — Dynamic Decompression for Transcode Farms
- **Visual Direction:** 4-stage flow: Encrypted Master (`.tipiti` + `TPQE v1`) → `tipiti mount --identity` (RAM-only) → Transcode Worker (`ffmpeg`) → User Hardware.
- **Spoken Narration:**
  > When a platform needs a new bitrate or codec, transcode workers stream straight from memory via `tipiti mount`—with zero scratch disk and zero plaintext written to storage, keeping unreleased masters encrypted until the moment they are transcoded.

---

## Chapter 7 — Persona 4: Cloud Services, GB–TB Logs & Mixed Media Preview

### Beat 7.1 — The Problem
- **Visual Direction:** 2×2 grid: GB → TB Cold Logs, Lossless vs Lossy Video, RAW vs `HEIC`/`MP4`, Instant Preview Requests.
- **Spoken Narration:**
  > Fourth: cloud services juggling gigabytes to terabytes of daily logs right beside mixed media—lossless masters, lighter review proxies, RAW photos, and user uploads that are already compressed.

### Beat 7.2 — One Unified Binary, Zero Bloat
- **Visual Direction:** KPI strip (`123×` faster than `zstd -19` on RPi 4 4T logs, `0%` bloat on `MP4`/`JPEG`/`HEIC`, non-media contract protected even under `--lossy`) + 6 automatic asset-routing chips.
- **Spoken Narration:**
  > One pure-Rust binary handles the whole mix: it tears through cold logs orders of magnitude faster than heavy zstd levels, applies lossless or opt-in lossy encoding only to uncompressed media, and leaves already-compressed uploads completely untouched.

### Beat 7.3 — Preview & SIEM Audit Without Expanding
- **Visual Direction:** Split panel: Cloud Drives (`HTTP 206` / NFSv3 preview + `56.05 GB/s` GPU dedup) vs SIEM & Compliance (`tipiti mount --identity` RAM-only, encrypted Central Index).
- **Spoken Narration:**
  > Cloud drives can preview photos and scrub video straight from the resting container, and security teams can audit encrypted logs directly in memory—without ever expanding terabytes onto disk.

---

## Chapter 8 — Persona 5: Hyperscale Cloud & AI Labs (`GCP`, `AWS`, `Azure`, `Oracle Cloud`)

### Beat 8.1 — Petabyte Economics
- **Visual Direction:** Provider bar (`GCP`, `AWS`, `Azure`, `OCI`) above 4 cost pillars: Resting Storage, Replication & Egress, Ephemeral NVMe, Ingest CPU.
- **Spoken Narration:**
  > Fifth: hyperscale operators across Google Cloud, AWS, Azure, Oracle Cloud, and frontier AI labs. At petabyte scale, real cost is storage plus replication traffic, staging drives, and ingest compute.

### Beat 8.2 — AI Checkpoints With `AVX2` & `NEON` (Pause for Exact Numbers)
- **Visual Direction:** KPI cards (`+16.2%` Xeon 8T encode, `+45.8%` `max-stream` decode, `9.1–13.3×` M5 NEON kernels, `36/36` byte-exact parity) + `qwen25_bf16` speed chart (`balanced` `532.3 MB/s` vs `xz -6` `11.4 MB/s`).
- **Spoken Narration:**
  > For AI checkpoints, our zero-dependency SIMD kernels deliver double-digit speedups while keeping outputs byte-identical. On our Xeon test, balanced mode beats xz on size at dozens of times the speed—cutting storage, transfer, and staging costs all at once.

### Beat 8.3 — Supply-Chain Discipline & Enterprise Support
- **Visual Direction:** 4 trust cards (Zero external crates in `tipiti-core`, no panics in production, `8/8` `cargo-fuzz` targets, `tlc-rs` formal verification) + Red Hat / Canonical-style support subscription banner.
- **Spoken Narration:**
  > Built with zero external core dependencies, continuous fuzzing, and formal verification. Like Red Hat and Canonical Ubuntu, Tipiti is open source—backed by optional enterprise support subscriptions for SLAs, long-term security patches, and compliance attestation.

---

## Chapter 9 — Closing & Call to Action

### Beat 9.1 — Return to the Woven Press
- **Visual Direction:** Full `tipiti-banner.svg` glowing over `#0A1424` with tagline: *"Squeeze the excess. Preserve the essence. Access without exploding."*
- **Spoken Narration:**
  > From an ancient Amazonian press to modern petabyte infrastructure, Tipiti keeps one promise: squeeze only the excess, preserve the essence, and access what you need without exploding the archive.

### Beat 9.2 — Try Tipiti `v1.8.0` (YouTube End-Screen Safe Area)
- **Visual Direction:** Left side holds Homebrew install (`brew install samuraisatoshi/tap/tipiti`), quickstart (`tipiti probe`, `create`, `mount`), and GitHub/docs links; right side keeps clean placeholders for YouTube end-screen cards.
- **Spoken Narration:**
  > Install Tipiti version one point eight in one command via Homebrew—or grab prebuilt binaries on GitHub Releases—no clone required. Run `tipiti probe`, mount an archive live, and explore our visual manual and docs. Thanks for watching.
