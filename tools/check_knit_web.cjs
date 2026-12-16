#!/usr/bin/env node
// Static & contract verification for the Knitting & Programmed Yarn Dyeing local workbench (FTX-K18).
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");

const root = path.resolve(__dirname, "..");
const html = fs.readFileSync(path.join(root, "web/knit.html"), "utf8");
const worker = fs.readFileSync(path.join(root, "web/knit-worker.js"), "utf8");
const page = fs.readFileSync(path.join(root, "web/knit-page.js"), "utf8");
const { BODY_KNIT_FIELDS, buildBodyKnitInput } = require("../web/knit-body-design.js");
const bodyDesignImport = 'import { BODY_KNIT_FIELDS, buildBodyKnitInput } from "./knit-body-design.js";';
assert(page.includes(bodyDesignImport), "page must use the shared guided design builder");
const pageScript = page.replace(bodyDesignImport, "");
const nav = fs.readFileSync(path.join(root, "web/atelier-assets/navigation.js"), "utf8");

// 1. Navigation wiring
assert(nav.includes('"knit", "knit.html", "Knitting & Dyeing"'), "navigation.js missing knit.html link");

// 2. Honesty badges and safety disclosures in HTML
for (const marker of [
  'class="wb wb-knit"',
  "hardware_execution_authorized: false",
  "physical_knitting_validated: false",
  "physical_dyeing_validated: false",
  "fit_claimed: false",
  "CalibrationSwatchOnly",
  "EN 14682",
  "knit-page.js",
]) {
  assert(html.includes(marker), `web/knit.html missing required marker: ${marker}`);
}

// 3. Required DOM element IDs referenced by knit-page.js exist and are unique in knit.html
const allIds = [...html.matchAll(/\bid="([^"]+)"/g)].map((m) => m[1]);
const seenIds = new Set();
for (const id of allIds) {
  assert(!seenIds.has(id), `web/knit.html has duplicate id="${id}"`);
  seenIds.add(id);
}
const idMatches = [...page.matchAll(/getElementById\("([^"]+)"\)/g)].map((m) => m[1]);
assert(idMatches.length >= 18, `expected >= 18 DOM bindings, found ${idMatches.length}`);
for (const id of new Set(idMatches)) {
  assert(seenIds.has(id), `web/knit.html missing id="${id}" referenced by web/knit-page.js`);
}
for (const prefix of ["panel", "pullover", "shape"]) {
  for (const suffix of ["Wales", "Courses", "YarnTex", "Thickness", "Relaxed"]) {
    assert(seenIds.has(`${prefix}Gauge${suffix}`), `missing editable ${prefix} gauge ${suffix}`);
  }
}

// 4. HTML select values and JS request/response fields match ftx-wasm Rust serde schemas
const validAgeClasses = new Set(["infant_under3", "child3_to14", "adult", "calibration_swatch_only"]);
for (const selectId of ["panelAgeClass", "outlineAgeClass", "pulloverAgeClass", "dyeAgeClass"]) {
  const m = html.match(new RegExp(`<select id="${selectId}">([\\s\\S]*?)</select>`));
  assert(m, `web/knit.html missing <select id="${selectId}">`);
  const values = [...m[1].matchAll(/<option value="([^"]+)"/g)].map((o) => o[1]);
  assert(values.length >= 3, `<select id="${selectId}"> must declare >= 3 age classes`);
  for (const v of values) {
    assert(validAgeClasses.has(v), `<select id="${selectId}"> has invalid WearerAgeClass "${v}"`);
  }
}
const shapeAgeSelect = html.match(/<select id="shapeAgeClass">([\s\S]*?)<\/select>/);
assert(shapeAgeSelect, "guided shaping must require an explicit wearer age");
const shapeAgeOptions = [...shapeAgeSelect[1].matchAll(/<option value="([^"]*)"([^>]*)>/g)];
assert.deepEqual(shapeAgeOptions.map(option => option[1]).sort(), ["", "adult", "child3_to14", "infant_under3"]);
assert.equal((shapeAgeOptions.find(option => /\bselected\b/.test(option[2])) || shapeAgeOptions[0])[1], "",
  "the guided shell form must not silently assume an adult wearer");
assert(page.includes("relaxed_after_wash"), "knit-page.js must send GaugeSpec.relaxed_after_wash");
assert(page.includes("needle_pitch_mm"), "knit-page.js must send GaugeSpec.needle_pitch_mm");
assert(!page.includes("measured_after_wash_block"), "knit-page.js must not send unknown GaugeSpec field measured_after_wash_block");
assert(page.includes("regime1_a_stripes") && page.includes("regime1_b_circular_pooling"), "knit-page.js must send valid DyeingRegime variants");
assert(!page.includes("regime2_b_planned_pooling"), "knit-page.js must not send invalid DyeingRegime regime2_b_planned_pooling");
const validRegimes = new Set([
  "auto",
  "regime1_a_stripes",
  "regime1_b_circular_pooling",
  "regime2_fiducial_synced",
  "regime3_inline_dancer",
  "regime4_multi_carrier_jacquard",
]);
const regimeSelect = html.match(/<select id="dyeRegime">([\s\S]*?)<\/select>/);
assert(regimeSelect, 'web/knit.html missing <select id="dyeRegime">');
for (const m of regimeSelect[1].matchAll(/<option value="([^"]+)"/g)) {
  assert(validRegimes.has(m[1]), `<select id="dyeRegime"> has invalid option "${m[1]}"`);
}
for (const field of ["expected_delta_e00_p95", "complexity_rank", "feasible", "rationale"]) {
  assert(page.includes(`row.${field}`), `knit-page.js must read DyeRegimeScore.${field}`);
}
for (const stale of ["estimated_delta_e00_p50", "estimated_delta_e00_p95", "hardware_complexity"]) {
  assert(!page.includes(stale), `knit-page.js references nonexistent Pareto field ${stale}`);
}
assert(!page.includes("tr.innerHTML"), "knit-page.js must build table rows with textContent, not innerHTML");
assert(html.includes('id="panelLength" type="number" min="120"'), "panelLength min must stay >= 120 mm");

// 5. Worker enforces WASM interface stamp, cache-busting revision, & local-only execution (no fetch/XMLHttpRequest)
assert(worker.includes('EXPECTED_WASM_STAMP = "ftx-wasm-interface/2026-12-08.1"'), "worker missing updated stamp check");
assert(worker.includes('ftx_wasm.js?v=2026-12-08.1') && worker.includes('ftx_wasm_bg.wasm?v=2026-12-08.1'), "worker missing matching ?v=2026-12-08.1 cache buster");
assert(worker.includes("ftx.knit_swatch_json"), "worker missing knit_swatch_json call");
assert(worker.includes("ftx.knit_panel_preview_json"), "worker missing knit_panel_preview_json call");
assert(worker.includes("ftx.knit_inspect_json"), "worker missing knit_inspect_json call");
assert(worker.includes("ftx.knit_export_json"), "worker missing knit_export_json call");
assert(worker.includes("ftx.knit_shape_json"), "worker missing knit_shape_json call");
assert(worker.includes("ftx.knit_body_json"), "worker missing knit_body_json call");
assert(worker.includes("ftx.knit_drape_json"), "worker missing knit_drape_json call");
assert(worker.includes("ftx.knit_drape_with_nedo"), "worker missing knit_drape_with_nedo call");
assert(worker.includes("ftx.validate_nedo_weights"), "worker missing validate_nedo_weights call");
assert(worker.includes("ftx.knit_surface_json"), "worker missing knit_surface_json call");
assert(worker.includes("ftx.knit_outline_json"), "worker missing knit_outline_json call");
assert(worker.includes("ftx.knit_pullover_json"), "worker missing knit_pullover_json call");
assert(worker.includes("ftx.knit_shell_json"), "worker missing knit_shell_json call");
assert(worker.includes("ftx.knit_anny_shell_json"), "worker missing knit_anny_shell_json call");
assert(worker.includes("ftx.dye_optimize_json"), "worker missing dye_optimize_json call");
assert(worker.includes("ftx.dye_export_json"), "worker missing dye_export_json call");
assert(worker.includes("ftx.dye_swatch_json"), "worker missing dye_swatch_json call");
assert(html.includes('id="dyeTransportModel"'), "web/knit.html missing dyeTransportModel selector");
assert(html.includes('value="gaussian_capillary"') && html.includes('value="porous_yarn_pde"'), "web/knit.html missing Stage-1 transport model options");
assert(html.includes("Placement P95 ΔE₀₀") && html.includes("dye gamut floor"), "web/knit.html Pareto table must clarify placement-only ΔE00 vs dye gamut floor");
assert(html.includes('id="dyeMachineFile"') && html.includes('id="dyeKnitoutFile"') && html.includes('id="useOptimizedDyeBtn"'), "web/knit.html missing Section 6 custom rig, Regime 3 Knitout, or Section 7 handoff controls");
assert(html.includes('id="pulloverFrontNeckDepth"') && html.includes('id="pulloverBackNeckDepth"') && html.includes('id="pulloverDrapeReceipts"'), "web/knit.html missing Section 3 pullover neck depth or drape receipts controls");
assert(html.includes('id="useSwatchForDyeBtn"') && html.includes('id="usePanelForExportBtn"') && html.includes('id="usePanelForDrapeBtn"') && html.includes('id="usePanelForDyeBtn"') && html.includes('id="exportPatternHandoff"') && html.includes('id="clearExportPatternHandoff"'), "web/knit.html missing Section 1/2 -> Section 4/5/6 handoff controls");
assert(seenIds.has("panelZoneStart") && seenIds.has("panelZoneEnd"), "web/knit.html missing Section 2 panelZoneStart/panelZoneEnd controls");
assert(html.includes('id="useExportedForDrapeBtn"') && html.includes('id="useExportedForDyeBtn"') && html.includes('id="drapePatternHandoff"') && html.includes('id="clearDrapePatternHandoff"'), "web/knit.html missing Section 4 -> Section 5/6 knit pattern handoff controls");
assert(html.includes('id="useDrapedForExportBtn"') && html.includes('id="exportDrapeReceiptHandoff"') && html.includes('id="clearExportDrapeReceiptHandoff"'), "web/knit.html missing the source-bound drape -> export return");
assert(html.includes('id="drapeAdaptiveBarrier"') && html.includes('id="drapeTimeSubdivision"'), "web/knit.html missing Section 5 adaptive_barrier and time_subdivision controls");
assert(
  html.includes('id="drapeNewtonStrategy"') &&
  html.includes('id="drapeNedoIterations"') &&
  html.includes('id="drapeNedoWeightsFile"') &&
  html.includes('id="drapeNedoWeightsStatus"') &&
  html.includes('id="drapeIntegrator"') &&
  html.includes('id="drapeRhoInf"') &&
  html.includes('id="drapeBendingModel"') &&
  html.includes('id="drapeAirDrag"') &&
  html.includes('id="drapeRayleighMembraneS"') &&
  html.includes('id="drapeRayleighBendingS"'),
  "web/knit.html missing Section 5 newton_strategy, integrator, bending_model, or damping controls",
);
assert(html.includes('id="useDrapedForDyeBtn"') && html.includes('id="dyeImageFile"') && html.includes('id="dyePatternFile"') && html.includes('id="dyeYarnRun"') && html.includes('id="dyeDrapeReceiptFile"') && html.includes('id="dyePatternHandoff"') && html.includes('id="clearDyePatternHandoff"'), "web/knit.html missing Section 5 -> Section 6 KnitDoc, motif image, or drape-receipt handoff controls");
assert(html.includes('id="dyeExportKind"') && html.includes('id="dyeExportHandoff"') && html.includes('id="clearDyeExportHandoff"'), "web/knit.html missing Section 7 dye export and handoff controls");
assert(html.includes('id="shellKind"') && html.includes('id="useExtractedShellBtn"'), "web/knit.html missing Section 8 anatomical shell controls");
for (const id of ["runSurface", "surfaceOut", "surfaceSummary", "surfaceCanvas", "surfaceView", "surfaceTilt", "surfaceBoundary", "surfaceDownloads", "surfaceLegend", "surfacePre"]) {
  assert(seenIds.has(id), `web/knit.html missing 3D stitch-surface control ${id}`);
}
for (const id of [
  "outlineSection", "outlinePreset", "outlineName", "outlineMachine", "outlineAgeClass",
  "outlineWales", "outlineCourses", "outlineRib", "outlineTolerance", "outlineRelaxed",
  "outlineTexture", "outlineZoneStart", "outlineZoneEnd", "outlinePoints", "outlineFile",
  "runOutline", "cancelOutline", "outlineOut", "outlineSummary", "outlineDownloads",
  "outlineSvgBox", "outlinePre", "useOutlineForExportBtn", "useOutlineForDrapeBtn", "useOutlineForDyeBtn",
]) {
  assert(seenIds.has(id), `web/knit.html missing 2D outline drafter control ${id}`);
}
for (const id of [
  "inspectPattern", "inspectGauge", "inspectQualification", "inspectMaterialSha256",
  "inspectMachines", "inspectSkeinLength", "inspectSkeinWeight", "inspectWaste",
  "inspectMachineRows", "inspectYarnRows", "cancelInspect",
  "inspectPatternHandoff", "inspectPatternHandoffText", "clearInspectPatternHandoff",
  "usePanelForInspectBtn", "useOutlineForInspectBtn", "useExportedForInspectBtn",
]) {
  assert(seenIds.has(id), `web/knit.html missing inspection control ${id}`);
}
for (const [selectId, allowed] of [
  ["drapeSkinning", new Set(["lbs", "dqs"])],
  ["drapeHands", new Set(["wrist", "convex", "palm", "knuckle", "full"])],
  ["drapeFeet", new Set(["ankle", "convex"])],
  ["drapeNewtonStrategy", new Set(["projected_newton", "adaptive_ilu", "trust_region_steihaug", "nedo", "nedo_fixed"])],
  ["drapeIntegrator", new Set(["implicit_euler", "generalized_alpha"])],
  ["drapeBendingModel", new Set(["quadratic", "discrete_shells"])],
  ["dyeMode", new Set(["circular", "flatbed", "auto"])],
  ["shellRegion", new Set(["left_sleeve", "right_sleeve", "torso", "full_upper_body", "full_lower_body"])],
  ["shellPose", new Set(["drape", "rest", "arms-up", "seated", "squat"])],
  ["shellSkinning", new Set(["lbs", "dqs"])],
]) {
  const m = html.match(new RegExp(`<select id="${selectId}">([\\s\\S]*?)</select>`));
  assert(m, `web/knit.html missing <select id="${selectId}">`);
  const values = [...m[1].matchAll(/<option value="([^"]+)"/g)].map((o) => o[1]);
  assert(values.length >= 2, `<select id="${selectId}"> must declare >= 2 options`);
  for (const v of values) {
    assert(allowed.has(v), `<select id="${selectId}"> has invalid Rust serde option "${v}"`);
  }
}
assert(!page.includes("JSON.stringify(res.program"), "knit-page.js must download Rust-generated res.program_json, not JS JSON.stringify(res.program)");
assert(!page.includes("JSON.stringify(res.uncertainty_receipt"), "knit-page.js must download Rust-generated res.uncertainty_receipt_json");
assert(!/\bfetch\s*\(/.test(worker), "worker must not perform network fetch calls");
assert(!/\bfetch\s*\(/.test(page), "page must not perform network fetch calls");
assert(!page.includes(".innerHTML"), "knit-page.js must not inject SVG or table HTML via innerHTML");

// Guided BodyKnitInput matches native schemas without supplying body or material evidence.
{
  const values = {
    garment: "beanie", machine: "hand-knit", use_priors: false,
    name: "synthetic-guided-garment", wearer_age_class: "adult",
    wales_per_100mm: "20", courses_per_100mm: "25", needle_pitch_mm: "4",
    yarn_tex: "", thickness_mm: "", relaxed_after_wash: false,
    cam_setting: "7", yarn_id: "synthetic-yarn",
    head_ease_mm: "-21", body_height_mm: "101", crown_depth_mm: "91",
    brim_rib_courses: "8", carrier_id: "1",
  };
  const expected = {
    garment: "beanie", machine: "hand-knit", use_priors: false,
    gauge: { wales_per_100mm: 20, courses_per_100mm: 25, needle_pitch_mm: 4, relaxed_after_wash: false },
    design: {
      name: "synthetic-guided-garment", wearer_age_class: "adult",
      cam_setting: 7, yarn_id: "synthetic-yarn", head_ease_mm: -21,
      body_height_mm: 101, crown_depth_mm: 91, brim_rib_courses: 8, carrier_id: "1",
    },
  };
  const before = JSON.stringify(values);
  assert.deepEqual(buildBodyKnitInput(values), expected);
  assert.equal(JSON.stringify(values), before, "authoring must not mutate controls");
  assert.deepEqual(buildBodyKnitInput({ ...values, yarn_tex: undefined, thickness_mm: null }), expected);
  assert.deepEqual(buildBodyKnitInput({
    ...values, chest_ease_mm: "NaN", body_carrier_id: "bad;", has_hood_or_neck_drawstring: "bad",
  }), expected, "inactive garment controls must not enter a beanie");
  assert.equal(buildBodyKnitInput({ ...values, head_ease_mm: "0" }).design.head_ease_mm, 0);
  assert.deepEqual(buildBodyKnitInput({
    ...values, use_priors: true, yarn_tex: "180.5", thickness_mm: ".75", relaxed_after_wash: true,
  }).gauge, {
    wales_per_100mm: 20, courses_per_100mm: 25, needle_pitch_mm: 4,
    yarn_tex: 180.5, thickness_mm: 0.75, relaxed_after_wash: true,
  });
  assert.equal(buildBodyKnitInput({ ...values, use_priors: true }).use_priors, true);
  assert.equal(buildBodyKnitInput({
    ...values, machine: "kniterate-7e", needle_pitch_mm: String(25.4 / 7),
  }).gauge.needle_pitch_mm, 25.4 / 7, "machine pitch must not be rounded by the builder");

  const pullover = {
    ...values, garment: "pullover", chest_ease_mm: "21", neck_ease_mm: "10",
    upper_arm_ease_mm: "21", wrist_ease_mm: "-1", yoke_depth_mm: "40",
    body_length_below_arm_mm: "80", sleeve_length_below_arm_mm: "60",
    hem_rib_courses: "2", collar_rib_courses: "0", cuff_rib_courses: "2",
    body_carrier_id: "2", left_sleeve_carrier_id: "1", right_sleeve_carrier_id: "3",
    has_hood_or_neck_drawstring: false,
  };
  assert.deepEqual(buildBodyKnitInput(pullover), {
    ...expected, garment: "pullover", design: {
      name: "synthetic-guided-garment", wearer_age_class: "adult",
      cam_setting: 7, yarn_id: "synthetic-yarn", chest_ease_mm: 21, neck_ease_mm: 10,
      upper_arm_ease_mm: 21, wrist_ease_mm: -1, yoke_depth_mm: 40,
      body_length_below_arm_mm: 80, sleeve_length_below_arm_mm: 60,
      hem_rib_courses: 2, collar_rib_courses: 0, cuff_rib_courses: 2,
      body_carrier_id: "2", left_sleeve_carrier_id: "1", right_sleeve_carrier_id: "3",
      has_hood_or_neck_drawstring: false,
    },
  });
  // Default rib_kind ("rib_1x1") and back_neck_short_row_pairs ("0") stay omitted for legacy byte compat;
  // non-default values forward strictly and invalid values refuse fail-closed.
  assert.deepEqual(
    buildBodyKnitInput({ ...pullover, rib_kind: "rib_1x1", back_neck_short_row_pairs: "0" }),
    buildBodyKnitInput(pullover),
  );
  const shapedPullover = buildBodyKnitInput({
    ...pullover, rib_kind: "seed", back_neck_short_row_pairs: "2",
  });
  assert.equal(shapedPullover.design.rib_kind, "seed");
  assert.equal(shapedPullover.design.back_neck_short_row_pairs, 2);
  assert.throws(
    () => buildBodyKnitInput({ ...pullover, rib_kind: "brioche" }),
    /rib_1x1, rib_2x2, garter or seed/,
  );
  assert.throws(
    () => buildBodyKnitInput({ ...pullover, back_neck_short_row_pairs: "-1" }),
    /whole number/,
  );
  assert.throws(
    () => buildBodyKnitInput({ ...pullover, back_neck_short_row_pairs: "1.5" }),
    /whole number/,
  );
  const trousers = {
    ...values, garment: "trousers", waist_ease_mm: "0", hip_ease_mm: "20",
    thigh_ease_mm: "10", ankle_ease_mm: "-2", leg_length_below_crotch_mm: "80",
    crotch_to_hip_mm: "60", hip_to_waist_mm: "50", cuff_rib_courses: "2",
    waist_rib_courses: "4", left_leg_carrier: "1", right_leg_carrier: "2",
  };
  assert.deepEqual(buildBodyKnitInput(trousers), {
    ...expected, garment: "trousers", design: {
      name: "synthetic-guided-garment", wearer_age_class: "adult",
      cam_setting: 7, yarn_id: "synthetic-yarn", waist_ease_mm: 0, hip_ease_mm: 20,
      thigh_ease_mm: 10, ankle_ease_mm: -2, leg_length_below_crotch_mm: 80,
      crotch_to_hip_mm: 60, hip_to_waist_mm: 50, cuff_rib_courses: 2,
      waist_rib_courses: 4, left_leg_carrier: "1", right_leg_carrier: "2",
    },
  });
  assert.deepEqual(
    buildBodyKnitInput({ ...values, rib_kind: "rib_1x1" }),
    buildBodyKnitInput(values),
  );
  assert.equal(buildBodyKnitInput({ ...values, rib_kind: "rib_2x2" }).design.rib_kind, "rib_2x2");
  assert.deepEqual(
    buildBodyKnitInput({ ...trousers, rib_kind: "rib_1x1" }),
    buildBodyKnitInput(trousers),
  );
  assert.equal(buildBodyKnitInput({ ...trousers, rib_kind: "garter" }).design.rib_kind, "garter");
  for (const [key, invalidValues] of [
    ["wales_per_100mm", ["", " ", 0, -1, NaN, Infinity, "NaN", "Infinity", "0x10", "2x", true, [], null]],
    ["head_ease_mm", ["", " ", undefined, null, false]],
    ["body_height_mm", ["0", "-1", ""]],
    ["brim_rib_courses", ["1.5", "-1", "4294967296"]],
    ["yarn_tex", ["0", "-1", false]], ["thickness_mm", ["0", "NaN"]],
    ["use_priors", [undefined, "false", 0]], ["relaxed_after_wash", [null, "true"]],
    ["name", ["", "  "]], ["yarn_id", [""]],
    ["carrier_id", ["", "A B", "A;B", "A,B", "é"]],
    ["wearer_age_class", ["calibration_swatch_only", "unknown"]],
    ["garment", ["coat", "__proto__", ""]],
    ["machine", ["unknown", "hand-knit-0.9mm", "hand-knit-25.1mm", "hand-knit-1.00mm", "hand-knit-01mm"]],
  ]) {
    for (const value of invalidValues) {
      assert.throws(() => buildBodyKnitInput({ ...values, [key]: value }),
        undefined, key + " must refuse " + String(value));
    }
  }
  assert.throws(() => buildBodyKnitInput({ ...pullover, right_sleeve_carrier_id: "2" }), /distinct/);
  assert.throws(() => buildBodyKnitInput({ ...trousers, right_leg_carrier: "1" }), /distinct/);
  assert.throws(() => buildBodyKnitInput({ ...pullover, has_hood_or_neck_drawstring: undefined }), /explicitly/);
  for (const input of [null, undefined, [], "beanie"]) assert.throws(() => buildBodyKnitInput(input));
  for (const machine of ["hand", "hand-knit", "hand-knit-1mm", "hand-knit-1.0mm",
    "hand-knit-5.5mm", "hand-knit-25mm", "hand-knit-25.0mm", "kniterate", "shima", "stoll-12e", "kh930"]) {
    assert.equal(buildBodyKnitInput({ ...values, machine }).machine, machine);
  }
  assert.equal(buildBodyKnitInput({
    ...values, brim_rib_courses: "4294967295",
  }).design.brim_rib_courses, 4294967295, "native allocation gates remain authoritative");
  assert(Object.isFrozen(BODY_KNIT_FIELDS));
  for (const fields of Object.values(BODY_KNIT_FIELDS)) assert(Object.isFrozen(fields));
}

// 6. Behavioral VM checks for knit-page.js (input validation, stale refusal suppression, hazard refusal display, worker.onerror, pagehide)
const vm = require("node:vm");
class MockEl {
  constructor(tag = "div") {
    this.tag = tag;
    this._value = "";
    this.files = [];
    this._textContent = "";
    this.hidden = false;
    this.disabled = false;
    this.children = [];
    this.parentElement = {};
    this.handlers = {};
    this.width = 160;
    this.height = 160;
  }
  get value() { return this._value; }
  set value(v) { this._value = String(v ?? ""); if (this._value === "") this.files = []; }
  get textContent() { return this._textContent; }
  set textContent(v) { this._textContent = String(v ?? ""); this.children = []; }
  addEventListener(name, fn) { this.handlers[name] = fn; }
  append(...nodes) { this.children.push(...nodes); }
  replaceChildren(...nodes) { this.children = [...nodes]; }
  getContext() {
    const fills = [];
    this.recordedFills = fills;
    return {
      clearRect() {},
      fillRect() {},
      beginPath() {},
      moveTo() {},
      lineTo() {},
      closePath() {},
      fill() { fills.push(this.fillStyle); },
      stroke() {},
      fillStyle: "",
      strokeStyle: "",
      lineWidth: 1,
    };
  }
}

const elMap = Object.fromEntries([...seenIds].map((id) => [id, new MockEl()]));
elMap.swatchMachine.value = "kniterate-7e";
elMap.swatchYarn.value = "merino-200tex";
elMap.swatchNeedles.value = "32";
elMap.swatchCourses.value = "12";
elMap.swatchCams.value = "5.0,7.0";
elMap.panelMachine.value = "kniterate-7e";
elMap.panelAgeClass.value = "infant_under3";
elMap.panelHem.value = "250";
elMap.panelChest.value = "280";
elMap.panelLength.value = "310";
elMap.panelRib.value = "6";
elMap.panelRibKind.value = "rib_1x1";
elMap.panelNeckWidth.value = "0";
elMap.panelNeckDepth.value = "0";
elMap.panelShoulderPairs.value = "0";
elMap.panelTexture.value = "stockinette";
elMap.panelGaugeWales.value = "16.5";
elMap.panelGaugeCourses.value = "22";
elMap.panelGaugeRelaxed.checked = false;
elMap.pulloverMachine.value = "hand-knit";
elMap.pulloverAgeClass.value = "child3_to14";
elMap.pulloverChest.value = "560";
elMap.pulloverHem.value = "520";
elMap.pulloverBodyLength.value = "320";
elMap.pulloverArmhole.value = "120";
elMap.pulloverSleeveLength.value = "240";
elMap.pulloverCuff.value = "150";
elMap.pulloverNeckWidth.value = "120";
elMap.pulloverFrontNeckDepth.value = "0";
elMap.pulloverBackNeckDepth.value = "0";
elMap.pulloverBodyRib.value = "0";
elMap.pulloverCuffRib.value = "0";
elMap.pulloverRibKind.value = "rib_1x1";
elMap.pulloverTexture.value = "stockinette";
elMap.pulloverSecondaryCarrier.value = "";
elMap.pulloverSecondaryYarn.value = "merino-contrast";
elMap.pulloverStripePrimary.value = "2";
elMap.pulloverStripeSecondary.value = "2";
elMap.pulloverFairIsleMotif.value = ".#.#\n#.#.";
elMap.pulloverFairIsleTrapFloats.checked = true;
elMap.pulloverSeamTolerance.value = "6";
elMap.pulloverGaugeWales.value = "15";
elMap.pulloverGaugeCourses.value = "20";
elMap.pulloverGaugeRelaxed.checked = false;
elMap.exportMachine.value = "kniterate-7e";
elMap.exportKind.value = "saved";
elMap.exportShapeMode.value = "guided";
elMap.shapeName.value = "synthetic-guided-shape";
elMap.shapeAgeClass.value = "";
elMap.shapeYarn.value = "";
elMap.shapeCarrier.value = "1";
elMap.shapeCam.value = "7";
elMap.shapeMaxIdtFlips.value = "1024";
elMap.shapeDrawstring.checked = false;
elMap.shapeGaugeMode.value = "automatic";
elMap.shapeGaugeWales.value = "20";
elMap.shapeGaugeCourses.value = "25";
elMap.shapeGaugeRelaxed.checked = false;
elMap.exportBodyDesignMode.value = "file";
elMap.bodyDesign_garment.value = "pullover";
elMap.drapeSkinning.value = "lbs";
elMap.drapeHands.value = "wrist";
elMap.drapeFeet.value = "ankle";
elMap.drapeNewtonStrategy.value = "projected_newton";
elMap.drapeNedoIterations.value = "8";
elMap.drapeIntegrator.value = "implicit_euler";
elMap.drapeRhoInf.value = "0";
elMap.drapeBendingModel.value = "quadratic";
elMap.drapeAirDrag.checked = false;
elMap.drapeRayleighMembraneS.value = "0";
elMap.drapeRayleighBendingS.value = "0";
elMap.drapeAdaptiveBarrier.checked = false;
elMap.drapeTimeSubdivision.checked = false;
elMap.dyeMachine.value = "piezo-cmyk";
elMap.dyeKnitMachine.value = "";
elMap.dyeTransportModel.value = "gaussian_capillary";
elMap.dyeAgeClass.value = "calibration_swatch_only";
elMap.dyePreset.value = "horizon";
elMap.dyeMode.value = "circular";
elMap.dyeRegime.value = "auto";
elMap.dyeCourses.value = "6";
elMap.dyeWales.value = "6";
elMap.dyeEps.value = "0.002";
elMap.dyeSigma.value = "0.015";
elMap.dyeWick.value = "1.5";
elMap.dyeExportKind.value = "swatch";
elMap.dyeExportMachine.value = "piezo-cmyk";
elMap.dyeExportYarn.value = "cotton-120tex";
elMap.shellKind.value = "anny";
elMap.shellRegion.value = "left_sleeve";
elMap.shellPose.value = "drape";
elMap.shellSkinning.value = "lbs";
elMap.shellTorsoEase.value = "12";
elMap.shellLimbEase.value = "8";
elMap.shellMinClearance.value = "2";
elMap.shellAllowNegativeEase.checked = false;
elMap.inspectWaste.value = "0";
const paretoTbody = new MockEl("tbody");

const posted = [];
const activeUrls = new Set();
const blobByUrl = new Map();
let nextUrl = 0;
let workerInstance = null;
const windowHandlers = {};

const ctx = vm.createContext({
  BODY_KNIT_FIELDS, buildBodyKnitInput,
  JSON, Number, String, Boolean, Error, Map, WeakMap, Set, Math, Array, Object, Uint8Array, TextEncoder, TextDecoder,
  atob, btoa,
  Blob,
  DOMParser: class {
    parseFromString(src) {
      const s = String(src || "");
      const makeNode = (tag, attrs = [], textContent = "") => ({
        nodeName: tag,
        localName: tag,
        namespaceURI: attrs.find((a) => a.name === "xmlns")?.value || null,
        attributes: attrs,
        textContent,
      });
      const tags = [];
      const tagRe = /<([a-zA-Z_][\w:-]*)([^>]*)>/g;
      let m;
      while ((m = tagRe.exec(s)) !== null) {
        const attrs = [];
        const attrRe = /([a-zA-Z_][\w:-]*)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
        let am;
        while ((am = attrRe.exec(m[2])) !== null) {
          attrs.push({ name: am[1], value: am[2] ?? am[3] ?? "" });
        }
        let textContent = "";
        if (!m[2].trimEnd().endsWith("/")) {
          const closeIdx = s.indexOf(`</${m[1]}`, m.index + m[0].length);
          if (closeIdx !== -1) {
            textContent = s.slice(m.index + m[0].length, closeIdx);
          }
        }
        tags.push(makeNode(m[1], attrs, textContent));
      }
      const root = tags[0] || null;
      return {
        documentElement: root,
        querySelectorAll: () => tags.slice(1),
      };
    }
  },
  URL: {
    createObjectURL: (blob) => { const u = `blob:knit-${++nextUrl}`; activeUrls.add(u); blobByUrl.set(u, blob); return u; },
    revokeObjectURL: (u) => { activeUrls.delete(u); blobByUrl.delete(u); },
  },
  Worker: class {
    constructor(url) { this.url = url; workerInstance = this; }
    postMessage(m) { posted.push(m); }
    terminate() { this.terminated = true; }
  },
  document: {
    getElementById: (id) => elMap[id] || null,
    querySelector: (sel) => (sel === "#dyeParetoTable tbody" ? paretoTbody : null),
    createElement: (tag) => new MockEl(tag),
    importNode: (node) => node,
  },
  window: {
    addEventListener: (name, fn) => { windowHandlers[name] = fn; },
  },
});

async function checkBehavior() {
vm.runInContext(pageScript, ctx);
assert(workerInstance, "knit-page.js must construct a Worker");
workerInstance.onmessage({ data: { type: "ready" } });
assert.equal(elMap.runSwatch.disabled, false);
assert.equal(elMap.runPullover.disabled, false);
assert.equal(elMap.runExport.disabled, false);

// Untouched editors follow the selected profile's uncalibrated priors; edits retain their exact values.
for (const [prefix, initialMachine, initialWales, initialCourses] of [
  ["panel", "kniterate-7e", "16.5", "22"], ["pullover", "hand-knit", "15", "20"],
]) {
  const machine = elMap[`${prefix}Machine`];
  const wales = elMap[`${prefix}GaugeWales`];
  const courses = elMap[`${prefix}GaugeCourses`];
  assert.equal(wales.value, initialWales);
  assert.equal(courses.value, initialCourses);
  for (const [profile, expectedWales, expectedCourses] of [
    ["kniterate-7e", "16.5", "22"], ["brother-kh930-ayab", "13.5", "18"], ["brother-kh270-ayab", "6.5", "9"],
    ["generic-vbed-12e", "28.5", "38"], ["generic-slider-12e", "28.5", "38"], ["hand-knit", "15", "20"],
    ["shima-seiki-12e-handoff", "28.5", "38"], ["stoll-12e-handoff", "28.5", "38"],
  ]) {
    machine.value = profile;
    machine.handlers.change();
    assert.equal(wales.value, expectedWales, `${prefix}: ${profile} stitch prior`);
    assert.equal(courses.value, expectedCourses, `${prefix}: ${profile} row prior`);
    assert.equal(elMap[`${prefix}GaugeRelaxed`].checked, false, "a profile prior must never imply washed gauge");
    assert.equal(elMap[`${prefix}GaugeYarnTex`].value, "");
    assert.equal(elMap[`${prefix}GaugeThickness`].value, "");
  }
  machine.value = initialMachine;
  machine.handlers.change();
  wales.handlers.input();
  machine.value = "generic-vbed-12e";
  machine.handlers.change();
  assert.equal(wales.value, initialWales, "an explicitly entered count matching a prior must still be retained");
  assert.equal(courses.value, initialCourses, "one gauge edit preserves the gauge as a whole");
  machine.value = initialMachine;
  machine.handlers.change();
}

// Reject invalid cam tokens rather than silently dropping them.
elMap.swatchCams.value = "5.0, oops, 7.0";
elMap.runSwatch.handlers.click();
assert.equal(posted.length, 0, "invalid cam token must refuse before postMessage");
assert.equal(elMap.error.hidden, false);
assert.match(elMap.error.textContent, /Invalid cam setting/);

// Reject oversized dye grids BEFORE allocating buildPresetPixels().
elMap.dyeCourses.value = "999999";
elMap.runDye.handlers.click();
assert.equal(posted.length, 0, "oversized dye grid must refuse before allocation");
assert.match(elMap.error.textContent, /between 2 and 40/);

// Restore valid dye inputs, submit two requests, verify stale refusal does not clobber newer result,
// and verify controller_export_refusal surfaces explicitly instead of wearable Exp-4 message.
elMap.dyeCourses.value = "4";
elMap.dyeWales.value = "4";
elMap.runDye.handlers.click();
elMap.runDye.handlers.click();
assert.equal(posted.length, 2);
assert.equal(elMap.cancelDye.disabled, false, "queued dye optimizations must remain cancellable");
const rawRustDyeProgram = '{\n  "name": "test",\n  "exact_float": 1.0000\n}\n';
const rawRustDyeReceipt = '{\n  "schema": "ftx-dye-uncertainty/1",\n  "exact_float": 0.5000\n}\n';
const [req1, req2] = posted;
assert.deepEqual(JSON.parse(JSON.stringify(req2.payload.transport_model)), { model: "gaussian_capillary" });
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: req2.request,
    result: {
      stage1_transport_model: "gaussian_capillary_surrogate",
      grid: [4, 4],
      delta_e00_p50: 1.2,
      delta_e00_p95: 2.3,
      gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40,
      coherent_horizon_flatbed_stitches: 35,
      iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]),
      pareto_regimes: [
        { regime: "stripes", feasible: true, expected_delta_e00_p95: 2.3, complexity_rank: 1, rationale: "ok", fidelity_complexity_dominated_by: [] },
        { regime: "pooling", feasible: true, expected_delta_e00_p95: 2.5, complexity_rank: 2, fidelity_complexity_dominated_by: ["stripes"] },
        { regime: "fiducial", feasible: false, refusal_reason: "sensor unavailable" },
      ],
      program: { name: "test" },
      program_json: rawRustDyeProgram,
      uncertainty_receipt: {
        schema: "ftx-dye-uncertainty/1",
        four_claims: { color_fidelity_claimed: false },
        gating_flags: ["uncalibrated_optics"],
      },
      uncertainty_receipt_json: rawRustDyeReceipt,
      controller_gcode: null,
      controller_export_refusal: { code: "material_process_hazard", message: "oven dwell below minimum" },
      hardware_execution_authorized: false,
      physical_dyeing_validated: false,
    },
  },
});
assert.match(elMap.dyePre.textContent, /Controller export refused \[material_process_hazard\]: oven dwell below minimum/);
assert.match(elMap.dyeMetrics.textContent, /transport=gaussian_capillary_surrogate/);
assert.match(elMap.dyeMetrics.textContent, /color_fidelity_claimed=false/);
assert.match(elMap.dyeMetrics.textContent, /uncalibrated_optics/);
assert.equal(paretoTbody.children[0].children[4].textContent, "On frontier");
assert.equal(paretoTbody.children[1].children[4].textContent, "Dominated by stripes");
assert.equal(paretoTbody.children[2].children[4].textContent, "Unranked");
const dyeProgramLink = elMap.dyeDownloads.children.find((a) => a.download === "dye_program.json");
const dyeReceiptLink = elMap.dyeDownloads.children.find((a) => a.download === "dye_uncertainty_receipt.json");
assert(dyeProgramLink && dyeReceiptLink, "dye result must render dye_program.json and dye_uncertainty_receipt.json");
assert.equal(await blobByUrl.get(dyeProgramLink.href).text(), rawRustDyeProgram, "dye_program.json must preserve exact Rust string");
assert.equal(await blobByUrl.get(dyeReceiptLink.href).text(), rawRustDyeReceipt, "dye_uncertainty_receipt.json must preserve exact Rust string");
assert.equal(activeUrls.size, 2);
assert.equal(elMap.cancelDye.disabled, false, "a newer result must not hide an older outstanding optimization");

