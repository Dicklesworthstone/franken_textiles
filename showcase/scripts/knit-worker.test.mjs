import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import vm from "node:vm";

const source = readFileSync(new URL("../public/knitting/worker.js", import.meta.url), "utf8")
  .replace('import init, * as ftx from "/workbench/pkg/ftx_wasm.js";', "");
const envelope = result => JSON.stringify({ ok: true, result });
function worker(inspect, outline, exported, surface) {
  const messages = [], calls = [];
  const ftx = {
    wasm_interface_stamp: () => "test-stamp",
    knit_outline_json: outline ?? (() => envelope({ pattern_json: "original bytes", fidelity: {}, metadata: {}, stitch_count: 1 })),
    knit_export_json: request => { calls.push(JSON.parse(request)); return exported ? exported(request) : envelope({ vm_report: { op_count: 8 }, archive_base64: "archive" }); },
  };
  if (inspect) ftx.knit_inspect_json = request => { calls.push(JSON.parse(request)); return inspect(request); };
  if (surface) ftx.knit_surface_json = request => { calls.push(JSON.parse(request)); return surface(request); };
  const context = { init: async () => {}, ftx, self: {}, postMessage: message => messages.push(message) };
  vm.runInNewContext(source, context);
  const run = async (type, payload) => {
    await context.self.onmessage({ data: { request: 7, type, payload } });
    return JSON.parse(JSON.stringify(messages.at(-1)));
  };
  return { run, calls };
}

test("inspection forwards original document bytes and canonical report without recomputing estimates", async () => {
  const report = { pattern_sha256: "identity", yarn_bom: { total_with_waste_m: 12.75 }, machine_compatibility: [] };
  const w = worker(() => envelope({ report }));
  const payload = { pattern_json: ' {"unchanged": 1.0000000000001} ', options: { machines: ["hand-knit"], waste_factor_pct: 15 } };
  const reply = await w.run("inspect", payload);
  assert.deepEqual(w.calls, [payload]);
  assert.deepEqual(reply, { type: "result", request: 7, result: { report } });
});

test("older staged engines retain outline and export when inspection is unavailable", async () => {
  const w = worker();
  const unavailable = await w.run("inspect", { pattern_json: "source", options: {} });
  assert.equal(unavailable.type, "refusal");
  assert.match(unavailable.message, /does not include yarn inspection/);
  assert.equal((await w.run("machine", { pattern_json: "source" })).type, "result");
  const pieces = await w.run("pieces", { front: {} });
  assert.equal(pieces.result.front.pattern_json, "original bytes");
});

test("inspection preserves a structured engine refusal", async () => {
  const w = worker(() => JSON.stringify({ ok: false, refusal: { code: "OutOfRange", message: "invalid allowance" } }));
  const reply = await w.run("inspect", { pattern_json: "source", options: {} });
  assert.equal(reply.type, "refusal");
  assert.equal(reply.code, "OutOfRange");
  assert.equal(reply.message, "invalid allowance");
});

test("outline worker retains the exact painted document and native float report", async () => {
  const texture = { kind: "stranded_fair_isle", motif_rows: [".#", "#."] };
  const report = { texture_name: "stranded_fair_isle", max_float_mm: 22, float_warnings: [{ course: 4, span_mm: 22 }] };
  let request;
  const w = worker(undefined, raw => {
    request = JSON.parse(raw);
    return envelope({ pattern_json: ' {"painted":1.0000000000001} ', fidelity: {}, metadata: {}, stitch_count: 16, texture_report: report });
  });
  const payload = { panel: { outline_mm: [[0, 0], [30, 0], [0, 30]] }, texture };
  const reply = await w.run("outline", payload);
  assert.deepEqual(request, payload);
  assert.deepEqual(reply.result.texture_report, report);
  assert.equal(reply.result.pattern_json, ' {"painted":1.0000000000001} ');
});

test("machine export forwards the selected target and original bytes, including partial backend refusal", async () => {
  const refusal = { code: "UnsupportedOperation", message: "Backend cannot encode this transfer." };
  const w = worker(undefined, undefined, () => envelope({ vm_report: { op_count: 8 }, archive_base64: "review-archive",
    machine: "brother-kh930-ayab", pattern_sha256: "exact-source", backend_export_refusal: refusal, files: [{ name: "program.k" }] }));
  const payload = { machine: "brother-kh930-ayab", pattern_json: ' {"value":1.0000000000001} ' };
  const reply = await w.run("machine", payload);
  assert.deepEqual(w.calls, [payload]);
  assert.deepEqual(reply.result.backend_export_refusal, refusal);
  assert.equal(reply.result.pattern_sha256, "exact-source");
  assert.equal(reply.result.machine, payload.machine);
  assert.equal(reply.result.archive_base64, "review-archive");
});

test("production refusal does not retry another machine or manufacture qualification", async () => {
  const w = worker(undefined, undefined, () => JSON.stringify({ ok: false,
    refusal: { code: "UnqualifiedProcess", message: "A washed swatch qualification is required." } }));
  const reply = await w.run("machine", { machine: "kniterate-7e", pattern_json: "source" });
  assert.equal(reply.code, "UnqualifiedProcess");
  assert.deepEqual(w.calls, [{ machine: "kniterate-7e", pattern_json: "source" }]);
  const legacy = worker();
  await legacy.run("machine", { pattern_json: "source" });
  assert.equal(legacy.calls[0].machine, "hand-knit");
});

test("surface worker forwards original stitch document bytes and preserves refusals", async () => {
  const mesh = { schema: "ftx-knit-surface/1", topology: "panel", vertex_count: 4, triangle_count: 2, boundary_loop_count: 1, area_m2: 0.001 };
  const w = worker(undefined, undefined, undefined, () => envelope(mesh));
  const payload = { pattern_json: ' {"unchanged": 1.0000000000001} ' };
  const reply = await w.run("surface", payload);
  assert.deepEqual(w.calls, [payload]);
  assert.deepEqual(reply, { type: "result", request: 7, result: mesh });

  const refused = worker(undefined, undefined, undefined, () => JSON.stringify({
    ok: false, refusal: { code: "UnqualifiedProcess", message: "anchored short rows require their own cells" },
  }));
  const err = await refused.run("surface", payload);
  assert.equal(err.type, "refusal");
  assert.equal(err.code, "UnqualifiedProcess");
  assert.match(err.message, /short rows/);

  const legacy = worker();
  const missing = await legacy.run("surface", payload);
  assert.equal(missing.type, "refusal");
  assert.match(missing.message, /3D knit surface/);
});
