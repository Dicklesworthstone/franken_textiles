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
import { decodeShapeSession, encodeShapeSession } from "../components/knit/shapeSession.mjs";

globalThis.IS_REACT_ACT_ENVIRONMENT = true;
const require = createRequire(import.meta.url);
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const baked = JSON.parse(readFileSync(resolve(root, "public/exhibits/knit/shape.json"), "utf8"));

// Only the compiled functions are shared. Each mount gets fresh exports and worker bindings.
const compiled = new Map();
function moduleBody(file) {
  if (!compiled.has(file)) {
    const code = ts.transpileModule(readFileSync(file, "utf8"), {
      fileName: file, compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 },
    }).outputText;
    compiled.set(file, new Function("require", "module", "exports", code));
  }
  return compiled.get(file);
}

async function mount(t, options = {}) {
  t.mock.timers.enable({ apis: ["setTimeout"] });
  const pending = [], published = [], programs = [];
  const copied = [], listeners = new Map();
  let scrolls = 0;
  const globals = ["window", "navigator", "DOMPoint"].map(key => [key, Object.getOwnPropertyDescriptor(globalThis, key)]);
  const location = { hash: options.hash ?? "", href: "https://studio.example/knitting/" + (options.hash ?? "") };
  Object.defineProperty(globalThis, "window", { configurable: true, value: {
    location, addEventListener: (name, fn) => listeners.set(name, fn), removeEventListener: name => listeners.delete(name),
    document: { getElementById: () => ({ scrollIntoView: () => { scrolls++; } }) },
  } });
  Object.defineProperty(globalThis, "navigator", { configurable: true, value: { clipboard: { writeText: async value => { copied.push(value); } } } });
  Object.defineProperty(globalThis, "DOMPoint", { configurable: true, value: class {
    constructor(x, y) { this.x = x; this.y = y; }
    matrixTransform() { return this; }
  } });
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
    const localRequire = id => {
      if (id === "../site/workerEngine") return { createWorkerEngine: () => engine };
      if (id === "./engine") return { readArchive: options.readArchive ?? (async () => ";!knitout-2\n") };
      if (!id.startsWith(".")) return require(id);
      const path = resolve(dirname(file), id);
      if (path.endsWith(".mjs")) return require(path);
      const found = [path, `${path}.ts`, `${path}.tsx`].find(existsSync);
      assert.ok(found, `unresolved source import ${id}`);
      return load(found);
    };
    moduleBody(file)(localRequire, mod, mod.exports);
    return mod.exports;
  }
  const Studio = load(resolve(root, "components/knit/ShapeStudio.tsx")).default;
  let view;
  await act(async () => { view = create(React.createElement(Studio, {
    baked, onKnit: value => published.push(value), onProgram: value => programs.push(value),
    onInvalidate: () => { invalidations++; }, onWatch: () => {},
  }), { createNodeMock: element => element.type === "svg" ? { getScreenCTM: () => ({ inverse: () => ({}) }) } : null }); });
  t.after(async () => {
    await act(async () => view.unmount()); t.mock.timers.reset();
    for (const [key, descriptor] of globals) {
      if (descriptor) Object.defineProperty(globalThis, key, descriptor); else delete globalThis[key];
    }
  });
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
    assert.equal(view.root.findAllByProps({ className: "ks-pattern-download" }).length, 0);
    assert.equal(view.root.findAllByProps({ className: "ks-watch" }).length, 0);
    assert.equal(view.root.findByProps({ className: "ks-machine" }).props["data-state"], "idle");
  };
  const number = async (label, value) => act(async () => {
    view.root.findAllByType("input").find(n => n.props["aria-label"] === label).props.onChange({ target: { valueAsNumber: value } });
  });
  const hash = async value => act(async () => {
    location.hash = value; location.href = "https://studio.example/knitting/" + value;
    listeners.get("hashchange")?.();
  });
  return { view, stage, edit, number, tick, next, answer, shapeReply, noOldResult, published, programs, pending, copied, hash,
    presets: load(resolve(root, "components/knit/shapes.ts")).PRESETS, scrolls: () => scrolls, invalidations: () => invalidations };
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
    hardware_compatible: false, bed_utilization_pct: 12.5,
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
    skein_length_m: 250, skein_weight_g: 50, waste_factor_pct: 10,
    machines: ["hand-knit", "kniterate-7e", "brother-kh930-ayab", "brother-kh270-ayab", "generic-vbed-12e", "generic-slider-12e"],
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

