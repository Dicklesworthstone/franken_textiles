#!/bin/sh
# Stage the production engine the live figure's "Check this pose" worker runs (public/live/engine/check-worker.mjs):
# ftx-wasm built with simd128 (every browser that runs the WebGPU figure has wasm SIMD; results are bit-identical to
# the scalar build, docs/live-cloth-plan.md "Measurements"). Git-ignored, like public/workbench/.
#
#   FTX_WASM_SIMD_ARTIFACT=path/to/ftx_wasm.wasm sh scripts/stage-live-engine.sh
# Without the variable it builds with cargo (RUSTFLAGS=-C target-feature=+simd128, wasm-release).
set -eu
cd "$(dirname "$0")/../.."
artifact="${FTX_WASM_SIMD_ARTIFACT:-${CARGO_TARGET_DIR:-target}/simd/wasm32-unknown-unknown/wasm-release/ftx_wasm.wasm}"
if [ -z "${FTX_WASM_SIMD_ARTIFACT:-}" ]; then
  cargo build --profile wasm-release --locked --target wasm32-unknown-unknown \
    -p ftx-wasm --target-dir "${CARGO_TARGET_DIR:-target}/simd" \
    --config 'target.wasm32-unknown-unknown.rustflags=["-C","target-feature=+simd128"]'
fi
dest=showcase/public/live/engine/wasm
mkdir -p "$dest"
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
  --out-name ftx_wasm --out-dir "$dest" "$artifact"
gzip -6n -c "$dest/ftx_wasm_bg.wasm" > "$dest/ftx_wasm_bg.wasm.gz"
size=$(wc -c < "$dest/ftx_wasm_bg.wasm")
# Cloudflare refuses any single asset over 25 MiB.
if [ "$size" -gt 26214400 ]; then echo "ftx_wasm_bg.wasm is $size bytes, over Cloudflare's 25 MiB asset limit" >&2; exit 1; fi
node tools/write_wasm_manifest.mjs "$dest" simd128
echo "staged $dest ($size bytes, gzip $(wc -c < "$dest/ftx_wasm_bg.wasm.gz"))"
