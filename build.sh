#!/usr/bin/env bash
# Build the GPX converter: WASM module + single-binary static server.
# Requires: rustup (stable), wasm32-unknown-unknown target, wasm-pack.
set -euo pipefail
export PATH="$HOME/.cargo/bin:$PATH"
cd "$(dirname "$0")"

wasm-pack build crates/gpx-wasm --target web --release --out-dir ../../web/pkg

mkdir -p crates/gpx-server/assets/pkg
cp web/index.html crates/gpx-server/assets/index.html
cp web/pkg/gpx_wasm.js web/pkg/gpx_wasm_bg.wasm crates/gpx-server/assets/pkg/

cargo build --release -p gpx-server
echo "Binary: target/release/gpx-server"
echo "Run:    PORT=8080 ./target/release/gpx-server"
