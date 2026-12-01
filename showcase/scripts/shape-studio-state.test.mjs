// Actual React effects with controlled engine replies: no WASM or browser is needed for request ownership.
// Run: node --test showcase/scripts/shape-studio-state.test.mjs
import assert from "node:assert/strict";
import { readFileSync, existsSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import React from "react";
import { act, create } from "react-test-renderer";
import ts from "typescript";

globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const require = createRequire(import.meta.url);
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const baked = JSON.parse(readFileSync(resolve(root, "public/exhibits/knit/shape.json"), "utf8"));

async function mount(t) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const pending = [], published = [], programs = [];
  let invalidations = 0;
  const engine = {
    engineState: () => "ready",
    onEngineState: () => () => {},
    latest: () => (type, payload) => new Promise(resolve => pending.push({ type, payload, resolve })),
  };
  const cache = new Map();
  function load(file) {
    if (cache.has(file)) return cache.get(file).exports;
    const mod = { exports: {} };
    cache.set(file, mod);
    const code = ts.transpileModule(readFileSync(file, "utf8"), {
      fileName: file, compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 },
    }).outputText;
    const localRequire = id => {
      if (id === "../site/workerEngine") return { createWorkerEngine: () => engine };
      if (id === "./engine") return { readArchive: async () => ";!knitout-2\n" };
      if (!id.startsWith(".")) return require(id);
      const path = resolve(dirname(file), id);
      if (path.endsWith(".mjs")) return require(path);
      const found = [path, `${path}.ts`, `${path}.tsx`].find(existsSync);
      assert.ok(found, `unresolved source import ${id}`);
      return load(found);
    };
    new Function("require", "module", "exports", code)(localRequire, mod, mod.exports);
    return mod.exports;
  }
  const Studio = load(resolve(root, "components/knit/ShapeStudio.tsx")).default;
  let view;
  await act(async () => { view = create(React.createElement(Studio, {
    baked, onKnit: value => published.push(value), onProgram: value => programs.push(value),
    onInvalidate: () => { invalidations++; }, onWatch: () => {},
  })); });
  t.after(async () => { await act(async () => view.unmount()); t.mock.timers.reset(); });
  const stage = () => view.root.findByProps({ className: "ks-studio" });
  const edit = async () => act(async () => {
    const input = view.root.findAllByType("input").find(n => n.props["aria-label"] === "Hem width");
    input.props.onChange({ target: { value: Number(input.props.value) + 5 } });
  });
  const tick = async ms => act(async () => { t.mock.timers.tick(ms); });
  const next = type => {
    const index = pending.findIndex(p => p.type === type);
    assert.ok(index >= 0, `expected ${type} request`);
    return pending.splice(index, 1)[0];
  };
  const answer = async (job, reply) => act(async () => job.resolve(reply));
  const shapeReply = () => ({ ok: true, ms: 2, result: {
    fidelity: baked.result.fidelity, stitch_count: 1,
    pattern_json: JSON.stringify({ stitches: [{ id: 0, course: 1, wale: 0, bed: "front", kind: "knit" }], metadata: {} }),
  } });
  const noOldResult = () => {
    assert.equal(stage().props["data-stitches"], undefined);
    assert.equal(view.root.findAllByProps({ className: "ks-download" }).length, 0);
    assert.equal(view.root.findAllByProps({ className: "ks-watch" }).length, 0);
    assert.equal(view.root.findByProps({ className: "ks-machine" }).props["data-state"], "idle");
  };
  const number = async (label, value) => act(async () => {
    view.root.findAllByType("input").find(n => n.props["aria-label"] === label).props.onChange({ target: { valueAsNumber: value } });
  });
  return { view, stage, edit, number, tick, next, answer, shapeReply, noOldResult, published, programs, pending, invalidations: () => invalidations };
}

test("same-preset edits immediately remove the old graph, approval and watch action", async t => {
  const s = await mount(t);
  assert.equal(s.stage().props["data-outcome"], "precomputed");
  await s.edit();
  s.noOldResult();
  assert.equal(s.stage().props["data-outcome"], "pending");
  assert.equal(s.invalidations(), 1);
});

test("late outline replies cannot replace a newer edit", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90);
  const old = s.next("outline");
  await s.edit(); await s.tick(90);
  const latest = s.next("outline");
  await s.answer(old, s.shapeReply());
  s.noOldResult();
  assert.equal(s.published.length, 0);
  await s.answer(latest, s.shapeReply());
  assert.equal(s.stage().props["data-outcome"], "knitted");
  assert.equal(s.published.length, 1);
});

test("late machine replies never expose an earlier shape's archive or program", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90); await s.answer(s.next("outline"), s.shapeReply());
  await s.tick(700);
  const oldMachine = s.next("machine");
  await s.edit();
  s.noOldResult();
  await s.answer(oldMachine, { ok: true, ms: 1, result: { vm: baked.vm, archive_base64: "old-archive" } });
  s.noOldResult();
  assert.equal(s.programs.length, 0);
});

