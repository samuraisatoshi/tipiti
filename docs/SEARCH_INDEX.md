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

## 4. Measured Benchmarks (Apple Silicon macOS, Release Build)

### Phase 1 — `.tipiti.idx` Search Benchmark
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

### Raspberry Pi 4 (Linux ARM64 Cortex-A72) Validation & Benchmarks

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
