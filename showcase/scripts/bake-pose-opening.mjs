// Precompute the posing room's opening sew (both arms at the form's base angle) with the staged engine and the
// page's own settings, so the page can dress the form and play the fold-up at once while the visitor's tab sews
// its own (PoseScene `dressOpening`). The page keeps it only while that sew runs and drops it if this tab's result
// differs in any coordinate, but run this after every workbench restage so the two agree.
//   bun scripts/bake-pose-opening.mjs --workbench [WORKBENCH_DIR]   (the interactive page)
//   bun scripts/bake-pose-opening.mjs [PKG_DIR]      (historical /live/ exhibits only)
// Writes public/exhibits/pose/opening-<l>-<r>.json (summary, settings, engine stamp, array lengths) and .bin.gz
// (little-endian cloth f32, flat f32, frames f32, triangles u32: exactly what pose-worker.mjs posts). With an engine
// that has checkpoints it also writes .state.bin.gz, the session's state after the sew, which the worker resumes
// instead of sewing again; and, run with bun (it reads components/doll/materials.ts), the same opening in every
// other cloth of the page as opening-<l>-<r>@<cloth>.json and .state.bin.gz (no fold-up), for cloth changes.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { gzipSync, gunzipSync } from "node:zlib";

const here = new URL("..", import.meta.url);
const site = new URL("public/", here);
const staging = process.argv[2] === "--workbench";
const directory = path => pathToFileURL(resolve(path) + "/");
const workbench = staging && process.argv[3] ? directory(process.argv[3]) : new URL("workbench/", site);
const pkg = !staging && process.argv[2] ? directory(process.argv[2]) : new URL("pkg/", workbench);
const wasm = await import(new URL("ftx_wasm.js", pkg).href);
globalThis.ftxProgress = () => {};
await wasm.default({ module_or_path: readFileSync(new URL("ftx_wasm_bg.wasm", pkg)) });

// The same files and settings PoseScene sends to the worker (BODY, PATTERN, FIT, pose-settings.json).
const defaults = JSON.parse(readFileSync(new URL("components/doll/pose-settings.json", here), "utf8"));
const headerText = readFileSync(new URL("exhibits/pose/child-520.json", site), "utf8");
const body = gunzipSync(readFileSync(new URL("exhibits/pose/child-520.bin.gz", site)));
const pattern = readFileSync(new URL("exhibits/poses/bolero-start.json", site), "utf8");
const fit = readFileSync(new URL("exhibits/poses/fit-spec.json", site), "utf8");
const base = JSON.parse(headerText).base_arm_deg;
const sha = bytes => createHash("sha256").update(bytes).digest("hex");
// The staged engines: the threaded build's results are the single-threaded one's bit for bit (studio-engine-
// threads.mjs), so a state either computed holds for both. A worker checks the engine it actually loaded.
const engines = [new URL("ftx_wasm_bg.wasm", pkg), ...(process.argv[2] && !staging ? [] : [new URL("pkg-threads/ftx_wasm_bg.wasm", workbench)])]
  .filter(url => existsSync(url)).map(url => sha(readFileSync(url)));
if (staging) {
  if (!process.versions.bun || engines.length !== 2) throw Error("Stage both engines and run the opening bake with Bun.");
  const builds = ["pkg", "pkg-threads"].map(dir => JSON.parse(readFileSync(new URL(dir + "/manifest.json", workbench))));
  for (const [i, build] of builds.entries()) {
    const js = readFileSync(new URL(["pkg", "pkg-threads"][i] + "/ftx_wasm.js", workbench));
    if (build.js_sha256 !== sha(js) || build.wasm_sha256 !== engines[i] || build.flavor !== ["serial", "threads"][i] ||
        build.wasm_interface_stamp !== wasm.wasm_interface_stamp() || !/^[0-9a-f]{40}$/.test(build.git_commit) ||
        build.git_commit !== builds[0].git_commit) throw Error("Restage both workbench engines from the same revision.");
  }
}

// A rebuild may reuse the exact same sew. Never stamp a new solver or pattern onto an old state.
function reusable(stem, sources, cloth) {
  if (!existsSync(stem + ".json")) return false;
  try {
    const { metadata_sha256, ...head } = JSON.parse(readFileSync(stem + ".json"));
    const check = head.checkpoint;
    if (sha(JSON.stringify(head)) !== metadata_sha256 ||
        head.left !== base || head.right !== base || head.cloth !== cloth?.id ||
        sha(JSON.stringify(head.settings)) !== sources.settings || head.wasm_interface_stamp !== wasm.wasm_interface_stamp() ||
        JSON.stringify(check.engine_sha256) !== JSON.stringify(engines) ||
        Object.entries(sources).some(([key, digest]) => check.source_sha256[key] !== digest) ||
        sha(JSON.stringify(head.summary)) !== check.summary_sha256 ||
        !head.summary.report.numerical.settled || head.summary.report.gating.length) return false;
    const state = gunzipSync(readFileSync(stem + ".state.bin.gz"));
    return state.length === check.count * 8 && sha(state) === check.sha256 &&
      (cloth !== null || sha(gunzipSync(readFileSync(stem + ".bin.gz"))) === head.replay_sha256);
  } catch { return false; }
}

