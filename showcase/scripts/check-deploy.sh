#!/bin/sh
# After `bun run deploy`: confirm the published site answers the way the configuration intends,
# including all App Router routes, WASM provenance manifests (ftx-wasm-manifest/1), worker
# WASM_INTERFACE_STAMP parity against crates/ftx-wasm/src/lib.rs, and required WASM exports.
# Usage: sh scripts/check-deploy.sh [https://franken-textiles.com]
set -u
site="${1:-https://franken-textiles.com}"
site="${site%/}"
host="${site#https://}"
host="${host#http://}"
agent="OpenAI File Downloader, XaiImageApiFetch/1.0"
repo_root="$(cd "$(dirname "$0")/../.." && pwd)"
failed=0
check() { # description, expected, actual
  if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: expected '$2', got '$3'"; failed=1; fi
}
code() { curl -s -o /dev/null -A "$agent" -m 30 -w '%{http_code}' "$@"; }
header() { curl -s -D - -o /dev/null -A "$agent" -m 30 "$2" | tr -d '\r' | awk -F': ' -v h="$1" 'tolower($1)==h{print $2; exit}'; }

expected_stamp="$(sed -n 's/^pub const WASM_INTERFACE_STAMP: &str = "\([^"]*\)";$/\1/p' "$repo_root/crates/ftx-wasm/src/lib.rs" | head -1)"
if [ -z "$expected_stamp" ]; then
  echo "FAIL  unable to extract WASM_INTERFACE_STAMP from crates/ftx-wasm/src/lib.rs"
  exit 1
fi
expected_rev="${expected_stamp#*/}"

# A matching WASM stamp cannot detect an old collision shader or a missing
# precision stream. Compare the actual published bytes to this checkout.
node --input-type=module - "$site" "$repo_root/showcase/public" "$agent" <<'JS' || failed=1
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
const [site, root, agent] = process.argv.slice(2);
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const paths = readdirSync(root + "/live/engine").filter(f => f.endsWith(".mjs")).sort().map(f => "/live/engine/" + f);
paths.push("/exhibits/geometry-video-manifest.json", "/exhibits/poses/ensemble-body.bin.gz");
for (const name of ["bolero", "trousers", "poses/ensemble"]) {
  paths.push(`/exhibits/${name}.fp32z`, `/exhibits/${name}.assembly.fp32z`);
}
for (const path of paths) {
  try {
    const expected = hash(readFileSync(root + path));
    const res = await fetch(site + path, { headers: { "user-agent": agent }, redirect: "error", signal: AbortSignal.timeout(30000) });
    if (res.status !== 200) throw Error("HTTP " + res.status);
    const actual = hash(new Uint8Array(await res.arrayBuffer()));
    if (actual !== expected) throw Error(`expected ${expected}, got ${actual}`);
    console.log("ok    SHA-256", path);
  } catch (error) {
    console.error("FAIL  SHA-256", path, error.message);
    process.exitCode = 1;
  }
}
JS

for path in / /live/ /live/bench/ /live/nedo-2026-12-05.ftxnedo /live/bolero/manifest.json /live/dolman/manifest.json /live/sundress/manifest.json /live/trousers/manifest.json \
  /how-it-works/ /get-started/ /altering/ /fitting/ /measuring/ \
  /wardrobe/sundress/ /wardrobe/sundress/redraft/ /wardrobe/sundress/compare/ /wardrobe/hussar/ /wardrobe/hussar/embroidery/ /wardrobe/waistcoat/ /wardrobe/waistcoat/inside-out/ \
  /wardrobe/outfits/dress-tunic/ /wardrobe/outfits/generals-tunic/ /wardrobe/outfits/hussar-dolman/ /wardrobe/outfits/hussar-pelisse/ /wardrobe/outfits/landsknecht/ \
  /wardrobe/outfits/prussian-tunic/ /wardrobe/outfits/renaissance-dress/ /wardrobe/outfits/viking/ /wardrobe/outfits/zouave/ /wardrobe/outfits/zouave-turban/ \
  /studies/trousers/ /studies/pose/ /studies/skirt/ /studies/tiling/ /studies/sewing/ /studies/wrap-skirt/ \
  /experiments/strip/ /experiments/geometry-video/ /experiments/wash/ /experiments/thermal/ /experiments/friction/ /experiments/dye-regimes/ /experiments/multiscale-knit/ \
  /knitting/ /exhibits/knit/panel.json /sections/repair/ \
  /workbench/ /workbench/materials /workbench/photo /workbench/trace /workbench/knit \
  /robots.txt /sitemap.xml /manifest.webmanifest /favicon.ico; do
  check "200 $path" 200 "$(code "$site$path")"
done

check "404 for a missing page" 404 "$(code "$site/no-such-page/")"
case "$site" in
  https://*)
    check "http redirects to https" 301 "$(code "http://$host/")"
    check "www redirects to the bare domain" "$site/get-started/" "$(curl -s -o /dev/null -A "$agent" -m 30 -w '%{redirect_url}' "https://www.$host/get-started/")"
    ;;
esac
check "films answer byte-range requests (needed by Safari)" 206 "$(code -H 'Range: bytes=0-99' "$site/media/bolero.mp4")"
check "wasm content type" "application/wasm" "$(header content-type "$site/workbench/pkg/ftx_wasm_bg.wasm")"
check "live simd wasm content type" "application/wasm" "$(header content-type "$site/live/engine/wasm/ftx_wasm_bg.wasm")"
# The posing room's threaded engine needs a cross-origin isolated page and the same embedder policy on
# every worker script it starts (public/_headers); without them it quietly runs on one thread.
check "posing room opener policy" "same-origin" "$(header cross-origin-opener-policy "$site/studies/pose/")"
check "posing room embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site/studies/pose/")"
check "posing worker embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site/labs/pose-worker.mjs")"
check "threaded engine embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site/workbench/pkg-threads/ftx_wasm.js")"
check "threaded wasm content type" "application/wasm" "$(header content-type "$site/workbench/pkg-threads/ftx_wasm_bg.wasm")"

