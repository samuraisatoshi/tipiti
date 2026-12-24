---
card: CD-020
epic: EP-004
status: in_progress
tags:
    - tensor
    - gguf
    - safetensors
    - npy
    - auto-codec
title: Universal Tensor Container Inspector and Auto-Codec
---
# Universal Tensor Container Inspector and Auto-Codec

## Overview

This card adds a model-agnostic tensor container inspector and auto-parameterized codec to `tarl` v0.4.0.
It detects `GGUF`, `Safetensors`, and `NumPy` `.npy` files purely from binary headers without model names.
It splits each discovered tensor by dtype, bypasses high-entropy planes, and applies zero-regret MDL.

## Functional Requirements

- Parse `GGUF` v2 and v3 headers dynamically, including `general.alignment` and unknown future dtypes.
- Parse `Safetensors` JSON headers including extensionless blobs without loading tensor payloads into memory.
- Parse `NumPy` `.npy` v1, v2, and v3 headers to identify element dtype and data offset.
- Apply dtype-specific reversible byte and bit-plane transforms for `BF16`, `F16`, `F32`, `F64`, integers, and quantized GGUF blocks.
- Route planes above 7.85 bits per byte directly to `STORE` without wasting `zstd` CPU time.
- Enforce zero-regret MDL per plane and per block so compressed output never exceeds raw input.
- Add the `tarl inspect` command to report detected container format, dtypes, bytes, and selected strategy.
- Stream tensor regions in bounded RAM pages compatible with deduplication and disk-headroom guards.

## Architecture and Interfaces

- `crates/tarl-core/src/tensor_parse.rs` defines `ContainerKind`, `TensorDtype`, `TensorSpan`, `TensorRegion`, `TensorLayout`, and `inspect_file`.
- `crates/tarl-core/src/tensor_codec.rs` defines `encode_tensor_payload` and `decode_tensor_payload` using `ALGO_MULTIPLANE = 2` and `TRANSFORM_TENSOR_AUTO = 7`.
- `crates/tarl-core/src/format.rs` adds `encode_tensor_block_framed` and extends `decode_block` for multi-plane tensor frames.
- `crates/tarl-cli/src/tensor_stream.rs` implements `cmd_inspect` and bounded-RAM region-aware streaming for `tarl create`.
- All source files stay at 540 lines or fewer with zero external crates added.

## Verification Plan

- Run unit tests for `GGUF` v3, `Safetensors`, `.npy`, unknown dtype fallback, and malformed headers.
- Run round-trip byte-exact tests for every supported `TensorDtype` including tail bytes and entropy bypass.
- Run CLI integration tests for `inspect`, `create`, `list`, `verify`, and `extract`.
- Benchmark read-only against multiple real local models across `Safetensors` and `GGUF` formats.
- Confirm exact SHA-256 parity and delete all temporary benchmark archives after measurement.

## Out of Scope

- Hardcoding logic for a single LLM architecture or filename.
- Modifying, moving, or deleting user model files.
- Implementing `LOG_TEMPLATE_COL`, 16-bit RAW media codecs, or `tarl mount` in this card.
