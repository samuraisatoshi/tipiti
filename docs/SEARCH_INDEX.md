# Searchable Archives (.tipiti.idx) & Random-Access SQL DB Profiles

# Searchable Archives (`.tipiti.idx`) & Random-Access SQL DB Profiles (`v1.10.0`)

Tipiti `v1.10.0` (Roadmap **R6**) delivers two complementary query capabilities with **zero new external crates** in `tipiti-core`:

1. **Phase 1 — `.tipiti.idx` (`TIDX\x00\x01`) Sidecar Search Index:** block-pruned search across NDJSON, JSON-LD, Cloud Logs, and SQL text dumps (`.sql`), locally and directly over remote HTTP Range (`s3://`, `gs://`, `https://`).
2. **Phase 2 — `--profile random-db` (`64 KiB`, `zstd-1`, lossless):** minimal read-amplification container layout for binary SQL databases (`SQLite 3`, `DuckDB`, `Parquet`) queried directly via `tipiti mount` without extraction.

---

## 1. Phase 1 — `.tipiti.idx` (`TIDX\x00\x01`) Architecture

The sidecar file sits alongside `<archive>.tipiti` as `<archive>.tipiti.idx` so the `TPTI\x00\x01` (`FORMAT_VERSION = 1`) container remains **100% backward-compatible** and cold-archival archives pay **zero** extra bytes.

### 3-Layer Block Pruning
| Layer | Data Structure | Target Queries | False Negatives |
| --- | --- | --- | --- |
| **1. Inverted Index** | Term -> delta-encoded block list (`BTreeMap`, exhaustive keys only) | Low-cardinality keys/values (`level=error`, `@type=OrderFailedEvent`, `sql:table=orders`) | **0%** (overflowed keys fall back to Bloom) |
| **2. Zone Maps** | Per-block `min`/`max` for ISO-8601 timestamps & numeric fields | Time windows (`--since`/`--until`) and numeric ranges (`status>=500`, `latency_ms>500`) | **0%** |
| **3. Split-Block Bloom Filter** | 256-bit cache-line blocks with `XXH64` double hashing (`~10 bits/item`) | High-cardinality tokens (`trace_id`, UUIDs, IPs, customer IDs, URIs) | **0%** (`new_allow_all()` on extreme-cardinality overflow) |

### Binary Layout (`TIDX\x00\x01`)
- **64-byte header:** magic `TIDX\x00\x01`, flags (`FLAG_IDX_ENCRYPTED = 0x0001`, `FLAG_IDX_ZSTD = 0x0002`), version `1`, reserved `0`, bound `ArchiveFingerprint` (`file_len`, `header_crc32c`, `index_crc32c`, `block_count`, `entry_count`), `indexed_block_count`, `payload_raw_len`, `payload_stored_len`, `payload_crc32c`, `header_crc32c`.
- **Payload:** zstd-compressed (level 6) table of numeric zone field names, exhaustive inverted-key whitelist, per-block metadata (`block_idx`, `entry_idx`, `doc_kind`, `ts_range`, numeric zones, serialized Split-Block Bloom), and delta-encoded posting lists.

### Security & Fail-Closed Guarantees
- **Drift Rejection:** every `tipiti search` validates the sidecar's bound `ArchiveFingerprint` (`file_len`, `header_crc32c`, `index_crc32c`, `block_count`, `entry_count`). If the archive is modified or replaced without rebuilding `.tipiti.idx`, search fails closed.
- **`TPQE v1` Encryption Parity:** when an archive is encrypted (`FLAG_ENCRYPTED`), `tipiti` **refuses** to write or load a plaintext `.tipiti.idx`. The sidecar is encrypted using a HKDF-SHA512 domain-separated key/nonce (`tipiti-v1-sidecar-index-key`, `tipiti-v1-sidecar-index-nonce`) with ChaCha20-Poly1305 AEAD authenticating the first **44 bytes** of the header (magic, flags, version, full fingerprint, block count, raw payload length).
- **Tamper Rejection:** header CRC32C, reserved-byte zero check, payload CRC32C, and AEAD verification fail closed on any 1-byte mutation.
- **No Silent Full-Scan:** if the sidecar is missing, `tipiti search` exits with an error unless `--no-index` is explicitly passed.