const savedDrawing = () => ({
  v: 1, preset: "free", outline: [[-50, 0], [50, 0], [50, 200], [-50, 200]],
  gauge: { wales_per_100mm: 27.125, courses_per_100mm: 42.5, needle_pitch_mm: 25.4 / 7, yarn_tex: 400, relaxed_after_wash: true },
  yarn: { skein_length_m: 125, skein_weight_g: 50, waste_factor_pct: 15 },
});

test("opening a shape link restores exact inputs, scrolls to the studio and requests fresh knitting", async t => {
  const saved = savedDrawing(), s = await mount(t, { hash: encodeShapeSession(saved, []) });
  s.noOldResult();
  assert.equal(s.stage().props["data-preset"], "free");
  assert.equal(s.scrolls(), 1);
  await s.tick(90);
  const job = s.next("outline");
  assert.equal(job.payload.auto, true);
  assert.deepEqual(job.payload.request.panel.outline_mm, saved.outline);
  assert.deepEqual(job.payload.request.gauge, saved.gauge);
  await s.answer(job, s.shapeReply());
  assert.equal(s.stage().props["data-outcome"], "knitted");
});

test("copying a preset preserves its edited gauge and a reopened link discards cached results", async t => {
  const s = await mount(t);
  await s.number("Stitches per 10 cm", 33);
  await act(async () => { await s.view.root.findAllByType("button").find(n => n.children.includes("Copy shape link")).props.onClick(); });
  assert.equal(s.copied.length, 1);
  const hash = new URL(s.copied[0]).hash;
  const saved = decodeShapeSession(hash, s.presets);
  assert.equal(saved.preset, baked.preset);
  assert.equal(saved.gauge.wales_per_100mm, 33);
  assert.deepEqual(saved.yarn, { skein_length_m: 250, skein_weight_g: 50, waste_factor_pct: 10 });
  await s.tick(90); const first = s.next("outline");
  await s.answer(first, s.shapeReply());
  await s.hash(hash);
  s.noOldResult();
  await s.tick(90);
  assert.deepEqual(s.next("outline").payload, first.payload);
});

test("corrupt shared inputs leave a visible error and an empty drawing, without knitting a substitute", async t => {
  const s = await mount(t, { hash: "#kn-shape=%7B" });
  s.noOldResult();
  assert.equal(s.stage().props["data-preset"], "free");
  assert.match(s.view.root.findByProps({ className: "ks-share" }).findByProps({ role: "alert" }).children.join(""), /Shared shape/);
  await s.tick(100);
  assert.equal(s.pending.length, 0);
});

test("share restoration invalidates a pending image trace before its callback can overwrite the outline", async t => {
  const s = await mount(t);
  await act(async () => s.view.root.findByProps({ className: "ks-free" }).props.onClick());
  const staleImage = s.view.root.findAll(n => typeof n.type === "function" && n.type.name === "LocalSilhouette")[0].props;
  const saved = savedDrawing();
  await s.hash(encodeShapeSession(saved, []));
  await act(async () => staleImage.onTrace([[0, 0], [90, 0], [0, 90]], {}));
  await s.tick(90);
  assert.deepEqual(s.next("outline").payload.request.panel.outline_mm, saved.outline);
});

test("large image outlines fit the frame and a replacement stroke retains that coordinate frame", async t => {
  const s = await mount(t);
  await act(async () => s.view.root.findByProps({ className: "ks-free" }).props.onClick());
  const image = s.view.root.findAll(n => typeof n.type === "function" && n.type.name === "LocalSilhouette")[0].props;
  await act(async () => image.onTrace([[-2500, 0], [2500, 0], [2500, 2000], [-2500, 2000]], {}));
  const drawing = () => s.view.root.findByProps({ className: "ks-drawing" });
  const frame = drawing().props.viewBox, [x, y, w, h] = frame.split(" ").map(Number);
  assert.ok(x < -2500 && x + w > 2500 && y < -2000 && y + h > 0);
  await act(async () => drawing().props.onPointerDown({ clientX: 0, clientY: -200, pointerId: 1, currentTarget: {} }));
  assert.equal(drawing().props.viewBox, frame);
  s.noOldResult();
});

