#!/usr/bin/env bash

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_TRIPLE="${BRANCH_TIME_TRACKER_RELEASE_TARGET:-x86_64-unknown-linux-musl}"
PACKAGE_NAME="branch-time-tracker"

usage() {
  cat <<'EOF'
Usage:
  ./scripts/release.sh

Builds a release archive for the branch-time-tracker CLI.

Environment:
  BRANCH_TIME_TRACKER_RELEASE_TARGET  Rust target triple to build for.
EOF
}

if [[ "${1:-}" == "--help" ]]; then
  usage
  exit 0
fi

cargo build \
  --manifest-path "$ROOT_DIR/Cargo.toml" \
  --release \
  --target "$TARGET_TRIPLE" \
  --package "$PACKAGE_NAME" \
  --locked

version="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$ROOT_DIR/crates/cli/Cargo.toml" | head -n1)"
if [[ -z "$version" ]]; then
  version="$(sed -nE 's/^version[[:space:]]*=[[:space:]]*"([^"]+)".*/\1/p' "$ROOT_DIR/Cargo.toml" | head -n1)"
fi

archive_basename="${PACKAGE_NAME}-v${version}-${TARGET_TRIPLE}"
artifact_dir="$ROOT_DIR/dist/$archive_basename"

rm -rf "$artifact_dir"
mkdir -p "$artifact_dir"
cp "$ROOT_DIR/target/$TARGET_TRIPLE/release/$PACKAGE_NAME" "$artifact_dir/$PACKAGE_NAME"

tar -C "$ROOT_DIR/dist" -czf "$ROOT_DIR/dist/$archive_basename.tar.gz" "$archive_basename"
sha256sum "$ROOT_DIR/dist/$archive_basename.tar.gz" > "$ROOT_DIR/dist/$archive_basename.sha256"

printf 'Created %s\n' "$ROOT_DIR/dist/$archive_basename.tar.gz"
