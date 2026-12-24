---
card: CD-022
epic: EP-004
status: backlog
tags:
    - raw16
    - bayer
    - rgb48
    - ycocg-r
    - golomb-rice
title: Implement 16-bit RAW Media Codec with YCoCg-R and Hybrid Predictor
---
# Implement 16-bit RAW Media Codec with YCoCg-R and Hybrid Predictor

## Overview

This card adds a pure Rust lossless codec for 16-bit RGB, Bayer RGGB, and grayscale images.
It uses signed `i32` reversible `YCoCg-R` lifting and a hybrid 4-tap smooth or edge-MED predictor.
Each plane picks the smaller output between `k`-split Escape-255 with `zstd` and `Tile64` Golomb-Rice.

## Functional Requirements

- Support `Rgb16Le`, `Rgb16Be`, `Bayer16Le`, `Bayer16Be`, `Gray16Le`, and `Gray16Be` pixel modes.
- Perform all lifting and prediction in signed `i32` arithmetic without modulo-`u16` wrapping.
- Apply `Haar-G` plus `YCoCg-R` for Bayer RGGB frames with even dimensions.
- Apply hybrid 4-tap smooth or edge-MED prediction with gradient threshold 256.
- Select per plane between `k`-split Escape-255 with `zstd` and `Tile64` Golomb-Rice by MDL.
- Parse 16-bit Netpbm `P6` and `P5` headers via `parse_pnm16_header` and preserve header bytes.
- Return `None` whenever the encoded envelope is not strictly smaller than raw input.

## Architecture and Interfaces

- New module `crates/tarl-core/src/raw16_codec.rs` exports `Raw16Mode`, `parse_pnm16_header`, `encode_raw16_frame`, and `decode_raw16_frame`.
- Uses zero external crates and links existing `crate::zstd_ffi`.
- Keeps total file length at 540 lines or fewer with comments at 2 lines or fewer.

## Verification Plan

- Run unit tests for all six modes, odd dimensions, sharp edges, smooth gradients, and `P6` headers.
- Verify `cinema_rgb16.raw` hits 42.6 percent or less and `sensor_bayer14.raw` hits 45.0 percent or less.
- Confirm exact byte-for-byte round-trip parity and zero compiler warnings.

## Out of Scope

- Lossy compression or format transcoding.
- Modifying `router.rs`, `format.rs`, or `tarl-cli` (handled in `CD-023`).