// Stale refusal for req1 must NOT overwrite req2's clean status or raise error banner.
workerInstance.onmessage({
  data: { type: "refusal", kind: "dye", request: req1.request, code: "out_of_range", message: "stale failure" },
});
assert.equal(elMap.error.hidden, true, "stale refusal must be ignored");
assert.equal(elMap.knitStatus.textContent, "Completed dye.");
assert.equal(elMap.cancelDye.disabled, true, "a stale terminal reply must retire its own pending optimization");

// Refusal on unsupported claim withdraws prior downloads; switching transport model sends lifted porous_yarn_pde.
elMap.runDye.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: posted.at(-1).request,
    result: {
      grid: [4, 4],
      delta_e00_p50: 1.0,
      delta_e00_p95: 2.0,
      gamut_floor_delta_e00: 0.3,
      coherent_horizon_circular_stitches: 40,
      coherent_horizon_flatbed_stitches: 35,
      iterations: 4,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]),
      pareto_regimes: [],
      program_json: rawRustDyeProgram,
      hardware_execution_authorized: true,
      physical_dyeing_validated: false,
    },
  },
});
assert.match(elMap.error.textContent, /unsupported dye claim/);
assert.equal(elMap.dyeOut.hidden, true);
assert.equal(elMap.dyeDownloads.children.length, 0);

elMap.dyeTransportModel.value = "porous_yarn_pde";
elMap.dyeTransportModel.handlers.change();
assert.equal(elMap.dyeOut.hidden, true, "editing dye inputs must withdraw prior downloads");
assert.equal(activeUrls.size, 0, "editing dye inputs must revoke prior dye blob URLs");
elMap.runDye.handlers.click();
const porousDyeReq = posted.at(-1);
assert.deepEqual(JSON.parse(JSON.stringify(porousDyeReq.payload.transport_model)), { model: "porous_yarn_pde", n_steps: 6, total_time_s: 1.0 });
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: porousDyeReq.request,
    result: {
      stage1_transport_model: "lifted_fs_transport_porous_pde",
      grid: [4, 4],
      delta_e00_p50: 1.1,
      delta_e00_p95: 2.1,
      gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40,
      coherent_horizon_flatbed_stitches: 35,
      iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]),
      pareto_regimes: [],
      program: { name: "porous" },
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      schedule_csv: "s_m,v\n0,0.08\n",
      controller_gcode: "G21\nM2\n",
      cert: { hardware_execution_authorized: false },
      cert_json: '{"hardware_execution_authorized":false}\n',
      hardware_execution_authorized: false,
      physical_dyeing_validated: false,
    },
  },
});
assert.match(elMap.dyeMetrics.textContent, /transport=lifted_fs_transport_porous_pde/);
assert(elMap.dyeDownloads.children.some((a) => a.download === "dye_cert.json"));
// Stale WASM silently returning gaussian_capillary_surrogate when porous_yarn_pde was requested must fail closed.
elMap.runDye.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: posted.at(-1).request,
    result: {
      stage1_transport_model: "gaussian_capillary_surrogate",
      grid: [4, 4],
      delta_e00_p50: 1.1,
      delta_e00_p95: 2.1,
      gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40,
      coherent_horizon_flatbed_stitches: 35,
      iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]),
      pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false,
      physical_dyeing_validated: false,
    },
  },
});
assert.match(elMap.error.textContent, /Stage-1 transport 'gaussian_capillary_surrogate' instead of requested 'lifted_fs_transport_porous_pde'/);
assert.equal(elMap.dyeOut.hidden, true);
assert.equal(elMap.dyeDownloads.children.length, 0);
elMap.dyeTransportModel.value = "gaussian_capillary";

// SVG sanitizer accepts safe SVG charts and refuses event handlers, foreignObject, and javascript: hrefs.
elMap.runPanel.handlers.click();
const panelReqSafe = posted[posted.length - 1];
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "panel",
    request: panelReqSafe.request,
    result: {
      chart_svg: '<svg viewBox="0 0 10 10"><rect width="10" height="10"/></svg>',
      pattern_json: '{"name":"safe panel"}\n',
      instructions_text: "# ok",
      stitch_count: 10,
      short_row_turns: 0,
      doc_sha256: "0123456789abcdef0123456789abcdef",
      svg_checks_passed: true,
      fit_claimed: false,
      metadata: {},
    },
  },
});
assert.equal(elMap.error.hidden, true, "safe SVG must render without error");
assert.equal(elMap.panelSvgBox.children.length, 1);

for (const unsafeSvg of [
  '<svg xmlns="urn:fabric-pattern:export:1"><rect/></svg>',
  '<svg onload="alert(1)"><rect/></svg>',
  '<svg><foreignObject><div/></foreignObject></svg>',
  '<svg><a href="javascript:alert(1)"></a></svg>',
  '<svg><use xlink:href="data:image/svg+xml,boom"/></svg>',
]) {
  elMap.runPanel.handlers.click();
  const reqBad = posted[posted.length - 1];
  workerInstance.onmessage({
    data: {
      type: "result",
      kind: "panel",
      request: reqBad.request,
      result: {
        chart_svg: unsafeSvg,
        pattern_json: '{"name":"unsafe chart"}\n',
        instructions_text: "# bad",
        stitch_count: 10,
        short_row_turns: 0,
        doc_sha256: "0123456789abcdef0123456789abcdef",
        svg_checks_passed: true,
        fit_claimed: false,
        metadata: {},
      },
    },
  });
  assert.equal(elMap.error.hidden, false, `unsafe SVG must refuse: ${unsafeSvg}`);
  assert.match(elMap.error.textContent, /Refused malformed or unsafe SVG/);
}

// Auto regime chooses regime1_a_stripes for 1D sunset gradient, regime1_b_circular_pooling for flatbed checker
// (compatible with built-in sensorless dye rigs), and passes explicit regime2_fiducial_synced through verbatim.
elMap.dyePreset.value = "sunset";
elMap.dyeMode.value = "flatbed";
elMap.dyeRegime.value = "auto";
elMap.runDye.handlers.click();
assert.equal(posted.at(-1).payload.regime, "regime1_a_stripes");

elMap.dyePreset.value = "checker";
elMap.dyeMode.value = "flatbed";
elMap.dyeRegime.value = "auto";
elMap.runDye.handlers.click();
const flatbedReq = posted.at(-1);
assert.equal(flatbedReq.payload.is_circular, false);
assert.equal(flatbedReq.payload.regime, "regime1_b_circular_pooling");

elMap.dyeRegime.value = "regime2_fiducial_synced";
elMap.runDye.handlers.click();
const r2DyeReq = posted.at(-1);
assert.equal(r2DyeReq.payload.regime, "regime2_fiducial_synced");
assert.equal(elMap.dyeDownloads.children.length, 0, "starting a new dye optimization must withdraw prior downloads immediately");
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: r2DyeReq.request,
    result: {
      stage1_transport_model: "gaussian_capillary_surrogate",
      grid: [4, 4],
      delta_e00_p50: 1.0,
      delta_e00_p95: 2.0,
      gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40,
      coherent_horizon_flatbed_stitches: 35,
      iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]),
      pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false,
      physical_dyeing_validated: false,
    },
  },
});
assert.equal(elMap.dyeDownloads.children.length, 2);

// Kniterate retains useful Knitout and source identity without offering an unqualified .kc file.
elMap.swatchCams.value = "5.0,7.0";
elMap.swatchMaterialSha256.value = "a".repeat(64);
elMap.runSwatch.handlers.click();
const kniterateReq = posted.at(-1);
assert.equal(kniterateReq.payload.material_sha256, "a".repeat(64));
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "swatch",
    request: kniterateReq.request,
    result: {
      knitout_text: ";!knitout-2\n",
      pattern_json: '{ "gauge": 0.1234567890123456789 }\r\n',
      kc_text: null,
      machine_executable: false,
      backend_export_refusal: {
        code: "unqualified_process",
        message: "Kniterate conversion requires an independent backend",
        repairs: ["Convert the verified Knitout file with the official backend."],
      },
      chart_svg: "<svg></svg>",
      cert: { hardware_execution_authorized: false },
      qualification_template: { material_sha256: "a".repeat(64) },
    },
  },
});
assert(elMap.swatchDownloads.children.some((a) => a.download === "swatch.k"));
assert(!elMap.swatchDownloads.children.some((a) => a.download === "swatch.kc"));
assert(elMap.swatchDownloads.children.some((a) => a.download === "backend_export_refusal.json"));
assert.match(elMap.swatchPre.textContent, /Machine conversion required/);
const swatchPatternLink = elMap.swatchDownloads.children.find((a) => a.download === "swatch.knit.json");
assert(swatchPatternLink, "swatch must supply its reusable pattern JSON");
assert.equal(await blobByUrl.get(swatchPatternLink.href).text(), '{ "gauge": 0.1234567890123456789 }\r\n', "saved swatch JSON must remain byte-for-byte identical");

// A real KCode result needs an exact source-bound verification and stays hardware-unqualified.
const kcodeResult = {
  knitout_text: ";!knitout-2\n",
  knitout_sha256: "b".repeat(64),
  pattern_json: '{"name":"KCode swatch"}\n',
  kc_text: "HOME\nRACK:0\n// fixture response\n",
  kc_sha256: "c".repeat(64),
  kcode_verification: {
    schema: "ftx-kniterate-readback/1",
    program_sha256: "b".repeat(64),
    kc_sha256: "c".repeat(64),
    hardware_execution_authorized: false,
    takedown: { kc_sha256: "c".repeat(64), machine_sha256: "e".repeat(64), physical_takedown_calibrated: false },
  },
  machine_executable: false,
  backend_export_refusal: null,
  chart_svg: "<svg></svg>",
  cert: { hardware_execution_authorized: false, machine_sha256: "e".repeat(64) },
  qualification_template: {},
};
elMap.runSwatch.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "swatch", request: posted.at(-1).request, result: kcodeResult } });
assert(elMap.swatchDownloads.children.some((a) => a.download === "swatch.kc"));
assert(elMap.swatchDownloads.children.some((a) => a.download === "kcode_verification.json"));
assert.match(elMap.swatchPre.textContent, /KCode pass and needle read-back verified/);
elMap.runSwatch.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "swatch", request: posted.at(-1).request,
  result: { ...kcodeResult, kcode_verification: { ...kcodeResult.kcode_verification, kc_sha256: "d".repeat(64) } } } });
assert.equal(elMap.swatchDownloads.children.length, 0);
assert.match(elMap.error.textContent, /source-bound read-back/);

// An old bundle's invented .kc result must withdraw all prior swatch downloads.
elMap.runSwatch.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "swatch",
    request: posted.at(-1).request,
    result: { knitout_text: ";!knitout-2\n", kc_text: "GRIPPER_IN 1", chart_svg: "<svg></svg>" },
  },
});
assert.equal(elMap.swatchDownloads.children.length, 0);
assert.match(elMap.error.textContent, /Rebuild and reload/);

// Brother AYAB swatch refuses missing operator instructions/schedule and renders complete manual kit.
elMap.swatchCams.value = "4.0,6.0";
elMap.swatchMachine.value = "brother-kh930-ayab";
elMap.runSwatch.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "swatch",
    request: posted.at(-1).request,
    result: {
      knitout_text: ";!knitout-2\n",
      machine_executable: false,
      pattern_json: '{"name":"AYAB swatch"}\n',
      ayab_png_base64: Buffer.from("\x89PNG\r\n\x1a\n", "binary").toString("base64"),
      ayab_checklist: { schema: "ftx-ayab-checklist/1", automated_needle_selection: false },
      chart_svg: "<svg></svg>",
      cert: { hardware_execution_authorized: false },
      qualification_template: {},
    },
  },
});
assert.equal(elMap.swatchDownloads.children.length, 0, "AYAB swatch without operator instructions must refuse");
assert.match(elMap.error.textContent, /missing its operator instructions or pass schedule/);

elMap.runSwatch.handlers.click();
const swatchReq = posted.at(-1);
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "swatch",
    request: swatchReq.request,
    result: {
      knitout_text: ";!knitout-2\n",
      machine_executable: false,
      pattern_json: '{"name":"AYAB swatch"}\n',
      ayab_png_base64: Buffer.from("\x89PNG\r\n\x1a\n", "binary").toString("base64"),
      ayab_checklist: { schema: "ftx-ayab-checklist/1", automated_needle_selection: false },
      ayab_instructions_text: "# Brother AYAB manual knitting instructions\n",
      ayab_schedule_csv: "pass,direction,dial\n1,R->L,4.0\n",
      chart_svg: "<svg></svg>",
      cert: { hardware_execution_authorized: false },
      qualification_template: {},
    },
  },
});
assert(
  elMap.swatchDownloads.children.some((a) => a.download === "swatch_ayab.png"),
  "Brother AYAB swatch must render swatch_ayab.png download link"
);
assert(
  elMap.swatchDownloads.children.some((a) => a.download === "ayab_instructions.txt"),
  "Brother AYAB swatch must render ayab_instructions.txt download link"
);
assert(
  elMap.swatchDownloads.children.some((a) => a.download === "ayab_schedule.csv"),
  "Brother AYAB swatch must render ayab_schedule.csv download link"
);

// Tier-B Stoll 12E swatch renders vendor_handoff_manifest.json download link.
elMap.swatchMachine.value = "stoll-12e-handoff";
elMap.swatchCams.value = "10.0,12.0";
elMap.runSwatch.handlers.click();
const stollReq = posted.at(-1);
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "swatch",
    request: stollReq.request,
    result: {
      knitout_text: ";!knitout-2\n",
      machine_executable: false,
      pattern_json: '{"name":"Stoll swatch"}\n',
      vendor_handoff_manifest: { schema: "ftx-vendor-handoff/1", machine_executable: false },
      chart_svg: "<svg></svg>",
      cert: { hardware_execution_authorized: false },
      qualification_template: {},
    },
  },
});
assert(
  elMap.swatchDownloads.children.some((a) => a.download === "vendor_handoff_manifest.json"),
  "Tier-B swatch must render vendor_handoff_manifest.json download link"
);

// A supported straight-top panel preserves actual dimensions and does not invent a neckline.
elMap.runPanel.handlers.click();
const defaultPanel = posted.at(-1).payload.panel;
assert.equal(defaultPanel.armhole_depth_mm, 95);
assert.equal(defaultPanel.armhole_inset_total_mm, 36);
assert.equal(defaultPanel.neck_width_mm, 0);
assert.equal(defaultPanel.neck_depth_mm, 0);
assert.equal(posted.at(-1).payload.shoulder_short_row_pairs, 0);

// Measured neckline requests retain the user's exact values and explain the actual construction.
elMap.panelNeckWidth.value = "93.25";
elMap.panelNeckDepth.value = "26.5";
elMap.panelShoulderPairs.value = "2";
elMap.runPanel.handlers.click();
const neckPanelRequest = posted.at(-1);
assert.equal(neckPanelRequest.payload.panel.neck_width_mm, 93.25);
assert.equal(neckPanelRequest.payload.panel.neck_depth_mm, 26.5);
assert.equal(neckPanelRequest.payload.shoulder_short_row_pairs, 2);
workerInstance.onmessage({ data: {
  type: "result", kind: "panel", request: neckPanelRequest.request,
  result: {
    stitch_count: 120,
    pattern_json: '{"neck_width_mm":93.25,"neck_depth_mm":26.5}\n',
    doc_sha256: "0123456789abcdef", svg_checks_passed: true, fit_claimed: false,
    chart_svg: "<svg></svg>", instructions_text: "Finish held center loops manually.",
    metadata: {
      neckline_construction: "held_center_tuck_anchored_shoulders",
      manual_finishing: "Finish held center loops manually.",
    },
  },
} });
assert.match(elMap.panelSummary.textContent, /tuck-anchored shoulder short rows and held center neckline loops; manual finishing required/);
assert.match(elMap.panelPre.textContent, /Finish held center loops manually/);

for (const [width, depth, reason] of [
  ["NaN", "26.5", /finite number/],
  ["93.25", "Infinity", /finite number/],
  ["-1", "26.5", /nonnegative/],
  ["280", "26.5", /smaller than/],
  ["93.25", "310", /smaller than/],
  ["93.25", "0", /both a positive width and drop/],
]) {
  const beforeInvalidNeck = posted.length;
  elMap.panelNeckWidth.value = width;
  elMap.panelNeckDepth.value = depth;
  elMap.runPanel.handlers.click();
  assert.equal(posted.length, beforeInvalidNeck, "invalid neckline input must refuse before posting");
  assert.match(elMap.error.textContent, reason);
  assert.equal(elMap.panelDownloads.children.length, 0, "a refused neckline must withdraw the old panel downloads");
}

// Rust still decides the quantized shoulder span and carrier feasibility; display its refusal.
elMap.panelNeckWidth.value = "260";
elMap.panelNeckDepth.value = "26.5";
elMap.runPanel.handlers.click();
const unsupportedNeck = posted.at(-1);
assert.equal(unsupportedNeck.payload.panel.neck_width_mm, 260, "the browser must not silently shrink a requested opening");
workerInstance.onmessage({ data: {
  type: "refusal", kind: "panel", request: unsupportedNeck.request, code: "out_of_range",
  message: "neck opening must fit strictly inside the remaining shoulder span",
} });
assert.match(elMap.error.textContent, /remaining shoulder span/);
assert.equal(elMap.panelDownloads.children.length, 0);
elMap.panelNeckWidth.value = "0";
elMap.panelNeckDepth.value = "0";
elMap.panelShoulderPairs.value = "0";
elMap.panelTexture.value = "stockinette";

// Single-bed rib requests remain visible and refuse, rather than silently turning into jersey.
const beforeUnsupportedRib = posted.length;
elMap.panelMachine.value = "brother-kh930-ayab";
elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeUnsupportedRib);
assert.equal(elMap.panelRib.value, "6");
assert.match(elMap.error.textContent, /Set Rib Hem Courses to zero/);
elMap.panelRib.value = "0";
elMap.runPanel.handlers.click();
assert.equal(posted.at(-1).payload.panel.rib_hem_courses, 0);
elMap.panelMachine.value = "kniterate-7e";
elMap.panelRib.value = "6";
elMap.panelHem.value = "120";
elMap.panelChest.value = "120";
elMap.panelLength.value = "150";
elMap.runPanel.handlers.click();
const smallPanelReq = posted.at(-1);
assert.equal(smallPanelReq.payload.panel.neck_width_mm, 0, "small panel must retain the supported straight top");
assert(smallPanelReq.payload.panel.armhole_depth_mm < 60, "small panel armhole_depth_mm must scale below panel length");
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "panel",
    request: smallPanelReq.request,
    result: {
      stitch_count: 120,
      pattern_json: '{ "stitches": 120, "measure": 1.0000000000000001 }\n',
      short_row_turns: 0,
      doc_sha256: "abcdef0123456789",
      svg_checks_passed: true,
      fit_claimed: false,
      chart_svg: "<svg></svg>",
      instructions_text: "Row 1: knit",
      metadata: { pathway: "measured_fully_fashioned_panel" },
    },
  },
});
assert.equal(elMap.panelDownloads.children.length, 4, "panel preview must include its reusable pattern document");
const panelPatternLink = elMap.panelDownloads.children.find((a) => a.download === "panel.knit.json");
assert.equal(await blobByUrl.get(panelPatternLink.href).text(), '{ "stitches": 120, "measure": 1.0000000000000001 }\n', "saved panel JSON must retain exact numeric text");

// A changed construction withdraws the old saved graph, including late worker replies.
elMap.panelIncreases.value = "connected";
elMap.panelIncreases.handlers.input();
assert.equal(elMap.panelOut.hidden, true);
assert.equal(elMap.panelDownloads.children.length, 0);
workerInstance.onmessage({ data: { type: "result", kind: "panel", request: smallPanelReq.request, result: {} } });
assert.equal(elMap.panelDownloads.children.length, 0);
assert.equal(elMap.error.hidden, true);
elMap.runPanel.handlers.click();
const splitPanel = posted.at(-1);
assert.equal(splitPanel.payload.connected_increases, true);
workerInstance.onmessage({ data: {
  type: "result", kind: "panel", request: splitPanel.request, result: {
    stitch_count: 30, pattern_json: '{"split_to":{"wale":1}}', doc_sha256: "abcdef0123456789",
    chart_svg: "<svg></svg>", instructions_text: "Retain parent loop.", svg_checks_passed: true,
    fit_claimed: false, metadata: { increase_construction: "connected_split_increases", connected_split_count: "2" },
  },
} });
assert.match(elMap.panelSummary.textContent, /2 connected split increases/);
elMap.panelShoulderPairs.value = "1";
const beforeCombined = posted.length;
elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeCombined);
assert.match(elMap.error.textContent, /positive neck opening/);
elMap.panelNeckWidth.value = "36";
elMap.panelNeckDepth.value = "24";
elMap.panelChest.value = "144";
elMap.runPanel.handlers.click();
const combinedPanel = posted.at(-1);
assert.equal(combinedPanel.payload.connected_increases, true);
assert.equal(combinedPanel.payload.shoulder_short_row_pairs, 1);
assert.equal(combinedPanel.payload.panel.chest_width_mm, 144);
assert.equal(combinedPanel.payload.panel.neck_width_mm, 36);
elMap.panelChest.value = "120";
elMap.panelNeckWidth.value = "0";
elMap.panelNeckDepth.value = "0";
elMap.panelShoulderPairs.value = "0";
elMap.panelTexture.value = "stockinette";
elMap.panelIncreases.value = "cast_on";
elMap.runPanel.handlers.click();
assert.equal("connected_increases" in posted.at(-1).payload, false);
assert.equal("texture" in posted.at(-1).payload, false);

// Stitch Texture Studio forwards selected body texture cleanly and invalidates stale preview on change.
elMap.panelTexture.value = "seed";
elMap.runPanel.handlers.click();
const seedPanelReq = posted.at(-1);
assert.deepEqual(JSON.parse(JSON.stringify(seedPanelReq.payload.texture)), { kind: "seed" });
workerInstance.onmessage({ data: {
  type: "result", kind: "panel", request: seedPanelReq.request, result: {
    stitch_count: 30, pattern_json: '{"stitches":[]}', doc_sha256: "1234567890abcdef",
    chart_svg: "<svg></svg>", instructions_text: "Seed stitch.", svg_checks_passed: true,
    fit_claimed: false, metadata: { stitch_texture: "seed" },
    texture_report: { texture_name: "seed", modified_stitches: 12 },
  },
} });
assert.match(elMap.panelSummary.textContent, /texture seed \(12 stitches modified\)/);
elMap.panelTexture.value = "basketweave";
elMap.panelTexture.handlers.change();
assert.equal(elMap.panelOut.hidden, true, "changing stitch texture must invalidate stale panel output");
assert.equal(elMap.panelColorworkOptions.hidden, true, "single-color textures must keep colorwork options hidden");
elMap.runPanel.handlers.click();
assert.deepEqual(JSON.parse(JSON.stringify(posted.at(-1).payload.texture)), { kind: "basketweave", block_wales: 3, block_courses: 3 });

// 2-color Horizontal Stripes & Stranded Fair Isle toggle colorwork UI, auto-select AYAB Feeder B, and report floats.
const prevPanelRib = elMap.panelRib.value;
elMap.panelMachine.value = "brother-kh930-ayab";
elMap.panelRib.value = "0";
elMap.panelTexture.value = "horizontal_stripes";
elMap.panelTexture.handlers.change();
assert.equal(elMap.panelColorworkOptions.hidden, false);
assert.equal(elMap.panelStripeOptions.hidden, false);
assert.equal(elMap.panelFairIsleOptions.hidden, true);
elMap.panelSecondaryCarrier.value = "";
elMap.panelSecondaryYarn.value = "merino-navy";
elMap.panelStripePrimary.value = "3";
elMap.panelStripeSecondary.value = "2";
elMap.runPanel.handlers.click();
assert.deepEqual(JSON.parse(JSON.stringify(posted.at(-1).payload.texture)), {
  kind: "horizontal_stripes",
  secondary_carrier: "B",
  secondary_yarn_id: "merino-navy",
  primary_courses: 3,
  secondary_courses: 2,
});

elMap.panelTexture.value = "stranded_fair_isle";
elMap.panelTexture.handlers.change();
assert.equal(elMap.panelColorworkOptions.hidden, false);
assert.equal(elMap.panelStripeOptions.hidden, true);
assert.equal(elMap.panelFairIsleOptions.hidden, false);
elMap.panelFairIsleMotif.value = "#   \n #  ";
elMap.panelFairIsleTrapFloats.checked = true;
elMap.runPanel.handlers.click();
const fiPanelReq = posted.at(-1);
assert.deepEqual(JSON.parse(JSON.stringify(fiPanelReq.payload.texture)), {
  kind: "stranded_fair_isle",
  secondary_carrier: "B",
  secondary_yarn_id: "merino-navy",
  motif_rows: ["#   ", " #  "],
  tile_wales: true,
  tile_courses: true,
  trap_long_floats: true,
});
workerInstance.onmessage({ data: {
  type: "result", kind: "panel", request: fiPanelReq.request, result: {
    stitch_count: 48, pattern_json: '{"stitches":[]}', doc_sha256: "abcdef1234567890",
    chart_svg: "<svg></svg>", instructions_text: "Fair Isle.", svg_checks_passed: true,
    fit_claimed: false, metadata: { stitch_texture: "stranded_fair_isle" },
    texture_report: {
      texture_name: "stranded_fair_isle", modified_stitches: 20,
      max_float_mm: 9.0, trapped_float_cells: 4, float_warnings: [],
    },
  },
} });
assert.match(elMap.panelSummary.textContent, /texture stranded_fair_isle \(20 stitches modified, max float 9\.0 mm, 4 trapped cells\)/);
elMap.panelFairIsleMotif.value = "bad\nrow!";
const beforeBadMotif = posted.length;
elMap.panelFairIsleMotif.handlers.input();
assert.equal(elMap.panelOut.hidden, true, "editing Fair Isle motif must invalidate stale panel output");
elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeBadMotif, "malformed Fair Isle motif must refuse before worker dispatch");
assert.match(elMap.error.textContent, /Fair Isle motif rows/);
elMap.panelMachine.value = "kniterate-7e";
elMap.panelRib.value = prevPanelRib;
elMap.panelTexture.value = "stockinette";
elMap.panelTexture.handlers.change();
assert.equal(elMap.panelColorworkOptions.hidden, true);

// Section 2 texture_zone controls refuse orphan/inverted ranges before worker dispatch, forward valid zones,
// expose texture_report download + notes in panelPre, and invalidate stale output on edit.
elMap.panelZoneStart.value = "7";
elMap.panelZoneEnd.value = "";
const beforeBadPanelZone = posted.length;
elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeBadPanelZone, "panel texture_zone without non-stockinette texture must refuse before dispatch");
assert.match(elMap.error.textContent, /non-stockinette stitch texture/);

elMap.panelTexture.value = "horizontal_stripes";
elMap.panelTexture.handlers.change();
elMap.panelSecondaryCarrier.value = "";
elMap.panelSecondaryYarn.value = "merino-contrast";
elMap.panelStripePrimary.value = "2";
elMap.panelStripeSecondary.value = "2";
elMap.panelZoneStart.value = "20";
elMap.panelZoneEnd.value = "10";
elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeBadPanelZone, "panel texture_zone with start > end must refuse before dispatch");
assert.match(elMap.error.textContent, /cannot exceed/);

elMap.panelZoneStart.value = "7";
elMap.panelZoneEnd.value = "24";
elMap.runPanel.handlers.click();
const zonedPanelReq = posted.at(-1);
assert.deepEqual(
  JSON.parse(JSON.stringify(zonedPanelReq.payload.texture_zone)),
  { start_course: 7, end_course: 24 },
  "Section 2 must forward explicit panelZoneStart/panelZoneEnd as payload.texture_zone",
);
workerInstance.onmessage({ data: {
  type: "result", kind: "panel", request: zonedPanelReq.request, result: {
    stitch_count: 52, pattern_json: '{"stitches":[]}', doc_sha256: "1122334455667788",
    chart_svg: "<svg></svg>", instructions_text: "Zoned stripes.", svg_checks_passed: true,
    fit_claimed: false, metadata: { stitch_texture: "horizontal_stripes" },
    texture_report: {
      texture_name: "horizontal_stripes", modified_stitches: 18,
      notes: ["Panel colourwork covers courses 7..=24; split shoulders retain original yarns."],
    },
  },
} });
assert.equal(elMap.panelOut.hidden, false);
assert.ok(
  elMap.panelDownloads.children.some((a) => a.download === "panel_texture_report.json"),
  "Section 2 must offer panel_texture_report.json when texture_report is present",
);
assert.match(elMap.panelPre.textContent, /=== Texture Report ===/);
assert.match(elMap.panelPre.textContent, /Panel colourwork covers courses 7\.\.=24/);
elMap.panelZoneEnd.value = "26";
elMap.panelZoneEnd.handlers.input();
assert.equal(elMap.panelOut.hidden, true, "editing panelZoneEnd must invalidate stale panel output");
elMap.panelZoneStart.value = "";
elMap.panelZoneEnd.value = "";
elMap.panelTexture.value = "stockinette";
elMap.panelTexture.handlers.change();
elMap.runPanel.handlers.click();
assert.equal("texture_zone" in posted.at(-1).payload, false, "blank panelZoneStart/panelZoneEnd must omit texture_zone");

// Border Rib Kind forwards non-default rib_kind on Section 2 panels, invalidates stale previews,
// omits default rib_1x1, and refuses invalid tokens or zero rib hem courses fail-closed.
assert.equal("rib_kind" in posted.at(-1).payload, false, "default rib_1x1 must be omitted from panel payload");
elMap.panelRib.value = "6";
elMap.panelRibKind.value = "rib_2x2";
elMap.runPanel.handlers.click();
const rib2x2PanelReq = posted.at(-1);
assert.equal(rib2x2PanelReq.payload.rib_kind, "rib_2x2");
workerInstance.onmessage({ data: {
  type: "result", kind: "panel", request: rib2x2PanelReq.request, result: {
    stitch_count: 42, pattern_json: '{"stitches":[]}', doc_sha256: "fedcba9876543210",
    chart_svg: "<svg></svg>", instructions_text: "2x2 rib hem.", svg_checks_passed: true,
    fit_claimed: false, metadata: { pathway: "measured_fully_fashioned_panel", rib_kind: "rib_2x2" },
  },
} });
assert.match(elMap.panelSummary.textContent, /rib rib_2x2/);
elMap.panelRibKind.value = "seed";
elMap.panelRibKind.handlers.change();
assert.equal(elMap.panelOut.hidden, true, "changing border rib kind must invalidate stale panel output");
elMap.panelRib.value = "0";
const beforeZeroRibKind = posted.length;
elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeZeroRibKind, "non-default rib_kind with 0 rib courses must refuse before dispatch");
assert.match(elMap.error.textContent, /Border Rib Kind requires Rib Hem Courses > 0/);
elMap.panelRib.value = "6";
elMap.panelRibKind.value = "brioche";
const beforeBadPanelRibKind = posted.length;
elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeBadPanelRibKind, "unknown panel rib_kind must refuse before dispatch");
assert.match(elMap.error.textContent, /Border Rib Kind must be rib_1x1, rib_2x2, garter, or seed/);
elMap.panelRibKind.value = "rib_1x1";
elMap.panelRib.value = prevPanelRib;

