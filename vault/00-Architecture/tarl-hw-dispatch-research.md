---
card: CD-012
epic: EP-004
status: accepted
tags:
    - parabok
    - hardware
    - metal4
    - multicore
    - apple-m5
title: TARL Heterogeneous Hardware Dispatch Research
---
# TARL Heterogeneous Hardware Dispatch Research (Apple M5 + Metal 4)

Measured with **Parabok** (`hw-dispatch` campaign, 13 scored variants, 100% CPU/GPU parity) on **Apple M5**:
- **CPU:** 10 cores (`4` performance + `6` efficiency)
- **GPU:** 10-core Apple M5 GPU (**Metal 4**, zero-copy `MTLResourceStorageModeShared` via `newBufferWithBytesNoCopy`)
- **Memory:** 32 GiB Unified Memory

## Measured Kernel Results (Parabok `hw-dispatch`)

| Kernel | Payload | 1-Core CPU | 4-Core (P) | 10-Core (4P+6E) | Metal 4 Zero-Copy | Discrete PCIe Gen4 Est. | Winner |
|---|---:|---:|---:|---:|---:|---:|---|
| `entropy_4k` (65,536 × 4 KiB) | 256 MiB | 84.50 ms (`2.96 GB/s`) | 22.06 ms | **15.39 ms (`16.24 GB/s`)** | 57.50 ms (`4.35 GB/s`, `rejected`) | 67.50 ms | **10-Core CPU** (`3.74×` vs naive GPU) |
| `col_transpose_u32` (AoS→SoA) | 256 MiB | **7.08 ms (`35.30 GB/s`)** | 13.35 ms | 9.86 ms (`25.37 GB/s`) | 7.65 ms (`32.67 GB/s`) | 27.65 ms | **1-Core CPU** (zero cache contention) |
| `dedup_fingerprint` (1M × 256 B) | 256 MiB | 80.98 ms (`3.09 GB/s`) | 22.15 ms | 14.30 ms (`17.49 GB/s`) | **5.31 ms (`47.05 GB/s`)** | 15.31 ms | **Metal 4 Zero-Copy** (`2.69×` vs 10c; PCIe loses!) |
| `sad_motion_4k` (16×16, ±4, 4K) | 16.6 MB | 196.96 ms (`0.08 GB/s`) | 51.19 ms | 36.16 ms (`0.43 GB/s`) | **6.62 ms (`2.33 GB/s`)** | **7.24 ms** | **Metal 4 / Discrete GPU** (`5.46×` vs 10c) |
| `zstd3_256m_blocks` (256 × 1 MiB) | 256 MiB | 120.70 ms (`2.07 GB/s`) | 30.86 ms (`8.10 GB/s`) | **20.69 ms (`12.08 GB/s`)** | N/A (sequential codec) | N/A | **10-Core CPU** (`5.83×` speedup, byte-exact) |

*(PCIe Gen4 discrete estimate assumes `25 GB/s` effective host-to-device copy overhead. On `entropy_4k`, naive thread-private `hist[256]` spilled to GPU local memory and was cleanly rejected in Parabok.)*

## Break-Even & Dispatch Policy for TARL v1 (Rust + Metal/CUDA/Vulkan)

1. **Small inputs (< 1 MiB):** Single-threaded CPU. Zero thread-pool or GPU dispatch overhead.
2. **Memory-bound byte-plane transpose (`ONTOLOGY_COLUMNAR`):** Single-core streaming CPU (`35.3 GB/s` on Apple M5; faster than 10c contention and discrete PCIe).
3. **Parallel independent block compression (`zstd` / `lz4`) and 4 KiB entropy probes:** Multi-core CPU worker pool (`12.1 GB/s` `zstd -3`, `16.2 GB/s` entropy scan on 10 cores — **5.8×** over single-core `tar | zstd`).
4. **High arithmetic-intensity / massive dedup (`dedup_fingerprint`):**
   - **Unified Memory GPU (`Metal`):** Dispatch when payload >= `8–16 MiB` (**47.1 GB/s**, **2.7×** faster than 10c CPU!).
   - **Discrete VRAM GPU (`Vulkan`/`CUDA`):** Keep on 10-core CPU unless arithmetic intensity outweighs PCIe (`~25 GB/s`).
5. **Raw video motion estimation (`sad_motion_4k`):** Dispatch to **either Unified or Discrete GPU** (**5.0×–5.5×** faster than 10c CPU even after PCIe copy!).
6. **Runtime Auto-Probe (`tarl probe`):** Run a brief startup micro-benchmark to choose the fastest verified backend on the actual host hardware (never force GPU when CPU wins).

## Related Records
- Parabok campaign: `hw-dispatch` (3 frontier winners: `32f179d5537e`, `771a5aecd3b4`, `ecbb4fb057f9`).
- Compression hypotheses: `vault/00-Architecture/tarl-compression-research.md`.
- Binary specification: `vault/00-Architecture/tarl-format-spec.md`.
