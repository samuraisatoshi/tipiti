# Tipiti `tipiti.yaml` Specification & LLM Agent Authoring Manual

Machine-oriented, authoritative specification for generating and validating `tipiti.yaml` configuration files against Tipiti's pure-`std` YAML subset parser (`crates/tipiti-cli/src/config_yaml.rs`) and policy resolver (`crates/tipiti-cli/src/profile.rs`).

> **Embedded offline access:** This document is also compiled directly into the `tipiti` binary with runtime SHA-256 verification and hidden control-character filtering. Read it from any standalone install via `tipiti help yaml` (or `tipiti --help yaml`), inspect hashes via `tipiti help --manifest`, and pin the root manifest with `--expect-manifest <64-HEX>` or `TIPITI_HELP_MANIFEST_SHA256`.

---

## 1. Agent Contract & Mandatory Loop

### Explicit Loading Model (No Auto-Discovery)
Tipiti **never** auto-discovers `./tipiti.yaml` or `~/.config/tipiti/config.yaml`. A YAML file is loaded **only** when passed explicitly:
1. CLI flag: `--config <path>` *(highest priority)*
2. Environment variable: `TIPITI_CONFIG=<path>` *(used when `--config` is omitted)*

### Mandatory 3-Step Execution Loop
1. **Generate or edit** `<path>` strictly conforming to §2 (subset grammar) and §3 (schema).
2. **Validate before use:** run `tipiti config check <path>`. Require exit code `0` and stdout `OK: <path> (<N> objectives)`. If it exits non-zero, repair using §7 and re-run until exit `0`. **Never** pass an unvalidated YAML file to `tipiti create`.
3. **Execute:** invoke `tipiti create <out.tipiti> <input...> --config <path> [--objective <name>]`. Explicit CLI flags override the YAML file.

### Integrity Verification (`--config-sha256` / `--config-md5`)
Tipiti supports optional pure-`std` digest verification (single-read, verified in constant time **before** UTF-8 decoding or YAML parsing, 4 MiB file cap):
- **Print digests:** `tipiti config hash <path>` → outputs `sha256:<64-hex>` and `md5:<32-hex>`.
- **Validate with pin:** `tipiti config check <path> [--sha256 HEX] [--md5 HEX]` (also accepts `--config-sha256` / `--config-md5` and env vars `TIPITI_CONFIG_SHA256` / `TIPITI_CONFIG_MD5`).
- **Enforce on `create`:** `tipiti create <out.tipiti> <input...> --config <path> [--config-sha256 HEX] [--config-md5 HEX]` (env vars `TIPITI_CONFIG_SHA256` / `TIPITI_CONFIG_MD5` used when CLI flags are omitted; optional case-insensitive `sha256:` / `md5:` prefix allowed).
- **Security guidance:** prefer **SHA-256** (`--config-sha256`) for tamper protection. **MD5** (`--config-md5`) is provided only for legacy compatibility (MD5 is not collision-resistant). Passing a checksum flag without `--config` or `TIPITI_CONFIG` is a hard error.

### Drop-In System Prompt / Tool Contract for LLM Agents
```text
You author tipiti.yaml files for Tipiti (pure-std strict YAML subset).
Rules:
1. Indentation uses spaces only (2 spaces per level). Never emit tabs, YAML lists (- item / []), anchors (& / *), merge keys (<<:), tags (!), multi-doc markers (---), multi-line scalars (| / >), or nested flow maps.
2. Top-level keys are ONLY: defaults, objectives (alias: profiles).
3. Inside types.<domain>, use ONLY keys: level, block_size, and (media domains video|image|audio ONLY) lossy OR quality (never both). Setting lossy/quality on logs|ndjson|tensors|binary|generic is a hard error.
4. Keep tensors at level 3..6 and block_size 4M..8M (never level 19). Keep logs/ndjson at max-stream (L15, 4M) for mountable density, or archival (L19, 16M..64M) only for cold non-seek archives.
5. When block_size is 32M or 64M, ensure page_size is auto or >= block_size (runtime clamps block_size to max(page_size, 1M)).
6. Always verify with `tipiti config check <path>` before invoking `tipiti create --config <path>`.
```

