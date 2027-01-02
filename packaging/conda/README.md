# Tipiti Conda Recipes (`packaging/conda/`)

Modern CEP 13 v1 recipes for **Tipiti** (`linux-64`, `linux-aarch64`, `osx-arm64`, and `win-64`), built and tested with `rattler-build`.

- **Immediate install via `prefix.dev` (`samuraisatoshi/tap`):**
  ```sh
  conda install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  # or
  pixi global install -c https://prefix.dev/samuraisatoshi/tap -c conda-forge tipiti
  ```
- **Upstream PR (`conda-forge/staged-recipes`):** [#36470](https://github.com/conda-forge/staged-recipes/pull/36470) *(under review — once merged, `conda install -c conda-forge tipiti` works globally)*

## Contents

- `prefix-recipe.yaml` — CI-native CEP 13 v1 recipe building straight from the checked-out Git tag (uses `TIPITI_VERSION`; no manual `sha256` bumps).
- `variants.yaml` — Cross-platform compiler/stdlib matrix for `linux-64`, `linux-aarch64`, `osx-arm64`, and `win-64`.
- `recipe.yaml` — `conda-forge` v1 recipe pinned to `v1.11.0.tar.gz` (kept untouched for PR `#36470`).
- `build.sh` — macOS & Linux build script (links Conda's `libzstd` and bundles `THIRDPARTY.yml` licenses).
- `build.bat` — Windows MSVC build script (points `ZSTD_LIB_DIR` to `%LIBRARY_LIB%`).

## Automated Publishing (`release.yml`)

Every pushed `v*` tag (or manual `workflow_dispatch`) triggers the `conda-prefix` job in `.github/workflows/release.yml`, which builds `prefix-recipe.yaml` with `variants.yaml` and uploads `*.conda` packages to `https://prefix.dev/samuraisatoshi/tap` using the `PREFIX_API_KEY` repository secret (`--skip-existing`).

## Local Build & Test (`rattler-build`)

```sh
TIPITI_VERSION=1.17.0 rattler-build build \
  -r packaging/conda/prefix-recipe.yaml \
  -m packaging/conda/variants.yaml \
  -c conda-forge \
  --output-dir /tmp/tipiti-conda-test
```

> **For `conda-forge` (`recipe.yaml`):** bump `context.version` and update `source.sha256` (`curl -sL https://github.com/samuraisatoshi/tipiti/archive/refs/tags/v<ver>.tar.gz | shasum -a 256`).
