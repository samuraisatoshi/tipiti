---
card: CD-023
epic: EP-004
status: backlog
tags:
    - cli
    - router
    - format
    - v0.5.0
title: Integrate LOG_TEMPLATE_COL and RAW16 Codecs into TARL v0.5.0 CLI
---
# Integrate LOG_TEMPLATE_COL and RAW16 Codecs into TARL v0.5.0 CLI

## Overview

This card integrates the `log_template` and `raw16_codec` modules into `tarl-core` and `tarl-cli`.
It enables automatic detection of plain-text cloud logs and 16-bit Netpbm images without extra flags.
It adds optional `--raw-geom` support for headerless raw sensor files and bumps version to `0.5.0`.

## Functional Requirements

- Add `ContentKind::CloudLog` and `ContentKind::Raw16Image` to `router.rs`.
- Add `TRANSFORM_RAW16_MEDIA = 4` and `TRANSFORM_LOG_TEMPLATE_COL = 8` to `format.rs`.
- Gate `LOG_TEMPLATE_COL` and `RAW16` against raw `zstd` via zero-regret MDL.
- Add `--raw-geom WxH:rgb16|bayer16|gray16` to `tarl create` and `tarl inspect`.
- Stream 16-bit raw frames in even-row strips with bounded RAM and preserved header bytes.
- Align `CloudLog` blocks to newline boundaries just like `StructuredNdjson`.
- Update `tarl list` labels to show `auto/log` and `auto/r16`.
- Bump workspace version and `Cargo.lock` to `0.5.0`.

## Architecture and Interfaces

- Updates `router.rs`, `format.rs`, `lib.rs`, `args.rs`, `tensor_stream.rs`, and `main.rs`.
- Preserves backwards compatibility with `v0.3.0` and `v0.4.0` archives.
- Keeps every source file at 540 lines or fewer with zero external crates.

## Verification Plan

- Run `cargo test` confirming all existing 23+ tests continue to pass.
- Verify `tarl inspect` identifies cloud logs, 16-bit `P6` files, and `--raw-geom` inputs.
- Confirm zero compiler warnings and clean `cargo build --release`.

## Out of Scope

- Accessing external disk `/Volumes/JFOC_SSD`.
- Implementing `tarl mount` virtual disk.