// Saved documents and their sealed evidence cross the browser boundary as original text.
const rawPattern = ' \r\n{"measure":1.0000000000000001,"id":18446744073709551615,"name":"écharpe"}\r\n';
const rawQualification = '{\n  "sample": 0.123456789012345678901, "sealed": true\n}\n';
const rawReceipt = '{"residual":1.234567890123456789e-12,"sealed_sha256":"abc"}\r\n';
const localFile = (text) => new Blob([text], { type: "application/json" });
const deferredFile = (size, start) => ({
  size,
  arrayBuffer: () => new Promise((resolve, reject) => {
    start(text => resolve(new TextEncoder().encode(text).buffer), reject);
  }),
});
// Manual gauge reaches both drafters without invented density, thickness or washing.
for (const prefix of ["panel", "pullover"]) {
  const run = elMap[prefix === "panel" ? "runPanel" : "runPullover"];
  await run.handlers.click();
  assert.equal(posted.at(-1).payload.gauge.wales_per_100mm, prefix === "panel" ? 16.5 : 15);
  assert.equal(posted.at(-1).payload.gauge.courses_per_100mm, prefix === "panel" ? 22 : 20);
  elMap[`${prefix}GaugeWales`].value = "18.75";
  elMap[`${prefix}GaugeCourses`].value = "2.65e1";
  elMap[`${prefix}GaugeWales`].handlers.input();
  const machine = elMap[`${prefix}Machine`];
  const originalMachine = machine.value;
  machine.value = "brother-kh270-ayab";
  machine.handlers.change();
  assert.equal(elMap[`${prefix}GaugeWales`].value, "18.75");
  assert.equal(elMap[`${prefix}GaugeCourses`].value, "2.65e1");
  machine.value = originalMachine;
  machine.handlers.change();
  await run.handlers.click();
  const request = posted.at(-1);
  assert.equal(request.type, prefix);
  assert.equal((request.payload.panel || request.payload.spec).yarn_id, "workbench-yarn");
  assert.deepEqual(JSON.parse(JSON.stringify(request.payload.gauge)), {
    needle_pitch_mm: prefix === "panel" ? 25.4 / 7 : 4,
    wales_per_100mm: 18.75,
    courses_per_100mm: 26.5,
    relaxed_after_wash: false,
  });
  elMap[`${prefix}GaugeYarnTex`].value = "145.5";
  elMap[`${prefix}GaugeThickness`].value = ".85";
  elMap[`${prefix}GaugeRelaxed`].checked = true;
  await run.handlers.click();
  assert.equal(posted.at(-1).payload.gauge.yarn_tex, 145.5);
  assert.equal(posted.at(-1).payload.gauge.thickness_mm, 0.85);
  assert.equal(posted.at(-1).payload.gauge.relaxed_after_wash, true);
  for (const [suffix, bad] of [["Wales", ""], ["Wales", "0"], ["Courses", "NaN"],
    ["Courses", "0x20"], ["YarnTex", "-1"], ["Thickness", "Infinity"]]) {
    const input = elMap[`${prefix}Gauge${suffix}`];
    const previous = input.value;
    input.value = bad;
    const beforeInvalidGauge = posted.length;
    await run.handlers.click();
    assert.equal(posted.length, beforeInvalidGauge, `${prefix} must reject invalid ${suffix}`);
    assert.match(elMap.error.textContent, /positive finite decimal/);
    input.value = previous;
  }
  elMap[`${prefix}GaugeWales`].value = prefix === "panel" ? "22" : "20";
  elMap[`${prefix}GaugeCourses`].value = prefix === "panel" ? "30" : "25";
  elMap[`${prefix}GaugeYarnTex`].value = "";
  elMap[`${prefix}GaugeThickness`].value = "";
  elMap[`${prefix}GaugeRelaxed`].checked = false;
}
// Swatch-backed panel sizing keeps the exact source file and independent digest together.
const panelRawSwatch = ' \r\n{"yarn_lot_id":"test-lot","value":1.0000000000000001}\r\n';
const panelDigest = "c".repeat(64);
elMap.panelQualification.files = [localFile(panelRawSwatch)];
elMap.panelQualification.handlers.change();
elMap.panelGaugeWales.value = "invalid inactive gauge";
assert.equal(elMap.panelGaugeWales.disabled, true);
const beforeMissingDigest = posted.length;
await elMap.runPanel.handlers.click();
assert.equal(posted.length, beforeMissingDigest);
assert.match(elMap.error.textContent, /independent 64-character/);
elMap.panelMaterialSha256.value = panelDigest;
await elMap.runPanel.handlers.click();
const qualifiedPanel = posted.at(-1);
assert.equal(qualifiedPanel.payload.swatch.qualification_json, panelRawSwatch);
assert.equal(qualifiedPanel.payload.swatch.material_sha256, panelDigest);
assert.equal("gauge" in qualifiedPanel.payload, false);
const qualifiedReply = {
  pattern_json: '{"name":"swatch panel"}\n', doc_sha256: "abcdef0123456789",
  chart_svg: "<svg></svg>", stitch_count: 33, instructions_text: "Knit across.", fit_claimed: false,
  svg_checks_passed: true, metadata: { yarn_lot_id: "test-lot", qualification_sha256: "f".repeat(64) },
  cert: { qualification_sha256: "f".repeat(64), hardware_execution_authorized: false, physical_knitting_validated: false },
};
workerInstance.onmessage({ data: { type: "result", kind: "panel", request: qualifiedPanel.request, result: qualifiedReply } });
assert.match(elMap.panelSummary.textContent, /swatch lot test-lot/);
assert(elMap.panelDownloads.children.some(a => a.download === "panel_cert.json"));
let releasePanelRead;
elMap.panelQualification.files = [deferredFile(32, resolve => { releasePanelRead = resolve; })];
const pendingPanel = elMap.runPanel.handlers.click();
elMap.panelMaterialSha256.handlers.change();
releasePanelRead(panelRawSwatch);
await pendingPanel;
assert.equal(posted.at(-1), qualifiedPanel);
assert.equal(elMap.panelDownloads.children.length, 0);
elMap.panelQualification.files = [{ size: 4 * 1024 * 1024 + 1, arrayBuffer: () => { throw Error("oversized panel evidence read"); } }];
await elMap.runPanel.handlers.click();
assert.match(elMap.error.textContent, /within 4 MiB/);
elMap.panelQualification.files = [localFile("\n".repeat(3 * 1024 * 1024))];
await elMap.runPanel.handlers.click();
assert.match(elMap.error.textContent, /encoded panel request/);
elMap.panelQualification.files = [];
elMap.panelQualification.handlers.change();
assert.equal(elMap.panelGaugeWales.disabled, false);
elMap.panelGaugeWales.value = "22";
elMap.panelMaterialSha256.value = "";
for (const suffix of ["Wales", "Courses", "YarnTex", "Thickness", "Relaxed"]) {
  await elMap.runPanel.handlers.click();
  const current = posted.at(-1);
  workerInstance.onmessage({ data: { type: "result", kind: "panel", request: current.request, result: qualifiedReply } });
  assert.equal(elMap.panelOut.hidden, false);
  elMap[`panelGauge${suffix}`].handlers.input();
  assert.equal(elMap.panelDownloads.children.length, 0, `${suffix} edit withdraws panel downloads`);
  workerInstance.onmessage({ data: { type: "result", kind: "panel", request: current.request, result: qualifiedReply } });
  assert.equal(elMap.panelOut.hidden, true, `${suffix} edit retires old panel results`);
}
const beforeMissingFile = posted.length;
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeMissingFile);
assert.match(elMap.error.textContent, /Choose a saved pattern JSON/);

let oversizedReadCount = 0;
const oversizedFile = (size) => ({ size, arrayBuffer: async () => { oversizedReadCount++; return new ArrayBuffer(0); } });
elMap.exportPattern.files = [oversizedFile(2 * 1024 * 1024)];
elMap.exportQualification.files = [oversizedFile(2 * 1024 * 1024)];
elMap.exportDrapeReceipt.files = [oversizedFile(1)];
await elMap.runExport.handlers.click();
assert.equal(oversizedReadCount, 0, "combined file-size budget must be enforced before reading any file");
assert.equal(posted.length, beforeMissingFile);
assert.match(elMap.error.textContent, /combined 4 MiB budget/);

// Escaping raw text may grow the request beyond the file-size budget; count encoded UTF-8 too.
elMap.exportPattern.files = [localFile("\n".repeat(3 * 1024 * 1024))];
elMap.exportQualification.files = [];
elMap.exportDrapeReceipt.files = [];
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeMissingFile);
assert.match(elMap.error.textContent, /encoded source and evidence request exceeds the 4 MiB budget/);

elMap.exportPattern.files = [localFile(rawPattern)];
elMap.exportQualification.files = [localFile(rawQualification)];
elMap.exportDrapeReceipt.files = [localFile(rawReceipt)];
elMap.exportMaterialSha256.value = "a".repeat(64);
elMap.exportCreated.value = "2026-11-27T14:30";
await elMap.runExport.handlers.click();
const firstExport = posted.at(-1);
assert.equal(firstExport.type, "export");
assert.equal(firstExport.payload.pattern_json, rawPattern);
assert.equal(firstExport.payload.qualification_json, rawQualification);
assert.equal(firstExport.payload.drape_receipt_json, rawReceipt);
assert.equal(firstExport.payload.material_sha256, "a".repeat(64));
assert.equal(firstExport.payload.created, "2026-11-27T14:30");

// A valid empty ZIP with a binary comment detects accidental UTF-8/text conversion of bytes.
const zipBytes = Buffer.alloc(25);
zipBytes.writeUInt32LE(0x06054b50, 0);
zipBytes.writeUInt16LE(3, 20);
zipBytes.set([0, 128, 255], 22);
const exportResult = {
  machine: "kniterate-7e",
  pattern_sha256: "b".repeat(64),
  files: [],
  archive_base64: zipBytes.toString("base64"),
  archive_sha256: "c".repeat(64),
  vm_report: { accepted: true },
  cert: { hardware_execution_authorized: false },
  backend_export_refusal: {
    code: "unqualified_process",
    message: "Kniterate conversion requires an independent backend",
    repairs: ["Convert the verified Knitout file with the official backend."],
  },
  machine_executable: false,
  hardware_execution_authorized: false,
  physical_knitting_validated: false,
  fit_claimed: false,
};
const replyExport = (request, result = exportResult) => workerInstance.onmessage({
  data: { type: "result", kind: "export", request, result },
});
replyExport(firstExport.request);
assert.equal(elMap.exportOut.hidden, false);
assert.match(elMap.exportPre.textContent, /Machine conversion required \[unqualified_process\]/);
assert.match(elMap.exportPre.textContent, /Convert the verified Knitout file with the official backend/);
const archiveLink = elMap.exportDownloads.children[0];
assert.equal(archiveLink.download, "knit-export.zip");
assert.equal(blobByUrl.get(archiveLink.href).type, "application/zip");
assert.deepEqual(Buffer.from(await blobByUrl.get(archiveLink.href).arrayBuffer()), zipBytes, "downloaded ZIP must retain all binary bytes");

// Editing inputs immediately withdraws the previous artifact and invalidates every old reply.
elMap.exportMachine.handlers.change();
assert.equal(elMap.exportOut.hidden, true);
assert.equal(elMap.exportDownloads.children.length, 0);
assert(!activeUrls.has(archiveLink.href), "changing an export input must revoke its old ZIP URL");
const changedStatus = elMap.knitStatus.textContent;
replyExport(firstExport.request);
for (const type of ["refusal", "error"]) {
  workerInstance.onmessage({ data: { type, kind: "export", request: firstExport.request, code: "stale", message: "stale failure" } });
}
assert.equal(elMap.exportDownloads.children.length, 0, "stale success must not recreate downloads");
assert.equal(elMap.knitStatus.textContent, changedStatus);
assert.equal(elMap.error.hidden, true);

for (const id of ["exportPattern", "exportQualification", "exportDrapeReceipt", "exportMaterialSha256", "exportCreated"]) {
  await elMap.runExport.handlers.click();
  replyExport(posted.at(-1).request);
  const url = elMap.exportDownloads.children[0].href;
  elMap[id].handlers.input();
  assert.equal(elMap.exportDownloads.children.length, 0, `${id} edits must withdraw the previous ZIP`);
  assert(!activeUrls.has(url), `${id} edits must revoke the previous ZIP URL`);
}

// File reads are asynchronous: an edited selection must not submit the old in-flight file.
let resolveRead;
elMap.exportPattern.files = [deferredFile(10, resolve => { resolveRead = resolve; })];
const beforePendingRead = posted.length;
const pendingRead = elMap.runExport.handlers.click();
elMap.exportPattern.files = [localFile(rawPattern)];
elMap.exportPattern.handlers.change();
resolveRead('{"old":true}');
await pendingRead;
assert.equal(posted.length, beforePendingRead, "a stale file read must never reach the worker");

// Starting another export also supersedes a read already in progress, even without input edits.
let resolveSupersededRead;
elMap.exportPattern.files = [deferredFile(10, resolve => { resolveSupersededRead = resolve; })];
const supersededRead = elMap.runExport.handlers.click();
elMap.exportPattern.files = [localFile(rawPattern)];
elMap.exportQualification.files = [];
elMap.exportDrapeReceipt.files = [];
elMap.exportMaterialSha256.value = "";
elMap.exportCreated.value = "";
await elMap.runExport.handlers.click();
const newestExport = posted.at(-1);
assert.equal(newestExport.payload.pattern_json, rawPattern);
for (const field of ["qualification_json", "drape_receipt_json", "material_sha256", "created"]) {
  assert.equal(Object.hasOwn(newestExport.payload, field), false, `absent optional ${field} must be omitted`);
}
resolveSupersededRead('{"superseded":true}');
await supersededRead;
assert.equal(posted.at(-1).request, newestExport.request);
replyExport(newestExport.request);
const priorExportUrl = elMap.exportDownloads.children[0].href;
await elMap.runExport.handlers.click();
const failingExport = posted.at(-1);
assert(!activeUrls.has(priorExportUrl), "a rerun must withdraw the prior artifact before verification");
replyExport(newestExport.request);
assert.equal(elMap.exportDownloads.children.length, 0, "an old success must not replace a pending export");
workerInstance.onmessage({ data: {
  type: "refusal", kind: "export", request: failingExport.request,
  code: "unqualified_process", message: "Measured qualification does not bind this material.",
} });
assert.match(elMap.error.textContent, /Measured qualification does not bind this material/);
assert.equal(elMap.exportDownloads.children.length, 0);

// Even a successful worker envelope cannot advertise physical or machine execution claims.
await elMap.runExport.handlers.click();
replyExport(posted.at(-1).request, { ...exportResult, machine_executable: true });
assert.match(elMap.error.textContent, /unqualified export claim/);
assert.equal(elMap.exportDownloads.children.length, 0);
await elMap.runExport.handlers.click();
replyExport(posted.at(-1).request, { ...exportResult, archive_base64: "not base64!!!" });
assert.equal(elMap.error.hidden, false);
assert.equal(elMap.exportDownloads.children.length, 0, "invalid ZIP encoding must leave no partial download");

elMap.exportPattern.files = [{ size: 2, arrayBuffer: async () => { throw new Error("Local file could not be read"); } }];
const beforeReadFailure = posted.length;
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeReadFailure);
assert.match(elMap.error.textContent, /Local file could not be read/);
assert.equal(elMap.exportDownloads.children.length, 0);

// Guided measured drafting uses the exact existing BodyKnitInput request and source lifecycle.
const bodyControl = (field, family) => elMap[family ? `bodyDesign_${family}_${field}` : `bodyDesign_${field}`];
const setBodyFields = (values, family) => {
  for (const [field, value] of Object.entries(values)) {
    const input = bodyControl(field, family);
    assert(input, `missing guided control ${family || "common"}/${field}`);
    if (typeof value === "boolean") input.checked = value;
    else input.value = value;
  }
};
for (const field of [...BODY_KNIT_FIELDS.common, ...BODY_KNIT_FIELDS.gauge]) {
  assert(seenIds.has(`bodyDesign_${field}`));
}
for (const family of ["pullover", "beanie", "trousers"]) {
  for (const field of BODY_KNIT_FIELDS[family]) assert(seenIds.has(`bodyDesign_${family}_${field}`));
}
const guidedCommon = {
  garment: "pullover", machine: "hand-knit", name: "synthetic-guided", wearer_age_class: "adult",
  use_priors: false, wales_per_100mm: "20", courses_per_100mm: "25", needle_pitch_mm: "4",
  yarn_tex: "", thickness_mm: "", relaxed_after_wash: true, cam_setting: "13", yarn_id: "synthetic-yarn",
};
const guidedFamilies = {
  pullover: {
    chest_ease_mm: "21", neck_ease_mm: "10", upper_arm_ease_mm: "21", wrist_ease_mm: "-1",
    yoke_depth_mm: "40", body_length_below_arm_mm: "80", sleeve_length_below_arm_mm: "60",
    hem_rib_courses: "2", collar_rib_courses: "2", cuff_rib_courses: "2",
    body_carrier_id: "2", left_sleeve_carrier_id: "1", right_sleeve_carrier_id: "3",
    has_hood_or_neck_drawstring: false,
  },
  beanie: { head_ease_mm: "-21", body_height_mm: "101", crown_depth_mm: "91", brim_rib_courses: "8", carrier_id: "1" },
  trousers: {
    waist_ease_mm: "-10", hip_ease_mm: "20", thigh_ease_mm: "8", ankle_ease_mm: "-2",
    leg_length_below_crotch_mm: "200", crotch_to_hip_mm: "50", hip_to_waist_mm: "60",
    cuff_rib_courses: "4", waist_rib_courses: "4", left_leg_carrier: "1", right_leg_carrier: "2",
  },
};
elMap.exportKind.value = "measured";
elMap.exportBodyDesignMode.value = "guided";
elMap.exportKind.handlers.change();
assert.equal(elMap.bodyDesignControls.hidden, false);
assert.equal(elMap.exportBodyDesignFile.hidden, true);
assert.equal(elMap.exportBodyDesign.disabled, true);
setBodyFields(guidedCommon);
for (const [family, values] of Object.entries(guidedFamilies)) setBodyFields(values, family);
const guidedMeasurementText = ' { "records": [], "exact_integer": 9007199254740993 }\n';
elMap.exportMeasurements.files = [localFile(guidedMeasurementText)];
elMap.exportQualification.files = [localFile(rawQualification)];
elMap.exportDrapeReceipt.files = [localFile(rawReceipt)];
let lastGuided;
for (const family of ["pullover", "beanie", "trousers"]) {
  bodyControl("garment").value = family;
  bodyControl("garment").handlers.change();
  assert.equal(elMap[`bodyDesign_${family}`].hidden, false);
  await elMap.runExport.handlers.click();
  lastGuided = posted.at(-1);
  assert.equal(lastGuided.type, "measured");
  assert.deepEqual(JSON.parse(lastGuided.payload.input_json),
    buildBodyKnitInput({ ...guidedCommon, ...guidedFamilies[family], garment: family }));
  assert.equal(lastGuided.payload.measurements_json, guidedMeasurementText);
  assert.equal(lastGuided.payload.qualification_json, rawQualification);
  assert.equal(lastGuided.payload.drape_receipt_json, rawReceipt);
  assert.equal(Object.hasOwn(lastGuided.payload, "machine"), false);
  replyExport(lastGuided.request);
  const designLink = elMap.exportDownloads.children.find((a) => a.download === "design.json");
  assert(designLink, "completed measured export must retain its exact design text for native replay");
  assert.equal(await blobByUrl.get(designLink.href).text(), lastGuided.payload.input_json);
}
// Blank values and invalid ribs are refused without dispatch or partial result.
const beforeBadGuided = posted.length;
bodyControl("hip_ease_mm", "trousers").value = "";
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeBadGuided);
assert.match(elMap.error.textContent, /finite decimal/);
bodyControl("hip_ease_mm", "trousers").value = "20";
bodyControl("cuff_rib_courses", "trousers").value = "1.5";
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeBadGuided);
assert.match(elMap.error.textContent, /whole number/);
bodyControl("cuff_rib_courses", "trousers").value = "4";
// A declaration change during source reading withdraws the entire old request.
let finishGuidedRead;
elMap.exportMeasurements.files = [deferredFile(10, resolve => { finishGuidedRead = resolve; })];
const guidedPending = elMap.runExport.handlers.click();
bodyControl("waist_ease_mm", "trousers").value = "-11";
bodyControl("waist_ease_mm", "trousers").handlers.input();
finishGuidedRead(guidedMeasurementText);
await guidedPending;
assert.equal(posted.length, beforeBadGuided, "an edited guided request must not dispatch after its read completes");
replyExport(lastGuided.request);
assert.equal(elMap.exportOut.hidden, true, "old generated design results must remain withdrawn");
// Save the exact declared design without requiring an engine response or changing source files.
elMap.saveBodyDesign.handlers.click();
const draftLink = elMap.bodyDesignDownloads.children.find((a) => a.download === "design.json");
assert(draftLink);
assert.equal(JSON.parse(await blobByUrl.get(draftLink.href).text()).design.waist_ease_mm, -11);
bodyControl("garment").value = "beanie";
bodyControl("garment").handlers.change();
assert.equal(elMap.bodyDesignDownloads.children.length, 0);
assert(!activeUrls.has(draftLink.href));
assert.equal(bodyControl("waist_ease_mm", "trousers").value, "-11", "inactive family drafts must remain intact");
bodyControl("machine").value = "kniterate-7e";
elMap.bodyDesignUseMachinePitch.handlers.click();
assert.equal(Number(bodyControl("needle_pitch_mm").value), 25.4 / 7, "profile pitch must not be display-rounded");
bodyControl("machine").value = "hand";
elMap.bodyDesignUseMachinePitch.handlers.click();
assert.equal(bodyControl("needle_pitch_mm").value, "4", "native machine aliases share the same profile pitch");
bodyControl("machine").value = "hand-knit-01mm";
elMap.bodyDesignUseMachinePitch.handlers.click();
assert.equal(bodyControl("needle_pitch_mm").value, "4", "an invalid custom machine must not overwrite the pitch");
assert.match(elMap.error.textContent, /Choose a listed machine/);
bodyControl("machine").value = "hand-knit-5.5mm";
elMap.bodyDesignUseMachinePitch.handlers.click();
assert.equal(bodyControl("needle_pitch_mm").value, "5.5");
elMap.saveBodyDesign.handlers.click();
assert.equal(elMap.bodyDesignDownloads.children.length, 1);
// Switching to a design file preserves its original source and disables the guided fields.
elMap.exportBodyDesignMode.value = "file";
elMap.exportBodyDesignMode.handlers.change();
assert.equal(elMap.bodyDesignControls.hidden, true);
assert.equal(elMap.exportBodyDesignFile.hidden, false);
assert.equal(elMap.exportBodyDesign.disabled, false);

// New drafting sources use the same export lifecycle, retaining original source text.
const rawShell = ' {"source_body_sha256":"synthetic","coordinate":1.0000000000000001}\n';
const rawDesign = ' {"machine":"hand-knit","design":{"chest_ease_mm":1.0000000000000001}}\n';
const rawMeasurements = ' {"observations":[0.1234567890123456789]}\n';
const rawBodyFit = ' {"accepted_value":1.0000000000000001}\n';
elMap.exportKind.value = "shape";
elMap.exportKind.handlers.change();
assert.equal(elMap.exportSavedInputs.hidden, true);
assert.equal(elMap.exportShapeInputs.hidden, false);
elMap.exportShell.files = [localFile(rawShell)];
elMap.exportQualification.files = [];
elMap.exportDrapeReceipt.files = [];
elMap.exportMaterialSha256.value = "";

// Guided shaping reaches the native shell drafter without authored config or gauge files.
const beforeGuidedShape = posted.length;
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeGuidedShape, "a garment's wearer age must be an explicit choice");
assert.match(elMap.error.textContent, /wearer age/i);
elMap.shapeAgeClass.value = "adult";
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeGuidedShape, "unqualified shaping requires an authored yarn identity");
assert.match(elMap.error.textContent, /Yarn ID/);
elMap.shapeYarn.value = "synthetic-shape-yarn";
elMap.shapeCarrier.value = "2";
elMap.shapeGaugeWales.value = "invalid inactive manual gauge";
await elMap.runExport.handlers.click();
const automaticShape = posted.at(-1);
assert.equal(automaticShape.type, "shape");
assert.equal(automaticShape.payload.shell_json, rawShell);
assert.deepEqual(JSON.parse(JSON.stringify(automaticShape.payload.config)), {
  name: "synthetic-guided-shape", wearer_age_class: "adult", yarn_id: "synthetic-shape-yarn",
  carrier_id: "2", cam_setting: 7, max_idt_flips: 1024, has_hood_or_neck_drawstring: false,
});
assert.equal(Object.hasOwn(automaticShape.payload, "gauge"), false,
  "automatic shaping must defer uncalibrated profile gauge to the native engine");
assert.equal(Object.hasOwn(automaticShape.payload, "qualification_json"), false);
replyExport(automaticShape.request);
assert.equal(elMap.exportDownloads.children.length, 1);
elMap.shapeAgeClass.value = "infant_under3";
elMap.shapeAgeClass.handlers.change();
replyExport(automaticShape.request);
assert.equal(elMap.exportDownloads.children.length, 0, "an age edit withdraws the old shaped artifact");
elMap.shapeDrawstring.checked = true;
const beforeShapeRefusals = posted.length;
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeShapeRefusals, "child drawstrings must refuse before shaping");
assert.match(elMap.error.textContent, /drawstrings/);
elMap.shapeDrawstring.checked = false;
elMap.shapeAgeClass.value = "calibration_swatch_only";
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeShapeRefusals, "a shell garment cannot bypass wearer rules as a swatch");
elMap.shapeAgeClass.value = "adult";
elMap.shapeMaxIdtFlips.value = "1.5";
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeShapeRefusals, "numerical work budgets must be whole numbers");
elMap.shapeMaxIdtFlips.value = "1024";

elMap.shapeGaugeMode.value = "manual";
elMap.shapeGaugeMode.handlers.change();
elMap.shapeGaugeWales.value = "21.25";
elMap.shapeGaugeCourses.value = "29.75";
elMap.shapeGaugeThickness.value = "1.6";
elMap.shapeGaugeRelaxed.checked = true;
await elMap.runExport.handlers.click();
const manualShape = posted.at(-1);
assert.deepEqual(JSON.parse(JSON.stringify(manualShape.payload.gauge)), {
  wales_per_100mm: 21.25, courses_per_100mm: 29.75, needle_pitch_mm: 25.4 / 7,
  thickness_mm: 1.6, relaxed_after_wash: true,
});
elMap.shapeGaugeWales.value = "0";
await elMap.runExport.handlers.click();
assert.equal(posted.at(-1), manualShape, "an invalid measured gauge must not silently use a profile default");

// Swatch authority preserves its original source text and cannot be shadowed by manual controls.
const rawShapeQualification = ' \r\n{"yarn_lot_id":"synthetic-shape-lot","cam_stitch_setting":6.25,"wales_per_100mm":21.25000000000000001,"courses_per_100mm":29.75,"thickness_mm":1.6,"was_washed_and_blocked":true}\r\n';
elMap.exportQualification.files = [localFile(rawShapeQualification)];
elMap.exportQualification.handlers.change();
elMap.exportMaterialSha256.value = "9".repeat(64);
elMap.shapeYarn.value = "ignored manual lot";
elMap.shapeCam.value = "NaN";
elMap.shapeGaugeWales.value = "invalid inactive manual gauge";
assert.equal(elMap.shapeYarn.disabled, true);
assert.equal(elMap.shapeCam.disabled, true);
assert.equal(elMap.shapeGaugeWales.disabled, true);
await elMap.runExport.handlers.click();
const qualifiedShape = posted.at(-1);
assert.equal(qualifiedShape.type, "shape");
assert.equal(qualifiedShape.payload.config.yarn_id, "synthetic-shape-lot");
assert.equal(qualifiedShape.payload.config.cam_setting, 6.25);
assert.equal(qualifiedShape.payload.qualification_json, rawShapeQualification);
assert.equal(qualifiedShape.payload.material_sha256, "9".repeat(64));
assert.equal(Object.hasOwn(qualifiedShape.payload, "gauge"), false,
  "the native engine must derive a qualified gauge from the unchanged swatch evidence");
workerInstance.onmessage({ data: {
  type: "refusal", kind: "export", request: qualifiedShape.request,
  code: "unqualified_process", message: "Swatch qualification does not bind this shell material.",
} });
assert.match(elMap.error.textContent, /Swatch qualification does not bind this shell material/);
assert.equal(elMap.exportDownloads.children.length, 0, "guided choices must not bypass the native qualification gate");
elMap.exportQualification.files = [];
elMap.exportQualification.handlers.change();
elMap.exportMaterialSha256.value = "";
elMap.shapeYarn.value = "synthetic-shape-yarn";
elMap.shapeCam.value = "7";
elMap.shapeGaugeMode.value = "automatic";
elMap.shapeGaugeMode.handlers.change();
let finishGuidedShellRead;
elMap.exportShell.files = [deferredFile(16, resolve => { finishGuidedShellRead = resolve; })];
const beforePendingShape = posted.length;
const pendingGuidedShape = elMap.runExport.handlers.click();
elMap.shapeAgeClass.value = "child3_to14";
elMap.shapeAgeClass.handlers.input();
finishGuidedShellRead(rawShell);
await pendingGuidedShape;
assert.equal(posted.length, beforePendingShape, "edited shaping choices must retire a pending shell read");
elMap.exportShell.files = [localFile(rawShell)];

// Advanced config and gauge files retain the existing source workflow.
elMap.exportShapeMode.value = "file";
elMap.exportShapeMode.handlers.change();
elMap.exportShapeConfig.files = [localFile('{"name":"synthetic-shape"}')];
elMap.exportShapeGauge.files = [localFile('{"wales_per_100mm":20}')];
await elMap.runExport.handlers.click();
const shapeExport = posted.at(-1);
assert.equal(shapeExport.type, "shape");
assert.equal(shapeExport.payload.shell_json, rawShell);
assert.equal(shapeExport.payload.config.name, "synthetic-shape");
assert.equal(shapeExport.payload.gauge.wales_per_100mm, 20);
replyExport(shapeExport.request, { ...exportResult, shape: { max_abs_girth_residual_mm: 1.25 } });
assert.match(elMap.exportPre.textContent, /girth_residual_mm/);
elMap.exportShapeGauge.handlers.input();
replyExport(shapeExport.request);
assert.equal(elMap.exportDownloads.children.length, 0, "changed gauge invalidates a shaped artifact");
elMap.exportShapeGauge.files = [];
await elMap.runExport.handlers.click();
assert.equal(posted.at(-1).payload.config.name, "synthetic-shape");
assert.equal(Object.hasOwn(posted.at(-1).payload, "gauge"), false, "advanced config also admits the native optional gauge");

// Exp-3 records require authored physical observations; native template guesses are never measurements.
const nativeSwatchTemplate = {
  id: "swatch-kniterate-7e-synthetic-yarn", material_sha256: "a".repeat(64), machine_sha256: "e".repeat(64),
  yarn_lot_id: "FILL_IN_YARN_LOT_ID", was_washed_and_blocked: false,
  wales_per_100mm: 16.5, courses_per_100mm: 22, thickness_mm: 2, cam_stitch_setting: 5,
  evidence: "estimate", source: {
    reference: "local:unmeasured_template", accessed_on: "YYYY-MM-DD",
    note: "Replace with measured washed swatch values before production knitting",
  },
  method: "Exp-3 stepped cam calibration swatch",
  conditioning: { protocol: "knit -> wash per yarn care -> dry flat 24h -> measure 100mm wales/courses & Exp-3 stripe drift" },
  allow_estimates: false,
};
const originalSwatchTemplate = JSON.stringify(nativeSwatchTemplate);
const recordingKit = { ...kcodeResult, qualification_template: nativeSwatchTemplate };
const recordValues = {
  swatchRecordId: "synthetic-observation-1", swatchRecordLot: "synthetic-lot-1",
  swatchRecordWales: "21.25", swatchRecordCourses: "29.75", swatchRecordThickness: "1.6", swatchRecordCam: "7",
  swatchRecordDate: "2026-12-10", swatchRecordReference: "synthetic:swatch-recorder-contract",
  swatchRecordMethod: "Synthetic VM serialization test; no physical measurement performed.",
  swatchRecordConditioning: "Synthetic fixture only; no observed conditioning.",
  swatchRecordNote: "Synthetic software test, not physical qualification evidence.",
};
const fillSwatchRecord = () => {
  for (const [id, value] of Object.entries(recordValues)) elMap[id].value = value;
  elMap.swatchRecordWashed.checked = true;
};
const replyRecordingKit = (template = nativeSwatchTemplate) => {
  elMap.runSwatch.handlers.click();
  workerInstance.onmessage({ data: {
    type: "result", kind: "swatch", request: posted.at(-1).request,
    result: { ...recordingKit, qualification_template: template },
  } });
};
elMap.swatchMachine.value = "kniterate-7e";
elMap.swatchYarn.value = "synthetic-yarn";
elMap.swatchCams.value = "5.0,7.0";
elMap.swatchMaterialSha256.value = "a".repeat(64);
replyRecordingKit();
for (const id of Object.keys(recordValues)) assert.equal(elMap[id].value, "", `${id} must not inherit template guesses`);
assert.equal(elMap.swatchRecordWashed.checked, false);
await elMap.createSwatchRecord.handlers.click();
assert.equal(elMap.swatchRecordDownloads.children.length, 0, "an unmeasured template cannot become a measured record");
fillSwatchRecord();
for (const [id, invalid] of [
  ["swatchRecordId", ""], ["swatchRecordLot", ""], ["swatchRecordReference", ""],
  ["swatchRecordMethod", ""], ["swatchRecordDate", "2026-02-31"],
  ["swatchRecordWales", "0"], ["swatchRecordCourses", ""], ["swatchRecordThickness", "-1"],
]) {
  elMap[id].value = invalid;
  await elMap.createSwatchRecord.handlers.click();
  assert.equal(elMap.swatchRecordDownloads.children.length, 0, `${id} must be an explicit valid observation`);
  elMap[id].value = recordValues[id];
}
elMap.swatchRecordWashed.checked = false;
await elMap.createSwatchRecord.handlers.click();
assert.equal(elMap.swatchRecordDownloads.children.length, 0, "numeric inputs alone do not declare a washed and blocked observation");
elMap.swatchRecordWashed.checked = true;
await elMap.createSwatchRecord.handlers.click();
const authoredRecordLink = elMap.swatchRecordDownloads.children[0];
assert(authoredRecordLink, "an explicitly authored observation must be downloadable");
const authoredRecordJson = await blobByUrl.get(authoredRecordLink.href).text();
const authoredRecord = JSON.parse(authoredRecordJson);
assert.deepEqual(authoredRecord, {
  id: recordValues.swatchRecordId, material_sha256: nativeSwatchTemplate.material_sha256,
  machine_sha256: nativeSwatchTemplate.machine_sha256, yarn_lot_id: recordValues.swatchRecordLot,
  was_washed_and_blocked: true, wales_per_100mm: 21.25, courses_per_100mm: 29.75,
  thickness_mm: 1.6, cam_stitch_setting: 7, evidence: "measured", allow_estimates: false,
  source: { reference: recordValues.swatchRecordReference, accessed_on: "2026-12-10", note: recordValues.swatchRecordNote },
  method: recordValues.swatchRecordMethod, conditioning: { operator_notes: recordValues.swatchRecordConditioning },
});
assert.equal(JSON.stringify(nativeSwatchTemplate), originalSwatchTemplate, "recording must not mutate the native unmeasured template");
assert.match(elMap.swatchRecordStatus.textContent, /authored/i);
elMap.exportKind.value = "saved";
elMap.exportKind.handlers.change();
elMap.exportPattern.files = [localFile(rawPattern)];
elMap.exportMaterialSha256.value = "";
elMap.useSwatchRecordForExport.handlers.click();
assert.equal(elMap.exportQualificationHandoff.hidden, false);
assert.equal(elMap.exportMaterialSha256.value, "", "a record must not fill its own independent source-material check");
elMap.exportMaterialSha256.value = "b".repeat(64);
await elMap.runExport.handlers.click();
const recordedExport = posted.at(-1);
assert.equal(recordedExport.payload.qualification_json, authoredRecordJson, "handoff must retain the exact downloadable authored record");
assert.equal(recordedExport.payload.material_sha256, "b".repeat(64));
workerInstance.onmessage({ data: {
  type: "refusal", kind: "export", request: recordedExport.request,
  code: "verification_mismatch", message: "Recorded swatch material does not match the independently selected material.",
} });
assert.equal(elMap.exportDownloads.children.length, 0, "authoring a record cannot bypass native qualification checks");
assert.match(elMap.error.textContent, /independently selected material/);
elMap.exportMaterialSha256.value = "a".repeat(64);
await elMap.runExport.handlers.click();
const acceptedRecordExport = posted.at(-1);
replyExport(acceptedRecordExport.request);
const recordExportUrl = elMap.exportDownloads.children[0].href;
elMap.swatchRecordWales.value = "22";
elMap.swatchRecordWales.handlers.input();
assert.equal(elMap.swatchRecordDownloads.children.length, 0);
assert(!activeUrls.has(authoredRecordLink.href));
assert.equal(elMap.exportQualificationHandoff.hidden, true);
assert(!activeUrls.has(recordExportUrl));
replyExport(acceptedRecordExport.request);
assert.equal(elMap.exportDownloads.children.length, 0, "changed observations retire old exports and late responses");
assert.equal(elMap.exportMaterialSha256.value, "a".repeat(64), "independent source selection remains intact");

// Bad imports preserve the current source, entered observations, authored record and handoff atomically.
fillSwatchRecord();
await elMap.createSwatchRecord.handlers.click();
elMap.useSwatchRecordForExport.handlers.click();
const retainedRecordUrl = elMap.swatchRecordDownloads.children[0].href;
for (const badTemplate of ["{", JSON.stringify({ ...nativeSwatchTemplate, material_sha256: "browser-unqualified-yarn-placeholder" })]) {
  elMap.swatchTemplateFile.files = [localFile(badTemplate)];
  await elMap.swatchTemplateFile.handlers.change();
  assert.equal(elMap.swatchRecordDownloads.children[0].href, retainedRecordUrl);
  assert.equal(elMap.swatchRecordLot.value, recordValues.swatchRecordLot);
  assert.equal(elMap.exportQualificationHandoff.hidden, false);
}

// A manual qualification file takes ownership; editing the recorder must not disturb it.
elMap.exportQualification.files = [localFile(rawQualification)];
elMap.exportQualification.handlers.change();
assert.equal(elMap.exportQualificationHandoff.hidden, true);
await elMap.runExport.handlers.click();
const manualQualificationExport = posted.at(-1);
assert.equal(manualQualificationExport.payload.qualification_json, rawQualification);
replyExport(manualQualificationExport.request);
const manualQualificationUrl = elMap.exportDownloads.children[0].href;
elMap.swatchRecordMethod.value += " Updated fixture note.";
elMap.swatchRecordMethod.handlers.input();
assert.equal(elMap.exportDownloads.children[0].href, manualQualificationUrl);
assert.equal(await elMap.exportQualification.files[0].text(), rawQualification);

