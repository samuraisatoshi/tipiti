---
card: CD-024
epic: EP-004
status: backlog
tags:
    - qa
    - benchmark
    - sha256
    - v0.5.0
title: Audit TARL v0.5.0 with End-to-End Tests and Real Benchmarks
---
# Audit TARL v0.5.0 with End-to-End Tests and Real Benchmarks

## Overview

This card performs independent QA verification and comparative benchmarking for `tarl v0.5.0`.
It verifies byte-exact SHA-256 parity across cloud logs, 16-bit RGB48, and 14-bit Bayer inputs.
It updates the format specification, writes the benchmark report, and publishes a UKAR KB entry.

## Functional Requirements

- Add integration tests for `auto/log`, `auto/r16`, 16-bit `P6`, and `--raw-geom` Bayer inputs.
- Verify corruption detection fails `tarl verify` on flipped bytes inside log and raw16 blocks.
- Confirm every Rust source file stays at 540 lines or fewer with zero warnings.
- Benchmark `cloud_logs.log` against `zstd -3` and `zstd -9`.
- Benchmark `cinema_rgb16.raw` against `zstd -3`, 16-bit PNG, and `FFV1` level 3.
- Benchmark `sensor_bayer14.raw` against `zstd -3` and `zstd -9`.
- Delete all temporary benchmark archives and extracted files immediately after verification.

## Architecture and Interfaces

- Updates `crates/tarl-cli/tests/integration.rs` and `vault/00-Architecture/tarl-format-spec.md`.
- Adds `vault/00-Architecture/tarl-v05-domain-codecs.md` reporting final size and percent saved.

## Verification Plan

- Record exact SHA-256 parity results for every tested corpus file.
- Verify `git status` is clean on `dev` after `--no-ff` merge with `main` untouched.
- Close `SP-10`, mark `CD-024` done, and publish the UKAR KB entry.

## Out of Scope

- Changing codec algorithms unless a test or benchmark fails.
- Accessing `/Volumes/JFOC_SSD` or modifying user model files.
