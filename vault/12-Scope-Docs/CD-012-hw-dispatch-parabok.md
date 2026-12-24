---
card: CD-012
epic: EP-004
status: grooming
title: Benchmark multi-core CPU and Metal 4 GPU dispatch with Parabok
---
# CD-012 Scope — Hardware Dispatch Parabok Campaign on Apple M5

## Problem
Modern machines carry ten or more CPU cores and unified-memory or discrete GPUs.
Without measured benchmarks on real kernels, TARL risks dispatching small or sequential tasks to the GPU and losing speed.

## Value
A dedicated Parabok campaign measures 1-core CPU, 10-core CPU, and Apple M5 Metal 4 GPU performance on real kernels.
It records exact throughput, latency, memory-copy cost, and break-even sizes for unified versus discrete GPUs.

## Operation
1. Build a standalone benchmark harness outside Git that runs Rust CPU threads and native Metal 4 compute shaders.
2. Measure single-core and multi-core block compression, hashing, and entropy scanning on a large multi-block payload.
3. Measure parallel entropy histograms, columnar byte-plane transpose, rolling-hash dedup, and video delta on CPU and Metal GPU.
4. Score every configuration in the Parabok hw-dispatch campaign and model discrete PCIe copy overhead.
5. Publish the measured break-even table and dispatch policy in the Vault.

## Boundaries
- All benchmark harnesses and temporary datasets live inside the ignored lab directory.
- Every kernel verifies exact output equality between CPU and GPU before scoring.
- Production source files stay unchanged until CD-013 begins.

## Deliveries
1. Build the multi-core CPU and Metal 4 GPU benchmark harness under lab/.
2. Run and score the hw-dispatch Parabok campaign across all four kernels and thread counts.
3. Write the Vault hardware dispatch research report with unified and discrete GPU break-even rules.
