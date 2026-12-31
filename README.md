<p align="center">
  <img src="docs/assets/tipiti-banner.svg" alt="Tipiti — Squeeze the excess. Preserve the essence. Access without exploding." width="760" />
</p>

# Tipiti

[English](README.md) · [Português](README.pt-BR.md) · [Wiki](https://github.com/samuraisatoshi/tipiti/wiki) · [Releases](https://github.com/samuraisatoshi/tipiti/releases/latest) · [Video Tour](https://youtu.be/EsXlo8ZpgZs)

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

### Homebrew (Recommended)
Prebuilt binaries for **macOS Apple Silicon**, **Linux `x86_64`**, and **Raspberry Pi ≥ 4 (`ARM64`)** (Intel macOS builds from source):
```sh
brew install samuraisatoshi/tap/tipiti
tipiti --version
```

### Windows (`x86_64` & `ARM64` — Standalone `.zip`, Zero DLLs)
Download `tipiti-v<ver>-x86_64-pc-windows-msvc.zip` or `tipiti-v<ver>-aarch64-pc-windows-msvc.zip` from [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest), or use the manifests in [`packaging/`](packaging/):
- **Scoop:** `scoop install packaging/scoop/tipiti.json`
- **Winget:** `winget install --manifest packaging/winget/samuraisatoshi.tipiti`
- **Mount note:** `tipiti mount --serve-only` runs loopback TCP NFSv3 (for Windows Client for NFS or WSL2; **SMB is not used**).

### Prebuilt Binaries (GitHub Releases)
Download the archive for your platform (`aarch64-apple-darwin`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, or `aarch64-pc-windows-msvc`) plus `SHA256SUMS` from [**Releases → Latest**](https://github.com/samuraisatoshi/tipiti/releases/latest).

### Build from Source (Cargo)
Requires Rust `1.88+` and system `libzstd` (`brew install zstd` on macOS, `sudo apt-get install libzstd-dev` on Debian/Ubuntu):
```sh
cargo build --release
cargo test --workspace
```
*(The compiled binary is written to `./target/release/tipiti`.)*

---

## Quick Start (5 Everyday Commands)

```sh
tipiti probe                                      # Detect CPU cores, SIMD (NEON/AVX2), and Metal GPU
tipiti create shoot.tipiti ./offloaded_raw/       # Compress automatically based on file content
tipiti verify shoot.tipiti                        # Check reserved bytes, CRC32C, XXH64, and full decode
tipiti mount  shoot.tipiti /tmp/my-disk           # Mount read-only via loopback NFSv3 (0 B unpacked!)
tipiti extract shoot.tipiti -C ./restored/        # Restore bit-exact originals (atomic rollback on error)
tipiti list    s3://my-bucket/shoot.tipiti       # Read index remotely via HTTP Range (no full download!)
tipiti mount   gs://my-bucket/shoot.tipiti /mnt  # Stream remote bucket blocks directly on demand
```

> [!TIP]
> - **Headerless `.raw` files:** formats with headers (`DNG`, `TIFF`, `PPM`, `PGM`, `EXR`, `DPX`) auto-detect. For raw sensor dumps without headers (`.raw`), pass `--raw-geom 4096x2160:rgb16le` to unlock dedicated 16-bit RAW compression.
> - **Built-in help:** run `tipiti <command> --help` (e.g., `tipiti create --help`) or `tipiti help` for offline SHA-256-verified guides.
> - **Remote `s3://` / `gs://` guide & disclaimer (`v1.9+`):** see the [Remote HTTP Range Guide](docs/REMOTE_HTTP_RANGE.md) (validated offline on local mocks; help test live AWS S3 & GCS via [GitHub Issues](https://github.com/samuraisatoshi/tipiti/issues)).

---

## Explore the Wiki (Deep Dives by Topic)

Everything technical lives cleanly in the [**Tipiti GitHub Wiki**](https://github.com/samuraisatoshi/tipiti/wiki):

- **Getting Started:** [Home](https://github.com/samuraisatoshi/tipiti/wiki/Home) · [Installation & Quick Start](https://github.com/samuraisatoshi/tipiti/wiki/Installation-and-Quick-Start) · [Tutorials & Recipes](https://github.com/samuraisatoshi/tipiti/wiki/Tutorials-and-Recipes) · [Videos & Demos](https://github.com/samuraisatoshi/tipiti/wiki/Media-Showcase-and-Demos)
- **How It Works:** [Ontology, Entropy & Mount](https://github.com/samuraisatoshi/tipiti/wiki/How-It-Works-Ontology-and-Entropy) · [Profiles & Trade-Offs](https://github.com/samuraisatoshi/tipiti/wiki/Profiles-and-Trade-Offs) · [Encryption (PQC) & YAML](https://github.com/samuraisatoshi/tipiti/wiki/Encryption-and-YAML-Governance) · [Domain Codecs & SIMD](https://github.com/samuraisatoshi/tipiti/wiki/Domain-Codecs-and-SIMD)
- **Benchmarks & Enterprise:** [Linux x86_64 AVX2 & PQC Benchmark](https://github.com/samuraisatoshi/tipiti/wiki/Benchmark-Linux-x86_64-AVX2-PQC) · [Enterprise Infrastructure Evaluation](https://github.com/samuraisatoshi/tipiti/wiki/Enterprise-Infrastructure-Evaluation)

### Documentation Subject Index (`docs/`)

| Topic | Document |
| --- | --- |
| Full benchmark tables & reproducible script | [docs/BENCHMARKS.md](docs/BENCHMARKS.md) · [benchmarks/README.md](benchmarks/README.md) |
| Binary container spec (`TPTI v1` / `TPQE v1`) | [docs/FORMAT_SPEC.md](docs/FORMAT_SPEC.md) |
| Remote HTTP Range (`https://`, `s3://`, `gs://`) | [docs/REMOTE_HTTP_RANGE.md](docs/REMOTE_HTTP_RANGE.md) |
| Searchable Archives (`.tipiti.idx`) & `random-db` SQLite | [docs/SEARCH_INDEX.md](docs/SEARCH_INDEX.md) |
| `tipiti.yaml` schema & LLM agent guide | [docs/CONFIG_YAML_SPEC.md](docs/CONFIG_YAML_SPEC.md) |
| Brand guidelines, palette & SVG assets | [docs/BRAND_GUIDELINES.md](docs/BRAND_GUIDELINES.md) |
| Commercial license, support & CLA | [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md) · [CLA.md](CLA.md) · [CONTRIBUTING.md](CONTRIBUTING.md) |

---

## License

**100% OSI-Approved Open Source (`AGPL-3.0-only`) + Commercial Dual Licensing** — see [LICENSE](LICENSE) and [COMMERCIAL-LICENSE.md](COMMERCIAL-LICENSE.md):

- **Open Source (`AGPL-3.0-only`):** free for personal use, independent solo professionals, academic research, non-profits, and open-source projects (network/SaaS modifications must disclose source under AGPLv3).
- **Commercial License (AGPLv3 Exception):** required for closed-source products, proprietary distributions, or SaaS without AGPL disclosure — includes a **30-day non-production evaluation** window.
- **Enterprise Support & Trademarks:** optional Red Hat / Canonical-inspired SLAs, LTS security backports, certified binaries, and `"Tipiti"` trademark protection — contact [samuraisatoshi@cryptoworld.8shield.net](mailto:samuraisatoshi@cryptoworld.8shield.net).
- **Contributions:** PRs (including independent AI-assisted contributions) are welcome under [CLA.md](CLA.md) and [CONTRIBUTING.md](CONTRIBUTING.md) — you keep your copyright.

