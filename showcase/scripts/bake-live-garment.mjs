// Bake a garment for the live figure (/live/): the production cloth model and its sewn state, exported by the browser
// engine itself (WebDrapeSession.live_export), the display topology, and the rigged form it hangs on.
//
//   node scripts/bake-live-garment.mjs PKG_DIR RIGGED_FORM_DIR [OUT_DIR]
//
// PKG_DIR: a wasm-bindgen --target web package of ftx-wasm with live_export (crates/ftx-wasm/src/web.rs).
// RIGGED_FORM_DIR: posable.json/posable.bin from `bake-posable-body ... rig` of the same form the posing room uses
//   (its base surfaces must equal the published form's byte for byte; checked here).
// OUT_DIR (default public/live/bolero): form.json + form.bin.gz, and per cloth garment[@fabric].json + .bin.
//
// The bolero is resumed from the posing room's published opening checkpoints (public/exhibits/pose/opening-35-35*),
// one per measured cloth, so the live garment starts exactly where the posing room's precomputed sew ended.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync, gzipSync } from "node:zlib";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PUBLIC = path.join(HERE, "../public");
const [pkgDir, formDir, outArg] = process.argv.slice(2);
if (!pkgDir || !formDir) {
  console.error("usage: node scripts/bake-live-garment.mjs PKG_DIR RIGGED_FORM_DIR [OUT_DIR]");
  process.exit(2);
}
const OUT = path.resolve(outArg ?? path.join(PUBLIC, "live/bolero"));
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

const wasm = await import(path.resolve(pkgDir, "ftx_wasm.js"));
globalThis.ftxProgress = () => {};
await wasm.default({ module_or_path: readFileSync(path.resolve(pkgDir, "ftx_wasm_bg.wasm")) });

// The session's form and the rigged form must be the same body.
const formHeaderText = readFileSync(path.join(PUBLIC, "exhibits/pose/child-520.json"), "utf8");
const formBin = gunzipSync(readFileSync(path.join(PUBLIC, "exhibits/pose/child-520.bin.gz")));
const rigHeader = JSON.parse(readFileSync(path.join(formDir, "posable.json"), "utf8"));
const rigBin = readFileSync(path.join(formDir, "posable.bin"));
const formHeader = JSON.parse(formHeaderText);
for (const name of ["collision_vertices", "collision_triangles", "display_vertices", "display_triangles"]) {
  const a = formHeader.arrays[name], b = rigHeader.arrays[name];
  const x = formBin.subarray(a.offset, a.offset + 4 * a.count), y = rigBin.subarray(b.offset, b.offset + 4 * b.count);
  if (a.count !== b.count || !x.equals(y)) throw new Error(`rigged form differs from the published child-520 in ${name}`);
}
if (!rigHeader.rig) throw new Error("the form directory has no rig (bake it with the trailing `rig` argument)");
mkdirSync(OUT, { recursive: true });
const formGz = gzipSync(rigBin, { level: 9 });
writeFileSync(path.join(OUT, "form.json"), JSON.stringify(rigHeader));
writeFileSync(path.join(OUT, "form.bin.gz"), formGz);
console.log(`form: ${rigHeader.rig.bones.length} bones, k=${rigHeader.rig.k}, ${(formGz.length / 1e6).toFixed(2)} MB gzipped`);

const basePatternText = readFileSync(path.join(PUBLIC, "exhibits/poses/bolero-start.json"), "utf8");
const basePattern = JSON.parse(basePatternText);
const records = ["opening-35-35.json", "opening-35-35@denim.json", "opening-35-35@drill.json", "opening-35-35@leather.json",
  "opening-35-35@linen.json", "opening-35-35@satin.json", "opening-35-35@shirting.json", "opening-35-35@silk.json"];
const manifest = { schema: "ftx-live-garment-set/1", garment: "bolero", form: { header: "form.json", data: "form.bin.gz", sha256: sha(rigBin) },
  pattern: "/exhibits/poses/bolero-start.json", cloths: [] };
for (const file of records) {
  const recordPath = path.join(PUBLIC, "exhibits/pose", file);
  if (!existsSync(recordPath)) continue;
  const record = JSON.parse(readFileSync(recordPath, "utf8"));
  const patternText = record.fabric ? JSON.stringify({ ...basePattern, fabric: { ...basePattern.fabric, ...record.fabric } }) : basePatternText;
  const stateBytes = gunzipSync(readFileSync(recordPath.replace(/\.json$/, ".state.bin.gz")));
  const state = new Float64Array(stateBytes.buffer, stateBytes.byteOffset, stateBytes.byteLength / 8);
  const session = wasm.WebDrapeSession.resume(formHeaderText, formBin, patternText, JSON.stringify(record.settings),
    record.left, record.right, state);
  const header = JSON.parse(session.live_export_header());
  const data = new Uint8Array(session.live_export_data());
  const cloth = session.cloth();
  const triangles = session.cloth_triangles();
  const flatMm = session.cloth_pattern_mm();
  const id = record.fabric?.name ? file.replace(/^opening-35-35@?|\.json$/g, "") || "default" : "default";
  // Display arrays follow the export's: mesh positions, mesh triangles, flat pattern (mm), appended to the blob.
  const extra = [["mesh_xyz", "f32", Float32Array.from(cloth)], ["mesh_triangles", "u32", Uint32Array.from(triangles)],
    ["mesh_pattern_mm", "f32", Float32Array.from(flatMm)]];
  let offset = Math.ceil(data.length / 16) * 16;
  const parts = [data, new Uint8Array(offset - data.length)];
  for (const [name, dtype, values] of extra) {
    header.arrays[name] = { dtype, offset, count: values.length };
    const bytes = new Uint8Array(values.buffer, values.byteOffset, values.byteLength);
    const pad = Math.ceil(bytes.length / 16) * 16 - bytes.length;
    parts.push(bytes, new Uint8Array(pad));
    offset += bytes.length + pad;
  }
  const blob = Buffer.concat(parts.map(p => Buffer.from(p.buffer, p.byteOffset, p.byteLength)));
  const summary = JSON.parse(session.summary());
  header.display = { pieces: summary.pieces, seams: summary.seams ?? [], mesh_vertices: cloth.length / 3 };
  header.source = { record: `/exhibits/pose/${file}`, cloth_sha256: record.cloth_sha256, fabric: record.fabric ?? basePattern.fabric,
    checkpoint_sha256: record.checkpoint?.sha256, left: record.left, right: record.right };
  const stem = id === "default" ? "garment" : `garment@${id}`;
  writeFileSync(path.join(OUT, `${stem}.json`), JSON.stringify(header));
  writeFileSync(path.join(OUT, `${stem}.bin`), blob);
  manifest.cloths.push({ id, name: record.fabric?.name ?? basePattern.fabric?.name ?? "default cloth", header: `${stem}.json`, data: `${stem}.bin`,
    sha256: sha(blob), vertices: header.counts?.vertices, unsupported: header.unsupported });
  console.log(`${stem}: ${header.counts?.vertices} solver vertices, ${cloth.length / 3} mesh vertices, ${(blob.length / 1e3).toFixed(0)} kB, ` +
    `unsupported [${(header.unsupported ?? []).join(", ")}]`);
  session.free();
}
writeFileSync(path.join(OUT, "manifest.json"), JSON.stringify(manifest, null, 1));
console.log(`wrote ${OUT}`);
