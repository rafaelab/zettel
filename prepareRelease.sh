#!/usr/bin/env bash


# Local checks before a release, and a macOS copy of the C library in $BUILD_DIR

set -euo pipefail
cd "$(dirname "$0")"

BUILD_DIR=build/
mkdir -p "$BUILD_DIR"
mkdir -p $BUILD_DIR/lib 
mkdir -p $BUILD_DIR/include



cargo update --workspace
cargo metadata --locked --format-version 1 > /dev/null

mdbook build docs/book
cargo doc --workspace --no-deps --locked

cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings

cargo build --release --workspace --locked
cargo install --locked --path crates/zettel-cli

cp target/release/libzettel.dylib $BUILD_DIR/lib/
cp crates/zettel-ffi/include/zettel.h $BUILD_DIR/include/