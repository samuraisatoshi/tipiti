# Changelog

All notable changes to **Tipiti** are documented here.

## [1.17.0] — 2027-01-02

### Added
- **Pure-Integer `Tipiti-CM8` (`CM8\0` under `ALGO_CM_NEURAL = 7`):** Scales `Q20-EF` online hashed LM from `17` to `19` bits (`512K` slots) and primary `BH4` tables to `21/22` bits (adaptive downshift for small blocks). Full `CM7\0`/`CM6\0`/`CM5\0`/`CM4\0` backward-compat decode.
- **`TGR2/GF2` (`PP_TGR2 = 13`, `ultra_tgr2.rs`):** Columnar TAR headers, `xxh64` + byte-equality duplicate member dedup, 6-group sort, `SGM1` on HTML/SGML, CRLF norm on codepages, and bit-exact verified `GF2` GIF LZW lift (`3`-neighbor 2D palette rank + zero-RLE). `samba`: `3.26 -> 2.95 MB` (`-306.5 KB`).
- **`MRX3` & `MRX4` (`ALGO_PIC16_CM = 8`, `ultra_mrx.rs` + `ultra_mrx_cm.rs`):** Exact shifted bit-depth medical codecs (`MRX3` 2D 12-bit, `x-ray` `-13.9 KB`; `MRX4` 3D 10-bit structured `is_zero/sign/unary/mantissa` + 24-tap NLMS + 256K CM12, `mr` `-56.0 KB`).
- **Silesia 10-file production result (Apple M5, 10 cores, `--profile ultra`, 100% CPU):** **`22,536,639 B` (`22.54 MB`, `1.1969 bpb`, `-30.09%` vs `xz -9e`, `-460.2 KB` vs `v1.16.0`)**, **10/10 files smaller, 0 regressions**, encode `630.59 s` (`3.44 GiB` RSS), `10/10 SHA-256 OK`. Verified `EP-024` hybrid causal `TxXL` lab milestone: **`21.70 MB` (`-193.7 KB` below Google Research `arXiv:2612.43157` `21.89 MB`)**. Formally verified via `TipitiUltraProfile.tla` (`tlc-rs`, `2,587,154` states, `7/7` invariants, `0` errors). See [`docs/releases/v1.17.0.md`](docs/releases/v1.17.0.md).

## [1.16.0] — 2027-01-02

### Added
- **Pure-Integer `Tipiti-CM7` (`CM7\0` under `ALGO_CM_NEURAL = 7`):** Upgrades `CM6`'s online hashed neural LM to `Q20-EF` (`i8` sigma-delta error feedback + 257-entry linearly interpolated Q24 `exp2` LUT + lossless zero-gradient skip). Preserves full `CM6\0`/`CM5\0`/`CM4\0` backward-compat decode.
- **5 New Zero-Crate Bounded Domain Codecs (`crates/tipiti-core`):** `SLQ2` (`PP_SLQ2 = 9`, `sao` `-1.84 MB`), `GOC2` (`PP_GOC2 = 10`, `nci` `-495.6 KB`), `SGM1` (`PP_SGM1 = 11`, `webster` `-350.9 KB`), `PIL2` (`PP_PIL2 = 12`, `ooffice` `-26.6 KB`), and `MT16` (`ALGO_PIC16_CM = 8`, 2D `NL-PGDL` Anscombe, `x-ray` `-49.6 KB`).
- **Silesia 10-file production result (Apple M5, 10 cores, `--profile ultra`, 100% CPU):** **`22,996,848 B` (`23.00 MB`, `1.2214 bpb`, `-28.66%` vs `xz -9e`, `-2.82 MB` vs `v1.15.0`)**, **9/10 files smaller, 0 regressions**, encode `650.51 s` (`3.00 GiB` RSS), extract `487.17 s` (`693 MiB` RSS), `10/10 SHA-256 OK`. Formally verified via `TipitiUltraProfile.tla` (`tlc-rs`, `2,587,154` states, `7/7` invariants, `0` errors). See [`docs/releases/v1.16.0.md`](docs/releases/v1.16.0.md).

