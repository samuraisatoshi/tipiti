# TARL Agent Guide

Follow UKAR governance before editing any file in this workspace:
- `ukar://agents` — canonical governance, ASD-STE100 writing rules, and kanban lifecycle.
- `ukar://ukar-mode` — task router mapping intent to playbooks and principles.
- Always pass `workspace_id: "tarl"` on UKAR MCP calls.

## Architecture Rules
- Rust Cargo workspace (`crates/tarl-core`, `crates/tarl-hw`, `crates/tarl-cli`).
- The pure Assembly v0.1 spike is preserved on Git tag `archive/asm-v0.1`.
- Use zero-external-crate core where practical; link system `libzstd` and optional OS GPU backends (`Metal` on macOS).
- Keep `crates/tarl-core` free of OS/GPU assumptions; dispatch hardware only through `tarl-hw` auto-probe.
- Always enforce path-traversal rejection, Zero-Regret MDL, and `CRC32C`/`XXH64` integrity verification.
- Keep every source file at 540 lines or fewer, and comments to 2 lines maximum.

## Architecture & Research Specs
- `vault/00-Architecture/tarl-architecture.md`
- `vault/00-Architecture/tarl-format-spec.md`
- `vault/00-Architecture/tarl-compression-research.md`
- `vault/00-Architecture/tarl-hw-dispatch-research.md`

## Build & Verify
```sh
cargo build --release   # Build target/release/tarl
cargo test              # Run unit and integration test suite
./target/release/tarl probe
```
