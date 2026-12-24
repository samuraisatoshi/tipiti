---
status: accepted
tags:
    - format
    - tarl-v1
    - ustar
    - pax
title: Tipiti v1 Binary Format Specification (with Legacy TARL v1 Read Compatibility)
---
# Tipiti v1 Binary Format Specification

`Tipiti` (formerly `TARL`) emits the `TPTI\x00\x01` / `ITPT` magic pair and continues to read legacy `TARL\x00\x01` / `LRAT` archives seamlessly.

## Design Goals
TARL v1 evolves POSIX tar with four properties:
1. Random-access central index for fast `list` and single-entry `extract`.
2. Integrated per-block compression implemented in pure assembly.
3. Per-block XXH64 and metadata CRC32C checksums for corruption detection.
4. Full read and conversion compatibility with POSIX `ustar` and PAX `.tar` archives.

## Little-Endian Encoding
All multi-byte integer fields in `.tarl` v1 use little-endian byte order.

## Container Layout
A `.tarl` v1 archive contains four contiguous sections:
1. File Header (64 bytes)
2. Data Block Stream (variable)
3. Central Index Table (variable)
4. File Footer (32 bytes)

## Section 1 — File Header (64 bytes)
| Offset | Size | Field | Description |
|---|---|---|---|
| 0 | 6 | `magic` | ASCII `TPTI\0\1` (legacy read-compat: `TARL\0\1`) |
| 6 | 2 | `flags` | Feature bitmask (bit 0: signed, bit 1: solid) |
| 8 | 1 | `block_size_log2` | Uncompressed block size is `2^N` bytes (default 20 = 1 MiB) |
| 9 | 1 | `algo_id` | `0` = store, `1` = lz4-fast, `2` = lz-hc |
| 10 | 2 | `reserved0` | Must be zero |
| 12 | 8 | `created_unix_ns` | Archive creation timestamp in Unix nanoseconds |
| 20 | 4 | `header_crc32c` | CRC32C over bytes 0..19 |
| 24 | 40 | `reserved1` | Must be zero |

## Section 2 — Data Block Stream
Each data block starts with a 20-byte header followed by payload bytes:
| Offset | Size | Field | Description |
|---|---|---|---|
| 0 | 4 | `block_raw_len` | Uncompressed payload length in bytes |
| 4 | 4 | `block_comp_len` | Stored payload length in bytes |
| 8 | 8 | `block_xxh64` | XXH64 checksum of the stored payload |
| 16 | 1 | `transform_id` | Pre-transform identifier (`0=NONE`, `3=ONTOLOGY_COLUMNAR`, `4=RAW16_MEDIA`, `7=TENSOR_AUTO`, `8=LOG_TEMPLATE_COL`) |
| 17 | 1 | `algo_id` | Backend codec (`0=store`, `1=zstd`, `2=multiplane`) |
| 18 | 2 | `flags` | Reserved block flags (must be zero) |
| 20 | N | `payload` | Raw or compressed bytes (`N == block_comp_len`) |

When `algo_id == 0` (`store`), the block is stored uncompressed with zero bloat.
When `transform_id == 7` (`TENSOR_AUTO`) and `algo_id == 2` (`multiplane`), the payload is a self-describing multi-plane envelope (`[ver=1, dtype_id, plane_count, flags, n_units:u32, tail_len:u32]` followed by per-plane `[codec, raw_len, comp_len]` table, plane payloads, and verbatim tail).
When `transform_id != 0` and `algo_id == 1` (`zstd`), the payload starts with a 4-byte little-endian `stage_len` before the compressed frame.
Multiple `BlockRecord` entries in the central index may reference the same `(offset, comp_len, block_xxh64)` for zero-byte **block deduplication** across files and pages without changing the TARL v1 binary layout.
Readers can decode independent blocks in parallel or skip directly to a target block.

### Per-Block Transform Pipeline (Content-Type Router + Zero-Regret MDL)
Each block may apply one reversible, deterministic pre-transform identified by a `transform_id` (stored in entry flags or extended block flags; default `0`):

