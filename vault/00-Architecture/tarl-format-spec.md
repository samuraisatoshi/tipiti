---
status: accepted
tags:
    - format
    - tarl-v1
    - ustar
    - pax
title: TARL v1 Binary Format Specification
---
# TARL v1 Binary Format Specification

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
| 0 | 6 | `magic` | ASCII `TARL\0\1` (`54 41 52 4C 00 01`) |
| 6 | 2 | `flags` | Feature bitmask (bit 0: signed, bit 1: solid) |
| 8 | 1 | `block_size_log2` | Uncompressed block size is `2^N` bytes (default 20 = 1 MiB) |
| 9 | 1 | `algo_id` | `0` = store, `1` = lz4-fast, `2` = lz-hc |
| 10 | 2 | `reserved0` | Must be zero |
| 12 | 8 | `created_unix_ns` | Archive creation timestamp in Unix nanoseconds |
| 20 | 4 | `header_crc32c` | CRC32C over bytes 0..19 |
| 24 | 40 | `reserved1` | Must be zero |

## Section 2 — Data Block Stream
Each data block starts with a 16-byte header followed by payload bytes:
| Offset | Size | Field | Description |
|---|---|---|---|
| 0 | 4 | `block_raw_len` | Uncompressed payload length in bytes |
| 4 | 4 | `block_comp_len` | Stored payload length in bytes |
| 8 | 8 | `block_xxh64` | XXH64 checksum of the stored payload |
| 16 | N | `payload` | Raw or compressed bytes (`N == block_comp_len`) |

When `block_comp_len == block_raw_len`, the block is stored uncompressed regardless of `algo_id`.
Readers can decode independent blocks in parallel or skip directly to a target block.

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
| 28 | 4 | `magic` | ASCII `LRAT` (`4C 52 41 54`) |

Readers seek to `file_size - 32`, verify `LRAT`, read Section 3, and verify `index_crc32c`.
`list` and single-entry `extract` never scan unrelated data blocks.

## POSIX `.tar` (`ustar`/PAX) Compatibility
- Auto-detection checks bytes 257..262 for ASCII `ustar\0` or `ustar ` on read, list, and extract.
- `tarl convert` converts losslessly between `.tar` and `.tarl` v1.
- `--format tar` creates standard POSIX `ustar`/PAX archives for legacy consumers.
