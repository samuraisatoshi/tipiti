# Tipiti Setup Guide & Platform Fixes

Install Tipiti on macOS, Linux, Raspberry Pi, or Windows, verify your environment, and fix common platform-specific issues.

---

## 1. Post-Install Verification

Run these three commands right after installing on any platform:

```sh
tipiti --version   # Confirm binary version on PATH
tipiti probe       # Check detected CPU cores, SIMD, and GPU support
tipiti help        # List built-in SHA-256-verified guides
```

---

## 2. macOS (Apple Silicon & Intel)

### Install
- **Homebrew (recommended):**
  ```sh
  brew install samuraisatoshi/tap/tipiti
  ```
  *Apple Silicon gets a prebuilt binary; Intel macOS builds from source automatically.*
- **Conda / Pixi:**
  ```sh
  conda install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  # or
  pixi global install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  ```

### Common Fixes
- **Gatekeeper blocks a downloaded GitHub Releases binary:**
  ```sh
  xattr -d com.apple.quarantine /path/to/tipiti
  chmod +x /path/to/tipiti
  ```
- **`tipiti mount` fails with "directory not empty" or stale mount:**
  Always mount onto a fresh empty directory, and clear stale mounts cleanly:
  ```sh
  umount -f /tmp/tipiti-mnt 2>/dev/null || diskutil unmount force /tmp/tipiti-mnt
  mkdir -p /tmp/tipiti-mnt
  tipiti mount archive.tipiti /tmp/tipiti-mnt
  ```
- **`tipiti mount` hangs or gets blocked by firewall:**
  Tipiti uses loopback TCP NFSv3 (`127.0.0.1`) with `soft,intr,deadtimeout=5`. Ensure your firewall allows localhost (`lo0`) loopback traffic. Use `tipiti mount --serve-only` if you prefer mounting manually.
- **Intel macOS source builds miss `libzstd`:**
  ```sh
  brew install zstd
  ```

---

## 3. Linux (`x86_64`, `ARM64` & Raspberry Pi ≥ 4)

### Install
- **Homebrew (Linux):**
  ```sh
  brew install samuraisatoshi/tap/tipiti
  ```
- **Conda / Pixi (bundles its own `zstd`):**
  ```sh
  conda install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  ```
- **Prebuilt `.tar.gz` (GitHub Releases):**
  Download the matching archive (`x86_64-unknown-linux-gnu` or `aarch64-unknown-linux-gnu`) plus `SHA256SUMS`, verify checksum, extract, and move `tipiti` into `~/.local/bin` or `/usr/local/bin`.

### Common Fixes
- **`error while loading shared libraries: libzstd.so.1`:**
  ```sh
  # Debian / Ubuntu / Raspberry Pi OS
  sudo apt-get update && sudo apt-get install -y libzstd1
  # Fedora / RHEL
  sudo dnf install -y zstd
  ```
  *Alternatively, install via Conda/Pixi, which bundles `zstd` with no system library needed.*
- **`tipiti mount` fails with missing `mount.nfs`:**
  ```sh
  # Debian / Ubuntu / Raspberry Pi OS
  sudo apt-get install -y nfs-common
  # Fedora / RHEL
  sudo dnf install -y nfs-utils
  ```
- **Inside Docker, Kubernetes, or unprivileged containers (no `CAP_SYS_ADMIN`):**
  Kernel NFS mounting is blocked inside standard containers. Run `--serve-only` instead, or use `tipiti list`, `tipiti search`, and `tipiti extract`:
  ```sh
  tipiti mount --serve-only archive.tipiti
  ```
- **Low-RAM servers, Raspberry Pi, or tight cgroups:**
  Bound memory, page size, and workers explicitly; spill large dedup indexes to disk when needed:
  ```sh
  tipiti create out.tipiti ./data/ --page-size 16M --memory-limit 64M --threads 2 --disk-swap
  ```

---

## 4. Windows (`x86_64` & `ARM64`)

### Install
- **Standalone `.zip` (zero external DLLs):**
  Download `tipiti-v<ver>-x86_64-pc-windows-msvc.zip` or `tipiti-v<ver>-aarch64-pc-windows-msvc.zip` from [GitHub Releases](https://github.com/samuraisatoshi/tipiti/releases/latest), unzip, and add the folder to your user `PATH`.
- **Scoop / Winget:**
  ```powershell
  scoop install packaging/scoop/tipiti.json
  winget install --manifest packaging/winget/samuraisatoshi.tipiti
  ```
- **Conda / Pixi (`win-64`):**
  ```powershell
  conda install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  ```

### Common Fixes
- **SmartScreen warns about an unsigned binary:**
  ```powershell
  Unblock-File -Path C:\path\to\tipiti.exe
  ```
- **`tipiti` is not recognized in PowerShell / CMD:**
  Restart the terminal after adding the binary directory to `PATH`, or verify with `where.exe tipiti`.
- **Virtual mounting on Windows:**
  Tipiti exposes **loopback TCP NFSv3** (it does **not** use SMB). Run:
  ```powershell
  tipiti mount --serve-only archive.tipiti
  ```
  Then attach from **Windows Client for NFS** or from inside **WSL2**.

---

## 5. Conda / Mamba / Pixi Troubleshooting

- **Always place `prefix.dev` before `conda-forge`:**
  ```sh
  conda install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  ```
- **Older Conda solver reports strict priority conflicts:**
  ```sh
  conda install --channel-priority flexible -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  ```
- **Avoid polluting your base Python environment:**
  Prefer `pixi global install` or a dedicated Conda environment:
  ```sh
  conda create -n tipiti-env -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  ```
- **Upstream `conda-forge` PR:** tracked in [`conda-forge/staged-recipes#36470`](https://github.com/conda-forge/staged-recipes/pull/36470). Local recipes live in [`packaging/conda/README.md`](../packaging/conda/README.md).

---

## 6. Building from Source (Cargo)

Requires **Rust `1.88+`** and system `libzstd` development headers (`brew install zstd` on macOS, `sudo apt-get install libzstd-dev` on Debian/Ubuntu):

```sh
cargo build --release
cargo test --workspace
```

The compiled binary is written to `./target/release/tipiti`. For custom or static `libzstd` locations (e.g., Windows MSVC or custom prefixes), set:
- `ZSTD_LIB_DIR=<dir>`
- `ZSTD_LIB_NAME=zstd_static` *(optional)*
- `ZSTD_STATIC=1` *(optional)*

---

## Related Guides

- [Agent Harness Guide](AGENT_HARNESS_GUIDE.md) — configuring Tipiti cleanly in LLM coding harnesses without cross-workspace leaks.
- [Best Practices & Prompts](BEST_PRACTICES.md) — profile choices and natural-language prompt examples.