## [1.15.0] — 2027-01-01

### Added
- **Pure-Integer `Tipiti-CM6` (`CM6\0` under `ALGO_CM_NEURAL = 7`):** 33-expert Context Mixer extending `CM5` with `orig_len`-adaptive `20–21`-bit BH4 tables, `WordMatch` (`1 << 21`), `O10`/`O16` rolling contexts, punctuation-anchored word context, and 16-byte 4-way match tables (up to `256 B`). Zero floats in the hot path, zero external crates, full `CM5\0`/`CM4\0` backward-compat decode.
- **Reversible `TarGroup-raw` (`PP_TGR1 = 8`, `TGR1`):** Strictly bounded bijective POSIX `ustar` TAR type-grouper (source/markup/text/binary, raw `flag=0` only) applied to non-text-friendly TARs (`samba` `-87.3 KB` vs `v1.14.0`) while keeping `WRT3` on XML TARs.
- **Silesia 10-file production result (Apple M5, 10 cores, `--profile ultra`, 100% CPU):** **`25,817,778 B` (`25.82 MB`, `1.3712 bpb`, `-19.91%` vs `xz -9e`, `-173.1 KB` vs `v1.14.0`)**, `10/10 SHA-256 OK`, extract `513.31 s` (`709 MiB` peak RSS). Formally verified via `TipitiUltraProfile.tla` (`tlc-rs`, `2,587,154` states, `7/7` invariants, `0` errors), `cargo test --offline` (`162/162` passed). See [`docs/releases/v1.15.0.md`](docs/releases/v1.15.0.md).

## [1.14.0] — 2027-01-01

### Added
- **Pure-Integer `PicCM16-3D` (`ALGO_PIC16_CM = 8`, `PC16`, `CD-155`):** Automatic DICOM `7FE0,0010` + LE/BE endianness + row width + 3D Z-slice probe paired with Q12 12-tap NLMS / integer MED / GAP ensemble, 125-state sign-symmetric bias cancellation, and 10-expert bit-plane Context Mixer (zero floats in hot loop). Cuts `mr` to `1.81 MB` (`-128.5 KB` vs `v1.13.0`) and `x-ray` to `3.57 MB` (`-114.4 KB`).
- **Viterbi Interleaved `FMT2` (`PP_FMT2_INT = 7`, `FM2I`, `CD-155`):** Order-preserving IEEE-754 `phi_fwd` + `{raw, d1, d2}` typed-record deltas under bounded decoding, preserving row adjacency for CM engines (`sao` sub-4 MB).
- **Pure-Integer `Tipiti-CM5` (`CM5\0` under `ALGO_CM_NEURAL = 7`, `CD-156`):** 28-expert Context Mixer extending `CM4` with integer PPM-D byte mix, x86 `exeModel`, `xmlModel`/nesting, `recDelta2`, and deeper 6/8/12-byte Match tables. Preserves full `CM4\0` (`v1.13.0`) and `v1.11.0` decode compatibility.
- **TAR Member Guard & `WRT3` Text-TAR Eligibility (`CD-153`):** Walks POSIX `ustar` member magics past 64 KiB (catches `mozilla` without false-positiving GIF media inside `samba`) and enables `WRT3` on text-friendly XML TARs (`xml` now routes to `cm4n/upp`).
- **Silesia 10-file production result (Apple M5, 10 cores, `--profile ultra`):** **`25,990,922 B` (`25.99 MB`, `1.3804 bpb`, `-19.37%` vs `xz -9e`, `-700 KB` vs `v1.13.0`)**, `10/10 SHA-256 OK`, extract peak RSS `404 MiB`. Formally verified via `TipitiUltraProfile.tla` (`tlc-rs`, `2,587,154` states, `7/7` invariants, `0` errors). See [`docs/releases/v1.14.0.md`](docs/releases/v1.14.0.md).

