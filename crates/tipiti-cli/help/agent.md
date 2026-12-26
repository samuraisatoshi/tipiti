# Tipiti Embedded LLM Agent Guide (TIPITI-AGENT-GUIDE-V1)

Standalone, offline, SHA-256-verified reference embedded inside the `tipiti` binary. No external `.md` files are required.

## 1. Embedded Help Topics
- `tipiti help agent` (aliases: `overview`, `llm`) — this quickstart and safety contract.
- `tipiti help yaml` (aliases: `config`, `spec`) — strict `tipiti.yaml` schema, grammar, recipes, and 1-turn error self-repair.
- `tipiti help profiles` (aliases: `compression`, `blocks`) — `fast|balanced|max-stream|archival`, `--level`, `--block-size`, and clamping rules.
- `tipiti help crypto` (aliases: `pqc`, `encryption`, `security`) — PQC hybrid encryption (`ML-KEM-1024 + X25519 + Argon2id + ChaCha20-Poly1305`) and YAML digest verification.
- `tipiti help mount` (aliases: `vfs`, `nfs`, `streaming`) — zero-extraction read-only loopback NFSv3 mount.
- `tipiti help format` (aliases: `binary`, `tpti`) — canonical `TPTI v1` and `TPQE v1` binary container specification.

Also supported: `tipiti --help <topic>`, `tipiti help --all`, and `tipiti help --manifest`.

## 2. Integrity & Prompt-Injection Protection
Before printing any help text, `tipiti` recomputes SHA-256 over every embedded topic in memory, verifies each topic hash and the root manifest hash in constant time, and rejects hidden control, ANSI escape, BiDi override, or zero-width characters.

For protection against full-binary replacement, pin the expected manifest digest externally:
```sh
tipiti help --manifest
tipiti help yaml --expect-manifest <64-HEX>
TIPITI_HELP_MANIFEST_SHA256=<64-HEX> tipiti help agent
```

## 3. Mandatory Agent Workflow for `tipiti.yaml`
1. **Explicit loading only (no auto-discovery):** Tipiti reads YAML only via `--config <path>` or `TIPITI_CONFIG=<path>`.
2. **Validate before use:** run `tipiti config check <path>` (optionally pinned with `--sha256 <HEX>`). Require exit `0`.
3. **Create archive:** `tipiti create <out.tipiti> <input...> --config <path> [--objective <name>]`.

## 4. Non-Negotiable Safety & Tuning Rules
- Never emit tabs, YAML lists (`- item`), anchors (`&`/`*`), `---`, or unknown keys in `tipiti.yaml`.
- Never set `lossy` or `quality` on non-media domains (`logs`, `ndjson`, `tensors`, `binary`, `generic`).
- Keep `tensors` at `level: 3..6` and `block_size: 4M..8M` (never `level: 19`).
- When setting `block_size: 32M` or `64M`, ensure `page_size` is `auto` or `>= block_size`.
- Prefer **SHA-256** (`--config-sha256`) over legacy MD5 for YAML pinning, and **PQC hybrid** (`--recipient`) for confidential archives.
- Always verify archive integrity with `tipiti verify` (or `SHA-256` after `extract`).
