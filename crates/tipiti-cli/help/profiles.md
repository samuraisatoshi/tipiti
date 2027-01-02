# Tipiti Compression Profiles & Block Sizing

Control speed, compression ratio, and random-seek granularity with `--profile` (alias `--objective`), or override directly with `--level` (`1..=22`) and `--block-size` (`64K..=128M`).

## Built-In Profiles
| Profile | Default Level | Default Block Size | Best For | Trade-Off |
| --- | ---: | --- | --- | --- |
| `fast` | `1` | `1M` | Hot ingest, finest seek | Fastest write, larger archive |
| `balanced` *(default)* | `3` | `1M` (`4M` NDJSON, `16M` binary) | General use + `tipiti mount` | Balanced ratio, speed, and random access |
| `max-stream` | `15` | `4M` | Write once, mount/query many | Slower encode; beats `zstd -19` on logs/NDJSON with `4M` seek and fast decode |
| `archival` | `19` | `16M` *(up to `64M`)* | Cold backup / transfer | High density, mountable over NFSv3 |
| `random-db` *(alias `db`)* | `1` | `64K` | SQLite / DuckDB / Parquet over `tipiti mount` | Lowest read amplification (~16×–256× less decode per 4 KiB page read), slightly larger archive |
| `ultra` *(non-NFS)* | `22` | `64M` | Closed cold archival (`FLAG_NON_NFS`, strictly lossless) | Beats `xz -9e` & `7z PPMd`; slower encode/decode; **cannot be mounted** over NFSv3 |

## Precedence Order (Highest to Lowest)
1. Explicit CLI flags (`--level`, `--block-size`, `--page-size`, `--threads`, `--no-dedup`, `--lossy`, `--quality`)
2. `objectives.<selected>.types.<domain>`
3. `objectives.<selected>`
4. `defaults.types.<domain>`
5. `defaults`
6. `base` built-in profile (`balanced` if omitted)

## Effective Block-Size Clamping Formula
```text
effective_block = clamp(resolved_block_or_domain_default, 64K, max(page_size, 1M))
```
Always ensure `page_size: auto` or `page_size >= block_size` when configuring `32M` or `64M` archival blocks.

## Recommended Domain Defaults
- **Logs (`logs`):** `max-stream` (`L12..15`, `4M`) for mountable audits; `archival` (`L19`, `16M`) for cold vaults.
- **Nested NDJSON (`ndjson`, `TJ2`):** `balanced` (`L3`, `4M`) for fast ingest; `max-stream` (`L15`, `4M`) for seekable density; `archival` (`L19`, `32M..64M`) for cold non-seek archives.
- **AI Tensors (`tensors`):** `L3`, `4M` (hot) or `L6`, `8M` (cold). Do not use `L19`.
- **Binaries (`binary`):** `L9..15`, `16M`.
- **16-bit RAW imagery:** Headered formats (`DNG`, `TIFF`, `PPM`, `PGM`, `EXR`, `DPX`) auto-detect; headerless `.raw` files require `--raw-geom WxH:MODE` (`rgb16`/`bayer16`/`gray16`, `le`/`be`) to enable `auto/r16`.
- **Closed cold archives (no mount needed):** `--profile ultra` (`L22`, `64M`, strictly lossless, `FLAG_NON_NFS`).
- **Low-RAM Edge / SBC (4-8 GiB RAM):** `page_size: 64M`, `threads: 2..4`, `dedup: false`, `block_size <= 16M` (`32M` only with `threads: 2`).
