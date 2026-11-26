#!/usr/bin/env bash
# Build the wasm bundle into ./web. Serve that folder with any static server:
#   ./build_web.sh && python3 -m http.server -d web 8080
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/driftlight.wasm web/
echo "web/ is ready ($(du -h web/driftlight.wasm | cut -f1) wasm)"
