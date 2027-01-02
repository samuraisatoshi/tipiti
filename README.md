<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Squeeze the excess. Preserve the essence. Access without exploding." width="760" />
</p>

# Tipiti

[![DOI](https://zenodo.org/badge/DOI/10.5281/zenodo.25822429.svg)](https://doi.org/10.5281/zenodo.25822429)
[![Release](https://img.shields.io/github/v/release/samuraisatoshi/tipiti)](https://github.com/samuraisatoshi/tipiti/releases/latest)
[![License: AGPL v3 + Commercial](https://img.shields.io/badge/License-AGPL--3.0%20%2B%20Commercial-1B3B6F.svg)](LICENSE)

[English](README.md) · [Português](README.pt-BR.md) · [Wiki](https://github.com/samuraisatoshi/tipiti/wiki) · [Releases](https://github.com/samuraisatoshi/tipiti/releases/latest) · [Video Tour](https://youtu.be/EsXlo8ZpgZs) · [Paper (DOI)](https://doi.org/10.5281/zenodo.25822429)

> **Squeeze the excess. Preserve the essence. Access without exploding.**
>
> *Tipiti* (*tepytí* in **Old Tupi**, a classical Indigenous language of Brazil) is the woven Amazonian press used to squeeze out excess liquid while keeping the core substance intact — celebrated in traditional craft and the folkloric *Dança do Tipiti*.

**Tipiti** is an intelligent archival container that recognizes what each file actually is — RAW photos, studio audio, video masters, logs, or AI models — so it shrinks far tighter than generic ZIP/zstd **without losing a single bit**. Better yet: with `tipiti mount`, you browse, query, stream, or import files directly from the compressed archive **without unpacking it to disk**.

---

## See It in Action

<p align="center">
  <a href="https://youtu.be/EsXlo8ZpgZs">
    <img src="docs/assets/tipiti-youtube-thumbnail.png" alt="Watch the Tipiti 10-minute tour on YouTube" width="760" />
  </a>
  <br />
  <sub><a href="https://youtu.be/EsXlo8ZpgZs">▶ Watch the 10-minute walkthrough on YouTube</a> — ontology, Shannon entropy, real-world workflows, and hands-on live mount.</sub>
</p>

| Smart Entropy Routing (Zero Bloat) | Live `tipiti mount` (Zero Extraction) |
| :---: | :---: |
| <img src="docs/assets/tipiti-entropy-routing.gif" alt="Bit-level Shannon entropy routing demo" width="370" /> | <img src="docs/assets/tipiti-live-mount-demo.gif" alt="Dual-window live NFSv3 database import without unpacking" width="370" /> |
| <sub>Low-entropy data gets domain-squeezed; already-compressed MP4/HEIC pass straight through untouched.</sub> | <sub>Active blocks wake up inside a bounded RAM cache — import DBs or scrub video with zero temp dump on SSD.</sub> |

<sub>Want more demos? See the <a href="https://github.com/samuraisatoshi/tipiti/wiki/Media-Showcase-and-Demos">Videos &amp; Demos Gallery</a> in the Wiki.</sub>

---

## What Problem Does Tipiti Solve?

One-size-fits-all compressors treat a photo shoot the same way as a server log. Tipiti acts like a smart press tailored to each workload:

| Who | The Everyday Pain | How Tipiti Helps |
| --- | --- | --- |
| **Photographers & Videomakers** | *"My SSD filled up after offloading SD/CFexpress cards, and I cannot risk losing quality."* | Shrinks 16-bit RAW (`-29.8%`), lossless broadcast video (smaller than `FFV1 L3`), and 5.1 24-bit audio (`-52.2%`) with exact `SHA-256` fidelity — and opens files in place via `tipiti mount`. |
| **Data, SRE & DevOps** | *"Unpacking gigabytes of cold logs or DB dumps just to audit or import blows up my disk."* | Packs cold logs up to **`32.7×` smaller** (`120×` faster encode than `zstd -19` on RPi 4) and nested JSON `-27%` smaller than `zstd -3`. Audit or stream-import straight off `tipiti mount`. |
| **AI & ML Teams** | *"Huge `BF16` / `GGUF` / `Safetensors` checkpoints eat storage and bandwidth while `zstd` barely helps."* | Auto-detects tensor layouts with zero config (`-489 MiB` on `gpt-oss-20b`, `49×` faster encode than `xz -6` on `smollm2_bf16`, `450–532 MB/s` Xeon AVX2 decode). |
| **Studios, Audio & Cloud** | *"Mixing `MP4`/`HEIC`/`JPEG` with raw masters wastes CPU and inflates the archive."* | Already-compressed files pass through with **zero bloat**, while projects gain deduplication and optional post-quantum encryption (`TPQE v1`). |
| **Honest Boundary** | *Last-mile consumer playback (`AV1`, `HEVC`, `Opus` + DRM on phones/TVs)* | Keep existing delivery codecs for end users. Tipiti shines in masters, cold vaults, and instant zero-extract storage. |

---

## Install by Platform

### Homebrew (Recommended — macOS & Linux)
Prebuilt binaries for **macOS Apple Silicon**, **Linux `x86_64`**, and **Raspberry Pi ≥ 4 (`ARM64`)** (Intel macOS builds from source):
```sh
brew install samuraisatoshi/tap/tipiti
tipiti --version
```

### Conda (Python / Data / ML Environments)
Install immediately from the [`prefix.dev` (`samuraisatoshi/tap`)](https://prefix.dev/channels/@samuraisatoshi/tap) channel (auto-published on each release tag via `rattler-build`):
```sh
conda install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
# or with pixi
pixi global install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
tipiti --version
```
<sub>`conda-forge` submission is also under review in [`conda-forge/staged-recipes#36470`](https://github.com/conda-forge/staged-recipes/pull/36470) — once merged, `conda install -c conda-forge tipiti` works without specifying the channel URL. See [`packaging/conda/README.md`](packaging/conda/README.md).</sub>

### Windows (`x86_64` & `ARM64` — Standalone `.zip`, Zero DLLs)
Download `tipiti-v<ver>-x86_64-pc-windows-msvc.zip` or `tipiti-v<ver>-aarch64-pc-windows-msvc.zip` from [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest), or use the manifests in [`packaging/`](packaging/):
- **Scoop:** `scoop install packaging/scoop/tipiti.json`
- **Winget:** `winget install --manifest packaging/winget/samuraisatoshi.tipiti`
- **Mount note:** `tipiti mount --serve-only` runs loopback TCP NFSv3 (for Windows Client for NFS or WSL2; **SMB is not used**).

### Prebuilt Binaries (GitHub Releases)
Download the archive for your platform (`aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, or `aarch64-pc-windows-msvc`) plus `SHA256SUMS` from [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest).

> **Need source builds, Docker/container notes, or OS troubleshooting?** See the [**Setup Guide & Platform Fixes**](docs/SETUP_GUIDE.md).

---

## 5-Minute Quick Start

Follow these five steps on any folder — no config file needed:

```sh
# 1. Check what hardware Tipiti detected (CPU cores, SIMD, Metal/OpenCL GPU)
tipiti probe

# 2. Compress a folder automatically based on real file headers (not extensions)
tipiti create shoot.tipiti ./offloaded_raw/

# 3. Verify integrity (reserved bytes, CRC32C, XXH64, and full lossless decode)
tipiti verify shoot.tipiti

# 4. Browse, stream, or query WITHOUT unpacking anything to disk
tipiti mount shoot.tipiti /tmp/my-disk

# 5. Restore bit-exact originals whenever needed (atomic rollback on error)
tipiti extract shoot.tipiti -C ./restored/
```

---

## Copy-Paste How-To Recipes (By Use Case)

<details>
<summary><b>1. Photographers & Videomakers (16-bit RAW, Y4M/AVI, zero-extract mount)</b></summary>

Formats with headers (`DNG`, `TIFF`, `PPM`, `PGM`, `EXR`, `DPX`, `Y4M`, `AVI`) auto-detect. For headerless sensor dumps (`.raw`), pass `--raw-geom`:
```sh
tipiti create shoot.tipiti ./card_offload/ --profile archival
tipiti create sensor.tipiti ./dump.raw --raw-geom 4096x2160:rgb16le
tipiti mount  shoot.tipiti /tmp/shoot-mnt   # Open or scrub directly (0 B unpacked!)
```
</details>

<details>
<summary><b>2. AI & ML Engineers (GGUF, Safetensors, extensionless Ollama blobs)</b></summary>

Tipiti inspects tensor headers automatically — even when files have no extension:
```sh
tipiti inspect ./model.gguf                        # Preview detected dtypes & plan
tipiti create model.tipiti ./model.gguf --profile balanced   # Fast default
tipiti create model.tipiti ./model.gguf --profile archival   # Maximum savings
```
</details>

<details>
<summary><b>3. Logs & NDJSON Instant Search (Local & Remote S3 / GCS)</b></summary>

Build a sidecar `.tipiti.idx` index (inverted index + zone maps + Bloom filters) and search **without decompressing the whole archive**:
```sh
tipiti create logs.tipiti ./app_logs/ --profile archival
tipiti index build logs.tipiti
tipiti search logs.tipiti "ERROR" --since 2026-12-01 --stats

# Remote HTTP Range search (fetches only matching blocks — no full download!)
tipiti search s3://my-bucket/logs.tipiti "timeout" --stats
tipiti list   gs://my-bucket/logs.tipiti
```
<sub>See the [Remote HTTP Range Guide](docs/REMOTE_HTTP_RANGE.md) (`v1.9+` validated offline on local mocks; help test live AWS S3 & GCS via [GitHub Issues](https://github.com/samuraisatoshi/tipiti/issues)).</sub>
</details>

<details>
<summary><b>4. Live SQLite, Parquet & ORC Databases Without Unpacking</b></summary>

Use `--profile random-db` (64 KiB independent blocks, lossless `zstd -1`) to keep random page reads fast over `tipiti mount`:
```sh
tipiti create --profile random-db db.tipiti ./analytics.sqlite
tipiti mount db.tipiti /tmp/db-mnt
sqlite3 "file:/tmp/db-mnt/analytics.sqlite?mode=ro&immutable=1" "SELECT count(*) FROM events;"
```
</details>

<details>
<summary><b>5. Post-Quantum Hybrid Encryption (`TPQE v1`: ML-KEM-1024 + X25519)</b></summary>

Encrypt archives per block and keep the central index and `.tipiti.idx` sidecar hidden:
```sh
tipiti keygen -o ~/.tipiti.key                      # Generate private identity (mode 0600)
PUBKEY=$(tipiti keygen --pub-from ~/.tipiti.key)    # Export shareable public key
tipiti create --recipient "$PUBKEY" vault.tipiti ./secrets/
tipiti mount  --identity ~/.tipiti.key vault.tipiti /tmp/vault
```
</details>

<details>
<summary><b>6. LLM Agent Workflows (`tipiti.yaml` deterministic policies)</b></summary>

Give any LLM agent deterministic, hash-pinned rules instead of letting it invent ad-hoc compression scripts:
```sh
tipiti help yaml                                    # Print built-in SHA-256-verified YAML spec
tipiti config init > tipiti.yaml                    # Generate starter policy
tipiti config check tipiti.yaml                     # Rejects invalid keys & non-media lossy flags
tipiti create --config tipiti.yaml --objective cold-archival out.tipiti ./data/
```
</details>

> [!TIP]
> Need help offline? Run `tipiti <command> --help` (e.g., `tipiti create --help`) or `tipiti help` for embedded guides verified by `SHA-256`.

---

## Explore the Wiki (Deep Dives by Topic)

Everything technical lives cleanly in the [**Tipiti GitHub Wiki**](https://github.com/samuraisatoshi/tipiti/wiki):

- **Getting Started:** [Home](https://github.com/samuraisatoshi/tipiti/wiki/Home) · [Installation & Quick Start](https://github.com/samuraisatoshi/tipiti/wiki/Installation-and-Quick-Start) · [Tutorials & Recipes](https://github.com/samuraisatoshi/tipiti/wiki/Tutorials-and-Recipes) · [Videos & Demos](https://github.com/samuraisatoshi/tipiti/wiki/Media-Showcase-and-Demos)
- **How It Works:** [Ontology, Entropy & Mount](https://github.com/samuraisatoshi/tipiti/wiki/How-It-Works-Ontology-and-Entropy) · [Profiles & Trade-Offs](https://github.com/samuraisatoshi/tipiti/wiki/Profiles-and-Trade-Offs) · [Encryption (PQC) & YAML](https://github.com/samuraisatoshi/tipiti/wiki/Encryption-and-YAML-Governance) · [Domain Codecs & SIMD](https://github.com/samuraisatoshi/tipiti/wiki/Domain-Codecs-and-SIMD)
- **Benchmarks & Enterprise:** [Linux x86_64 AVX2 & PQC Benchmark](https://github.com/samuraisatoshi/tipiti/wiki/Benchmark-Linux-x86_64-AVX2-PQC) · [Enterprise Infrastructure Evaluation](https://github.com/samuraisatoshi/tipiti/wiki/Enterprise-Infrastructure-Evaluation)

### Documentation Subject Index (`docs/` & `packaging/`)

| Topic | Document |
| --- | --- |
| **Setup guide & platform fixes** | [docs/SETUP_GUIDE.md](docs/SETUP_GUIDE.md) *(macOS, Linux, RPi, Windows, Conda/Pixi, Cargo source builds)* |
| **LLM agent harness guide & isolation** | [docs/AGENT_HARNESS_GUIDE.md](docs/AGENT_HARNESS_GUIDE.md) *(global vs. project setup, per-harness rules, leak prevention)* |
| **Best practices & natural-language prompts** | [docs/BEST_PRACTICES.md](docs/BEST_PRACTICES.md) *(prompt cookbook using `"tipiti: <request>"`)* |
| Closed cold archival (`--profile ultra`) | [docs/releases/v1.17.0.md](docs/releases/v1.17.0.md) *(maximum closed lossless compression, non-NFS)* |
| Research paper & source bundle | [docs/paper/zenodo/v1.17.0/tipiti-preprint-v1.17.0.pdf](docs/paper/zenodo/v1.17.0/tipiti-preprint-v1.17.0.pdf) · [Zenodo package](docs/paper/zenodo/v1.17.0/) · [Zenodo DOI](https://doi.org/10.5281/zenodo.25822429) |
| Full benchmark tables & reproducible script | [docs/BENCHMARKS.md](docs/BENCHMARKS.md) · [benchmarks/README.md](benchmarks/README.md) |
| Binary container spec (`TPTI v1` / `TPQE v1`) | [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) |
| Remote HTTP Range (`https://`, `s3://`, `gs://`) | [docs/REMOTE_HTTP_RANGE.md](docs/REMOTE_HTTP_RANGE.md) |
| Searchable Archives (`.tipiti.idx`) & `random-db` SQLite | [docs/SEARCH_INDEX.md](docs/SEARCH_INDEX.md) |
| `tipiti.yaml` schema & LLM agent guide | [docs/CONFIG_YAML_SPEC.md](docs/CONFIG_YAML_SPEC.md) |
| Conda recipes & packaging guides | [packaging/conda/README.md](packaging/conda/README.md) · [packaging/](packaging/) |
| Brand guidelines, palette & SVG assets | [docs/BRAND_GUIDELINES.md](docs/BRAND_GUIDELINES.md) |
| Commercial license, support & CLA | [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md) · [CLA.md](CLA.md) · [CONTRIBUTING.md](CONTRIBUTING.md) |

---

## Research Paper & How to Cite

Read the preprint on [**Zenodo (`10.5281/zenodo.25822429`)**](https://doi.org/10.5281/zenodo.25822429) (`v1.17.0`: [`10.5281/zenodo.25906063`](https://doi.org/10.5281/zenodo.25906063)) or locally in [`docs/paper/`](docs/paper/). If you use or reference Tipiti in research:

```bibtex
@misc{chagas2026tipiti_paper,
  author    = {J{\'u}lio F{\'a}bio de Oliveira Chagas},
  title     = {Tipiti: Deterministic Content-Ontology Lossless Compression for Humans and LLM Agents},
  year      = {2026},
  publisher = {Zenodo},
  doi       = {10.5281/zenodo.25822429},
  url       = {https://doi.org/10.5281/zenodo.25822429}
}
```

---

## License

**100% OSI-Approved Open Source (`AGPL-3.0-only`) + Commercial Dual Licensing** — see [LICENSE](LICENSE) and [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md):

- **Open Source (`AGPL-3.0-only`):** free for personal use, independent solo professionals, academic research, non-profits, and open-source projects (network/SaaS modifications must disclose source under AGPLv3).
- **Commercial License (AGPLv3 Exception):** required for closed-source products, proprietary distributions, or SaaS without AGPL disclosure — includes a **30-day non-production evaluation** window.
- **Enterprise Support & Trademarks:** optional Red Hat / Canonical-inspired SLAs, LTS security backports, certified binaries, and `"Tipiti"` trademark protection — contact [contact@juliofabio.com](mailto:contact@juliofabio.com).
- **Contributions:** PRs (including independent AI-assisted contributions) are welcome under [CLA.md](CLA.md) and [CONTRIBUTING.md](CONTRIBUTING.md) — you keep your copyright.