test("a completed archive disappears before the next outline debounce", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90); await s.answer(s.next("outline"), s.shapeReply());
  await s.tick(700);
  await s.answer(s.next("machine"), { ok: true, ms: 1, result: { vm: baked.vm, archive_base64: "checked-archive" } });
  assert.equal(s.view.root.findAllByProps({ className: "ks-download" }).length, 1);
  await s.edit();
  s.noOldResult();
});

test("engine failure after editing reports refusal without retaining the baked result", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90);
  await s.answer(s.next("outline"), { ok: false, code: "engine_unavailable", message: "worker stopped", ms: 0 });
  s.noOldResult();
  assert.equal(s.stage().props["data-outcome"], "refused");
});

test("a late chart fetch cannot install another preset's handles", async t => {
  const s = await mount(t);
  let resolveFetch;
  t.mock.method(globalThis, "fetch", () => new Promise(resolve => { resolveFetch = resolve; }));
  await act(async () => { s.view.root.findAllByType("button").find(n => n.props.onClick?.name === "fillFromChild").props.onClick(); });
  await act(async () => { s.view.root.findByProps({ className: "ks-free" }).props.onClick(); });
  await act(async () => { resolveFetch({ ok: true, json: async () => ({ chart: {} }) }); });
  assert.equal(s.stage().props["data-preset"], "free");
  s.noOldResult();
});

test("user gauge re-knits identical outline coordinates and retains the yarn label", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90);
  const original = s.next("outline");
  await s.answer(original, s.shapeReply());
  await s.number("Stitches per 10 cm", 44);
  s.noOldResult();
  await s.tick(90);
  const changed = s.next("outline");
  assert.deepEqual(changed.payload.panel.outline_mm, original.payload.panel.outline_mm);
  assert.equal(changed.payload.gauge.wales_per_100mm, 44);
  assert.equal(changed.payload.panel.yarn_id, "studio-yarn");
  await s.number("Metres per skein", 125); await s.tick(90);
  assert.equal(s.next("outline").payload.gauge.yarn_tex, 400);
});

test("invalid gauge and yarn inputs hide old results and do not call the worker", async t => {
  const s = await mount(t);
  for (const [label, value] of [["Stitches per 10 cm", 0], ["Rows per 10 cm", NaN], ["Metres per skein", -5], ["Extra yarn allowance (%)", 101]]) {
    await s.number(label, value); await s.tick(100);
    s.noOldResult();
    assert.equal(s.stage().props["data-outcome"], "refused");
    assert.equal(s.pending.length, 0);
  }
});

const inspectionReport = {
  pattern_sha256: "source-document", total_stitches: 1,
  yarn_bom: { total_yarn_m: 123.4, total_with_waste_m: 135.74, total_weight_g: 27.148, total_skeins: 2,
    waste_factor_pct: 10, entries: [{ carrier_id: "1", yarn_id: "studio-yarn", estimate_basis: "yarn_runs" }] },
  machine_compatibility: [{ machine_id: "hand-knit-4.0mm", backend_kind: "hand_knit_chart", machine_name: "Hand knitting",
    blockers: ["Needle pitch differs from source."], advisories: ["Carriage kinematics do not estimate human hand-knitting time."] }],
};

test("inspection uses the accepted document and yarn label, and shows canonical availability", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90);
  const reply = s.shapeReply();
  await s.answer(s.next("outline"), reply);
  await s.tick(700);
  const inspect = s.next("inspect");
  assert.equal(inspect.payload.pattern_json, reply.result.pattern_json);
  assert.deepEqual(inspect.payload.options, {
    skein_length_m: 250, skein_weight_g: 50, waste_factor_pct: 10, machines: ["hand-knit"],
  });
  await s.answer(inspect, { ok: true, ms: 1, result: { report: inspectionReport } });
  const estimate = s.view.root.findByProps({ className: "ks-verdict ks-yarn-estimate" });
  assert.equal(estimate.props["data-pattern"], "source-document");
  const rendered = JSON.stringify(s.view.toJSON());
  assert.match(rendered, /135.7 m/);
  assert.match(rendered, /Needle pitch differs from source/);
  assert.match(rendered, /Carriage kinematics do not estimate human hand-knitting time/);
  assert.match(rendered, /Unavailable/);
  await s.number("Extra yarn allowance (%)", 20);
  assert.equal(s.view.root.findAllByProps({ className: "ks-verdict ks-yarn-estimate" }).length, 0);
});

test("late inspection cannot publish estimates for an earlier gauge", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90);
  await s.answer(s.next("outline"), s.shapeReply()); await s.tick(700);
  const old = s.next("inspect");
  await s.number("Rows per 10 cm", 40);
  await s.answer(old, { ok: true, ms: 1, result: { report: inspectionReport } });
  assert.equal(s.view.root.findAllByProps({ className: "ks-verdict ks-yarn-estimate" }).length, 0);
  s.noOldResult();
});