### CLI Recipes
```sh
# Build index at archive creation time (works for plaintext and TPQE v1)
tipiti create --index --block-size 1M logs.tipiti ./logs/

# Or build / inspect sidecar later
tipiti index build logs.tipiti -o logs.tipiti.idx
tipiti index info logs.tipiti.idx --archive logs.tipiti

# Local queries
tipiti search logs.tipiti deadbeef-1313-4444-8888-needle000777 --stats
tipiti search logs.tipiti "@type=OrderFailedEvent" "status>=500" "latency_ms>500" --json
tipiti search logs.tipiti "status>=500" --since 2026-12-22T00:00:00Z --until 2026-12-22T23:59:59Z
tipiti search logs.tipiti "sql:table=orders" cust_vip_778899

# Remote S3 / GCS / HTTPS query via HTTP Range (fetches .idx + candidate blocks only)
tipiti search s3://my-bucket/logs.tipiti "level=error" trace-991 --stats
tipiti search gs://my-bucket/logs.tipiti "status>=500" --since 2026-12-22T00:00:00Z

# Bounded parallel block decode + memory cap (honors TIPITI_THREADS & adaptive governor)
# Also propagates eff_threads.min(8) as default remote HTTP Range concurrency.
tipiti search logs.tipiti deadbeef-1313-4444-8888-needle000777 --threads 4 --memory-limit 64M --stats
tipiti search s3://my-bucket/logs.tipiti "service=checkout" --count --threads 8 --memory-limit 128M --stats
```

---

## 2. Phase 2 — Random-Access SQL DB Profile (`--profile random-db`)

Binary SQL databases (`SQLite 3`, `DuckDB`, `Parquet`) already contain their own internal B-Tree / row-group indexes. Tokenizing raw binary pages with an inverted index wastes space; instead, Tipiti reduces **read amplification** by packing with `64 KiB` independent blocks and fast `zstd-1` decompression (`--profile random-db`, alias `db`), keeping database files **100% lossless** even if `--lossy` is requested.

`tipiti inspect` auto-detects `SQLite format 3\0`, `DUCK`, and `PAR1` magic bytes and prints the exact `--profile random-db` and read-only SQLite mount recipe:

```sh
# 1. Inspect database file
tipiti inspect orders.sqlite

# 2. Compress with 64 KiB lossless blocks (zstd-1)
tipiti create --profile random-db orders.tipiti orders.sqlite

# 3. Mount read-only and query directly with SQLite (no extraction!)
tipiti mount orders.tipiti /tmp/mnt-db
sqlite3 "file:/tmp/mnt-db/orders.sqlite?mode=ro&immutable=1" \
  "SELECT count(*), sum(amount) FROM orders WHERE customer_id = 'cust_001234';"
```

> Always pass `?mode=ro&immutable=1` to SQLite when reading over a read-only `tipiti mount` so SQLite skips WAL/SHM lock creation.

---

## 3. Formal Verification (TLA+ / `tlc-rs 0.3.0`)

Both phases were formally modeled and exhaustively checked **before coding**:

| Spec | File | Invariants Checked | TLC Result |
| --- | --- | --- | --- |
| Phase 1 | [`lab/specs/TipitiSearchIndex.tla`](../lab/specs/TipitiSearchIndex.tla) | `TypeOK`, `InvZeroFalseNegatives`, `InvFailClosedOnDrift`, `InvFailClosedOnMismatch`, `InvNoFetchOnRejection`, `InvFreshBuildNoPlaintextLeak` | 3,954 states generated, **190 distinct**, depth 6, **0 errors** |
| Phase 2 | [`lab/specs/TipitiRandomDbProfile.tla`](../lab/specs/TipitiRandomDbProfile.tla) | `TypeOK`, `InvDbAlwaysLossless`, `InvRandomDbBlockSize`, `InvReadAmplificationBound`, `InvVfsCacheBounded` | 1,760 states generated, **608 distinct**, depth 10, **0 errors** |

---

## 4. Measured Benchmarks (Release Build)

### Test Hardware Profiles