// Imported templates contribute source identities only; optional estimate fields remain unknown.
const importedTemplate = {
  ...nativeSwatchTemplate, material_sha256: "d".repeat(64), allow_estimates: true,
  wick_dispersion_mm: 4, shrinkage_axial_pct: 3, yarn_intake_drift_eps: 0.02, yarn_intake_drift_sigma_eta: 0.1,
};
elMap.swatchTemplateFile.files = [localFile(JSON.stringify(importedTemplate))];
await elMap.swatchTemplateFile.handlers.change();
for (const id of Object.keys(recordValues)) assert.equal(elMap[id].value, "", "a replacement template must not reuse a different swatch's observations");
assert.equal(elMap.swatchRecordWashed.checked, false);
fillSwatchRecord();
elMap.swatchRecordConditioning.value = "";
elMap.swatchRecordNote.value = "";
await elMap.createSwatchRecord.handlers.click();
const importedRecordJson = await blobByUrl.get(elMap.swatchRecordDownloads.children[0].href).text();
const importedRecord = JSON.parse(importedRecordJson);
assert.equal(importedRecord.material_sha256, importedTemplate.material_sha256);
assert.equal(importedRecord.machine_sha256, nativeSwatchTemplate.machine_sha256);
assert.equal(importedRecord.allow_estimates, false);
assert.deepEqual(importedRecord.conditioning, {});
assert.equal(importedRecord.source.note, "");
for (const field of ["wick_dispersion_mm", "shrinkage_axial_pct", "yarn_intake_drift_eps", "yarn_intake_drift_sigma_eta"]) {
  assert.equal(Object.hasOwn(importedRecord, field), false, `${field} must not be promoted from a template estimate`);
}
elMap.exportMachine.value = "hand-knit";
elMap.exportMachine.handlers.change();
elMap.useSwatchRecordForExport.handlers.click();
assert.equal(elMap.exportMachine.value, "hand-knit", "an imported hash does not authorize guessing a target machine");

// A saved observation belongs to its imported source, not to unrelated kit controls or worker lifetime.
const importedObservationUrl = elMap.swatchRecordDownloads.children[0].href;
elMap.swatchNeedles.value = "36";
elMap.swatchNeedles.handlers.input();
assert.equal(elMap.swatchRecordDownloads.children[0]?.href, importedObservationUrl,
  "editing a future kit must not erase imported observations");
assert.equal(elMap.swatchRecordLot.value, recordValues.swatchRecordLot);
assert.equal(elMap.exportQualificationHandoff.hidden, false);
workerInstance.onerror({ message: "synthetic worker failure during independent observation recording" });
assert.equal(elMap.swatchRecordDownloads.children[0]?.href, importedObservationUrl,
  "an engine failure must not erase an authored local observation");
elMap.cancelExport.handlers.click();
workerInstance.onmessage({ data: { type: "ready" } });
assert.equal(elMap.swatchRecordDownloads.children[0]?.href, importedObservationUrl);
assert.equal(elMap.swatchRecordWashed.checked, true);

// A kit started earlier cannot replace a newer saved template and the observations entered for it.
elMap.runSwatch.handlers.click();
const delayedRecordingKit = posted.at(-1);
elMap.swatchTemplateFile.files = [localFile(JSON.stringify({ ...importedTemplate, material_sha256: "c".repeat(64) }))];
await elMap.swatchTemplateFile.handlers.change();
fillSwatchRecord();
elMap.swatchRecordLot.value = "synthetic-newer-import-lot";
await elMap.createSwatchRecord.handlers.click();
elMap.useSwatchRecordForExport.handlers.click();
const newerObservationUrl = elMap.swatchRecordDownloads.children[0].href;
workerInstance.onmessage({ data: {
  type: "result", kind: "swatch", request: delayedRecordingKit.request, result: recordingKit,
} });
assert.equal(elMap.swatchRecordDownloads.children[0]?.href, newerObservationUrl,
  "a late kit must not replace the newer imported source or its record");
assert.equal(elMap.swatchRecordLot.value, "synthetic-newer-import-lot");
assert.equal(elMap.exportQualificationHandoff.hidden, false);

// Superseded imports cannot replace later source choices or fresh manual observations.
let finishOldTemplate;
elMap.swatchTemplateFile.files = [deferredFile(16, resolve => { finishOldTemplate = resolve; })];
const oldTemplateRead = elMap.swatchTemplateFile.handlers.change();
elMap.swatchTemplateFile.files = [localFile(JSON.stringify(nativeSwatchTemplate))];
await elMap.swatchTemplateFile.handlers.change();
finishOldTemplate(JSON.stringify(importedTemplate));
await oldTemplateRead;
fillSwatchRecord();
await elMap.createSwatchRecord.handlers.click();
assert.equal(JSON.parse(await blobByUrl.get(elMap.swatchRecordDownloads.children[0].href).text()).material_sha256, nativeSwatchTemplate.material_sha256);
let finishEditedTemplate;
elMap.swatchTemplateFile.files = [deferredFile(16, resolve => { finishEditedTemplate = resolve; })];
const editedTemplateRead = elMap.swatchTemplateFile.handlers.change();
elMap.swatchRecordWales.value = "23.5";
elMap.swatchRecordWales.handlers.input();
finishEditedTemplate(JSON.stringify(importedTemplate));
await editedTemplateRead;
assert.equal(elMap.swatchRecordWales.value, "23.5");
await elMap.createSwatchRecord.handlers.click();
assert.equal(JSON.parse(await blobByUrl.get(elMap.swatchRecordDownloads.children[0].href).text()).material_sha256, nativeSwatchTemplate.material_sha256);

// Generating another kit retires any pending import and cannot reuse an unbound material placeholder.
const priorImportedObservationUrl = elMap.swatchRecordDownloads.children[0].href;
replyRecordingKit();
assert.equal(elMap.swatchRecordDownloads.children[0]?.href, priorImportedObservationUrl,
  "a newly completed kit must await an explicit choice before replacing imported observations");
assert.equal(elMap.useGeneratedSwatchTemplate.disabled, false);
elMap.useGeneratedSwatchTemplate.handlers.click();
assert.equal(elMap.swatchRecordDownloads.children.length, 0);
assert.equal(elMap.swatchRecordLot.value, "");
assert.equal(elMap.swatchRecordWashed.checked, false);
let finishPreKitTemplate;
elMap.swatchTemplateFile.files = [deferredFile(16, resolve => { finishPreKitTemplate = resolve; })];
const preKitTemplateRead = elMap.swatchTemplateFile.handlers.change();
elMap.swatchMaterialSha256.value = "";
replyRecordingKit({ ...nativeSwatchTemplate, material_sha256: "browser-unqualified-yarn-placeholder" });
finishPreKitTemplate(JSON.stringify(importedTemplate));
await preKitTemplateRead;
fillSwatchRecord();
await elMap.createSwatchRecord.handlers.click();
assert.equal(elMap.swatchRecordDownloads.children.length, 0, "a placeholder material cannot be replaced with a measured source identity");
assert.equal(elMap.createSwatchRecord.disabled, true);
assert(elMap.swatchDownloads.children.some(link => link.download === "swatch_qualification_template.json"), "an unmeasured kit remains downloadable");
elMap.swatchMaterialSha256.value = "a".repeat(64);
replyRecordingKit({ ...nativeSwatchTemplate, machine_sha256: "f".repeat(64) });
fillSwatchRecord();
await elMap.createSwatchRecord.handlers.click();
assert.equal(elMap.swatchRecordDownloads.children.length, 0, "generated template identity must match its native machine certificate");
elMap.exportQualification.files = [];
elMap.exportQualification.handlers.change();
elMap.exportMaterialSha256.value = "";

elMap.exportKind.value = "measured";
elMap.exportKind.handlers.change();
assert.equal(elMap.exportMachine.disabled, true, "measured source file owns the machine choice");
assert.equal(elMap.exportMeasuredInputs.hidden, false);
elMap.exportBodyDesign.files = [localFile(rawDesign)];
elMap.exportMeasurements.files = [localFile(rawMeasurements)];
await elMap.runExport.handlers.click();
const measuredExport = posted.at(-1);
assert.equal(measuredExport.type, "measured");
assert.equal(measuredExport.payload.input_json, rawDesign);
assert.equal(measuredExport.payload.measurements_json, rawMeasurements);
assert.equal(Object.hasOwn(measuredExport.payload, "machine"), false);
assert.equal(Object.hasOwn(measuredExport, "model_bytes"), false);
replyExport(measuredExport.request);
// Received evidence must preclude an accidental measurements-only draft.
const photoSources = { fit: localFile(rawBodyFit), model: new Blob([new Uint8Array([1, 9, 7])]) };
ctx.showPhotoBody(photoSources, "Received");
await elMap.runExport.handlers.click();
assert.equal(posted.at(-1), measuredExport);
assert.match(elMap.error.textContent, /Confirm the wearer/);
elMap.exportPhotoConsent.checked = true;
await elMap.runExport.handlers.click();
const photoExport = posted.at(-1);
assert.equal(photoExport.payload.body_fit_json, rawBodyFit);
assert.equal(photoExport.payload.measurements_json, rawMeasurements);
assert.deepEqual(Array.from(photoExport.model_bytes), [1, 9, 7]);
replyExport(photoExport.request, { ...exportResult, body_source: {
  body_values_basis: "MODEL_FIT",
  measurement_readiness: {
    hat: { status: "NOT_READY", blocking: ["head"], advisories: ["Check the band"], remeasure_request: ["Repeat the tape"] },
    cuff: { status: "READY_REFERENCE", blocking: [], note: "Public prior", for_real_child: ["Check wrist"], advisories: [], remeasure_request: [] },
  },
  measurement_comparisons: [{ name: "head", body_mm: 402.44, target_mm: 406, residual_mm: -3.56 }],
} });
assert.match(elMap.exportBodyBasis.textContent, /MODEL_FIT/);
assert.deepEqual(elMap.exportReadiness.children[0].children.map(e => e.textContent),
  ["hat · NOT_READY · Check head", "Check the band", "Repeat the tape"]);
assert.equal(elMap.exportReadiness.children[1].children[2].textContent, "Check wrist");
assert.deepEqual(elMap.exportComparisonRows.children[0].children.map(e => e.textContent),
  ["head", "402.440", "406.000", "-3.560"]);
elMap.exportMeasurements.handlers.change();
assert.equal(elMap.exportPhotoConsent.checked, false);
assert.equal(elMap.exportBodyEvidence.hidden, true);
assert.equal(elMap.exportComparisonRows.children.length, 0);
assert.equal(elMap.exportDownloads.children.length, 0);
ctx.showPhotoBody({}, "Cancelled");
await elMap.runExport.handlers.click();
assert.match(elMap.error.textContent, /Photo body unavailable/);
assert.equal(posted.at(-1), photoExport);
ctx.showPhotoBody(null, "");
elMap.exportBodyFit.files = [localFile(rawBodyFit)];
const beforeUnpairedBody = posted.length;
await elMap.runExport.handlers.click();
assert.equal(posted.length, beforeUnpairedBody);
assert.match(elMap.error.textContent, /matching body model/);
elMap.exportBodyModel.files = [new Blob([new Uint8Array([0, 128, 255, 1])])];
await elMap.runExport.handlers.click();
const bodyExport = posted.at(-1);
assert.equal(bodyExport.payload.body_fit_json, rawBodyFit);
assert.deepEqual(Array.from(bodyExport.model_bytes), [0, 128, 255, 1]);
const cancelledWorker = workerInstance;
elMap.cancelExport.handlers.click();
assert.equal(cancelledWorker.terminated, true, "cancellation stops the numerical worker");
assert.equal(elMap.exportDownloads.children.length, 0);
cancelledWorker.onmessage({ data: { type: "result", kind: "export", request: bodyExport.request, result: exportResult } });
assert.equal(elMap.exportDownloads.children.length, 0, "a terminated worker cannot publish its old result");
workerInstance.onmessage({ data: { type: "ready" } });
elMap.exportKind.value = "saved";
elMap.exportKind.handlers.change();
assert.equal(elMap.exportMachine.disabled, false);
elMap.exportPattern.files = [localFile(rawPattern)];
await elMap.runExport.handlers.click();
const exportBeforePagehide = posted.at(-1);
replyExport(exportBeforePagehide.request);

// Rebuild representative downloads after the recorder's worker-restart checks.
// Imported observations survive those restarts, but their Blob URLs must still retire on pagehide.
elMap.swatchTemplateFile.files = [localFile(JSON.stringify(importedTemplate))];
await elMap.swatchTemplateFile.handlers.change();
fillSwatchRecord();
await elMap.createSwatchRecord.handlers.click();
const importedPagehideUrl = elMap.swatchRecordDownloads.children[0].href;
replyRecordingKit();
assert(activeUrls.has(importedPagehideUrl));

// pagehide revokes ALL Blob URLs cleanly; delayed responses cannot recreate those URLs.
assert(activeUrls.size >= 9);
elMap.saveBodyDesign.handlers.click();
assert.equal(elMap.bodyDesignDownloads.children.length, 1);
windowHandlers.pagehide();
assert.equal(elMap.bodyDesignDownloads.children.length, 0, "pagehide must revoke standalone design downloads");
assert.equal(activeUrls.size, 0, "pagehide must revoke download URLs");
assert.equal(elMap.swatchRecordDownloads.children.length, 0, "pagehide must retire an imported observation's download");
assert.equal(elMap.swatchRecordLot.value, recordValues.swatchRecordLot, "pagehide retains the entered imported observation");
replyExport(exportBeforePagehide.request);
assert.equal(activeUrls.size, 0, "a stale response after pagehide must not recreate a download");

// Worker failure withdraws an otherwise accepted export and blocks delayed results.
await elMap.runExport.handlers.click();
const exportBeforeFailure = posted.at(-1);
replyExport(exportBeforeFailure.request);
assert.equal(elMap.exportDownloads.children.length, 1);

// worker.onerror disables buttons and surfaces error fail-closed.
workerInstance.onerror({ message: "WASM trap" });
assert.equal(elMap.runSwatch.disabled, true);
assert.equal(elMap.runPanel.disabled, true);
assert.equal(elMap.runPullover.disabled, true);
assert.equal(elMap.runExport.disabled, true);
assert.equal(elMap.runDye.disabled, true);
assert.equal(elMap.runDyeExport.disabled, true);
assert.equal(elMap.runShell.disabled, true);
assert.equal(elMap.cancelShell.disabled, true);
assert.match(elMap.error.textContent, /WASM trap/);
assert.equal(elMap.exportDownloads.children.length, 0);
assert.equal(activeUrls.size, 0);
replyExport(exportBeforeFailure.request);
assert.equal(activeUrls.size, 0, "failed engine's late result must remain unavailable");

// Re-enable engine to exercise the 4-piece seamed pullover builder end-to-end.
workerInstance.onmessage({ data: { type: "ready" } });
assert.equal(elMap.runPullover.disabled, false);
const beforeBadPullover = posted.length;
elMap.pulloverSeamTolerance.value = "-1";
await elMap.runPullover.handlers.click();
assert.equal(posted.length, beforeBadPullover, "negative seam tolerance must refuse before postMessage");
assert.match(elMap.error.textContent, /cannot be negative/);
elMap.pulloverSeamTolerance.value = "6";
elMap.pulloverFrontNeckDepth.value = "-4";
await elMap.runPullover.handlers.click();
assert.equal(posted.length, beforeBadPullover, "negative front neck drop must refuse before postMessage");
assert.match(elMap.error.textContent, /neck drops cannot be negative/i);
elMap.pulloverFrontNeckDepth.value = "36";
elMap.pulloverBackNeckDepth.value = "12";
const beforePulloverOversize = oversizedReadCount;
elMap.pulloverQualification.files = [oversizedFile(2 * 1024 * 1024 + 1)];
elMap.pulloverDrapeReceipts.files = [oversizedFile(2 * 1024 * 1024)];
await elMap.runPullover.handlers.click();
assert.equal(oversizedReadCount, beforePulloverOversize, "combined pullover file budget must refuse before reading any bytes");
assert.match(elMap.error.textContent, /4 MiB budget/);
const rawPulloverQual = JSON.stringify({
  wales_per_100mm: 22.5,
  courses_per_100mm: 31.0,
  thickness_mm: 1.8,
  cam_stitch_setting: 6.0,
  yarn_lot_id: "lot-7e-01",
  was_washed_and_blocked: true,
}, null, 2).replace("22.5", "22.50000000000000001") + "\r\n";
const rawPulloverReceipts = ' {\n  "front": { "schema": "ftx-drape-uncertainty/1", "x": 1.0000000000000001 }\n}\n';
elMap.pulloverQualification.files = [localFile(rawPulloverQual)];
elMap.pulloverQualification.handlers.change();
elMap.pulloverGaugeWales.value = "invalid inactive gauge";
elMap.pulloverGaugeYarnTex.value = "-5";
assert.equal(elMap.pulloverGaugeWales.disabled, true);
elMap.pulloverDrapeReceipts.files = [localFile(rawPulloverReceipts)];
elMap.pulloverMaterialSha256.value = "a".repeat(64);
await elMap.runPullover.handlers.click();
const pulloverReq = posted.at(-1);
assert.equal(pulloverReq.type, "pullover");
assert.equal(pulloverReq.payload.machine, "hand-knit");
assert.equal(pulloverReq.payload.spec.chest_girth_mm, 560);
assert.equal(pulloverReq.payload.spec.front_neck_depth_mm, 36);
assert.equal(pulloverReq.payload.spec.back_neck_depth_mm, 12);
assert.equal(pulloverReq.payload.spec.cam_setting, 6.0);
assert.equal(pulloverReq.payload.spec.yarn_id, "lot-7e-01");
assert.equal("rib_kind" in pulloverReq.payload.spec, false, "default rib_1x1 must stay omitted from seamed pullover spec");
assert.equal("body_texture" in pulloverReq.payload.spec, false, "default stockinette must stay omitted from seamed pullover spec");
assert.equal(pulloverReq.payload.gauge.wales_per_100mm, 22.5);
assert.equal(pulloverReq.payload.gauge.courses_per_100mm, 31.0);
assert.equal(pulloverReq.payload.gauge.thickness_mm, 1.8);
assert.equal(pulloverReq.payload.gauge.relaxed_after_wash, true);
assert.equal("yarn_tex" in pulloverReq.payload.gauge, false, "unknown qualification yarn density stays unknown");
assert.equal(pulloverReq.payload.qualification_json, rawPulloverQual);
assert.equal(pulloverReq.payload.drape_receipts_json, rawPulloverReceipts);
assert.equal(pulloverReq.payload.material_sha256, "a".repeat(64));
const pulloverResult = {
  machine: "hand-knit-4.0mm",
  pieces: { front: {}, back: {}, left_sleeve: {}, right_sleeve: {} },
  files: [{ name: "front/pattern.knit.json", bytes: 120, sha256: "d".repeat(64) }],
  archive_base64: zipBytes.toString("base64"),
  archive_sha256: "e".repeat(64),
  seam_count: 10,
  openings: [],
  residuals_mm: {},
  backend_export_refusals: {},
  assembly: "four separate pieces joined manually",
  machine_executable: false,
  hardware_execution_authorized: false,
  physical_knitting_validated: false,
  fit_claimed: false,
};
workerInstance.onmessage({ data: { type: "result", kind: "pullover", request: pulloverReq.request, result: pulloverResult } });
assert.equal(elMap.pulloverOut.hidden, false);
assert.match(elMap.pulloverSummary.textContent, /4 pieces · 10 checked seams/);
assert.equal(elMap.pulloverDownloads.children[0].download, "knit-pullover.zip");
const pulloverUrl = elMap.pulloverDownloads.children[0].href;
assert(activeUrls.has(pulloverUrl));
// Unqualified physical claim must be rejected even on pullover replies.
await elMap.runPullover.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "pullover", request: posted.at(-1).request, result: { ...pulloverResult, fit_claimed: true } } });
assert.match(elMap.error.textContent, /unqualified pullover claim/);
assert.equal(elMap.pulloverDownloads.children.length, 0);
assert(!activeUrls.has(pulloverUrl));
// A malformed qualification must not be replaced with synthetic sizing values.
for (const invalid of ["{", "[]", '{"wales_per_100mm":22}',
  rawPulloverQual.replace('"courses_per_100mm": 31', '"courses_per_100mm": -1'),
  rawPulloverQual.replace('"thickness_mm": 1.8', '"thickness_mm": "unknown"')]) {
  elMap.pulloverQualification.files = [localFile(invalid)];
  const beforeMalformedQualification = posted.length;
  await elMap.runPullover.handlers.click();
  assert.equal(posted.length, beforeMalformedQualification);
  assert.match(elMap.error.textContent, /Swatch qualification/);
}
elMap.pulloverQualification.files = [];
elMap.pulloverQualification.handlers.change();
assert.equal(elMap.pulloverGaugeWales.disabled, false);
elMap.pulloverGaugeWales.value = "20";
elMap.pulloverGaugeYarnTex.value = "";
for (const suffix of ["Wales", "Courses", "YarnTex", "Thickness", "Relaxed"]) {
  await elMap.runPullover.handlers.click();
  const current = posted.at(-1);
  workerInstance.onmessage({ data: { type: "result", kind: "pullover", request: current.request, result: pulloverResult } });
  assert.equal(elMap.pulloverOut.hidden, false);
  elMap[`pulloverGauge${suffix}`].handlers.change();
  assert.equal(elMap.pulloverDownloads.children.length, 0, `${suffix} edit withdraws pullover downloads`);
  workerInstance.onmessage({ data: { type: "result", kind: "pullover", request: current.request, result: pulloverResult } });
  assert.equal(elMap.pulloverOut.hidden, true, `${suffix} edit retires old pullover results`);
}
// Replacing an unfinished qualification read with manual gauge retires success and failure alike.
for (const prefix of ["panel", "pullover"]) {
  const run = elMap[prefix === "panel" ? "runPanel" : "runPullover"];
  const input = elMap[`${prefix}Qualification`];
  for (const rejectRead of [false, true]) {
    let finishRead;
    input.files = [deferredFile(512, (resolve, reject) => {
      finishRead = () => rejectRead ? reject(Error("retired read failed")) : resolve(prefix === "panel" ? panelRawSwatch : rawPulloverQual);
    })];
    elMap[`${prefix}MaterialSha256`].value = "a".repeat(64);
    input.handlers.change();
    const pending = run.handlers.click();
    input.files = [];
    input.handlers.change();
    elMap[`${prefix}MaterialSha256`].value = "";
    elMap[`${prefix}GaugeWales`].value = "23.25";
    elMap[`${prefix}GaugeWales`].handlers.input();
    await run.handlers.click();
    const replacement = posted.at(-1);
    assert.equal(replacement.type, prefix);
    assert.equal(replacement.payload.gauge.wales_per_100mm, 23.25);
    const beforeLateRead = posted.length;
    finishRead();
    await pending;
    assert.equal(posted.length, beforeLateRead, "retired qualification cannot dispatch over current manual gauge");
    assert.equal(elMap.error.hidden, true, "retired qualification cannot overwrite current status with an error");
  }
  elMap[`${prefix}GaugeWales`].value = prefix === "panel" ? "22" : "20";
}
elMap.pulloverQualification.files = [localFile(rawPulloverQual)];
elMap.pulloverQualification.handlers.change();
elMap.pulloverMaterialSha256.value = "a".repeat(64);

// Section 3 pullover rib_kind + body_texture colorwork toggles, smart carrier defaults, and fail-closed validation.
elMap.pulloverBodyRib.value = "4";
elMap.pulloverCuffRib.value = "4";
elMap.pulloverRibKind.value = "rib_2x2";
elMap.pulloverTexture.value = "seed";
elMap.pulloverTexture.handlers.change();
assert.equal(elMap.pulloverColorworkOptions.hidden, true);
await elMap.runPullover.handlers.click();
const seedPulloverReq = posted.at(-1);
assert.equal(seedPulloverReq.payload.spec.rib_kind, "rib_2x2");
assert.deepEqual(JSON.parse(JSON.stringify(seedPulloverReq.payload.spec.body_texture)), { kind: "seed" });

// Open neckline reserves carrier "2" for the right shoulder, so blank secondary carrier defaults to "3".
elMap.pulloverTexture.value = "stranded_fair_isle";
elMap.pulloverTexture.handlers.change();
assert.equal(elMap.pulloverColorworkOptions.hidden, false);
assert.equal(elMap.pulloverStripeOptions.hidden, true);
assert.equal(elMap.pulloverFairIsleOptions.hidden, false);
elMap.pulloverSecondaryCarrier.value = "";
elMap.pulloverSecondaryYarn.value = "merino-contrast";
elMap.pulloverFairIsleMotif.value = "#.....#.\n.#.....#";
elMap.pulloverFairIsleTrapFloats.checked = true;
await elMap.runPullover.handlers.click();
const fiOpenNeckPulloverReq = posted.at(-1);
assert.deepEqual(JSON.parse(JSON.stringify(fiOpenNeckPulloverReq.payload.spec.body_texture)), {
  kind: "stranded_fair_isle",
  secondary_carrier: "3",
  secondary_yarn_id: "merino-contrast",
  motif_rows: ["#.....#.", ".#.....#"],
  tile_wales: true,
  tile_courses: true,
  trap_long_floats: true,
});

// Closed neckline (0 / 0) defaults blank secondary carrier to "2" on multi-carrier machines.
elMap.pulloverFrontNeckDepth.value = "0";
elMap.pulloverBackNeckDepth.value = "0";
elMap.pulloverTexture.value = "horizontal_stripes";
elMap.pulloverTexture.handlers.change();
assert.equal(elMap.pulloverStripeOptions.hidden, false);
assert.equal(elMap.pulloverFairIsleOptions.hidden, true);
await elMap.runPullover.handlers.click();
assert.deepEqual(JSON.parse(JSON.stringify(posted.at(-1).payload.spec.body_texture)), {
  kind: "horizontal_stripes",
  secondary_carrier: "2",
  secondary_yarn_id: "merino-contrast",
  primary_courses: 2,
  secondary_courses: 2,
});

// Malformed pullover Fair Isle motif and invalid rib_kind refuse before worker dispatch.
elMap.pulloverTexture.value = "stranded_fair_isle";
elMap.pulloverTexture.handlers.change();
elMap.pulloverFairIsleMotif.value = "bad!\nrow";
const beforeBadPulloverTex = posted.length;
await elMap.runPullover.handlers.click();
assert.equal(posted.length, beforeBadPulloverTex);
assert.match(elMap.error.textContent, /Fair Isle motif rows/);
elMap.pulloverFairIsleMotif.value = ".#.#\n#.#.";
elMap.pulloverRibKind.value = "brioche";
await elMap.runPullover.handlers.click();
assert.equal(posted.length, beforeBadPulloverTex);
assert.match(elMap.error.textContent, /Border Rib Kind/);
elMap.pulloverRibKind.value = "rib_1x1";
elMap.pulloverTexture.value = "stockinette";
elMap.pulloverTexture.handlers.change();
assert.equal(elMap.pulloverColorworkOptions.hidden, true);

