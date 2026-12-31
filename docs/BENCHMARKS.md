# Tipiti v1.8.0 — Reproducible Benchmarks & Evidence

Public, reproducible corpus results appear first (**§1–§5**). Local/specialized suites and historical regression fixtures appear later (**§6–§10**) with explicit provenance labels.
Every lossless archive passed **100% byte-exact SHA-256 round-trip parity**. Percentages show **Space Saved** (higher is better) unless labeled `% Original`.

---

## 1. Reproducible Public Corpus Suite (`./benchmarks/run.sh`)

Full reproduction instructions, URLs, checksums, and thread-locking rules live in [benchmarks/README.md](../benchmarks/README.md) and [benchmarks/run.sh](../benchmarks/run.sh). Requires Rust `>= 1.88` (`edition = "2024"`).

### 1.1 Linux ARM64 (Raspberry Pi 4 — `v1.6.0` Post-`TJ2`, Commit `c1267fb`)

Executed on **Raspberry Pi 4 Model B Rev 1.5** (`Linux aarch64`, 4× Cortex-A72 cores, `7,819 MiB` RAM, Debian GNU/Linux `6.18.60+rpt-rpi-v8`, `rustc 1.100.1`) with `--profile rpi4 --threads 1,4 --strict-tools` (`--no-dedup`, `--page-size 64M`). Competitor baselines ran on `2026-12-25` (`65/65` `SHA-256 = OK`); all `tipiti` rows were re-measured on `2026-12-26` at `c1267fb` (`TJ2\x01` + cumulative decode budgets, `10/10` `SHA-256 = OK`, `gharchive_ndjson` `17/17` blocks verified as `auto/jsn`, `xxh64 9fe2cec5d2c26b3a`).

| Public Corpus | Original | `lz4 -1` | `gzip -6` | `brotli -6` | `zstd -3` | `zstd -19` | `xz -6` (4T) | **`tipiti v1.6.0`** | Tipiti Enc / Dec (1T · 4T) | Tipiti Max RSS (1T · 4T) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- |
| `loghub_openssh` (Zenodo SSH logs) | `70.02 MB` | `8.02 MB` (`88.55%`) | `4.38 MB` (`93.74%`) | `3.72 MB` (`94.69%`) | `4.88 MB` (`93.03%`) | `2.86 MB` (`95.92%`) | `3.30 MB` (`95.29%`) | **`2.91 MB` (`95.84%`, `24.02×`)** | `22.2 / 90.0` · `48.0 / 160.3 MB/s` | `138.1 / 6.2` · `142.9 / 12.9 MiB` |
| `gharchive_ndjson` (`auto/jsn`, `TJ2\x01`) | `63.98 MB` | `12.99 MB` (`79.70%`) | `9.10 MB` (`85.78%`) | `4.07 MB` (`93.64%`) | `5.74 MB` (`91.03%`) | `3.82 MB` (`94.03%`) | `3.96 MB` (`93.82%`) | **`4.19 MB` (`93.45%`, `15.27×`)** | `7.5 / 78.1` · `18.4 / 139.1 MB/s` | `140.1 / 13.9` · `154.9 / 46.3 MiB` |
| `smollm2_bf16` (Safetensors `BF16`) | `256.60 MB` | `256.58 MB` (`0.01%`) | `203.45 MB` (`20.71%`) | `200.75 MB` (`21.76%`) | `200.70 MB` (`21.78%`) | `194.35 MB` (`24.26%`) | `182.28 MB` (`28.96%`) | **`180.77 MB` (`29.55%`, `1.42×`)** | `34.2 / 89.1` · `28.8 / 135.6 MB/s` | `70.9 / 5.6` · `123.5 / 13.7 MiB` |
| `parakeet_mxfp4` (GGUF `MXFP4`) | `356.35 MB` | `356.31 MB` (`0.01%`) | `341.24 MB` (`4.24%`) | `340.64 MB` (`4.41%`) | `341.44 MB` (`4.19%`) | `341.06 MB` (`4.29%`) | `343.00 MB` (`3.75%`) | **`334.27 MB` (`6.20%`, `1.07×`)** | `61.0 / 64.3` · `80.0 / 91.6 MB/s` | `72.5 / 6.1` · `138.6 / 14.5 MiB` |
| `silesia` (generic Zero-Regret) | `202.14 MB` | `96.25 MB` (`52.39%`) | `65.07 MB` (`67.81%`) | `55.84 MB` (`72.38%`) | `63.15 MB` (`68.76%`) | `50.39 MB` (`75.07%`) | `47.20 MB` (`76.65%`) | **`63.10 MB` (`68.78%`, `3.20×`)** | `16.1 / 126.4` · `18.0 / 165.3 MB/s` | `142.4 / 5.4` · `209.0 / 12.5 MiB` |

Key ARM64 highlights:
- `loghub_openssh`: beats `xz -6` (`-0.39 MB`), `brotli -6` (`-0.81 MB`), `gzip -6` (`-1.47 MB`), and `zstd -3` (`-1.97 MB`); **`120×` faster encode** than `zstd -19` at 4T (`0.4 MB/s`) with `2.2×` lower peak RSS (`142.9` vs `319.1 MiB`).
- `gharchive_ndjson` (`TJ2\x01`): improved from `6.62 MB` (`9.66×`, pre-`TJ2`) to **`4.19 MB` (`15.27×`, `93.45%` saved)** — byte-identical to Apple M5 (`4,394,969 B`), beating `zstd -3` by **`-1.55 MB` (`-27.0%`)**, `gzip -6` by **`-4.91 MB`**, and `lz4 -1` by **`-8.80 MB`**, and landing within `0.12 MB` of `brotli -6` (`4.07 MB`). On Cortex-A72, scalar `TJ2\x01` encodes at `7.5 MB/s` (1T) / `18.4 MB/s` (4T) — **`11.5×` faster than `zstd -19` 4T** (`1.6 MB/s`) and **`4.5×` faster than `xz -6` 4T** (`4.1 MB/s`), but slower than `zstd -3` (`74.0 MB/s`).
- `smollm2_bf16`: **#1 smallest across all 7 tools**, **`49×` faster encode** than `xz -6` at 1T (`0.7 MB/s`), and `4.6×` lower peak RSS at 4T (`123.5` vs `572.4 MiB`).
- `parakeet_mxfp4`: **#1 smallest by `-6.37 MB`**, and faster encode than `zstd -3` at both 1T (`44.7 MB/s`) and 4T (`64.2 MB/s`).
- *Locale check:* `export LC_ALL=C` and `export LC_NUMERIC=C` produced clean decimal dots (`.`) in both `.md` and `.json` outputs on the `2026-12-26` run.

### 1.2 Nested NDJSON Upgrade (`TJ2\x01` / `auto/jsn` — Commit `67da03a`, Apple M5)

Measured on **Apple M5** (10 CPU cores, 32 GiB unified RAM, macOS) via `./benchmarks/run.sh --profile standard --threads 1,8` after adding the zero-DOM `TJ2\x01` nested NDJSON codec (`TRANSFORM_NDJSON_V2 = 17`, `4 MiB` line-aligned blocks). All outputs verified byte-exact (`SHA-256 = OK`, `tipiti verify`: `17/17` blocks OK, `4,394,969 B` compressed).

| Corpus (`63.98 MB` / `67,090,513 B`) | Threads | Tool | Comp (MB) | Ratio | Saved (%) | Enc (MB/s) | Dec (MB/s) | Enc RSS (MiB) | Dec RSS (MiB) | SHA-256 |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| `gharchive_ndjson` | 1 | **`tipiti` (`auto/jsn`)** | **`4.19`** | **`15.27×`** | **`93.45%`** | `42.6` | `747.6` | `161.0` | `20.8` | OK |
| `gharchive_ndjson` | 1 | `zstd -3` | `5.74` | `11.15×` | `91.03%` | `1,038.7` | `1,779.4` | `38.4` | `7.6` | OK |
| `gharchive_ndjson` | 1 | `brotli -6` | `4.07` | `15.73×` | `93.64%` | `240.4` | `1,331.6` | `81.7` | `19.6` | OK |
| `gharchive_ndjson` | 8 | **`tipiti` (`auto/jsn`)** | **`4.19`** | **`15.27×`** | **`93.45%`** | **`219.0`** | **`1,417.3`** | `187.2` | `107.8` | OK |
| `gharchive_ndjson` | 8 | `zstd -3` | `5.74` | `11.15×` | `91.03%` | `2,187.2` | `1,898.8` | `82.0` | `7.6` | OK |

- Beats `zstd -3` by **`-1.55 MB` (`-27.0%`)** (`9.66×` → **`15.27×`**) and lands within `0.12 MB` of `brotli -6` (`4.07 MB`, `15.73×`).
- Also verified clean-cache Zenodo download after the `benchmarks/run.sh` User-Agent/MD5 fix (`3bdab47`): `loghub_openssh` fetched with `HTTP 200`, compressed `70.02 MB → 2.91 MB` (`24.02×`, `SHA-256 = OK`).

### 1.3 Linux `x86_64` Scenario-Based Suite (Debian 13 Xeon 8 cores, `dev @ 9e423cb`, `tensor_simd=avx2`)

