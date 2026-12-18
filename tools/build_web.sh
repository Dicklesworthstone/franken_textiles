#!/bin/sh
# Builds web/pkg, the page's WebAssembly module and its wasm-bindgen glue, from crates/ftx-wasm.
# Needs the wasm32-unknown-unknown target (rust-toolchain.toml) and the wasm-bindgen CLI at the version
# Cargo.toml pins (cargo install wasm-bindgen-cli --version 0.2.128).
set -eu
cd "$(dirname "$0")/.."
artifact="${FTX_WASM_ARTIFACT:-${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm-release/ftx_wasm.wasm}"
if [ -z "${FTX_WASM_ARTIFACT:-}" ]; then
  if cargo --list 2>/dev/null | grep -qw lbuild; then
    cargo lbuild --locked --profile wasm-release --target wasm32-unknown-unknown -p ftx-wasm
  else
    cargo build --locked --profile wasm-release --target wasm32-unknown-unknown -p ftx-wasm
  fi
fi
wasm-bindgen --target web --remove-name-section --remove-producers-section --out-name ftx_wasm --out-dir web/pkg "$artifact"
size=$(wc -c < web/pkg/ftx_wasm_bg.wasm)
if [ "$size" -gt 26214400 ]; then
  echo "ERROR: web/pkg/ftx_wasm_bg.wasm is $size bytes, exceeding Cloudflare's 25 MiB (26214400 B) asset limit" >&2
  exit 1
fi
gzip -6n -c web/pkg/ftx_wasm_bg.wasm > web/pkg/ftx_wasm_bg.wasm.gz
gz=$(wc -c < web/pkg/ftx_wasm_bg.wasm.gz)
node tools/write_wasm_manifest.mjs web/pkg serial
echo "built web/pkg ($size bytes raw, $gz bytes gzip); serve the page with: python3 -m http.server -d web 8000  (then open http://localhost:8000/)"