---

## 2. Strict YAML Subset Grammar

Tipiti parses YAML with a zero-dependency pure-`std` parser (`parse_yaml` in `crates/tipiti-cli/src/config_yaml.rs`). It is **not** a full YAML 1.2 parser.

### Allowed Syntax
- **Indentation:** UTF-8 ASCII spaces (`' '`) only. Use 2 spaces per nesting level.
- **Comments:** `#` starts a comment when outside `'...'` or `"..."` quotes (full-line or trailing).
- **Block mappings:** `key:` on its own line followed by more-indented `child_key: value` lines.
- **Scalar pairs:** `key: value`. Optional matching single (`'...'`) or double (`"..."`) quotes are stripped.
- **Flat inline flow maps:** `{ k1: v1, k2: v2 }` allowed **only** as the value of `types.<domain>`. Trailing commas are ignored.

### Hard Rejections (Do Not Emit)
| Construct | Parser Behavior |
| --- | --- |
| Tab `\t` in indentation | Hard error: `config line N: tabs are not allowed in YAML indentation` |
| YAML lists (`- item`, `[a, b]`) | Hard error (`expected 'key: value'` or unknown key) |
| Anchors/aliases (`&a`, `*a`, `<<:`), tags (`!str`) | Hard error |
| Multi-document markers (`---`, `...`) | Hard error (`expected 'key: value'`) |
| Multi-line scalars (`\|`, `>`) | Hard error |
| Nested flow maps (`{ a: { b: 1 } }`) or flow maps outside `types.<domain>` | Hard error |
| Unknown keys at any level | Hard error: `config line N: unknown ... key '...'` |
| Duplicate objective names under `objectives:` | Hard error: `config line N: duplicate objective '...'` |
| Empty key (`: value`) or scalar value on `defaults:`/`objectives:`/`objectives.<name>:` | Hard error |

### Scalar Value Types
| Type | Accepted Format | Invalid Examples |
| --- | --- | --- |
| `INT` | Base-10 integer within field range | `3.0`, `high` |
| `BOOL` | Case-insensitive `true`, `yes`, `on` or `false`, `no`, `off` | `1`, `0`, `enabled` |
| `SIZE` | Unsigned integer + optional case-insensitive **binary (`1024^n`)** suffix: `""`/`b`, `k`/`kb`/`kib`, `m`/`mb`/`mib`, `g`/`gb`/`gib`, `t`/`tb`/`tib` | `1.5G` (use `1536M`), `-4M`, `4mbps` |
| `STR` | Unquoted or matching `'...'` / `"..."` string | Unmatched quotes |

---

## 3. Exact Schema Reference

### Top-Level Keys (ONLY)
| Key | Alias | Type | Required | Description |
| --- | --- | --- | --- | --- |
| `defaults` | — | mapping | No | Global fallback scope applied before any selected objective. |
| `objectives` | `profiles` | mapping of `<name> -> scope` | No | Named objective profiles selected via `--objective <name>` or `defaults.objective`. |

