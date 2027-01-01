# Tipiti Best Practices & Natural-Language Prompts

Day-to-day operational practices and ready-to-use natural-language prompts for working with Tipiti through LLM agents.

---

## 1. Use Natural Language — No Need to Memorize Flags

When Tipiti is installed on `PATH` and wired in your harness ([Agent Harness Guide](AGENT_HARNESS_GUIDE.md)), you do **not** need to remember subcommands, profiles, or YAML keys. Just describe what you want:

- **English:** `tipiti: <request>` *(or `use tipiti to <request>`)*
- **Português:** `tipiti: <pedido>` *(or `use o tipiti para <pedido>`)*

Your agent can inspect the input (`tipiti inspect`), verify embedded rules (`tipiti help`), propose or execute the safest command, and verify integrity (`tipiti verify`).

---

## 2. Quick Profile Decision Matrix

| Need | Profile | Mountable (`tipiti mount`)? | Typical Use |
| :--- | :--- | :---: | :--- |
| Fastest possible write | `fast` | Yes | Scratch snapshots, CI temp bundles |
| Good speed + strong ratio *(default)* | `balanced` | Yes | General folders, AI checkpoints |
| High throughput streaming | `max-stream` | Yes | 16-bit RAW, video masters, audio stems |
| Best mountable compression | `archival` | Yes | Cold vaults you still want to browse/mount |
| Fast random page reads | `random-db` | Yes | Live SQLite, Parquet, and ORC queries |
| Absolute smallest closed file | `ultra` | **No** *(non-NFS)* | Long-term cold storage (`extract` to read) |

> **Lossy safety rule:** Tipiti is **lossless by default** (`SHA-256` bit-exact). Opt-in `--lossy` / `--quality` only affects uncompressed media (`video`, `image`, `audio`) — logs, databases, binaries, code, and AI models are always protected as lossless.

---

## 3. Natural-Language Prompt Cookbook

### Photos, Video & Audio Offload
- `tipiti: archive ./card_offload into shoot.tipiti for maximum mountable lossless savings, verify it, and show how to mount it read-only`
- `tipiti: comprime ./ensaio_raw com proteção sem perdas, valida o SHA-256 e monta em /tmp/tipiti-mnt-ensaio sem extrair pro disco`

### AI & ML Checkpoints
- `tipiti: inspect ./model.gguf first, then pack it with the balanced profile and compare size vs original`
- `tipiti: compacta os blobs do Ollama nesta pasta sem depender de extensão de arquivo e valida o resultado`

### Searchable Logs & Remote Object Storage
- `tipiti: archive ./app_logs with archival profile, build a .tipiti.idx search sidecar, and search for "ERROR" since 2026-12-01 with stats`
- `tipiti: busca "timeout" em s3://meu-bucket/logs.tipiti trazendo só os blocos necessários e mostra as estatísticas`

### Live Databases Without Unpacking
- `tipiti: pack ./analytics.sqlite using random-db so I can run read-only SQLite queries straight off tipiti mount`

### Post-Quantum Encrypted Vaults (`TPQE v1`)
- `tipiti: generate a separate PQC key outside this repo (mode 0600), encrypt ./secrets into vault.tipiti for that public key, and never commit the private key`
- `tipiti: cifra ./financeiro usando criptografia pós-quântica com chave exclusiva deste projeto e me mostra o comando seguro de montagem`

### Closed Cold Archival (`--profile ultra`)
- `tipiti: compress ./raw_corpus into cold.tipiti using ultra; if any .zip or .tar.gz is inside, tell me to unpack it first instead of bypassing the guard`

### Project Governance (`tipiti.yaml`)
- `tipiti: create a strict tipiti.yaml for this repo, validate it with config check, and give me the config-sha256 digest to pin in CI`

---

## 4. Operational Guardrails

1. **Always verify after writing:** follow `tipiti create` with `tipiti verify <archive>` before deleting originals.
2. **Bound untrusted extraction:** pass `--max-output <SIZE>` (e.g., `--max-output 500M`) when extracting archives from external sources.
3. **Protect disk and RAM:** use `--disk-headroom`, `--memory-limit`, `--page-size`, `--threads`, and `--disk-swap` on constrained servers or containers.
4. **Separate cold and live tiers:** store closed `ultra` archives separately from mountable `archival` / `random-db` archives so tools never attempt to mount a `FLAG_NON_NFS` file.
5. **Keep keys and policies isolated:** never reuse PQC identities or global `TIPITI_*` env vars across different projects (see [Agent Harness Guide](AGENT_HARNESS_GUIDE.md)).

---

## Related Guides

- [Setup Guide & Platform Fixes](SETUP_GUIDE.md) — installation and troubleshooting per OS.
- [Agent Harness Guide](AGENT_HARNESS_GUIDE.md) — global vs. per-project harness rules and isolation.
- [Searchable Archives Guide](SEARCH_INDEX.md) · [Remote HTTP Range Guide](REMOTE_HTTP_RANGE.md)