// The drape boundary preserves selected sources, actual geometry and cancellable local work.
elMap.drapePattern.files = [localFile(rawPattern)];
elMap.drapeMaterial.files = [localFile(rawQualification)];
elMap.drapeMeasurements.files = [localFile(rawMeasurements)];
elMap.drapeBodyFit.files = [localFile(rawBodyFit)];
elMap.drapeModel.files = [new Blob([new Uint8Array([0, 128, 255, 1])])];
elMap.drapeArm.value = "35";
elMap.drapeSewSteps.value = "2";
elMap.drapeGravitySteps.value = "4";
elMap.drapeSettleSteps.value = "0";
elMap.drapeStep.value = "0.01";
elMap.drapeTolerance.value = "0.0001";
elMap.drapeSelfContact.value = "true";
elMap.drapePatch.value = "";
elMap.drapePatchRung1.value = "";
elMap.drapeView.value = "0";
// Unknown Rung-1 patch zoom zone must refuse before dispatching to worker.
elMap.drapePatchRung1.value = "collar";
const beforeBadRung1 = posted.length;
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeBadRung1, "unsupported audit_patch_rung1 zone must refuse before postMessage");
assert.match(elMap.error.textContent, /Rung-1 local yarn patch zoom/);
elMap.drapePatchRung1.value = "selvedge";
elMap.drapeSkinning.value = "lbs";
elMap.drapeHands.value = "wrist";
elMap.drapeNewtonStrategy.value = "projected_newton";
elMap.drapeNedoIterations.value = "8";
elMap.drapeIntegrator.value = "implicit_euler";
elMap.drapeRhoInf.value = "0";
elMap.drapeBendingModel.value = "quadratic";
elMap.drapeAirDrag.checked = false;
elMap.drapeRayleighMembraneS.value = "0";
elMap.drapeRayleighBendingS.value = "0";
elMap.drapeAdaptiveBarrier.checked = false;
elMap.drapeTimeSubdivision.checked = false;
// An invalid byte inside a JSON string must not turn into a new, apparently valid material.
elMap.drapeMaterial.files = [new Blob(['{"material_id":"', new Uint8Array([0xff]), '"}'])];
const beforeMalformedDrape = posted.length;
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeMalformedDrape, "invalid UTF-8 must not reach the solver");
assert.match(elMap.error.textContent, /UTF-8/);
assert.equal(elMap.cancelDrape.disabled, true);
assert.equal(elMap.drapeOut.hidden, true);
elMap.drapeMaterial.files = [localFile(rawQualification)];
// A BOM belongs to the original bytes. Leave JSON admission to the same parser as native.
elMap.drapePattern.files = [localFile("\ufeff" + rawPattern)];
await elMap.runDrape.handlers.click();
const marked = posted.at(-1);
assert.equal(marked.payload.pattern_json, "\ufeff" + rawPattern);
workerInstance.onmessage({ data: { type: "error", kind: "drape", request: marked.request, message: "Invalid JSON" } });
elMap.drapePattern.files = [localFile(rawPattern)];
ctx.showPhotoBody(photoSources, "Received");
await elMap.runDrape.handlers.click();
assert.match(elMap.error.textContent, /Confirm the wearer/);
elMap.drapePhotoConsent.checked = true;
await elMap.runDrape.handlers.click();
const photoDrape = posted.at(-1);
assert.equal(photoDrape.type, "drape");
assert.equal(photoDrape.payload.body_fit_json, rawBodyFit);
assert.equal(photoDrape.payload.measurements_json, rawMeasurements);
assert.deepEqual(Array.from(photoDrape.model_bytes), [1, 9, 7]);
elMap.drapeMeasurements.handlers.change();
assert.equal(elMap.drapePhotoConsent.checked, false);
workerInstance.onmessage({ data: { type: "error", kind: "drape", request: photoDrape.request, message: "Stale drape" } });
assert.equal(elMap.error.hidden, true);
ctx.showPhotoBody(null, "");
await elMap.runDrape.handlers.click();
const drapeReq = posted.at(-1);
assert.equal(drapeReq.type, "drape");
assert.equal(drapeReq.payload.pattern_json, rawPattern);
assert.equal(drapeReq.payload.material_json, rawQualification);
assert.equal(drapeReq.payload.measurements_json, rawMeasurements);
assert.equal(drapeReq.payload.body_fit_json, rawBodyFit);
assert.deepEqual(Array.from(drapeReq.model_bytes), [0, 128, 255, 1]);
assert.equal(drapeReq.payload.settings.self_contact, true);
assert.equal(Object.hasOwn(drapeReq.payload.settings, "newton_strategy"), false, "default projected_newton must be omitted from drape payload");
assert.equal(Object.hasOwn(drapeReq.payload.settings, "integrator"), false, "default implicit_euler must be omitted from drape payload");
assert.equal(Object.hasOwn(drapeReq.payload.settings, "bending_model"), false, "default quadratic bending_model must be omitted from drape payload");
assert.equal(Object.hasOwn(drapeReq.payload.settings, "damping"), false, "zero damping must be omitted from drape payload");
assert.equal(Object.hasOwn(drapeReq.payload.settings, "adaptive_barrier"), false, "unchecked drapeAdaptiveBarrier must be omitted from drape payload");
assert.equal(Object.hasOwn(drapeReq.payload.settings, "time_subdivision"), false, "unchecked drapeTimeSubdivision must be omitted from drape payload");
assert.equal(elMap.drapeRhoInf.disabled, true, "drapeRhoInf must stay disabled when implicit_euler is selected");
assert.equal(drapeReq.payload.use_priors, false);
assert.equal(Object.hasOwn(drapeReq.payload, "skinning"), false, "default lbs must be omitted from drape payload");
assert.equal(Object.hasOwn(drapeReq.payload, "hand_collider"), false, "default wrist collider must be omitted from drape payload");
assert.equal(drapeReq.payload.audit_patch_rung1, "selvedge");
// Opt-in newton_strategy, integrator, bending_model, damping, adaptive_barrier, and time_subdivision forward exact Rust schema fields and validate bounds fail-closed.
elMap.drapeIntegrator.value = "generalized_alpha";
elMap.drapeIntegrator.handlers.change();
assert.equal(elMap.drapeRhoInf.disabled, false, "drapeRhoInf must enable when generalized_alpha is selected");
elMap.drapeRhoInf.value = "1.5";
const beforeBadSolver = posted.length;
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeBadSolver, "out-of-range rho_inf must refuse before posting");
assert.match(elMap.error.textContent, /Generalized-α ρ∞/);
elMap.drapeRhoInf.value = "0.75";
elMap.drapeRayleighMembraneS.value = "-0.01";
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeBadSolver, "negative Rayleigh damping must refuse before posting");
assert.match(elMap.error.textContent, /Rayleigh damping/);
elMap.drapeRayleighMembraneS.value = "0.002";
elMap.drapeRayleighBendingS.value = "0";
elMap.drapeAirDrag.checked = true;
elMap.drapeNewtonStrategy.value = "adaptive_ilu";
elMap.drapeBendingModel.value = "discrete_shells";
elMap.drapeAdaptiveBarrier.checked = true;
elMap.drapeTimeSubdivision.checked = true;
await elMap.runDrape.handlers.click();
const adaptiveDrapeReq = posted.at(-1);
assert.deepEqual(JSON.parse(JSON.stringify(adaptiveDrapeReq.payload.settings.newton_strategy)), {
  kind: "adaptive_ilu",
  pcg_iters: 64,
  max_shifts: 4,
});
assert.deepEqual(JSON.parse(JSON.stringify(adaptiveDrapeReq.payload.settings.integrator)), {
  kind: "generalized_alpha",
  rho_inf: 0.75,
});
assert.equal(adaptiveDrapeReq.payload.settings.bending_model, "discrete_shells");
assert.deepEqual(JSON.parse(JSON.stringify(adaptiveDrapeReq.payload.settings.damping)), {
  air_drag: { rho_air_kg_m3: 1.225, c_normal: 1.2, c_tangent: 0.05, eps_v_m_s: 1e-3 },
  rayleigh_membrane_s: 0.002,
});
assert.deepEqual(JSON.parse(JSON.stringify(adaptiveDrapeReq.payload.settings.adaptive_barrier)), {
  target_gap_fraction: 0.5,
  min_gap_fraction: 0.05,
  growth_factor: 2.0,
  membrane_floor_scale: 1e-5,
  kappa_min: 1e-3,
  kappa_max: 1e5,
});
assert.equal(adaptiveDrapeReq.payload.settings.time_subdivision, true);
elMap.drapeNewtonStrategy.value = "projected_newton";
elMap.drapeNedoIterations.value = "8";
elMap.drapeIntegrator.value = "implicit_euler";
elMap.drapeIntegrator.handlers.change();
assert.equal(elMap.drapeRhoInf.disabled, true);
elMap.drapeRhoInf.value = "0";
elMap.drapeBendingModel.value = "quadratic";
elMap.drapeAirDrag.checked = false;
elMap.drapeRayleighMembraneS.value = "0";
elMap.drapeRayleighBendingS.value = "0";
elMap.drapeAdaptiveBarrier.checked = false;
elMap.drapeTimeSubdivision.checked = false;
// Invalid skinning/hand_collider values must refuse before posting; opt-in dqs + knuckle must forward cleanly.
const beforeBadDrapeBody = posted.length;
elMap.drapeSkinning.value = "invalid";
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeBadDrapeBody);
assert.match(elMap.error.textContent, /skinning mode/);
elMap.drapeSkinning.value = "dqs";
elMap.drapeHands.value = "elbow";
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeBadDrapeBody);
assert.match(elMap.error.textContent, /hand collider/);
elMap.drapeHands.value = "knuckle";
elMap.drapeFeet.value = "shoe";
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeBadDrapeBody);
assert.match(elMap.error.textContent, /foot collider/);
elMap.drapeFeet.value = "convex";
await elMap.runDrape.handlers.click();
const dqsDrapeReq = posted.at(-1);
assert.equal(dqsDrapeReq.payload.skinning, "dqs");
assert.equal(dqsDrapeReq.payload.hand_collider, "knuckle");
assert.equal(dqsDrapeReq.payload.foot_collider, "convex");
elMap.drapeSkinning.value = "lbs";
elMap.drapeHands.value = "wrist";
elMap.drapeFeet.value = "ankle";
elMap.drapeNewtonStrategy.value = "projected_newton";
elMap.drapeNedoIterations.value = "8";
elMap.drapeIntegrator.value = "implicit_euler";
elMap.drapeRhoInf.value = "0";
elMap.drapeBendingModel.value = "quadratic";
elMap.drapeAirDrag.checked = false;
elMap.drapeRayleighMembraneS.value = "0";
elMap.drapeRayleighBendingS.value = "0";
elMap.drapeAdaptiveBarrier.checked = false;
elMap.drapeTimeSubdivision.checked = false;
await elMap.runDrape.handlers.click();
const drapeReqDefault = posted.at(-1);
assert.equal(Object.hasOwn(drapeReqDefault.payload, "skinning"), false);
assert.equal(Object.hasOwn(drapeReqDefault.payload, "hand_collider"), false);
assert.equal(Object.hasOwn(drapeReqDefault.payload, "foot_collider"), false);
const points = [[0, 0, 0], [0.1, 0, 0], [0, 0, 0.1]];
const rung1Audit = {
  zone_id: "selvedge",
  evidence: "estimate",
  free_selvedge_edge_released: true,
  hardware_execution_authorized: false,
  physical_knitting_validated: false,
  fit_claimed: false,
};
const patchAudit = {
  zone: "boundary",
  evidence: "estimate",
  hardware_execution_authorized: false,
  physical_knitting_validated: false,
  fit_claimed: false,
};
const drapeResult = {
  report: { settled: false, gating: ["Unsettled"], patch_audit_rung1: rung1Audit },
  report_json: '{ "settled": false, "source_value":1.0000000000000001 }\n',
  receipt_json: '{ "payload_sha256":"original-seal", "residual":1.234567890123456789e-12 }\n',
  patch_audit_rung1_json: '{ "zone_id":"selvedge", "post_relax_min_clearance_m":1.2345678901234567e-4, "hardware_execution_authorized":false, "physical_knitting_validated":false, "fit_claimed":false }\n',
  mesh: { body: { vertices_m: points, triangles: [[0, 1, 2]] },
    garment: { triangles: [[0, 1, 2]], frames_m: [points, points], stitch_ids: [0, 1, 2] } },
  files: [], archive_base64: zipBytes.toString("base64"), archive_sha256: "d".repeat(64),
  hardware_execution_authorized: false, physical_knitting_validated: false, fit_claimed: false,
};
const replyDrape = (request, result = drapeResult) => workerInstance.onmessage({
  data: { type: "result", kind: "drape", request, result },
});
const exerciseReturnedPatternAncestor = async (expectedPattern) => {
  const qualification = localFile(rawQualification);
  const receipt = localFile(rawReceipt);
  elMap.exportQualification.files = [qualification];
  elMap.exportDrapeReceipt.files = [receipt];
  elMap.exportMaterialSha256.value = "a".repeat(64);
  elMap.drapeMaterial.files = [localFile('{"material":"synthetic"}')];
  elMap.drapeMeasurements.files = [localFile('{"records":[]}')];
  elMap.drapeModel.files = [localFile("ANNY")];
  elMap.drapeBodyFit.value = "";
  elMap.drapePatch.value = "";
  elMap.drapePatchRung1.value = "";
  await elMap.runExport.handlers.click();
  assert.equal(posted.at(-1).payload.pattern_json, expectedPattern);
  replyExport(posted.at(-1).request);
  for (let round = 0; round < 2; round++) {
    elMap.useExportedForDrapeBtn.handlers.click();
    await elMap.runDrape.handlers.click();
    assert.equal(posted.at(-1).payload.pattern_json, expectedPattern);
    replyDrape(posted.at(-1).request);
    assert.equal(elMap.useDrapedForExportBtn.disabled, false);
    elMap.useDrapedForExportBtn.handlers.click();
    await elMap.runExport.handlers.click();
    assert.equal(posted.at(-1).payload.pattern_json, expectedPattern);
    assert.equal(posted.at(-1).payload.drape_receipt_json, rawReceipt);
    replyExport(posted.at(-1).request);
    assert.equal(elMap.exportOut.hidden, false);
  }
  return { qualification, receipt, request: posted.at(-1).request };
};
replyDrape(drapeReq.request);
replyDrape(adaptiveDrapeReq.request);
replyDrape(dqsDrapeReq.request);
replyDrape(drapeReqDefault.request);
assert.equal(elMap.drapeOut.hidden, false);
assert.equal(elMap.cancelDrape.disabled, true, "completed work no longer needs cancellation");
assert.match(elMap.drapeSummary.textContent, /settled: false · flags: Unsettled/);
assert.match(elMap.drapeSummary.textContent, /Rung-1 zoom \(selvedge\): evidence=estimate/);
assert.equal(elMap.drapeFrame.value, "1");
assert.match(elMap.drapeFrameLabel.textContent, /State 1 of 1/);
elMap.drapeFrame.value = "0";
elMap.drapeFrame.handlers.input();
assert.match(elMap.drapeFrameLabel.textContent, /State 0 of 1/);
const drapeReportLink = elMap.drapeDownloads.children.find((a) => a.download === "sim_report.json");
assert.equal(await blobByUrl.get(drapeReportLink.href).text(), drapeResult.report_json);
const drapeReceiptLink = elMap.drapeDownloads.children.find((a) => a.download === "knit_drape_receipt.json");
assert.equal(await blobByUrl.get(drapeReceiptLink.href).text(), drapeResult.receipt_json);
const drapeRung1Link = elMap.drapeDownloads.children.find((a) => a.download === "patch_audit_rung1.json");
assert(drapeRung1Link, "Rung-1 patch audit must emit patch_audit_rung1.json download link");
assert.equal(
  await blobByUrl.get(drapeRung1Link.href).text(),
  drapeResult.patch_audit_rung1_json,
  "patch_audit_rung1.json must preserve exact Rust-generated JSON without JS reserialization",
);
// Stale WASM omitting requested Rung-1 patch audit or exact JSON must refuse fail-closed.
await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  report: { settled: false, gating: ["Unsettled"] },
  patch_audit_rung1_json: undefined,
});
assert.match(elMap.error.textContent, /omitted the requested Rung-1 patch audit/);
assert.equal(elMap.drapeOut.hidden, true);
await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  patch_audit_rung1_json: undefined,
});
assert.match(elMap.error.textContent, /omitted the Rust-generated Rung-1 patch audit JSON/);
assert.equal(elMap.drapeOut.hidden, true);
// Continuum patch_audit.json must also preserve exact Rust JSON and refuse omission when requested.
elMap.drapePatch.value = "boundary";
elMap.drapePatchRung1.value = "";
await elMap.runDrape.handlers.click();
const patchJson = '{ "zone":"boundary", "jamming_margin":0.1234567890123456, "hardware_execution_authorized":false, "physical_knitting_validated":false, "fit_claimed":false }\n';
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  report: { settled: false, gating: ["Unsettled"], patch_audit: patchAudit },
  patch_audit_json: patchJson,
  patch_audit_rung1_json: undefined,
});
const drapePatchLink = elMap.drapeDownloads.children.find((a) => a.download === "patch_audit.json");
assert(drapePatchLink, "continuum patch audit must emit patch_audit.json download link");
assert.equal(await blobByUrl.get(drapePatchLink.href).text(), patchJson);
// Malformed or tampered raw patch_audit_json must refuse fail-closed before download.
await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  report: { settled: false, gating: ["Unsettled"], patch_audit: patchAudit },
  patch_audit_json: "{not-valid-json",
  patch_audit_rung1_json: undefined,
});
assert.match(elMap.error.textContent, /malformed continuum patch audit JSON/);
assert.equal(elMap.drapeOut.hidden, true);
await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  report: { settled: false, gating: ["Unsettled"], patch_audit: patchAudit },
  patch_audit_json: '{ "zone":"boundary", "hardware_execution_authorized":false, "physical_knitting_validated":false, "fit_claimed":true }\n',
  patch_audit_rung1_json: undefined,
});
assert.match(elMap.error.textContent, /inconsistent or unsupported continuum patch audit JSON/);
assert.equal(elMap.drapeOut.hidden, true);
await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  report: { settled: false, gating: ["Unsettled"], patch_audit: patchAudit },
  patch_audit_json: undefined,
  patch_audit_rung1_json: undefined,
});
assert.match(elMap.error.textContent, /omitted the Rust-generated continuum patch audit JSON/);
assert.equal(elMap.drapeOut.hidden, true);
// Tampered raw patch_audit_rung1_json must also refuse fail-closed even when report.patch_audit_rung1 is clean.
elMap.drapePatch.value = "";
elMap.drapePatchRung1.value = "selvedge";
await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  patch_audit_rung1_json: '{ "zone_id":"selvedge", "hardware_execution_authorized":false, "physical_knitting_validated":false, "fit_claimed":true }\n',
});
assert.match(elMap.error.textContent, /inconsistent or unsupported Rung-1 patch audit JSON/);
assert.equal(elMap.drapeOut.hidden, true);
elMap.drapePatch.value = "";
elMap.drapePatchRung1.value = "";
elMap.drapePatchRung1.handlers.change();
assert.equal(elMap.drapeOut.hidden, true, "changing drapePatchRung1 must invalidate stale drape results");
// Adaptive barrier & time subdivision summary tags and toggle invalidation.
elMap.drapePatch.value = "";
elMap.drapePatchRung1.value = "";
elMap.drapeAdaptiveBarrier.checked = true;
elMap.drapeTimeSubdivision.checked = true;
await elMap.runDrape.handlers.click();
const solverReport = {
  settled: true,
  gating: [],
  pattern_name: "adaptive_panel",
  pattern_sha256: "b".repeat(64),
  settings: { adaptive_barrier: { kappa_min: 1e-3, kappa_max: 1e5 }, time_subdivision: true },
};
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "drape",
    request: posted.at(-1).request,
    result: {
      report: solverReport,
      report_json: JSON.stringify(solverReport),
      receipt_json: '{"schema":"ftx-drape-uncertainty/1"}',
      surface_json: "{}",
      mesh: {
        body: { vertices_m: points, triangles: [[0, 1, 2]] },
        garment: { triangles: [[0, 1, 2]], frames_m: [points], stitch_ids: [0, 1, 2] },
      },
      files: [],
      archive_base64: Buffer.alloc(22).toString("base64"),
      archive_sha256: "c".repeat(64),
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      fit_claimed: false,
    },
  },
});
assert.equal(elMap.drapeOut.hidden, false);
assert.match(elMap.drapeSummary.textContent, /solver=adaptive_barrier\+time_subdivision/);
// Stale WASM omitting requested adaptive_barrier or time_subdivision must refuse fail-closed.
await elMap.runDrape.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "drape",
    request: posted.at(-1).request,
    result: {
      report: { settled: true, gating: [], settings: { time_subdivision: true } },
      report_json: JSON.stringify({ settled: true, gating: [], settings: { time_subdivision: true } }),
      receipt_json: '{"schema":"ftx-drape-uncertainty/1"}',
      surface_json: "{}",
      mesh: {
        body: { vertices_m: points, triangles: [[0, 1, 2]] },
        garment: { triangles: [[0, 1, 2]], frames_m: [points], stitch_ids: [0, 1, 2] },
      },
      files: [],
      archive_base64: Buffer.alloc(22).toString("base64"),
      archive_sha256: "c".repeat(64),
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      fit_claimed: false,
    },
  },
});
assert.match(elMap.error.textContent, /omitted the requested adaptive IPC barrier policy/);
assert.equal(elMap.drapeOut.hidden, true);
await elMap.runDrape.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "drape",
    request: posted.at(-1).request,
    result: {
      report: { settled: true, gating: [], settings: { adaptive_barrier: { kappa_min: 1e-3 } } },
      report_json: JSON.stringify({ settled: true, gating: [], settings: { adaptive_barrier: { kappa_min: 1e-3 } } }),
      receipt_json: '{"schema":"ftx-drape-uncertainty/1"}',
      surface_json: "{}",
      mesh: {
        body: { vertices_m: points, triangles: [[0, 1, 2]] },
        garment: { triangles: [[0, 1, 2]], frames_m: [points], stitch_ids: [0, 1, 2] },
      },
      files: [],
      archive_base64: Buffer.alloc(22).toString("base64"),
      archive_sha256: "c".repeat(64),
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      fit_claimed: false,
    },
  },
});
assert.match(elMap.error.textContent, /omitted the requested automatic step halving setting/);
assert.equal(elMap.drapeOut.hidden, true);
// Stale WASM omitting requested newton_strategy / damping must also refuse fail-closed.
elMap.drapeAdaptiveBarrier.checked = false;
elMap.drapeTimeSubdivision.checked = false;
elMap.drapeNewtonStrategy.value = "adaptive_ilu";
elMap.drapeRayleighMembraneS.value = "0.002";
await elMap.runDrape.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "drape",
    request: posted.at(-1).request,
    result: {
      report: { settled: true, gating: [], settings: { damping: { rayleigh_membrane_s: 0.002 } } },
      report_json: JSON.stringify({ settled: true, gating: [], settings: { damping: { rayleigh_membrane_s: 0.002 } } }),
      receipt_json: '{"schema":"ftx-drape-uncertainty/1"}',
      surface_json: "{}",
      mesh: {
        body: { vertices_m: points, triangles: [[0, 1, 2]] },
        garment: { triangles: [[0, 1, 2]], frames_m: [points], stitch_ids: [0, 1, 2] },
      },
      files: [],
      archive_base64: Buffer.alloc(22).toString("base64"),
      archive_sha256: "c".repeat(64),
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      fit_claimed: false,
    },
  },
});
assert.match(elMap.error.textContent, /omitted the requested Newton strategy/);
assert.equal(elMap.drapeOut.hidden, true);
await elMap.runDrape.handlers.click();
const fullSolverReport = {
  settled: true,
  gating: [],
  pattern_name: "ilu_panel",
  pattern_sha256: "b".repeat(64),
  settings: {
    newton_strategy: { kind: "adaptive_ilu", pcg_iters: 64, max_shifts: 4 },
    damping: { rayleigh_membrane_s: 0.002 },
  },
};
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "drape",
    request: posted.at(-1).request,
    result: {
      report: fullSolverReport,
      report_json: JSON.stringify(fullSolverReport),
      receipt_json: '{"schema":"ftx-drape-uncertainty/1"}',
      surface_json: "{}",
      mesh: {
        body: { vertices_m: points, triangles: [[0, 1, 2]] },
        garment: { triangles: [[0, 1, 2]], frames_m: [points], stitch_ids: [0, 1, 2] },
      },
      files: [],
      archive_base64: Buffer.alloc(22).toString("base64"),
      archive_sha256: "c".repeat(64),
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      fit_claimed: false,
    },
  },
});
assert.equal(elMap.drapeOut.hidden, false);
assert.match(elMap.drapeSummary.textContent, /solver=adaptive_ilu\+damping/);
// NeDO knit-drape UI: selecting nedo_fixed enables NeDO controls, refuses without weights before reading body model,
// validates local weights via worker, sends nedo_weights_request, and renders fixed-budget no-claim note honestly.
elMap.drapeRayleighMembraneS.value = "0";
elMap.drapeNewtonStrategy.value = "nedo_fixed";
elMap.drapeNewtonStrategy.handlers.change();
assert.equal(elMap.drapeNedoIterations.disabled, false, "NeDO strategy must enable drapeNedoIterations");
assert.equal(elMap.drapeNedoWeightsFile.disabled, false, "NeDO strategy must enable drapeNedoWeightsFile");
const postedBeforeMissingNedo = posted.length;
await elMap.runDrape.handlers.click();
assert.equal(posted.length, postedBeforeMissingNedo, "NeDO drape without validated weights must refuse before postMessage");
assert.match(elMap.error.textContent, /Load a validated local \.ftxnedo or \.nedo NeDO weights file/);
elMap.drapeNedoWeightsFile.files = [{
  size: 12,
  arrayBuffer: async () => new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]).buffer,
}];
await elMap.drapeNedoWeightsFile.handlers.change({ target: elMap.drapeNedoWeightsFile });
const nedoWeightsMsg = posted.at(-1);
assert.equal(nedoWeightsMsg.type, "nedoWeights");
assert.equal(nedoWeightsMsg.bytes.byteLength, 12);
workerInstance.onmessage({
  data: {
    type: "nedoWeights",
    kind: "nedoWeights",
    request: nedoWeightsMsg.request,
    summary: { header: { width: 128, depth: 3 }, param_count: 112643, payload_sha256: "e".repeat(64) },
  },
});
assert.match(elMap.drapeNedoWeightsStatus.textContent, /W=128, D=3, 112643 params, sha256=eeeeeeeeeeee/);
elMap.drapeNedoIterations.value = "10";
await elMap.runDrape.handlers.click();
const nedoDrapeMsg = posted.at(-1);
assert.equal(nedoDrapeMsg.type, "drape");
assert.equal(nedoDrapeMsg.nedo_weights_request, nedoWeightsMsg.request);
assert.deepEqual(JSON.parse(JSON.stringify(nedoDrapeMsg.payload.settings.newton_strategy)), {
  kind: "nedo",
  iterations: 10,
  polish: "fixed_iterations",
  truncation: "dat",
  inertial_predictor: true,
  monotone_guard: true,
});
const nedoSolverReport = {
  settled: false,
  gating: ["nedo_fixed_budget_not_newton_converged"],
  pattern_name: "nedo_panel",
  pattern_sha256: "b".repeat(64),
  settings: { newton_strategy: nedoDrapeMsg.payload.settings.newton_strategy },
  numerical: {
    nedo: {
      polish: "fixed_iterations",
      truncation: "dat",
      nedo_iterations_total: 40,
      fixed_budget_steps: 4,
      max_final_residual_n: 0.02,
      no_claim: "Fixed-iteration NeDO steps certify penetration-free DAT/ACCD and constitutive-domain admission only; they are not Newton-tolerance equilibrium certificates or physical fit claims.",
    },
  },
};
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "drape",
    request: nedoDrapeMsg.request,
    result: {
      report: nedoSolverReport,
      report_json: JSON.stringify(nedoSolverReport),
      receipt_json: '{"schema":"ftx-drape-uncertainty/1"}',
      surface_json: "{}",
      mesh: {
        body: { vertices_m: points, triangles: [[0, 1, 2]] },
        garment: { triangles: [[0, 1, 2]], frames_m: [points], stitch_ids: [0, 1, 2] },
      },
      files: [],
      archive_base64: Buffer.alloc(22).toString("base64"),
      archive_sha256: "c".repeat(64),
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      fit_claimed: false,
    },
  },
});
assert.equal(elMap.drapeOut.hidden, false);
assert.match(elMap.drapeSummary.textContent, /solver=nedo\(fixed_iterations, k=10\)/);
assert.match(elMap.drapeSummary.textContent, /Fixed-iteration NeDO steps certify penetration-free DAT\/ACCD/);

// A replacement weights file can still be reading when the current solve is cancelled.
// Neither its bytes nor its failure may cross into the newly started worker.
for (const outcome of ["resolve", "reject"]) {
  elMap.drapeNewtonStrategy.value = "projected_newton";
  elMap.drapeNewtonStrategy.handlers.change();
  await elMap.runDrape.handlers.click();
  const oldWorker = workerInstance;
  elMap.drapeNewtonStrategy.value = "nedo_fixed";
  elMap.drapeNewtonStrategy.handlers.change();
  let finishWeightsRead;
  elMap.drapeNedoWeightsFile.value = "pending.ftxnedo";
  elMap.drapeNedoWeightsFile.files = [{
    size: 12,
    arrayBuffer: () => new Promise((resolve, reject) => {
      finishWeightsRead = () => outcome === "resolve"
        ? resolve(new Uint8Array(12).buffer)
        : reject(new Error("Cancelled weights file could not be read"));
    }),
  }];
  const readingWeights = elMap.drapeNedoWeightsFile.handlers.change({ target: elMap.drapeNedoWeightsFile });
  const beforeCancelledWeightsRead = posted.length;
  assert.equal(elMap.cancelDrape.disabled, false, "the running solve remains cancellable during a weights read");
  elMap.cancelDrape.handlers.click();
  assert.equal(oldWorker.terminated, true);
  assert.equal(elMap.drapeNedoWeightsFile.value, "");
  workerInstance.onmessage({ data: { type: "ready" } });
  finishWeightsRead();
  await readingWeights;
  assert.equal(posted.length, beforeCancelledWeightsRead, "a cancelled weights read must not mutate the replacement worker");
  assert.equal(elMap.drapeNedoWeightsStatus.textContent, "No NeDO weights loaded");
  assert.equal(elMap.error.hidden, true, "a cancelled read failure must not overwrite the restarted engine status");
  await elMap.runDrape.handlers.click();
  assert.equal(posted.length, beforeCancelledWeightsRead, "restarted NeDO needs a newly selected, validated weights file");
  assert.match(elMap.error.textContent, /Load a validated local \.ftxnedo/);
}

// Engine failure also retires pending reads and in-flight validation replies.
let rejectFailedWeightsRead;
elMap.drapeNedoWeightsFile.value = "unread.ftxnedo";
elMap.drapeNedoWeightsFile.files = [{
  size: 12,
  arrayBuffer: () => new Promise((_, reject) => { rejectFailedWeightsRead = reject; }),
}];
const readingFailedWeights = elMap.drapeNedoWeightsFile.handlers.change({ target: elMap.drapeNedoWeightsFile });
const beforeFailedWeightsRead = posted.length;
workerInstance.onerror({ message: "weights engine outage" });
rejectFailedWeightsRead(new Error("Obsolete weights read failed"));
await readingFailedWeights;
assert.equal(posted.length, beforeFailedWeightsRead, "a read from a failed engine must not send a clear command afterward");
assert.equal(elMap.error.textContent, "weights engine outage");
assert.equal(elMap.drapeNedoWeightsStatus.textContent, "No NeDO weights loaded");
assert.equal(elMap.drapeNedoWeightsFile.value, "");
workerInstance.onmessage({ data: { type: "ready" } });
elMap.drapeNedoWeightsFile.value = "validating.ftxnedo";
elMap.drapeNedoWeightsFile.files = [{ size: 12, arrayBuffer: async () => new Uint8Array(12).buffer }];
await elMap.drapeNedoWeightsFile.handlers.change({ target: elMap.drapeNedoWeightsFile });
const failedValidationRequest = posted.at(-1).request;
workerInstance.onmessageerror();
workerInstance.onmessage({ data: {
  type: "nedoWeights", kind: "nedoWeights", request: failedValidationRequest,
  summary: { header: { width: 128, depth: 3 }, param_count: 112643, payload_sha256: "e".repeat(64) },
} });
assert.equal(elMap.drapeNedoWeightsStatus.textContent, "No NeDO weights loaded", "a late validation cannot restore weights after engine failure");
assert.match(elMap.error.textContent, /unreadable message/);
assert.equal(elMap.runDrape.disabled, true);
workerInstance.onmessage({ data: { type: "ready" } });
elMap.drapeNedoIterations.value = "8";
elMap.drapeNewtonStrategy.value = "projected_newton";
elMap.drapeNewtonStrategy.handlers.change();
assert.equal(elMap.drapeNedoIterations.disabled, true, "non-NeDO strategy must disable drapeNedoIterations");
assert.equal(elMap.drapeNedoWeightsFile.disabled, true, "non-NeDO strategy must disable drapeNedoWeightsFile");
assert.equal(elMap.drapeOut.hidden, true, "changing drapeNewtonStrategy must invalidate stale drape results");
elMap.drapeRayleighMembraneS.value = "0";
elMap.drapeRayleighMembraneS.handlers.change();
elMap.drapeAdaptiveBarrier.checked = false;
elMap.drapeAdaptiveBarrier.handlers.change();
assert.equal(elMap.drapeOut.hidden, true, "toggling drapeAdaptiveBarrier must invalidate stale drape results");
elMap.drapeTimeSubdivision.checked = false;
elMap.drapeTimeSubdivision.handlers.change();
assert(!activeUrls.has(drapeRung1Link.href));
assert(!activeUrls.has(drapeReceiptLink.href));
replyDrape(drapeReq.request);
assert.equal(elMap.drapeDownloads.children.length, 0);
// Tampered Rung-1 honesty claim must refuse fail-closed.
await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, {
  ...drapeResult,
  report: { ...drapeResult.report, patch_audit_rung1: { ...rung1Audit, fit_claimed: true } },
});
assert.match(elMap.error.textContent, /unsupported Rung-1 patch audit claim/);
assert.equal(elMap.drapeOut.hidden, true);

// Invalidating a result does not stop its synchronous WASM solve. Keep cancellation
// available until every outstanding request completes or its worker is terminated.
await elMap.runDrape.handlers.click();
const supersededDrape = posted.at(-1);
elMap.drapeMaterial.handlers.change();
assert.equal(elMap.cancelDrape.disabled, false, "input edits must not disable cancellation of a running solve");
assert.equal(elMap.drapeOut.hidden, true);
elMap.drapeMaterial.files = [{ size: 2, arrayBuffer: async () => { throw new Error("Drape material could not be read"); } }];
const beforeDrapeReadFailure = posted.length;
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeDrapeReadFailure);
assert.match(elMap.error.textContent, /Drape material could not be read/);
assert.equal(elMap.cancelDrape.disabled, false, "a failed replacement read leaves the earlier solve cancellable");
elMap.drapeMaterial.files = [localFile(rawQualification)];
await elMap.runDrape.handlers.click();
const replacementDrape = posted.at(-1);
replyDrape(supersededDrape.request);
assert.equal(elMap.drapeOut.hidden, true, "an invalidated solve must not restore stale geometry or downloads");
assert.equal(elMap.cancelDrape.disabled, false, "an old completion must not disable cancellation of the replacement solve");
replyDrape(replacementDrape.request);
assert.equal(elMap.drapeOut.hidden, false);
assert.equal(elMap.cancelDrape.disabled, true, "all completed or failed requests must release cancellation state");

await elMap.runDrape.handlers.click();
replyDrape(posted.at(-1).request, { ...drapeResult, fit_claimed: true });
assert.match(elMap.error.textContent, /unsupported drape claim/);
assert.equal(elMap.drapeOut.hidden, true);
elMap.drapeGravitySteps.value = "512";
const beforeDrapeLimit = posted.length;
await elMap.runDrape.handlers.click();
assert.equal(posted.length, beforeDrapeLimit);
assert.match(elMap.error.textContent, /complete drape schedule/);
elMap.drapeGravitySteps.value = "4";
const beforeDrapeOversize = oversizedReadCount;
elMap.drapeMaterial.files = [oversizedFile(16 * 1024 * 1024 + 1)];
await elMap.runDrape.handlers.click();
assert.equal(oversizedReadCount, beforeDrapeOversize);
elMap.drapeMaterial.files = [localFile(rawQualification)];
await elMap.runDrape.handlers.click();
const cancelledDrape = posted.at(-1);
const drapeWorker = workerInstance;
elMap.drapeGravitySteps.handlers.input();
assert.equal(elMap.cancelDrape.disabled, false, "an edited request remains explicitly cancellable");
elMap.cancelDrape.handlers.click();
assert(drapeWorker.terminated);
assert(elMap.cancelDrape.disabled);
assert(elMap.runDrape.disabled);
assert(elMap.runPullover.disabled);
drapeWorker.onmessage({ data: { type: "result", kind: "drape", request: cancelledDrape.request, result: drapeResult } });
assert.equal(elMap.drapeDownloads.children.length, 0);
workerInstance.onmessage({ data: { type: "ready" } });

// Section 7: Exp-4 calibration swatch kit (dye_swatch) & saved dye program export (dye_export).
const dyeArchiveBase64 = Buffer.from("PK\x05\x06" + "\0".repeat(20)).toString("base64");
const rawCustomDyeMachine = '{\n  "id": "custom-piezo",\n  "oven_length_m": 1.200\n}\n';
const rawDyeQual = '{\n  "id": "exp4-qual",\n  "washing_off_validated": true\n}\n';
const dyeMatSha = "a".repeat(64);
const dyeSwatchResult = {
  machine: "custom-piezo",
  program_json: rawRustDyeProgram,
  qualification_template_json: '{\n  "evidence": "estimate"\n}\n',
  cert_json: '{\n  "hardware_execution_authorized": false\n}\n',
  hazards: { peak_dry_tension_n: 0.4, peak_wet_tension_n: 0.5 },
  gcode_sha256: "b".repeat(64),
  wearer_age_class: "calibration_swatch_only",
  not_for_garment_wear: true,
  zip_name: "exp4-dye-swatch.zip",
  files: [{ name: "exp4_dye_program.json", bytes: rawRustDyeProgram.length, sha256: "c".repeat(64) }],
  archive_base64: dyeArchiveBase64,
  archive_sha256: "d".repeat(64),
  hardware_execution_authorized: false,
  physical_dyeing_validated: false,
  fit_claimed: false,
};
const dyeExportResult = {
  machine: "piezo-cmyk",
  program_sha256: "e".repeat(64),
  material_sha256: dyeMatSha,
  program_json: rawRustDyeProgram,
  uncertainty_receipt_json: rawRustDyeReceipt,
  cert_json: '{\n  "hardware_execution_authorized": false\n}\n',
  hazards: { peak_dry_tension_n: 0.4, peak_wet_tension_n: 0.5 },
  gcode_sha256: "f".repeat(64),
  not_for_garment_wear: false,
  zip_name: "dye-export.zip",
  files: [{ name: "dye_program.json", bytes: rawRustDyeProgram.length, sha256: "1".repeat(64) }],
  archive_base64: dyeArchiveBase64,
  archive_sha256: "2".repeat(64),
  hardware_execution_authorized: false,
  physical_dyeing_validated: false,
  fit_claimed: false,
};
elMap.dyeExportKind.value = "swatch";
elMap.dyeExportMachine.value = "piezo-cmyk";
elMap.dyeExportMachineFile.files = [localFile(rawCustomDyeMachine)];
elMap.dyeExportMachineFile.handlers.change();
assert.equal(elMap.dyeExportMachine.disabled, true, "custom dye machine JSON must visually disable preset dropdown");
elMap.dyeExportYarn.value = "cotton-120tex";
elMap.dyeExportMaterialSha256.value = "";
await elMap.runDyeExport.handlers.click();
const dyeSwatchReq = posted.at(-1);
assert.equal(dyeSwatchReq.type, "dye_swatch");
assert.equal(dyeSwatchReq.payload.machine_json, rawCustomDyeMachine);
assert.equal(dyeSwatchReq.payload.yarn_id, "cotton-120tex");
assert.equal(elMap.cancelDyeExport.disabled, false);
workerInstance.onmessage({ data: { type: "result", kind: "dye_export", request: dyeSwatchReq.request, result: dyeSwatchResult } });
assert.equal(elMap.cancelDyeExport.disabled, true);
assert.equal(elMap.dyeExportOut.hidden, false);
assert(elMap.dyeExportDownloads.children.some((a) => a.download === "exp4-dye-swatch.zip"));
assert(elMap.dyeExportDownloads.children.some((a) => a.download === "qualification_template.json"));
const tplLink = elMap.dyeExportDownloads.children.find((a) => a.download === "qualification_template.json");
assert.equal(await blobByUrl.get(tplLink.href).text(), dyeSwatchResult.qualification_template_json);

// Saved dye program mode enforces independent 64-hex material_sha256 when qualification is supplied.
elMap.dyeExportKind.value = "saved";
elMap.dyeExportMachineFile.files = [];
elMap.dyeExportKind.handlers.change();
assert.equal(elMap.dyeExportOut.hidden, true, "switching dye export mode must withdraw prior archive");
assert.equal(elMap.dyeExportMachine.disabled, false);
elMap.dyeExportProgram.files = [localFile(rawRustDyeProgram)];
elMap.dyeExportQualification.files = [];
elMap.dyeExportReceipt.files = [localFile(rawRustDyeReceipt)];
elMap.dyeExportMaterialSha256.value = dyeMatSha;
const beforeOrphanDyeMat = posted.length;
await elMap.runDyeExport.handlers.click();
assert.equal(posted.length, beforeOrphanDyeMat, "saved dye export material_sha256 without qualification must refuse before worker");
assert.match(elMap.error.textContent, /requires choosing an Exp-4 Dye Qualification JSON/);

elMap.dyeExportQualification.files = [localFile(rawDyeQual)];
elMap.dyeExportMaterialSha256.value = "";
const beforeMissingDyeMat = posted.length;
await elMap.runDyeExport.handlers.click();
assert.equal(posted.length, beforeMissingDyeMat, "dye qualification without material_sha256 must refuse before worker");
assert.match(elMap.error.textContent, /64-character source material SHA-256/);

elMap.dyeExportMaterialSha256.value = dyeMatSha;
await elMap.runDyeExport.handlers.click();
const dyeExportReq = posted.at(-1);
assert.equal(dyeExportReq.type, "dye_export");
assert.equal(dyeExportReq.payload.program_json, rawRustDyeProgram);
assert.equal(dyeExportReq.payload.qualification_json, rawDyeQual);
assert.equal(dyeExportReq.payload.uncertainty_receipt_json, rawRustDyeReceipt);
assert.equal(dyeExportReq.payload.material_sha256, dyeMatSha);
workerInstance.onmessage({ data: { type: "result", kind: "dye_export", request: dyeExportReq.request, result: dyeExportResult } });
assert.equal(elMap.dyeExportOut.hidden, false);
assert(elMap.dyeExportDownloads.children.some((a) => a.download === "dye-export.zip"));
assert(elMap.dyeExportDownloads.children.some((a) => a.download === "dye_uncertainty_receipt.json"));
windowHandlers.pagehide();
assert.equal(activeUrls.size, 0, "pagehide must revoke Section 7 dye export URLs");
assert.equal(elMap.dyeExportOut.hidden, true);

// Oversized dye source refuses before reading its bytes; unsafe claim refuses render.
const beforeDyeOversize = oversizedReadCount;
elMap.dyeExportProgram.files = [oversizedFile(4 * 1024 * 1024 + 1)];
await elMap.runDyeExport.handlers.click();
assert.equal(oversizedReadCount, beforeDyeOversize, "oversized dye file must not be read");
elMap.dyeExportProgram.files = [localFile(rawRustDyeProgram)];
await elMap.runDyeExport.handlers.click();
workerInstance.onmessage({
  data: { type: "result", kind: "dye_export", request: posted.at(-1).request, result: { ...dyeExportResult, physical_dyeing_validated: true } },
});
assert.match(elMap.error.textContent, /unsupported dye export claim/);
assert.equal(elMap.dyeExportOut.hidden, true);

// Section 6 Regime 3 (custom dye rig + Knitout v2) + one-click lossless handoff into Section 7 Verify & Export.
const rawKnitoutForRegime3 = ";!knitout-2\n;;Machine: kniterate-7e\nknit + f1 1\n";
const beforeBadRegime3 = posted.length;
elMap.dyeRegime.value = "regime1_a_stripes";
elMap.dyeKnitoutFile.files = [oversizedFile(32)];
await elMap.runDye.handlers.click();
assert.equal(posted.length, beforeBadRegime3, "Knitout file with non-Regime-3 must refuse before reading");
assert.match(elMap.error.textContent, /Regime 3/);
elMap.dyeKnitoutFile.files = [];
elMap.dyeKnitMachine.value = "kniterate-7e";
await elMap.runDye.handlers.click();
assert.equal(posted.length, beforeBadRegime3, "knit_machine without Knitout file must refuse");
assert.match(elMap.error.textContent, /requires choosing a Knitout/);

elMap.dyeRegime.value = "regime3_inline_dancer";
elMap.dyeKnitMachine.value = "";
await elMap.runDye.handlers.click();
assert.equal(posted.length, beforeBadRegime3, "Regime 3 without Knitout file must refuse fail-fast");
assert.match(elMap.error.textContent, /requires choosing a Knitout/);

elMap.dyeMachineFile.files = [localFile(rawCustomDyeMachine)];
elMap.dyeMachineFile.handlers.change();
assert.equal(elMap.dyeMachine.disabled, true, "Section 6 custom dye rig JSON must disable preset dropdown");
elMap.dyeKnitoutFile.files = [localFile(rawKnitoutForRegime3)];
elMap.dyeKnitMachine.value = "kniterate-7e";
await elMap.runDye.handlers.click();
const regime3DyeReq = posted.at(-1);
assert.equal(regime3DyeReq.type, "dye");
assert.equal(regime3DyeReq.payload.regime, "regime3_inline_dancer");
assert.equal(regime3DyeReq.payload.machine_json, rawCustomDyeMachine);
assert.equal(regime3DyeReq.payload.knitout_text, rawKnitoutForRegime3);
assert.equal(regime3DyeReq.payload.knit_machine, "kniterate-7e");
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: regime3DyeReq.request,
    result: {
      machine: "custom-piezo",
      stage1_transport_model: "gaussian_capillary_surrogate",
      regime3_intake_events: 14,
      grid: [4, 4],
      delta_e00_p50: 1.0,
      delta_e00_p95: 2.0,
      gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40,
      coherent_horizon_flatbed_stitches: 35,
      iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]),
      pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false,
      physical_dyeing_validated: false,
      fit_claimed: false,
    },
  },
});
assert.match(elMap.dyeMetrics.textContent, /intake_events=14/);
assert.equal(elMap.useOptimizedDyeBtn.disabled, false);

