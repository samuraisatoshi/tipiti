# Tipiti v1.8.0 — YouTube Video Script & Storyboard (`en-US`, v2 Truth-Audited + Hands-On Tutorial)

**Narrator:** `Spencer` (`M3`, Ollama Phonon) · **Structure:** 10 chapters, 26 beats (~9m)  
**Visual Identity:** Strictly follow [`docs/BRAND_GUIDELINES.md`](../../../docs/BRAND_GUIDELINES.md) (`#0A1424`, `#0D182B`, `#0E1B31`, `#13233E`, `#0EA5E9`, `#10B981`, `#F5B041`, `#F472B6`, `#E11D48`).  
**Truth-Audit Policy:**
- `tipiti verify` checks **`CRC32C` + per-block `XXH64`** (NOT `SHA-256`; `SHA-256` is used for `--config-sha256`, `tipiti help --manifest`, and benchmark round-trip checks).
- `tipiti mount` exposes a **read-only loopback NFSv3 volume** (apps or thin HTTP `206` bridges consume it).
- `32-bit IEEE float` is cited strictly as **bit-exact lossless support where `FLAC` cannot encode** (synthetic QA tone ratios are NOT presented as real mastered music).
- Direct **`GCS` (`gs://`) / `S3` (`s3://`) HTTP Range** bucket access is explicitly labeled **`ROADMAP · COMING NEXT`** (not shipped in `v1.8.0`).

---

## Chapter 1 — Squeeze the Excess
1. **1.1 The Central Question:** heterogeneous streams (`4K Video`, `16-bit RAW`, `32-bit Float`, `Cloud Logs`, `AI Tensors`) → *"compress tightly without losing the essence—or instant access."*
2. **1.2 Logo → Banner Morph:** canonical 5-phase smoothstep morph from `tipiti-logo.svg` to `tipiti-banner.svg`.
3. **1.3 Etymology (*tepytí*):** Old Tupi woven Amazonian cassava press + Pará *Dança do Tipiti* ribbons converging into a tight braid.

## Chapter 2 — Ontology & Bit-Level Entropy
4. **2.1 Specialists vs. Holistic Reality:** respectful framing of `zstd`, `xz`, `FLAC`, `FFV1`, `ProRes`, `AV1`, and `Opus` as purpose-built specialists for narrow domains vs. Tipiti's unified, indexed container across mixed production folders.
5. **2.2 Data Ontology Router:** magic bytes + structural inspection routing into reversible domain pre-transforms (`auto/log`, `auto/jsn TJ2`, `auto/tns NEON/SSE2/AVX2`, `auto/vid`, `auto/r16`, `auto/pcm v1/v2`, `auto/bin`).
6. **2.3 Bit-Level Shannon Entropy Spectrum (`0.00 → 8.00 bpb`):** animated visual showing structured/low entropy collapsing left before `libzstd`, mid-band per-plane MDL checks, and `> 7.75 bpb` (generic, `router.rs`) / `> 7.85 bpb` (planes, `tensor_codec.rs`) + pre-compressed `MP4`/`HEIC` bypassing straight to `ALGO_STORE` (`0` wasted CPU, `0%` bloat).

## Chapter 3 — Two Flagship Value Scenarios & `tipiti.yaml`
7. **3.1 Scenario A — Maximum Compression (`archival`, `L19`, `16M–64M`):** write-once compute spike vs. 36-month recurring storage/replication savings. Verified Xeon 8T `AVX2` table on screen (incl. honest `silesia` `50.91` vs `xz -6` `47.21 MB` and `1,197.8 MiB` RSS caveats).
8. **3.2 Scenario B — Streaming & Dynamic Access (`max-stream` + `tipiti mount`):** independent `1M–4M` seekable blocks → loopback NFSv3 → serving **both** live media scrubbing/transcode **and** dynamic ad-hoc data/log queries (`0 B` scratch staging).
9. **3.3 `TPQE v1` Post-Quantum Encryption:** per-block `ML-KEM-1024 + X25519 + Argon2id + ChaCha20-Poly1305` + encrypted Central Index (`+0.045%` on 64 MB, `mount --identity` RAM-only).
10. **3.4 Declarative `tipiti.yaml`:** explicit per-type policy, constant-time `--config-sha256` pin, non-media lossy hard-rejection, embedded `tipiti help yaml`.

