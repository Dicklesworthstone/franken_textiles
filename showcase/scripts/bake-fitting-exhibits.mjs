// Precompute the fitting page (/fitting/): the oracle fixtures' 92 cm reference toddler (a size chart's child,
// interpolated from published charts and surveys; no child was measured) fitted by `ftx body` to more and more of
// its tape, five stages from the stature alone to all 21 measurements, and once more to all 21 at the chart's own
// uncertainties. The body model is 145 MB, too big to send to a browser, so the page shows this run.
//   node scripts/bake-fitting-exhibits.mjs FTX_BINARY MODEL.ftxbody
// Writes public/exhibits/fit/fit.json (every fit's report, the chart's values and sources, the commands) and
// public/exhibits/fit/bodies.bin.gz: the shared triangle list (u16), then each stage's vertices as i16 on the
// header's grid (metres, z up, the wearer facing -y, in the drape pose: arms straight at 35 degrees).
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { gzipSync } from "node:zlib";
import { createHash } from "node:crypto";

const [ftx, model] = process.argv.slice(2);
if (!ftx || !model) throw new Error("usage: node scripts/bake-fitting-exhibits.mjs FTX_BINARY MODEL.ftxbody");
const repo = new URL("../../", import.meta.url).pathname;
const out = new URL("../public/exhibits/fit/", import.meta.url).pathname;
const FIXTURE = "tests/fixtures/oracle/draft/programs.json", CASE = "zouave_bolero-920";
const chart = JSON.parse(readFileSync(join(repo, FIXTURE), "utf8")).cases.find(c => c.id === CASE).input.measurements;

// Each stage adds a group of the tape. Every name is one of ftx-body's 21 tape functionals (TAPE_FIELDS).
const STAGES = [
  { id: "height", label: "Height", adds: ["stature"] },
  { id: "girths", label: "+ chest, waist, hip", adds: ["chest", "waist", "hip"] },
  { id: "trunk", label: "+ the trunk’s lengths", adds: ["back_neck_to_waist", "waist_height", "crotch_height", "total_crotch_length", "outseam"] },
  { id: "arms", label: "+ neck, shoulders, arms, head", adds: ["neck_base", "across_back", "shoulder_length", "arm_length", "upper_arm", "wrist", "head"] },
  { id: "legs", label: "+ the legs: the whole tape", adds: ["thigh", "knee", "calf", "ankle", "knee_height"] },
];

