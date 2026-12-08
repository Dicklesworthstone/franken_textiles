// Bake a garment for the live figure (/live/): the production cloth model and its sewn state, exported by the browser
// engine itself (WebDrapeSession.live_export), the display topology, and the rigged form it hangs on.
//
//   node scripts/bake-live-garment.mjs PKG_DIR RIGGED_FORM_DIR [OUT_DIR] [--garment=bolero|sundress|trousers|dolman]
//
// PKG_DIR: a wasm-bindgen --target web package of ftx-wasm with live_export (crates/ftx-wasm/src/web.rs).
// RIGGED_FORM_DIR: posable.json/posable.bin from `bake-posable-body ... rig` of the very body the garment was draped on
//   (see GARMENTS for each command; where the garment has a published session form, the rigged form's base surfaces
//   must equal it byte for byte, checked here). form.json is also a complete session form (the rig is extra keys).
// OUT_DIR (default public/live/<garment>): form.json + form.bin.gz, and per cloth garment[@cloth].json + .bin, the
//   session's checkpoint state[@cloth].bin.gz and, when the resumed pattern text is not a published file,
//   pattern[@cloth].json; the garment header's `source.session` says how to resume the session from them.
//
// The bolero is resumed from the posing room's published opening checkpoints (public/exhibits/pose/opening-35-35*),
// one per measured cloth, so the live garment starts exactly where the posing room's precomputed sew ended. The
// other garments are resumed from their published native drapes' last frames: the exhibits keep the solver's own
// float32 samples, copied from fold.pc2 (scripts/prepare-exhibits.py, prepare-hussar-drape.py), so the last kept
// frame is the point cache's last frame bit for bit. The solver state is rebuilt as record-sit did: welded copies
// share one position, so the sewing groups are the vertices with identical positions, numbered by smallest member,
// then every other vertex in index order; zero velocity, the drape phase's gravity and one friction round, the
// 1.5 mm body offset the run ramped to and the fixed 100 N/m barriers of a run without the adaptive barrier.
// The session must give back that frame exactly from its own weld map, or nothing is written for the garment.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { gunzipSync, gzipSync } from "node:zlib";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const PUBLIC = path.join(HERE, "../public");
const flags = process.argv.slice(2).filter(a => a.startsWith("--"));
const [pkgDir, formDir, outArg] = process.argv.slice(2).filter(a => !a.startsWith("--"));
const garmentId = flags.find(f => f.startsWith("--garment="))?.slice("--garment=".length) ?? "bolero";
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

// A cloth resumed from a published native drape. `drape` is the exhibit stem (STEM.json + STEM.gz in the package
// layout of prepare-hussar-drape.py, or STEM.json + STEM.bin of raw frames from prepare-exhibits.py).
const drapeCloth = (id, drape, pattern, settings, armDeg, extra = {}) => ({ id, drape, pattern, settings, armDeg, ...extra });
// The sundress cloths are the sit page's dress cut: the session settings are the ones each sit recording resumed with.
const sitSettings = file => JSON.parse(readFileSync(path.join(PUBLIC, file), "utf8")).settings;

