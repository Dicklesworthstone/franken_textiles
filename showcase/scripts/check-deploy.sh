#!/bin/sh
# After `bun run deploy`: confirm the published site answers the way the configuration intends,
# including all App Router routes, WASM provenance manifests (ftx-wasm-manifest/1), worker
# WASM_INTERFACE_STAMP parity against crates/ftx-wasm/src/lib.rs, and required WASM exports.
# Usage: sh scripts/check-deploy.sh [https://franken-textiles.com]
# Set FTX_EXPECTED_WASM_COMMIT to the full release SHA to pin the common build.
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
node --input-type=module - "$site" "$repo_root/showcase/public" "$agent" "$expected_stamp" <<'JS' || failed=1
import { createHash } from "node:crypto";
import { readFileSync, readdirSync } from "node:fs";
import { gunzipSync } from "node:zlib";
const [site, root, agent, stamp] = process.argv.slice(2);
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const limit = 25 * 1024 * 1024;
async function download(path) {
  const res = await fetch(site + path, { headers: { "user-agent": agent }, redirect: "error", signal: AbortSignal.timeout(30000) });
  if (res.status !== 200) throw Error(path + " HTTP " + res.status);
  const chunks = [];
  let size = 0;
  for await (const chunk of res.body) {
    size += chunk.length;
    if (size > limit) throw Error(path + " exceeds 25 MiB");
    chunks.push(chunk);
  }
  return Buffer.concat(chunks);
}
const paths = readdirSync(root + "/live/engine").filter(f => f.endsWith(".mjs")).sort().map(f => "/live/engine/" + f);
paths.push("/exhibits/geometry-video-manifest.json", "/exhibits/poses/ensemble-body.bin.gz");
for (const name of ["bolero", "trousers", "poses/ensemble"]) {
  paths.push(`/exhibits/${name}.fp32z`, `/exhibits/${name}.assembly.fp32z`);
}
for (const path of paths) {
  try {
    const expected = hash(readFileSync(root + path));
    const actual = hash(await download(path));
    if (actual !== expected) throw Error(`expected ${expected}, got ${actual}`);
    console.log("ok    SHA-256", path);
  } catch (error) {
    console.error("FAIL  SHA-256", path, error.message);
    process.exitCode = 1;
  }
}

// Pin the URLs independently of the response. The posing room prefers the
// precompressed engine, so both representations must identify the same solver.
let revision = process.env.FTX_EXPECTED_WASM_COMMIT || null;
function fail(path, message) {
  console.log("FAIL ", path, message);
  process.exitCode = 1;
}
for (const [flavor, dir] of [["serial", "/workbench/pkg"], ["threads", "/workbench/pkg-threads"], ["simd128", "/live/engine/wasm"]]) {
  const path = dir + "/manifest.json";
  try {
    const m = JSON.parse(await download(path));
    if (m.schema !== "ftx-wasm-manifest/1" || m.flavor !== flavor || m.wasm_interface_stamp !== stamp)
      throw Error(`expected ftx-wasm-manifest/1 ${flavor} ${stamp}, got ${m.schema} ${m.flavor} ${m.wasm_interface_stamp}`);
    if (typeof m.git_commit !== "string" || !/^[0-9a-f]{40}$/.test(m.git_commit))
      throw Error("invalid git_commit " + JSON.stringify(m.git_commit));
    revision ??= m.git_commit;
    if (m.git_commit !== revision) fail(path, `expected commit ${revision}, got ${m.git_commit}`);
    console.log("build", path, m.git_commit);
    for (const [key, file] of [["wasm","ftx_wasm_bg.wasm"], ["wasm_gz","ftx_wasm_bg.wasm.gz"], ["js","ftx_wasm.js"]]) {
      const url = dir + "/" + file;
      try {
        if (m[key + "_file"] !== file) throw Error("expected filename " + file);
        const bytes = await download(url);
        const size = m[key + "_bytes"], expected = m[key + "_sha256"], actual = hash(bytes);
        if (!bytes.length || bytes.length !== size || actual !== expected)
          throw Error(`expected ${size} bytes ${expected}, got ${bytes.length} bytes ${actual}`);
        if (key === "wasm_gz" && hash(gunzipSync(bytes, { maxOutputLength: limit })) !== m.wasm_sha256)
          throw Error("decompressed bytes differ from raw Wasm");
        if (key === "js") {
          const glue = bytes.toString("utf8");
          // Inspect the generated class without executing downloaded code.
          const session = glue.match(/^export class WebDrapeSession \{([\s\S]*?)^\}/m)?.[1] ?? "";
          if (flavor !== "simd128" && !/^ +ensure_motion_self_contact\(/m.test(session))
            fail(url, "missing WebDrapeSession.ensure_motion_self_contact");
          if (flavor === "serial") {
            for (const sym of ["wasm_interface_stamp", "material_bench_kit", "material_bench_check_design", "material_bench_ingest", "nedo_determinism_digest_json", "fold_up_configured"])
              if (!new RegExp("^export (?:async )?function " + sym + "\\(", "m").test(glue)) fail(url, "missing export " + sym);
          }
        }
        console.log("ok    SHA-256", url, bytes.length, actual);
      } catch (error) { fail(url, error.message); }
    }
  } catch (error) { fail(path, error.message); }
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
# The threaded engine needs a cross-origin isolated page and the same embedder policy on every worker script
# it starts (public/_headers); without them the posing room and the Pattern Workbench quietly run on one
# thread. The other workbenches need the same policies, or they lose the window that hands them work.
for wpath in /workbench/ /workbench/materials /workbench/photo /workbench/trace /workbench/knit; do
  check "$wpath opener policy" "same-origin" "$(header cross-origin-opener-policy "$site$wpath")"
  check "$wpath embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site$wpath")"
done
check "workbench worker embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site/workbench/worker.js")"
check "posing room opener policy" "same-origin" "$(header cross-origin-opener-policy "$site/studies/pose/")"
check "posing room embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site/studies/pose/")"
# Safari refuses the posing worker unless the modules it imports carry the policy too.
for module in pose-worker studio-engine-threads studio-engine; do
  check "$module embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site/labs/$module.mjs")"
done
check "threaded engine embedder policy" "require-corp" "$(header cross-origin-embedder-policy "$site/workbench/pkg-threads/ftx_wasm.js")"
check "threaded wasm content type" "application/wasm" "$(header content-type "$site/workbench/pkg-threads/ftx_wasm_bg.wasm")"

# Cache policy for the three manifests verified above.
for mpath in /workbench/pkg/manifest.json /workbench/pkg-threads/manifest.json /live/engine/wasm/manifest.json; do
  case "$(header cache-control "$site$mpath")" in
    *no-cache*) echo "ok    no-cache on $mpath";;
    *) echo "FAIL  no-cache missing on $mpath"; failed=1;;
  esac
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