// One-click handoff sends exact Rust program_json, uncertainty_receipt_json, and custom machine_json into Section 7.
elMap.dyeExportProgram.files = [localFile('{"stale_program":true}')];
elMap.dyeExportReceipt.files = [localFile('{"stale_receipt":true}')];
elMap.dyeExportMachineFile.files = [localFile('{"stale_machine":true}')];
elMap.dyeExportQualification.files = [];
elMap.dyeExportMaterialSha256.value = "";
elMap.useOptimizedDyeBtn.handlers.click();
assert.equal(elMap.dyeExportKind.value, "saved");
assert.equal(elMap.dyeExportHandoff.hidden, false);
assert.equal(elMap.dyeExportMachine.disabled, true, "handed-off custom rig must disable Section 7 preset dropdown");
assert.match(elMap.dyeExportHandoffText.textContent, /custom-piezo/);
await elMap.runDyeExport.handlers.click();
const handedOffDyeExportReq = posted.at(-1);
assert.equal(handedOffDyeExportReq.type, "dye_export");
assert.equal(handedOffDyeExportReq.payload.program_json, rawRustDyeProgram);
assert.equal(handedOffDyeExportReq.payload.uncertainty_receipt_json, rawRustDyeReceipt);
assert.equal(handedOffDyeExportReq.payload.machine_json, rawCustomDyeMachine);
workerInstance.onmessage({ data: { type: "result", kind: "dye_export", request: handedOffDyeExportReq.request, result: dyeExportResult } });
assert.equal(elMap.dyeExportOut.hidden, false);

// Manual #dyeExportProgram selection clears Section 6 handoff; editing Section 6 withdraws both Section 6 and dependent Section 7 output.
elMap.dyeExportProgram.files = [localFile('{"manual_dye":true}\n')];
elMap.dyeExportProgram.handlers.change();
assert.equal(elMap.dyeExportHandoff.hidden, true);
elMap.useOptimizedDyeBtn.handlers.click();
assert.equal(elMap.dyeExportHandoff.hidden, false);
elMap.clearDyeExportHandoff.handlers.click();
assert.equal(elMap.dyeExportHandoff.hidden, true);
elMap.useOptimizedDyeBtn.handlers.click();
await elMap.runDyeExport.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "dye_export", request: posted.at(-1).request, result: dyeExportResult } });
assert.equal(elMap.dyeExportOut.hidden, false);
elMap.dyeEps.value = "0.003";
elMap.dyeEps.handlers.input();
assert.equal(elMap.dyeOut.hidden, true);
assert.equal(elMap.useOptimizedDyeBtn.disabled, true);
assert.equal(elMap.dyeExportHandoff.hidden, true);
assert.equal(elMap.dyeExportOut.hidden, true);
// Tampered fit_claimed: true in Section 6 reply must refuse fail-closed.
elMap.dyeMachineFile.files = [];
elMap.dyeKnitoutFile.files = [];
elMap.dyeKnitMachine.value = "";
elMap.dyeRegime.value = "regime1_a_stripes";
elMap.dyeMachineFile.handlers.change();
assert.equal(elMap.dyeMachine.disabled, false);
elMap.runDye.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: posted.at(-1).request,
    result: {
      grid: [4, 4], delta_e00_p50: 1.0, delta_e00_p95: 2.0, gamut_floor_delta_e00: 0.3,
      coherent_horizon_circular_stitches: 40, coherent_horizon_flatbed_stitches: 35, iterations: 4,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]), pareto_regimes: [],
      program_json: rawRustDyeProgram, hardware_execution_authorized: false, physical_dyeing_validated: false,
      fit_claimed: true,
    },
  },
});
assert.match(elMap.error.textContent, /unsupported dye claim/);
assert.equal(elMap.dyeOut.hidden, true);

// Section 5 -> Section 6 real KnitDoc + sealed drape receipt handoff & fail-closed guards.
const beforeBadDyePattern = posted.length;
elMap.dyeYarnRun.value = "0";
elMap.runDye.handlers.click();
assert.equal(posted.length, beforeBadDyePattern, "yarn_run_id without knit pattern must refuse before worker");
assert.match(elMap.error.textContent, /Yarn Run ID requires/);
elMap.dyeYarnRun.value = "";
elMap.dyeDrapeReceiptFile.files = [localFile('{"schema":"ftx-drape-uncertainty/1"}\n')];
elMap.runDye.handlers.click();
assert.equal(posted.length, beforeBadDyePattern, "drape receipt without knit pattern must refuse before worker");
assert.match(elMap.error.textContent, /Drape Receipt JSON requires/);
elMap.dyeDrapeReceiptFile.files = [];

// Re-run a clean Section 5 drape so latestDrapedKnit is populated, then hand off into Section 6.
const drapedPatternText = '{"schema":"ftx-knit/1","name":"draped_panel","wearer_age_class":"adult"}\n';
const drapedPatternSha = "9".repeat(64);
elMap.drapePattern.files = [localFile(drapedPatternText)];
elMap.drapeMaterial.files = [localFile('{"material":"knit"}\n')];
elMap.drapeMeasurements.files = [localFile('{"schema":"fabric-measurements/1"}\n')];
elMap.drapeModel.files = [localFile("ANNY")];
elMap.drapeBodyFit.files = [];
elMap.drapePatch.value = "";
elMap.drapePatchRung1.value = "";
await elMap.runDrape.handlers.click();
const drapeForDyeReq = posted.at(-1);
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "drape",
    request: drapeForDyeReq.request,
    result: {
      ...drapeResult,
      report: { settled: true, gating: [], pattern_sha256: drapedPatternSha, pattern_name: "draped_panel" },
    },
  },
});
assert.equal(elMap.useDrapedForDyeBtn.disabled, false);
elMap.useDrapedForDyeBtn.handlers.click();
assert.equal(elMap.dyePatternHandoff.hidden, false);
assert.match(elMap.dyePatternHandoffText.textContent, /draped_panel/);
assert.equal(elMap.dyeAgeClass.value, "adult", "Section 5 handoff must sync Section 6 wearer age class");
assert.equal(elMap.dyeMode.value, "auto", "Section 5 handoff must select auto KnitDoc topology instead of forcing circular");
assert.equal(elMap.dyeCourses.disabled, true, "real KnitDoc mode disables synthetic grid courses");
assert.equal(elMap.dyeWales.disabled, true, "real KnitDoc mode disables synthetic grid wales");
await elMap.runDye.handlers.click();
const coupledDyeReq = posted.at(-1);
assert.equal(coupledDyeReq.type, "dye");
assert.equal(coupledDyeReq.payload.is_circular, false, "auto KnitDoc topology must post is_circular=false so flatbed panels stay flatbed");
assert.equal(coupledDyeReq.payload.pattern_json, drapedPatternText);
assert.equal(coupledDyeReq.payload.drape_receipt_json, drapeResult.receipt_json);
// Stale WASM omitting knit_pattern_sha256 must refuse fail-closed.
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: coupledDyeReq.request,
    result: {
      stage1_transport_model: "gaussian_capillary_surrogate",
      grid: [4, 4], delta_e00_p50: 1.0, delta_e00_p95: 2.0, gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40, coherent_horizon_flatbed_stitches: 35, iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]), pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false, physical_dyeing_validated: false, fit_claimed: false,
    },
  },
});
assert.match(elMap.error.textContent, /ignored the supplied KnitDoc pattern/);
assert.equal(elMap.dyeOut.hidden, true);
// Valid coupled reply renders knit digest, mapped stitch count, stretch bound, and resolved topology.
await elMap.runDye.handlers.click();
const coupledDyeReq2 = posted.at(-1);
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: coupledDyeReq2.request,
    result: {
      is_circular: false,
      stage1_transport_model: "gaussian_capillary_surrogate",
      knit_pattern_sha256: drapedPatternSha,
      mapped_stitches: 16,
      aspect_ratio_stretch_bound: 1.18,
      grid: [4, 4], delta_e00_p50: 1.0, delta_e00_p95: 2.0, gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40, coherent_horizon_flatbed_stitches: 35, iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]), pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false, physical_dyeing_validated: false, fit_claimed: false,
    },
  },
});
assert.equal(elMap.dyeOut.hidden, false);
assert.match(elMap.dyeMetrics.textContent, /knit=999999999999… \(16 st, stretch=1\.18×\) · mode=flatbed/);
// Editing Section 5 inputs withdraws Section 5 handoff and dependent Section 6 output.
elMap.drapeArm.value = "40";
elMap.drapeArm.handlers.input();
assert.equal(elMap.useDrapedForDyeBtn.disabled, true);
assert.equal(elMap.dyePatternHandoff.hidden, true);
assert.equal(elMap.dyeOut.hidden, true);
assert.equal(elMap.dyeMode.value, "circular", "clearing pattern handoff must revert auto mode to circular");
assert.equal(elMap.dyeCourses.disabled, false);
assert.equal(elMap.dyeWales.disabled, false);
elMap.dyeAgeClass.value = "calibration_swatch_only";

// Section 6: Auto knitting mode without a pattern refuses; selecting a pattern file switches to auto;
// local PNG/JPEG/WebP target motif upload enforces 2 MiB budget, sends target_image_base64, and fails closed.
const beforeAutoModeNoPattern = posted.length;
elMap.dyeMode.value = "auto";
await elMap.runDye.handlers.click();
assert.equal(posted.length, beforeAutoModeNoPattern, "auto knitting mode without pattern must refuse before worker");
assert.match(elMap.error.textContent, /Auto knitting mode requires a Knit Pattern JSON/);
elMap.dyeMode.value = "circular";

elMap.dyePatternFile.files = [localFile(drapedPatternText)];
elMap.dyePatternFile.handlers.change();
assert.equal(elMap.dyeMode.value, "auto", "choosing #dyePatternFile must default #dyeMode to auto");
elMap.dyePatternFile.value = "";
elMap.dyePatternFile.handlers.change();
assert.equal(elMap.dyeMode.value, "circular", "clearing #dyePatternFile must revert #dyeMode from auto");

const beforeOversizeMotif = oversizedReadCount;
elMap.dyeImageFile.files = [oversizedFile(2 * 1024 * 1024 + 1)];
elMap.dyeImageFile.handlers.change();
assert.equal(elMap.dyePreset.disabled, true, "choosing #dyeImageFile must disable #dyePreset");
await elMap.runDye.handlers.click();
assert.equal(oversizedReadCount, beforeOversizeMotif, "oversized target motif image must refuse before reading bytes");
assert.match(elMap.error.textContent, /2 MiB browser budget/);

const samplePngBytes = new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]);
const samplePngSha = "6".repeat(64);
elMap.dyeImageFile.files = [new Blob([samplePngBytes])];
elMap.dyeImageFile.handlers.change();
elMap.dyeRegime.value = "auto";
await elMap.runDye.handlers.click();
const motifReq = posted.at(-1);
assert.equal(motifReq.type, "dye");
assert.equal(motifReq.payload.target_image_base64, btoa("\x89PNG\r\n\x1a\n"));
assert.equal(motifReq.payload.regime, "regime1_b_circular_pooling");
assert.equal("width" in motifReq.payload, false, "target_image_base64 request must omit inline width");
assert.equal("height" in motifReq.payload, false, "target_image_base64 request must omit inline height");
assert.equal("srgb_u8" in motifReq.payload, false, "target_image_base64 request must omit inline srgb_u8");
// Stale WASM omitting target_image_sha256 / target_preview_srgb must refuse fail-closed.
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: motifReq.request,
    result: {
      is_circular: true,
      stage1_transport_model: "gaussian_capillary_surrogate",
      grid: [6, 6], delta_e00_p50: 1.0, delta_e00_p95: 2.0, gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40, coherent_horizon_flatbed_stitches: 35, iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 36 }, () => [100, 120, 140]), pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false, physical_dyeing_validated: false, fit_claimed: false,
    },
  },
});
assert.match(elMap.error.textContent, /ignored the uploaded target motif image/);
assert.equal(elMap.dyeOut.hidden, true);
// Valid decoded motif reply renders motif SHA, dimensions, resolved mode, and preview.
await elMap.runDye.handlers.click();
const motifReq2 = posted.at(-1);
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: motifReq2.request,
    result: {
      is_circular: true,
      uses_machine_spectra: true,
      target_image_sha256: samplePngSha,
      target_image_dimensions: [64, 32],
      target_preview_grid: [4, 8],
      target_preview_srgb: Array.from({ length: 32 }, () => [35, 130, 185]),
      stage1_transport_model: "gaussian_capillary_surrogate",
      grid: [6, 6], delta_e00_p50: 1.0, delta_e00_p95: 2.0, gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40, coherent_horizon_flatbed_stitches: 35, iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 36 }, () => [100, 120, 140]), pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false, physical_dyeing_validated: false, fit_claimed: false,
    },
  },
});
assert.equal(elMap.dyeOut.hidden, false);
assert.match(elMap.dyeMetrics.textContent, /motif=666666666666… \(64×32 px\) · mode=circular · optics=machine_ks/);
elMap.dyeImageFile.value = "";
elMap.dyeImageFile.handlers.change();
assert.equal(elMap.dyePreset.disabled, false);

// Section 8: Anatomical ease shell extraction (Anny accepted body & explicit anatomy) + Section 4 handoff.
const rawExtractedShell = '{"vertices_m":[[0,0,0.2],[0.1,0,0.2],[0,0.1,0.2],[0,0,0.8],[0.1,0,0.8],[0,0.1,0.8]],"triangles":[[0,1,3]],"boundary_rings":[{"name":"left_wrist","is_start":true,"vertices":[0,1,2],"perimeter_m":0.1600000000000001},{"name":"left_armhole","is_start":false,"vertices":[3,4,5],"perimeter_m":0.3200000000000001}],"source_body_sha256":"' + "7".repeat(64) + '"}';
const extractedShellSha = "8".repeat(64);
const shellResult = {
  shell_json: rawExtractedShell,
  shell_sha256: extractedShellSha,
  source_body_sha256: "7".repeat(64),
  vertices: 6,
  triangles: 1,
  boundary_rings: [
    { name: "left_wrist", is_start: true, vertices: 3, perimeter_m: 0.16 },
    { name: "left_armhole", is_start: false, vertices: 3, perimeter_m: 0.32 },
  ],
  hardware_execution_authorized: false,
  physical_knitting_validated: false,
  fit_claimed: false,
};
elMap.shellKind.value = "anny";
elMap.shellKind.handlers.change();
assert.equal(elMap.shellAnnyInputs.hidden, false);
assert.equal(elMap.shellExplicitInputs.hidden, true);
const beforeMissingShellInputs = posted.length;
await elMap.runShell.handlers.click();
assert.equal(posted.length, beforeMissingShellInputs, "missing body report must refuse before worker");
assert.match(elMap.error.textContent, /accepted body report JSON/);
elMap.shellBodyFit.files = [localFile(rawBodyFit)];
await elMap.runShell.handlers.click();
assert.equal(posted.length, beforeMissingShellInputs, "missing Anny model must refuse before worker");
assert.match(elMap.error.textContent, /matching Anny body model/);

// Negative ease without opt-in and oversized files must refuse before reading any bytes.
const beforeShellOversize = oversizedReadCount;
elMap.shellBodyFit.files = [oversizedFile(16 * 1024 * 1024 + 1)];
elMap.shellModel.files = [oversizedFile(128)];
await elMap.runShell.handlers.click();
assert.equal(oversizedReadCount, beforeShellOversize, "oversized body report must not be read");
assert.match(elMap.error.textContent, /no larger than 16 MiB/);
elMap.shellBodyFit.files = [oversizedFile(128)];
elMap.shellModel.files = [oversizedFile(512 * 1024 * 1024 + 1)];
await elMap.runShell.handlers.click();
assert.equal(oversizedReadCount, beforeShellOversize, "oversized Anny model must not be read");
assert.match(elMap.error.textContent, /no larger than 512 MiB/);
elMap.shellModel.files = [oversizedFile(128)];
elMap.shellLimbEase.value = "-2";
elMap.shellAllowNegativeEase.checked = false;
await elMap.runShell.handlers.click();
assert.equal(oversizedReadCount, beforeShellOversize, "negative ease without opt-in must refuse before reading files");
assert.match(elMap.error.textContent, /Allow negative wearing ease/);

// Valid Anny extraction with explicit DQS, arms-up pose, and negative-ease opt-in.
elMap.shellBodyFit.files = [localFile(rawBodyFit)];
elMap.shellModel.files = [new Blob([new Uint8Array([9, 8, 7, 6])])];
elMap.shellRegion.value = "left_sleeve";
elMap.shellPose.value = "arms-up";
elMap.shellSkinning.value = "dqs";
elMap.shellTorsoEase.value = "12";
elMap.shellLimbEase.value = "-2";
elMap.shellMinClearance.value = "2";
elMap.shellAllowNegativeEase.checked = true;
await elMap.runShell.handlers.click();
const shellAnnyReq = posted.at(-1);
assert.equal(shellAnnyReq.type, "shell_anny");
assert.equal(shellAnnyReq.accepted_report_json, rawBodyFit);
assert.deepEqual(Array.from(shellAnnyReq.model_bytes), [9, 8, 7, 6]);
assert.deepEqual(JSON.parse(JSON.stringify(shellAnnyReq.payload)), {
  region: "left_sleeve",
  ease: { torso_radial_mm: 12, limb_radial_mm: -2, min_clearance_mm: 2, allow_negative_ease: true },
  pose: "arms-up",
  skinning: "dqs",
});
assert.equal(elMap.cancelShell.disabled, false);
workerInstance.onmessage({ data: { type: "result", kind: "shell", request: shellAnnyReq.request, result: shellResult } });
assert.equal(elMap.cancelShell.disabled, true);
assert.equal(elMap.shellOut.hidden, false);
assert.equal(elMap.useExtractedShellBtn.disabled, false);
assert.match(elMap.shellSummary.textContent, /6 vertices · 1 triangles · 2 openings/);
assert.match(elMap.shellSummary.textContent, /fit claimed: false/);
const shellJsonLink = elMap.shellDownloads.children.find((a) => a.download === "shell.json");
assert(shellJsonLink, "Section 8 must render exact shell.json download");
assert.equal(await blobByUrl.get(shellJsonLink.href).text(), rawExtractedShell, "downloaded shell.json must preserve exact Rust string");
assert(elMap.shellDownloads.children.some((a) => a.download === "shell_summary.json"));

// One-click handoff to Section 4 overrides any stale manual #exportShell file and passes exact Rust shell_json.
elMap.exportShell.files = [localFile('{"stale_manual_shell":true}')];
elMap.exportShapeMode.value = "guided";
elMap.exportShapeMode.handlers.change();
elMap.exportShapeConfig.files = [];
elMap.exportShapeGauge.files = [];
elMap.exportQualification.files = [];
elMap.exportMachine.value = "hand-knit";
elMap.exportMachine.handlers.change();
elMap.shapeName.value = "sleeve-from-s8";
elMap.shapeAgeClass.value = "child3_to14";
elMap.shapeYarn.value = "synthetic-sleeve-yarn";
elMap.shapeCarrier.value = "1";
elMap.shapeCam.value = "13";
elMap.shapeMaxIdtFlips.value = "1024";
elMap.shapeGaugeMode.value = "automatic";
elMap.shapeGaugeMode.handlers.change();
elMap.useExtractedShellBtn.handlers.click();
assert.equal(elMap.exportKind.value, "shape");
assert.equal(elMap.exportShapeInputs.hidden, false);
assert.equal(elMap.exportShellHandoff.hidden, false);
assert.match(elMap.exportShellHandoffText.textContent, new RegExp(extractedShellSha.slice(0, 12)));
await elMap.runExport.handlers.click();
const handedOffShapeReq = posted.at(-1);
assert.equal(handedOffShapeReq.type, "shape");
assert.equal(handedOffShapeReq.payload.shell_json, rawExtractedShell, "Section 4 must use the exact handed-off Rust shell_json");
assert.equal(handedOffShapeReq.payload.config.name, "sleeve-from-s8");
assert.equal(handedOffShapeReq.payload.config.wearer_age_class, "child3_to14");
assert.equal(Object.hasOwn(handedOffShapeReq.payload, "gauge"), false);
replyExport(handedOffShapeReq.request);
assert.equal(elMap.exportDownloads.children.length, 1);

// Selecting a manual #exportShell file immediately clears the Section 8 handoff and uses the manual file.
const manualOverrideShell = '{"manual_override":true}\n';
elMap.exportShell.files = [localFile(manualOverrideShell)];
elMap.exportShell.handlers.change();
assert.equal(elMap.exportShellHandoff.hidden, true, "manual #exportShell selection must clear Section 8 handoff");
await elMap.runExport.handlers.click();
assert.equal(posted.at(-1).payload.shell_json, manualOverrideShell);

// Re-handoff then explicit Clear button withdraws handoff and stale Section 4 output.
elMap.useExtractedShellBtn.handlers.click();
assert.equal(elMap.exportShellHandoff.hidden, false);
elMap.clearShellHandoff.handlers.click();
assert.equal(elMap.exportShellHandoff.hidden, true);

// Re-handoff then editing a Section 8 input withdraws Section 8 downloads, clears handoff, AND withdraws Section 4 output.
const shapedPatternFromS4 = '{"schema":"ftx-knit/1","name":"shaped_sleeve_from_s4","wearer_age_class":"adult","stitches":[]}\n';
const shapedPatternSha = "5".repeat(64);
elMap.useExtractedShellBtn.handlers.click();
await elMap.runExport.handlers.click();
const s4ChainReq = posted.at(-1);
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "export",
    request: s4ChainReq.request,
    result: {
      machine: "hand-knit",
      pattern_sha256: shapedPatternSha,
      pattern_json: shapedPatternFromS4,
      files: [{ name: "pattern.knit.json", bytes: shapedPatternFromS4.length, sha256: shapedPatternSha }],
      archive_base64: Buffer.from("PK\x05\x06" + "\0".repeat(18)).toString("base64"),
      archive_sha256: "4".repeat(64),
      vm_report: { passed: true },
      cert: { hardware_execution_authorized: false },
      machine_executable: false,
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      fit_claimed: false,
    },
  },
});
assert.equal(elMap.exportOut.hidden, false);
assert.equal(elMap.useExportedForDrapeBtn.disabled, false, "Section 4 pattern_json must enable Section 5 drape handoff");
assert.equal(elMap.useExportedForDyeBtn.disabled, false, "Section 4 pattern_json must enable Section 6 dye handoff");

// Section 4 -> Section 5 (Drape) handoff supplies exact pattern_json without needing a local #drapePattern file.
elMap.useExportedForDrapeBtn.handlers.click();
assert.equal(elMap.drapePatternHandoff.hidden, false);
assert.match(elMap.drapePatternHandoffText.textContent, /shaped_sleeve_from_s4/);
elMap.drapePattern.value = "";
elMap.drapeMaterial.files = [localFile('{"material":"synthetic"}')];
elMap.drapeMeasurements.files = [localFile('{"records":[]}')];
elMap.drapeModel.files = [new Blob([new Uint8Array([1, 2, 3, 4])])];
elMap.drapeBodyFit.value = "";
elMap.drapeArm.value = "35";
elMap.drapeSewSteps.value = "12";
elMap.drapeGravitySteps.value = "12";
elMap.drapeSettleSteps.value = "0";
elMap.drapeStep.value = "0.04";
elMap.drapeTolerance.value = "0.001";
await elMap.runDrape.handlers.click();
const handedOffDrapeReq = posted.at(-1);
assert.equal(handedOffDrapeReq.type, "drape");
assert.equal(handedOffDrapeReq.payload.pattern_json, shapedPatternFromS4, "Section 5 must use exact Section 4 pattern_json");

// Section 4 -> Section 6 (Dye) handoff sets auto topology and is preserved across unrelated Section 5 input edits.
elMap.useExportedForDyeBtn.handlers.click();
assert.equal(elMap.dyePatternHandoff.hidden, false);
assert.match(elMap.dyePatternHandoffText.textContent, /from Section 4/);
assert.equal(elMap.dyeMode.value, "auto");
assert.equal(elMap.dyeAgeClass.value, "adult");
elMap.drapeArm.value = "42";
elMap.drapeArm.handlers.input();
assert.equal(elMap.dyePatternHandoff.hidden, false, "Section 5 edits must NOT wipe an active Section 4 -> Section 6 handoff");
await elMap.runDye.handlers.click();
const s4DyeReq = posted.at(-1);
assert.equal(s4DyeReq.type, "dye");
assert.equal(s4DyeReq.payload.pattern_json, shapedPatternFromS4);
assert.equal(s4DyeReq.payload.is_circular, false);
assert.equal("drape_receipt_json" in s4DyeReq.payload, false);

// Clearing a Section 4 -> Section 6 handoff reports Section 4 accurately, then re-handoff for cascading test.
elMap.clearDyePatternHandoff.handlers.click();
assert.equal(elMap.dyePatternHandoff.hidden, true);
assert.match(elMap.knitStatus.textContent, /Cleared Section 4 knit pattern handoff/);
elMap.useExportedForDyeBtn.handlers.click();
assert.equal(elMap.dyePatternHandoff.hidden, false);
assert.equal(elMap.dyeMode.value, "auto");

// Editing Section 8 cascades through Section 4 -> Section 5 & Section 6, withdrawing all dependent handoffs.
elMap.shellTorsoEase.value = "14";
elMap.shellTorsoEase.handlers.input();
assert.equal(elMap.shellOut.hidden, true, "editing Section 8 inputs must withdraw Section 8 downloads");
assert.equal(elMap.useExtractedShellBtn.disabled, true);
assert.equal(elMap.exportShellHandoff.hidden, true, "editing Section 8 inputs must clear Section 4 handoff");
assert.equal(elMap.exportOut.hidden, true, "withdrawing handed-off shell must also withdraw dependent Section 4 output");
assert.equal(elMap.useExportedForDrapeBtn.disabled, true);
assert.equal(elMap.useExportedForDyeBtn.disabled, true);
assert.equal(elMap.drapePatternHandoff.hidden, true, "cascading Section 4 invalidation must clear Section 5 pattern handoff");
assert.equal(elMap.dyePatternHandoff.hidden, true, "cascading Section 4 invalidation must clear Section 4 -> Section 6 handoff");
assert.equal(elMap.dyeMode.value, "circular");
elMap.dyeAgeClass.value = "calibration_swatch_only";

// Complete Section 4 -> Section 5 -> Section 4 round trip, including source retirement.
{
  const restoredInputs = Object.fromEntries([
    "exportKind", "exportMachine", "exportPattern", "exportQualification", "exportDrapeReceipt",
    "exportMaterialSha256", "exportCreated", "drapeArm",
  ].map(id => [id, { value: elMap[id].value, files: elMap[id].files }]));
  const returnedPattern = '{\n "schema":"ftx-knit/1", "name":"returned-garment", "wearer_age_class":"adult", "raw":1.0000000000000001\n}\r\n';
  const returnedReceipt = '{\n "payload_sha256":"native-seal", "material_sha256":"' + "b".repeat(64) + '", "residual":1.234567890123456789e-12\n}\r\n';
  const returnResult = { ...exportResult, pattern_sha256: "7".repeat(64) };
  elMap.exportKind.value = "saved";
  elMap.exportMachine.value = "hand-knit";
  elMap.exportPattern.files = [localFile(returnedPattern)];
  const independentQualification = localFile(rawQualification);
  elMap.exportQualification.files = [independentQualification];
  elMap.exportDrapeReceipt.value = "";
  elMap.exportMaterialSha256.value = "a".repeat(64);
  await elMap.runExport.handlers.click();
  replyExport(posted.at(-1).request, returnResult);
  elMap.useExportedForDrapeBtn.handlers.click();
  const completeReturnDrape = async (receipt = returnedReceipt) => {
    await elMap.runDrape.handlers.click();
    const request = posted.at(-1);
    assert.equal(request.type, "drape");
    assert.equal(request.payload.pattern_json, returnedPattern);
    replyDrape(request.request, {
      ...drapeResult, receipt_json: receipt,
      report: { settled: false, gating: ["Unsettled"], pattern_sha256: "7".repeat(64), pattern_name: "returned-garment" },
    });
    assert.equal(elMap.useDrapedForExportBtn.disabled, false);
    elMap.useDrapedForExportBtn.handlers.click();
    assert.equal(elMap.exportKind.value, "saved");
    assert.equal(elMap.exportPattern.files.length, 0);
    assert.equal(elMap.exportPatternHandoff.hidden, false);
    assert.equal(elMap.exportDrapeReceiptHandoff.hidden, false);
    assert.equal(elMap.drapePatternHandoff.hidden, false, "return must preserve its original Section 4 pattern input");
    assert.equal(elMap.drapeOut.hidden, false, "return must not invalidate its source drape");
  };
  await completeReturnDrape();
  assert.equal(elMap.exportMachine.value, "hand-knit", "machine choice stays independent of the drape");
  assert.equal(elMap.exportMaterialSha256.value, "a".repeat(64), "receipt material is never substituted for the independent expected digest");
  assert.equal(elMap.exportQualification.files[0], independentQualification);
  assert.match(elMap.exportDrapeReceiptHandoffText.textContent, /Physical knitting and wearer fit remain unqualified/);
  await elMap.runExport.handlers.click();
  const returnedExport = posted.at(-1);
  assert.equal(returnedExport.type, "export");
  assert.equal(returnedExport.payload.pattern_json, returnedPattern);
  assert.equal(returnedExport.payload.drape_receipt_json, returnedReceipt, "the sealed receipt must retain exact original bytes");
  assert.equal(returnedExport.payload.qualification_json, rawQualification);
  assert.equal(returnedExport.payload.material_sha256, "a".repeat(64));
  assert.equal(returnedExport.payload.machine, "hand-knit");
  // A failed native gate remains a refusal, even when the browser can carry the source pair.
  workerInstance.onmessage({ data: { type: "refusal", kind: "export", request: returnedExport.request,
    code: "unqualified_process", message: "drape is unsettled" } });
  assert.equal(elMap.exportOut.hidden, true);
  assert.match(elMap.error.textContent, /drape is unsettled/);
  assert.equal(elMap.drapeOut.hidden, false);
  await elMap.runExport.handlers.click();
  replyExport(posted.at(-1).request, returnResult);
  assert.equal(elMap.exportOut.hidden, false);

  // Independent export choices can be corrected without destroying the draped source.
  elMap.exportMachine.value = "kniterate-7e";
  elMap.exportMachine.handlers.change();
  assert.equal(elMap.exportDrapeReceiptHandoff.hidden, false);
  assert.equal(elMap.drapeOut.hidden, false);
  const manualReceipt = localFile(rawReceipt);
  elMap.exportDrapeReceipt.files = [manualReceipt];
  elMap.exportDrapeReceipt.handlers.change();
  assert.match(elMap.exportDrapeReceiptHandoffText.textContent, /local Drape Receipt JSON overrides/);
  await elMap.runExport.handlers.click();
  assert.equal(posted.at(-1).payload.drape_receipt_json, rawReceipt);
  assert.equal(posted.at(-1).payload.pattern_json, returnedPattern);
  assert.equal(posted.at(-1).payload.machine, "kniterate-7e");
  elMap.clearExportDrapeReceiptHandoff.handlers.click();
  assert.equal(elMap.exportDrapeReceipt.files[0], manualReceipt, "clearing the return must preserve a manually selected receipt");
  assert.equal(elMap.exportPatternHandoff.hidden, false);
  assert.equal(elMap.exportDrapeReceiptHandoff.hidden, true);
  await elMap.runExport.handlers.click();
  assert.equal(posted.at(-1).payload.drape_receipt_json, rawReceipt);
  elMap.exportDrapeReceipt.value = "";
  await elMap.runExport.handlers.click();
  assert.equal("drape_receipt_json" in posted.at(-1).payload, false, "an explicitly cleared return must not revive");

  // Source edits retire the return and an in-flight export, without deleting the drape input.
  elMap.useDrapedForExportBtn.handlers.click();
  await elMap.runExport.handlers.click();
  const retiredExport = posted.at(-1);
  elMap.drapeArm.value = "43";
  elMap.drapeArm.handlers.input();
  assert.equal(elMap.exportPatternHandoff.hidden, true);
  assert.equal(elMap.exportDrapeReceiptHandoff.hidden, true);
  assert.equal(elMap.exportOut.hidden, true);
  assert.equal(elMap.drapePatternHandoff.hidden, false, "drape edit retains its original pattern for the next solve");
  replyExport(retiredExport.request, returnResult);
  assert.equal(elMap.exportOut.hidden, true, "retired export reply must not resurrect a download");
  await completeReturnDrape();
  let releaseReturnRead;
  elMap.exportQualification.files = [deferredFile(32, resolve => { releaseReturnRead = resolve; })];
  const beforeReturnRead = posted.length;
  const pendingReturn = elMap.runExport.handlers.click();
  elMap.drapeArm.handlers.change();
  releaseReturnRead(rawQualification);
  await pendingReturn;
  assert.equal(posted.length, beforeReturnRead, "source edits during asynchronous export reads must prevent dispatch");
  elMap.exportQualification.files = [independentQualification];

  // The returned source strings participate in both the raw and encoded request budgets.
  for (const [receipt, message] of [
    [returnedReceipt + " ".repeat(4 * 1024 * 1024), /combined 4 MiB budget/],
    [returnedReceipt + "\n".repeat(3 * 1024 * 1024), /encoded source and evidence request exceeds the 4 MiB budget/],
  ]) {
    await completeReturnDrape(receipt);
    const beforeBudget = posted.length;
    await elMap.runExport.handlers.click();
    assert.equal(posted.length, beforeBudget);
    assert.match(elMap.error.textContent, message);
  }

  // A local pattern always owns its request, even before its change event is delivered.
  await completeReturnDrape();
  elMap.exportPattern.files = [localFile(rawPattern)];
  elMap.exportDrapeReceipt.files = [manualReceipt];
  await elMap.runExport.handlers.click();
  assert.equal(posted.at(-1).payload.pattern_json, rawPattern);
  assert.equal(posted.at(-1).payload.drape_receipt_json, rawReceipt);
  assert.equal(elMap.exportPatternHandoff.hidden, true);
  elMap.exportPattern.handlers.change();
  elMap.drapeArm.handlers.change();
  assert.equal(elMap.exportDrapeReceipt.files[0], manualReceipt);

  // Recreate the actual round trip, then cancel its export and reject replies from the retired worker.
  elMap.exportPattern.files = [localFile(returnedPattern)];
  await elMap.runExport.handlers.click();
  replyExport(posted.at(-1).request, returnResult);
  elMap.useExportedForDrapeBtn.handlers.click();
  await completeReturnDrape();
  await elMap.runExport.handlers.click();
  const cancelledReturn = posted.at(-1);
  const oldReturnWorker = workerInstance;
  elMap.cancelExport.handlers.click();
  assert.equal(elMap.exportPatternHandoff.hidden, true);
  assert.equal(elMap.exportDrapeReceiptHandoff.hidden, true);
  assert.equal(elMap.useDrapedForExportBtn.disabled, true);
  assert.equal(elMap.exportDrapeReceipt.files[0], manualReceipt);
  oldReturnWorker.onmessage({ data: { type: "result", kind: "export", request: cancelledReturn.request, result: returnResult } });
  assert.equal(elMap.exportOut.hidden, true);
  workerInstance.onmessage({ data: { type: "ready" } });
  // A returned receipt switches Section 4 to saved mode, but its original
  // Photo-sized pattern in Section 5 must still retire with that body.
  elMap.exportKind.value = "measured";
  elMap.exportKind.handlers.change();
  ctx.showPhotoBody(photoSources, "Received");
  elMap.exportPhotoConsent.checked = elMap.drapePhotoConsent.checked = true;
  await elMap.runExport.handlers.click();
  assert.equal(posted.at(-1).type, "measured");
  replyExport(posted.at(-1).request, { ...returnResult, pattern_json: returnedPattern });
  elMap.useExportedForDrapeBtn.handlers.click();
  await completeReturnDrape();
  ctx.clearPhotoBody();
  assert.equal(elMap.drapePatternHandoff.hidden, true);
  assert.equal(elMap.exportPatternHandoff.hidden, true);
  assert.equal(elMap.drapeOut.hidden, true);
  for (const [id, saved] of Object.entries(restoredInputs)) {
    elMap[id].value = saved.value;
    elMap[id].files = saved.files;
  }
}