const GARMENTS = {
  // bake-posable-body MODEL exhibits/poses/chest-520.json OUT 35 45,55,65,75,90,105,120,135 upper:470
  //   'channels=bend:-15,15,30,45,60/twist:-22,-11,11,22/side:-30,-15,15,30' rig
  bolero: {
    sessionForm: ["exhibits/pose/child-520.json", "exhibits/pose/child-520.bin.gz"],
    pattern: "exhibits/poses/bolero-start.json",
    openings: ["opening-35-35.json", "opening-35-35@denim.json", "opening-35-35@drill.json", "opening-35-35@leather.json",
      "opening-35-35@linen.json", "opening-35-35@satin.json", "opening-35-35@shirting.json", "opening-35-35@silk.json"],
  },
  // bake-posable-body MODEL exhibits/sundress/dress-measures.json OUT 22 22,35 whole
  //   channels=sit:10,20,30,40,45,50,55,60,70,80,90 rig     (the sit page's woman form, exhibits/sundress/sit/woman.*)
  sundress: {
    sessionForm: ["exhibits/sundress/sit/woman.json", "exhibits/sundress/sit/woman.bin.gz"],
    cloths: () => ["shirting", "denim", "leather"].map(c => drapeCloth(c, `exhibits/sundress/dress-${c}`,
      `exhibits/sundress/dress-${c}-pattern.json`, sitSettings(`exhibits/sundress/sit/dress-${c}.json`), 22)),
  },
  // ftx measure fuse tapes-520.json --out tapes-520-fused.json &&
  // bake-posable-body MODEL tapes-520-fused.json OUT 35 35,45 whole hip-abduction=6 rig, where tapes-520.json is
  // prepare-drape-room.py's synthetic_tapes(520) (chest-520.json without its hand_pass record). Fusing first
  // matches ftx drape's current_measurements() body to 0.00002 mm (0 crossings, 0.0058 mm rig error; 6 deg hip
  // abduction keeps the inner thighs well separated). Draped natively with:
  // ftx drape patterns/trousers.json --fit exhibits/poses/trouser-fit.json --spacing-mm 12 --self-contact-mm 2
  // --self-mu 0.4 --arm-deg 35 --elastic-ea 15 --legs standing --leg-fraction 1 --hip-abduction-deg 6
  // (final settled frame recorded at exhibits/trouser-study/live-standing.*).
  trousers: {
    sessionForm: null,
    cloths: () => [drapeCloth("default", "exhibits/trouser-study/live-standing", "patterns/trousers.json",
      { spacing_mm: 12, self_contact_mm: 2 }, 35, {
        raw: true,
        solverArguments: ["--fit", "exhibits/poses/trouser-fit.json", "--spacing-mm", "12", "--self-contact-mm", "2",
          "--self-mu", "0.4", "--arm-deg", "35", "--elastic-ea", "15", "--legs", "standing", "--leg-fraction", "1",
          "--hip-abduction-deg", "6"] })],
  },
  // bake-posable-body MODEL exhibits/hussar/dolman-measures.json OUT 45 45,55 whole rig (prepare-hussar-drape.py's
  // measurements of the fitted synthetic adult, at its --arm-deg 45).
  dolman: {
    sessionForm: null,
    cloths: () => [drapeCloth("default", "exhibits/hussar/dolman", "exhibits/hussar/dolman-pattern.json",
      { spacing_mm: 20, self_contact_mm: 1 }, 45)],
  },
};
const garment = GARMENTS[garmentId];
if (!pkgDir || !formDir || !garment) {
  console.error(`usage: node scripts/bake-live-garment.mjs PKG_DIR RIGGED_FORM_DIR [OUT_DIR] [--garment=${Object.keys(GARMENTS).join("|")}]`);
  process.exit(2);
}
const OUT = path.resolve(outArg ?? path.join(PUBLIC, `live/${garmentId}`));

const wasm = await import(path.resolve(pkgDir, "ftx_wasm.js"));
globalThis.ftxProgress = () => {};
await wasm.default({ module_or_path: readFileSync(path.resolve(pkgDir, "ftx_wasm_bg.wasm")) });