## [1.13.0] — 2027-01-01

### Added
- **Pre-Compressed Archive Container Guard (`CD-146`):** Detects `ZIP`, `GZIP`, `XZ`, `ZSTD`, `LZ4`, `BZIP2`, `7Z`, `RAR`, and `TAR` containing embedded ZIP/GZIP/high-entropy streams while keeping compressed media (`PNG`, `JPEG`, `WEBP`, `MP4`) silent `STORE`. `--profile ultra` rejects pre-compressed archives with an actionable unpack hint unless `--allow-precompressed-archives` is passed; standard profiles emit a stderr warning and store verbatim.
- **Deterministic Integer `Q12` `Tipiti-CM4-Neural` (`ALGO_CM_NEURAL = 7`, `CD-152`) & `WRT3` (`PP_WRT3 = 6`, `CD-151`):** Pure-Rust, zero-crate, zero-float hot-loop, zero-external-weights hybrid Context Mixer (24 experts: checksum-tagged `BH4` `O2..O12`, UTF-8 Word 1..3, Sparse 1..5, Line-Column, Record-Delta, `ICM-2/3`, 4-way Long Match, and integer `Q12` online `HashNeuralLmQ12`) + 6-context mixer + L2 meta-mixer + 4-stage cascaded APM, paired with UTF-8 case-folding `WRT3` under `TRANSFORM_ULTRA_PP = 18`. Formally verified via `TipitiUltraProfile.tla` (`tlc-rs`, `2,492,950` states, `5,336` distinct, 7/7 invariants, 0 errors). See [`docs/releases/v1.13.0.md`](docs/releases/v1.13.0.md).
- **High-Entropy Container Fast-Skip in `ultra`:** Skips heavy `LF-WT-BWT`/`EDR`/`CM4` passes on `> 4 MiB` blocks with middle entropy `> 7.65 bpb` when `--allow-precompressed-archives` is used.

## [1.12.0] — 2026-12-31

### Added
- **Non-NFS `--profile ultra` Cold Archival Mode (`CD-144`, `CD-145`):** Strictly lossless closed archive mode (`FLAG_NON_NFS = 0x0002`) formally verified via `TipitiUltraProfile.tla` (`tlc-rs`, 5,016 distinct states, 7/7 invariants, 0 errors). Adds `ALGO_LF_WT_BWT = 4`, `ALGO_VOL3D_NLMS = 5` (`V3N1`), `ALGO_EC_DAG_REPAIR = 6` (`EDR1`), `TRANSFORM_ULTRA_PP = 18` (`x86_bcj`, `img2d`, `struct_v2`, `wrt_lite`, `fmt1`), and `ZSTD_CCtx` (`L22`, `w27`, `LDM`) — all pure Rust with zero external crates in `tipiti-core` and zero `libz`.
  - **Silesia corpus (12 files, `211.94 MB`, `12/12 SHA-256 OK`):** **`45.22 MB` (`43.13 MiB`, `21.34%`, `1.7070 bpb`)**, beating `Tipiti v1.11.0 archival` (`52.25 MB`, `-13.45%`), `zstd -22` (`52.36 MB`, `-13.64%`), `xz -9e` (`48.46 MB`, `-6.67%`), and `7z PPMd` (`47.15 MB`, `-4.08%`). Extract runs in `14.88 s` (`14.2 MB/s`, `1.27 GiB` peak RSS).
  - **NFS mount refusal guard:** `tipiti mount` rejects `FLAG_NON_NFS` archives cleanly (exit `1`), preserving interactive mount guarantees on all other profiles. See [`docs/releases/v1.12.0.md`](docs/releases/v1.12.0.md).

### Fixed
- **8-Bit `raw16_codec.rs` Edge-Predictor Threshold (`CD-141`):** Parameterized `hybrid_pred` threshold with backward-compatible plane tags `PLANE_KSPLIT_T16 = 2` and `PLANE_RICE_T16 = 3` (`-4.98%` on 8-bit sharp edges).

