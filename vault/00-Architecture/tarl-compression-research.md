---
card: CD-009
epic: EP-004
status: accepted
tags:
    - parabok
    - compression
    - ontology
    - media
    - research
title: TARL Compression Hypothesis Research (Parabok Report)
---
# TARL Compression Hypothesis Research (Parabok Report)

This report records three **Parabok** campaigns executed outside Git (`.parabok/` and `lab/`, ignored by `.gitignore`) to evaluate compression hypotheses before writing pure Assembly codecs.
Every scored hypothesis passed **100% lossless SHA-256 round-trip parity** (`lossless_ok = 1`).
Static Portuguese ROM tables (`pt_rom_tables.json`) were trained **strictly** on disjoint `pt_train.txt` (`42,654 B`) and evaluated on unseen `pt_test.txt` (`36,679 B`).

## Campaign 1 — `text-pt-ontology` (`pt_test.txt`, 36,679 B)
Evaluates Portuguese trigram matrices and a `v4zip`-inspired lexical ontology against `lz4 -1` and `zstd -3`.

| Key | Variant | Approach | Comp (B) | Ratio (%) | Enc (ms) | Dec (ms) | Status |
|---|---|---|---:|---:|---:|---:|---|
| H0 | `84a3e21cda81` | Raw UTF-8 + `lz4 -1` | 21,622 | 58.949 | 2.418 | 2.381 | `on_frontier` |
| H1 | `880f001f44ca` | Raw UTF-8 + `zstd -3` | **14,911** | **40.653** | 3.312 | 2.796 | `on_frontier` |
| H2a | `d18574b59892` | PT 126-trigram matrix (1-byte, no LZ) | 30,097 | 82.055 | 2.667 | 1.511 | `superseded` |
| H2b | `8d9659ad864a` | PT 126-trigram matrix + `lz4 -1` | 19,919 | 54.306 | 5.139 | 3.728 | `superseded` |
| H2c | `bf10e35a8550` | PT 126-trigram matrix + `zstd -3` | 15,705 | 42.817 | 6.087 | 4.394 | `rejected` |
| H3a | `d4534c4d1fcd` | PT 3840-trigram matrix (12-bit, no LZ) | 25,851 | 70.479 | **2.335** | **1.334** | `on_frontier` |
| H3b | `2f1138bee955` | PT 3840-trigram matrix (12-bit) + `zstd -3` | 19,915 | 54.295 | 5.639 | 4.493 | `rejected` |
| H4a | `f2dc51c4499a` | PT lexical ontology (1B flags) + `lz4 -1` | 26,444 | 72.096 | 11.154 | 10.217 | `rejected` |
| H4b | `b8f807f731b2` | PT lexical ontology (1B flags) + `zstd -3` | 16,959 | 46.236 | 14.727 | 13.048 | `rejected` |

**Static ROM table footprint:** `126` ASCII trigrams = `378 B`; `3,840` ASCII trigrams = `11,520 B`; `250` frequent PT words ~ `1.8 KB`.

### Verdict — Text & Trigram Matrices
1. **PT trigram matrices work standalone and boost fast LZ4:** `H2b` (`19,919 B`) beats raw `lz4 -1` (`21,622 B`) by **-7.9% (-1,703 B)**. Standalone `H3a` cuts raw prose to **70.5%** with the fastest decode (`1.334 ms`).
2. **Fixed trigram substitution HURTS strong LZ+FSE (`zstd`):** `H2c` (`+5.3%`) and `H3b` (`+33.6%`) lose to raw `zstd -3` because fixed tokens break adaptive long matches and 12-bit packing breaks byte alignment.
3. **Naïve 1-byte per-word flags hurt lexical ontology on prose:** `H4a`/`H4b` need packed bit-planes (not 1 full byte per word) before revisiting prose lexical ontology.
4. **Conclusion for `tarl`:** Implement `PT_TRIGRAM_126` strictly as an optional preprocessor paired with our fast pure-ASM LZ backend (`algo_id = 1`), and guard it with a **Zero-Regret MDL check**. Do NOT feed fixed trigram matrices into an FSE/ANS+LZ stage.

## Campaign 2 — `structured-ontology` (`telemetry.ndjson`, 257,456 B, 1,500 records)
Evaluates a `v4zip`-style `HeaderOntologyCodec` / `ColumnarStructureCodec` (schema dedup, delta-of-delta timestamps, enum dictionaries, byte-plane splitting) on structured JSON logs.

| Key | Variant | Approach | Comp (B) | Ratio (%) | Enc (ms) | Dec (ms) | Status |
|---|---|---|---:|---:|---:|---:|---|
| H0 | `4234422f4965` | Raw NDJSON + `lz4 -1` | 65,346 | 25.381 | 3.262 | 2.555 | `on_frontier` |
| H1 | `362512f2789e` | Raw NDJSON + `zstd -3` | 38,464 | 14.940 | 3.982 | 3.149 | `on_frontier` |
| H2 | `10930c5ab01c` | Columnar ontology + `lz4 -1` | 8,758 | 3.402 | 32.446 | 32.827 | `on_frontier` |
| H3 | `208e6a5fafb6` | Columnar ontology + `zstd -3` | **8,048** | **3.126** | 40.400 | 39.098 | `on_frontier` |

*(Unmeasured syntax-error draft `edde4e82616c` was rejected before scoring.)*