# Verify content-addressed ftx-wasm-manifest/1 on all 3 flavors + no-cache + stamp parity + 25 MiB cap.
for spec in "serial:/workbench/pkg/manifest.json" "threads:/workbench/pkg-threads/manifest.json" "simd128:/live/engine/wasm/manifest.json"; do
  flavor="${spec%%:*}"
  mpath="${spec#*:}"
  check "200 $mpath" 200 "$(code "$site$mpath")"
  case "$(header cache-control "$site$mpath")" in
    *no-cache*) echo "ok    no-cache on $mpath";;
    *) echo "FAIL  no-cache missing on $mpath"; failed=1;;
  esac
  mbody="$(curl -s -A "$agent" -m 30 "$site$mpath")"
  if node -e '
    const [body, flavor, stamp] = process.argv.slice(1);
    const m = JSON.parse(body);
    if (m.schema !== "ftx-wasm-manifest/1") process.exit(1);
    if (m.flavor !== flavor) process.exit(2);
    if (m.wasm_interface_stamp !== stamp) process.exit(3);
    if (!(Number.isInteger(m.wasm_bytes) && m.wasm_bytes > 0 && m.wasm_bytes <= 26214400)) process.exit(4);
    if (!/^[0-9a-f]{64}$/.test(m.wasm_sha256 || "")) process.exit(5);
    if (!/^[0-9a-f]{64}$/.test(m.js_sha256 || "")) process.exit(6);
  ' "$mbody" "$flavor" "$expected_stamp" 2>/dev/null; then
    echo "ok    $mpath ($flavor, $expected_stamp)"
  else
    echo "FAIL  $mpath schema/flavor/stamp/sha256 mismatch (expected flavor=$flavor, stamp=$expected_stamp)"
    failed=1
  fi
done

# Verify live worker scripts carry matching WASM_INTERFACE_STAMP, cache-buster, and no-transform header.
for w in worker.js materials-worker.js knit-worker.js photo-worker.js trace-worker.js; do
  case "$(header cache-control "$site/workbench/$w")" in
    *no-transform*) echo "ok    no-transform on /workbench/$w";;
    *) echo "FAIL  no-transform missing on /workbench/$w"; failed=1;;
  esac
  wbody="$(curl -s -A "$agent" -m 30 "$site/workbench/$w")"
  case "$wbody" in
    *"$expected_stamp"*) echo "ok    /workbench/$w stamp matches $expected_stamp";;
    *) echo "FAIL  /workbench/$w stamp mismatch (expected $expected_stamp)"; failed=1;;
  esac
  case "$wbody" in
    *"?v=$expected_rev"*) echo "ok    /workbench/$w cache-buster ?v=$expected_rev";;
    *) echo "FAIL  /workbench/$w missing cache-buster ?v=$expected_rev"; failed=1;;
  esac
done

# Verify live JS glue exports key post-Dec-9 APIs.
glue="$(curl -s -A "$agent" -m 30 "$site/workbench/pkg/ftx_wasm.js")"
for sym in wasm_interface_stamp material_bench_kit material_bench_check_design material_bench_ingest nedo_determinism_digest_json fold_up_configured; do
  case "$glue" in
    *"$sym"*) echo "ok    /workbench/pkg/ftx_wasm.js exports $sym";;
    *) echo "FAIL  /workbench/pkg/ftx_wasm.js missing export $sym"; failed=1;;
  esac
done

case "$(header content-security-policy "$site/")" in *"default-src 'self'"*) echo "ok    content security policy";; *) echo "FAIL  content security policy missing"; failed=1;; esac
# Without no-transform the edge appends its analytics tag to the page, which the policy above then refuses.
# One page at each depth of path, because the header rules are written per depth.
for path in / /live/ /how-it-works/ /wardrobe/sundress/ /wardrobe/waistcoat/inside-out/; do
  case "$(header cache-control "$site$path")" in *no-transform*) echo "ok    no-transform on $path";; *) echo "FAIL  no-transform missing on $path (the edge may inject a script)"; failed=1;; esac
done
chunk="$(curl -s -A "$agent" -m 30 "$site/" | grep -o '/_next/static/chunks/[A-Za-z0-9_.-]*\.js' | head -1)"
case "$(header cache-control "$site$chunk")" in *immutable*) echo "ok    hashed assets cached immutably";; *) echo "FAIL  hashed assets not immutable ($chunk)"; failed=1;; esac
case "$(curl -s -A "$agent" -m 30 "$site/")" in *"rel=\"canonical\" href=\"$site/\""*) echo "ok    canonical names $site";; *) echo "FAIL  canonical does not name $site"; failed=1;; esac
exit $failed