## Chapter 4 — Persona 1: Photographers, Videomakers & Independent Creators
11. **4.1 Authentic Post-Offload Workflow:** Camera SD/CFexpress → **Offload to Computer/NAS** → `tipiti create` → `tipiti verify` (`CRC32C + XXH64`) → **Safely Delete Bloated Raw Originals** (verified `rgb16bit` `29.75%`, Xiph `-5.58 MB` vs `FFV1 L3`, `PCM v2` `-10.09%` vs v1).
12. **4.2 Review Without Scratch Disk & Open License:** `tipiti mount` scrub/preview (`243.1 MB/s` cold NFSv3), opt-in `--lossy near` (`alpha_diff = 0`), free personal/research/commercial under `LicenseRef-Tipiti-MITNC-1.0`.

## Chapter 5 — Persona 2: Data Analytics, Streaming & Cold Query
13. **5.1 Breaking the Cold-Archive Ice Block:** `TJ2\x01` nested NDJSON (`15.27×`–`21.32×`) & `loghub_openssh` (`28.89×`–`32.68×`).
14. **5.2 Multi-Client Dynamic Querying:** 6 concurrent readers (`1,120.1 MB/s`, `p50 = 0.05 ms`, `98.5%` cache hit, bounded RAM).

## Chapter 6 — Persona 3: Audio & Video Streaming Origins
15. **6.1 Honest Boundary & Master Vaults:** keep `Opus`/`AAC`/`AV1`/`HEVC` last-mile; upstream master storage (`auto/pcm` v2 `< FLAC -8` on `52/56` CC0 tracks, `BigBuckBunny-surround.wav` `52.20%`, bit-exact `32-bit IEEE float` unsupported by `FLAC`).
16. **6.2 Dynamic Transcode Farms From RAM:** `tipiti mount --identity` feeding `ffmpeg` directly from memory (`0 B` scratch, `0 B` plaintext on disk).

## Chapter 7 — Persona 4: Cloud Services, GB–TB Logs & Mixed Media
17. **7.1 One Binary Across Logs & Mixed Media:** `loghub_openssh` **`120×`** faster than `zstd -19` on RPi 4 4T (`48.0` vs `0.4 MB/s`), `0%` bloat on `MP4`/`HEIC`, non-media protected even under `--lossy`.
18. **7.2 App Previews & Encrypted SIEM Audits:** apps / thin HTTP `206` bridges consuming loopback NFSv3 mount + RAM-only encrypted SIEM inspection.

## Chapter 8 — Persona 5: Hyperscale Cloud & Frontier AI Labs
19. **8.1 Petabyte Economics & Deterministic SIMD:** `GCP`, `AWS`, `Azure`, `Oracle Cloud` & AI labs; `qwen25_bf16` `balanced` `532.3 MB/s` (`47×` vs `xz -6`), `AVX2` `+16.2%` enc / `+16.9%`–`+45.8%` dec (`36/36` byte-exact), M5 `NEON` `9.1×–13.3×`.
20. **8.2 Supply-Chain Discipline & Support:** zero external crates in `tipiti-core`, panic bans, `8/8` `cargo-fuzz`, `tlc-rs`, Red Hat / Canonical-style optional Enterprise Support Subscriptions.

## Chapter 9 — Hands-On Tutorial ("Let's Get Hands-On")
21. **9.1 Step 1 — Install, Probe, Create & Verify:** `brew install samuraisatoshi/tap/tipiti` → `tipiti probe` → `tipiti create` → `tipiti verify` (`CRC32C + XXH64`).
22. **9.2 Step 2 — Profiles & `tipiti.yaml`:** `--profile max-stream` vs `--profile archival`, `tipiti config init`, `tipiti config check --sha256`, `tipiti create --config tipiti.yaml --objective cold-audit`.
23. **9.3 Step 3 — Dual-Window Live DB Import (Real UKAR MCP Case):** Left terminal mounts `workspace-db.tipiti` at `/mnt/db-ro`; right window streams `/mnt/db-ro/workspace.sql` straight into live DB tables (no 2× disk space / no `ENOSPC`!). Playful animated block wake-up & disk gauge.
24. **9.4 Step 4 — `TPQE v1` Mount & `GCS`/`S3` Roadmap:** `keygen` → `--recipient` → `mount --identity` (RAM-only padlock animation) + clearly badged **`ROADMAP · COMING NEXT`** `gs://` / `s3://` HTTP Range direct bucket reader (zero full download).

## Chapter 10 — Start Building
25. **10.1 Return to the Woven Press:** *"Squeeze the excess. Preserve the essence. Access without exploding."*
26. **10.2 Try Tipiti `v1.8.0` (End-Screen Safe):** `brew install samuraisatoshi/tap/tipiti` (macOS ARM64, Linux `x86_64`, Raspberry Pi >= 4 — no clone required) + clean YouTube end-screen safe zone.
