#!/usr/bin/env bash
# Builds aarch64-apple-darwin locally for a release tag and uploads it with updated SHA256SUMS.
set -euo pipefail

TAG="${1:-}"
if [ -z "$TAG" ]; then
  echo "usage: $0 <release-tag> (e.g. v1.8.2)" >&2
  exit 1
fi

HEAD_SHA="$(git rev-parse HEAD)"
TAG_SHA="$(git rev-parse "${TAG}^{commit}")"
if [ "$HEAD_SHA" != "$TAG_SHA" ]; then
  echo "error: HEAD ($HEAD_SHA) does not match $TAG ($TAG_SHA)" >&2
  exit 1
fi

if [ -n "$(git status --porcelain)" ]; then
  echo "warning: working tree is dirty; continuing only if intentional" >&2
fi

TARGET="aarch64-apple-darwin"
NAME="tipiti-${TAG}-${TARGET}"
BIN="target/${TARGET}/release/tipiti"

MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --locked --release -p tipiti-cli --target "$TARGET"

otool -L "$BIN" | grep -q "/opt/homebrew/opt/zstd/lib/libzstd.1.dylib" \
  || { echo "error: $BIN does not link /opt/homebrew/opt/zstd/lib/libzstd.1.dylib" >&2; exit 1; }
otool -l "$BIN" | grep -A3 LC_BUILD_VERSION | grep -q "minos 11.0" \
  || { echo "error: $BIN minos is not 11.0" >&2; exit 1; }

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT
mkdir -p "${STAGE}/${NAME}"
cp "$BIN" "${STAGE}/${NAME}/tipiti"
cp LICENSE "${STAGE}/${NAME}/LICENSE"
chmod 755 "${STAGE}/${NAME}/tipiti"
tar -C "$STAGE" -czf "${STAGE}/${NAME}.tar.gz" "$NAME"

NEW_SUM="$(cd "$STAGE" && shasum -a 256 "${NAME}.tar.gz")"
if gh release download "$TAG" -p SHA256SUMS -O "${STAGE}/SHA256SUMS.old" 2>/dev/null; then
  grep -v "${NAME}.tar.gz" "${STAGE}/SHA256SUMS.old" > "${STAGE}/SHA256SUMS.tmp" || true
  mv "${STAGE}/SHA256SUMS.tmp" "${STAGE}/SHA256SUMS"
else
  : > "${STAGE}/SHA256SUMS"
fi
echo "$NEW_SUM" >> "${STAGE}/SHA256SUMS"
LC_ALL=C sort -k2 "${STAGE}/SHA256SUMS" -o "${STAGE}/SHA256SUMS"

gh release upload "$TAG" "${STAGE}/${NAME}.tar.gz" "${STAGE}/SHA256SUMS" --clobber
echo "uploaded ${NAME}.tar.gz and updated SHA256SUMS on release ${TAG}"
