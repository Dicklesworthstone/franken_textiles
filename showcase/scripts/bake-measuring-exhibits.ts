// Precomputes the measuring page's first view with the staged engine (public/workbench/pkg), so the page
// shows the engine's own results before the reader's tab has loaded it. Every request is one the page sends
// itself (components/measure/requests.ts), and the gate runs the same two calls as public/measuring/worker.js.
//
//   bun scripts/bake-measuring-exhibits.ts            (from showcase/)
//
// Writes public/exhibits/measure/{gate,photo,rig}.json, each stamped with the engine it came from. Rerun it
// whenever the staged engine changes.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { GATE_DEFAULTS, PHOTO_DEFAULTS, PROGRAMS, RIG_DEFAULTS, TODAY, fieldsRequest, gateRequest, photoRequest, rigRequest } from "../components/measure/requests";

const here = new URL("..", import.meta.url);
const pkg = new URL("public/workbench/pkg/", here);
const wasmBytes = readFileSync(new URL("ftx_wasm_bg.wasm", pkg));
const ftx = await import(new URL("ftx_wasm.js", pkg).href);
await ftx.default({ module_or_path: wasmBytes });
const engine = { stamp: ftx.wasm_interface_stamp(), wasm_sha256: createHash("sha256").update(wasmBytes).digest("hex") };

// 1. Every garment's list and gate for the default wearer with nothing measured yet.
const programs: Record<string, unknown> = {};
for (const [program] of PROGRAMS) {
  const settings = { ...GATE_DEFAULTS, program };
  const fields = JSON.parse(ftx.form_fields(JSON.stringify(fieldsRequest(settings)), TODAY));
  const { body, today, measuredOn } = gateRequest(settings);
  const file = ftx.measurement_file(JSON.stringify(body), measuredOn);
  const round = ftx.run(`{"body":{"mode":"file","measurements":${file}},"program":${JSON.stringify(program)},"style":{}}`, today, `${today}T00:00`);
  const page = JSON.parse(round.page());
  const measurements = JSON.parse(new TextDecoder().decode(round.file("measurements.json")));
  round.free();
  programs[program] = { fields, gate: { status: page.status, basis: page.basis, readiness: page.readiness, fused: measurements.fused } };
  console.log(program, fields.length, "fields,", page.status, page.readiness.blocking.length, "blocking");
}

// 2. The synthetic sleeve photograph: the sheet the engine found, and the length between the chalk crosses.
const photoBytes = readFileSync(new URL("public/workbench/atelier-assets/photo-example-sleeve.jpg", here));
const photo = new ftx.WebPhoto(new Uint8Array(photoBytes), "a4");
const { points, options } = photoRequest(PHOTO_DEFAULTS);
const photoResult = { scale: JSON.parse(photo.report()), record: JSON.parse(photo.measure(JSON.stringify(points), JSON.stringify(options))).records[0] };
photo.free();
console.log("photo", photoResult.record.value_mm, "±", photoResult.record.sigma_mm, "mm");

// 3. Three phones around a child.
const rig = rigRequest(RIG_DEFAULTS);
const report = JSON.parse(ftx.triangulate(rig.input, rig.noise));
delete report.input;
console.log("rig", report.status, report.point_m);

const dir = new URL("public/exhibits/measure/", here);
mkdirSync(dir, { recursive: true });
const chapters = {
  gate: { request: GATE_DEFAULTS, today: TODAY, programs },
  photo: { request: PHOTO_DEFAULTS, result: photoResult },
  rig: { request: RIG_DEFAULTS, report },
};
for (const [name, body] of Object.entries(chapters)) {
  const text = JSON.stringify({ schema: "ftx-showcase-measuring/1", engine, ...body });
  writeFileSync(new URL(`${name}.json`, dir), text);
  console.log(`${name}.json ${(text.length / 1024).toFixed(0)} KB`);
}