### Scope Keys (Valid in `defaults` and `objectives.<name>`)
| Key | Alias | Type / Allowed Values | Default | Notes |
| --- | --- | --- | --- | --- |
| `base` | — | `fast \| balanced \| max-stream \| archival \| random-db \| ultra` (aliases: `max_stream`, `max`, `db`) | `balanced` | Sets baseline `level` and `block_size` (see §4). |
| `objective` | `profile` | `STR` | unset | Name of an objective in `objectives:` or a built-in profile. Used in `defaults` when CLI omits `--objective`/`--profile`. |
| `level` | — | `INT` `1..=22` | from `base` | Compression level (`20..=22` via `ZSTD_CCtx` ultra controls). |
| `block_size` | — | `SIZE` `64K..=128M` | from `base` | Independent block size; clamped at runtime to `max(page_size, 1M)` (see §4). |
| `page_size` | — | `auto` or `SIZE` | `auto` | Memory page budget (use `>= block_size` when specifying `32M`/`64M`; runtime enforces floor). |
| `threads` | — | `INT` `>= 1` | auto-probed | Worker threads; `0` is rejected. |
| `dedup` | — | `BOOL` | `true` | Block deduplication. Set `false` for unique streams, benchmarks, or tight RAM. |
| `disk_swap` | — | `BOOL` | runtime default | Spill temporary buffers to disk under memory pressure. |
| `disk_headroom` | — | `SIZE` | `64M` | Free disk headroom reserve. |
| `memory_limit` | — | `SIZE` | auto-probed | Explicit RAM ceiling for compression pipeline. |
| `ram_floor` | — | `SIZE` | `1G` | Reserve free RAM floor before adaptive governor backs off threads/cache. |
| `gpu_mem_limit` | — | `SIZE` | auto-probed | Explicit GPU memory ceiling for unified/device offload budgets. |
| `gpu` | — | `BOOL` | auto-probed | Apple Silicon Metal 4 dedup acceleration (no-op when Metal is absent). |
| `lossy` | — | `near \| high \| balanced \| streaming` | lossless | Media preset: `near=q92`, `high=q82`, `balanced=q68`, `streaming=q52`. **Mutually exclusive with `quality`.** Ignored on non-media domains. |
| `quality` | — | `INT` `1..=100` | lossless | `1..=99` = lossy, `100` = lossless, `0` or `>100` rejected. **Mutually exclusive with `lossy`.** Ignored on non-media domains. |
| `lossy_scope` | — | `all \| video \| image \| audio` | `all` | Filters scope-level `lossy`/`quality` to specific media domains. |
| `types` | — | mapping of `<domain> -> rule` | empty | Per-domain overrides (inline `{ ... }` or indented block). |

### Domain Keys Inside `types:`
| Canonical Key | Accepted Aliases | Category | Codec / Payload Examples | `lossy` / `quality` Allowed? |
| --- | --- | --- | --- | --- |
| `logs` | `log` | Non-media | Syslog, SSH, cloud logs (`auto/log`, `auto/tpl`) | **NO (hard parse error)** |
| `ndjson` | `jsonl`, `json` | Non-media | Nested NDJSON / JSONL (`auto/jsn`, `TJ2\x01`) | **NO (hard parse error)** |
| `tensors` | `tensor`, `ai` | Non-media | `.safetensors`, `.gguf` (`BF16`/`FP16`/`MXFP4`/`Q8_0`, `auto/tns`) | **NO (hard parse error)** |
| `binary` | `bin` | Non-media | ELF, Mach-O, PE, homology binaries (`auto/bin`) | **NO (hard parse error)** |
| `generic` | `text`, `default` | Non-media | Source code, prose, unknown/pre-compressed payloads | **NO (hard parse error)** |
| `video` | — | Media | Y4M, AVI, MOV, MKV (`auto/vid`) | YES (lossless by default) |
| `image` | `images`, `raw16` | Media | 16-bit RAW, TIFF, DNG, DPX, EXR, PPM (`auto/r16`, `auto/img`); alpha always lossless | YES (lossless by default) |
| `audio` | `pcm` | Media | WAV, RF64, AIFF, CAF 24-bit / 32-bit float (`auto/pcm`) | YES (lossless by default) |

### Keys Allowed Inside `types.<domain>` (ONLY)
| Key | Type / Allowed Values | Constraint |
| --- | --- | --- |
| `level` | `INT` `1..=22` | Allowed on all domains (`20..=22` use `ZSTD_CCtx` ultra controls). |
| `block_size` | `SIZE` `64K..=128M` | Allowed on all domains. |
| `lossy` | `near \| high \| balanced \| streaming` | Media domains only; cannot combine with `quality`. |
| `quality` | `INT` `1..=100` | Media domains only; cannot combine with `lossy`. |