// Sews the opening in `cloth` (a materials.ts entry; null keeps the pattern's own fabric) and writes it. The pattern
// text is made exactly as pose-worker.mjs makes it, since the worker resumes only when every input hash agrees.
function bake(cloth) {
  const patternText = cloth
    ? JSON.stringify({ ...JSON.parse(pattern), fabric: { ...JSON.parse(pattern).fabric, ...cloth.fabric } }) : pattern;
  const settings = staging && cloth?.openingSettleLimit
    ? { ...defaults, max_settle_steps: cloth.openingSettleLimit } : defaults;
  const stem = fileURLToPath(new URL(`${staging ? "pose-opening" : "exhibits/pose/opening"}-${base}-${base}${cloth ? `@${cloth.id}` : ""}`,
    staging ? workbench : site));
  const sources = { body_header: sha(headerText), body_data: sha(body), pattern: sha(patternText),
    fit: sha(fit), settings: sha(JSON.stringify(settings)) };
  if (staging && reusable(stem, sources, cloth)) {
    console.log("Reusing verified opening", stem);
    return;
  }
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
  if (staging) {
    const { numerical, gating } = summary.report;
    if (!state || !numerical.settled || gating.length || numerical.sew.unconverged || numerical.drape.unconverged)
      throw Error(`${stem}: opening failed after ${summary.frames.drape} gravity steps: ${JSON.stringify(gating)}`);
    const restored = wasm.WebDrapeSession.resume(headerText, body, patternText, JSON.stringify(settings), base, base, state);
    try {
      for (const [expected, actual] of [[state, restored.checkpoint()], [arrays.cloth, restored.cloth()],
        [arrays.flat, restored.cloth_pattern_mm()], [arrays.triangles, restored.cloth_triangles()]]) {
        if (sha(expected) !== sha(actual)) throw Error(stem + ": resumed state or mesh differs from the fresh sew");
      }
      const offset = restored.ensure_motion_self_contact(1);
      if (!(offset > 0 && Number.isFinite(offset))) throw Error(stem + ": no motion contact");
    } finally { restored.free(); }
  }
  const head = {
    schema: "ftx-pose-opening/1",
    note: "The posing room's opening sew, precomputed with this engine and these settings by scripts/bake-pose-opening.mjs.",
    wasm_interface_stamp: wasm.wasm_interface_stamp(),
    settings, left: base, right: base, ...(cloth ? { cloth: cloth.id, fabric: cloth.fabric } : {}),
    counts: Object.fromEntries(Object.entries(arrays).map(([k, a]) => [k, a.length])),
    cloth_sha256: sha(Buffer.from(arrays.cloth.buffer, arrays.cloth.byteOffset, arrays.cloth.byteLength)),
    ...(staging && !cloth ? { replay_sha256: sha(bytes) } : {}),
    summary,
    // .state.bin.gz: little-endian f64, the layout of crates/ftx-wasm session::state_to_flat. The sources are hashed
    // as pose-worker.mjs hashes the arguments it passes (the body's data decompressed, the settings as sent).
    checkpoint: state && {
      count: state.length, sha256: sha(stateBytes), engine_sha256: engines,
      source_sha256: sources,
      ...(staging ? { summary_sha256: sha(JSON.stringify(summary)), flat_sha256: sha(arrays.flat),
        triangles_sha256: sha(arrays.triangles) } : {}),
    },
  };
  // Another cloth's opening is only resumed (no fold-up is played for a cloth change): no arrays.
  if (!cloth) writeFileSync(stem + ".bin.gz", gzipSync(bytes, { level: 9 }));
  if (stateBytes) writeFileSync(stem + ".state.bin.gz", gzipSync(stateBytes, { level: 9 }));
  if (staging) head.metadata_sha256 = sha(JSON.stringify(head));
  writeFileSync(stem + ".json", JSON.stringify(head));
  console.log(JSON.stringify({ wrote: stem, stamp: head.wasm_interface_stamp, seconds: Number(seconds.toFixed(1)),
    sew: summary.frames.sew, drape: summary.frames.drape, settled: summary.report.numerical.settled, gating: summary.report.gating,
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