test("a shared drawing cancels an active handle drag before the next pointer move", async t => {
  const s = await mount(t);
  await act(async () => s.view.root.findAllByProps({ className: "ks-handle" })[0].props.onPointerDown({
    pointerId: 1, currentTarget: {}, preventDefault() {},
  }));
  const saved = savedDrawing();
  await s.hash(encodeShapeSession(saved, []));
  await act(async () => s.view.root.findByProps({ className: "ks-drawing" }).props.onPointerMove({ clientX: 20, clientY: -100 }));
  await s.tick(90);
  assert.deepEqual(s.next("outline").payload.request.panel.outline_mm, saved.outline);
});


const textureReport = {
  texture_name: "stranded_fair_isle", modified_stitches: 20, preserved_structural_stitches: 8,
  trapped_float_cells: 0, max_float_mm: 22.7,
  float_warnings: [{ course: 1, carrier_id: "6", span_stitches: 5, span_mm: 22.7, exceeds_child_cap: true }],
  notes: ["Split shoulder yarns are retained."],
};
const chooseTexture = async (s, kind) => act(async () =>
  s.view.root.findByProps({ "aria-label": "Shape stitch texture" }).props.onChange({ target: { value: kind } }));
const paintCell = async s => act(async () =>
  s.view.root.findByProps({ "aria-label": "Motif row 1, stitch 1" }).props.onClick({ detail: 0 }));

test("painting invalidates stale knitting and forwards the exact changed motif without changing the outline", async t => {
  const s = await mount(t);
  await chooseTexture(s, "stranded_fair_isle");
  s.noOldResult();
  await s.tick(90);
  const old = s.next("outline");
  assert.equal(old.payload.texture.kind, "stranded_fair_isle");
  assert.equal(old.payload.texture.motif_rows[0][0], ".");
  await paintCell(s); await s.tick(90);
  const latest = s.next("outline");
  assert.equal(latest.payload.texture.motif_rows[0][0], "#");
  assert.deepEqual(latest.payload.panel, old.payload.panel);
  assert.deepEqual(latest.payload.gauge, old.payload.gauge);
  await s.answer(old, s.shapeReply());
  s.noOldResult();
  const reply = s.shapeReply();
  reply.result.texture_report = textureReport;
  reply.result.pattern_json = JSON.stringify({ stitches: [
    { id: 0, course: 0, wale: 0, bed: "front", kind: "cast_on", yarn_id: "studio-yarn" },
    { id: 1, course: 1, wale: 0, bed: "front", kind: "knit", yarn_id: "studio-contrast-yarn" },
  ], metadata: {} });
  await s.answer(latest, reply);
  assert.equal(s.published.length, 1);
  assert.equal(s.published[0].patternJson, reply.result.pattern_json);
  assert.equal(s.view.root.findAllByProps({ className: "ks-st-contrast" }).length, 1);
  assert.equal(s.view.root.findAllByProps({ "aria-label": "Float warning at course 1" }).length, 1);
  await s.tick(700);
  const machine = s.next("machine"), inspect = s.next("inspect");
  assert.equal(machine.payload.pattern_json, reply.result.pattern_json);
  assert.equal(inspect.payload.pattern_json, reply.result.pattern_json);
  await paintCell(s);
  await s.answer(machine, { ok: true, ms: 1, result: { vm: baked.vm, archive_base64: "old-painted-archive" } });
  await s.answer(inspect, { ok: true, ms: 1, result: { report: inspectionReport } });
  s.noOldResult();
  assert.equal(s.view.root.findAllByProps({ className: "ks-verdict ks-texture-report" }).length, 0);
});

