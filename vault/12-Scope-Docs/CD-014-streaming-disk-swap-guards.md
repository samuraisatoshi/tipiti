---
card: CD-014
epic: EP-002
sprint: SP-04
status: grooming
title: Add bounded-RAM streaming, dedup disk-swap, and safety guards
---
# CD-014 Scope — Bounded-RAM Paged Streaming, Block Dedup, Disk Swap, and Guards

## Problem
Version 0.2.0 reads entire input files and archive blocks into RAM before processing.
Large files can exhaust system memory, fill the disk without cleanup, or trigger unbounded extraction growth from archive bombs.

## Value
TARL v0.3.0 streams files in RAM-tiered pages so archives larger than physical memory pack, extract, and verify safely.
Cross-file and intra-file block deduplication with optional persistent disk-swap saves space without exhausting RAM.
Disk headroom and maximum-output checks protect against ENOSPC failures and archive bombs with automatic cleanup.

## Operation
1. Implement streaming XXH64 hashing, OS RAM and free-disk probes, size parsing, and RAM-tiered resource policy.
2. Implement 128-bit raw block deduplication with an in-memory map and a fixed-slot disk-swap hash table.
3. Update archive framing to support zero-byte duplicate references reusing existing block offsets and streaming extraction.
4. Update CLI create, extract, and verify commands to stream in bounded pages with disk-headroom and max-output guards.
5. Add integration tests verifying dedup savings, disk-swap cleanup, multi-page NDJSON routing, and both safety guards.
6. Benchmark multi-megabyte streaming and disk-swap peak RSS on Apple M5 and update documentation.

## Boundaries
- Keep full binary compatibility with the TARL v1 header, 20-byte block header, central index, and 32-byte footer.
- Keep every source file at 540 lines or fewer and comments at two lines maximum.
- Remove partial output files and temporary swap files automatically on error or exit.

## Deliveries
1. Implement streaming XXH64, OS RAM and disk probes, size parser, and bounded-RAM resource policy.
2. Implement 128-bit block deduplication with persistent disk-swap index and streaming create, extract, and verify.
3. Add integration tests and measure peak RAM, deduplication ratio, and guard behavior on multi-megabyte data.