## [1.5.0] — 2026-12-25

### Added
- **Opt-In Lossy Media Mode & Non-Media Lossless Protection (`lossy.rs`, `dct_t8.rs`, `args.rs`, `lossy_contract.rs`):** Lossless (`SHA-256` bit-exact) remains the default everywhere. New `--lossy near|high|balanced|streaming`, `--quality 1..100` (`100` = lossless), and `--lossy-scope all|video|image|audio` flags accelerate streaming and reduce size on uncompressed media **only** — logs, NDJSON, structs, binaries, and AI tensors are always protected (`protected=N`). Added container IDs `ALGO_LOSSY = 3`, `TRANSFORM_VIDEO_MEDIA = 14`, `TRANSFORM_IMAGE_MEDIA = 15`, `TRANSFORM_AUDIO_MEDIA = 16`, and content-aware lossy buffer sizing in `vfs_stream.rs`.
- **Broad Video Coverage & `VID2` HEVC-`T8` DCT GOP Codec (`video_pix.rs`, `video_demux.rs`, `video_demux_mkv.rs`, `video_dct.rs`, `video_media.rs`):** Added **AVI** (`I420`/`IYUV`/`YV12`/`NV12`/`YUY2`/`UYVY`/`RGB24`), **Y4M** (`420`/`422`/`444`, 8/10/16-bit), **MOV/QT raw** (`2vuy`, `v210`, `raw ` + PCM), and **MKV raw** (`V_UNCOMPRESSED` + `V_MS/VFW/FOURCC` + `A_PCM/INT/LIT`) with lossless and opt-in `T8` `8×8` DCT + skip-block + half-pel MC + weak deblocking.
  - **`video_1080p.avi` (`373.30 MB`, 120f) live NFSv3 mount:** lossless `11.91 MB` (`172.9 MB/s` cold) → `--lossy streaming` **`7.54 MB` (`97.98%` saved, `694.1 MB/s` cold — `4.0×` faster)**.
  - Real `ffmpeg` `sample.y4m` (`93.31 MB`), `sample_422p10.y4m` (`248.83 MB`), `sample_v210.mov` (`165.89 MB`), and `sample_raw.mkv` (`93.31 MB`) all pass lossless and `--lossy balanced`.
- **Broad Image Coverage & `IMG2` Lossless-Alpha Codec (`image_pix.rs`, `image_demux.rs`, `image_demux_pro.rs`, `image_dct.rs`, `image_media.rs`):** Added **PPM/PGM** (8/16-bit), **BMP** (24/32-bit, 4-byte padded stride), **TGA** (8/24/32-bit + v2.0 footer), **TIFF** uncompressed (8/16-bit LE/BE, header-first & EOF-IFD), **DNG/TIFF-EP** Bayer16 (`SubIFDs`), **DPX** (8/10-bit Method A/B/16-bit `SDPX`/`XPDS`), **OpenEXR** uncompressed (`HALF`/float32), and `--raw-geom` `.raw`. Alpha channels (including IEEE-754 32-bit float OpenEXR alpha) are **always 100% lossless** in every mode (`alpha_diff=0`).
  - Added EXR `f16_to_ord` DCT scale tuning (`shift=2, depth_mul=4.0`), raising `cinema_half_rgba.exr` at `balanced` from `34.47 dB` to **`54.04 dB`** (`near`: **`61.21 dB`**, `streaming`: **`50.34 dB`**) and `cinema_float_rgb.exr` to **`54.06 dB`** at **`0.12%`** size (`9.45 MB → 0.01 MB`).