| ID | Host / OS / Kernel | CPU / Cores / SIMD | RAM | Storage / FS | Toolchain & `tipiti probe` Dispatch |
| --- | --- | --- | --- | --- | --- |
| **Host A** | `Mac17,2`, `macOS 27.2.1` (`26B131`), `Darwin 27.2.0 arm64` | `Apple M5`, `10` cores (`4P + 6E`), GPU `Apple M5` unified memory | `32 GiB` unified | `994.6 GB` SSD (`Apple Fabric`, `APFS`) | `rustc 1.100.1` · `dedup=gpu-zerocopy \| blocks=cpu-10c \| transpose=cpu-1c \| tensor_simd=neon` |
| **Host B** | `Raspberry Pi 4 Model B Rev 1.5`, Debian, `Linux 6.18.60+rpt-rpi-v8 aarch64` | `4× ARM Cortex-A72` (`1.80 GHz` max) | `7,820 MiB` + `2 GiB zram0` | `477 GB` microSD (`mmcblk0p2`, `ext4`, `3.9 GiB tmpfs` `/tmp`) | `rustc 1.100.1` · `dedup=cpu \| blocks=cpu-4c \| transpose=cpu-1c \| tensor_simd=neon` |

### Phase 1 — `.tipiti.idx` Search Benchmark *(Host A: Apple M5)*
- **Corpus:** `46.08 MiB` (`48,315,242 B`), mixed `events.jsonld` + `app.log` + `dump.sql`, `48` independent `1 MiB` blocks.
- **Sizes & Build:** archive `5.50 MiB` (`5,768,337 B`, `11.94%`), sidecar `.tipiti.idx` `1.24 MiB` (`1,302,040 B`, **`2.69%` of raw**, `22.57%` of archive), `create` `689.7 ms`, `index build` `255.3 ms` (`187 ms` core, 10 cores).

| Query Type | Mode | Blocks Decoded | Comp Bytes Read | Wall Time (ms) | Speedup / Savings |
| --- | --- | ---: | ---: | ---: | ---: |
| Bloom UUID (`needle000777`) | `--no-index` | 48 / 48 | 5.50 MiB | 172.8 | baseline |
| Bloom UUID (`needle000777`) | **Indexed** | **2 / 48** | **186.3 KiB** | **20.1** | **8.6× faster** (46 bloom pruned) |
| JSON-LD `@type` + `status>=500` + `latency_ms>500` | `--no-index` | 48 / 48 | 5.50 MiB | 148.1 | baseline |
| JSON-LD `@type` + `status>=500` + `latency_ms>500` | **Indexed** | **1 / 48** | **93.0 KiB** | **14.4** | **10.3× faster** (47 inv pruned) |
| Time window `--since`/`--until` + `status>=500` | `--no-index` | 48 / 48 | 5.50 MiB | 118.3 | baseline |
| Time window `--since`/`--until` + `status>=500` | **Indexed** | **1 / 48** | **92.9 KiB** | **13.5** | **8.8× faster** (47 zone pruned) |
| SQL dump `sql:table=orders` + `cust_vip_778899` | `--no-index` | 48 / 48 | 5.50 MiB | 180.4 | baseline |
| SQL dump `sql:table=orders` + `cust_vip_778899` | **Indexed** | **1 / 48** | **174.1 KiB** | **11.0** | **16.4× faster** (36 inv + 11 bloom) |
| Log `level=error` + `logneedle-19321` | `--no-index` | 48 / 48 | 5.50 MiB | 155.1 | baseline |
| Log `level=error` + `logneedle-19321` | **Indexed** | **1 / 48** | **129.3 KiB** | **14.8** | **10.5× faster** (46 inv + 1 bloom) |
| **Loopback HTTP Range** (Bloom UUID) | `--no-index` | 48 / 48 | 5,840,385 B | 157.4 | baseline |
| **Loopback HTTP Range** (Bloom UUID) | **Indexed** | **2 / 48** | **264,506 B** (+ `.idx` 1,375,768 B) | **21.1** | **95.5% less archive fetched** (7.5× faster) |
| **`TPQE v1` Encrypted** (Bloom UUID, Argon2id) | **Indexed** | **2 / 48** | **186.3 KiB** | **117.3** *(7 ms query post-KDF)* | `enc_idx=1,301,965 B`, 0 plaintext leak |