test("painting several cells in one React batch retains every point of the stroke", async t => {
  const s = await mount(t);
  await chooseTexture(s, "stranded_fair_isle");
  const cell = label => s.view.root.findByProps({ "aria-label": label });
  await act(async () => {
    cell("Motif row 1, stitch 1").props.onPointerDown({ button: 0 });
    cell("Motif row 1, stitch 3").props.onPointerEnter({ buttons: 1 });
    s.view.root.findByProps({ "aria-label": "Paint repeating motif" }).props.onPointerUp();
  });
  assert.equal(cell("Motif row 1, stitch 1").props["aria-pressed"], true);
  assert.equal(cell("Motif row 1, stitch 3").props["aria-pressed"], true);
  s.noOldResult();
  await s.tick(90);
  assert.equal(s.next("outline").payload.texture.motif_rows[0], "###..#..");
});

test("star stripes send a fresh contrast carrier and publish only the canonical returned yarns", async t => {
  const s = await mount(t);
  await act(async () => s.view.root.findAllByType("button").find(button =>
    button.findAllByType("span").some(span => span.children.includes("Five-point star"))).props.onClick());
  await chooseTexture(s, "horizontal_stripes");
  await s.number("First textured course", 9); await s.number("Last textured course", 32); await s.tick(90);
  const request = s.next("outline");
  assert.equal(request.payload.panel.outline_mm.length, 10);
  assert.equal(request.payload.panel.rib_hem_courses, 0);
  assert.deepEqual(request.payload.texture, {
    kind: "horizontal_stripes", secondary_carrier: "6", secondary_yarn_id: "studio-contrast-yarn",
    primary_courses: 2, secondary_courses: 2,
  });
  assert.deepEqual(request.payload.texture_zone, { start_course: 9, end_course: 32 });
  s.noOldResult();
  const reply = s.shapeReply();
  reply.result.texture_report = { ...textureReport, texture_name: "horizontal_stripes", float_warnings: [],
    notes: ["Default texture zone starts at course 9, preserving both lower hems and their join at course 8."] };
  reply.result.pattern_json = JSON.stringify({ stitches: [
    { id: 0, course: 0, wale: 0, bed: "front", kind: "cast_on", yarn_id: "studio-yarn" },
    { id: 1, course: 10, wale: 0, bed: "front", kind: "knit", yarn_id: "studio-contrast-yarn" },
  ], metadata: { hem_join_course: "8" } });
  await s.answer(request, reply);
  assert.equal(s.published[0].patternJson, reply.result.pattern_json);
  assert.equal(s.view.root.findAllByProps({ className: "ks-st-contrast" }).length, 1);
  assert.equal(s.view.root.findByProps({ "data-k": "contrast" }).children.join(""), "Contrast yarn");
  assert.match(JSON.stringify(s.view.toJSON()), /preserving both lower hems/);
  await act(async () => { await s.view.root.findAllByType("button").find(n => n.children.includes("Copy shape link")).props.onClick(); });
  const shared = decodeShapeSession(new URL(s.copied[0]).hash, s.presets);
  assert.equal(shared.texture.kind, "horizontal_stripes");
  assert.equal(shared.texture.start_course, 9);
  assert.equal(shared.texture.end_course, 32);
  await chooseTexture(s, "seed"); await s.hash(new URL(s.copied[0]).hash); await s.tick(90);
  assert.deepEqual(s.next("outline").payload.texture_zone, request.payload.texture_zone);
});