Executed on an independent clean **Linux `x86_64`** VM (Debian 13 *trixie*, Intel Xeon 8 cores / 8 threads, `16,002 MiB` RAM, `rustc 1.101.0`, `libzstd 1.5.7`) via `./benchmarks/run.sh --profile standard --threads 1,8 --tipiti-objectives balanced,max-stream,archival --strict-tools` (`102/102` `SHA-256 = OK`, `tipiti_tensor_simd=avx2`; `MB` columns are `MiB`). Full scenario guide, reproduction steps, and collapsible 102-row audit tables: [Wiki — Linux `x86_64` Benchmark (`AVX2` + `TPQE v1`)](https://github.com/samuraisatoshi/tipiti/wiki/Benchmark-Linux-x86_64-AVX2-PQC).

| Public Corpus (Raw, 8T Xeon) | `zstd -3` (Enc) | `zstd -19` (Enc / Dec) | `xz -6` (Enc / Dec) | `tipiti balanced` (Enc / Dec) | `tipiti max-stream` (`4M` seek) | **`tipiti archival`** (`16M`) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `loghub_openssh` (`70.02 MB`) | `4.88 MB` (`1137.7`) | `2.86 MB` (`2.8 / 1434.1`) | `3.30 MB` (`12.1 / 572.8`) | **`2.91 MB`** (`216.5 / 684.4`) | **`2.42 MB`** (`66.2 / 697.1`) | **`2.14 MB`** (`6.5 / 391.3`) |
| `gharchive_ndjson` (`63.98 MB`) | `5.74 MB` (`1044.4`) | `3.82 MB` (`6.2 / 1361.2`) | `3.96 MB` (`14.1 / 552.6`) | **`4.19 MB`** (`250.1 / 714.0`) | **`3.72 MB`** (`33.5 / 707.5`) | **`3.37 MB`** (`10.9 / 430.5`) |
| `silesia` (`202.14 MB`) | `63.15 MB` (`980.9`) | `50.40 MB` (`8.4 / 696.9`) | **`47.21 MB`** (`12.6 / 457.0`) | `63.12 MB` (`254.9 / 684.2`) | `54.91 MB` (`30.4 / 747.1`) | `50.91 MB` (`9.0 / 639.6`) |
| `smollm2_bf16` (`256.60 MB`) | `200.70 MB` (`1284.3`) | `194.35 MB` (`12.8 / 265.1`) | `182.28 MB` (`8.8 / 179.8`) | **`180.77 MB`** (`450.0 / 652.8`) | **`177.08 MB`** (`25.0 / 728.6`) | **`171.20 MB`** (`10.8 / 669.7`) |
| `parakeet_mxfp4` (`356.35 MB`) | `341.44 MB` (`1312.5`) | `341.06 MB` (`15.8 / 779.9`) | `343.00 MB` (`15.4 / 224.7`) | **`334.27 MB`** (`488.5 / 432.9`) | **`333.60 MB`** (`136.4 / 450.4`) | **`333.55 MB`** (`49.5 / 467.5`) |
| `qwen25_bf16` (`942.32 MB`) | `733.39 MB` (`1649.0`) | `715.06 MB` (`11.2 / 269.3`) | `665.93 MB` (`11.4 / 257.8`) | **`663.07 MB`** (`532.3 / 655.0`) | **`648.85 MB`** (`40.2 / 643.8`) | **`628.02 MB`** (`16.1 / 706.2`) |

**Use-Case & Trade-Off Takeaways:**
- **Cold Archival (`archival` vs `zstd -19` / `xz -6`):** Wins **5/6** public corpora (`loghub_openssh` `32.68×`, `gharchive_ndjson` `19.00×`, all three AI checkpoints). On generic mixed bytes (`silesia`), `xz -6` (`47.21 MB`) and `zstd -19` (`50.40 MB`) beat `tipiti archival` (`50.91 MB`) because Tipiti preserves independent seekable blocks; `archival` encode RSS peaks at `1,197.8 MiB` (`qwen25_bf16` 8T) and `1,017.7 MiB` (`silesia` 8T).
- **Zero-Extraction Volume (`tipiti mount` NFSv3):** `zstd`, `xz`, `brotli`, `gzip`, and `lz4` are monolithic streams requiring full staging extraction before reading slices. `max-stream` (`L15, 4M` seekable blocks) still beats `zstd -19` and `xz -6` on **5/6** corpora at `450.4–728.6 MB/s` 8T decode, trading `0%–13%` vs `archival` size to eliminate scratch disk and thaw latency.
- **Hot AI & Log Pipelines (`balanced` vs `zstd -3` / `lz4 -1`):** On `qwen25_bf16`, `balanced` beats `xz -6` (`663.07` vs `665.93 MB`) and `zstd -3` (`-70.32 MB`) at **`532.3 MB/s`** encode (`47×` faster than `xz -6`). For ephemeral buffers where only raw encode speed matters, `lz4 -1` (`1,129–2,136 MB/s`) and `zstd -3` (`981–1,649 MB/s`) remain `2×–5×` faster.
- **Post-Quantum Encryption (`TPQE v1`):** Unlike external `gpg`/`age` wrappers that break random-access mounting, per-block PQC adds only `+1,987 B` (`+0.045%`) while preserving RAM-only `tipiti mount --identity` (see **§1.5**).

### 1.4 Compression Profiles & Block-Size Trade-Offs (`b851c31`, `SHA-256 = OK`)

Starting in `b851c31`, `tipiti create` exposes `--profile fast|balanced|max-stream|archival`, direct `--level 1..19` / `--block-size 64K..128M` overrides, and explicit zero-crate YAML config (`--config <file>` / `TIPITI_CONFIG`, `tipiti config init|check`). Increasing `zstd` level shrinks output sharply with minimal decode slowdown; larger independent blocks improve ratio at the cost of coarser random-access seek, higher RAM, and fewer parallel chunks.

**`gharchive_ndjson` (`63.98 MB` / `67,090,513 B`) — All Competitors vs Tipiti Profiles:**

| Tool / Profile | Platform (Threads) | Size (MB) | Ratio | Saved (%) | `Δ vs zstd -3` | Blocks | Enc (MB/s) | Dec (MB/s) | RSS Enc / Dec (MiB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `lz4 -1` | RPi 4 (4T) | `12.99` | `4.93×` | `79.70%` | `+7.25 MB` | stream | `403.1` | `388.2` | `27.9 / 27.4` |
| `pigz -6` / `gzip -6` | RPi 4 (4T) | `9.08` | `7.05×` | `85.81%` | `+3.34 MB` | stream | `63.2` | `256.1` | `4.1 / 1.7` |
| `zstd -3` *(baseline)* | RPi 4 (4T) | `5.74` | `11.15×` | `91.03%` | `0.00 MB` | stream | `74.0` | `277.1` | `66.6 / 5.9` |
| `tipiti fast` (`L1, 1M`) | Apple M5 (8T) | `5.16` | `12.40×` | `91.93%` | `-0.58 MB` | `65` | `89.5` | `1,359.3` | `153.5 / 32.4` |
| `tipiti balanced` (`L3, 4M`, default) | RPi 4 (4T) / M5 (8T) | **`4.19`** | **`15.27×`** | **`93.45%`** | **`-1.55 MB`** | `17` | `18.4` / `238.1` | `139.1` / `1,282.6` | `154.9/46.3` · `186.2/102.8` |
| `brotli -6` | RPi 4 (1T) / M5 (1T) | `4.07` | `15.73×` | `93.64%` | `-1.67 MB` | stream | `8.8` / `240.4` | `216.3` / `1,331.6` | `46.2/19.0` · `81.7/19.6` |
| `xz -6` | RPi 4 (4T) | `3.96` | `16.17×` | `93.82%` | `-1.78 MB` | stream | `4.1` | `165.7` | `349.2 / 92.9` |
| `zstd -19` | RPi 4 (4T) | `3.82` | `16.75×` | `94.03%` | `-1.92 MB` | stream | `1.6` | `269.3` | `233.7 / 12.1` |
| **`tipiti max-stream`** (`L15, 4M`) | RPi 4 (4T) / M5 (8T) | **`3.72`** | **`17.18×`** | **`94.18%`** | **`-2.01 MB`** | **`17`** | `4.1` / `55.3` | `142.0` / `1,321.3` | `404.4/46.2` · `807.0/104.2` |
| **`tipiti archival`** (`L19, 16M`) | RPi 4 (4T) / M5 (8T) | **`3.37`** | **`19.00×`** | **`94.74%`** | **`-2.37 MB`** | `4` | `2.6` / `18.1` | `143.4` / `1,365.0` | `508.5/171.8` · `570.8/193.6` |
| **`tipiti archival --block-size 32M`** | RPi 4 (4T) / M5 (8T) | **`3.14`** | **`20.35×`** | **`95.09%`** | **`-2.59 MB`** | `2` | `1.6` / `10.6` | `115.2` / `1,080.5` | `344.4/175.6` · `403.7/186.3` |
| **`tipiti archival --block-size 64M`** | Apple M5 (8T) | **`3.00`** | **`21.32×`** | **`95.31%`** | **`-2.74 MB`** | `1` | `5.7` | `787.2` | `406.1 / 181.2` |

**`loghub_openssh` (`70.02 MB` / `73,417,506 B`) — Raspberry Pi 4 ARM64 (4T):**

| Tool / Profile | Size (MB) | Ratio | Saved (%) | `Δ vs zstd -3` | Blocks | Enc (MB/s) | Dec (MB/s) | RSS Enc / Dec (MiB) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `zstd -3` *(baseline)* | `4.88` | `14.35×` | `93.03%` | `0.00 MB` | stream | `126.3` | `267.0` | `66.2 / 5.9` |
| `xz -6` | `3.30` | `21.25×` | `95.29%` | `-1.58 MB` | stream | `2.7` | `194.0` | `339.2 / 98.3` |
| `tipiti balanced` (`L3, 1M`, default) | `2.91` | `24.02×` | `95.84%` | `-1.97 MB` | `71` | `48.0` | `160.3` | `142.9 / 12.9` |
| `zstd -19` | `2.86` | `24.48×` | `95.92%` | `-2.02 MB` | stream | `0.4` | `346.6` | `319.1 / 11.9` |
| **`tipiti max-stream`** (`L15, 4M`) | **`2.42`** | **`28.89×`** | **`96.54%`** | **`-2.46 MB`** | **`18`** | **`9.3`** (`23×` vs `zstd -19`) | `162.5` | `408.4 / 34.3` |
| **`tipiti archival`** (`L19, 16M`) | **`2.14`** | **`32.68×`** | **`96.94%`** | **`-2.74 MB`** | `5` | `0.9` (`2.2×` vs `zstd -19`) | `152.4` | `513.6 / 105.6` |

- Outputs across ARM64 Cortex-A72 and Apple M5 are **byte-for-byte identical** (`max-stream`: `3,905,557 B`, `archival-16M`: `3,531,858 B`, `archival-32M`: `3,297,425 B`).
- `max-stream` (`L15, 4M`) beats `zstd -19`, `xz -6`, and `brotli -6` on **both** `gharchive_ndjson` and `loghub_openssh` while preserving `4 MiB` seekable blocks for `tipiti mount`.
- `archival --block-size 64M` packs `gharchive_ndjson` to **`3.00 MB` (`21.32×`)** — **`-21.5%` smaller than `zstd -19`** (`3.82 MB`) and **`-47.7%` smaller than `zstd -3`** (`5.74 MB`).

### 1.5 Post-Quantum Hybrid Encryption Overhead (`TPQE v1`, Linux `x86_64`)

`zstd`, `xz`, and `lz4` lack native encryption, and wrapping a compressed stream with `gpg` or `age` turns the archive into an opaque blob that breaks random-access mounting. Tipiti encrypts **per block** (`ML-KEM-1024 + X25519 + ChaCha20-Poly1305`), keeping `tipiti mount --identity` functional in RAM without writing plaintext to disk.

Measured on `gharchive_64m.ndjson` (`67,090,513 B`, `--no-dedup`, `--recipient` without passphrase, **median of 3 measured runs after 1 warmup** on the Debian 13 Xeon 8-core VM at `9e423cb`; size overhead `4,394,969 B → 4,396,956 B`, **`+1,987 B` / `+0.045%`** on both 1T and 8T):

| Threads | Operation | Unencrypted (median) | PQC `TPQE v1` (median) | Delta |
| ---: | --- | ---: | ---: | ---: |
| 1T | `create` | `0.7713 s` | `0.7719 s` | `+0.0006 s` (**`+0.08%`**) |
| 1T | `extract` | `0.1994 s` | `0.2068 s` | `+0.0074 s` (**`+3.72%`**) |
| 8T | `create` | `0.3099 s` | `0.2547 s` | `-0.0552 s` (`-17.81%`, KVM variance)* |
| 8T | `extract` | `0.0794 s` | `0.0853 s` | `+0.0059 s` (**`+7.49%`**) |

*All functional checks passed (`keygen` `0o600`, `TPQE` header at offset `64`, `list` without identity rejected with `exit=1`, `verify`/`extract` SHA-256 `MATCH`, `mount --serve-only --identity` clean startup and `SIGTERM` `exit=0`). Caveats: the 8T `create` `-17.81%` delta reflects KVM run-to-run spread (`plain: [0.3188, 0.3099, 0.2496] s`), not an encryption speedup; container privileges validated `--serve-only`, not a kernel `mount -t nfs` read.*

---

## 2. Public Broadcast Video (`Xiph.org Derf` Suite)

### 2.1 `v1.6.0` SIMD & Slice-Parallel Lossless (3 Y4M Clips)

Architecture verified with Spock formal spec (`lab/specs/TipitiVideoV6.tla`, `tlc-rs 0.3.0`: `9,952` states generated, `3,648` distinct, depth `17`, `0` errors across all 7 invariants). Zero new external Rust crates. Implemented via `video_simd.rs` (NEON/SSE2 border-padded half-pel ME/MC, single-plane `PaddedRef` on decode), `video_jls.rs` (64-bit Golomb-Rice LOCO-I), `video_v6.rs` (4-slice `TAG_V6_INTRA=7` + per-MB hybrid `TAG_V6_INTER=8` with zero-ME chroma reuse), and `extract_par.rs` (bounded-RAM parallel `tipiti extract`), keeping 100% backward compatibility with `v1.2–v1.5` `VID1`/`VID2` H5 archives.

Measured on **Apple M5** (10 cores: 4P+6E) using `target/release/tipiti` `1.6.0` vs `ffmpeg -c:v ffv1 -level 3 -g 1` and `Tipiti v1.5.0`:

| File | Original | `FFV1 L3` | `Tipiti v1.5.0` | **`Tipiti v1.6.0`** | Delta vs `FFV1 L3` | Enc MB/s | Extract MB/s | Verify MB/s | SHA-256 |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | :---: |
| `ducks_720p50.y4m` (120fr) | `165.89 MB` | `91.10 MB` (`186.3 / 223.1 MB/s`) | `87.95 MB` (`18.2 / 21.3 MB/s`) | **`90.80 MB`** (`45.26%`) | **`-0.29 MB`** | **`186.1`** | **`514.6`** (`2.31×` FFV1) | **`527.3`** | OK |
| `shields_720p50.y4m` (120fr) | `165.89 MB` | `85.72 MB` (`198.9 / 275.0 MB/s`) | `77.88 MB` (`22.9 / 24.4 MB/s`) | **`79.80 MB`** (`51.89%`) | **`-5.91 MB`** | **`244.4`** (`1.23×` FFV1) | **`288.3`** (`1.05×` FFV1) | **`329.6`** | OK |
| `pedestrian_1080p25.y4m` (60fr) | `186.62 MB` | `57.56 MB` (`307.9 / 341.2 MB/s`) | `56.44 MB` (`13.1 / 31.7 MB/s`) | **`58.18 MB`** (`68.83%`) | `+0.62 MB` | **`211.4`** | **`329.3`** | **`300.9`** | OK |
| **Total (3 Y4M clips)** | **`518.40 MB`** | **`234.38 MB`** (`54.79%`) | **`222.27 MB`** | **`228.78 MB`** (`55.87%`) | **`-5.58 MB`** | **`10×–16×` vs v1.5** | **`10×–24×` vs v1.5** | **`~7.0×` vs v1.5** | **100% OK** |
| `ducks_720p50.avi` (`VID1`) | `165.90 MB` | — | — | **`90.81 MB`** (`45.26%`) | — | `185.2` | `265.7` | `282.5` | OK |

- **Live TCP NFSv3 cold-stream (`tipiti mount --serve-only`, `127.0.0.1:49161`):** `ducks_720p50.y4m` (`165.89 MB`) streamed in **`0.682 s` (`243.1 MB/s`, `sha256_ok=true`, `97.6%` cache hit, `peak_inflight=79.1 MiB`)** — faster than `FFV1 L3` software decode (`223.1 MB/s`) and **`6.5×`** faster than `v1.5.0` cold mount (`37.4 MB/s`).
- **Metal 4 GPU vs NEON CPU ME micro-benchmark (9 pairs `ducks_720p50`):** 1-core NEON diamond + precomputed `vrhaddq_u8` half-pel ran in **`8.38 ms` (`0.93 ms/pair`)** vs Apple M5 Metal 4 full `17×17` search `9.96 ms` (`1.11 ms/pair`, `0` mismatches), confirming CPU SIMD as the optimal zero-overhead default for 720p/1080p.
- **Backward compatibility:** Verified `verify` + SHA-256 `extract` on `v1.4.0`/`v1.5.0` archives (`ducks_lossless.tipiti`, `ducks_balanced.tipiti`, `stream_demo.tipiti`).

### 2.2 Lossless AVI `I420` + 5.1 24-bit Audio (`525.00 MB` vs `FFV1 L3 + FLAC`)

Real uncompressed `I420` `.avi` clips from **Xiph.org Derf's Collection** (`pedestrian_area_1080p25.y4m`, `ducks_take_off_420_720p50.y4m`, `720p50_shields_ter.y4m`) muxed with active **6-channel 24-bit 48 kHz** slices from mastered `BigBuckBunny-surround.flac`. Measured directly with the compiled Rust release binary (`target/release/tipiti`, `v1.2.0`, 10 CPU cores, `--no-dedup`). All 3 archives routed to `auto/vid` and passed **100% byte-exact SHA-256 `.avi` reconstruction** (`verify` + `extract --max-output 4G`).

| Real Video (`.avi` `I420` + 5.1 24-bit) | Original | `FFV1 L3 + FLAC` | **`Tipiti v1.2.0`** | Delta (Tipiti vs FFV1) | Encode / Decode |
| --- | ---: | ---: | ---: | --- | ---: |
| `pedestrian_area` (1080p, 60 fr) | `188.70 MB` (`188,700,510 B`) | `58.21 MB` (`69.15%` saved) | **`57.40 MB`** (`69.58%` saved) | **`-0.81 MB`** (`+0.43%`) | `23.42 / 46.06 MB/s` |
| `ducks_take_off` (720p, 120 fr) | `168.33 MB` (`168,334,710 B`) | `91.65 MB` (`45.55%` saved) | **`89.08 MB`** (`47.08%` saved) | **`-2.58 MB`** (`+1.53%`) | `39.31 / 30.47 MB/s` |
| `shields` (720p, 120 fr) | `167.97 MB` (`167,965,950 B`) | `86.15 MB` (`48.71%` saved) | **`78.84 MB`** (`53.06%` saved) | **`-7.30 MB`** (`+4.35%`) | `40.32 / 34.18 MB/s` |
| **Total (3 clips)** | **`525.00 MB`** (`525,001,170 B`) | **`236.01 MB`** (`55.05%` saved) | **`225.31 MB`** (`57.08%` saved) | **`-10.69 MB`** (`+2.04%`) | **`31.81 / 36.12 MB/s`** |

*(Reference: blind `zstd -T0 -3` compressed the same `525.00 MB` to `360.99 MB`, `31.24%` saved.)*

### 2.3 Opt-In Lossy DCT Ladder (3 Y4M Clips, `518.40 MB`)

Lossless remains the default everywhere. Opt-in `--lossy near|high|balanced|streaming` applies intra/block-DCT strictly to uncompressed media (`enc == dec`, zero drift):

| Preset / Reference | Original | Compressed | Space Saved | PSNR (Y / UV) | SSIM (Y) | Throughput (enc / dec) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Tipiti `near` (`q92`, HEVC-`T8` DCT) | `518.40 MB` | `165.94 MB` | `67.99%` | `49.03 / 47.26 dB` | `0.99608` | `60.5 / 390.7 MB/s` *(8c)* |
| Tipiti `high` (`q82`, HEVC-`T8` DCT) | `518.40 MB` | `109.80 MB` | `78.82%` | `44.31 / 43.96 dB` | `0.98913` | `62.4 / 414.7 MB/s` *(8c)* |
| Tipiti `balanced` (`q68`, HEVC-`T8` DCT) | `518.40 MB` | `62.54 MB` | `87.94%` | `40.50 / 41.39 dB` | `0.97609` | `56.2 / 347.5 MB/s` *(8c)* |
| Tipiti `streaming` (`q52`, HEVC-`T8` DCT) | `518.40 MB` | `36.17 MB` | `93.02%` | `38.04 / 39.50 dB` | `0.96188` | `65.3 / 516.5 MB/s` *(8c)* |
| `libx264 fast CRF 18` *(delivery ref)* | `518.40 MB` | `16.88 MB` | `96.74%` | `37.60 dB` | — | `142.7 / 903.7 MB/s` |
| `libx264 fast CRF 23` *(delivery ref)* | `518.40 MB` | `6.59 MB` | `98.73%` | `35.36 dB` | — | `145.4 / 1,163.2 MB/s` |
| `libx264 fast CRF 28` *(delivery ref)* | `518.40 MB` | `3.16 MB` | `99.39%` | `32.96 dB` | — | `171.1 / 1,455.8 MB/s` |

---

## 3. Public 16-bit Camera Photography (`imagecompression.info/test_images/rgb16bit.zip`)

Real high-resolution 16-bit camera images (including Hasselblad H3D II-39 and Leaf Aptus 65), verified on Apple M5 with 100% SHA-256 round-trip parity:

| Photo / Bundle | Raw Size | Route | `zstd -T0 -3` | `PNG 16-bit` | `FFV1 L3` | **`tipiti v1.1.0`** | Create / Verify | Peak RSS |
|---|---:| :---: |---:|---:|---:|---:|---:|---:|
| `big_building.ppm` (Hasselblad) | `234.3 MB` | `auto/r16` | `2.94%` | `13.94%` | `26.22%` | **`27.30%`** (`170.4 MB`) | `59.7 / 587.7 MB/s` | `151.2 MiB` |
| `big_tree.ppm` (Leaf Aptus) | `166.2 MB` | `auto/r16` | `4.43%` | `12.20%` | `20.57%` | **`21.44%`** (`130.6 MB`) | `59.6 / 696.6 MB/s` | `151.0 MiB` |
| `leaves_iso_1600.ppm` | `36.1 MB` | `auto/r16` | `4.92%` | `11.47%` | `20.50%` | **`21.34%`** (`28.4 MB`) | `56.3 / 246.1 MB/s` | `154.6 MiB` |
| `flower_foveon.ppm` | `20.6 MB` | `auto/r16` | `19.60%` | `24.17%` | `39.00%` | **`41.16%`** (`12.1 MB`) | `61.4 / 123.3 MB/s` | `125.7 MiB` |
| `deer.ppm` | `64.1 MB` | `zstd/raw` | `16.85%` | `7.92%` | `10.97%` | **`16.80%`** (`53.3 MB`) | `49.7 / 1,525.2 MB/s` | `170.8 MiB` |
| `cathedral.ppm` | `36.1 MB` | `auto/r16` | `12.33%` | `16.08%` | `25.99%` | **`26.93%`** (`26.4 MB`) | `57.7 / 216.6 MB/s` | `152.8 MiB` |
| Full directory (15 files) | `941.2 MB` | `auto/r16` + `zstd/raw` | `11.94%` (`828.8 MB`) | — | — | **`29.75%`** (`661.3 MB`) | `62.9 / 622.7 MB/s` | `200.8 MiB` |

---

## 4. Real AI Model Checkpoints (`GGUF` & `Safetensors`)

Measured read-only on Apple M5 (`auto/tns`, 100% SHA-256 bit-exact parity). For reproducible public Hugging Face checkpoint runs (`smollm2_bf16`, `parakeet_mxfp4`), see **§1.1**.

| Model / Blob | Detected Format | Raw Size | `zstd -T0 -3` Saved | **`tipiti` Saved** | Extra Savings vs `zstd -3` |
|---|---|---:|---:|---:|---:|
| Ollama `sha256-a2783e01...` | Safetensors `BF16` | `50.6 MiB` | `21.34%` | **`29.78%`** (`35.5 MiB`) | **`-4.28 MiB`** |
| Ollama `sha256-75cbbf43...` | Safetensors `BF16` | `256.0 MiB` | `23.77%` | **`31.34%`** (`175.8 MiB`) | **`-19.38 MiB`** |
| Ollama `sha256-fc910f95...` | Safetensors MLX `NVFP4` | `31.6 MiB` | `5.23%` | **`5.26%`** (`30.0 MiB`) | `-0.01 MiB` (zero bloat) |
| Ollama `glm-ocr` | GGUF v3 (`BF16`+`F16`+`F32`) | `2.07 GiB` | `22.51%` | **`24.70%`** (`1.56 GiB`) | **`-46.42 MiB`** |
| `embeddinggemma-300M-Q8_0.gguf` | GGUF v3 (`Q8_0`+`F32`) | `318.1 MiB` | `6.09%` | **`7.51%`** (`294.2 MiB`) | **`-4.52 MiB`** |
| `gpt-oss-20b-MXFP4.gguf` | GGUF v3 (`MXFP4`+`Q8_0`+`F32`) | `11.28 GiB` | `5.33%` | **`9.57%`** (`10.20 GiB`) | **`-489.43 MiB`** |

*Note on `--max-output`:* `extract` enforces a `1G` default anti-zip-bomb guard; pass `--max-output 2G` (or `4G`) when extracting files/archives larger than `1 GiB`.

### 4.1 Tensor SIMD Acceleration (`CD-111`, NEON / SSE2 / runtime AVX2)

Zero-dependency `std::arch` kernels (`tensor_simd.rs` + `tensor_simd_x86.rs`) vectorize `BF16`, `F32`, `MXFP4`, and stride-2/stride-4 byte-shuffle pre-transforms while preserving exact compressed byte sizes and source SHA-256 parity.

**Apple M5 (pure 64 MiB kernel micro-benchmark, `rustc -O`, 5 iterations):**

| Kernel (`64 MiB`) | Scalar | NEON | Speedup |
| --- | ---: | ---: | ---: |
| `bf16_split` | `2.30 GiB/s` (`27.17 ms`) | **`30.61 GiB/s` (`2.04 ms`)** | **`13.3×`** |
| `bf16_join` | `3.93 GiB/s` (`15.92 ms`) | **`38.50 GiB/s` (`1.62 ms`)** | **`9.8×`** |
| `f32_split` | `2.61 GiB/s` (`23.94 ms`) | **`27.95 GiB/s` (`2.24 ms`)** | **`10.7×`** |
| `mxfp4_split` | `1.55 GiB/s` (`40.24 ms`) | **`14.14 GiB/s` (`4.42 ms`)** | **`9.1×`** |

**Raspberry Pi 4 Cortex-A72 (end-to-end `tipiti create` / `extract`, `--no-dedup`, `src_ok=OK`):**

| Public Checkpoint | Compressed Size (Unchanged) | Metric | Scalar `v1.7.0` | **NEON `tensor_simd`** | Delta |
| --- | ---: | --- | ---: | ---: | ---: |
| `smollm2_135m_bf16.safetensors` (`269.1 MB`) | `189,547,024 B` | 1T enc / dec | `7,597 / 2,918 ms` | **`6,805 / 2,622 ms`** | **`-10.4% / -10.1%`** |
| `smollm2_135m_bf16.safetensors` (`269.1 MB`) | `189,547,024 B` | 4T enc / dec | `8,920 / 1,924 ms` | `8,891 / 1,859 ms` | `-0.3% / -3.4%` |
| `parakeet_0.6b_mxfp4.gguf` (`373.7 MB`) | `350,511,148 B` | 1T enc / dec | `5,887 / 5,564 ms` | **`5,612 / 4,349 ms`** | **`-4.7% / -21.8%`** |
| `parakeet_0.6b_mxfp4.gguf` (`373.7 MB`) | `350,511,148 B` | 4T enc / dec | `4,497 / 3,961 ms` | `4,519 / 3,321 ms` | `+0.5% / -16.2%` |

*4T encode on Cortex-A72 is bounded by `libzstd` and SD/NVMe I/O rather than plane shuffle.*

**Linux `x86_64` Xeon 8 cores (`59f9e81` scalar → `9e423cb` `AVX2`, `36/36` byte-exact size parity):**

| Scope (`8T` / Aggregate) | Metric (`59f9e81` → `9e423cb`) | Encode Δ | Decode Δ | Size Parity |
| --- | --- | ---: | ---: | :---: |
| `smollm2_bf16` (`8T balanced`) | Enc `386.3 → 450.0` · Dec `589.7 → 652.8 MiB/s` | **`+16.5%`** | **`+10.7%`** | `189,547,024 B` (same) |
| `parakeet_mxfp4` (`8T balanced`) | Enc `457.0 → 488.5` · Dec `366.7 → 432.9 MiB/s` | **`+6.9%`** | **`+18.1%`** | `350,511,148 B` (same) |
| `qwen25_bf16` (`8T balanced`) | Enc `444.0 → 532.3` · Dec `555.8 → 655.0 MiB/s` | **`+19.9%`** | **`+17.8%`** | `695,281,445 B` (same) |
| Aggregate tensors (`8T balanced`) | Total raw bytes / total time | **`+16.2%`** | **`+16.9%`** | `36/36` same |
| Aggregate tensors (`8T max-stream`) | Total raw bytes / total time | `+7.9%` | **`+45.8%`** | `36/36` same |
| Aggregate tensors (`8T archival`) | Total raw bytes / total time | `+2.4%` | **`+20.9%`** | `36/36` same |

*Single-run KVM comparison (also includes changes between `59f9e81` and `9e423cb`); on `parakeet_mxfp4` 8T, `max-stream` (`-2.3%`) and `archival` (`-6.9%`) encode fluctuated slightly below baseline. Full breakdown including 1T, RSS, and competitor variance: [Wiki — Linux `x86_64` Benchmark (`AVX2` + `TPQE v1`)](https://github.com/samuraisatoshi/tipiti/wiki/Benchmark-Linux-x86_64-AVX2-PQC).*

---

## 5. Public Cinema 5.1 Audio (`BigBuckBunny-surround.wav`) & PCM Stress Tests

Measured on Apple M5 (`auto/pcm`, 100% SHA-256 parity):

| Audio File | Raw Size | `zstd -T0 -3` | `FLAC` | **`tipiti v1.1.0`** | Create / Verify | Peak RSS |
|---|---:|---:|---:|---:|---:|---:|
| `BigBuckBunny-surround.wav` (real 6-ch 24-bit, `596.5 s`) | `515.3 MB` | `24.95%` (`386.8 MB`) | **`55.12%`** (`231.3 MB`) | **`52.20%`** (`246.3 MB`) | `3.18 s` create | OK |
| `audio_250mb_stereo_24bit.wav` *(synthetic 2-ch 24-bit)* | `262.1 MB` | `5.69%` | **`23.85%`** | **`21.65%`** (`205.3 MB`) | `211 / 1,701 MB/s` | `20.0 MiB` |
| `audio_1gb_51_24bit.wav` *(synthetic 6-ch 24-bit, `--max-output 2G`)* | `1.05 GB` | `35.16%` | `36.82%` | **`48.64%`** (`539.2 MB`) | `165 / 2,130 MB/s` | `17.4 MiB` |

### 5.1 `auto/pcm` v2 Adaptive LPC + Partitioned Rice (`ietf-wg-cellar/flac-test-files/subset`, `CC0-1.0`)

Measured with real `./target/release/tipiti` (`--no-dedup --threads 1`, Apple M5) across **56 unique `16/24-bit` WAV tracks** (`255.34 MiB` raw WAV, `1..8` channels, **100% SHA-256 bit-exact parity**) decoded from the **IETF CELLAR FLAC Decoder Testbench** ([`ietf-wg-cellar/flac-test-files`](https://github.com/ietf-wg-cellar/flac-test-files), Martijn van Beurden, `CC0-1.0` Public Domain; design inspired by [RFC 9639](https://www.rfc-editor.org/rfc/rfc9639)). Skipped the 8 excluded `8/12/20-bit`, wasted-bits, and predictor-overflow stress files (`14, 22, 23, 37, 61–64`).

| Profile / Codec (`1T`, 56 tracks) | Compressed Size | Space Saved | `Δ vs balanced` | Enc / Dec (`MiB/s`) | Notes |
| --- | ---: | ---: | ---: | ---: | --- |
| `tipiti balanced` (`FORMAT_VER = 1`) | `128.41 MiB` (`134,646,139 B`) | `49.71%` | baseline | **`165.6 / 292.5`** | Fast default (fixed `k=1..3`, byte-plane MDL) |
| **`tipiti max-stream`** (`FORMAT_VER = 2`) | **`115.45 MiB`** (`121,063,136 B`) | **`54.78%`** | **`-10.09%`** | `4.9 / 144.1` | Beats `balanced` on **56/56** tracks (median **`-12.63%`**) & `FLAC -8` on **52/56** |
| **`tipiti archival`** (`FORMAT_VER = 2`) | **`115.33 MiB`** (`120,927,273 B`) | **`54.83%`** | **`-10.19%`** | `3.1 / 143.9` | Adds `16M` block window + `zstd -19` fallback |
| `FLAC -8` (`flac` CLI ref) | `114.29 MiB` (`119,846,331 B`) | `55.24%` | `-10.99%` | `87.7 / 255.1` | Monolithic stream ref (no unified archive mount) |

*Provenance & trade-offs:* The `subset/` testbench consists of short conformance clips (several sharing similar musical excerpts), so treat these ratios as **conformance/codec-delta evidence** rather than a full music-catalog benchmark. `balanced` (v1) stays the default for **`34×` faster encode** and **`2×` faster decode**, while `max-stream`/`archival` (v2) trade encode CPU (running both v2 LPC and v1 `zstd -15`/`-19` per channel group for Zero-Regret MDL) for near-`FLAC -8` density with independent seekable `tipiti mount` blocks.

---

## 6. High-Throughput Multi-Client Streaming Mount (`tipiti mount v1.4.0`–`v1.6.0`)

Measured on Apple M5 (10 cores, 32 GiB RAM) over loopback NFSv3 TCP (`--serve-only`, `depth=16 × 1 MiB`) with **100% SHA-256 parity** and zero disk extraction. Animated architecture walkthrough: [`docs/assets/tipiti-v14-streaming-mount-en-US.mp4`](assets/tipiti-v14-streaming-mount-en-US.mp4) ([GIF preview](assets/tipiti-v14-streaming-mount-en-US.gif)) · Portuguese edition: [`docs/assets/tipiti-v14-streaming-mount-pt-BR.mp4`](assets/tipiti-v14-streaming-mount-pt-BR.mp4).

### 6.1 Public Xiph.org Cold TCP NFSv3 (`v1.6.0`)

- **`ducks_720p50.y4m` (`165.89 MB`, `127.0.0.1:49161`, `--serve-only`):** streamed in **`0.682 s` (`243.1 MB/s`, `sha256_ok=true`, `97.6%` cache hit, `peak_inflight=79.1 MiB`)** — faster than `FFV1 L3` software decode (`223.1 MB/s`) and **`6.5×`** faster than `v1.5.0` cold mount (`37.4 MB/s`).

### 6.2 `v1.3.0` vs `v1.4.0` Local Multi-File Stress Bundle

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

### 6.3 Parameterized `--buffer-size` Sweep, Reverse Playback & Oversized Hot-Slot (`video_1080p.avi`)

| Mode / Configuration | Cold | Warm | Hits | Misses | Prefetched | Evictions | Peak Buffer |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `--buffer-size auto` *(cache 1 GiB)* | **`224.41 MB/s`** *(1,663.5 ms)* | **`2,344.90 MB/s`** *(159.2 ms)* | `690` (`95.8%`) | `1` | `3` | `0` | `356.0 MiB` |
| `--buffer-size 32M` *(cache 1 GiB)* | `119.42 MB/s` *(3,125.8 ms)* | `2,206.48 MB/s` *(169.2 ms)* | `680` (`94.4%`) | `4` | `0` | `0` | `356.0 MiB` |
| `--buffer-size 128M` *(cache 1 GiB)* | `218.37 MB/s` *(1,709.5 ms)* | `2,226.87 MB/s` *(167.6 ms)* | `687` (`95.4%`) | `1` | `3` | `0` | `356.0 MiB` |
| `--buffer-size 256M` *(cache 1 GiB)* | `212.98 MB/s` *(1,752.7 ms)* | `2,168.72 MB/s` *(172.1 ms)* | `690` (`95.8%`) | `1` | `3` | `0` | `356.0 MiB` |
| `--cache-size 256M --buffer-size 128M` | **`204.26 MB/s`** *(1,827.5 ms)* | — | `320` (`88.9%`) | `1` | `3` | **`2`** | **`178.0 MiB`** |
| Reverse (`GOP 3→2→1→0`, `256M`) | `[818.01, 750.68, 0.49, 0.37]` ms | — | `2` (`50.0%`) | `2` | `2` | `0` | `356.0 MiB` |
| Oversized GOP (`--cache-size 32M`, 10 MiB) | `13.42 MB/s` *(781.1 ms, `10.2×` vs `v1.3.0`)* | — | `9` (`90.0%`) | `1` | `0` | `0` | hot-slot |

### 6.4 Multi-Client Concurrency, Fairness & Resource Caps

| Scenario | Total Volume | Result | `VfsStats` Highlights |
| --- | ---: | --- | --- |
| 6 concurrent clients on same 1080p AVI | `2.24 GB` *(SHA-256 ok)* | **`1,120.12 MB/s`** aggregate *(1,847.5–1,853.0 ms/client)* | `hits=2,128 [98.5%]`, `misses=1`, `coalesced=31`, `streams=6`, `peak_inflight=267.0 MiB` |
| 2 opposite playheads on same AVI (`0→1` vs `3→2`) | `1.0 MiB` reads | fwd `[916.63, 0.14]` ms / rev `[977.37, 0.21]` ms | `streams=2`, **`cancelled=0`**, `misses=2`, `prefetched=2` |
| Fairness (*flooder* AVI vs light HTML+MP4) | 20 light reads | **`p50 = 0.05 ms`** *(19/20 in `0.04–0.47 ms`)* | `streams=4`, `decode_waits=1`, `hits=341 [89.7%]` |
| Tight cap (`256M` cache / `128M` buf / `4` workers) × 4 | `1.49 GB` *(SHA-256 ok)* | **`700.41 MB/s`** aggregate *(2,090.7–2,095.9 ms/client)* | **`peak_buf=178.0 MiB`**, **`peak_inflight=178.0 MiB`**, `misses=1`, `evictions=2` |

### 6.5 Live Kernel VFS Mount (macOS `/sbin/mount_nfs`)

Verified directly through macOS 27.2.1 `/sbin/mount_nfs` over loopback `127.0.0.1` (`vers=3,tcp,ro`):
- `cloud_logs.log`, `cinema_rgb16.raw`, `kodim23_rgb16.ppm`, and `embeddinggemma-300M-Q8_0.gguf` all passed **100% SHA-256 match** read straight from the mounted virtual disk.
- Write attempts rejected with `Read-only file system` (`NFS3ERR_ROFS`).
- `SIGTERM` cleanly unmounted and stopped the loopback server (`exit code 0`).

---

## 7. Broad Media Format Coverage & Opt-In Lossy QA (`v1.5.0`)

Lossless (`SHA-256` bit-exact) remains the default everywhere. Opt-in `--lossy near|high|balanced|streaming`, `--quality 1..100`, and `--lossy-scope all|video|image|audio` apply strictly to uncompressed media — **never** to logs, NDJSON, structs, binaries, or AI tensors (`protected=N`). Alpha channels in RGBA images (including IEEE-754 32-bit float OpenEXR alpha) remain **100% lossless** in every mode.

### 7.1 Multi-Format Video CLI (`AVI`, `Y4M`, `MOV`, `MKV`) & Live Streaming Mount

| File / Format *(local QA fixtures)* | Original | Lossless (`auto/vid` / MDL) | Opt-In Lossy (`lossy/vid`) | Delta / Mount Cold Throughput |
| --- | ---: | ---: | ---: | --- |
| `video_1080p.avi` (120f `I420`) | `373.30 MB` | `11.91 MB` (`96.81%`, `42.9/224.0 MB/s`) | `bal`: `10.39 MB` (`97.22%`, `236.1/1,644.4 MB/s`) · `str`: **`7.54 MB` (`97.98%`)** | Cold mount: `172.9` → **`694.1 MB/s` (`4.0×` faster)** |
| `sample.y4m` (30f `420`) | `93.31 MB` | `2.90 MB` (`96.89%`, `18.6/104.2 MB/s`) | `bal`: `2.45 MB` (`97.37%`, `61.6/504.1 MB/s`) | `-0.45 MB`, `4.8×` faster verify |
| `sample_422p10.y4m` (30f 10-bit) | `248.83 MB` | `8.02 MB` (`96.78%`, `569.0/1,650.4 MB/s`) | `bal`: `2.67 MB` (`98.93%`, `193.4/1,653.9 MB/s`) | **`-5.35 MB` (`3.0×` smaller)** |
| `sample_v210.mov` (30f 10-bit) | `165.89 MB` | `6.71 MB` (`95.96%`, `zstd/raw` MDL) | `bal`: `2.69 MB` (`98.38%`, `105.9/691.7 MB/s`) | **`-4.02 MB` (`2.5×` smaller)** |
| `sample_raw.mkv` (30f `I420`) | `93.31 MB` | `2.90 MB` (`96.89%`, `17.6/97.4 MB/s`) | `bal`: `2.46 MB` (`97.37%`, `55.3/518.2 MB/s`) | `-0.44 MB`, `5.3×` faster verify |

### 7.2 Broad Image Formats (`PPM`/`PGM`, `BMP`, `TGA`, `TIFF`, `DNG`, `DPX`, `OpenEXR`, `.raw`) — Alpha Always Lossless

Local fixtures derived from `cinema_rgb16.raw` (`1024×768` RGB48) and `sensor_bayer14.raw` (`2048×1536` 14-bit Bayer), including `ffmpeg`-encoded `TIFF` and 10-bit `DPX`. Every lossless file passed **100% SHA-256 parity**; every RGBA format had **`0` mismatched alpha bytes** in lossy mode.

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

### 7.3 Broad Audio Formats (`WAV`, `RF64`, `AIFF`, `AIFC`, `CAF`) — Lossless LPC/Float vs Opt-In MDCT-1024

*Note:* The `studio_*` and `broadband_24.wav` tracks below are synthetic/generated QA tones used to test container format coverage and MDCT-1024 SNR ladders; for real mastered cinema audio, see **§5** (`BigBuckBunny-surround.wav`).

| File / Format (48 kHz, synthetic QA) | Original | Lossless (`auto/pcm` / `auto/aud`) | `--lossy balanced` (`q68`) | SNR (`bal`) | Enc / Ver (lossless) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `studio_16.wav` (2ch 16-bit) | `1.92 MB` | `0.07 MB` (`96.51%`, `auto/pcm`) | `0.59 MB` (`69.25%`) | `38.55 dB` | `99.1 / 136.2 MB/s` |
| `studio_24.wav` (2ch 24-bit) | `2.88 MB` | `0.22 MB` (`92.49%`, `auto/pcm`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `157.5 / 278.4 MB/s` |
| `studio_32f.wav` (2ch float32) | `3.84 MB` | `0.25 MB` (`93.57%`, `auto/aud`) | `0.38 MB` (`90.05%`) | `38.55 dB` | `378.6 / 439.6 MB/s` |
| `studio_24.rf64` (2ch 24-bit) | `2.88 MB` | `0.14 MB` (`94.97%`, `auto/aud`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `232.2 / 282.5 MB/s` |
| `studio_24.aiff` (2ch 24-bit BE) | `2.88 MB` | `0.14 MB` (`94.97%`, `auto/aud`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `197.5 / 212.1 MB/s` |
| `studio_32f.aifc` (2ch `fl32`) | `3.84 MB` | `0.25 MB` (`93.57%`, `auto/aud`) | `0.38 MB` (`90.05%`) | `38.55 dB` | `391.9 / 443.1 MB/s` |
| `studio_24.caf` (2ch 24-bit) | `2.88 MB` | `0.14 MB` (`94.97%`, `auto/aud`) | `0.38 MB` (`86.85%`) | `38.55 dB` | `209.4 / 238.3 MB/s` |
| `surround51_24.caf` (6ch 5.1) | `8.64 MB` | `0.26 MB` (`96.99%`, `auto/aud`) | `0.64 MB` (`92.56%`) | `38.87 dB` | `387.4 / 570.6 MB/s` |
| `broadband_24.wav` *(pink + tones)* | `2.88 MB` | `2.08 MB` (`27.68%`, `zstd -3`: `1.15%`) | **`0.69 MB` (`76.02%`)** | **`38.27 dB`** | — |

*`broadband_24.wav` MDCT-1024 preset ladder: `near` (`q92`) `1.12 MB` (`61.26%` saved, **`53.54 dB`**), `high` (`q82`) `0.89 MB` (`69.20%`, **`45.65 dB`**), `balanced` (`q68`) `0.69 MB` (`76.02%`, **`38.27 dB`**), `streaming` (`q52`) `0.43 MB` (`85.05%`, **`31.19 dB`**). On clean harmonic stems, lossless LPC already outperforms fixed-band MDCT, so lossless remains recommended for clean stems while MDCT targets broadband/noisy/foley tracks. Live 5-track studio NFSv3 mount (`21.12 MB`): lossless `1.01 MB` (`363.6 MB/s`) vs balanced `2.16 MB` (`225.4 MB/s`).*

### 7.4 Non-Media Lossless Protection Contract

- Verified by `crates/tipiti-cli/tests/lossy_contract.rs`: logs, NDJSON, text/code, binary structs, executables, and AI tensors are **never** altered even under `--lossy streaming` (`protected=N` reported on `create`).
- Pre-compressed formats (`MP4`/`H.264`/`HEVC`/`AV1`, `PNG`, `JPEG`, `WebP`, `FLAC`, `MP3`, `OGG`, A-law WAV, RLE TGA/DPX, compressed TIFF/EXR) stay `store/raw` or `zstd/raw`.

---

## 8. Real Executables, Shared Libraries & Fat Mach-O (`auto/bin`, 24-Binary macOS Suite)

Measured directly with the compiled Rust release binary (`target/release/tipiti`, `v1.3.0`, `--no-dedup`) across **24 real-world local macOS binaries + incompressible control** (`108,794,466 B` total: Rust/C/C++/Go ARM64 executables, ARM64 `.dylib` libraries, Universal Fat Mach-O binaries, `.rlib`, TrueType fonts, Tesseract OCR data, SQLite DB, and a 2 MiB deterministic pseudo-random control). All 24 archives passed `verify` and **100% SHA-256 `extract` parity**.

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

---

## 9. Hardware Auto-Probe (`tipiti probe`)

Measured on Apple M5 (10 CPU cores, 10 GPU cores Metal 4, 32 GiB unified memory, macOS 27.2.1):
- **CPU:** 10 cores — `12.08 GB/s` peak multi-core `zstd -3` block throughput.
- **GPU (Metal 4 zero-copy unified memory):** 64 MiB dedup fingerprinting at **`56.05 GB/s`** (`1.12 ms` vs `9.10 ms` 10-core CPU, `parity_ok=true`).

---

## 10. Historical Local & Synthetic Regression Micro-Benchmarks

> **Provenance note:** The tables below use internal local/synthetic regression fixtures (such as `cloud_logs.log` and a generated `440 Hz` sine wave `sample_24bit.wav`) kept solely for version-to-version traceability. For external engineering evaluation, use the reproducible public corpora in **§1–§5**.

### 10.1 Early Multi-Domain Matrix (`v1.0.0`, Apple M5)

| File / Domain | Tipiti Route | Raw Size | `zstd -T0 -3` Saved | **`tipiti` Saved** (Final Size) | Create / Verify | SHA-256 | Live `mount` |
|---|---|---:|---:|---:|---:|---|---|
| `cloud_logs.log` (40k local lines) | `auto/log` | `4.64 MB` | `86.21%` | **`98.85%`** (`53.1 KB`) | `0.013s` / `0.007s` | OK | **OK** |
| `telemetry.ndjson` (1.5k local rows) | `zstd/col` | `257.5 KB` | `84.40%` | **`96.85%`** (`8.1 KB`) | `0.006s` / `0.005s` | OK | — |
| `kodim23_rgb16.ppm` (Kodak `P6`, expanded)* | `zstd/raw` (MDL) | `2.36 MB` | `57.37%` | **`57.35%`** (`1.01 MB`) | `0.034s` / `0.006s` | OK | **OK** |
| `cinema_rgb16.raw` (local RGB48) | `auto/r16` | `4.72 MB` | `3.52%` | **`58.74%`** (`1.95 MB`) | `0.047s` / `0.015s` | OK | **OK** |
| `sensor_bayer14.raw` (local 14-bit RGGB) | `auto/r16` | `6.29 MB` | `15.25%` | **`56.46%`** (`2.74 MB`) | `0.053s` / `0.029s` | OK | — |
| `kodim23.png` (pre-compressed Kodak) | `store/raw` | `557.6 KB` | `-0.01%` | **`-0.04%`** (`557.8 KB`) | `0.005s` / `0.004s` | OK | — |
| `sample_1080p.mp4` (`ffmpeg` H.264) | `store/raw` | `1.71 MB` | `0.03%` | **`-0.02%`** (`1.71 MB`) | `0.006s` / `0.004s` | OK | — |
| `sample_24bit.wav` *(synthetic 440 Hz sine)* | `auto/pcm` | `1.44 MB` | `99.56%` | **`99.79%`** (`2.97 KB`) | `0.008s` / `0.004s` | OK | — |
| `embeddinggemma-300M-Q8_0.gguf` | `auto/tns` | `318.1 MiB` | `6.09%` | **`7.51%`** (`294.2 MiB`) | `0.671s` / `0.091s` | OK | **OK** |

*\*Because `kodim23_rgb16.ppm` was expanded from 8-bit PNG (`http://r0k.us/graphics/kodak/kodak/kodim23.png`), Zero-Regret MDL automatically chose `zstd/raw` (`1.01 MB`), beating both 16-bit PNG (`1.20 MB` / `49.20%` saved) and `FFV1 L3` (`1.41 MB` / `40.43%` saved).*

### 10.2 Local 16-bit RAW Media vs Lossless Codecs (`v1.0.0`)

| Dataset | Raw Size | `zstd -T0 -3` | `PNG 16-bit` | `FFV1 level 3` | **`tipiti v1.0.0`** |
|---|---:|---:|---:|---:|---:|
| `cinema_rgb16.raw` (`1024×768` RGB48) | `4.72 MB` | `4.55 MB` (`3.52%`) | `3.05 MB` (`35.37%`) | `2.01 MB` (`57.36%`) | **`1.95 MB` (`58.74%`)** |
| `kodim23_rgb16.ppm` (Kodak `P6` 16-bit) | `2.36 MB` | `1.01 MB` (`57.37%`) | `1.20 MB` (`49.20%`) | `1.41 MB` (`40.43%`) | **`1.01 MB` (`57.35%`)** |

### 10.3 Specialized Local Text Templates (`auto/tpl`) & Binary Structs (`auto/str`) (`v1.1.0`)

| File / Domain *(local fixtures)* | Route | Raw Size | `zstd -T0 -3` | `Tipiti v1.0.0` | **`tipiti v1.1.0`** | SHA-256 |
|---|---|---:|---:|---:|---:|---|
| `backend_uuid.log` (UUIDv4 + hex spans) | `auto/tpl` | `2.64 MB` | `66.09%` (`896.7 KB`) | `66.24%` (`892.5 KB`) | **`75.46%`** (`648.9 KB`) | OK |
| `orders_dump.sql` (quoted enums + UUIDs) | `auto/tpl` | `2.22 MB` | `72.40%` (`613.8 KB`) | `72.62%` (`608.8 KB`) | **`76.17%`** (`530.0 KB`) | OK |
| `iot_telemetry.bin` (64B hdr + 48B structs) | `auto/str` | `2.40 MB` | `36.11%` (`1.53 MB`) | `36.04%` (`1.54 MB`) | **`67.91%`** (`770.2 KB`) | OK |

---

## 11. `v1.10.0` Searchable Sidecar (`.tipiti.idx`) & `random-db` SQLite 3 Benchmarks

Full binary spec, TLA+ verification stats, and CLI recipes live in [`docs/SEARCH_INDEX.md`](SEARCH_INDEX.md).

| ID | Host / OS / Kernel | CPU / Cores / SIMD | RAM | Storage / FS | Toolchain & `tipiti probe` Dispatch |
| --- | --- | --- | --- | --- | --- |
| **Host A** | `Mac17,2`, `macOS 27.2.1` (`26B131`), `Darwin 27.2.0 arm64` | `Apple M5`, `10` cores (`4P + 6E`), GPU `Apple M5` unified memory | `32 GiB` unified | `994.6 GB` SSD (`Apple Fabric`, `APFS`) | `rustc 1.100.1` · `dedup=gpu-zerocopy \| blocks=cpu-10c \| transpose=cpu-1c \| tensor_simd=neon` |
| **Host B** | `Raspberry Pi 4 Model B Rev 1.5`, Debian, `Linux 6.18.60+rpt-rpi-v8 aarch64` | `4× ARM Cortex-A72` (`1.80 GHz` max) | `7,820 MiB` + `2 GiB zram0` | `477 GB` microSD (`mmcblk0p2`, `ext4`, `3.9 GiB tmpfs` `/tmp`) | `rustc 1.100.1` · `dedup=cpu \| blocks=cpu-4c \| transpose=cpu-1c \| tensor_simd=neon` |

### 11.1 Phase 1 — `.tipiti.idx` Block-Pruned Search *(Host A: Apple M5, `46.08 MiB` Mixed Corpus, 48× `1 MiB` Blocks)*
- Archive: `5.50 MiB` (`11.94%`), sidecar `.tipiti.idx`: `1.24 MiB` (`2.69%` of raw), `create` `689.7 ms`, `index build` `255.3 ms` (10 cores, Apple Silicon macOS release).
- Local queries: **8.6×–16.4× faster** (`1–2 / 48` blocks decoded vs `48 / 48` full scan): Bloom UUID `20.1 ms` vs `172.8 ms`, JSON-LD `@type`+zone `14.4 ms` vs `148.1 ms`, `--since`/`--until`+`status>=500` `13.5 ms` vs `118.3 ms`, SQL dump `sql:table=orders`+ID `11.0 ms` vs `180.4 ms`, Log `level=error`+ID `14.8 ms` vs `155.1 ms`.
- Loopback HTTP Range (Bloom UUID): **264,506 B** archive fetched vs **5,840,385 B** full scan (**95.5% less archive payload**; total incl. `.idx`: `1,640,274 B`, `21.1 ms` vs `157.4 ms`).
- `TPQE v1` encrypted (`--passphrase`): `enc_idx=1,301,965 B`, `117.3 ms` total (`7 ms` query post-Argon2id), `2 / 48` blocks decoded, zero plaintext leakage.

### 11.2 Phase 2 — `random-db` SQLite 3 Random Page Reads *(Host A: Apple M5, `26.51 MiB`, 250k Rows + `idx_cust`)*
| Profile | Block / Level | Archive (Ratio) | Blocks | Encode (ms) | Avg Decoded / 4 KiB | Read Amp | 100 Cold Reads (ms) | p50 / p95 (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `balanced` | `16 MiB` / zstd-3 | 5.36 MiB (20.20%) | 2 | 608.5 | 14,993,203 B | 3,660.4× | 943.9 | 9.60 / 12.26 |
| `fast` | `1 MiB` / zstd-1 | 4.35 MiB (16.40%) | 27 | 76.2 | 1,048,576 B | 256.0× | 119.1 | 1.18 / 1.31 |
| **`random-db`** | **`64 KiB` / zstd-1** | 5.65 MiB (21.32%) | 425 | 333.8 | **65,536 B** | **16.0×** | **21.0** | **0.20 / 0.25** |

### 11.3 Linux ARM64 — Raspberry Pi 4 Cortex-A72 R6 Validation *(Host B)*
- **Environment:** `Linux 6.18.60+rpt-rpi-v8 aarch64`, Raspberry Pi 4 Model B Rev 1.5 (`7,820 MiB` RAM), `sqlite3 3.55.0`, release build (`2026-12-29T02:09:59Z`). Raw report: [`benchmarks/out/r6_rpi4_live_mount.md`](../benchmarks/out/r6_rpi4_live_mount.md).
- **Tests:** `cargo build --release -j 4` OK (`3m 25s`), `random_db_profile` `1/1` OK (`10.29s`), `search_index` `4/4` OK (`19.80s`).
- **Phase 2a — Live Loopback NFSv3 `tipiti mount` + `sqlite3 ?mode=ro&immutable=1` + `drop_caches` (`26.51 MiB`, 250k rows + `idx_cust`, Parity `OK` on all 3 profiles):**

| Profile | Archive (Ratio) | Encode (ms) | Q1 Cold / Warm (ms) | Q2 Cold / Warm (ms) | Q3 Cold / Warm (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| direct *(raw)* | `26 MiB` (`100.00%`) | — | `101.25 / —` | `19.01 / —` | `6.53 / —` |
| `balanced` (`16M` / zstd-3) | `5.36 MiB` (`20.20%`) | `2,021.0` | `388.89 / 6.77` | `3,428.15 / 19.28` | `118.89 / 6.44` |
| `fast` (`1M` / zstd-1) | `4.39 MiB` (`16.54%`) | `534.2` | `635.88 / 6.88` | `12,243.65 / 19.64` | `479.07 / 6.49` |
| **`random-db` (`64K` / zstd-1)** | `5.65 MiB` (`21.31%`) | `2,170.3` | **`136.23 / 6.93`** | **`267.26 / 19.45`** | **`9.03 / 6.59`** |

  - Cold speedups (`random-db`): **2.9×–13.2× faster** than `balanced` and **4.7×–53.1× faster** than `fast` (`Q1` `1.35×`, `Q3` `1.38×` raw uncompressed disk). Warm cache matches direct SQLite within `< 0.7 ms`.
- **Phase 2b — `VirtualFs` Cold Random Reads (100 probes):** `balanced` `5,990.5 ms` (`p50 66.68 ms`, `3,660.4×` amp), `fast` `1,806.4 ms` (`p50 21.18 ms`, `256.0×` amp), **`random-db` `56.0 ms` (`p50 0.53 ms`, `p95 0.72 ms`, `16.0×` amp — `107.0×` faster total / `125.8×` lower p50 than `balanced`)**.
- **Phase 1 (`.tipiti.idx`, `15.45 MB` raw -> `2.02 MB` archive `13.10%`, `.idx` `449,340 B` / `2.91%`, 16× `1 MiB` blocks):** **7.8×–19.0× faster** (`15/16` blocks pruned): `bloom_uuid` `33.2` vs `258.5 ms`, `inv_jsonld_zone` `34.6` vs `298.0 ms`, `sql_table_id` `17.4` vs `330.0 ms`, `log_level_req` `39.1` vs `333.9 ms`; `TPQE v1` encrypted sidecar PASS (zero plaintext leak).

### 11.4 Multi-Scale (`500 MB` / `1 GB` / `3 GB`) Cross-Format Benchmark *(Host A: Apple M5 — JSON/ECS, SQLite 3, Parquet, ORC)*
Reproducible script: [`benchmarks/bench_r6_multiscale.py`](../benchmarks/bench_r6_multiscale.py) (Apple Silicon, 10 cores, `32 GiB` RAM, `duckdb 2.0.1`, `pyarrow 27.0.0`, `sqlite3 3.53.1`). Full tier-by-tier breakdown in [`docs/SEARCH_INDEX.md`](SEARCH_INDEX.md) and [`benchmarks/out/r6_multiscale_500m_1g_3g.md`](../benchmarks/out/r6_multiscale_500m_1g_3g.md).

**`3 GB` Tier (`12,000,000` identical events across every format):**

| Format | Raw / Native | Best Tipiti Size | Savings vs Raw / Native | Query / Pruning Highlight |
| --- | ---: | ---: | ---: | --- |
| **JSON/ECS NDJSON** *(vs `zstd -3` `788.02 MiB`)* | `3,247.17 MiB` | `594.44 MiB` + `115.35 MiB` `.idx` | **−81.7%** *(−9.9% incl. `.idx` vs `zstd -3`)* | `Q_inv_zone` `275.0 ms` (**22.9×**), HTTP Range `8.54 MB` vs `623.32 MB` (**−98.6%**) |
| **SQLite 3** *(+ `idx_cust`)* | `2,291.41 MiB` | `831.31 MiB` (`random-db`) | **−63.7%** (`1.43 GiB` saved) | **`15.9×`** read amp vs `254.5×` (`fast`) / `4,063.8×` (`balanced`) |
| **Parquet `none`** *(vs native `zstd` `702.40 MiB`)* | `1,516.40 MiB` | **`492.94 MiB`** (`random-db`) | **−67.5%** (**−29.8% vs Parquet ZSTD**) | `1.0×` `64 KiB` read amp vs `253.7×` (`balanced`) |
| **Parquet `snappy`** | `1,311.73 MiB` | `783.29 MiB` (`random-db`) | **−40.3%** | `1.0×` `64 KiB` read amp vs `255.9×` (`balanced`) |
| **Parquet `zstd`** | `702.40 MiB` | `690.56 MiB` (`random-db`) | `−1.7%` (keep native) | Zero-Regret MDL avoids bloat |
| **ORC `uncompressed`** *(vs native `zstd` `573.12 MiB`)* | `1,785.34 MiB` | **`566.71 MiB`** (`random-db`) | **−68.3%** (beats ORC ZSTD) | `1.0×` `64 KiB` read amp vs `251.7×` (`balanced`) |
| **ORC `snappy`** | `1,242.56 MiB` | `604.75 MiB` (`random-db`) | **−51.3%** | `1.0×` `64 KiB` read amp vs `254.3×` (`balanced`) |
| **ORC `zstd`** | `573.12 MiB` | `573.14 MiB` (`balanced`) | `0.0%` (keep native) | Zero-Regret MDL avoids bloat |

- **Linear scaling (`500 MB` → `1 GB` → `3 GB`):** NDJSON ratio stayed locked at `18.31%` (`.idx` `3.55%`: `19.23` → `38.45` → `115.35 MiB`); `Q_inv_zone`/`Q_time_zone` pruned `N-1 / N` blocks at every tier (`1/542`, `1/1,083`, `1/3,248`); SQLite `random-db` read amp stayed locked at `15.8×`–`15.9×`.
- **Measured limits:** (1) monolithic `3 GB` `.idx` (`115.35 MiB` raw / `121.0 MB` HTTP response) should be kept partitioned at `500 MB–1 GB` for first-fetch S3/GCS latency (`TIDX v1` cap: `256 MiB`); (2) `bench_vfs_external_file` re-opens `VirtualFs` per probe, measuring `~3.5 ms` of one-time `36,663`-block index parsing at `3 GB` (`tipiti mount` pays that once at startup).

---

## 12. `v1.11.0` (R7 — `CD-135` + `CD-136`) Adaptive Hardware Governor & Parallel Search

### 12.1 Live Governor Telemetry (`tipiti probe --json` — Host A: Apple M5)
Measured on **Host A** (`Mac17,2`, Apple M5 10c, `32 GiB` unified RAM, macOS release build, `2026-12-30`):
- `host_cores=10`, `cgroup_cores=null`, `quota_cores=10`, `effective_threads=10`, `load_avg_1m=7.70`, `under_pressure=false`
- `total_ram_bytes=34359738368` (`32 GiB`), `available_ram_bytes=5735694336` (`5.34 GiB`), `ram_floor_bytes=1073741824` (`1.00 GiB`), `effective_ram_budget=4661952512` (`4.34 GiB`)
- `auto_page_size=268435456` (`256 MiB`), `auto_mount_cache=1073741824` (`1 GiB`), `effective_gpu_mem=4661952512`
- `dedup_bytes=67108864` (`64 MiB`): CPU `9.84 ms` vs Metal 4 GPU `1.30 ms` (**7.6× faster**), `dedup_parity_ok=true`, `dispatch_dedup=gpu-zerocopy`, `tensor_simd=neon`

### 12.2 Parallel `tipiti search` Speedup & Order Parity (`500 MB` / `1 GB` / `3 GB` NDJSON — Host A)
Release build (`1 MiB` blocks, `page_size=128M`, 1 warmup + median of 3 runs at `500 MB`/`1 GB` and 2 runs at `3 GB`; `100%` identical stdout SHA-256 across `--threads 1`, default `10` threads, and `--memory-limit 16M`).

| Tier (`raw` / `arch` / `.idx`) | Query Mode (Decoded Blocks) | `--threads 1` Wall / Core (ms) | Default `10T` Wall / Core (ms) | Speedup (Wall / Core) | `--memory-limit 16M` (`10T`) | SHA-256 Parity |
| --- | --- | ---: | ---: | ---: | ---: | :---: |
| `500MB` (`541.20` / `99.08` / `19.23 MiB`) | Unindexed `Q_uuid` (`542/542`) | `1,347.9` / `1,342` | **`253.7` / `247`** | **`5.3×` / `5.4×`** | `372.3 ms` (`3.6×`) | **OK** (`1` match) |
| `500MB` (`541.20` / `99.08` / `19.23 MiB`) | Indexed `Q_uuid` (`14/542`) | `111.1` / `45` | **`70.7` / `9`** | **`1.6×` / `5.0×`** | — | **OK** (`1` match) |
| `500MB` (`541.20` / `99.08` / `19.23 MiB`) | Broad `service=checkout` (`542/542`) | `1,257.5` / `1,194` | **`307.7` / `240`** | **`4.1×` / `5.0×`** | — | **OK** (`333,333`) |
| `1GB` (`1,082.39` / `198.14` / `38.45 MiB`) | Unindexed `Q_uuid` (`1,083/1,083`) | `2,509.3` / `2,503` | **`563.7` / `556`** | **`4.5×` / `4.5×`** | `799.5 ms` (`3.1×`) | **OK** (`1` match) |
| `1GB` (`1,082.39` / `198.14` / `38.45 MiB`) | Indexed `Q_uuid` (`21/1,083`) | `194.8` / `67` | **`129.9` / `13`** | **`1.5×` / `5.2×`** | — | **OK** (`1` match) |
| `1GB` (`1,082.39` / `198.14` / `38.45 MiB`) | Broad `service=checkout` (`1,083/1,083`) | `2,365.4` / `2,249` | **`675.5` / `531`** | **`3.5×` / `4.2×`** | — | **OK** (`666,667`) |
| `3GB` (`3,247.17` / `594.44` / `115.35 MiB`) | Unindexed `Q_uuid` (`3,248/3,248`) | `7,318.2` / `7,312.5` | **`1,876.7` / `1,867.5`** | **`3.9×` / `3.9×`** | `2,717.4 ms` (`2.7×`) | **OK** (`1` match) |
| `3GB` (`3,247.17` / `594.44` / `115.35 MiB`) | Indexed `Q_uuid` (`44/3,248`) | `475.0` / `126.5` | **`324.0` / `25.0`** | **`1.5×` / `5.1×`** | — | **OK** (`1` match) |
| `3GB` (`3,247.17` / `594.44` / `115.35 MiB`) | Broad `service=checkout` (`3,248/3,248`) | `6,960.8` / `6,641.0` | **`2,479.4` / `1,994.5`** | **`2.8×` / `3.3×`** | — | **OK** (`2,000,000`) |

*Note:* Batch admission checks `raw_len + comp_len <= memory_limit` (`InvParallelSearchBoundedMemory`), capping in-flight memory strictly even at `16 MiB` while maintaining **2.7×–3.6×** speedup over `--threads 1`. At `3 GB`, indexed wall time (`324.0 ms`) includes `~299 ms` of one-time `.tipiti.idx` (`115.35 MiB`) loading; core query decode dropped from `126.5 ms` to `25.0 ms` (**5.1×**).

### 12.3 `CD-137` — Expanded Metal 4 GPU Offload & `--gpu-mem-limit` *(Host A: Apple M5)*
Measured on **Host A** (`Mac17,2`, Apple M5 10c, `32 GiB` unified RAM, `max_ws=25,559.0 MiB`, macOS release build, `2026-12-30`). Cached `dispatch_once` Metal 4 pipelines execute 4 MSL kernels (`dedup_fp`, `batch_xxh64`, `bf16_split`, `shuffle2_split`) under `check_gpu_budget(needed, max_gpu_mem)`.

| Kernel (`tipiti probe --json`) | Payload | CPU 10c (ms) | Metal 4 GPU (ms) | Speedup / Throughput | Parity | Auto-Dispatch |
| --- | ---: | ---: | ---: | ---: | :---: | :---: |
| `dedup_fp` (256 B chunks) | `64 MiB` | `5.47` | **`0.88`** | **`6.2×`** | **OK** | **`gpu-zerocopy`** |
| `bf16_split` (byte-plane) | `32 MiB` | `2.95` | **`0.71`** | **`4.2×` (`42.98 GB/s`)** | **OK** | **`gpu-zerocopy`** |
| `batch_xxh64` (64× `1 MiB` blocks) | `64 MiB` | **`5.15`** (`12.17 GB/s`) | `21.49` (`2.82 GB/s`) | `0.24×` (CPU wins) | **OK** | **`cpu`** *(fallback)* |

- **`--gpu-mem-limit 16M` verification:** `tipiti probe --gpu-mem-limit 16M --json` enforced `effective_gpu_mem=16777216` exactly (`budget=12,171,624,448` uncapped).
- **`256 MiB` semi-repetitive `tipiti create` (`128` unique `1 MiB` blocks ×2, `--level 1 --page-size 256M`, 3 runs median):**
  - `--no-gpu`: **`200.9 ms`** (`134,227,621 B`, `128 hits / 128.0 MiB saved`, `verify` & `extract -C` SHA-256 **OK**).
  - `--gpu --gpu-mem-limit 16M`: **`193.5 ms`** (budget guard skips GPU dispatch cleanly before probing, **100% parity OK**).
  - `--gpu`: **`341.1 ms`** (includes one-time `~140 ms` `OnceLock` probe/benchmark overhead on a short single-shot invocation, then routes `batch_xxh64` to CPU automatically; **100% parity OK**).
- *Honest takeaway:* Metal 4 zero-copy shines on data-parallel per-element/per-chunk kernels (`dedup_fp` **`6.2×`**, `bf16_split` **`4.2×`**) for long-running or large multi-page streams; 1-thread-per-1 MiB-block `batch_xxh64` loses to 10-core CPU and correctly triggers automatic CPU fallback.

### 12.4 `CD-138` — Zero-Crate Runtime OpenCL GPU Compute (Linux & Windows)
- Implementation: `crates/tipiti-hw/src/gpu_opencl.rs` (`428` lines, **0 external crates** in `tipiti-hw/Cargo.toml`) loads `libOpenCL.so.1` / `libOpenCL.so` (`dlopen` on Linux, `-ldl`) or `OpenCL.dll` (`LoadLibraryA` on Windows) dynamically at runtime with no compile-time SDK crates.
- Kernels: `dedup_fp`, `batch_xxh64`, and `bf16_split` compiled lazily into a cached `OnceLock` OpenCL 1.2 context with strict `check_opencl_budget(needed, max_gpu_mem, dev_global_mem)` clamping and automatic multi-core CPU fallback when no OpenCL driver/GPU is present.
- **Cross-target verification (`2026-12-30`):**
  - `aarch64-apple-darwin` (native): `clippy -D warnings` **0 warnings**, `cargo test --workspace` **100% pass** (`tipiti-hw` `7/7`), `cargo build --release` **OK** (`2.64s`).
  - `aarch64-unknown-linux-musl`: `cargo check -p tipiti-hw` **OK** (`0.80s`).
  - `x86_64-apple-darwin`: `cargo check -p tipiti-hw` **OK** (`0.49s`).
  - `x86_64-pc-windows-msvc`: `cargo check -p tipiti-hw` **OK** (`0.11s`).
- *Hardware honesty note:* live OpenCL GPU execution was cross-compile-verified here on macOS (Metal 4 host); hardware validation on Linux/Windows machines with NVIDIA/AMD/Intel OpenCL ICD drivers remains ready for field runs (`tipiti probe --json`).
