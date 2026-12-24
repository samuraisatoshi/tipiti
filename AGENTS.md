# TARL Agent Guide

Follow UKAR governance before editing any file in this workspace:
- `ukar://agents` — canonical governance, ASD-STE100 writing rules, and kanban lifecycle.
- `ukar://ukar-mode` — task router mapping intent to playbooks and principles.
- Always pass `workspace_id: "tarl"` on UKAR MCP calls.

## Architecture Rules
- Pure Assembly only (LLVM/GAS `.S`). Zero C, C++, Go, or Rust sources under `src/`.
- Domain core (`src/arch/<isa>/core/`) makes zero OS calls and uses only `include/tarl_pal.inc` ports.
- OS adapters live strictly under `src/pal/<os>/<isa>/`.
- Use `//` comments in `.S` and `.inc` files; never start comment lines with `#`.
- Keep every source file at 540 lines or fewer, and comments to 2 lines maximum.

## Architecture & Format Specs
- `vault/00-Architecture/tarl-architecture.md`
- `vault/00-Architecture/tarl-format-spec.md`

## Build & Verify
```sh
make          # Build native host binary (bin/tarl-darwin-arm64 + bin/tarl)
make test     # Run automated smoke tests against the native binary
make targets  # Display Tier-1 OS x ISA target matrix
make clean    # Remove build/ and bin/
```