test("invalid texture ranges remove stale results and clearing a bound restores engine defaults", async t => {
  const s = await mount(t);
  await chooseTexture(s, "seed");
  for (const invalid of [-1, 1.5, NaN, 4294967296]) {
    await s.number("First textured course", invalid); await s.tick(90);
    s.noOldResult();
    assert.equal(s.pending.length, 0);
    assert.match(JSON.stringify(s.view.toJSON()), /First textured course must be a whole number/);
  }
  await s.number("First textured course", 9); await s.number("Last textured course", 8); await s.tick(90);
  assert.equal(s.pending.length, 0);
  assert.match(JSON.stringify(s.view.toJSON()), /cannot be after the last textured course/);
  await s.number("Last textured course", 32); await s.tick(90);
  const bounded = s.next("outline");
  assert.deepEqual(bounded.payload.texture_zone, { start_course: 9, end_course: 32 });
  await s.answer(bounded, s.shapeReply());
  await act(async () => {
    for (const label of ["First textured course", "Last textured course"]) {
      s.view.root.findByProps({ "aria-label": label }).props.onChange({ target: { value: "", valueAsNumber: NaN } });
    }
  });
  s.noOldResult(); await s.tick(90);
  assert.equal(s.next("outline").payload.texture_zone, undefined);
  await act(async () => { await s.view.root.findAllByType("button").find(n => n.children.includes("Copy shape link")).props.onClick(); });
  const restored = decodeShapeSession(new URL(s.copied[0]).hash, s.presets);
  assert.equal(Object.hasOwn(restored.texture, "start_course"), false);
  assert.equal(Object.hasOwn(restored.texture, "end_course"), false);
});

test("canonical float refusal leaves the diagnostic motif visible and never exposes an export", async t => {
  const s = await mount(t);
  await chooseTexture(s, "stranded_fair_isle"); await s.tick(90);
  const reply = s.shapeReply(); reply.result.texture_report = textureReport;
  await s.answer(s.next("outline"), reply); await s.tick(700);
  await s.answer(s.next("machine"), { ok: false, code: "ChildSafety", message: "interior float 22.7 mm exceeds 12.0 mm finger-snag cap", ms: 1 });
  assert.equal(s.stage().props["data-outcome"], "knitted");
  assert.equal(s.stage().props["data-export-outcome"], "refused");
  assert.equal(s.view.root.findAllByProps({ className: "ks-download" }).length, 0);
  assert.equal(s.view.root.findAllByProps({ className: "ks-watch" }).length, 1);
  assert.equal(s.view.root.findAllByProps({ className: "ks-pattern-download" }).length, 1);
  assert.equal(s.view.root.findAllByProps({ "aria-label": "Float warning at course 1" }).length, 1);
  assert.match(JSON.stringify(s.view.toJSON()), /22.7 mm exceeds 12.0 mm/);
  await act(async () => s.view.root.findByProps({ "aria-label": "Trap long motif floats" }).props.onChange({ target: { checked: true } }));
  s.noOldResult(); await s.tick(90);
  assert.equal(s.next("outline").payload.texture.trap_long_floats, true);
});

test("shape links and last-good restoration retain the authored texture and painted cells", async t => {
  const s = await mount(t);
  await chooseTexture(s, "stranded_fair_isle"); await paintCell(s); await s.tick(90);
  const original = s.next("outline");
  await s.answer(original, s.shapeReply());
  await act(async () => { await s.view.root.findAllByType("button").find(n => n.children.includes("Copy shape link")).props.onClick(); });
  const hash = new URL(s.copied[0]).hash;
  const saved = decodeShapeSession(hash, s.presets);
  assert.equal(saved.texture.kind, "stranded_fair_isle");
  assert.equal(saved.texture.motif_rows[0][0], "#");
  await chooseTexture(s, "seed"); await s.hash(hash); await s.tick(90);
  const restored = s.next("outline");
  assert.deepEqual(restored.payload.texture, original.payload.texture);
  assert.equal(s.view.root.findByProps({ "aria-label": "Motif row 1, stitch 1" }).props["aria-pressed"], true);
  await s.answer(restored, { ok: false, code: "refused", message: "check failed", ms: 1 });
  await act(async () => s.view.root.findAllByType("button").find(n => n.children.includes("Back to the last shape it knitted")).props.onClick());
  assert.equal(s.view.root.findByProps({ "aria-label": "Shape stitch texture" }).props.value, "stranded_fair_isle");
});

