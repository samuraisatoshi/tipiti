---
card: CD-027
epic: EP-004
status: backlog
tags:
    - release
    - v1.0.0
    - github
    - ci
title: Publish Tipiti v1.0.0 Release, CI Workflows, and GitHub Repository
---
# Publish Tipiti v1.0.0 Release, CI Workflows, and GitHub Repository

## Overview

This card prepares and publishes `Tipiti v1.0.0` to GitHub as `samuraisatoshi/tipiti`.
It adds BSD-3-Clause license, changelog, contributing guide, bilingual READMEs, release notes, and GitHub Actions CI and release workflows.
It verifies clean clippy, test, and release builds, promotes `dev` to `main`, tags `v1.0.0`, and pushes to GitHub.

## Functional Requirements

- Bump workspace version to `1.0.0` and license to `BSD-3-Clause` in `Cargo.toml` and `Cargo.lock`.
- Add `LICENSE`, `CHANGELOG.md`, `CONTRIBUTING.md`, `README.pt-BR.md`, and `docs/releases/v1.0.0.md`.
- Update `README.md` with `tipiti mount`, full v1.0.0 benchmarks, and bilingual links.
- Add `.github/workflows/ci.yml` and `.github/workflows/release.yml` covering Linux and macOS builds with `libzstd`.
- Pass `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `wc -l <= 540`.
- Create public repo `samuraisatoshi/tipiti`, push `main`, `dev`, and tag `v1.0.0`, and verify CI and release status.

## Architecture and Interfaces

- Production changes are limited to version strings and any clippy fixes keeping files at 540 lines or fewer.

## Verification Plan

- Confirm local clippy, test, release binary, `--version`, and `probe` all pass cleanly.
- Confirm GitHub repository and `v1.0.0` release are live and Actions runs succeed.

## Out of Scope

- Moving the repository folder on disk during this session.
