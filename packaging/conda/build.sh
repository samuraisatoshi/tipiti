#!/usr/bin/env bash
set -euxo pipefail

export CARGO_PROFILE_RELEASE_STRIP=symbols
export CARGO_PROFILE_RELEASE_LTO=fat
# Ensure tipiti-core/build.rs links Conda's libzstd before system paths
export RUSTFLAGS="${RUSTFLAGS:-} -L native=${PREFIX}/lib"

cargo-bundle-licenses --format yaml --output THIRDPARTY.yml
cargo install --no-track --locked --root "${PREFIX}" --path crates/tipiti-cli
