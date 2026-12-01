// Precomputes the knitting page's first view with the staged engine (public/workbench/pkg), so the page
// shows the engine's own results before the reader's tab has loaded it. Every request here is one the
// page itself sends; the page re-runs them live when the reader changes anything.
//
//   bun scripts/bake-knit-exhibits.ts            (from showcase/)
//
// Writes public/exhibits/knit/{panel,program,swatches,pullover,dye}.json, one per chapter, each stamped with
// the engine it came from. Rerun it whenever the staged engine changes.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { inflateRawSync } from "node:zlib";
import { compactPiece, countKinds, dyeView, motifPixels, seamViews, zipEntries } from "../components/knit/knitData";
import { DEFAULT_PANEL, DEFAULT_PULLOVER, DEFAULT_SWATCH, DYE_DEFAULTS, PREVIEW_GAUGE, panelRequest, pulloverRequest, swatchRequest, dyeRequest } from "../components/knit/requests";
import { compactStitches, outlineRequest, pieceOutline, presetOf, startHandles } from "../components/knit/shapes";
import type { Piece } from "../components/alter/operations";

const here = new URL("..", import.meta.url);
const pkg = new URL("public/workbench/pkg/", here);
const wasmBytes = readFileSync(new URL("ftx_wasm_bg.wasm", pkg));
const ftx = await import(new URL("ftx_wasm.js", pkg).href);
await ftx.default({ module_or_path: wasmBytes });

type Env = { ok: true; result: any } | { ok: false; refusal: { code: string; message: string } };
const call = (fn: (s: string) => string, payload: unknown): Env => JSON.parse(fn(JSON.stringify(payload)));
const must = (label: string, env: Env) => {
  if (!env.ok) throw new Error(`${label} refused: ${env.refusal.code}: ${env.refusal.message}`);
  return env.result;
};
const refusal = (env: Env) => (env.ok ? null : { code: env.refusal.code, message: env.refusal.message });

// 1. The shaped front panel the page opens with.
const panel = must("panel", call(ftx.knit_panel_preview_json, panelRequest(DEFAULT_PANEL)));
const piece = compactPiece(panel.pattern_json);

// 2. Its Knitout program, as the engine's virtual V-bed verified it (hand-knit export needs no swatch).
const handExport = must("panel export", call(ftx.knit_export_json, { machine: "hand-knit", pattern_json: panel.pattern_json }));
const files = new Map(zipEntries(Buffer.from(handExport.archive_base64, "base64")).map(e =>
  [e.name, e.method === 8 ? inflateRawSync(e.data) : Buffer.from(e.data)]));
const panelKnitout = files.get("program.k")!.toString("utf8");

// 3. The same calibration swatch for every machine family the engine writes for.
const machines = ["kniterate-7e", "generic-vbed-12e", "brother-kh930-ayab", "hand-knit", "shima-seiki-12e-handoff"];
const swatches: Record<string, unknown> = {};
for (const machine of machines) {
  const env = call(ftx.knit_swatch_json, swatchRequest({ ...DEFAULT_SWATCH, machine }));
  // The machine chapter replays the Kniterate swatch, so it must exist; any other machine's refusal is shown
  // on its tab in the engine's words.
  if (machine === "kniterate-7e") must("kniterate swatch", env);
  if (!env.ok) { swatches[machine] = { refusal: refusal(env) }; continue; }
  const r = env.result;
  swatches[machine] = {
    knitout: r.knitout_text,
    kc: r.kc_text ?? null,
    kcodeCheck: r.kcode_verification ? { passes: r.kcode_verification.pass_count, needleOps: r.kcode_verification.needle_operation_count } : null,
    ayabPng: r.ayab_png_base64 ?? null,
    ayabChecklist: r.ayab_checklist ?? null,
    chartSvg: machine === "hand-knit" ? r.chart_svg : null,
    instructions: r.instructions_text,
    checks: r.cert?.checks_passed ?? [],
    limitations: r.cert?.limitations ?? [],
    handoff: r.vendor_handoff_manifest ?? null,
    backendRefusal: r.backend_export_refusal ?? null,
    piece: machine === "kniterate-7e" ? compactPiece(r.pattern_json) : undefined,
  };
}

// 4. The four-piece pullover, each piece compacted, with the seams the engine checked.
const pullover = must("pullover", call(ftx.knit_pullover_json, pulloverRequest(DEFAULT_PULLOVER)));
const pfiles = new Map(zipEntries(Buffer.from(pullover.archive_base64, "base64")).map(e =>
  [e.name, e.method === 8 ? inflateRawSync(e.data) : Buffer.from(e.data)]));
const pieceNames = ["back", "front", "left_sleeve", "right_sleeve"];
const pieceDocs = Object.fromEntries(pieceNames.map(name => [name, pfiles.get(`${name}/pattern.knit.json`)!.toString("utf8")]));
const pieces = Object.fromEntries(pieceNames.map(name => [name, compactPiece(pieceDocs[name])]));
const assembly = JSON.parse(pfiles.get("assembly.json")!.toString("utf8"));
const seams = seamViews(pieceDocs, assembly.seams);

// 5. Yarn dyeing: each motif knitted as a tube and flat, at the page's default drift.
const dye: Record<string, unknown> = {};
for (const motif of ["stripes", "ombre", "checks", "heart"] as const) {
  for (const circular of [true, false]) {
    const target = motifPixels(motif, DYE_DEFAULTS.rows, DYE_DEFAULTS.cols);
    const env = call(ftx.dye_optimize_json, dyeRequest({ ...DYE_DEFAULTS, motif, circular }, target));
    dye[`${motif}-${circular ? "tube" : "flat"}`] = env.ok ? dyeView(env.result, target) : { refusal: refusal(env), target };
  }
}