// Explicit source anatomy mode forwards untouched raw JSON to shell_explicit.
const rawExplicitAnatomy = ' {\n  "vertices_m": [[0,0,0]],\n  "exact": 1.0000000000000001\n}\n';
elMap.shellKind.value = "explicit";
elMap.shellKind.handlers.change();
assert.equal(elMap.shellAnnyInputs.hidden, true);
assert.equal(elMap.shellExplicitInputs.hidden, false);
elMap.shellSourceFile.files = [localFile(rawExplicitAnatomy)];
await elMap.runShell.handlers.click();
const shellExplicitReq = posted.at(-1);
assert.equal(shellExplicitReq.type, "shell_explicit");
assert.equal(shellExplicitReq.source_json, rawExplicitAnatomy);
workerInstance.onmessage({ data: { type: "result", kind: "shell", request: shellExplicitReq.request, result: shellResult } });
assert.equal(elMap.shellOut.hidden, false);

// Tampered Four-Claims flag or legacy envelope without shell_json refuses fail-closed and leaves zero downloads.
await elMap.runShell.handlers.click();
workerInstance.onmessage({
  data: { type: "result", kind: "shell", request: posted.at(-1).request, result: { ...shellResult, fit_claimed: true } },
});
assert.match(elMap.error.textContent, /unsupported anatomical shell claim/);
assert.equal(elMap.shellOut.hidden, true);
assert.equal(elMap.shellDownloads.children.length, 0);
await elMap.runShell.handlers.click();
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "shell",
    request: posted.at(-1).request,
    result: { vertices_m: [[0, 0, 0]], triangles: [[0, 0, 0]], boundary_rings: [], source_body_sha256: "old" },
  },
});
assert.match(elMap.error.textContent, /Rebuild and reload/);
assert.equal(elMap.shellOut.hidden, true);

// Cancellation stops an in-flight shell solve and pagehide revokes Section 8 URLs cleanly.
await elMap.runShell.handlers.click();
const cancelledShellReq = posted.at(-1);
const shellWorker = workerInstance;
elMap.cancelShell.handlers.click();
assert.equal(shellWorker.terminated, true, "cancelShell must terminate the worker");
assert.equal(elMap.cancelShell.disabled, true);
shellWorker.onmessage({ data: { type: "result", kind: "shell", request: cancelledShellReq.request, result: shellResult } });
assert.equal(elMap.shellDownloads.children.length, 0);
workerInstance.onmessage({ data: { type: "ready" } });
await elMap.runShell.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "shell", request: posted.at(-1).request, result: shellResult } });
assert(activeUrls.size >= 2);
windowHandlers.pagehide();
assert.equal(activeUrls.size, 0, "pagehide must revoke Section 8 shell URLs");
assert.equal(elMap.shellOut.hidden, true);

// Fail-closed engine readiness guards on Section 1 & Section 2 (no postMessage or crash while worker is down).
workerInstance.onerror({ message: "simulated outage" });
const postedDuringOutage = posted.length;
elMap.runSwatch.handlers.click();
await elMap.runPanel.handlers.click();
assert.equal(posted.length, postedDuringOutage, "runSwatch and runPanel must refuse before postMessage when engineReady is false");
assert.match(elMap.error.textContent, /Wait for the local engine/);
workerInstance.onmessage({ data: { type: "ready" } });

// Section 1 Swatch -> Section 6 Yarn Dyeing (auto + Regime 3 inline dancer Knitout v2) + cascade invalidation.
const swatchPatternJson = '{"schema":"ftx-knit/1","name":"exp3_swatch_7e","wearer_age_class":"calibration_swatch_only","stitches":[]}\n';
const swatchKnitoutText = ";!knitout-2\n;;Machine: kniterate-7e\ninhook 1\n";
const swatchSha = "1".repeat(64);
elMap.swatchMachine.value = "kniterate-7e";
elMap.swatchYarn.value = "merino-200tex";
elMap.swatchNeedles.value = "24";
elMap.swatchCourses.value = "8";
elMap.swatchCams.value = "5.0,7.0";
elMap.runSwatch.handlers.click();
const s1Req = posted.at(-1);
assert.equal(s1Req.type, "swatch");
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "swatch",
    request: s1Req.request,
    result: {
      machine: { id: "kniterate-7e" },
      pattern_json: swatchPatternJson,
      pattern_sha256: swatchSha,
      knitout_text: swatchKnitoutText,
      knitout_sha256: "2".repeat(64),
      chart_svg: "<svg></svg>",
      cert: { hardware_execution_authorized: false, machine_sha256: "3".repeat(64) },
      qualification_template: { evidence: "estimate" },
      machine_executable: false,
    },
  },
});
assert.equal(elMap.swatchOut.hidden, false);
assert.equal(elMap.useSwatchForDyeBtn.disabled, false, "completed swatch must enable Section 6 handoff");
elMap.useSwatchForDyeBtn.handlers.click();
assert.equal(elMap.dyePatternHandoff.hidden, false);
assert.match(elMap.dyePatternHandoffText.textContent, /exp3_swatch_7e \+ swatch\.k \(Knitout v2 for Regime 3\) from Section 1/);
assert.equal(elMap.dyeMode.value, "auto");
assert.equal(elMap.dyeAgeClass.value, "calibration_swatch_only");
// Regime Auto omits handed-off knitout_text while forwarding exact swatch pattern_json.
elMap.dyeRegime.value = "auto";
await elMap.runDye.handlers.click();
const s1DyeAutoReq = posted.at(-1);
assert.equal(s1DyeAutoReq.type, "dye");
assert.equal(s1DyeAutoReq.payload.pattern_json, swatchPatternJson);
assert.equal("knitout_text" in s1DyeAutoReq.payload, false, "non-Regime-3 optimization must not forward swatch knitout_text");
assert.equal("knit_machine" in s1DyeAutoReq.payload, false);
// Regime 3 forwards both swatch pattern_json AND swatch knitout_text + knit_machine without needing a manual file upload.
elMap.dyeRegime.value = "regime3_inline_dancer";
elMap.dyeMachineFile.files = [localFile(rawCustomDyeMachine)];
await elMap.runDye.handlers.click();
const s1DyeR3Req = posted.at(-1);
assert.equal(s1DyeR3Req.type, "dye");
assert.equal(s1DyeR3Req.payload.pattern_json, swatchPatternJson);
assert.equal(s1DyeR3Req.payload.knitout_text, swatchKnitoutText, "Regime 3 must forward exact handed-off swatch knitout_text");
assert.equal(s1DyeR3Req.payload.knit_machine, "kniterate-7e", "Regime 3 must carry swatch machine id when override is blank");
// Stale WASM omitting regime3_intake_events on a Regime 3 request must refuse fail-closed.
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "dye",
    request: s1DyeR3Req.request,
    result: {
      is_circular: false,
      knit_pattern_sha256: swatchSha,
      stage1_transport_model: "gaussian_capillary_surrogate",
      grid: [4, 4], delta_e00_p50: 1.0, delta_e00_p95: 2.0, gamut_floor_delta_e00: 0.4,
      coherent_horizon_circular_stitches: 40, coherent_horizon_flatbed_stitches: 35, iterations: 6,
      predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]), pareto_regimes: [],
      program_json: rawRustDyeProgram,
      uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
      uncertainty_receipt_json: rawRustDyeReceipt,
      hardware_execution_authorized: false, physical_dyeing_validated: false, fit_claimed: false,
    },
  },
});
assert.match(elMap.error.textContent, /omitted the Regime 3 inline dancer intake timeline/);
assert.equal(elMap.dyeOut.hidden, true);
// Unrelated Section 4 & Section 5 edits must NOT wipe an active Section 1 -> Section 6 handoff.
elMap.exportMaterialSha256.handlers.input();
elMap.drapeArm.handlers.input();
assert.equal(elMap.dyePatternHandoff.hidden, false, "Section 4/5 edits must not wipe a Section 1 -> Section 6 handoff");
// Manual #dyeKnitoutFile overrides only the handed-off Knitout while keeping the swatch pattern.
const manualKnitoutOverride = ";!knitout-2\n;;Machine: kniterate-7e\n;manual\n";
elMap.dyeKnitoutFile.files = [localFile(manualKnitoutOverride)];
elMap.dyeKnitoutFile.handlers.change();
assert.equal(elMap.dyePatternHandoff.hidden, false);
assert(!elMap.dyePatternHandoffText.textContent.includes("swatch.k"), "manual Knitout must clear handed-off swatch.k indicator");
await elMap.runDye.handlers.click();
assert.equal(posted.at(-1).payload.knitout_text, manualKnitoutOverride);
assert.equal(posted.at(-1).payload.pattern_json, swatchPatternJson);
// Editing a Section 1 input cascades to withdraw Section 1 downloads AND Section 1 -> Section 6 handoff.
elMap.dyeKnitoutFile.value = "";
elMap.dyeMachineFile.value = "";
elMap.dyeRegime.value = "auto";
elMap.swatchNeedles.value = "28";
elMap.swatchNeedles.handlers.input();
assert.equal(elMap.swatchOut.hidden, true);
assert.equal(elMap.useSwatchForDyeBtn.disabled, true);
assert.equal(elMap.dyePatternHandoff.hidden, true, "editing Section 1 inputs must cascade-clear Section 1 -> Section 6 handoff");
assert.equal(elMap.dyeMode.value, "circular");

// Section 2 Panel -> Section 4 (Export), Section 5 (Drape), and Section 6 (Dye) + render error cleanup + cascade invalidation.
const panelHandoffJson = '{"schema":"ftx-knit/1","name":"workbench_panel_s2","wearer_age_class":"child3_to14","stitches":[]}\n';
const panelHandoffSha = "9".repeat(64);
elMap.panelMachine.value = "hand-knit";
elMap.panelAgeClass.value = "child3_to14";
elMap.panelHem.value = "200";
elMap.panelChest.value = "220";
elMap.panelLength.value = "240";
elMap.panelRib.value = "0";
elMap.panelNeckWidth.value = "0";
elMap.panelNeckDepth.value = "0";
elMap.panelShoulderPairs.value = "0";
elMap.panelTexture.value = "stockinette";
elMap.panelIncreases.value = "cast_on";
await elMap.runPanel.handlers.click();
const s2PanelReq = posted.at(-1);
const panelHandoffResult = {
  pattern_json: panelHandoffJson,
  doc_sha256: panelHandoffSha,
  stitch_count: 88,
  short_row_turns: 0,
  chart_svg: "<svg></svg>",
  instructions_text: "Knit flat.",
  svg_checks_passed: true,
  fit_claimed: false,
  metadata: { pathway: "measured_fully_fashioned_panel" },
};
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "panel",
    request: s2PanelReq.request,
    result: panelHandoffResult,
  },
});
assert.equal(elMap.panelOut.hidden, false);
assert.equal(elMap.usePanelForExportBtn.disabled, false);
assert.equal(elMap.usePanelForDrapeBtn.disabled, false);
assert.equal(elMap.usePanelForDyeBtn.disabled, false);

// An unrelated active panel handoff must not become an ancestor of a manually sourced drape.
elMap.drapePattern.files = [localFile(rawPattern)];
elMap.drapePattern.handlers.change();
elMap.drapePatch.value = "";
elMap.drapePatchRung1.value = "";
await elMap.runDrape.handlers.click();
assert.equal(posted.at(-1).payload.pattern_json, rawPattern);
replyDrape(posted.at(-1).request);
elMap.usePanelForExportBtn.handlers.click();
assert.equal(elMap.drapeOut.hidden, false);
elMap.useDrapedForExportBtn.handlers.click();
elMap.panelChest.handlers.input();
assert.equal(elMap.exportPatternHandoff.hidden, false, "unrelated panel edits preserve the manually sourced return");
assert.equal(elMap.exportDrapeReceiptHandoff.hidden, false);
elMap.exportDrapeReceipt.value = "";
await elMap.runExport.handlers.click();
assert.equal(posted.at(-1).payload.pattern_json, rawPattern);
assert.equal(posted.at(-1).payload.drape_receipt_json, drapeResult.receipt_json);
replyExport(posted.at(-1).request);
elMap.clearExportPatternHandoff.handlers.click();
elMap.drapePattern.handlers.change();
await elMap.runPanel.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "panel", request: posted.at(-1).request, result: panelHandoffResult } });

// Section 2 -> Section 4 (Export ZIP): sets saved mode + machine, hides on mode switch, forwards exact pattern_json, and enables S4 -> S5/S6.
elMap.usePanelForExportBtn.handlers.click();
assert.equal(elMap.exportKind.value, "saved");
assert.equal(elMap.exportMachine.value, "hand-knit");
assert.equal(elMap.exportPatternHandoff.hidden, false);
assert.match(elMap.exportPatternHandoffText.textContent, /workbench_panel_s2 from Section 2/);
elMap.exportKind.value = "shape";
elMap.exportKind.handlers.change();
assert.equal(elMap.exportPatternHandoff.hidden, true, "Section 4 saved-pattern handoff banner must hide in shape mode");
elMap.exportKind.value = "saved";
elMap.exportKind.handlers.change();
assert.equal(elMap.exportPatternHandoff.hidden, false, "Section 4 saved-pattern handoff banner must reappear in saved mode");
await elMap.runExport.handlers.click();
const s2ExportReq = posted.at(-1);
assert.equal(s2ExportReq.type, "export");
assert.equal(s2ExportReq.payload.machine, "hand-knit");
assert.equal(s2ExportReq.payload.pattern_json, panelHandoffJson);
replyExport(s2ExportReq.request, { ...exportResult, machine: "hand-knit", pattern_sha256: panelHandoffSha });
assert.equal(elMap.useExportedForDrapeBtn.disabled, false, "exporting a handed-off Section 2 panel must still populate Section 4 -> 5 handoff");
assert.equal(elMap.useExportedForDyeBtn.disabled, false, "exporting a handed-off Section 2 panel must still populate Section 4 -> 6 handoff");
elMap.clearExportPatternHandoff.handlers.click();
assert.equal(elMap.exportPatternHandoff.hidden, true);
assert.match(elMap.knitStatus.textContent, /Cleared Section 2 knit pattern handoff/);

// Section 2 -> Section 5 (Drape) & Section 2 -> Section 6 (Dye) survive unrelated Section 4 edits.
elMap.usePanelForExportBtn.handlers.click();
elMap.usePanelForDrapeBtn.handlers.click();
assert.equal(elMap.drapePatternHandoff.hidden, false);
assert.match(elMap.drapePatternHandoffText.textContent, /workbench_panel_s2 from Section 2/);
elMap.exportMaterialSha256.handlers.input();
assert.equal(elMap.drapePatternHandoff.hidden, false, "Section 4 edits must NOT wipe a Section 2 -> Section 5 handoff");
elMap.drapeMaterial.files = [localFile('{"material":"synthetic"}')];
elMap.drapeMeasurements.files = [localFile('{"records":[]}')];
elMap.drapeModel.files = [new Blob([new Uint8Array([1, 2, 3, 4])])];
elMap.drapeBodyFit.value = "";
elMap.drapeArm.value = "35";
elMap.drapeSewSteps.value = "6";
elMap.drapeGravitySteps.value = "6";
elMap.drapeSettleSteps.value = "0";
elMap.drapeStep.value = "0.04";
elMap.drapeTolerance.value = "0.001";
await elMap.runDrape.handlers.click();
assert.equal(posted.at(-1).payload.pattern_json, panelHandoffJson);
// Stale Regime 3 Knitout/machine/regime state must be cleared by Section 2 -> Section 6 handoff.
elMap.dyeRegime.value = "regime3_inline_dancer";
elMap.dyeKnitoutFile.files = [localFile(";!knitout-2\n;!Machine: kniterate-7e\n")];
elMap.dyeKnitMachine.value = "kniterate-7e";
elMap.usePanelForDyeBtn.handlers.click();
assert.equal(elMap.dyePatternHandoff.hidden, false);
assert.match(elMap.dyePatternHandoffText.textContent, /workbench_panel_s2 from Section 2/);
assert.equal(elMap.dyeMode.value, "auto");
assert.equal(elMap.dyeRegime.value, "auto", "Section 2 handoff without Knitout must reset stale Regime 3 to auto");
assert.equal(elMap.dyeKnitoutFile.value, "");
assert.equal(elMap.dyeKnitMachine.value, "");
assert.equal(elMap.dyeAgeClass.value, "child3_to14");
await elMap.runDye.handlers.click();
assert.equal(posted.at(-1).payload.pattern_json, panelHandoffJson);
assert.equal(posted.at(-1).payload.knitout_text, undefined);
assert.equal(posted.at(-1).payload.knit_machine, undefined);

// Editing a Section 2 input cascades cleanly across Section 4, Section 5, and Section 6 handoffs.
const returnedPanelAncestor = await exerciseReturnedPatternAncestor(panelHandoffJson);
elMap.panelChest.value = "240";
elMap.panelChest.handlers.input();
assert.equal(elMap.panelOut.hidden, true);
assert.equal(elMap.usePanelForExportBtn.disabled, true);
assert.equal(elMap.usePanelForDrapeBtn.disabled, true);
assert.equal(elMap.usePanelForDyeBtn.disabled, true);
assert.equal(elMap.exportPatternHandoff.hidden, true, "Section 2 edit must clear Section 2 -> Section 4 handoff");
assert.equal(elMap.drapePatternHandoff.hidden, true, "Section 2 edit must clear Section 2 -> Section 5 handoff");
assert.equal(elMap.dyePatternHandoff.hidden, true, "Section 2 edit must clear Section 2 -> Section 6 handoff");
assert.equal(elMap.dyeMode.value, "circular");
assert.equal(elMap.exportDrapeReceiptHandoff.hidden, true, "panel ancestor edit retires a twice-returned drape receipt");
assert.equal(elMap.exportOut.hidden, true, "panel ancestor edit retires the returned export");
assert.equal(elMap.exportQualification.files[0], returnedPanelAncestor.qualification);
assert.equal(elMap.exportDrapeReceipt.files[0], returnedPanelAncestor.receipt);
replyExport(returnedPanelAncestor.request);
assert.equal(elMap.exportOut.hidden, true, "panel ancestor edit retires the returned request identity");

// Panel render refusal clears panelOut, downloads, and panel handoff buttons fail-closed.
await elMap.runPanel.handlers.click();
const badPanelReq = posted.at(-1);
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "panel",
    request: badPanelReq.request,
    result: {
      pattern_json: panelHandoffJson,
      doc_sha256: panelHandoffSha,
      stitch_count: 88,
      chart_svg: "<svg><script>alert(1)</script></svg>",
      instructions_text: "bad",
      svg_checks_passed: true,
      fit_claimed: false,
      metadata: {},
    },
  },
});
assert.match(elMap.error.textContent, /unsafe SVG/);
assert.equal(elMap.panelOut.hidden, true);
assert.equal(elMap.panelDownloads.children.length, 0);
assert.equal(elMap.usePanelForExportBtn.disabled, true);
elMap.dyeAgeClass.value = "calibration_swatch_only";

// Section 4 pendingExportRequests keeps Cancel enabled across input edits until every running export completes.
elMap.exportKind.value = "saved";
elMap.exportKind.handlers.change();
elMap.exportPattern.files = [localFile(rawPattern)];
await elMap.runExport.handlers.click();
const pendingExport1 = posted.at(-1);
assert.equal(elMap.cancelExport.disabled, false);
elMap.exportMaterialSha256.handlers.input();
assert.equal(elMap.cancelExport.disabled, false, "editing Section 4 inputs must not disable cancellation of an in-flight export");
await elMap.runExport.handlers.click();
const pendingExport2 = posted.at(-1);
replyExport(pendingExport1.request);
assert.equal(elMap.exportOut.hidden, true, "superseded export must not publish");
assert.equal(elMap.cancelExport.disabled, false, "superseded export completion must not disable Cancel while replacement export runs");
replyExport(pendingExport2.request);
assert.equal(elMap.exportOut.hidden, false);
assert.equal(elMap.cancelExport.disabled, true, "completing all in-flight exports must release Cancel");
// Section 4 -> Section 6 handoff also clears stale Regime 3 inputs cleanly.
elMap.dyeRegime.value = "regime3_inline_dancer";
elMap.dyeKnitoutFile.files = [localFile(";!knitout-2\n;!Machine: kniterate-7e\n")];
elMap.dyeKnitMachine.value = "kniterate-7e";
elMap.useExportedForDyeBtn.handlers.click();
assert.equal(elMap.dyeRegime.value, "auto", "Section 4 handoff must reset stale Regime 3 to auto");
assert.equal(elMap.dyeKnitoutFile.value, "");
assert.equal(elMap.dyeKnitMachine.value, "");

// Section 9: original sources, independently selected evidence, bounded inputs, and an honest matrix.
windowHandlers.pagehide();
const beforeInspect = posted.length;
await elMap.runInspect.handlers.click();
assert.equal(posted.length, beforeInspect);
assert.match(elMap.error.textContent, /Choose a saved knitting pattern/);
elMap.inspectPattern.files = [{ size: 4 * 1024 * 1024 + 1, arrayBuffer: () => { throw new Error("oversize input was read"); } }];
await elMap.runInspect.handlers.click();
assert.equal(posted.length, beforeInspect);
assert.match(elMap.error.textContent, /4 MiB/);
elMap.inspectPattern.files = [localFile(rawPattern)];
for (const [id, bad, good] of [
  ["inspectSkeinLength", "0", ""], ["inspectSkeinWeight", "-1", ""],
  ["inspectWaste", "101", "0"], ["inspectMaterialSha256", "bad", ""],
  ["inspectMachines", "hand-knit,,kniterate-7e", ""],
  ["inspectMachines", Array(17).fill("hand-knit").join(","), ""],
]) {
  elMap[id].value = bad;
  await elMap.runInspect.handlers.click();
  assert.equal(posted.length, beforeInspect, `${id} must refuse invalid inspection options before dispatch`);
  assert.equal(elMap.cancelInspect.disabled, true);
  elMap[id].value = good;
}
elMap.inspectGauge.files = [localFile("null")];
await elMap.runInspect.handlers.click();
assert.equal(posted.length, beforeInspect);
assert.match(elMap.error.textContent, /GaugeSpec JSON object/);
const actualInspectGauge = { wales_per_100mm: 21, courses_per_100mm: 26, needle_pitch_mm: 4, relaxed_after_wash: true };
elMap.inspectGauge.files = [localFile(JSON.stringify(actualInspectGauge))];
const rawInspectQualification = '{\n "measured": 1.0000000000000001, "source": "original"\n}\n';
elMap.inspectQualification.files = [localFile(rawInspectQualification)];
elMap.inspectMaterialSha256.value = "a".repeat(64);
elMap.inspectSkeinLength.value = "200";
elMap.inspectSkeinWeight.value = "100";
elMap.inspectWaste.value = "10";
elMap.inspectMachines.value = "hand-knit, kniterate-7e";
await elMap.runInspect.handlers.click();
const inspectReq = posted.at(-1);
assert.equal(inspectReq.type, "inspect");
assert.equal(inspectReq.payload.pattern_json, rawPattern, "inspection must preserve source pattern text");
assert.equal(inspectReq.payload.qualification_json, rawInspectQualification, "qualification must stay raw for Rust parsing");
assert.deepEqual(JSON.parse(JSON.stringify(inspectReq.payload.options)), {
  actual_gauge: actualInspectGauge, material_sha256: "a".repeat(64),
  skein_length_m: 200, skein_weight_g: 100, waste_factor_pct: 10,
  machines: ["hand-knit", "kniterate-7e"],
});
const inspectResult = {
  report: {
    schema: "ftx-knit-inspect/1", name: "Synthetic branched garment", pattern_sha256: "b".repeat(64),
    total_stitches: 120,
    dimensions: { course_count: 12, finished_dimensions_supported: false, dimension_note: "Branched source layout; finished dimensions unresolved." },
    yarn_bom: {
      waste_factor_pct: 10,
      entries: [{ carrier_id: "1", yarn_id: "source-yarn", estimate_basis: "incomplete_stitch_yarn_lengths" }],
    },
    machine_compatibility: [
      { machine_id: "hand-knit", machine_name: "Hand knit", hardware_compatible: true, bed_utilization_pct: 12, blockers: [], advisories: ["Physical fit has not been validated."] },
      { machine_id: "kniterate-7e", machine_name: "Kniterate", hardware_compatible: false, bed_utilization_pct: 10,
        blockers: ["unqualified_process: source qualification mismatch <kept as text>"], advisories: [], requires_washed_swatch: true },
    ],
    hardware_execution_authorized: false, physical_knitting_validated: false, fit_claimed: false,
  },
  text: "Inspection of the original source\nGauge comparison only; no redrafting.\n",
  hardware_execution_authorized: false, physical_knitting_validated: false, fit_claimed: false,
};
const replyInspect = (request, result = inspectResult) => workerInstance.onmessage({ data: { type: "result", kind: "inspect", request, result } });
await elMap.runInspect.handlers.click();
const replacementInspect = posted.at(-1);
replyInspect(inspectReq.request);
assert.equal(elMap.inspectOut.hidden, true, "superseded inspection must not publish");
assert.equal(elMap.cancelInspect.disabled, false, "stale completion must leave current inspection cancellable");
replyInspect(replacementInspect.request);
assert.equal(elMap.inspectOut.hidden, false);
assert.equal(elMap.cancelInspect.disabled, true);
assert.equal(elMap.inspectMachineRows.children.length, 2);
assert.equal(elMap.inspectMachineRows.children[0].children[1].textContent, "Passed software checks");
assert.equal(elMap.inspectMachineRows.children[0].children[3].textContent, "Unavailable", "do not invent hand-knitting timing");
assert.equal(elMap.inspectMachineRows.children[1].children[1].textContent, "Refused");
assert.match(elMap.inspectMachineRows.children[1].children[4].textContent, /source qualification mismatch <kept as text>/);
assert.match(elMap.inspectDimensionNote.textContent, /Source layout only; finished dimensions are unresolved/);
assert.equal(elMap.inspectYarnRows.children[0].children[1].textContent, "Unknown");
assert.match(elMap.inspectYarnSummary.textContent, /Total declared yarn: Unknown m/);
assert.equal(elMap.inspectPre.textContent, inspectResult.text);
const inspectTextLink = elMap.inspectDownloads.children.find((a) => a.download === "knit_inspection.txt");
const inspectJsonLink = elMap.inspectDownloads.children.find((a) => a.download === "knit_inspection.json");
assert.equal(await blobByUrl.get(inspectTextLink.href).text(), inspectResult.text);
assert.deepEqual(JSON.parse(await blobByUrl.get(inspectJsonLink.href).text()), inspectResult.report);
assert.equal(activeUrls.size, 2);
elMap.inspectWaste.handlers.input();
assert.equal(elMap.inspectOut.hidden, true);
assert.equal(activeUrls.size, 0, "inspection edits must revoke old report downloads");
workerInstance.onmessage({ data: { type: "refusal", kind: "inspect", request: replacementInspect.request, code: "old", message: "stale" } });
assert.equal(elMap.error.hidden, true, "stale refusal must not overwrite edited inspection state");

let releaseInspectRead;
elMap.inspectPattern.files = [deferredFile(10, resolve => { releaseInspectRead = resolve; })];
const readingInspect = elMap.runInspect.handlers.click();
const beforeInspectRead = posted.length;
elMap.inspectMachines.handlers.input();
assert.equal(elMap.cancelInspect.disabled, false, "pending file read must remain cancellable after an edit");
releaseInspectRead(rawPattern);
await readingInspect;
assert.equal(posted.length, beforeInspectRead, "edited file read must not dispatch a stale inspection");
assert.equal(elMap.cancelInspect.disabled, true);
elMap.inspectPattern.files = [localFile('"'.repeat(2200000))];
await elMap.runInspect.handlers.click();
assert.equal(posted.length, beforeInspectRead, "encoded escaping must count toward the 4 MiB budget");
assert.match(elMap.error.textContent, /encoded pattern inspection/);
elMap.inspectPattern.files = [localFile(rawPattern)];
await elMap.runInspect.handlers.click();
const cancelledInspect = posted.at(-1);
const inspectWorker = workerInstance;
elMap.cancelInspect.handlers.click();
assert.equal(inspectWorker.terminated, true);
assert.equal(elMap.cancelInspect.disabled, true);
assert.equal(elMap.runInspect.disabled, true);
inspectWorker.onmessage({ data: { type: "result", kind: "inspect", request: cancelledInspect.request, result: inspectResult } });
assert.equal(elMap.inspectOut.hidden, true, "terminated worker must not publish inspection downloads");
workerInstance.onmessage({ data: { type: "ready" } });
assert.equal(elMap.runInspect.disabled, false);
for (const type of ["refusal", "error"]) {
  await elMap.runInspect.handlers.click();
  workerInstance.onmessage({ data: { type, kind: "inspect", request: posted.at(-1).request, code: "invalid_document", message: "Source pattern is invalid." } });
  assert.equal(elMap.inspectOut.hidden, true);
  assert.equal(elMap.cancelInspect.disabled, true);
  assert.match(elMap.error.textContent, /Source pattern is invalid/);
  assert.equal(activeUrls.size, 0);
}
for (const badResult of [
  { ...inspectResult, fit_claimed: true },
  { ...inspectResult, report: { ...inspectResult.report, hardware_execution_authorized: true } },
  { ...inspectResult, report: { ...inspectResult.report, dimensions: { course_count: 12 } } },
]) {
  await elMap.runInspect.handlers.click();
  replyInspect(posted.at(-1).request, badResult);
  assert.equal(elMap.inspectOut.hidden, true, "unsupported claim or missing dimension scope must refuse");
  assert.equal(activeUrls.size, 0);
}
await elMap.runInspect.handlers.click();
replyInspect(posted.at(-1).request);
workerInstance.onerror({ message: "inspection engine outage" });
assert.equal(elMap.inspectOut.hidden, true);
assert.equal(elMap.runInspect.disabled, true);
assert.equal(activeUrls.size, 0, "engine failure must withdraw inspection downloads");
const beforeUnavailableInspect = posted.length;
await elMap.runInspect.handlers.click();
assert.equal(posted.length, beforeUnavailableInspect);
workerInstance.onmessage({ data: { type: "ready" } });
elMap.inspectGauge.value = "";
elMap.inspectQualification.value = "";
for (const id of ["inspectMaterialSha256", "inspectMachines", "inspectSkeinLength", "inspectSkeinWeight", "inspectWaste"]) elMap[id].value = "";
await elMap.runInspect.handlers.click();
assert.deepEqual(JSON.parse(JSON.stringify(posted.at(-1).payload.options)), {}, "blank inspection options must use native defaults");
assert.equal("qualification_json" in posted.at(-1).payload, false);
replyInspect(posted.at(-1).request);
windowHandlers.pagehide();
assert.equal(activeUrls.size, 0, "pagehide must revoke inspection downloads");

// Section 5 no-body 3D stitch-centre surface preview: forwards exact pattern_json, renders mesh & exact Rust surface.json, refuses tampered claims, and clears on pattern change.
const surfaceResult = {
  schema: "ftx-knit-surface/1",
  pattern_name: "test_panel",
  pattern_sha256: "b".repeat(64),
  topology: "panel",
  placement: "torso",
  course_growth_upward: true,
  course_range: [0, 1],
  wale_range: [0, 1],
  wale_pitch_m: 0.005,
  course_height_m: 0.004,
  vertex_count: 3,
  triangle_count: 1,
  boundary_loop_count: 1,
  area_m2: 0.00001,
  positions_m: [[0, 0, 0], [0.005, 0, 0], [0, 0, 0.004]],
  triangles: [[0, 1, 2]],
  boundary_loops: [[0, 1, 2]],
  stitch_ids: [1, 2, 3],
  courses: [0, 0, 1],
  wales: [0, 1, 0],
  kinds: [3, 3, 0],
  contrast: [0, 0, 1],
  scope: "Rest mesh only.",
  hardware_execution_authorized: false,
  physical_knitting_validated: false,
  fit_claimed: false,
};
const rawRustSurfaceJson = JSON.stringify(surfaceResult);
elMap.drapePattern.files = [localFile(rawPattern)];
elMap.drapeMaterial.files = [];
elMap.drapeMeasurements.files = [];
elMap.drapeModel.files = [];
await elMap.runSurface.handlers.click();
const surfaceReq = posted.at(-1);
assert.equal(surfaceReq.type, "surface");
assert.equal(surfaceReq.payload.pattern_json, rawPattern);
assert.equal(elMap.cancelDrape.disabled, false, "pending 3D surface request must enable cancelDrape");
workerInstance.onmessage({
  data: { type: "result", kind: "surface", request: surfaceReq.request, result: surfaceResult, result_json: rawRustSurfaceJson },
});
assert.equal(elMap.cancelDrape.disabled, true, "completed 3D surface request must re-disable cancelDrape");
assert.equal(elMap.surfaceOut.hidden, false, "valid 3D stitch surface must render without body model");
assert.match(elMap.surfaceSummary.textContent, /3 stitch centres · 1 triangles · 1 open boundary loop/);
assert.match(elMap.surfaceLegend.textContent, /panel \(torso\)/);
assert.equal(elMap.surfaceDownloads.children[0].download, "surface.json");
assert.equal(activeUrls.size, 1);

// Upper-course bind-off (6), held (5), decrease (2), increase (4), purl majority (1), and contrast
// must color their triangles even when tri[0] is a plain lower-course knit (0).
const renderKindFill = async (kinds, contrast = [0, 0, 0]) => {
  const payload = { ...surfaceResult, kinds, contrast };
  await elMap.runSurface.handlers.click();
  workerInstance.onmessage({
    data: { type: "result", kind: "surface", request: posted.at(-1).request, result: payload, result_json: JSON.stringify(payload) },
  });
  return elMap.surfaceCanvas.recordedFills.at(-1);
};
const knitFill = await renderKindFill([0, 0, 0]);
const purlFill = await renderKindFill([0, 1, 1]);
const decFill = await renderKindFill([0, 2, 0]);
const incFill = await renderKindFill([0, 4, 0]);
const heldFill = await renderKindFill([0, 5, 0]);
const bindOffFill = await renderKindFill([0, 6, 0]);
const contrastFill = await renderKindFill([0, 6, 0], [0, 1, 1]);
assert.equal(
  new Set([knitFill, purlFill, decFill, incFill, heldFill, bindOffFill, contrastFill]).size,
  7,
  `expected 7 distinct 3D surface fills for knit/purl/dec/inc/held/bind-off/contrast, got ${JSON.stringify({ knitFill, purlFill, decFill, incFill, heldFill, bindOffFill, contrastFill })}`,
);

// Tampered claim or inconsistent counts/kinds must refuse render and hide surface output.
for (const [badSurface, pattern] of [
  [{ ...surfaceResult, fit_claimed: true }, /unsupported knit surface claim/],
  [{ ...surfaceResult, vertex_count: 99 }, /incomplete 3D knit surface geometry/],
  [{ ...surfaceResult, kinds: [3] }, /incomplete 3D knit surface geometry/],
]) {
  await elMap.runSurface.handlers.click();
  workerInstance.onmessage({
    data: { type: "result", kind: "surface", request: posted.at(-1).request, result: badSurface },
  });
  assert.equal(elMap.surfaceOut.hidden, true, "invalid surface payload must refuse render");
  assert.match(elMap.error.textContent, pattern);
  assert.equal(activeUrls.size, 0);
}

// Changing drapePattern must invalidate active 3D surface preview and revoke downloads.
await elMap.runSurface.handlers.click();
workerInstance.onmessage({
  data: { type: "result", kind: "surface", request: posted.at(-1).request, result: surfaceResult, result_json: rawRustSurfaceJson },
});
assert.equal(elMap.surfaceOut.hidden, false);
elMap.drapePattern.handlers.change();
assert.equal(elMap.surfaceOut.hidden, true, "changing drapePattern must clear 3D surface preview");
assert.equal(activeUrls.size, 0);

// Section 2b: Custom 2D outline panel drafter (presets, textures, validation, overlay SVG, handoffs, invalidation).
assert.equal(elMap.outlineName.value, "scoop_neck_front", "initial outline preset must populate outlineName");
assert.ok(JSON.parse(elMap.outlinePoints.value).length >= 10, "initial outline preset must populate outlinePoints JSON");
elMap.outlineMachine.value = "kniterate-7e";
elMap.outlineAgeClass.value = "child3_to14";
elMap.outlineWales.value = "22";
elMap.outlineCourses.value = "30";
elMap.outlineRib.value = "0";
elMap.outlineTolerance.value = "";
elMap.outlineTexture.value = "stockinette";
elMap.outlineZoneStart.value = "3";
elMap.outlineZoneEnd.value = "";
const postedBeforeBadZone = posted.length;
await elMap.runOutline.handlers.click();
assert.equal(posted.length, postedBeforeBadZone, "texture_zone without a texture must refuse before worker post");
assert.match(elMap.error.textContent, /non-stockinette stitch texture/);
elMap.outlineZoneStart.value = "";
elMap.outlinePoints.value = "[[0, 0], [10, 0]]";
await elMap.runOutline.handlers.click();
assert.equal(posted.length, postedBeforeBadZone, "polygon with < 3 vertices must refuse before worker post");
assert.match(elMap.error.textContent, /at least 3/);