- **Broad Audio Coverage & `AUD2` MDCT-1024 Codec (`audio_demux.rs`, `audio_mdct.rs`, `audio_media.rs`):** Added **WAV** (8/16/24/32i/32f/extensible), **RF64** (`ds64`), **AIFF/AIFC** (`NONE`/`sowt`/`fl32`), and **CAF** (`lpcm` LE/BE/float, 1–8 ch) with lossless LPC/float + adaptive `Mid/Side` and opt-in `O(N log N)` MDCT-1024 (24 Bark bands, Princen-Bradley sine window overlap-add).
  - **Broadband textured audio (`2.88 MB` pink noise + tones):** `zstd -3` `1.15%` → lossless `27.68%` (`2.08 MB`) → `near` `61.26%` (`53.54 dB`) → `balanced` **`76.02%` (`0.69 MB`, `38.27 dB`)** → `streaming` **`85.05%` (`0.43 MB`, `31.19 dB`)**.
  - **6-ch 5.1 `surround51_24.caf` (`8.64 MB`):** lossless **`0.26 MB` (`96.99%` saved, `387.4 / 570.6 MB/s`)**.

### Fixed
- **RFC 9559 MKV `UncompressedFourCC` & 8-byte EBML VINT mask (`video_demux_mkv.rs`):** Parse `0x2EB524` directly under `Video` (`0xE0`) and guard `len == 8` shift (`wrapping_shr(8)` wrapped to `0` on `u8`), fixing real `ffmpeg`-muxed raw MKV files.

## [1.4.0] — 2026-12-25

### Added
- **High-Throughput Streaming Mount Engine (`vfs_cache.rs`, `nfs3.rs`, `format.rs`, `avi_codec.rs`, `raw16_codec.rs`):** Zero-copy `Arc<Vec<u8>>` block cache, single-flight coalescing (`Condvar`), lock-free Unix `pread`, vectored `write_vectored` NFSv3 replies (with `Interrupted` retry), `read_exact_poll` clean `SIGTERM` shutdown, RAM-tiered default cache (`128M`/`256M`/`512M`/`1G`), zero-clone AVI GOP decoding, and parallel `RGB48`/`Bayer16` plane decoding (`std::thread::scope`).
  - **1080p `I420` AVI (`373.3 MB`, 4 GOPs):** `1.31 MB/s` (`v1.3.0` 64M) / `96.13 MB/s` (`v1.3.0` 1G) → **`224.41 MB/s` cold (`2.88×` real-time)** and **`2,344.90 MB/s` warm**.
  - **Real `RAW16` (`cinema_rgb16.ppm`):** **`599.86 MB/s` cold** (`1.92×` vs `v1.3.0`) / **`2,195.17 MB/s` warm**.
  - **Real `cloud_logs.log` (`auto/log`, `98.85%` saved):** **`909.50 MB/s` cold (`5.1 ms`)** / **`2,087.42 MB/s` warm (`2.22 ms`)**.
- **Intelligent Bidirectional Buffer & `--buffer-size SIZE|auto` (`vfs_stream.rs`, `resources.rs`, `args.rs`, `mount_cmd.rs`):** Content-aware auto buffer sizing per `transform_id`/`algo_id`, `ColdStart`/`SeqForward`/`SeqBackward`/`RandomScrub` state machine with reverse playback read-ahead (`GOP 3→2→1→0` hits in `0.37–0.49 ms`), byte-budgeted 75% watermark refill, epoch-tagged seek cancellation, scrub-storm throttling, buffer-aware eviction (protecting unread look-ahead blocks), and automatic `--cache-size` coupling/validation.
- **Multi-Client Concurrency & Resource Governance (`vfs_stream.rs`, `nfs3_pool.rs`, `nfs3.rs`):** Up to 4 independent playheads per `(client_id, node_id)` bucket, RAII `DecodeBudget` bounding heavy decodes to `--workers` cores and transient `in_flight_bytes` to `cache_cap` (demand reads preempt prefetch), 4-slot LRU `oversized_hot`, bounded fair round-robin `RpcPool` with `drop_client`, `SO_SNDTIMEO=10s`, live client thread reaping, and `--max-clients N` (default `64`, `1..=512`).
  - **6 concurrent clients on same 1080p AVI (`2.24 GB`):** **`1,120.12 MB/s`** aggregate (`misses=1`, `98.5%` hits, `5.5 ms` spread).
  - **Fairness under flood:** light HTML/MP4 client achieves **`p50 = 0.05 ms`** (`19/20` reads `0.04–0.47 ms`).
  - **Tight cap (`256M` cache / `128M` buffer / `4` workers × 4 clients):** **`700.41 MB/s`** aggregate, **`peak_buf=178.0 MiB`**, **`peak_inflight=178.0 MiB`**.
