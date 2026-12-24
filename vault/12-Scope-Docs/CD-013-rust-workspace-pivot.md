---
card: CD-013
epic: EP-001
status: grooming
title: Pivot TARL v1 to Rust workspace with multi-core CPU and Metal 4 probe
---
# CD-013 Scope — Pivot TARL v1 to Rust Workspace with Heterogeneous Dispatch

## Problem
Maintaining 100 percent pure assembly across six targets raises engineering and memory-safety risk for complex parsers.
The project needs safe parsing, multi-core block parallelism, and opt-in GPU acceleration while preserving the archived assembly spike.

## Value
A Rust Cargo workspace delivers memory-safe archive extraction, multi-core throughput, columnar ontology compression, and an Apple Silicon Metal 4 auto-probe.
It gives TARL a maintainable foundation that compiles cleanly across macOS, Linux, and Windows targets.

## Operation
1. Preserve the pure assembly spike on the archive/asm-v0.1 Git tag and update governance and architecture documents.
2. Create the Cargo workspace with tarl-core, tarl-hw, and tarl-cli crates linking system libzstd and optional Metal 4 compute.
3. Implement TARL v1 binary framing with 64-byte header, 16-byte block headers, central index, 32-byte footer, CRC32C, and XXH64.
4. Implement the content-type router, 4 KiB entropy STORE bypass, Zero-Regret MDL gate, columnar NDJSON ontology, and ustar detection.
5. Implement multi-core parallel create, index-only list, safe single-entry extract, parallel verify, and hardware auto-probe commands.
6. Run comprehensive unit and integration tests covering round-trip parity, corruption detection, path traversal rejection, and columnar ratios.

## Boundaries
- Keep the existing repository directory so active IDE and UKAR references stay intact.
- Keep Parabok storage and lab benchmarks outside Git.
- Reject archive entries containing absolute paths or parent directory traversal sequences.

## Deliveries
1. Update governance, README, and architecture specifications for the Rust plus targeted SIMD and GPU model.
2. Create the Cargo workspace implementing tarl-core, tarl-hw (multi-core CPU and Metal 4 probe), and tarl-cli.
3. Run cargo test, CLI smoke tests, and end-to-end benchmarks including NDJSON columnar ratio and corruption checks.
