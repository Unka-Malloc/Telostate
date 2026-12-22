#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --bin telostate
binary="${CARGO_TARGET_DIR:-target}/release/telostate"
case "$binary" in
  /*) ;;
  *) binary="$PWD/$binary" ;;
esac
TELOSTATE_TEST_BIN="$binary" go -C sdk/go test -count=1 -v ./...