test("upper branches disclose the canonical gap-finishing instruction without claiming a held neckline", async t => {
  const s = await mount(t);
  await act(async () => s.view.root.findAllByType("button").find(button =>
    button.findAllByType("span").some(span => span.children.includes("Crown"))).props.onClick());
  await s.tick(90);
  const reply = s.shapeReply();
  reply.result.fidelity = { ...reply.result.fidelity, held_loops: 6, held_courses: 0 };
  const instruction = "Pause before the upper branches and bind off gap loops [4,5,6,7,8,9] by hand.";
  reply.result.metadata = { manual_finishing: instruction };
  await s.answer(s.next("outline"), reply);
  assert.equal(s.view.root.findByProps({ className: "ks-finishing" }).children.join(""), instruction);
  const rendered = JSON.stringify(s.view.toJSON());
  assert.match(rendered, /finish gap loops before knitting the separate upper sections/);
  assert.doesNotMatch(rendered, /then two yarns|held for 0 courses/);
  await s.number("Stitches per 10 cm", 24);
  assert.equal(s.view.root.findAllByProps({ className: "ks-finishing" }).length, 0);
});

const selectMachine = async (s, value) => act(async () => {
  s.view.root.findByProps({ "aria-label": "Export target" }).props.onChange({ target: { value } });
});

test("machine selection checks the exact graph and retains the shape through production refusal", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90);
  const shape = s.shapeReply(); shape.result.pattern_json = ` ${shape.result.pattern_json} `;
  await s.answer(s.next("outline"), shape); await s.tick(700);
  const old = s.next("machine");
  assert.equal(old.payload.machine, "hand-knit");
  await selectMachine(s, "kniterate-7e"); await s.tick(700);
  const target = s.next("machine");
  assert.deepEqual(target.payload, { machine: "kniterate-7e", pattern_json: shape.result.pattern_json });
  assert.equal(s.pending.filter(job => job.type === "outline").length, 0);
  assert.equal(s.published.at(-1).patternJson, shape.result.pattern_json);
  await s.answer(old, { ok: true, ms: 1, result: { vm: baked.vm, archive_base64: "old-target" } });
  assert.equal(s.view.root.findAllByProps({ className: "ks-download" }).length, 0);
  assert.equal(s.programs.length, 0);
  await s.answer(target, { ok: false, ms: 1, code: "UnqualifiedProcess", message: "Washed swatch qualification required." });
  assert.equal(s.stage().props["data-outcome"], "knitted");
  assert.equal(s.stage().props["data-export-outcome"], "refused");
  assert.equal(s.view.root.findAllByProps({ className: "ks-watch" }).length, 1);
  assert.equal(s.view.root.findAllByProps({ className: "ks-pattern-download" }).length, 1);
  assert.match(JSON.stringify(s.view.toJSON()), /Washed swatch qualification required/);
  await selectMachine(s, "hand-knit"); await s.tick(700);
  await s.answer(s.next("machine"), { ok: true, ms: 1, result: { vm: baked.vm, archive_base64: "hand-archive" } });
  assert.equal(s.stage().props["data-export-outcome"], "ready");
  assert.equal(s.programs.length, 1);
});

test("machine comparison preserves native blockers, availability and scheduled time", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90); await s.answer(s.next("outline"), s.shapeReply()); await s.tick(700);
  const report = { ...inspectionReport, machine_compatibility: [...inspectionReport.machine_compatibility,
    { machine_id: "kniterate-7e", machine_name: "Kniterate", backend_kind: "kniterate", hardware_compatible: true,
      bed_utilization_pct: 31.25, blockers: [], advisories: ["Operator signoff is required."],
      estimated_time: { software_estimate_only: true, total_min: 7.75 } },
    { machine_id: "brother-kh930-ayab", machine_name: "Brother", backend_kind: "brother_ayab", hardware_compatible: false,
      bed_utilization_pct: 62.5, blockers: ["Source needs a second bed."], advisories: [] },
  ] };
  await s.answer(s.next("inspect"), { ok: true, ms: 1, result: { report } });
  const panel = s.view.root.findByProps({ className: "ks-verdict ks-machine-comparison" });
  assert.equal(panel.props["data-pattern"], report.pattern_sha256);
  assert.equal(panel.findAllByType("details").length, 3);
  const rendered = JSON.stringify(s.view.toJSON());
  assert.ok(panel.findAllByType("p").some(p => p.children.join("").includes("Bed use: 31.3%")));
  assert.match(rendered, /7.8 minutes/);
  assert.match(rendered, /Source needs a second bed/);
  assert.match(rendered, /Software checks passed/);
  assert.match(rendered, /Bring your measured swatch and yarn/);
  await s.edit();
  assert.equal(s.view.root.findAllByProps({ className: "ks-verdict ks-machine-comparison" }).length, 0);
});

