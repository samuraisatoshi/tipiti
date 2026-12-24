---
card: CD-025
epic: EP-004
status: backlog
tags:
    - rebrand
    - tipiti
    - old-tupi
    - cli
title: Rebrand Crates, CLI, Container Magic, and Docs to Tipiti
---
# Rebrand Crates, CLI, Container Magic, and Docs to Tipiti

## Overview

This card rebrands the project from `tarl` to `Tipiti` following the Old Tupi naming convention used by `Ukar` and `Parabok`.
It renames the Cargo crates, binary, native symbols, and swap prefixes while keeping legacy `.tarl` read compatibility.
It updates documentation and the UKAR workspace display name while keeping the immutable workspace ID `tarl`.

## Functional Requirements

- Rename `tarl-core`, `tarl-hw`, and `tarl-cli` to `tipiti-core`, `tipiti-hw`, and `tipiti-cli`.
- Rename the compiled binary to `tipiti` and the container extension convention to `.tipiti`.
- Rename native C and Metal symbols from `tarl_hw_*` to `tipiti_hw_*` and static library names accordingly.
- Emit new container magic `TPTI\x00\x01` and footer magic `ITPT` while accepting legacy `TARL\x00\x01` and `LRAT` on read.
- Rename disk-swap temp files from `.tarl-swap-` to `.tipiti-swap-`.
- Update `README.md`, `AGENTS.md`, and `tarl-format-spec.md` with the Old Tupi etymology and measured benchmarks.
- Rename the UKAR workspace display name to `Tipiti — Content-Aware Lossless Compression Engine`.

## Architecture and Interfaces

- Preserves all domain codec wire IDs, CRC32C/XXH64 integrity checks, and backwards-compatible readers.
- Keeps every Rust source file at 540 lines or fewer with zero external crates.

## Verification Plan

- Run `cargo test` confirming all tests pass, including the new legacy `.tarl` read-compatibility test.
- Run `cargo build --release`, `./target/release/tipiti --version`, and `./target/release/tipiti probe`.
- Verify zero compiler warnings and clean `git status` after merging `--no-ff` into `dev`.

## Out of Scope

- Renaming the parent Git directory on disk during this session.
- Changing the immutable UKAR workspace ID `tarl`.