*Do **not** place `dedup`, `threads`, `page_size`, `disk_swap`, `disk_headroom`, `memory_limit`, `ram_floor`, `gpu_mem_limit`, `gpu`, `base`, `objective`, or `lossy_scope` inside `types.<domain>` — they are scope-level keys only.*

---

## 4. Deterministic Resolution & Precedence Algorithm

### 6-Tier Precedence (Highest → Lowest)
1. **Explicit CLI flags** (`--level`, `--block-size`, `--page-size`, `--threads`, `--memory-limit`, `--disk-headroom`, `--no-dedup`, `--disk-swap`, `--no-gpu`, `--lossy`, `--quality`, `--lossy-scope`)
2. **`objectives.<selected>.types.<domain>`**
3. **`objectives.<selected>`** (scope-level keys)
4. **`defaults.types.<domain>`**
5. **`defaults`** (scope-level keys)
6. **`base` built-in profile** (`objectives.<selected>.base`, else `defaults.base`, else `balanced`)

*Note on `objective` selection:* `selected = cli_objective_or_profile.or(defaults.objective)`. If `selected` matches a key in `objectives:`, that objective is loaded; else if it matches a built-in profile name (`fast`, `balanced`, `max-stream`, `archival`, `random-db`, `ultra`, `max_stream`, `max`, `db`), that built-in profile is used; else hard error.

### Built-In `base` Profiles
| `base` | `default_level` | `default_block_size` |
| --- | --- | --- |
| `fast` | `1` | `1M` |
| `balanced` | `3` | `ndjson`: `4M`, `binary`: `16M`, all others: `1M` |
| `max-stream` | `15` | `4M` |
| `archival` | `19` | `16M` |
| `random-db` *(alias `db`)* | `1` | `64K` *(lossless SQLite/DuckDB/Parquet over `tipiti mount`)* |
| `ultra` | `22` | `64M` *(strictly lossless closed cold archival; sets `FLAG_NON_NFS`, cannot mount)* |

### Effective Block-Size Clamping Formula
raw_block = resolved.block_size
  .unwrap_or(match domain {
      ndjson => 4M,
      binary => 16M,
      _      => 1M,
  })