- **Architecture Demo Videos (`docs/assets/tipiti-v14-streaming-mount-{en-US,pt-BR}.{mp4,gif}`):** Bilingual (`en-US` and `pt-BR`) 32-second 1280×720@30fps visual walkthroughs covering multi-client topology, video, RAW16, HTML/HTTP `206`, real-time logs, and resource governance.

### Fixed
- **macOS `mount_nfs` safety & `wsize=0`:** Switched defaults to `soft,intr,deadtimeout=5`, unique per-port `fsid`, export `/tipiti-{port}`, dynamic `readahead=`, and `wtmax/wtpref = 65_536`.

## [1.3.0] — 2026-12-25

### Added
- **Binary Homology Codec (`BIN_HOMOLOGY` / `auto/bin`):** Zero-dependency Rust port of the `v4zip`-inspired 4-stream columnar byte homology ontology (`tokens | snp_gaps | snp_muts | literals` with `burst`/`iso` `delta/XOR` mutation streams, adaptive `ByteModel` range-coded SNP gaps, and 4-byte phase-split literals MDL) paired with reversible ARM64 `B`/`BL`/`ADRP` BCJ (`bin_bcj.rs`, `bin_homology.rs`, `bin_stream.rs`, `range_coder.rs`).
  - **Slice-aware Fat Mach-O support:** Detects `Mach-O arm64`, `Fat Mach-O`, `ELF aarch64`, `PE/COFF`, static archives (`.rlib`/`.a`), and TrueType/OpenType fonts (`.ttf`/`.ttc`/`.otf`). Applies ARM64 BCJ strictly to `CPU_TYPE_ARM64` slices (never touching `x86_64` slices).
  - **16 MiB streaming windows & Zero-Regret MDL:** Preserves cross-function and cross-slice homology across executables, `.dylib`, `.rlib`, and fonts; races `zstd -3`, `H1` (`ARM64 BCJ + zstd -3`), `H2` (homology), and `H3` (`ARM64 BCJ + homology`) with fast two-point entropy bailout.
  - **Real 24-binary suite (`108.79 MB`, 100% SHA-256 parity):** **`38.76 MB`** vs **`43.09 MB`** `zstd -3` (**`-4.33 MB` / `-10.06%`**) and **`44.55 MB`** `Tipiti v1.2.0` (**`-5.79 MB` / `-13.00%`**).

### Fixed
- **Executable/font `auto/str` false positive:** `block_codec.rs` now bypasses fixed-stride `struct_codec` on recognized executable, static-archive, and font headers (fixing `libx265.dylib`: `2.12 MB` in `v1.2.0` → **`1.16 MB`** in `v1.3.0`, **`-960.3 KB`**).
- **Fat Mach-O window fragmentation:** 16 MiB streaming windows eliminate `1 MiB` cross-slice fragmentation (`sqlite3_fat`: `3.64 MB` → **`2.12 MB`**, **`-1.52 MB`**; `ssh_fat`: `712.4 KB` → **`428.5 KB`**).

## [1.2.0] — 2026-12-25

