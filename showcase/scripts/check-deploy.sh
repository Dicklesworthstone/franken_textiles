#!/bin/sh
# After `bun run deploy`: confirm the published site answers the way the configuration intends.
# Usage: sh scripts/check-deploy.sh [https://franken-textiles.com]
set -u
site="${1:-https://franken-textiles.com}"
host="${site#https://}"
agent="OpenAI File Downloader, XaiImageApiFetch/1.0"
failed=0
check() { # description, expected, actual
  if [ "$2" = "$3" ]; then echo "ok    $1"; else echo "FAIL  $1: expected '$2', got '$3'"; failed=1; fi
}
code() { curl -s -o /dev/null -A "$agent" -m 30 -w '%{http_code}' "$@"; }
header() { curl -s -D - -o /dev/null -A "$agent" -m 30 "$2" | tr -d '\r' | awk -F': ' -v h="$1" 'tolower($1)==h{print $2; exit}'; }

for path in / /live/ /live/bench/ /live/nedo-2026-12-05.ftxnedo /live/bolero/manifest.json /live/dolman/manifest.json /live/sundress/manifest.json /live/trousers/manifest.json \
  /how-it-works/ /get-started/ /wardrobe/sundress/ /wardrobe/sundress/redraft/ /wardrobe/sundress/compare/ /wardrobe/hussar/ /studies/trousers/ /experiments/strip/ \
  /wardrobe/hussar/embroidery/ /wardrobe/waistcoat/ /wardrobe/waistcoat/inside-out/ /studies/tiling/ /studies/sewing/ /studies/wrap-skirt/ /experiments/wash/ /experiments/thermal/ /experiments/friction/ /experiments/dye-regimes/ /experiments/multiscale-knit/ /knitting/ /exhibits/knit/panel.json \
  /sections/repair/ /workbench/ /workbench/trace /workbench/knit /robots.txt /sitemap.xml /manifest.webmanifest /favicon.ico; do
  check "200 $path" 200 "$(code "$site$path")"
done
check "404 for a missing page" 404 "$(code "$site/no-such-page/")"
check "http redirects to https" 301 "$(code "http://$host/")"
check "www redirects to the bare domain" "$site/get-started/" "$(curl -s -o /dev/null -A "$agent" -m 30 -w '%{redirect_url}' "https://www.$host/get-started/")"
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