effective_block = clamp(raw_block, 64K, max(page_size, 1M))
```
**Critical pitfall:** Setting `block_size: 32M` or `64M` alongside `page_size: 16M` silently clamps `effective_block` down to `16M`. Always set `page_size: auto` or `page_size >= block_size`.

### Lossless Enforcement Contract
- Non-media domains (`logs`, `ndjson`, `tensors`, `binary`, `generic`) **always** resolve to `LossyConfig::lossless()` at runtime — even if a scope sets `lossy: near` or `quality: 80`.
- Inside `types.<non-media>`, specifying `lossy` or `quality` is rejected at **parse time** with `config line N: lossy/quality is forbidden on non-media type '...'`.

---

## 5. Agent Decision Matrix

Select parameters based on workload, access pattern, and RAM budget. Ratios and speeds below are measured on reproducible public corpora (`100% SHA-256 = OK`).

| Intent / Workload | Recommended `base` | Key Overrides | Measured Evidence / Rationale |
| --- | --- | --- | --- |
| **Hot ingest / low latency** | `fast` | `level: 1`, `block_size: 1M` | Minimum write latency and finest random-seek granularity. |
| **General + `tipiti mount` streaming** | `balanced` | *(defaults: `L3`, `ndjson=4M`, `binary=16M`)* | `gharchive_ndjson` (`63.98 MB`): `4.19 MB` (`15.27×`, `-27.0%` vs `zstd -3`), M5 8T `238.1 / 1,282.6 MB/s`, RPi 4 4T `18.4 / 139.1 MB/s`. |
| **Write once, mount/query many** | `max-stream` | `dedup: false`; `ndjson: { level: 15, block_size: 4M }`; `logs: { level: 12..15, block_size: 4M }` | Beats `zstd -19` on `gharchive_ndjson` (**`3.72 MB`** vs `3.82 MB`, 17 seekable `4M` blocks) and `loghub_openssh` (**`2.42 MB`** vs `2.86 MB`, `23×` faster enc on RPi 4). |
| **Cold archive / transfer (no random seek)** | `archival` | `block_size: 32M` (or `64M` with `page_size: 64M` / `auto`); `dedup: false` | `gharchive_ndjson`: `16M` → **`3.37 MB`** (`19.00×`), `32M` → **`3.14 MB`** (`20.35×`), `64M` → **`3.00 MB`** (`21.32×`, `-21.5%` vs `zstd -19`, M5 `787.2 MB/s` dec). `loghub_openssh` `16M` → **`2.14 MB`** (`32.68×`, `-25.2%` vs `zstd -19`). |
| **AI checkpoints (`tensors`)** | `balanced` or custom | `tensors: { level: 3, block_size: 4M }` *(or `level: 6, block_size: 8M` cold)* | Byte-plane transform already captures BF16/MXFP4 structure (`smollm2_bf16`: `180.77 MB` vs `200.70 MB` `zstd -3`). Higher zstd levels burn CPU for minimal gain. |
| **Low-RAM edge / SBC (e.g., RPi 4, 4–8 GB)** | `max-stream` or `balanced` | `threads: 2..4`, `page_size: 64M`, `dedup: false`, `block_size <= 16M` (`32M` only with `threads: 2`) | Prevents RAM pressure from `threads × block_size` working sets. Enable `disk_swap: true` if host RAM is tight. |
| **Media preview / transcode origin** | `balanced` | `video: { lossy: near }`, `image: { lossy: near }`, `audio: { level: 3 }` | Only when user explicitly authorizes lossy media. Non-media types stay bit-exact lossless. |

### Anti-Patterns (Never Do This)
1. **Do not invent keys** (e.g., `version: 1`, `codec:`, `compression:`, `rules:`) — parser rejects all unknown keys.
2. **Do not set `lossy` or `quality` on non-media types** (`logs`, `ndjson`, `tensors`, `binary`, `generic`).
3. **Do not set `level: 19` on `tensors`** — use `level: 3..6`, `block_size: 4M..8M`.
4. **Do not set `block_size: 32M`/`64M` with a smaller `page_size`** — runtime silently clamps down to `max(page_size, 1M)`.
5. **Do not assume Tipiti auto-loads `tipiti.yaml`** — always pass `--config <path>` or set `TIPITI_CONFIG=<path>`.

---

## 6. Golden Validated YAML Templates

Every YAML block below is validated against `tipiti config check`.

### 6.1 Mixed Enterprise Pipeline (`cold-audit`, `cold-archival`, `streaming-origin`)
Matches `tipiti config init tipiti.yaml`.
```yaml
defaults:
  objective: balanced       # fast | balanced | max-stream | archival
  page_size: auto           # auto or SIZE (e.g. 64M, 256M)
  dedup: true
  disk_headroom: 64M

objectives:
  cold-audit:               # write once, query via tipiti mount with reasonable seek
    base: max-stream        # level 15, block_size 4M
    dedup: false
    types:
      logs:    { level: 12, block_size: 4M }
      ndjson:  { level: 15, block_size: 4M }
      tensors: { level: 3,  block_size: 4M }
      binary:  { level: 9,  block_size: 16M }

  cold-archival:            # maximum cold density (accept slower encode, coarser seek)
    base: archival          # level 19, block_size 16M
    block_size: 32M
    dedup: false
    types:
      ndjson:  { level: 19, block_size: 32M }
      logs:    { level: 19, block_size: 16M }
      tensors: { level: 6,  block_size: 8M }

  streaming-origin:         # transcode farm / media preview over tipiti mount
    base: balanced
    types:
      video: { lossy: near }
      image: { lossy: near }
      audio: { level: 3 }