### Added
- **Lossless Broadcast Video Codec (`VIDEO_AVI` / `auto/vid`):** Byte-exact RIFF/AVI (`I420`/`IYUV` + optional 16/24-bit PCM) GOP-segmented demuxer/remuxer with zero new external crates (`range_coder.rs`, `video_ctx.rs`, `video_me.rs`, `video_mc.rs`, `avi_codec.rs`, `media_stream.rs`).
  - GOP-persistent `VeCtx` (`GOP=30`, reset per keyframe) with separate Y/UV fast-start 365-context adaptive binary Range Coder and LOCO-I `MED` bias model.
  - 3-mode hybrid half-pel reversible motion compensation (`INTRA`, `INTER_RAW`, `INTER_ST` with causal within-block diff `(dW+dN)>>2`), adaptive `16×16 → 4× 8×8` split, and frame-level Chroma `INTRA`/`INTER` decision.
  - Parallel GOP encoding across CPU cores (`tipiti_hw::parallel_map`) with smart P-frame intra gate and Zero-Regret MDL vs raw `zstd -3`.
  - Beat **`FFV1 L3 + FLAC`** on **3/3 real Xiph.org broadcast videos** with real mastered `BigBuckBunny` 5.1 24-bit audio (`525.00 MB` → **`225.31 MB`** / `57.08%` saved vs `236.01 MB` / `55.05%` saved — **`-10.69 MB` smaller**, `31.81 MB/s` encode, `36.12 MB/s` decode, 100% SHA-256 bit-exact `.avi` parity).

### Changed
- **5.1 Surround PCM `Mid/Side` (`pcm_codec.rs`):** Extended `ms_mask` (backward compatible with `v1.1.0` archives) to apply reversible `Mid/Side` lifting independently on `FL/FR` (channels 0/1) and `BL/BR` (channels 4/5) whenever L1 difference energy drops.

## [1.1.0] — 2026-12-24

### Added
- **Lossless WAV/PCM Audio (`PCM_AUDIO` / `auto/pcm`):** Fixed `RIFF` bypass bug (only `RIFF....WEBP` is skipped as pre-compressed, never `RIFF....WAVE`). Added standard PCM (`1`) and `WAVE_FORMAT_EXTENSIBLE` (`0xFFFE`) 16/24-bit 1–8 channel streaming codec (`Mid/Side` stereo lifting + fixed LPC `k=1..3` + ZigZag byte-plane MDL).
  - `sample_24bit.wav` (`1.44 MB`): `-0.02%` (`v1.0.0`) → **`99.79%` saved** (`2,973 B`, `2.15×` smaller than `zstd -3`).
  - Real `BigBuckBunny-surround.wav` (`515.3 MB`, 6-ch 24-bit): **`52.20%` saved** vs `zstd -3` (`24.95%`) and mastered `FLAC` (`55.12%`).
  - `1.05 GB` 5.1 24-bit stress test: **`48.64%` saved** (`17.4 MiB` RSS), beating `FLAC` (`36.82%`) and `zstd -3` (`35.16%`).
- **Fixed-Stride Binary Struct Codec (`STRUCT_AUTO` / `auto/str`):** Deterministic 32 KiB entropy probe detects header offset, repeating stride (`4..=96 B`), and greedy modular deltas (`u64`/`u32`/`u16`) vs `byte_planes` vs `store` (`iot_telemetry.bin`: **`67.91%` saved** vs `zstd -3` `36.11%`).
- **Generalized Structured Text Templates (`TEXT_TEMPLATE_V2` / `auto/tpl`):** 16 global typed streams extracting UUIDv4, even lowercase hex (`>=12` chars), repeated single-quoted enums, IPv4, and DoD ZigZag integers (`backend_uuid.log`: **`75.46%`** vs `zstd -3` `66.09%`; `orders_dump.sql`: **`76.17%`** vs `zstd -3` `72.40%`).
- **Public 16-bit Photography Benchmarks (`imagecompression.info/rgb16bit`):** Beat `FFV1 L3`, `PNG 16-bit`, and `zstd -3` on all 6 tested real camera photos and achieved **`29.75%`** vs `11.94%` `zstd -3` across the full `941.2 MB` directory (`200.8 MiB` RSS).