// 6. Refusals the page quotes in the engine's own words.
const refusals = {
  drawstring: refusal(call(ftx.knit_panel_preview_json, panelRequest({ ...DEFAULT_PANEL, age: "infant_under3", drawstring: true }))),
  swatchWide: refusal(call(ftx.knit_swatch_json, swatchRequest({ ...DEFAULT_SWATCH, needles: 120 }))),
  unwashed: refusal(call(ftx.knit_export_json, { machine: "kniterate-7e", pattern_json: panel.pattern_json })),
};

// 2. The shape studio's opening shape, knitted from its outline, and its run on the hand-knitting machine model.
const opening = presetOf("scoop");
const shapeRaw = must("shape", call(ftx.knit_outline_json, outlineRequest(opening.outline(startHandles(opening)), opening.rib, `shape_${opening.id}`, PREVIEW_GAUGE)));
const shapeVm = must("shape on the machine model", call(ftx.knit_export_json, { machine: "hand-knit", pattern_json: shapeRaw.pattern_json })).vm_report;
const shapeResult = { fidelity: shapeRaw.fidelity, stitches: compactStitches(shapeRaw.pattern_json), count: shapeRaw.stitch_count };
console.log(`shape ${opening.id}: ${shapeRaw.stitch_count} stitches, worst edge ${shapeRaw.fidelity.max_edge_error_mm.toFixed(2)} mm, overlap ${(shapeRaw.fidelity.area_overlap * 100).toFixed(1)}%, vm ${shapeVm.op_count} ops`);

// 2b. The bolero the altering page drafts for the 92 cm reference child, each piece knitted from its outline.
const { draft: draftBolero } = await import("../public/altering/steps.js");
const bolero = draftBolero(ftx);
const boleroPieces = bolero.pieces.map((p: Piece) => {
  const outline = pieceOutline(p).map(([x, y]) => [Math.round(x * 100) / 100, Math.round(y * 100) / 100]);
  const env = call(ftx.knit_outline_json, outlineRequest(outline as [number, number][], 0, `bolero_${p.id}`, PREVIEW_GAUGE));
  if (!env.ok) {
    console.log(`bolero ${p.id}: refused: ${env.refusal.message}`);
    return { id: p.id, name: p.name, outline, refusal: env.refusal };
  }
  const vm = call(ftx.knit_export_json, { machine: "hand-knit", pattern_json: env.result.pattern_json });
  const f = env.result.fidelity;
  console.log(`bolero ${p.id}: ${env.result.stitch_count} stitches, worst ${f.max_edge_error_mm.toFixed(2)} mm, overlap ${(f.area_overlap * 100).toFixed(1)}%, held ${f.held_loops}/${f.held_courses}, vm ${vm.ok ? vm.result.vm_report.op_count : "refused: " + vm.refusal.message}`);
  return { id: p.id, name: p.name, outline,
    result: { fidelity: f, stitches: compactStitches(env.result.pattern_json), count: env.result.stitch_count },
    vm: vm.ok ? { op_count: vm.result.vm_report.op_count, checks_passed: vm.result.vm_report.checks_passed } : null,
    vmRefusal: vm.ok ? null : vm.refusal };
});

// One file per chapter, so each loads only when the reader reaches it.
const engine = { stamp: ftx.wasm_interface_stamp(), wasm_sha256: createHash("sha256").update(wasmBytes).digest("hex") };
const chapters = {
  panel: { request: DEFAULT_PANEL, piece, kinds: countKinds(piece), metadata: panel.metadata, stitches: panel.stitch_count, instructions: panel.instructions_text, refusals },
  program: { knitout: panelKnitout, vm: handExport.vm_report },
  shape: { preset: opening.id, result: shapeResult, vm: { op_count: shapeVm.op_count, checks_passed: shapeVm.checks_passed },
    bolero: { wearer: "the 92 cm reference child", pieces: boleroPieces } },
  swatches: { request: DEFAULT_SWATCH, machines: swatches },
  pullover: { request: DEFAULT_PULLOVER, pieces, seams, residuals: pullover.residuals_mm, seamCount: pullover.seam_count, assembly: pullover.assembly },
  dye: { request: DYE_DEFAULTS, results: dye },
};
const dir = new URL("public/exhibits/knit/", here);
mkdirSync(dir, { recursive: true });
for (const [name, body] of Object.entries(chapters)) {
  const text = JSON.stringify({ schema: "ftx-showcase-knitting/1", engine, ...body });
  writeFileSync(new URL(`${name}.json`, dir), text);
  console.log(`${name}.json ${(text.length / 1024).toFixed(0)} KB`);
}
console.log(`${engine.stamp} · panel ${panel.stitch_count} stitches · program ${handExport.vm_report.op_count} ops`);
console.log("seams", seams.map(s => `${s.a.piece}:${s.a.mm}/${s.b.piece}:${s.b.mm}`).join(" "));
for (const [k, v] of Object.entries(dye)) console.log("dye", k, (v as any).refusal ? `refused: ${(v as any).refusal.message}` : `p95 ${(v as any).p95.toFixed(1)} flags ${(v as any).flags}`);
for (const [k, v] of Object.entries(swatches)) console.log("swatch", k, (v as any).refusal ? `refused ${(v as any).refusal.message}` : `checks ${(v as any).checks.length} backend ${JSON.stringify((v as any).backendRefusal)?.slice(0, 160)}`);
console.log("refusals", JSON.stringify(refusals));