```
Usage:
```sh
tipiti config check tipiti.yaml
tipiti create audit.tipiti /var/log/app --config tipiti.yaml --objective cold-audit
tipiti create cold.tipiti /archive/2026 --config tipiti.yaml --objective cold-archival
```

### 6.2 Low-RAM Edge / Raspberry Pi 4 Log & NDJSON Collector (`edge-stream`, `edge-cold`)
Bounded memory (`page_size: 64M`, `dedup: false`, capped threads).
```yaml
defaults:
  objective: edge-stream
  page_size: 64M
  threads: 4
  dedup: false
  disk_swap: true
  disk_headroom: 128M

objectives:
  edge-stream:
    base: max-stream
    types:
      logs:   { level: 12, block_size: 4M }
      ndjson: { level: 15, block_size: 4M }
      generic: { level: 3, block_size: 1M }

  edge-cold:
    base: archival
    threads: 2
    block_size: 16M
    types:
      logs:   { level: 19, block_size: 16M }
      ndjson: { level: 19, block_size: 32M }
```
Usage:
```sh
tipiti config check edge.yaml
tipiti create edge-logs.tipiti /var/log --config edge.yaml --objective edge-stream
tipiti create edge-monthly.tipiti /data/gharchive --config edge.yaml --objective edge-cold
```

### 6.3 AI Lab Checkpoint & Cluster Telemetry Registry (`checkpoint-hot`, `checkpoint-cold`)
Keeps `tensors` fast (`L3`–`L6`) while tightly packing cluster logs and NDJSON metrics.
```yaml
defaults:
  objective: checkpoint-hot
  page_size: auto
  dedup: true
  gpu: true

objectives:
  checkpoint-hot:
    base: balanced
    types:
      tensors: { level: 3, block_size: 4M }
      logs:    { level: 9, block_size: 4M }
      ndjson:  { level: 9, block_size: 4M }
      binary:  { level: 6, block_size: 16M }

  checkpoint-cold:
    base: max-stream
    dedup: false
    types:
      tensors: { level: 6,  block_size: 8M }
      logs:    { level: 15, block_size: 4M }
      ndjson:  { level: 15, block_size: 4M }
      binary:  { level: 12, block_size: 16M }
```
Usage:
```sh
tipiti config check ai-registry.yaml
tipiti create run-42.tipiti /checkpoints/run-42 --config ai-registry.yaml --objective checkpoint-hot
tipiti create run-42-cold.tipiti /checkpoints/run-42 --config ai-registry.yaml --objective checkpoint-cold
```

### 6.4 Compliance Cold Vault & Broadcast Mezzanine (`compliance-max`, `mezzanine-lossless`, `proxy-preview`)
Demonstrates block-style `types.<domain>` syntax, `64M` non-seek archival, lossless mezzanine, and opt-in media proxy.
```yaml
defaults:
  page_size: 64M
  disk_headroom: 256M

objectives:
  compliance-max:
    base: archival
    dedup: false
    block_size: 64M
    types:
      ndjson:
        level: 19
        block_size: 64M
      logs:
        level: 19
        block_size: 32M
      binary:
        level: 15
        block_size: 16M

  mezzanine-lossless:
    base: balanced
    dedup: true
    types:
      video:
        level: 3
        block_size: 4M
      image:
        level: 3
        block_size: 4M
      audio:
        level: 3
        block_size: 4M

  proxy-preview:
    base: balanced
    lossy_scope: video
    types:
      video:
        quality: 82
        block_size: 4M
      image:
        lossy: near
      audio:
        level: 3
