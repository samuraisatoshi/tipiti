# Tipiti Conda-Forge Recipe (`packaging/conda/`)

Modern CEP 13 v1 recipe (`recipe.yaml`) for **Tipiti `v1.11.0`** (`linux-64`, `linux-aarch64`, `osx-arm64`, `osx-64`, and `win-64`), validated locally with `rattler-build 0.82.0` (`tipiti-1.11.0-h8e3b20f_0.conda`, `1.93 MB`).

- **Upstream PR (`conda-forge/staged-recipes`):** [#36470](https://github.com/conda-forge/staged-recipes/pull/36470) *(under review — once merged, `conda install -c conda-forge tipiti` works globally)*

## Contents

- `recipe.yaml` — Conda-Forge v1 recipe pinned to `v1.11.0.tar.gz` (`sha256: d027dcde264f7df3125613c73db18fc6ae7fe261496ae17bbb0f463576259638`).
- `build.sh` — macOS & Linux build script (links Conda's `libzstd` and bundles `THIRDPARTY.yml` licenses).
- `build.bat` — Windows MSVC build script (points `ZSTD_LIB_DIR` to `%LIBRARY_LIB%`).

## Local Build & Test (`rattler-build`)

```sh
# Example variant file on Apple Silicon macOS:
cat > /tmp/tipiti-variants.yaml <<'EOF'
c_compiler: [clang]
c_compiler_version: ["18"]
c_stdlib: [macosx_deployment_target]
c_stdlib_version: ["11.0"]
rust_compiler: [rust]
EOF

rattler-build build -r packaging/conda/recipe.yaml -m /tmp/tipiti-variants.yaml -c conda-forge
```

> **On each new Tipiti release tag:** bump `context.version` and update `source.sha256` in `recipe.yaml` (`curl -sL https://github.com/samuraisatoshi/tipiti/archive/refs/tags/v<ver>.tar.gz | shasum -a 256`).