### Phase 2 — `random-db` SQLite 3 Benchmark
- **Database:** `26.51 MiB` (`27,799,552 B`), 250,000 rows in `orders` + secondary index `idx_cust`.
- **Workload:** 100 cold random 4 KiB page reads via `VirtualFs` (release build, `cache_cap = 2 MiB`, `buffer_bytes = 0`).

| Profile | Block Size / Level | Archive Size (Ratio) | Blocks | Encode (ms) | Avg Decoded / 4 KiB Read | Read Amplification | 100 Cold Reads (ms) | p50 / p95 (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `balanced` | `16 MiB` / zstd-3 | 5.36 MiB (20.20%) | 2 | 608.5 | 14,993,203 B | **3,660.4×** | 943.9 | 9.60 / 12.26 |
| `fast` | `1 MiB` / zstd-1 | 4.35 MiB (16.40%) | 27 | 76.2 | 1,048,576 B | **256.0×** | 119.1 | 1.18 / 1.31 |
| **`random-db`** | **`64 KiB` / zstd-1** | 5.65 MiB (21.32%) | 425 | 333.8 | **65,536 B** | **16.0×** | **21.0** | **0.20 / 0.25** |

`random-db` delivers **228.8× lower read amplification** and **44.9× faster cold random page reads** than `balanced` (`0.20 ms` p50 vs `9.60 ms` p50), with only a `+1.12` percentage-point archive size trade-off (`21.32%` vs `20.20%`).

*Provenance note:* Cold positional reads were measured via `VirtualFs` with 100% byte-exact parity against the uncompressed `orders.sqlite` file (`DIRECT_SQLITE3` query baseline: `50|252600` in `4.92 ms`). Live `mount_nfs` execution timed out (`> 60s`) inside the non-interactive macOS automation session and should be re-verified interactively on hosts where loopback NFSv3 mount is permitted.

### Raspberry Pi 4 (Linux ARM64 Cortex-A72) Validation & Benchmarks *(Host B)*

Executed on **Raspberry Pi 4 Model B Rev 1.5** (`Linux 6.18.60+rpt-rpi-v8 aarch64`, `7,820 MiB` RAM, `sqlite3 3.55.0`, `rustc 1.100.1`, release build) via `./benchmarks/bench_r6_rpi.sh` (`live sudo mount -t nfs + drop_caches` on `2026-12-29T02:09:59Z`) and `--no-sudo` (`VirtualFs` cold reads). Full raw report: [`benchmarks/out/r6_rpi4_live_mount.md`](../benchmarks/out/r6_rpi4_live_mount.md).

- **Remote Build & Integration Tests:** `cargo build --release -j 4` OK (`3m 25s`); `random_db_profile` `1 passed; 0 failed; 1 ignored` (`10.29s`); `search_index` `4 passed; 0 failed` (`19.80s`, including loopback HTTP Range pruning and `TPQE v1` fail-closed parity).

#### Phase 2a — Live Loopback NFSv3 `tipiti mount` + `sqlite3 ?mode=ro&immutable=1` (`26.51 MiB`, 250k Rows + `idx_cust`)

| Profile | Block / Level | Archive Size (Ratio) | Encode (ms) | Q1 Cold / Warm (ms) | Q2 Cold / Warm (ms) | Q3 Cold / Warm (ms) | Parity |
| --- | --- | ---: | ---: | ---: | ---: | ---: | :---: |
| direct *(uncompressed)* | raw `4 KiB` pages | 26 MiB (100.00%) | — | 101.25 / — | 19.01 / — | 6.53 / — | baseline |
| `balanced` | `16 MiB` / zstd-3 | 5.36 MiB (20.20%) | 2,021.0 | 388.89 / 6.77 | 3,428.15 / 19.28 | 118.89 / 6.44 | **OK** |
| `fast` | `1 MiB` / zstd-1 | 4.39 MiB (16.54%) | 534.2 | 635.88 / 6.88 | 12,243.65 / 19.64 | 479.07 / 6.49 | **OK** |
| **`random-db`** | **`64 KiB` / zstd-1** | 5.65 MiB (21.31%) | 2,170.3 | **136.23 / 6.93** | **267.26 / 19.45** | **9.03 / 6.59** | **OK** |

Over a real kernel NFSv3 mount with `drop_caches` before every cold run:
- **`Q1` cold** (single customer lookup): `random-db` (`136.23 ms`) is **2.9× faster** than `balanced` and **4.7× faster** than `fast` (**1.35×** raw uncompressed disk).
- **`Q2` cold** (25-customer `IN (...)`): `random-db` (`267.26 ms`) is **12.8× faster** than `balanced` (`3,428.15 ms`) and **45.8× faster** than `fast` (`12,243.65 ms`).
- **`Q3` cold** (25 primary-key IDs `IN (...)`): `random-db` (`9.03 ms`) is **13.2× faster** than `balanced` (`118.89 ms`) and **53.1× faster** than `fast` (`479.07 ms`) (**1.38×** raw uncompressed disk).
- **Warm cache:** all three profiles match direct uncompressed SQLite within `< 0.7 ms`.

#### Phase 2b — ARM64 `VirtualFs` Cold Random 4 KiB Reads (100 Probes, `cache_cap = 2 MiB`)

| Profile | Block / Level | Archive (Ratio) | Blocks | Encode (ms) | Avg Decoded / 4 KiB | Read Amp | 100 Cold Reads (ms) | p50 / p95 (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `balanced` | `16 MiB` / zstd-3 | 5.36 MiB (20.20%) | 2 | 1,866.7 | 14,993,203 B | 3,660.4× | 5,990.5 | 66.68 / 67.31 |
| `fast` | `1 MiB` / zstd-1 | 4.39 MiB (16.54%) | 27 | 481.2 | 1,048,576 B | 256.0× | 1,806.4 | 21.18 / 21.84 |
| **`random-db`** | **`64 KiB` / zstd-1** | 5.65 MiB (21.31%) | 425 | 2,077.8 | **65,536 B** | **16.0×** | **56.0** | **0.53 / 0.72** |

On ARM64 Cortex-A72, `random-db` achieves **107.0× faster** total cold random reads (**125.8× lower p50**: `0.53 ms` vs `66.68 ms`) than `balanced`, and **32.3× faster** than `fast`, with `+1.11` percentage-point archive size overhead vs `balanced`.

#### Phase 1 — `.tipiti.idx` ARM64 Search (`15.45 MB` Raw -> `2.02 MB` Archive `13.10%`, `.idx` `449,340 B` / `2.91%`, 16× `1 MiB` Blocks)

| Query | Indexed (ms) | `--no-index` (ms) | Speedup | Pruning | Comp Bytes Read (Indexed vs Scan) |
| --- | ---: | ---: | ---: | --- | ---: |
| `bloom_uuid` | **33.2** | 258.5 | **7.8×** | `15/16` bloom | `117,689 B` vs `2,022,728 B` |
| `inv_jsonld_zone` | **34.6** | 298.0 | **8.6×** | `15/16` inv | `117,689 B` vs `2,022,728 B` |
| `sql_table_id` | **17.4** | 330.0 | **19.0×** | `12` inv + `3` bloom | `181,657 B` vs `2,022,728 B` |
| `log_level_req` | **39.1** | 333.9 | **8.5×** | `14` inv + `1` bloom | `132,448 B` vs `2,022,728 B` |

- **`TPQE v1` encrypted sidecar smoke:** PASS (zero plaintext leak, search matched `OrderFailedEvent`).

### Multi-Scale Validation (`500 MB` / `1 GB` / `3 GB`) Across JSON/ECS, SQLite 3, Parquet & ORC *(Host A: Apple M5)*

Measured on **Apple Silicon** (10 CPU cores, `32 GiB` RAM, macOS, `duckdb 2.0.1`, `pyarrow 27.0.0`, `sqlite3 3.53.1`, release build) via [`benchmarks/bench_r6_multiscale.py`](../benchmarks/bench_r6_multiscale.py). Raw report: [`benchmarks/out/r6_multiscale_500m_1g_3g.md`](../benchmarks/out/r6_multiscale_500m_1g_3g.md). Same canonical event dataset scaled to `2M` (`500MB`), `4M` (`1GB`), and `12M` (`3GB`) rows.

#### JSON / Elasticsearch-style ECS NDJSON (`541` / `1,082` / `3,247 MiB`)

| Tier | Raw `rg` | `zstd -3` + `rg` | `tipiti` (`TJ2`) | `.tipiti.idx` (% Raw) | `Q_uuid` Indexed vs `--no-index` | `Q_inv_zone` / `Q_time_zone` | HTTP Range (`Q_uuid` Archive vs Full) |
| --- | ---: | ---: | ---: | ---: | ---: | --- | ---: |
| `500MB` (`2M`) | `85.7 ms` | `131.36 MiB` (`270.0 ms`) | `99.08 MiB` (`18.31%`) | `19.23 MiB` (`3.55%`) | **`96.9`** vs `1,233.8 ms` (`14/542` blks) | `75.3` / `54.8 ms` (`1/542`) | `2.76 MB` (+`20.2 MB` `.idx`) vs `103.95 MB` |
| `1GB` (`4M`) | `125.4 ms` | `262.70 MiB` (`526.0 ms`) | `198.14 MiB` (`18.31%`) | `38.45 MiB` (`3.55%`) | **`170.6`** vs `2,489.9 ms` (`21/1,083` blks) | `103.8` / `103.5 ms` (`1/1,083`) | `4.11 MB` (+`40.4 MB` `.idx`) vs `207.81 MB` |
| `3GB` (`12M`) | `505.9 ms` | `788.02 MiB` (`1,715.1 ms`) | `594.44 MiB` (`18.31%`) | `115.35 MiB` (`3.55%`) | **`516.6`** vs `7,954.7 ms` (`44/3,248` blks) | **`275.0` / `273.7 ms`** (`1/3,248`) | **`8.54 MB`** (+`121.0 MB` `.idx`) vs `623.32 MB` |

- At `3 GB`, **`tipiti` (`594.44 MiB`) + `.tipiti.idx` (`115.35 MiB`) = `709.79 MiB`** — still **`78.23 MiB` smaller than plain `zstd -3` (`788.02 MiB`)** while delivering **15.4×–22.9× faster** searches than `--no-index` and **3.3×–6.3× faster** than `zstd -3 | rg`.
- **Honest HTTP Range trade-off:** on `Q_uuid`, archive payload drops **−98.6%** (`8.54 MB` vs `623.32 MB`), and subsequent queries with `.idx` cached are sub-10 MB; however, a monolithic `3 GB` file's **first** query must still fetch the `121.0 MB` `.idx` (`256 MiB` limit in `TIDX v1`). Partitioning cold logs into `500 MB–1 GB` objects keeps first-fetch `.idx` small (`19–38 MiB`).

#### SQLite 3 (`379` / `761` / `2,291 MiB`, 100 Cold `4 KiB` `VirtualFs` Probes)

| Tier (Raw DB) | `balanced` (`16M`) | `fast` (`1M`) | `random-db` (`64K`) | `random-db` Read Amp vs `fast` / `balanced` |
| --- | ---: | ---: | ---: | --- |
| `500MB` (`378.88 MiB`) | `136.22 MiB` (`p50 9.24 ms`) | `131.96 MiB` (`p50 0.47 ms`) | `137.66 MiB` (`36.33%`, `p50 0.44 ms`) | **`15.8×`** vs `255.7×` / `4,069.8×` |
| `1GB` (`760.52 MiB`) | `268.49 MiB` (`p50 9.19 ms`) | `261.45 MiB` (`p50 0.53 ms`) | `271.72 MiB` (`35.73%`, `p50 1.00 ms`*) | **`15.9×`** vs `254.8×` / `4,057.7×` |
| `3GB` (`2,291.41 MiB`) | `820.00 MiB` (`p50 17.01 ms`) | `801.33 MiB` (`p50 0.61 ms`) | **`831.31 MiB`** (`36.28%`, `p50 4.01 ms`*) | **`15.9×`** vs `254.5×` / `4,063.8×` |

*\*`bench_vfs_external_file` opens a fresh `VirtualFs` per probe to force cold state; at `3 GB`, parsing the `36,663`-block index accounts for `~3.5 ms` of the `4.01 ms` p50 (paid only **once** at `tipiti mount` startup, not per query).*

#### Apache Parquet & Apache ORC (`12M` Rows / `3 GB` Tier, `64 KiB` Cold Probes)

| Format / Codec | Native Size | Native Query (`q_cust` / `q_uuid`) | `tipiti balanced` (% Native) | `tipiti random-db` (% Native) | `64 KiB` Read Amp (`random-db` vs `balanced`) |
| --- | ---: | ---: | ---: | ---: | --- |
| Parquet `none` | `1,516.40 MiB` | `33.0 / 69.2 ms` *(DuckDB)* | `654.57 MiB` (`43.17%`) | **`492.94 MiB`** (`32.51%`, **−29.8% vs Parquet ZSTD**) | `1.0×` vs `253.7×` |
| Parquet `snappy` | `1,311.73 MiB` | `39.0 / 72.2 ms` *(DuckDB)* | `789.57 MiB` (`60.19%`) | `783.29 MiB` (`59.71%`, **−40.3% vs Snappy**) | `1.0×` vs `255.9×` |
| Parquet `zstd` | `702.40 MiB` | `41.1 / 82.0 ms` *(DuckDB)* | `697.64 MiB` (`99.32%`) | `690.56 MiB` (`98.31%`) | — |
| ORC `uncompressed` | `1,785.34 MiB` | `592.9 / 620.8 ms` *(PyArrow)* | `570.62 MiB` (`31.96%`) | **`566.71 MiB`** (`31.74%`, **beats ORC ZSTD**) | `1.0×` vs `251.7×` |
| ORC `snappy` | `1,242.56 MiB` | `437.9 / 758.2 ms` *(PyArrow)* | `601.66 MiB` (`48.42%`) | `604.75 MiB` (`48.67%`, **−51.3% vs Snappy**) | `1.0×` vs `254.3×` |
| ORC `zstd` | `573.12 MiB` | `290.1 / 533.0 ms` *(PyArrow)* | `573.14 MiB` (`100.00%`) | `573.54 MiB` (`100.07%`) | — |

- **When Tipiti wins:** uncompressed/legacy JSON/ECS logs (`-81.7%` + indexed pruning without running Elasticsearch), SQLite 3 read-only snapshots (`-63.7%`, `1.43 GiB` saved at `3 GB`, `15.9×` read amp), and re-packing legacy `NONE`/`SNAPPY` Parquet or ORC files (beats native `ZSTD` when starting from `NONE`/`UNCOMPRESSED`, shrinks `SNAPPY` by `40–51%`).
- **When native formats win:** if data is **already written as `Parquet ZSTD` or `ORC ZSTD`**, keep it native — Tipiti's Zero-Regret MDL leaves it at `98.3–100.1%` (no extra win, no bloat).

### Parallel Search Speedup (`CD-136`, `--threads` & `--memory-limit` — Host A: Apple M5)

Measured on **Host A** (`Mac17,2`, Apple M5 10c, `32 GiB` RAM, macOS release build, `2026-12-30`; `1 MiB` blocks, `page_size=128M`, 1 warmup + median of 3 runs at `500 MB`/`1 GB` and 2 runs at `3 GB`). Batch admission checks `raw_len + comp_len <= memory_limit` (`InvParallelSearchBoundedMemory`) and emits deterministic block/line order with **100% SHA-256 stdout parity** against `--threads 1`.

| Tier (`raw` / `arch` / `.idx`) | Mode (Decoded Blocks) | `--threads 1` Wall / Core (ms) | Default `10T` Wall / Core (ms) | Speedup (Wall / Core) | `--memory-limit 16M` (`10T`) | SHA-256 Parity |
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

- **Remote HTTP Range concurrency:** when `--remote-concurrency` is omitted, `tipiti search` automatically sets `eff_threads.min(8)` for concurrent range block prefetching.
- **CLI precedence:** `--threads N` / `--memory-limit SIZE` override `TIPITI_THREADS` and adaptive governor caps (governor still enforces `ram_floor` unless explicitly overridden).