```
Usage:
```sh
tipiti config check vault.yaml
tipiti create sec-2026.tipiti /vault/ndjson --config vault.yaml --objective compliance-max
tipiti create master.tipiti /media/y4m --config vault.yaml --objective mezzanine-lossless
tipiti create proxy.tipiti /media/y4m --config vault.yaml --objective proxy-preview
```

---

## 7. Error Diagnostic & 1-Turn Self-Repair Table

| Error Substring from `tipiti config check` / `create` | Root Cause | Deterministic Fix |
| --- | --- | --- |
| `tabs are not allowed in YAML indentation` | Tab `\t` used for indentation | Replace every leading tab with 2 spaces. |
| `expected 'key: value'` | List item (`- x`), `---`, or scalar line | Remove lists/doc markers; emit `key: value` mappings only. |
| `unknown top-level key '...'` | Key outside `defaults` / `objectives` / `profiles` | Move key inside `defaults:` or `objectives.<name>:` or delete it. |
| `unknown key '...'` | Invalid scope key (e.g., `codec`, `version`) | Use only scope keys listed in §3. |
| `unknown type rule key '...'` | Scope-only key placed inside `types.<domain>` | Move `dedup`/`threads`/`page_size`/etc. up to scope level; keep only `level`, `block_size`, `lossy`, `quality` inside `types.<domain>`. |
| `unknown file type '...'` | Invalid domain name under `types:` | Use `logs`, `ndjson`, `tensors`, `video`, `image`, `audio`, `binary`, or `generic`. |
| `lossy is forbidden on non-media type` / `quality is forbidden on non-media type` | `lossy` or `quality` set on `logs`, `ndjson`, `tensors`, `binary`, or `generic` | Remove `lossy`/`quality` from that domain; non-media is strictly lossless. |
| `cannot set both lossy and quality` / `cannot combine lossy and quality` | Both keys set on the same scope or domain rule | Keep exactly one (`lossy` preset OR numeric `quality`). |
| `compression level ... out of range` | `level` not in `1..=22` | Clamp integer to `1..=22`. |
| `cannot enable lossy mode with --profile ultra` | `lossy`/`quality` combined with `ultra` | Remove `lossy`/`quality` (`ultra` is strictly lossless). |
| `block size out of range` | `block_size` not in `64K..=128M` | Use a size between `64K` and `128M`. |
| `invalid --quality ...` | `quality` is `0` or `> 100` | Use `1..=99` (lossy) or `100` (lossless). |
| `invalid integer ... for 'threads'` / `'threads' must be >= 1` | Non-integer or `0` threads | Set integer `>= 1` or omit key for auto-probe. |
| `invalid bool '...'` | Non-boolean token | Use `true` or `false` (`yes`/`no`/`on`/`off` also accepted). |
| `unknown size suffix` / `invalid integer in size` | Decimal (`1.5G`), negative, or bad unit | Convert to integer with `b`/`K`/`M`/`G`/`T` (e.g., `1536M`). |
| `expected inline map '{...}'` | Value after `types.<domain>:` is not `{ ... }` | Wrap inline keys in `{ level: 15, block_size: 4M }` or indent on next lines. |
| `duplicate objective '...'` | Objective name defined twice | Rename or merge into a single objective block. |
| `objective/profile '...' not found` | `--objective` / `defaults.objective` mismatch | Match an exact key under `objectives:` or a built-in profile (`fast`, `balanced`, `max-stream`, `archival`, `random-db`, `ultra`). |
| `read config ...: No such file or directory` | Wrong path in `--config` or `TIPITI_CONFIG` | Pass the exact existing file path. |
| `config SHA-256 mismatch` / `config MD5 mismatch` | File content changed or wrong pinned digest | Re-verify file provenance; regenerate pin with `tipiti config hash <path>` only for trusted updates. |
| `invalid SHA-256 digest length` / `invalid MD5 digest length` / `invalid hex character` | Malformed digest string | Pass 64 hex chars (SHA-256) or 32 hex chars (MD5), optional `sha256:`/`md5:` prefix. |
| `--config-sha256/--config-md5 requires --config` | Digest given without config file | Pass `--config <path>` or set `TIPITI_CONFIG=<path>`. |
| `config ... exceeds 4194304 byte limit` | Config file larger than 4 MiB cap | Point `--config` to a valid `tipiti.yaml` file (`<= 4 MiB`). |