test("partial backend export is a review archive with its refusal and no published program", async t => {
  const s = await mount(t);
  await s.edit(); await s.tick(90); await s.answer(s.next("outline"), s.shapeReply()); await s.tick(700);
  await selectMachine(s, "brother-kh930-ayab"); await s.tick(700);
  s.next("machine");
  await s.answer(s.next("machine"), { ok: true, ms: 1, result: { vm: baked.vm, archive_base64: "review",
    backend_export_refusal: { code: "UnsupportedOperation", message: "AYAB cannot encode this transfer." } } });
  assert.equal(s.stage().props["data-export-outcome"], "review-only");
  assert.match(s.view.root.findByProps({ className: "ks-download" }).children.join(""), /review archive/);
  assert.match(JSON.stringify(s.view.toJSON()), /AYAB cannot encode this transfer/);
  assert.equal(s.programs.length, 0);
});

test("target change withdraws a completed archive and ignores its delayed program extraction", async t => {
  let finishArchive;
  const s = await mount(t, { readArchive: () => new Promise(resolve => { finishArchive = resolve; }) });
  await s.edit(); await s.tick(90); await s.answer(s.next("outline"), s.shapeReply()); await s.tick(700);
  await s.answer(s.next("machine"), { ok: true, ms: 1, result: { vm: baked.vm, archive_base64: "archive" } });
  assert.equal(s.view.root.findAllByProps({ className: "ks-download" }).length, 1);
  await selectMachine(s, "generic-vbed-12e");
  assert.equal(s.view.root.findAllByProps({ className: "ks-download" }).length, 0);
  await act(async () => finishArchive(";!knitout-2\n"));
  assert.equal(s.programs.length, 0);
  assert.equal(s.stage().props["data-outcome"], "knitted");
});

test("explicit Brother AYAB redraft switches to single-bed Feeder A/B without auto-redrafting on target select", async t => {
  const s = await mount(t);
  await chooseTexture(s, "stranded_fair_isle"); await s.tick(90);
  const initial = s.next("outline");
  assert.equal(initial.payload.machine, "kniterate-7e");
  assert.equal(initial.payload.panel.rib_hem_courses, 6);
  assert.equal(initial.payload.panel.carrier_id, "1");
  assert.equal(initial.payload.texture.secondary_carrier, "6");
  await s.answer(initial, s.shapeReply());
  await selectMachine(s, "brother-kh930-ayab");
  assert.equal(s.pending.filter(job => job.type === "outline").length, 0);
  const redraft = s.view.root.findByProps({ className: "ks-redraft-target" });
  await act(async () => redraft.props.onClick());
  s.noOldResult();
  await s.tick(90);
  const ayabReq = s.next("outline");
  assert.equal(ayabReq.payload.machine, "brother-kh930-ayab");
  assert.deepEqual(ayabReq.payload.panel.outline_mm, initial.payload.panel.outline_mm);
  assert.equal(ayabReq.payload.panel.rib_hem_courses, 0);
  assert.equal(ayabReq.payload.panel.carrier_id, "A");
  assert.equal(ayabReq.payload.gauge.needle_pitch_mm, 4.5);
  assert.equal(ayabReq.payload.texture.secondary_carrier, "B");
  await s.answer(ayabReq, s.shapeReply());
  assert.match(JSON.stringify(s.view.toJSON()), /4.5 mm needle pitch, Feeders A and B/);
  await act(async () => s.view.root.findByProps({ className: "ks-redraft-reset" }).props.onClick());
  await s.tick(90);
  const backReq = s.next("outline");
  assert.equal(backReq.payload.machine, "kniterate-7e");
  assert.equal(backReq.payload.panel.rib_hem_courses, 6);
  assert.equal(backReq.payload.panel.carrier_id, "1");
  assert.equal(backReq.payload.texture.secondary_carrier, "6");
});
