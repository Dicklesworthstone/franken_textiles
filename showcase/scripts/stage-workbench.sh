#!/bin/sh
# Package the existing local workbenches with the native project's pinned WASM bindings.
set -eu
cd "$(dirname "$0")/../.."
artifact="${FTX_WASM_ARTIFACT:-${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm-release/ftx_wasm.wasm}"
if [ -z "${FTX_WASM_ARTIFACT:-}" ]; then
  cargo build --profile wasm-release --locked --target wasm32-unknown-unknown -p ftx-wasm
fi
dest=showcase/public/workbench
mkdir -p "$dest/pkg" "$dest/calibration" "$dest/atelier-assets"
cp web/*.js web/*.html web/*.css "$dest/"
cp web/atelier-assets/* "$dest/atelier-assets/"
cp web/calibration/* "$dest/calibration/"
# --out-name fixes the file names whatever the artifact is called: wasm-bindgen otherwise names them after
# it (serial.wasm -> serial_bg.wasm) and the gzip below would compress a stale ftx_wasm_bg.wasm.
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
  --out-name ftx_wasm --out-dir "$dest/pkg" "$artifact"
gzip -6n -c "$dest/pkg/ftx_wasm_bg.wasm" > "$dest/pkg/ftx_wasm_bg.wasm.gz"
serial_size=$(wc -c < "$dest/pkg/ftx_wasm_bg.wasm")
if [ "$serial_size" -gt 26214400 ]; then
  echo "ERROR: $dest/pkg/ftx_wasm_bg.wasm is $serial_size bytes, over Cloudflare's 25 MiB asset limit" >&2
  exit 1
fi
node tools/write_wasm_manifest.mjs "$dest/pkg" serial
if [ -f web/pkg/ftx_wasm_bg.wasm ] && ! cmp -s web/pkg/ftx_wasm_bg.wasm "$dest/pkg/ftx_wasm_bg.wasm"; then
  echo "ERROR: $dest/pkg/ftx_wasm_bg.wasm differs from web/pkg/ftx_wasm_bg.wasm (rebuild both from the same artifact)" >&2
  exit 1
fi
echo "staged $dest/pkg ($serial_size bytes, gzip $(wc -c < "$dest/pkg/ftx_wasm_bg.wasm.gz"))"
# The threaded engine of the posing room and the Pattern Workbench (ftx-wasm `threads`,
# public/labs/studio-engine-threads.mjs, web/worker.js): std rebuilt with atomics into shared memory, in its
# own target directory. The memory may grow to 4 GiB, as pkg/ may: an adult's trousers came within 161 MiB of
# the 1 GiB it had before. SIMD changes no result and factors an adult's matrices in about two thirds of the
# time. It only runs where the page is cross-origin isolated (_headers) and the browser has WebAssembly SIMD
# (Safari from 16.4); everywhere else the page uses pkg/, which has neither.
threads="${FTX_WASM_THREADS_ARTIFACT:-${CARGO_TARGET_DIR:-target}/threads/wasm32-unknown-unknown/wasm-release/ftx_wasm.wasm}"
if [ -z "${FTX_WASM_THREADS_ARTIFACT:-}" ]; then
  # Pass rustflags via Cargo --config rather than RUSTFLAGS env so remote build wrappers (e.g. RCH)
  # forward atomics/shared-memory flags identically to local builds.
  cargo build -Z build-std=panic_abort,std --profile wasm-release --locked --target wasm32-unknown-unknown \
    -p ftx-wasm --features threads --target-dir "${CARGO_TARGET_DIR:-target}/threads" \
    --config 'target.wasm32-unknown-unknown.rustflags=["-C","target-feature=+atomics,+bulk-memory,+simd128","-C","link-arg=--shared-memory","-C","link-arg=--import-memory","-C","link-arg=--max-memory=4294967296","-C","link-arg=--export=__wasm_init_tls","-C","link-arg=--export=__tls_size","-C","link-arg=--export=__tls_align","-C","link-arg=--export=__tls_base"]'
fi
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
  --out-name ftx_wasm --out-dir "$dest/pkg-threads" "$threads"
gzip -6n -c "$dest/pkg-threads/ftx_wasm_bg.wasm" > "$dest/pkg-threads/ftx_wasm_bg.wasm.gz"
threads_size=$(wc -c < "$dest/pkg-threads/ftx_wasm_bg.wasm")
if [ "$threads_size" -gt 26214400 ]; then
  echo "ERROR: $dest/pkg-threads/ftx_wasm_bg.wasm is $threads_size bytes, over Cloudflare's 25 MiB asset limit" >&2
  exit 1
fi
node tools/write_wasm_manifest.mjs "$dest/pkg-threads" threads
echo "staged $dest/pkg-threads ($threads_size bytes, gzip $(wc -c < "$dest/pkg-threads/ftx_wasm_bg.wasm.gz"))"
# Pose checkpoints depend on both solver binaries. Keep the historical /live/ inputs separate.
(cd showcase && bun scripts/bake-pose-opening.mjs --workbench && bun scripts/workbench-share.tsx)