const scratch = mkdtempSync(join(tmpdir(), "ftx-fitting-"));
const engineCommit = execFileSync("git", ["-C", repo, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();

// One `ftx body` run on the chart's values for `names`. Taped: each value without the chart's uncertainty, so the
// fitter holds it to its own tape tolerance (how a value read off a tape is given); otherwise with the chart's sigma.
function fit(id, names, taped) {
  const doc = structuredClone(chart);
  delete doc.records;   // the fused values themselves, not the records they were fused from
  doc.fused = Object.fromEntries(Object.entries(doc.fused).filter(([k]) => names.includes(k)));
  if (taped) for (const v of Object.values(doc.fused)) delete v.sigma_mm;
  doc.wearer.reference = false;
  const dir = join(scratch, id);
  mkdirSync(dir);
  writeFileSync(join(dir, "measurements.json"), JSON.stringify(doc, null, 1));
  const t0 = performance.now();
  const r = JSON.parse(execFileSync(ftx, ["body", "--measurements", join(dir, "measurements.json"), "--out", join(dir, "body"),
    "--model", model, "--json"], { encoding: "utf8", maxBuffer: 1 << 28 }));
  const seconds = (performance.now() - t0) / 1000;
  if (r.result?.body?.schema !== "ftx-body/1") throw new Error(`${id}: ftx body did not return a body: ${JSON.stringify(r).slice(0, 400)}`);
  const body = r.result.body;
  const given = Object.keys(body.fit.tape).sort();
  if (given.join() !== [...names].sort().join()) throw new Error(`${id}: fitted ${given} instead of ${names}`);
  const obj = readFileSync(join(dir, "body", "body.obj"), "utf8");
  const v = [], f = [];
  for (const line of obj.split("\n")) {
    if (line.startsWith("v ")) v.push(...line.slice(2).trim().split(/\s+/).map(Number));
    else if (line.startsWith("f ")) f.push(...line.slice(2).trim().split(/\s+/).map(s => parseInt(s, 10) - 1));
  }
  return {
    report: {
      id, given: names, iterations: body.fit.iterations, seconds: +seconds.toFixed(2), mass_kg: body.mass_kg,
      tape: Object.fromEntries(Object.entries(body.fit.tape).map(([k, t]) =>
        [k, { target_mm: t.target_mm, body_mm: t.body_mm, residual_mm: +t.residual_mm.toFixed(2), sigma_mm: t.sigma_mm, effective_sigma_mm: t.effective_sigma_mm }])),
      readings_mm: body.readings_mm,
      model_fit: (body.model_fit ?? []).map(m => ({ name: m.name, value_mm: m.value_mm, sigma_mm: m.sigma_mm, provenance: m.provenance })),
      phenotype: body.phenotype, local_changes: Object.keys(body.local_changes ?? {}).length,
      tape_status: body.tape_evaluation?.status, pose: body.pose,
    },
    vertices: v, faces: f,
  };
}

const stages = [];
let names = [];
for (const s of STAGES) {
  names = [...names, ...s.adds];
  const r = fit(s.id, names, true);
  stages.push({ ...s, ...r });
  console.log(`${s.id}: ${names.length} given, ${r.report.iterations} iterations, ${r.report.seconds} s, ${r.report.mass_kg} kg, ` +
    `largest |residual| ${Math.max(...Object.values(r.report.tape).map(t => Math.abs(t.residual_mm))).toFixed(1)} mm`);
}
if (names.length !== 21) throw new Error(`the stages give ${names.length} measurements, not 21`);
const asChart = fit("chart", names, false);
console.log(`chart sigma: largest |residual| ${Math.max(...Object.values(asChart.report.tape).map(t => Math.abs(t.residual_mm))).toFixed(1)} mm`);

// Every stage must share one triangle list (the same body model, the same skin).
const faces = stages[0].faces;
for (const s of [...stages, asChart]) {
  if (s.faces.length !== faces.length || s.faces.some((x, i) => x !== faces[i])) throw new Error(`${s.report?.id ?? s.id}: different triangles`);
}
const nv = stages[0].vertices.length / 3;
if (nv > 65535) throw new Error(`${nv} vertices do not fit u16 indices`);
// One i16 grid for every stage: 0.05 mm steps would need 40 m of range; the bodies span under 1.2 m, so a grid of
// (span / 65000) is finer than 0.02 mm.
const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
for (const s of stages) for (let i = 0; i < s.vertices.length; i++) { lo[i % 3] = Math.min(lo[i % 3], s.vertices[i]); hi[i % 3] = Math.max(hi[i % 3], s.vertices[i]); }
const step = Math.max(...hi.map((h, k) => h - lo[k])) / 65000;
const centre = lo.map((l, k) => (l + hi[k]) / 2);
const facesBytes = Buffer.from(new Uint16Array(faces).buffer);
const bodies = stages.map(s => Buffer.from(Int16Array.from(s.vertices, (x, i) => Math.round((x - centre[i % 3]) / step)).buffer));
const packed = Buffer.concat([facesBytes, ...bodies]);

const chartRows = Object.fromEntries(names.map(n => {
  const c = chart.fused[n];
  return [n, { value_mm: c.value_mm, sigma_mm: c.sigma_mm, provenance: c.primary_provenance, source: c.sources?.[0]?.method ?? null, definition: c.sources?.[0]?.definition_id ?? null }];
}));
const doc = {
  schema: "ftx-showcase-fitting/1",
  made: { engine_commit: engineCommit, ftx: createHash("sha256").update(readFileSync(ftx)).digest("hex").slice(0, 16), body_model: "anny 0.6.1",
    fixture: `${FIXTURE}#${CASE}`, command: "ftx body --measurements M.json --out DIR --model MODEL.ftxbody --json" },
  wearer: { label: chart.wearer.label, age_months: chart.wearer.age_months, stature_mm: chart.wearer.stature_mm },
  chart: chartRows,
  mesh: { vertices: nv, triangles: faces.length / 3, centre, step, faces_offset: 0, faces_bytes: facesBytes.length,
    bodies: stages.map((s, i) => ({ id: s.id, offset: facesBytes.length + bodies.slice(0, i).reduce((a, b) => a + b.length, 0), bytes: bodies[i].length })),
    sha256: createHash("sha256").update(packed).digest("hex") },
  stages: stages.map(s => ({ label: s.label, adds: s.adds, ...s.report })),
  as_chart: asChart.report,
};
mkdirSync(out, { recursive: true });
writeFileSync(join(out, "fit.json"), JSON.stringify(doc));
writeFileSync(join(out, "bodies.bin.gz"), gzipSync(packed, { level: 9 }));
console.log(`fit.json ${(JSON.stringify(doc).length / 1024).toFixed(0)} KB, bodies.bin.gz ${(gzipSync(packed, { level: 9 }).length / 1024).toFixed(0)} KB (${nv} vertices, ${faces.length / 3} triangles)`);
