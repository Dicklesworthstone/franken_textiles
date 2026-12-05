// Run with node --test after staging web/pkg. FTX_WASM_PKG selects another built
// package; FTX_STUDIO_ENGINE_JS and FTX_STUDIO_ENGINE_WASM accept explicit files.
// These checks execute actual WASM; they do not establish physical knitting or fit.
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import test from "node:test";
import ts from "typescript";
import { traceSilhouette } from "../components/knit/silhouette.mjs";
import { encodeShapeSession, decodeShapeSession } from "../components/knit/shapeSession.mjs";

const root = fileURLToPath(new URL("../..", import.meta.url));
const pkg = resolve(process.env.FTX_WASM_PKG || resolve(root, "web/pkg"));
const jsPath = resolve(process.env.FTX_STUDIO_ENGINE_JS || resolve(pkg, "ftx_wasm.js"));
const wasmPath = resolve(process.env.FTX_STUDIO_ENGINE_WASM || resolve(pkg, "ftx_wasm_bg.wasm"));
assert.ok(existsSync(jsPath) && existsSync(wasmPath), "Build web/pkg or supply FTX_STUDIO_ENGINE_JS and FTX_STUDIO_ENGINE_WASM.");
const ftx = await import(pathToFileURL(jsPath).href);
ftx.initSync({ module: readFileSync(wasmPath) });
assert.equal(typeof ftx.knit_outline_json, "function", "Rebuild the engine with outline drafting.");

