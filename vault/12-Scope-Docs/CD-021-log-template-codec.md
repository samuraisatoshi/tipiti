---
card: CD-021
epic: EP-004
status: backlog
tags:
    - logs
    - clp
    - template
    - rust
title: Implement LOG_TEMPLATE_COL Codec for Plain-Text Cloud Logs
---
# Implement LOG_TEMPLATE_COL Codec for Plain-Text Cloud Logs

## Overview

This card adds a pure Rust codec for plain-text cloud server logs in `tarl-core`.
It extracts repeating line templates, delta-encodes numeric columns, and splits IPv4 addresses into octet planes.
It enforces zero-regret MDL and preserves exact original bytes, including line endings and leading zeros.

## Functional Requirements

- Detect plain-text cloud log blocks via `looks_like_cloud_log` without regular expression crates.
- Reject non-UTF-8 inputs and inputs that contain byte `0x01` by returning `None`.
- Match canonical IPv4 addresses without corrupting version strings such as `1.2.3.4.5`.
- Match canonical unsigned integers only; never include a leading minus sign.
- Preserve CRLF endings, leading zeros such as `007`, and hostnames such as `ip-10-0-2-91`.
- Encode numeric slots with `i128` delta-of-delta ZigZag varints and IPv4 slots as four octet planes.
- Compress each stream with `libzstd` only when smaller than raw bytes.
- Return `None` whenever the encoded envelope is not strictly smaller than raw input.

## Architecture and Interfaces

- New module `crates/tarl-core/src/log_template.rs` exports `looks_like_cloud_log`, `encode_logs`, and `decode_logs`.
- Uses zero external crates and links existing `crate::zstd_ffi`.
- Keeps total file length at 540 lines or fewer with comments at 2 lines or fewer.

## Verification Plan

- Run unit tests for mixed Nginx, syslog, microservice logs, CRLF, leading zeros, and prose bailout.
- Verify `lab/corpus/cloud_logs.log` compresses to 80 KB or less with exact byte-for-byte parity.
- Confirm `cargo test -p tarl-core` passes with zero warnings.

## Out of Scope

- Modifying `router.rs`, `format.rs`, or `tarl-cli` (handled in `CD-023`).
- Binary log formats or encrypted payloads.
