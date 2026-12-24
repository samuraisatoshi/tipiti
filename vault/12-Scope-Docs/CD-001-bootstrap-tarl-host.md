---
card: CD-001
epic: EP-001
sprint: SP-001
status: grooming
title: Build multi-arch assembly scaffold and Darwin arm64 CLI
---
# CD-001 Scope — Multi-Arch Assembly Scaffold and Darwin arm64 CLI

## Problem
The tarl repository is empty and has no build layout, no assembly ABI contract, and no runnable host binary.
Without a clear hexagonal split between pure assembly core logic and platform adapters, future ports to Linux and Windows mix OS calls into core code.

## Value
This card establishes the repository layout, the multi-architecture assembly ABI macros, and the first native macOS arm64 binary.
It verifies that pure assembly compiles, links, and runs cleanly on the host before container and compression work begins.

## Operation
1. Create the hexagonal directory tree for architecture cores, platform adapters, headers, tests, and build outputs.
2. Define cross-OS assembly ABI macros, platform port constants, and format version constants in shared header files.
3. Implement the Darwin arm64 entry and standard IO adapter over the system library boundary.
4. Implement pure arm64 assembly string helpers and the CLI handler for version, help, and error exits.
5. Add a multi-target Makefile and run the automated smoke test suite against the compiled host binary.

## Boundaries
- This card covers only pure assembly sources with zero C, C++, Go, or Rust source files.
- This card builds and executes only the Darwin arm64 host binary.
- Linux and Windows adapters remain placeholder directories until follow-on cards run.
- Archive packing, extraction, compression, and checksum codecs remain out of scope for this card.

## Deliveries
1. Create the hexagonal multi-architecture directory scaffold, repository hygiene files, and assembly ABI header macros.
2. Implement the Darwin arm64 platform adapter and the pure assembly CLI core for version and help commands.
3. Create the multi-target Makefile and run the automated smoke test suite against the native binary.