// The session's form and the rigged form must be the same body.
const rigHeaderText = readFileSync(path.join(formDir, "posable.json"), "utf8");
const rigHeader = JSON.parse(rigHeaderText);
const rigBin = readFileSync(path.join(formDir, "posable.bin"));
const formHeaderText = garment.sessionForm ? readFileSync(path.join(PUBLIC, garment.sessionForm[0]), "utf8") : rigHeaderText;
const formBin = garment.sessionForm ? gunzipSync(readFileSync(path.join(PUBLIC, garment.sessionForm[1]))) : rigBin;
const formHeader = JSON.parse(formHeaderText);
for (const name of ["collision_vertices", "collision_triangles", "display_vertices", "display_triangles"]) {
  const a = formHeader.arrays[name], b = rigHeader.arrays[name];
  const x = formBin.subarray(a.offset, a.offset + 4 * a.count), y = rigBin.subarray(b.offset, b.offset + 4 * b.count);
  if (a.count !== b.count || !x.equals(y)) throw new Error(`rigged form differs from the published ${path.basename(garment.sessionForm[0], ".json")} in ${name}`);
}
if (!rigHeader.rig) throw new Error("the form directory has no rig (bake it with the trailing `rig` argument)");
const formGz = gzipSync(rigBin, { level: 9 });
const formJsonText = JSON.stringify(rigHeader);
const outputs = [["form.json", formJsonText], ["form.bin.gz", formGz]];
console.log(`form: ${rigHeader.rig.bones.length} bones, k=${rigHeader.rig.k}, ${(formGz.length / 1e6).toFixed(2)} MB gzipped`);

// One resumed session's export, with the display arrays (mesh positions, mesh triangles, flat pattern in mm) appended.
const exportOf = session => {
  const header = JSON.parse(session.live_export_header());
  const data = new Uint8Array(session.live_export_data());
  const cloth = session.cloth();
  const triangles = session.cloth_triangles();
  const flatMm = session.cloth_pattern_mm();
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
  return { header, blob, meshVertices: cloth.length / 3 };
};

// Everything a worker needs to resume this very session (`source.session` in the garment header): form.json and
// form.bin.gz are a complete session form (the rig is extra keys, its base arrays the session form's), the pattern
// text as resumed (a published URL when it is a published file, else written beside the garment), the settings, the
// arms, the channels at their bases, and the session's own checkpoint right after the resume (gzipped f64,
// state_to_flat). Checked here: WebDrapeSession.resume from exactly these gives back the same cloth and checkpoint.
const files = [];
const sessionSource = (session, stem, { patternText, patternUrl, settingsJson, left, right }) => {
  const state = Float64Array.from(session.checkpoint());
  const stateBytes = Buffer.from(state.buffer, state.byteOffset, state.byteLength);
  const again = wasm.WebDrapeSession.resume(formJsonText, rigBin, patternText, settingsJson, left, right, state);
  const [a, b] = [session.cloth(), again.cloth()];
  const back = Float64Array.from(again.checkpoint());
  again.free();
  if (a.length !== b.length || a.some((v, i) => v !== b[i]) || back.length !== state.length || back.some((v, i) => !Object.is(v, state[i]))) {
    throw new Error(`${stem}: resuming from its own session source does not give back the same cloth and state`);
  }
  const suffix = stem.slice("garment".length);
  const pattern = patternUrl ?? `pattern${suffix}.json`;
  if (!patternUrl) files.push([pattern, patternText]);
  const stateName = `state${suffix}.bin.gz`;
  files.push([stateName, gzipSync(stateBytes, { level: 9 })]);
  const extra = (JSON.parse(session.summary()).channels ?? []).map(c => c.base);
  return { resume: "WebDrapeSession.resume", form_header: "form.json", form_data: "form.bin.gz", pattern,
    settings: JSON.parse(settingsJson), left, right, ...(extra.length ? { extra } : {}), state: stateName,
    state_count: state.length, state_sha256: sha(stateBytes) };
};

// The last frame of a published native drape: STEM.json lists the kept source frames, which end with the last one.
const lastFrame = (cloth) => {
  const meta = JSON.parse(readFileSync(path.join(PUBLIC, `${cloth.drape}.json`), "utf8"));
  const n = meta.vertices, frames = meta.frames.length;
  if (meta.frames.at(-1) !== meta.sourceFrames - 1) throw new Error(`${cloth.drape}: the last kept frame is not the drape's last`);
  let bytes, offset;
  if (cloth.raw) {
    bytes = readFileSync(path.join(PUBLIC, `${cloth.drape}.bin`));
    offset = 0;
  } else {
    bytes = gunzipSync(readFileSync(path.join(PUBLIC, `${cloth.drape}.gz`)));
    const [used, indices, count, kept] = [0, 1, 2, 3].map(k => bytes.readUInt32LE(4 * k));
    if (count !== n || kept !== frames) throw new Error(`${cloth.drape}: geometry header disagrees with its layout`);
    offset = 16 + 12 * used + 4 * indices + 8 * n;
  }
  if (bytes.length !== offset + 12 * n * frames) throw new Error(`${cloth.drape}: ${bytes.length} bytes, not ${frames} frames of ${n} vertices`);
  const start = offset + 12 * n * (frames - 1);
  const last = new Float32Array(bytes.buffer.slice(bytes.byteOffset + start, bytes.byteOffset + start + 12 * n));
  if (!last.every(Number.isFinite)) throw new Error(`${cloth.drape}: non-finite last frame`);
  return { meta, last, n };
};