### Verdict — `v4zip`-Style Ontology
- **Massive win on structured data:** `H2` cuts NDJSON **7.46x** smaller than `lz4 -1` (**-86.6%**) and **4.39x** smaller than `zstd -3` (**-77.2%**). `H3` reaches **3.13%** (**4.78x** smaller than raw `zstd -3`).
- Python `json.loads()` caused the 32–40 ms latency; a pure Assembly streaming scanner eliminates that overhead.
- **Key insight:** Ontology shines brightest where explicit domain invariants exist (structured records, logs, headers, CSV/NDJSON, scientific formats like FASTA/FASTQ).

## Campaign 3 — `media-intelligence` (4,418,418 B mixed bundle)
Evaluates blind compression vs a magic-byte content-type router with:
- Raw RGB24 PPM (`sample_image.ppm`, `921,615 B`): reversible green-pivot lifting (`Dr = R - G`, `Db = B - G` mod 256) + plane separation + 2D gradient predictor + ZigZag.
- Raw YUV420p video (`sample_video.yuv`, `3,456,000 B`, 30 frames `testsrc2`): I-frame 2D gradient + P-frame temporal delta (`Frame_t - Frame_{t-1}` mod 256) + ZigZag.
- H.264 MP4 (`sample_clip.mp4`, `40,803 B`): Shannon entropy probe (`> 7.75 bits/byte` on first `4 KB`) -> Zero-Regret `STORE` bypass.

### Bundle Totals (Scored in Parabok)
| Key | Variant | Approach | Total (B) | Ratio (%) | Enc (ms) | Dec (ms) | Status |
|---|---|---|---:|---:|---:|---:|---|
| H0 | `fe1cce79afe7` | Blind `lz4 -1` | 459,988 | 10.411 | 27.307 | 14.244 | `on_frontier` |
| H1 | `db656673aadd` | Blind `zstd -3` | **230,932** | **5.227** | 28.652 | 13.226 | `on_frontier` |
| H2 | `23aa72cd95b8` | Image 2D router + `lz4 -1` | 462,264 | 10.462 | 35.793 | 27.419 | `rejected` |
| H3 | `8e65de6a4644` | Full media router + `lz4 -1` | 377,126 | 8.535 | 42.262 | 45.723 | `superseded` |
| H4 | `274ea8a06a9e` | Full media router + `zstd -3` | 257,207 | 5.821 | 44.942 | 47.081 | `superseded` |

### Per-File Breakdown (Bytes)
| File | Raw (B) | H0 `lz4` | H1 `zstd` | H3 Router+`lz4` | H4 Router+`zstd` |
|---|---:|---:|---:|---:|---:|
| `sample_image.ppm` | 921,615 | 41,362 (4.49%) | 32,012 (3.47%) | 43,638 (4.74%) | **30,775 (3.34%)** |
| `sample_video.yuv` | 3,456,000 | 378,099 (10.94%) | **158,099 (4.58%)** | **292,680 (8.47%)** | 185,624 (5.37%) |
| `sample_clip.mp4` | 40,803 | 40,527 (99.32%) | 40,821 (100.04% bloat) | **40,808 (100.01% bypass)** | **40,808 (100.01% bypass)** |

### Verdict — Content-Type Media Intelligence
1. **Entropy-probe `STORE` bypass wins immediately:** Blind `zstd` bloated `sample_clip.mp4` (+18 B) and wasted CPU. The 4 KB entropy probe skips compression cleanly for MP4/JPEG/PNG/ZIP/XZ.
2. **Image color-lifting + 2D gradient wins with entropy coding:** `H4` beat blind `zstd -3` on `sample_image.ppm` (**-3.9%**, `30,775 B` vs `32,012 B`). On raw `lz4`, it slightly hurt (`+5.5%`), so pair it with entropy coding or guard via MDL.
3. **Video temporal delta crushes blind `lz4` (-22.6%)** (`292,680 B` vs `378,099 B`), but on high-motion `testsrc2` without motion estimation it trails blind `zstd -3` (`185,624 B` vs `158,099 B`).
4. **Future media opportunity:** For already-compressed formats (JPEG, PNG), true gains require format-specific lossless recompression (JPEG Huffman/arith transcoding like `jpegli`/Lepton, PNG deflate-to-ANS recompression), not generic byte-level LZ.

## Pure Assembly Implementation Priority (for `EP-004`)
1. **Priority 1 (`CD-010`):** Magic-byte content-type router + 4 KB Shannon entropy probe -> `STORE` bypass + Zero-Regret MDL block gate. Minimal branch logic, zero risk of bloat.
2. **Priority 2 (`CD-007`):** Core fast ASM LZ + XXH64 checksum, plus optional `PT_TRIGRAM_126` preprocessor (pure 126-entry lookup table, ARM64 `ldrb`/LUT, gated by MDL).
3. **Priority 3 (`CD-011`):** SIMD `ARM64 NEON` (`sub.16b` / `add.16b` / ZigZag) reversible green-pivot color transform + 2D gradient for raw images and temporal delta for raw video (gated by MDL).
4. **Priority 4 (Follow-on):** Pure-ASM streaming `ONTOLOGY_COLUMNAR` codec for NDJSON/CSV/logs (biggest measured win: **4.8x–7.5x** smaller!).
