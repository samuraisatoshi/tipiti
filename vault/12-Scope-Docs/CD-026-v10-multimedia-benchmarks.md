---
card: CD-026
epic: EP-004
status: backlog
tags:
    - benchmark
    - multimedia
    - v1.0.0
title: Run Multimedia and Full-Domain Evidence Benchmarks for v1.0.0
---
# Run Multimedia and Full-Domain Evidence Benchmarks for v1.0.0

## Overview

This card collects reproducible multimedia and multi-domain benchmark evidence for `Tipiti v1.0.0`.
It downloads public-domain photographic samples when reachable or generates high-detail fixtures with `ffmpeg`.
It records final sizes, space saved percentages, speeds, and live `tipiti mount` SHA-256 verification in `docs/BENCHMARKS.md`.

## Functional Requirements

- Gather real multimedia fixtures under ignored `lab/multimedia/` (16-bit RGB48 `P6`, 1080p H.264 MP4, 24-bit WAV).
- Benchmark `tipiti` against `zstd -T0 -3`, `zstd -T0 -9`, `PNG 16-bit`, and `FFV1` level 3.
- Verify live read-only `tipiti mount` SHA-256 parity across `cloud_logs.log`, photographic RAW16, and `embeddinggemma-300M-Q8_0.gguf`.
- Write `docs/BENCHMARKS.md` with clear final size and percent saved tables and exact provenance labels.
- Delete all temporary `.tipiti`, extracted, and mountpoint artifacts immediately after measuring.

## Architecture and Interfaces

- Documentation only (`docs/BENCHMARKS.md`); no production crate changes.

## Verification Plan

- Verify exact SHA-256 parity on every benchmarked file and mounted read path.
- Confirm `lab/multimedia/` remains ignored by Git.

## Out of Scope

- Committing large raw multimedia fixtures into Git.
