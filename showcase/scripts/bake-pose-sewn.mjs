// Precompute the final cloth of the posing room's sew at every sampled pose (each arm at each of the form's
// arm angles), with the staged engine and the page's settings. While the visitor's tab sews a pose again, the
// page shows this cloth on the form at once (PoseScene `dressStandIn`); it keeps it only if this tab's own sew
// lands with every coordinate equal. Run after every workbench restage, with bake-pose-opening.mjs.
//   node scripts/bake-pose-sewn.mjs [--shard I/N] [--pkg PKG_DIR]
// Writes public/exhibits/pose/sewn/<left>-<right>.json: engine stamp, settings, the solver's gating flags and the
// cloth (f32, base64), or the refusal for a pose the engine will not sew. Shards split the poses for parallel runs.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { gunzipSync } from "node:zlib";

const arg = name => { const i = process.argv.indexOf(name); return i > 0 ? process.argv[i + 1] : undefined; };
const [shard, shards] = (arg("--shard") ?? "0/1").split("/").map(Number);
const here = new URL("..", import.meta.url);
const site = new URL("public/", here);
const pkg = arg("--pkg") ? new URL(`file://${arg("--pkg").replace(/\/?$/, "/")}`) : new URL("workbench/pkg/", site);
const wasm = await import(new URL("ftx_wasm.js", pkg).href);
globalThis.ftxProgress = () => {};
const engine = readFileSync(new URL("ftx_wasm_bg.wasm", pkg));
await wasm.default({ module_or_path: engine });

const settings = JSON.parse(readFileSync(new URL("components/doll/pose-settings.json", here), "utf8"));
const headerText = readFileSync(new URL("exhibits/pose/child-520.json", site), "utf8");
const body = gunzipSync(readFileSync(new URL("exhibits/pose/child-520.bin.gz", site)));
const pattern = readFileSync(new URL("exhibits/poses/bolero-start.json", site), "utf8");
const fit = readFileSync(new URL("exhibits/poses/fit-spec.json", site), "utf8");
const angles = JSON.parse(headerText).arm_angles_deg;
const dir = new URL("exhibits/pose/sewn/", site);
mkdirSync(dir, { recursive: true });
const stamp = wasm.wasm_interface_stamp();
// Record the exact initialized engine and actual posed() arguments. Old stamp-only records remain
// display hints; they cannot suppress a fresh solve. New refusals can be reused only for these bytes.
const sha256 = value => createHash("sha256").update(value).digest("hex");
const source_sha256 = {
  wasm: sha256(engine), body_header: sha256(headerText), body_data: sha256(body),
  pattern: sha256(pattern), fit: sha256(fit), settings: sha256(JSON.stringify(settings)),
};

const poses = angles.flatMap(l => angles.map(r => [l, r])).filter((_, i) => i % shards === shard);
for (const [left, right] of poses) {
  const began = performance.now();
  const out = { schema: "ftx-pose-sewn/1", wasm_interface_stamp: stamp, source_sha256, settings, left, right };
  try {
    const session = wasm.WebDrapeSession.posed(headerText, body, pattern, fit, JSON.stringify(settings), left, right);
    const cloth = session.cloth();
    const summary = JSON.parse(session.summary());
    session.free();
    const bytes = Buffer.from(cloth.buffer, cloth.byteOffset, cloth.byteLength);
    Object.assign(out, {
      cloth_vertices: summary.cloth_vertices, flags: summary.report?.gating ?? [],
      cloth_sha256: createHash("sha256").update(bytes).digest("hex"), cloth_f32_base64: bytes.toString("base64"),
    });
  } catch (error) {
    out.refused = String(error?.message ?? error);
  }
  writeFileSync(new URL(`${left}-${right}.json`, dir), JSON.stringify(out));
  console.log(JSON.stringify({ left, right, seconds: Number(((performance.now() - began) / 1000).toFixed(1)),
    refused: out.refused?.slice(0, 120), flags: out.flags?.length }));
}
