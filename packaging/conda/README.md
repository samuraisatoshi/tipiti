# Tipiti Conda Recipe (`packaging/conda/`)

Ready-to-build `conda-forge`-style recipe for **Tipiti `v1.11.0`** (`linux-64`, `linux-aarch64`, `osx-arm64`, `osx-64`, and `win-64`).

## Contents

- `meta.yaml` — Package metadata pinned to `v1.11.0.tar.gz` (`sha256: d027dcde264f7df3125613c73db18fc6ae7fe261496ae17bbb0f463576259638`).
- `build.sh` — macOS & Linux build script (links Conda's `libzstd` and bundles `THIRDPARTY.yml` licenses).
- `bld.bat` — Windows MSVC build script (points `ZSTD_LIB_DIR` to `%LIBRARY_LIB%`).

## 1. Build & Test Locally

```sh
conda install -c conda-forge conda-build
conda-build packaging/conda -c conda-forge
conda install --use-local tipiti
tipiti --version
```

## 2. Publish to a Personal Anaconda Channel (Immediate)

```sh
conda install -c conda-forge anaconda-client
anaconda login
anaconda upload --user samuraisatoshi <path-to-built-tipiti.conda-or-tar.bz2>
```

Users can then install immediately via:

```sh
conda install -c samuraisatoshi -c conda-forge tipiti
```

## 3. Submit to `conda-forge` (Global Channel)

1. Fork [`conda-forge/staged-recipes`](https://github.com/conda-forge/staged-recipes).
2. Copy `meta.yaml`, `build.sh`, and `bld.bat` into `recipes/tipiti/`.
3. Open a pull request. After CI builds all platforms and reviewers approve, Conda-Forge creates `tipiti-feedstock` automatically and users can run:

```sh
conda install -c conda-forge tipiti
```

> **Note:** On each new Tipiti release tag, bump `version` and update `sha256` in `meta.yaml` (using `curl -sL https://github.com/samuraisatoshi/tipiti/archive/refs/tags/v<ver>.tar.gz | shasum -a 256`).