| `transform_id` | Name | Target Content | Status |
|---|---|---|---|
| `0` | `NONE` | Generic fallback / `STORE` bypass | Default |
| `1` | `PT_TRIGRAM_126` | Portuguese prose paired with fast LZ (MDL-gated) | Validated (`-7.9%` vs LZ4) |
| `2` | `ONTOLOGY_TEXT` | Packed bit-plane linguistic transform | Research deferred |
| `3` | `ONTOLOGY_COLUMNAR` | NDJSON / CSV / structured logs (schema + delta + byte planes) | Validated (`4.8x–7.5x` smaller) |
| `4` | `RAW16_MEDIA` | 16-bit RGB48 / Bayer RGGB / Gray (`YCoCg-R`/`Haar-G` + 4-tap/MED + MDL `k`-split/`Tile64` Rice) | Shipped (`v0.5.0`) |
| `5` | `VID_TEMPORAL_DELTA` | Raw YUV/RGB video (I-frame 2D + P-frame temporal delta) | Validated (`-22.6%` vs LZ4) |
| `6` | `BCJ_EXEC` | Executable binaries (ARM64 / x86_64 call-offset filter) | Planned |
| `7` | `TENSOR_AUTO` | Self-describing tensors (`GGUF v2/v3`, `Safetensors`, `.npy`) with `ALGO_MULTIPLANE = 2` | Shipped (`v0.4.0`) |
| `8` | `LOG_TEMPLATE_COL` | Plain-text cloud logs (template + zero-pad promotion + `i128` DoD + IPv4 octet planes) | Shipped (`v0.5.0`) |

Encoding pipeline invariants:
1. **Magic-byte detection** classifies each input file (raw image, raw video, structured log, prose, executable, pre-compressed media).
2. **Entropy probe** measures Shannon entropy on the first 4 KiB; inputs above `7.75 bits/byte` (MP4, JPEG, PNG, ZIP, XZ) bypass compression with `STORE`.
3. **Zero-Regret MDL gate** compares encoded size (`transform + backend + metadata`) against raw input; if no reduction occurs, the writer emits `STORE` (`transform_id = 0`, `block_comp_len == block_raw_len`).

Evidence and Parabok campaign measurements live in `vault/00-Architecture/tarl-compression-research.md`.

## Section 3 — Central Index Table
The writer appends the central index after the final data block.
It consists of `entry_count` fixed-size entry records followed by a packed UTF-8 path string pool.

Each entry record stores:
- `path_offset` (u32) and `path_len` (u32) into the path string pool
- `mode` (u32), `uid` (u32), `gid` (u32)
- `mtime_unix_ns` (i64)
- `entry_type` (u8: `0`=file, `1`=dir, `2`=symlink, `3`=hardlink)
- `flags` (u8) and `reserved` (u16)
- `raw_size` (u64)
- `first_block_id` (u32) and `block_offset` (u32)
- `content_xxh64` (u64)

## Section 4 — File Footer (32 bytes)
| Offset | Size | Field | Description |
|---|---|---|---|
| 0 | 8 | `index_offset` | Byte offset of Section 3 from start of file |
| 8 | 8 | `index_size` | Total size of Section 3 in bytes |
| 16 | 4 | `entry_count` | Number of entry records in Section 3 |
| 20 | 4 | `index_crc32c` | CRC32C over Section 3 |
| 24 | 2 | `version` | Format version (`1`) |
| 26 | 2 | `flags` | Footer flags |
| 28 | 4 | `magic` | ASCII `ITPT` (legacy read-compat: `LRAT`) |

Readers seek to `file_size - 32`, verify `LRAT`, read Section 3, and verify `index_crc32c`.
`list` and single-entry `extract` never scan unrelated data blocks.

## POSIX `.tar` (`ustar`/PAX) Compatibility
- Auto-detection checks bytes 257..262 for ASCII `ustar\0` or `ustar ` on read, list, and extract.
- `tarl convert` converts losslessly between `.tar` and `.tarl` v1.
- `--format tar` creates standard POSIX `ustar`/PAX archives for legacy consumers.
