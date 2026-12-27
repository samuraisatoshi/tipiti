# Tipiti Agent Guide

Follow UKAR governance before editing any file in this workspace:
- `ukar://agents` — canonical governance, ASD-STE100 writing rules, and kanban lifecycle.
- `ukar://ukar-mode` — task router mapping intent to playbooks and principles.
- Always pass `workspace_id: "tipiti"` on UKAR MCP calls.

## Architecture Rules
- Rust Cargo workspace (`crates/tipiti-core`, `crates/tipiti-crypto`, `crates/tipiti-hw`, `crates/tipiti-cli`).
- Brand origin: **Tipiti** (*tepytí*, Old Tupi woven Amazonian press).
- The pure Assembly v0.1 spike is preserved on Git tag `archive/asm-v0.1`.
- Avoid dependency bloat: keep `crates/tipiti-core` at zero external crates (std + system `libzstd` + optional `Metal` in `tipiti-hw`); audited RustCrypto PQC crates live exclusively in `crates/tipiti-crypto`. Any new external crate must be discussed with the user before adding.
- Keep `crates/tipiti-core` free of OS/GPU assumptions; dispatch hardware only through `tipiti-hw` auto-probe.
- Preserve read compatibility with legacy `.tarl` v1 (`TARL\x00\x01` / `LRAT`) and POSIX `ustar` archives.
- Always enforce path-traversal rejection, Zero-Regret MDL, and `CRC32C`/`XXH64` integrity verification.
- Keep every source file at 540 lines or fewer, and comments to 2 lines maximum.

## Brand Assets & Architecture Specs
- `docs/BRAND_GUIDELINES.md` (official Visual Communication Manual, palette, morph & video standards)
- `docs/assets/tipiti-banner.svg` and `docs/assets/tipiti-logo.svg`
- `vault/00-Architecture/tarl-architecture.md`
- `docs/FORMAT_SPEC.md` (canonical `TPTI\x00\x01` binary format specification)
- `docs/CONFIG_YAML_SPEC.md` (strict `tipiti.yaml` schema and LLM agent authoring manual)
- `vault/00-Architecture/tarl-universal-tensor-codec.md`
- `vault/00-Architecture/tarl-v05-domain-codecs.md`

## Build & Verify
```sh
cargo build --release   # Build target/release/tipiti
cargo test              # Run unit and integration test suite
./target/release/tipiti probe
```