// Execute the actual preset geometry and request builder. Their imported sewing
// pattern helpers are unused here; there is no substitute drafter or WASM mock.
const source = {};
for (const file of ["shapes", "requests"]) {
  const exports = {};
  const code = ts.transpileModule(readFileSync(resolve(root, "showcase/components/knit", file + ".ts"), "utf8"), {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  new Function("exports", "require", code)(exports, id => {
    assert.ok(["../alter/operations", "./knitData"].includes(id), "Unexpected preset dependency: " + id);
    return {};
  });
  source[file] = exports;
}
const { PRESETS, startHandles, outlineRequest, compactStitches, worstEdgeMidpointMm } = source.shapes;
const gauge = { ...source.requests.PREVIEW_GAUGE };
const yarn = { skein_length_m: 250, skein_weight_g: 50, waste_factor_pct: 10 };
const rectangle = [[0, 0], [100, 0], [100, 200], [0, 200]];
const draft = request => {
  const reply = JSON.parse(ftx.knit_outline_json(JSON.stringify(request)));
  assert.equal(reply.ok, true, JSON.stringify(reply.refusal));
  assert.equal(reply.result.fit_claimed, false);
  assert.equal(reply.result.hardware_execution_authorized, false);
  assert.ok(reply.result.fidelity.max_edge_error_mm <= reply.result.fidelity.tolerance_mm);
  return reply.result;
};

test("doubling stitch gauge doubles rectangle stitches while retaining its outline", t => {
  t.diagnostic("Compiled engine interface: " + ftx.wasm_interface_stamp());
  const original = outlineRequest(rectangle, 0, "gauge_rectangle", gauge, "studio-yarn");
  const finer = outlineRequest(rectangle, 0, "gauge_rectangle", { ...gauge, wales_per_100mm: 2 * gauge.wales_per_100mm }, "studio-yarn");
  assert.deepEqual(finer.panel.outline_mm, original.panel.outline_mm);
  const a = draft(original), b = draft(finer);
  assert.equal(b.stitch_count, 2 * a.stitch_count);
  assert.equal(b.fidelity.max_wales, 2 * a.fidelity.max_wales);
  assert.equal(b.fidelity.formed_courses, a.fidelity.formed_courses);
  assert.equal(b.fidelity.wale_pitch_mm, a.fidelity.wale_pitch_mm / 2);
  for (const result of [a, b]) assert.ok(result.fidelity.area_overlap >= 0.95);
});

test("a local synthetic silhouette traces and knits with at least 95 percent overlap", () => {
  const width = 64, height = 64;
  const data = new Uint8ClampedArray(width * height * 4).fill(255);
  for (let y = 8; y < 56; y++) for (let x = 20; x < 44; x++) {
    const i = 4 * (y * width + x);
    data[i] = data[i + 1] = data[i + 2] = 0;
  }
  const traced = traceSilhouette({ width, height, data }, 200, { foreground: "dark" });
  assert.ok(traced.report.overlap >= 0.95);
  const knitted = draft(outlineRequest(traced.outlineMm, 0, "traced_rectangle", gauge, "studio-yarn"));
  assert.ok(knitted.fidelity.area_overlap >= 0.95);
});

test("preset and free drawing links reopen the same engine request and stitch graph", () => {
  const preset = PRESETS.find(p => p.id === "scoop");
  assert.ok(preset, "The studio's sweater-front preset must exist.");
  const requestFor = state => {
    const p = PRESETS.find(candidate => candidate.id === state.preset);
    return outlineRequest(p ? p.outline(state.handles) : state.outline, p?.rib ?? 0,
      "shape_" + state.preset, state.gauge, "studio-yarn");
  };
  for (const geometry of [
    { preset: preset.id, handles: startHandles(preset) },
    { preset: "free", outline: rectangle },
  ]) {
    const state = { v: 1, ...geometry, gauge, yarn };
    const restored = decodeShapeSession(encodeShapeSession(state, PRESETS), PRESETS);
    assert.deepEqual(restored, state);
    const before = requestFor(state), after = requestFor(restored);
    assert.deepEqual(after, before);
    const a = draft(before), b = draft(after);
    assert.equal(b.stitch_count, a.stitch_count);
    assert.equal(b.pattern_json, a.pattern_json);
    assert.deepEqual(b.fidelity, a.fidelity);
  }
});

test("compactStitches classifies hand-knit purls, split increases, trimmed held ids, and plated carriers", () => {
  const syntheticDoc = JSON.stringify({
    metadata: { held_neck_stitch_ids: " 4 , 99 " },
    stitches: [
      { id: 1, course: 0, wale: 0, bed: "front", kind: "cast_on", yarn_id: "main", carrier_ids: ["1"] },
      { id: 2, course: 1, wale: 0, bed: "front", kind: "purl", yarn_id: "main", carrier_ids: ["1"] },
      { id: 3, course: 1, wale: 1, bed: "front", kind: "split", yarn_id: "main", carrier_ids: ["1"] },
      { id: 4, course: 2, wale: 0, bed: "front", kind: "knit", yarn_id: "main", carrier_ids: ["1"] },
      { id: 5, course: 2, wale: 1, bed: "front", kind: "knit", yarn_id: "main", carrier_ids: ["1", "2"] },
      { id: 6, course: 2, wale: 2, bed: "front", kind: "knit", yarn_id: "contrast", carrier_ids: ["2"] },
    ],
  });
  assert.deepEqual(compactStitches(syntheticDoc), [
    [0, 0, 3],
    [1, 0, 1],
    [1, 1, 4],
    [2, 0, 5],
    [2, 1, 0, 1],
    [2, 2, 0, 1],
  ]);
});

test("worstEdgeMidpointMm locates asymmetric right and neckline lags and handles empty rows", () => {
  assert.equal(worstEdgeMidpointMm({ knitted_mm: [], target_mm: [] }), null);
  // Symmetric lag keeps the left-edge midpoint on ties.
  assert.equal(
    worstEdgeMidpointMm({ knitted_mm: [[-50, 50]], target_mm: [[-56, 56]] }),
    -53,
  );
  // Asymmetric right-edge lag must mark the right edge, not the zero-error left edge.
  assert.equal(
    worstEdgeMidpointMm({ knitted_mm: [[-50, 40]], target_mm: [[-50, 54]] }),
    47,
  );
  // Split-shoulder neckline inner edge lag on second span.
  assert.equal(
    worstEdgeMidpointMm({
      knitted_mm: [[-60, -20], [26, 60]],
      target_mm: [[-60, -20], [16, 60]],
    }),
    21,
  );
});

test("knit.css paints contrast and float legend swatches via visible border-top rules", () => {
  const css = readFileSync(resolve(root, "showcase/components/knit/knit.css"), "utf8");
  assert.match(css, /\.ks-key\[data-k=contrast\]::before\{[^}]*border-top:/);
  assert.match(css, /\.ks-key\[data-k=float\]::before\{[^}]*border-top:/);
});