### Changed
- **License:** Replaced `BSD 3-Clause` with `LicenseRef-Tipiti-NC-MITNC-1.0` (free for personal, independent professional, and research use; non-commercial copyleft; written commercial license required for commercial products; includes canonical `MITNC-1.0` *NO CLAUDE* clause).
- **Portable corpus test paths:** Replaced hardcoded absolute paths in unit tests with `env!("CARGO_MANIFEST_DIR")`.

## [1.0.0] — 2026-12-24

First public release of **Tipiti** (*tepytí*, Old Tupi woven Amazonian press).

### Added
- **Read-only virtual disk (`tipiti mount`, `CD-016`):** Pure-Rust virtual filesystem (`vfs.rs`) with bounded LRU block cache and loopback-only ONC-RPC / MOUNT v3 + NFSv3 server (`nfs3.rs`), zero external crates and zero kernel extensions. Verified live on macOS 27.2.1 with 100% SHA-256 parity and `NFS3ERR_ROFS` enforcement.
- **Evidence benchmarks (`docs/BENCHMARKS.md`, `CD-026`):** Real Kodak `kodim23` 16-bit `P6`, cinema RGB48, 14-bit Bayer RGGB, 1080p H.264 MP4, 24-bit WAV, 40k cloud logs, NDJSON, and real local LLMs (`embeddinggemma`, `glm-ocr`, `gpt-oss-20b`, Safetensors `BF16` & `NVFP4`).
- **Release & CI/CD (`CD-027`):** BSD-3-Clause license, bilingual `README.md` / `README.pt-BR.md`, `CONTRIBUTING.md`, release notes, and GitHub Actions workflows for Linux & macOS.

## [0.5.0] — 2026-12-24
- **Tipiti rebrand (`CD-025`):** Renamed crates (`tipiti-core`, `tipiti-hw`, `tipiti-cli`), binary (`tipiti`), native symbols (`tipiti_hw_*`), container magic (`TPTI\x00\x01` / `ITPT`) with legacy `.tarl` (`TARL\x00\x01` / `LRAT`) read compatibility, and Amazon/Pará folkloric SVGs (`docs/assets/tipiti-logo.svg`, `tipiti-banner.svg`).
- **Cloud Logs (`LOG_TEMPLATE_COL`, `CD-021`):** Pure Rust template extractor with per-column zero-pad promotion (`\x01P`), `i128` delta-of-delta ZigZag varints, and 4-plane IPv4 octets (`12.04×` smaller than `zstd -3` in CLI; `47.8×` single-block).
- **Pro 16-bit RAW Media (`RAW16_MEDIA`, `CD-022`):** Signed `i32` reversible `YCoCg-R` / `Haar-G` lifting, hybrid 4-tap smooth / edge-MED predictor, and per-plane MDL between `k`-split Escape-255 + `zstd` and `Tile64` adaptive Golomb-Rice (beats `FFV1 level 3` on RGB48).

## [0.4.0] — 2026-12-24
- **Universal Tensor Auto-Codec (`CD-020`):** Model-agnostic inspector (`tipiti inspect`) and multi-plane codec for `GGUF v2/v3`, `Safetensors` (including extensionless blobs), and NumPy `.npy` with per-plane entropy `STORE` bypass (`> 7.85 bpb`).

## [0.3.0] — 2026-12-24
- Bounded-RAM paged streaming, 128-bit cross-file deduplication with `--disk-swap`, `--disk-headroom` (`ENOSPC`) guard, and `--max-output` anti-zip-bomb guard.

## [0.2.0] — 2026-12-24
- Pivoted to a zero-external-crate Rust Cargo workspace linking system `libzstd` and Apple Silicon Metal 4 zero-copy dedup pre-filter.

## [0.1.0] — 2026-12-24
- Initial pure ARM64 Assembly prototype preserved on Git tag `archive/asm-v0.1`.
