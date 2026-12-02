// Precompute the posing room's opening sew (both arms at the form's base angle) with the staged engine and the
// page's own settings, so the page can dress the form and play the fold-up at once while the visitor's tab sews
// its own (PoseScene `dressOpening`). The page keeps it only while that sew runs and drops it if this tab's result
// differs in any coordinate, but run this after every workbench restage so the two agree.
//   bun scripts/bake-pose-opening.mjs [PKG_DIR]      (default: public/workbench/pkg, the staged serial engine)
// Writes public/exhibits/pose/opening-<l>-<r>.json (summary, settings, engine stamp, array lengths) and .bin.gz
// (little-endian cloth f32, flat f32, frames f32, triangles u32: exactly what pose-worker.mjs posts). With an engine
// that has checkpoints it also writes .state.bin.gz, the session's state after the sew, which the worker resumes
// instead of sewing again; and, run with bun (it reads components/doll/materials.ts), the same opening in every
// other cloth of the page as opening-<l>-<r>@<cloth>.json and .state.bin.gz (no fold-up), for cloth changes.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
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
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
// The staged engines: the threaded build's results are the single-threaded one's bit for bit (studio-engine-
// threads.mjs), so a state either computed holds for both. A worker checks the engine it actually loaded.
const engines = [new URL("ftx_wasm_bg.wasm", pkg), ...(process.argv[2] ? [] : [new URL("workbench/pkg-threads/ftx_wasm_bg.wasm", site)])]
  .filter(url => existsSync(url)).map(url => sha(readFileSync(url)));

// Sews the opening in `cloth` (a materials.ts entry; null keeps the pattern's own fabric) and writes it. The pattern
// text is made exactly as pose-worker.mjs makes it, since the worker resumes only when every input hash agrees.
function bake(cloth) {
  const patternText = cloth
    ? JSON.stringify({ ...JSON.parse(pattern), fabric: { ...JSON.parse(pattern).fabric, ...cloth.fabric } }) : pattern;
  const began = performance.now();
  const session = wasm.WebDrapeSession.posed(headerText, body, patternText, fit, JSON.stringify(settings), base, base);
  const seconds = (performance.now() - began) / 1000;
  const arrays = { cloth: session.cloth(), flat: session.cloth_pattern_mm(), frames: session.replay(), triangles: session.cloth_triangles() };
  const summary = JSON.parse(session.summary());
  // The cloth's state after the sew (an engine without checkpoints leaves it out).
  const state = typeof session.checkpoint === "function" ? session.checkpoint() : null;
  session.free();
  const stateBytes = state && Buffer.from(state.buffer, state.byteOffset, state.byteLength);
  const bytes = Buffer.concat(Object.values(arrays).map(a => Buffer.from(a.buffer, a.byteOffset, a.byteLength)));
  const stem = new URL(`exhibits/pose/opening-${base}-${base}${cloth ? `@${cloth.id}` : ""}`, site);
  const head = {
    schema: "ftx-pose-opening/1",
    note: "The posing room's opening sew, precomputed with this engine and these settings by scripts/bake-pose-opening.mjs.",
    wasm_interface_stamp: wasm.wasm_interface_stamp(),
    settings, left: base, right: base, ...(cloth ? { cloth: cloth.id, fabric: cloth.fabric } : {}),
    counts: Object.fromEntries(Object.entries(arrays).map(([k, a]) => [k, a.length])),
    cloth_sha256: sha(Buffer.from(arrays.cloth.buffer, arrays.cloth.byteOffset, arrays.cloth.byteLength)),
    summary,
    // .state.bin.gz: little-endian f64, the layout of crates/ftx-wasm session::state_to_flat. The sources are hashed
    // as pose-worker.mjs hashes the arguments it passes (the body's data decompressed, the settings as sent).
    checkpoint: state && {
      count: state.length, sha256: sha(stateBytes), engine_sha256: engines,
      source_sha256: { body_header: sha(Buffer.from(headerText)), body_data: sha(body), pattern: sha(Buffer.from(patternText)),
        fit: sha(Buffer.from(fit)), settings: sha(Buffer.from(JSON.stringify(settings))) },
    },
  };
  writeFileSync(`${stem.pathname}.json`, JSON.stringify(head));
  // Another cloth's opening is only resumed (no fold-up is played for a cloth change): no arrays.
  if (!cloth) writeFileSync(`${stem.pathname}.bin.gz`, gzipSync(bytes, { level: 9 }));
  if (stateBytes) writeFileSync(`${stem.pathname}.state.bin.gz`, gzipSync(stateBytes, { level: 9 }));
  console.log(JSON.stringify({ wrote: stem.pathname, stamp: head.wasm_interface_stamp, seconds: Number(seconds.toFixed(1)),
    counts: head.counts, gz_kb: Math.round(gzipSync(bytes, { level: 9 }).length / 1024),
    state_kb: stateBytes ? Math.round(gzipSync(stateBytes, { level: 9 }).length / 1024) : null }));
}

bake(null);
if (process.versions.bun && typeof wasm.WebDrapeSession.prototype.checkpoint === "function") {
  const { MATERIALS, DEFAULT_MATERIAL } = await import(new URL("components/doll/materials.ts", here).href);
  for (const cloth of MATERIALS) if (cloth.id !== DEFAULT_MATERIAL.id) bake(cloth);
} else {
  console.log("Only the pattern's own cloth was baked: the other cloths' openings need bun and an engine with checkpoints.");
}
