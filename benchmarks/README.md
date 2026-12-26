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

### Compare built-in compression objectives (`balanced`, `max-stream`, `archival`)
```sh
./benchmarks/run.sh --tipiti-objectives balanced,max-stream,archival
```

### Use an explicit YAML config (see [`docs/CONFIG_YAML_SPEC.md`](../docs/CONFIG_YAML_SPEC.md))
```sh
./target/release/tipiti config init tipiti.yaml
./benchmarks/run.sh --tipiti-config tipiti.yaml --tipiti-objectives cold-audit,cold-archival
```

`run.sh` rebuilds `target/release/tipiti` via `cargo build --release --locked` by default so benchmarks always match `HEAD`; pass `--no-build` to reuse an existing binary explicitly.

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

---

## 5. Step-by-Step Guide for Independent Linux `x86_64` Machines

Use this copy-pasteable flow on a clean Linux `x86_64` server or VM (e.g., Debian 13, Ubuntu 24.04+, Fedora/RHEL) to reproduce the full post-`TJ2\x01` benchmark suite.

### Step 1: Clone or update the repository
```sh
git clone https://github.com/samuraisatoshi/tipiti.git
cd tipiti
# Or, if already cloned:
git checkout main && git pull --ff-only
```

### Step 2: Install system packages and Rust `>= 1.88` via `rustup`
Debian 13 / Ubuntu:
```sh
sudo apt-get update && sudo apt-get install -y \
  build-essential libzstd-dev curl unzip time \
  lz4 zstd gzip pigz brotli xz-utils
```
Fedora / RHEL:
```sh
sudo dnf install -y \
  gcc make zstd-devel curl unzip time \
  lz4 zstd gzip pigz brotli xz
```
Install current stable Rust (distro packages such as Debian 13's `rustc 1.85.1` are below MSRV `1.88` and cannot compile `tipiti`):
```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
rustc --version
```

### Step 3: Run the full 6-corpus reproducible benchmark (post-`TJ2\x01` + profiles)
```sh
./benchmarks/run.sh --profile standard --threads 1,$(nproc) --strict-tools
```
On an 8-vCPU VM, that is equivalent to `--threads 1,8`. To compare `balanced`, `max-stream`, and `archival` objectives side by side (including `gharchive_ndjson` and `silesia`):
```sh
./benchmarks/run.sh --profile standard --threads 1,$(nproc) --tipiti-objectives balanced,max-stream,archival --strict-tools
```
Or benchmark custom objectives from a `tipiti.yaml` validated against [`docs/CONFIG_YAML_SPEC.md`](../docs/CONFIG_YAML_SPEC.md):
```sh
./benchmarks/run.sh --profile standard --threads 1,$(nproc) --tipiti-config tipiti.yaml --tipiti-objectives cold-audit,cold-archival --tools tipiti
```
For a quick (~15s) NDJSON-only check of the `TJ2\x01` codec:
```sh
./benchmarks/run.sh --profile standard --corpora gharchive_ndjson --threads 1,$(nproc) --strict-tools
```

### Step 4: Optional hardware probe & Linux `tipiti mount` NFSv3 check
```sh
./target/release/tipiti probe   # Verify tensor_simd=avx2 (or sse2) on x86_64
./target/release/tipiti create /tmp/gharchive.tipiti benchmarks/cache/gharchive_64m.ndjson --no-dedup
./target/release/tipiti verify /tmp/gharchive.tipiti
./target/release/tipiti mount /tmp/gharchive.tipiti --serve-only --cache-size 256M --buffer-size 128M
# Or mount read-only onto a directory (requires nfs-common / mount.nfs):
# mkdir -p /tmp/tipiti-mnt && ./target/release/tipiti mount /tmp/gharchive.tipiti /tmp/tipiti-mnt --buffer-size auto
```

### Step 5: Artifacts to collect and share back
- `benchmarks/out/results_x86_64_standard.md`
- `benchmarks/out/results_x86_64_standard.json`
- Commit SHA and CPU info:
```sh
git rev-parse --short HEAD
lscpu | head -n 20
```

> **One-click CI alternative:** Maintainers can also trigger the `ci` workflow via `workflow_dispatch` with `run_x86_bench=true` on GitHub Actions (`ubuntu-latest` `x86_64`) to run `gharchive_ndjson,loghub_openssh` (`1,4` threads, `balanced,max-stream`) and download the `x86_64-bench-smoke` artifact without affecting normal push or PR runs.