// The solver state of a frame: welded copies share one position, numbered by smallest member, then the rest.
const weldedState = (last, n) => {
  const byPosition = new Map();
  for (let v = 0; v < n; v++) {
    const key = `${last[3 * v]},${last[3 * v + 1]},${last[3 * v + 2]}`;
    if (!byPosition.has(key)) byPosition.set(key, []);
    byPosition.get(key).push(v);
  }
  const groups = [...byPosition.values()].filter(g => g.length > 1).sort((a, b) => a[0] - b[0]);
  const weld = new Int32Array(n).fill(-1);
  let next = 0;
  for (const g of groups) { for (const v of g) weld[v] = next; next++; }
  for (let v = 0; v < n; v++) if (weld[v] < 0) weld[v] = next++;
  const state = new Float64Array(11 + next * 6);
  state.set([next, 0, 1, 1, 0, 0, -9.81, 1, 1.5e-3, 100, 100]);
  for (let v = 0; v < n; v++) for (let k = 0; k < 3; k++) state[11 + 3 * weld[v] + k] = last[3 * v + k];
  return { state, welded: next, groups: groups.length };
};

const manifest = garment.openings
  ? { schema: "ftx-live-garment-set/1", garment: garmentId, form: { header: "form.json", data: "form.bin.gz", sha256: sha(rigBin) },
    pattern: `/${garment.pattern}`, cloths: [] }
  : { schema: "ftx-live-garment-set/1", garment: garmentId, form: { header: "form.json", data: "form.bin.gz", sha256: sha(rigBin) },
    pattern: null, cloths: [] };
const refused = [];
const report = (stem, header, meshVertices, blob) =>
  console.log(`${stem}: ${header.counts?.vertices} solver vertices, ${meshVertices} mesh vertices, ${(blob.length / 1e3).toFixed(0)} kB, ` +
    `unsupported [${(header.unsupported ?? []).join(", ")}]`);