// Preset selection restores Scoop-neck front; Fair Isle defaults to branch-safe carrier '6' on kniterate-7e.
elMap.outlinePreset.value = "scoop_neck_front";
elMap.outlinePreset.handlers.change();
elMap.outlineTexture.value = "stranded_fair_isle";
elMap.outlineTexture.handlers.change();
elMap.outlineSecondaryCarrier.value = "";
elMap.outlineSecondaryYarn.value = "merino-contrast";
elMap.outlineFairIsleMotif.value = ".#.#\n#.#.";
elMap.outlineFairIsleTrapFloats.checked = true;
await elMap.runOutline.handlers.click();
const outlinePageReq = posted.at(-1);
assert.equal(outlinePageReq.type, "outline");
assert.equal(outlinePageReq.payload.machine, "kniterate-7e");
assert.equal(outlinePageReq.payload.panel.name, "scoop_neck_front");
assert.equal(outlinePageReq.payload.texture.kind, "stranded_fair_isle");
assert.equal(outlinePageReq.payload.texture.secondary_carrier, "6", "outline Fair Isle must default to branch-safe carrier 6 on kniterate-7e");
assert.equal(elMap.cancelOutline.disabled, false, "pending outline request must enable cancelOutline");

const outlineDocJson = JSON.stringify({
  schema: "ftx-knit/1",
  name: "scoop_neck_front",
  wearer_age_class: "child3_to14",
  stitches: [
    { id: 1, course: 0, wale: 0, yarn_id: "merino-200tex" },
    { id: 2, course: 1, wale: 0, yarn_id: "merino-200tex" },
    { id: 3, course: 1, wale: 1, yarn_id: "merino-contrast" },
  ],
});
const outlinePageRes = {
  doc_sha256: "b".repeat(64),
  pattern_json: outlineDocJson,
  stitch_count: 3,
  metadata: { shoulder_start_course: "2" },
  texture_report: { texture_name: "stranded_fair_isle", modified_stitches: 1, max_float_mm: 4.5, trapped_float_cells: 0, float_warnings: [], notes: [] },
  fidelity: {
    origin_x_mm: -115,
    hem_y_mm: 0,
    wale_pitch_mm: 4.545,
    course_height_mm: 3.333,
    formed_courses: 1,
    max_wales: 2,
    max_edge_error_mm: 1.25,
    mean_edge_error_mm: 0.75,
    worst_course: 1,
    height_residual_mm: 0.1,
    area_overlap: 0.96,
    tolerance_mm: 9.09,
    decreases: 2,
    cast_on_increases: 1,
    held_loops: 4,
    held_courses: 3,
    rows: [{ course: 1, y_mm: 1.667, target_mm: [[-115, 115]], knitted_mm: [[-115, 115]], edge_error_mm: 1.25 }],
  },
  fit_claimed: false,
  hardware_execution_authorized: false,
};
workerInstance.onmessage({
  data: { type: "result", kind: "outline", request: outlinePageReq.request, result: outlinePageRes },
});
assert.equal(elMap.cancelOutline.disabled, true, "completed outline request must re-disable cancelOutline");
assert.equal(elMap.outlineOut.hidden, false, "valid outline result must show outlineOut");
assert.match(elMap.outlineSummary.textContent, /Drafted 3 stitches across 1 formed courses for scoop_neck_front/);
assert.match(elMap.outlineSummary.textContent, /max edge error 1\.25 mm/);
assert.match(elMap.outlineSummary.textContent, /fit_claimed=false/);
assert.equal(elMap.outlineSvgBox.children.length, 1, "outline overlay SVG must mount via DOMParser into outlineSvgBox");
assert.deepEqual(
  elMap.outlineDownloads.children.map((a) => a.download),
  ["outline_panel.knit.json", "outline_fidelity.json", "outline_overlay.svg", "outline_texture_report.json"],
);
assert.equal(await blobByUrl.get(elMap.outlineDownloads.children[0].href).text(), outlineDocJson, "outline_panel.knit.json must match Rust pattern_json verbatim");
const outlineOverlaySvgText = await blobByUrl.get(elMap.outlineDownloads.children[2].href).text();
assert.match(outlineOverlaySvgText, /id="outlineTarget"/);
assert.match(outlineOverlaySvgText, /data-worst-course="1"/);
assert.match(outlineOverlaySvgText, /#235c73/, "contrast yarn stitch must render in outline overlay SVG");
assert.equal(elMap.useOutlineForExportBtn.disabled, false);
assert.equal(elMap.useOutlineForDrapeBtn.disabled, false);
assert.equal(elMap.useOutlineForDyeBtn.disabled, false);

// Handoffs from Section 2b into Sections 4, 5, 6, and 9 populate banners and invalidate cleanly on Section 2b edit.
elMap.useOutlineForExportBtn.handlers.click();
assert.equal(elMap.exportPatternHandoff.hidden, false);
assert.match(elMap.exportPatternHandoffText.textContent, /Section 2b/);
elMap.useOutlineForDrapeBtn.handlers.click();
assert.equal(elMap.drapePatternHandoff.hidden, false);
assert.match(elMap.drapePatternHandoffText.textContent, /Section 2b/);
elMap.useOutlineForDyeBtn.handlers.click();
assert.equal(elMap.dyePatternHandoff.hidden, false);
assert.match(elMap.dyePatternHandoffText.textContent, /Section 2b/);
elMap.useOutlineForInspectBtn.handlers.click();
assert.equal(elMap.inspectPatternHandoff.hidden, false);
assert.match(elMap.inspectPatternHandoffText.textContent, /Section 2b/);

// Running Section 9 Inspect with the Section 2b handoff forwards verbatim pattern_json without a local file.
elMap.inspectPattern.files = [];
elMap.inspectGauge.files = [];
elMap.inspectQualification.files = [];
elMap.inspectMaterialSha256.value = "";
elMap.inspectMachines.value = "";
elMap.inspectSkeinLength.value = "";
elMap.inspectSkeinWeight.value = "";
elMap.inspectWaste.value = "0";
await elMap.runInspect.handlers.click();
assert.equal(posted.at(-1).type, "inspect");
assert.equal(posted.at(-1).payload.pattern_json, outlineDocJson, "Section 9 inspect must forward handed-off pattern_json verbatim");
workerInstance.onmessage({
  data: { type: "refusal", kind: "inspect", request: posted.at(-1).request, code: "invalid_document", message: "stub" },
});
assert.equal(elMap.cancelInspect.disabled, true);

// Changing Section 2b gauge invalidates outline result and all Section 2b handoffs.
const returnedOutlineAncestor = await exerciseReturnedPatternAncestor(outlineDocJson);
elMap.outlineWales.value = "24";
elMap.outlineWales.handlers.input();
assert.equal(elMap.outlineOut.hidden, true, "editing outline input must hide stale outlineOut");
assert.equal(elMap.exportPatternHandoff.hidden, true, "editing outline input must clear Section 2b export handoff");
assert.equal(elMap.drapePatternHandoff.hidden, true, "editing outline input must clear Section 2b drape handoff");
assert.equal(elMap.dyePatternHandoff.hidden, true, "editing outline input must clear Section 2b dye handoff");
assert.equal(elMap.inspectPatternHandoff.hidden, true, "editing outline input must clear Section 2b inspect handoff");
assert.equal(elMap.exportDrapeReceiptHandoff.hidden, true, "outline ancestor edit retires a twice-returned drape receipt");
assert.equal(elMap.exportOut.hidden, true, "outline ancestor edit retires the returned export");
assert.equal(elMap.exportQualification.files[0], returnedOutlineAncestor.qualification);
assert.equal(elMap.exportDrapeReceipt.files[0], returnedOutlineAncestor.receipt);
replyExport(returnedOutlineAncestor.request);
assert.equal(elMap.exportOut.hidden, true, "outline ancestor edit retires the returned request identity");
assert.equal(activeUrls.size, 0, "invalidating outline must revoke all blob URLs");

// Tampered outline claim flag must refuse render.
elMap.outlineWales.value = "22";
await elMap.runOutline.handlers.click();
workerInstance.onmessage({
  data: { type: "result", kind: "outline", request: posted.at(-1).request, result: { ...outlinePageRes, fit_claimed: true } },
});
assert.equal(elMap.outlineOut.hidden, true, "tampered outline claim must refuse render");
assert.match(elMap.error.textContent, /unsupported outline panel claim/);
assert.equal(activeUrls.size, 0);

// Brother AYAB outline Fair Isle defaults secondary carrier to 'B'.
elMap.outlineMachine.value = "brother-kh930-ayab";
elMap.outlineMachine.handlers.change();
await elMap.runOutline.handlers.click();
assert.equal(posted.at(-1).payload.texture.secondary_carrier, "B");
assert.equal(posted.at(-1).payload.panel.carrier_id, "A");
workerInstance.onmessage({
  data: { type: "refusal", kind: "outline", request: posted.at(-1).request, code: "out_of_range", message: "test refusal" },
});
assert.equal(elMap.cancelOutline.disabled, true);

// Editing outlinePoints clears any previously selected outlineFile and switches outlinePreset to custom.
elMap.outlineFile.files = [localFile("[[0,0],[40,0],[20,40]]")];
elMap.outlinePoints.value = "[[0,0],[50,0],[50,60],[0,60]]";
elMap.outlinePoints.handlers.input();
assert.equal(elMap.outlineFile.files.length, 0, "editing outlinePoints must clear stale outlineFile");
assert.equal(elMap.outlinePreset.value, "custom", "editing outlinePoints must switch preset to custom");

// Uploading a CLI REQUEST.json file ({ panel: { outline_mm: [...] } }) switches preset to custom and parses outline_mm.
elMap.outlinePreset.value = "scoop_neck_front";
elMap.outlinePreset.handlers.change();
elMap.outlineFile.files = [localFile(JSON.stringify({ panel: { outline_mm: [[0, 0], [80, 0], [80, 90], [0, 90]] } }))];
elMap.outlineFile.handlers.change();
assert.equal(elMap.outlinePreset.value, "custom", "choosing outlineFile must switch outlinePreset to custom");
elMap.outlineTexture.value = "stockinette";
elMap.outlineTexture.handlers.change();
await elMap.runOutline.handlers.click();
assert.deepEqual(
  JSON.parse(JSON.stringify(posted.at(-1).payload.panel.outline_mm)),
  [[0, 0], [80, 0], [80, 90], [0, 90]],
);
workerInstance.onmessage({
  data: { type: "result", kind: "outline", request: posted.at(-1).request, result: outlinePageRes },
});
elMap.useOutlineForInspectBtn.handlers.click();
assert.equal(elMap.inspectPatternHandoff.hidden, false);
elMap.clearInspectPatternHandoff.handlers.click();
assert.equal(elMap.inspectPatternHandoff.hidden, true, "clearInspectPatternHandoff must clear Section 9 handoff");
elMap.useOutlineForInspectBtn.handlers.click();
assert.equal(elMap.inspectPatternHandoff.hidden, false);
elMap.inspectPattern.handlers.change();
assert.equal(elMap.inspectPatternHandoff.hidden, true, "selecting local inspectPattern must clear Section 9 handoff");
elMap.outlineFile.value = "";

// Section 2b SVG Bezier path preset, <svg> markup extraction, flattening download, and fail-closed rejections.
elMap.outlinePreset.value = "curved_scoop_bodice_svg";
elMap.outlinePreset.handlers.change();
assert.equal(elMap.outlineName.value, "curved_scoop_bodice_svg");
assert.match(elMap.outlinePoints.value, /^M -110 0 .* Z$/);
elMap.outlineMachine.value = "kniterate-7e";
elMap.outlineMachine.handlers.change();
elMap.outlineTexture.value = "stockinette";
elMap.outlineTexture.handlers.change();
await elMap.runOutline.handlers.click();
const svgOutlineReq = posted.at(-1);
assert.equal(svgOutlineReq.type, "outline");
assert.equal(svgOutlineReq.payload.panel.outline_mm, undefined, "svg_path request must omit panel.outline_mm");
assert.match(svgOutlineReq.payload.svg_path, /^M -110 0 .* Q .* C .* Z$/);
// Missing flattened_outline_mm on an svg_path response must refuse render fail-closed.
workerInstance.onmessage({
  data: { type: "result", kind: "outline", request: svgOutlineReq.request, result: outlinePageRes },
});
assert.equal(elMap.outlineOut.hidden, true, "svg_path result missing flattened_outline_mm must refuse render");
assert.match(elMap.error.textContent, /incomplete SVG flattening geometry/);

// Valid svg_path response draws flattened outline target and provides outline_flattened.json download.
await elMap.runOutline.handlers.click();
const svgOutlineReq2 = posted.at(-1);
const flattenedPoly = [[-110, 0], [110, 0], [116, 145], [94, 240], [-94, 240], [-116, 145]];
workerInstance.onmessage({
  data: {
    type: "result",
    kind: "outline",
    request: svgOutlineReq2.request,
    result: {
      ...outlinePageRes,
      texture_report: null,
      svg_flattening_max_error_mm: 0.1,
      flattened_outline_mm: flattenedPoly,
    },
  },
});
assert.equal(elMap.outlineOut.hidden, false);
assert.match(elMap.outlineSummary.textContent, /SVG flattening <= 0\.10 mm \(6 vertices\)/);
assert.deepEqual(
  elMap.outlineDownloads.children.map((a) => a.download),
  ["outline_panel.knit.json", "outline_fidelity.json", "outline_overlay.svg", "outline_flattened.json"],
);
assert.deepEqual(
  JSON.parse(await blobByUrl.get(elMap.outlineDownloads.children[3].href).text()),
  flattenedPoly,
);

// Single-path <svg> upload extracts d attribute cleanly; multi-path, transform, non-path primitive, script, and dual geometry refuse.
elMap.outlineFile.files = [localFile('<svg xmlns="http://www.w3.org/2000/svg"><style>path { --ui-scale: 1; text-transform: uppercase; }</style><path style="--path-rotate: 0; fill: none" d="M -50 0 L 50 0 L 50 -80 L -50 -80 Z"/></svg>')];
elMap.outlineFile.handlers.change();
assert.equal(elMap.outlinePreset.value, "custom");
await elMap.runOutline.handlers.click();
assert.equal(posted.at(-1).payload.svg_path, "M -50 0 L 50 0 L 50 -80 L -50 -80 Z");
assert.equal(posted.at(-1).payload.panel.outline_mm, undefined);
workerInstance.onmessage({
  data: { type: "refusal", kind: "outline", request: posted.at(-1).request, code: "invalid_document", message: "stub" },
});
const postedBeforeBadSvg = posted.length;
for (const [badContent, pattern] of [
  ['<svg><path d="M 0 0 L 10 0 L 10 -10 Z"/><path d="M 20 0 L 30 0 L 30 -10 Z"/></svg>', /2 <path> elements/],
  ['<svg><g transform="scale(2)"><path d="M 0 0 L 10 0 L 10 -10 Z"/></g></svg>', /transform attributes/],
  ['<svg><path style="transform: rotate(15deg)" d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /transform attributes/],
  ['<svg><path style="scale: 2" d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /transform attributes/],
  ['<svg><path style="fill:none;rotate:45deg" d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /transform attributes/],
  ['<svg><style>path { transform: scale(2); }</style><path d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /transform attributes/],
  ['<svg><style>path { translate: 10px 0; }</style><path d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /transform attributes/],
  ['<svg><rect x="0" y="0" width="10" height="10"/><path d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /<rect> primitive/],
  ['<svg><use href="#p"/><path d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /<use> primitive/],
  ['<svg><script>alert(1)</script><path d="M 0 0 L 10 0 L 10 -10 Z"/></svg>', /unsafe <script>/],
  [JSON.stringify({ svg_path: "M 0 0 L 10 0 L 10 -10 Z", outline_mm: [[0, 0], [10, 0], [10, 10]] }), /Supply geometry once/],
]) {
  elMap.outlineFile.files = [localFile(badContent)];
  elMap.outlineFile.handlers.change();
  await elMap.runOutline.handlers.click();
  assert.equal(posted.length, postedBeforeBadSvg, `bad SVG/dual geometry must refuse before worker post: ${badContent}`);
  assert.match(elMap.error.textContent, pattern);
}
elMap.outlineFile.value = "";
elMap.outlinePreset.value = "scoop_neck_front";
elMap.outlinePreset.handlers.change();
assert.equal(activeUrls.size, 0);

// Pullover packaging and dye optimization remain cancellable through file reads and queued WASM work.
elMap.cancelDye.handlers.click();
workerInstance.onmessage({ data: { type: "ready" } });
elMap.clearDyePatternHandoff.handlers.click();
for (const id of ["dyeImageFile", "dyeMachineFile", "dyeKnitoutFile", "dyePatternFile", "dyeDrapeReceiptFile", "pulloverQualification", "pulloverDrapeReceipts"]) elMap[id].files = [];
for (const [id, value] of Object.entries({
  dyeMode: "circular", dyeRegime: "auto", dyeTransportModel: "gaussian_capillary", dyeCourses: "4", dyeWales: "4",
  dyeKnitMachine: "", dyeYarnRun: "", pulloverMaterialSha256: "",
})) elMap[id].value = value;
for (const [kind, suffix, sourceId, sourceText, editId] of [
  ["dye", "Dye", "dyeMachineFile", rawCustomDyeMachine, "dyeWick"],
  ["pullover", "Pullover", "pulloverQualification", rawPulloverQual, "pulloverChest"],
]) {
  const run = elMap[`run${suffix}`];
  const cancel = elMap[`cancel${suffix}`];
  const source = elMap[sourceId];
  assert.equal(cancel.disabled, true);
  await run.handlers.click();
  const first = posted.at(-1);
  assert.equal(first.type, kind);
  await run.handlers.click();
  const second = posted.at(-1);
  workerInstance.onmessage({ data: { type: "refusal", kind, request: second.request, message: "Current request refused." } });
  assert.equal(cancel.disabled, false, `${kind}: an older queued request still needs cancellation`);
  elMap[editId].handlers.input();
  assert.equal(cancel.disabled, false, `${kind}: editing inputs must not hide queued work`);
  workerInstance.onmessage({ data: { type: "result", kind, request: first.request, result: {} } });
  assert.equal(cancel.disabled, true, `${kind}: stale result retires its own work before stale filtering`);
  assert.equal(elMap.error.hidden, true);

  await run.handlers.click();
  const cancelled = posted.at(-1);
  const busyWorker = workerInstance;
  cancel.handlers.click();
  assert.equal(busyWorker.terminated, true, `${kind}: cancel must stop synchronous WASM by terminating its worker`);
  assert.notEqual(workerInstance, busyWorker);
  assert.equal(cancel.disabled, true);
  assert.equal(run.disabled, true);
  busyWorker.onmessage({ data: { type: "error", kind, request: cancelled.request, message: "Late terminated worker error." } });
  assert.equal(elMap.error.hidden, true);
  workerInstance.onmessage({ data: { type: "ready" } });
  assert.equal(run.disabled, false);

  for (const cancelRead of [false, true]) {
    for (const rejectRead of [false, true]) {
      let finishRead;
      source.files = [deferredFile(512, (resolve, reject) => {
        finishRead = () => rejectRead ? reject(Error("Retired source read failed.")) : resolve(sourceText);
      })];
      source.handlers.change();
      const reading = run.handlers.click();
      assert.equal(cancel.disabled, false, `${kind}: source preparation must enable cancel`);
      const readingWorker = workerInstance;
      source.files = [];
      source.handlers.change();
      assert.equal(cancel.disabled, false, `${kind}: retired reads remain outstanding until settled`);
      if (cancelRead) {
        cancel.handlers.click();
        assert.equal(readingWorker.terminated, true);
        assert.notEqual(workerInstance, readingWorker);
        assert.equal(cancel.disabled, true);
        workerInstance.onmessage({ data: { type: "ready" } });
      }
      await run.handlers.click();
      const replacement = posted.at(-1);
      assert.equal(replacement.type, kind);
      const beforeLateRead = posted.length;
      finishRead();
      await reading;
      assert.equal(posted.length, beforeLateRead, `${kind}: retired reads must never enter the current worker`);
      assert.equal(elMap.error.hidden, true, `${kind}: retired read failure must not replace current status`);
      assert.equal(cancel.disabled, false, `${kind}: retired read cleanup must retain newer pending work`);
      workerInstance.onmessage({ data: { type: "error", kind, request: replacement.request, message: "Current job failed." } });
      assert.equal(cancel.disabled, true, `${kind}: both read and worker request have retired`);
    }
  }

  source.files = [{ size: 512, arrayBuffer: () => Promise.reject(Error("Selected source cannot be read.")) }];
  const beforeUnreadable = posted.length;
  await run.handlers.click();
  assert.equal(posted.length, beforeUnreadable);
  assert.equal(cancel.disabled, true, `${kind}: active read rejection must clear pending work`);
  assert.match(elMap.error.textContent, /Selected source cannot be read/);
  for (const files of [[], [localFile(sourceText)]]) {
    source.files = files;
    const originalPost = workerInstance.postMessage;
    workerInstance.postMessage = () => { throw Error("Worker dispatch failed."); };
    const beforeDispatchFailure = posted.length;
    await run.handlers.click();
    workerInstance.postMessage = originalPost;
    assert.equal(posted.length, beforeDispatchFailure);
    assert.equal(cancel.disabled, true, `${kind}: synchronous post failure must not leak pending work`);
    assert.match(elMap.error.textContent, /Worker dispatch failed/);
  }
  source.files = [];
}

// Cancelling unrelated pullover work preserves a completed dye download.
await elMap.runDye.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "dye", request: posted.at(-1).request, result: {
  stage1_transport_model: "gaussian_capillary_surrogate", grid: [4, 4],
  delta_e00_p50: 1, delta_e00_p95: 2, gamut_floor_delta_e00: 0.4,
  coherent_horizon_circular_stitches: 40, coherent_horizon_flatbed_stitches: 35, iterations: 6,
  predicted_stitch_srgb: Array.from({ length: 16 }, () => [100, 120, 140]), pareto_regimes: [],
  program_json: rawRustDyeProgram, uncertainty_receipt_json: rawRustDyeReceipt,
  uncertainty_receipt: { schema: "ftx-dye-uncertainty/1", four_claims: { color_fidelity_claimed: false }, gating_flags: [] },
  hardware_execution_authorized: false, physical_dyeing_validated: false,
} } });
assert.equal(elMap.cancelDye.disabled, true);
const completedDyeUrls = elMap.dyeDownloads.children.map((link) => link.href);
assert.equal(completedDyeUrls.length, 2);
await elMap.runPullover.handlers.click();
elMap.cancelPullover.handlers.click();
assert.deepEqual(elMap.dyeDownloads.children.map((link) => link.href), completedDyeUrls);
for (const url of completedDyeUrls) assert(activeUrls.has(url));
workerInstance.onmessage({ data: { type: "ready" } });
await elMap.runPullover.handlers.click();
workerInstance.onmessage({ data: { type: "result", kind: "pullover", request: posted.at(-1).request, result: pulloverResult } });
assert.equal(elMap.cancelPullover.disabled, true);
assert.equal(elMap.pulloverOut.hidden, false, "replacement engine must produce a new pullover download");
await elMap.runPullover.handlers.click();
await elMap.runDye.handlers.click();
workerInstance.onerror({ message: "Cancelled-work test engine failure." });
assert.equal(elMap.cancelPullover.disabled, true);
assert.equal(elMap.cancelDye.disabled, true);
assert.equal(elMap.runPullover.disabled, true);
assert.equal(elMap.runDye.disabled, true);
assert.equal(activeUrls.size, 0, "engine failure must clear completed artifacts and outstanding cancellation state");

// Execute the worker dispatcher too: only the outer envelope is serialized, preserving raw files.
const workerSource = worker
  .replace('import init, * as ftx from "./pkg/ftx_wasm.js?v=2026-12-08.1";', "")
  .replace("import.meta.url", '"https://local.invalid/knit-worker.js"');
let forwardedRequest;
let forwardedModel;
let forwardedPullover;
let forwardedDyeExport;
let forwardedDyeSwatch;
let forwardedShellExplicit;
let forwardedShellAnny;
let forwardedInspect;
const workerApi = {
  wasm_interface_stamp: () => "ftx-wasm-interface/2026-12-08.1",
  knit_swatch_json: () => '{"ok":true,"result":{}}',
  knit_panel_preview_json: () => '{"ok":true,"result":{}}',
  knit_inspect_json: (raw) => {
    forwardedInspect = JSON.parse(raw);
    return JSON.stringify({ ok: true, result: inspectResult });
  },
  knit_pullover_json: (raw) => {
    forwardedPullover = JSON.parse(raw);
    return JSON.stringify({ ok: true, result: pulloverResult });
  },
  knit_shell_json: (rawSource) => {
    forwardedShellExplicit = rawSource;
    return JSON.stringify({ ok: true, result: shellResult });
  },
  knit_anny_shell_json: (modelBytes, acceptedReport, rawReq) => {
    forwardedShellAnny = { modelBytes, acceptedReport, req: JSON.parse(rawReq) };
    return JSON.stringify({ ok: true, result: shellResult });
  },
  dye_optimize_json: () => '{"ok":true,"result":{}}',
  dye_export_json: (raw) => {
    forwardedDyeExport = JSON.parse(raw);
    return JSON.stringify({ ok: true, result: dyeExportResult });
  },
  dye_swatch_json: (raw) => {
    forwardedDyeSwatch = JSON.parse(raw);
    return JSON.stringify({ ok: true, result: dyeSwatchResult });
  },
  knit_export_json: (raw) => {
    forwardedRequest = JSON.parse(raw);
    return JSON.stringify({ ok: true, result: exportResult });
  },
  knit_shape_json: (raw) => {
    forwardedRequest = JSON.parse(raw);
    return JSON.stringify({ ok: true, result: exportResult });
  },
  knit_body_json: (raw, model) => {
    forwardedRequest = JSON.parse(raw);
    forwardedModel = model;
    return JSON.stringify({ ok: true, result: exportResult });
  },
  knit_drape_json: (raw, model) => {
    forwardedRequest = JSON.parse(raw);
    forwardedModel = model;
    return JSON.stringify({ ok: true, result: drapeResult });
  },
};
async function loadWorker(api) {
  const messages = [];
  const scope = vm.createContext({
    init: async () => {}, ftx: api, URL, JSON, String, Error, Uint8Array, ArrayBuffer,
    self: {}, postMessage: (message) => messages.push(message),
  });
  vm.runInContext(workerSource, scope);
  await vm.runInContext("ready", scope);
  return { scope, messages };
}
const loadedWorker = await loadWorker(workerApi);
assert.equal(loadedWorker.messages[0].type, "ready");
const outlineReq = { type: "outline", request: 987, payload: { panel: { outline_mm: [[0, 0], [40, 0], [20, 40]] } } };
await loadedWorker.scope.self.onmessage({ data: outlineReq });
assert.equal(loadedWorker.messages.at(-1).type, "error");
assert.equal(loadedWorker.messages.at(-1).request, outlineReq.request);
assert.match(loadedWorker.messages.at(-1).message, /no outline drafter/);
workerApi.knit_outline_json = raw => {
  assert.deepEqual(JSON.parse(raw), outlineReq.payload);
  return JSON.stringify({ ok: true, result: { fidelity: { formed_courses: 10 } } });
};
await loadedWorker.scope.self.onmessage({ data: outlineReq });
assert.equal(loadedWorker.messages.at(-1).kind, "outline");
assert.equal(loadedWorker.messages.at(-1).result.fidelity.formed_courses, 10);
const surfaceWorkerReq = { type: "surface", request: 988, payload: { pattern_json: rawPattern } };
await loadedWorker.scope.self.onmessage({ data: surfaceWorkerReq });
assert.equal(loadedWorker.messages.at(-1).type, "error");
assert.equal(loadedWorker.messages.at(-1).request, surfaceWorkerReq.request);
assert.match(loadedWorker.messages.at(-1).message, /no 3D stitch-surface mesher/);
workerApi.knit_surface_json = raw => {
  assert.equal(JSON.parse(raw).pattern_json, rawPattern);
  return `{"ok":true,"result":${rawRustSurfaceJson}}`;
};
await loadedWorker.scope.self.onmessage({ data: surfaceWorkerReq });
assert.equal(loadedWorker.messages.at(-1).kind, "surface");
assert.equal(loadedWorker.messages.at(-1).result.vertex_count, 3);
assert.equal(loadedWorker.messages.at(-1).result_json, rawRustSurfaceJson);
await loadedWorker.scope.self.onmessage({ data: inspectReq });
assert.equal(forwardedInspect.pattern_json, rawPattern);
assert.equal(forwardedInspect.qualification_json, rawInspectQualification);
assert.deepEqual(forwardedInspect.options, JSON.parse(JSON.stringify(inspectReq.payload.options)));
assert.equal(loadedWorker.messages.at(-1).kind, "inspect");
assert.equal(loadedWorker.messages.at(-1).result.report.schema, "ftx-knit-inspect/1");
await loadedWorker.scope.self.onmessage({ data: pulloverReq });
assert.equal(forwardedPullover.qualification_json, rawPulloverQual);
assert.equal(loadedWorker.messages.at(-1).kind, "pullover");
assert.equal(loadedWorker.messages.at(-1).result.seam_count, 10);
await loadedWorker.scope.self.onmessage({ data: dyeSwatchReq });
assert.equal(forwardedDyeSwatch.machine_json, rawCustomDyeMachine);
assert.equal(loadedWorker.messages.at(-1).kind, "dye_export");
assert.equal(loadedWorker.messages.at(-1).result.zip_name, "exp4-dye-swatch.zip");
await loadedWorker.scope.self.onmessage({ data: dyeExportReq });
assert.equal(forwardedDyeExport.program_json, rawRustDyeProgram);
assert.equal(forwardedDyeExport.qualification_json, rawDyeQual);
assert.equal(forwardedDyeExport.uncertainty_receipt_json, rawRustDyeReceipt);
assert.equal(loadedWorker.messages.at(-1).kind, "dye_export");
assert.equal(loadedWorker.messages.at(-1).result.zip_name, "dye-export.zip");
await loadedWorker.scope.self.onmessage({ data: firstExport });
assert.deepEqual(forwardedRequest, JSON.parse(JSON.stringify(firstExport.payload)));
assert.equal(forwardedRequest.pattern_json, rawPattern);
assert.equal(forwardedRequest.qualification_json, rawQualification);
assert.equal(forwardedRequest.drape_receipt_json, rawReceipt);
assert.equal(loadedWorker.messages.at(-1).kind, "export");
assert.equal(loadedWorker.messages.at(-1).result.archive_base64, exportResult.archive_base64);
await loadedWorker.scope.self.onmessage({ data: shapeExport });
assert.equal(forwardedRequest.shell_json, rawShell);
assert.equal(loadedWorker.messages.at(-1).kind, "export");
await loadedWorker.scope.self.onmessage({ data: bodyExport });
assert.equal(forwardedRequest.input_json, rawDesign);
assert.equal(forwardedRequest.measurements_json, rawMeasurements);
assert.equal(forwardedRequest.body_fit_json, rawBodyFit);
assert.deepEqual(Array.from(forwardedModel), [0, 128, 255, 1]);
assert.equal(loadedWorker.messages.at(-1).kind, "export");
await loadedWorker.scope.self.onmessage({ data: drapeReq });
assert.equal(forwardedRequest.pattern_json, rawPattern);
assert.equal(forwardedRequest.material_json, rawQualification);
assert.deepEqual(Array.from(forwardedModel), [0, 128, 255, 1]);
assert.equal(loadedWorker.messages.at(-1).kind, "drape");
assert.equal(loadedWorker.messages.at(-1).result.receipt_json, drapeResult.receipt_json);
// Worker NeDO weights validation + knit_drape_with_nedo fail-closed dispatch
const nedoDrapeWorkerReq = {
  type: "drape",
  request: 991,
  nedo_weights_request: 990,
  payload: {
    pattern_json: rawPattern,
    settings: {
      newton_strategy: {
        kind: "nedo",
        iterations: 8,
        polish: "projected_newton",
        truncation: "dat",
        inertial_predictor: true,
        monotone_guard: true,
      },
    },
  },
  model_bytes: new Uint8Array([0, 128, 255, 1]),
};
await loadedWorker.scope.self.onmessage({ data: nedoDrapeWorkerReq });
assert.equal(loadedWorker.messages.at(-1).type, "error");
assert.match(loadedWorker.messages.at(-1).message, /Load a validated local \.ftxnedo/);
let forwardedNedoWeights;
workerApi.validate_nedo_weights = (bytes) => {
  if (bytes[0] === 0xFF) throw new Error("corrupt header");
  return JSON.stringify({ header: { width: 128, depth: 3 }, param_count: 112643, payload_sha256: "f".repeat(64) });
};
workerApi.knit_drape_with_nedo = (raw, model, weights) => {
  forwardedRequest = JSON.parse(raw);
  forwardedModel = model;
  forwardedNedoWeights = weights;
  return JSON.stringify({ ok: true, result: drapeResult });
};
await loadedWorker.scope.self.onmessage({ data: { type: "nedoWeights", request: 990, bytes: new Uint8Array([70, 84, 88, 78]) } });
assert.equal(loadedWorker.messages.at(-1).type, "nedoWeights");
assert.equal(loadedWorker.messages.at(-1).summary.param_count, 112643);
await loadedWorker.scope.self.onmessage({ data: nedoDrapeWorkerReq });
assert.equal(loadedWorker.messages.at(-1).type, "result");
assert.equal(loadedWorker.messages.at(-1).kind, "drape");
assert.deepEqual(Array.from(forwardedNedoWeights), [70, 84, 88, 78]);
// Corrupt replacement clears prior weights rather than leaving stale bytes behind.
await loadedWorker.scope.self.onmessage({ data: { type: "nedoWeights", request: 992, bytes: new Uint8Array([0xFF, 0]) } });
assert.equal(loadedWorker.messages.at(-1).type, "error");
assert.equal(loadedWorker.messages.at(-1).kind, "nedoWeights");
await loadedWorker.scope.self.onmessage({ data: nedoDrapeWorkerReq });
assert.equal(loadedWorker.messages.at(-1).type, "error");
assert.match(loadedWorker.messages.at(-1).message, /Load a validated local \.ftxnedo/);
await loadedWorker.scope.self.onmessage({ data: shellExplicitReq });
assert.equal(forwardedShellExplicit, rawExplicitAnatomy, "worker must forward explicit anatomy source text verbatim");
assert.equal(loadedWorker.messages.at(-1).kind, "shell");
assert.equal(loadedWorker.messages.at(-1).result.shell_json, rawExtractedShell);
await loadedWorker.scope.self.onmessage({ data: shellAnnyReq });
assert.equal(forwardedShellAnny.acceptedReport, rawBodyFit, "worker must forward accepted body report text verbatim");
assert.deepEqual(Array.from(forwardedShellAnny.modelBytes), [9, 8, 7, 6]);
assert.equal(forwardedShellAnny.req.region, "left_sleeve");
assert.equal(forwardedShellAnny.req.skinning, "dqs");
assert.equal(loadedWorker.messages.at(-1).kind, "shell");
assert.equal(loadedWorker.messages.at(-1).result.shell_sha256, extractedShellSha);
workerApi.knit_export_json = () => JSON.stringify({ ok: false, refusal: {
  code: "unqualified_process", message: "Evidence mismatch", repairs: ["Select matching measured evidence"],
} });
await loadedWorker.scope.self.onmessage({ data: firstExport });
assert.equal(loadedWorker.messages.at(-1).type, "refusal");
assert.equal(loadedWorker.messages.at(-1).code, "unqualified_process");
assert.equal(loadedWorker.messages.at(-1).request, firstExport.request);
const missingExportWorker = await loadWorker({ ...workerApi, knit_export_json: undefined });
assert.equal(missingExportWorker.messages[0].type, "loadError", "old bundle without saved-document export must refuse readiness");
await missingExportWorker.scope.self.onmessage({ data: firstExport });
assert.equal(missingExportWorker.messages.at(-1).type, "error");
for (const binding of ["knit_inspect_json", "knit_shape_json", "knit_body_json", "knit_drape_json", "knit_shell_json", "knit_anny_shell_json", "dye_export_json", "dye_swatch_json"]) {
  const missing = await loadWorker({ ...workerApi, [binding]: undefined });
  assert.equal(missing.messages[0].type, "loadError", `old bundle without ${binding} must refuse readiness`);
}

}

checkBehavior().then(() => {
  console.log(`check_knit_web.cjs: OK (${new Set(idMatches).size} DOM bindings, schema fields, async VM behavioral checks, zero network calls, honesty badges verified)`);
}).catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
