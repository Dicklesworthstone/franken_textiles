// Precompute the posing room's opening sew (both arms at the form's base angle) with the staged engine and the
// page's own settings, so the page can dress the form and play the fold-up at once while the visitor's tab sews
// its own (PoseScene `dressOpening`). The page keeps it only while that sew runs and drops it if this tab's result
// differs in any coordinate, but run this after every workbench restage so the two agree.
//   node scripts/bake-pose-opening.mjs [PKG_DIR]      (default: public/workbench/pkg, the staged serial engine)
// Writes public/exhibits/pose/opening-<l>-<r>.json (summary, settings, engine stamp, array lengths) and .bin.gz
// (little-endian cloth f32, flat f32, frames f32, triangles u32: exactly what pose-worker.mjs posts).
import { readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { gzipSync, gunzipSync } from "node:zlib";

const here = new URL("..", import.meta.url);
const site = new URL("public/", here);
const pkg = process.argv[2] ? new URL(`file://${process.argv[2].replace(/\/?$/, "/")}`) : new URL("workbench/pkg/", site);
const wasm = await import(new URL("ftx_wasm.js", pkg).href);
globalThis.ftxProgress = () => {};
await wasm.default({ module_or_path: readFileSync(new URL("ftx_wasm_bg.wasm", pkg)) });

// The same files and settings PoseScene sends to the worker (BODY, PATTERN, FIT, pose-settings.json).
const settings = JSON.parse(readFileSync(new URL("components/doll/pose-settings.json", here), "utf8"));
const headerText = readFileSync(new URL("exhibits/pose/child-520.json", site), "utf8");
const body = gunzipSync(readFileSync(new URL("exhibits/pose/child-520.bin.gz", site)));
const pattern = readFileSync(new URL("exhibits/poses/bolero-start.json", site), "utf8");
const fit = readFileSync(new URL("exhibits/poses/fit-spec.json", site), "utf8");
const base = JSON.parse(headerText).base_arm_deg;

const began = performance.now();
const session = wasm.WebDrapeSession.posed(headerText, body, pattern, fit, JSON.stringify(settings), base, base);
const seconds = (performance.now() - began) / 1000;
const arrays = { cloth: session.cloth(), flat: session.cloth_pattern_mm(), frames: session.replay(), triangles: session.cloth_triangles() };
const summary = JSON.parse(session.summary());
session.free();

const bytes = Buffer.concat(Object.values(arrays).map(a => Buffer.from(a.buffer, a.byteOffset, a.byteLength)));
const stem = new URL(`exhibits/pose/opening-${base}-${base}`, site);
const head = {
  schema: "ftx-pose-opening/1",
  note: "The posing room's opening sew, precomputed with this engine and these settings by scripts/bake-pose-opening.mjs.",
  wasm_interface_stamp: wasm.wasm_interface_stamp(),
  settings, left: base, right: base,
  counts: Object.fromEntries(Object.entries(arrays).map(([k, a]) => [k, a.length])),
  cloth_sha256: createHash("sha256").update(Buffer.from(arrays.cloth.buffer, arrays.cloth.byteOffset, arrays.cloth.byteLength)).digest("hex"),
  summary,
};
writeFileSync(`${stem.pathname}.json`, JSON.stringify(head));
writeFileSync(`${stem.pathname}.bin.gz`, gzipSync(bytes, { level: 9 }));
console.log(JSON.stringify({ wrote: stem.pathname, stamp: head.wasm_interface_stamp, seconds: Number(seconds.toFixed(1)),
  counts: head.counts, gz_kb: Math.round(gzipSync(bytes, { level: 9 }).length / 1024) }));