if (garment.openings) {
  const basePatternText = readFileSync(path.join(PUBLIC, garment.pattern), "utf8");
  const basePattern = JSON.parse(basePatternText);
  for (const file of garment.openings) {
    const recordPath = path.join(PUBLIC, "exhibits/pose", file);
    if (!existsSync(recordPath)) continue;
    const record = JSON.parse(readFileSync(recordPath, "utf8"));
    const patternText = record.fabric ? JSON.stringify({ ...basePattern, fabric: { ...basePattern.fabric, ...record.fabric } }) : basePatternText;
    const stateBytes = gunzipSync(readFileSync(recordPath.replace(/\.json$/, ".state.bin.gz")));
    const state = new Float64Array(stateBytes.buffer, stateBytes.byteOffset, stateBytes.byteLength / 8);
    const session = wasm.WebDrapeSession.resume(formHeaderText, formBin, patternText, JSON.stringify(record.settings),
      record.left, record.right, state);
    const { header, blob, meshVertices } = exportOf(session);
    const id = record.fabric?.name ? file.replace(/^opening-35-35@?|\.json$/g, "") || "default" : "default";
    const stem = id === "default" ? "garment" : `garment@${id}`;
    header.source = { record: `/exhibits/pose/${file}`, cloth_sha256: record.cloth_sha256, fabric: record.fabric ?? basePattern.fabric,
      checkpoint_sha256: record.checkpoint?.sha256, left: record.left, right: record.right,
      session: sessionSource(session, stem, { patternText, patternUrl: record.fabric ? null : `/${garment.pattern}`,
        settingsJson: JSON.stringify(record.settings), left: record.left, right: record.right }) };
    files.push([`${stem}.json`, JSON.stringify(header)], [`${stem}.bin`, blob]);
    manifest.cloths.push({ id, name: record.fabric?.name ?? basePattern.fabric?.name ?? "default cloth", header: `${stem}.json`, data: `${stem}.bin`,
      sha256: sha(blob), vertices: header.counts?.vertices, unsupported: header.unsupported });
    report(stem, header, meshVertices, blob);
    session.free();
  }
} else {
  for (const cloth of garment.cloths()) {
    const patternText = readFileSync(path.join(PUBLIC, cloth.pattern), "utf8");
    const pattern = JSON.parse(patternText);
    const { meta, last, n } = lastFrame(cloth);
    const { state, welded, groups } = weldedState(last, n);
    let session;
    try {
      session = wasm.WebDrapeSession.resume(formHeaderText, formBin, patternText, JSON.stringify(cloth.settings),
        cloth.armDeg, cloth.armDeg, state);
    } catch (e) {
      refused.push(`${cloth.drape}: the session refused the resume: ${String(e?.message ?? e)}`);
      continue;
    }
    // The engine expands its welded state to every mesh vertex through its own weld map: that must give back the
    // native last frame exactly, or the rebuilt order is not the engine's.
    const back = session.cloth();
    const mismatch = back.length !== 3 * n ? -1 : back.findIndex((value, i) => value !== last[i]);
    if (back.length !== 3 * n || mismatch >= 0) {
      refused.push(`${cloth.drape}: the resumed cloth is not the native last frame (${back.length / 3} vertices` +
        `${mismatch >= 0 ? `, first difference at vertex ${Math.floor(mismatch / 3)}` : ""})`);
      session.free();
      continue;
    }
    const { header, blob, meshVertices } = exportOf(session);
    header.source = { drape: `/${cloth.drape}.json`, pc2_sha256: meta.sourcePc2Sha256, frame: meta.sourceFrames - 1,
      frames: meta.sourceFrames, welded, sewing_groups: groups, pattern: `/${cloth.pattern}`, fabric: pattern.fabric,
      solver_arguments: meta.summary?.solverArguments ?? cloth.solverArguments, solver_revision: meta.summary?.solverRevision ?? null,
      settings: cloth.settings, left: cloth.armDeg, right: cloth.armDeg };
    const stem = cloth.id === "default" ? "garment" : `garment@${cloth.id}`;
    header.source.session = sessionSource(session, stem, { patternText, patternUrl: `/${cloth.pattern}`,
      settingsJson: JSON.stringify(cloth.settings), left: cloth.armDeg, right: cloth.armDeg });
    files.push([`${stem}.json`, JSON.stringify(header)], [`${stem}.bin`, blob]);
    manifest.pattern ??= `/${cloth.pattern}`;
    manifest.cloths.push({ id: cloth.id, name: pattern.fabric?.name ?? "default cloth", header: `${stem}.json`, data: `${stem}.bin`,
      sha256: sha(blob), vertices: header.counts?.vertices, unsupported: header.unsupported, pattern: `/${cloth.pattern}` });
    report(stem, header, meshVertices, blob);
    session.free();
  }
}
for (const line of refused) console.error(`REFUSED ${line}`);
if (!manifest.cloths.length) {
  console.error(`nothing written for ${garmentId}: no cloth could be resumed`);
  process.exit(1);
}
mkdirSync(OUT, { recursive: true });
for (const [name, bytes] of [...outputs, ...files]) writeFileSync(path.join(OUT, name), bytes);
writeFileSync(path.join(OUT, "manifest.json"), JSON.stringify(manifest, null, 1));
console.log(`wrote ${OUT}`);
if (refused.length) process.exit(1);
