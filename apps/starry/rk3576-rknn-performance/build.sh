#!/bin/sh
# Cross-compiles the benchmark for the board's glibc userland.
set -eu
cd "$(dirname "$0")/bench"
export CARGO_TARGET_DIR="$(cd ../../../.. && pwd)/target"
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc
cargo build --release --target aarch64-unknown-linux-gnu
echo "$CARGO_TARGET_DIR/aarch64-unknown-linux-gnu/release/rknn-bench"
cp "$CARGO_TARGET_DIR/aarch64-unknown-linux-gnu/release/rknn-bench" ../rk3576-bench-pack
