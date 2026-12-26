# Tipiti Reproducible Benchmarks (`x86_64` & Raspberry Pi 4 `ARM64`)

Self-contained benchmark harness comparing **Tipiti** against `lz4 -1`, `zstd -3`, `zstd -19`, `gzip -6` (`pigz -6` for multi-thread), `brotli -6`, and `xz -6` across public real-world corpora with strict **thread locking** (`1` thread and `N` threads), **Max RSS** measurement, and **100% SHA-256 round-trip verification**.

Zero Python dependencies — pure Bash + standard Unix utilities.

---

## 1. Prerequisites

**Rust toolchain:** Rust `>= 1.88` (`edition = "2024"`, via [rustup](https://rustup.rs)). Distro-packaged compilers such as Debian 13's `rustc 1.85.1` are below MSRV and cannot compile `tipiti`.

### Debian 13 (`x86_64` VM) / Raspberry Pi OS (`ARM64`)
```sh
sudo apt-get update && sudo apt-get install -y \
  build-essential libzstd-dev curl unzip time \
  lz4 zstd gzip pigz brotli xz-utils
```

### macOS (`ARM64`)
```sh
brew install zstd lz4 brotli xz pigz
```

---

## 2. Quickstart

### Auto-detect hardware (`standard` on Debian 13 VM, `rpi4` on Raspberry Pi 4)
```sh
./benchmarks/run.sh
```

### Explicit Debian 13 `x86_64` VM (8 vCPUs, 15 GB RAM)
```sh
./benchmarks/run.sh --profile standard --threads 1,8
```

### Explicit Raspberry Pi 4 (`ARM64`, 2–8 GB RAM)
```sh
./benchmarks/run.sh --profile rpi4 --threads 1,4
```

### Fast local smoke test (< 15s, no downloads)
```sh
./benchmarks/run.sh --profile smoke --threads 1,4
```

Results are written automatically to:
- `benchmarks/out/results_<arch>_<profile>.md` (Markdown report table)
- `benchmarks/out/results_<arch>_<profile>.json` (machine-readable JSON)

Both `benchmarks/cache/` and `benchmarks/out/` are gitignored.

---

## 3. Public Corpora

| Corpus ID | Source | Size | `rpi4` | `standard` |
| --- | --- | ---: | :---: | :---: |
| `loghub_openssh` | Loghub OpenSSH real server logs (`zenodo.org/records/8196385/files/SSH.tar.gz`) | ~70 MB | Yes | Yes |
| `gharchive_ndjson` | GitHub Archive NDJSON, deterministic 64 MiB slice (`data.gharchive.org/2024-01-01-12.json.gz`) | 64 MiB | Yes | Yes |
| `silesia` | Silesia generic compression corpus (`sun.aei.polsl.pl/~sdeor/corpus/silesia.zip`) | ~211 MB | Yes | Yes |
| `smollm2_bf16` | `HuggingFaceTB/SmolLM2-135M` Safetensors (`BF16`) | 269 MB | Yes | Yes |
| `parakeet_mxfp4` | `Trinity-Inference/parakeet-unified-en-0.6b-UD-MXFP4-Q6-GPTQ-GGUF` (`MXFP4`) | 374 MB | Yes | Yes |
| `qwen25_bf16` | `Qwen/Qwen2.5-0.5B` Safetensors (`BF16`) | 988 MB | No | Yes |

Use `--extra-file /path/to/checkpoint.gguf` to include additional local checkpoints in the same run.

---

## 4. Thread Locking & Reported Metrics

- **`tipiti`:** locked via both `--threads <T>` and `TIPITI_THREADS=<T>` (with automatic `--page-size 16M` for `< 4 GiB` RAM and `64M` for `< 10 GiB` RAM on Raspberry Pi 4).
- **Competitors:** locked to `1` and `N` threads (`zstd -T<T>`, `xz -T<T>`, `pigz -p <T>`, `lz4 -T<T>` when supported by the installed `lz4` CLI). Inherently single-threaded CLIs (`brotli`, plain `gzip`, older `lz4`) run once at `1` thread.
- **Metrics reported per row:** Compression Ratio (`×`), Space Saved (`%`), Encode `MB/s`, Decode `MB/s`, Encode Peak RSS (`MiB`), Decode Peak RSS (`MiB`), and `SHA-256` verification (`OK`/`FAIL`).
