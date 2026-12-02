import assert from "node:assert/strict";
import test from "node:test";
import {
  decodeShapeSession, encodeShapeSession, validateShapeSession,
  MAX_SHAPE_SESSION_LENGTH, SHAPE_SESSION_PREFIX,
} from "../components/knit/shapeSession.mjs";

// Independent ranges model the production Preset contract. The caller supplies
// actual PRESETS, so this module never maintains a second geometry catalog.
const presets = [{ id: "panel", handles: [
  { key: "hem", min: [20, 0], max: [240, 0] },
  { key: "neck", min: [0, 100], max: [120, 500] },
] }];
const gauge = { wales_per_100mm: 22, courses_per_100mm: 30,
  needle_pitch_mm: 25.4 / 7, yarn_tex: 200, relaxed_after_wash: false };
const yarn = { skein_length_m: 250, skein_weight_g: 50, waste_factor_pct: 10 };
const panel = () => ({ v: 1, preset: "panel", handles: { hem: [125, 0], neck: [55, 310] }, gauge: { ...gauge }, yarn: { ...yarn } });
const drawing = () => ({ v: 1, preset: "free", outline: [[-0, -15.25], [100.125, 5], [14.7, 2000]], gauge: { ...gauge }, yarn: { ...yarn } });
const uncheckedHash = value => SHAPE_SESSION_PREFIX + encodeURIComponent(JSON.stringify(value));

test("preset handles, full gauge and yarn label round-trip exactly and independently", () => {
  const original = panel();
  original.gauge.wales_per_100mm = 27.125;
  original.gauge.relaxed_after_wash = true;
  const hash = encodeShapeSession(original, presets);
  assert.ok(hash.startsWith("#kn-shape="));
  assert.ok(hash.length < MAX_SHAPE_SESSION_LENGTH);
  const reopened = decodeShapeSession(hash, presets);
  assert.deepEqual(reopened, original);
  assert.equal(encodeShapeSession(reopened, presets), hash);
  reopened.handles.hem[0] = 99;
  reopened.gauge.wales_per_100mm = 10;
  assert.equal(original.handles.hem[0], 125);
  assert.equal(original.gauge.wales_per_100mm, 27.125);
});

test("free drawings retain every coordinate, orientation and signed zero", () => {
  const original = drawing();
  assert.deepEqual(decodeShapeSession(encodeShapeSession(original, presets), presets), original);
  assert.ok(Object.is(decodeShapeSession(encodeShapeSession(original, presets), presets).outline[0][0], -0));
});

test("all supplied preset definitions and their exact endpoint ranges are authoritative", () => {
  const definitions = [
    ...presets,
    { id: "other", handles: [{ key: "tip", min: [-10, 0], max: [10, 100] }] },
  ];
  for (const definition of definitions) {
    for (const bound of ["min", "max"]) {
      const state = { ...panel(), preset: definition.id,
        handles: Object.fromEntries(definition.handles.map(h => [h.key, [...h[bound]]])) };
      assert.deepEqual(decodeShapeSession(encodeShapeSession(state, definitions), definitions), state);
    }
  }
  const missing = panel(); delete missing.handles.neck;
  const extra = panel(); extra.handles.extra = [0, 0];
  const outside = panel(); outside.handles.hem[0] = 241;
  const unknown = { ...panel(), preset: "missing" };
  for (const state of [missing, extra, outside, unknown]) {
    assert.throws(() => encodeShapeSession(state, definitions), /Shared shape:/);
    assert.throws(() => decodeShapeSession(uncheckedHash(state), definitions), /Shared shape:/);
  }
});

test("ordinary anchors are preserved and corrupt shared states never fall back", () => {
  for (const hash of ["", "#kn-shape", "#kn-machines", "#other=anything"]) {
    assert.equal(decodeShapeSession(hash, presets), null);
  }
  for (const hash of ["#kn-shape=", "#kn-shape=%", "#kn-shape=%FF", "#kn-shape=%7B", "#kn-shape=null"]) {
    assert.throws(() => decodeShapeSession(hash, presets), /Shared shape:/);
  }
  for (const value of [{ ...panel(), v: 2 }, { ...panel(), v: "1" }, { ...panel(), cached_result: {} }, { ...drawing(), handles: {} }, { ...panel(), outline: drawing().outline }]) {
    assert.throws(() => decodeShapeSession(uncheckedHash(value), presets), /Shared shape:/);
  }
});

test("gauges and paired yarn labels refuse invalid or contradictory numbers without clamping", () => {
  for (const key of ["wales_per_100mm", "courses_per_100mm", "needle_pitch_mm", "yarn_tex"]) {
    for (const bad of [0, -1, Infinity, NaN, "22", null]) {
      const state = panel(); state.gauge[key] = bad;
      assert.throws(() => encodeShapeSession(state, presets), /finite positive/);
    }
  }
  const washed = panel(); washed.gauge.relaxed_after_wash = "false";
  assert.throws(() => encodeShapeSession(washed, presets), /true or false/);
  for (const key of ["skein_length_m", "skein_weight_g"]) {
    const absent = panel(); delete absent.yarn[key];
    assert.throws(() => encodeShapeSession(absent, presets), /both/);
    for (const bad of [0, -2, NaN, Infinity]) {
      const state = panel(); state.yarn[key] = bad;
      assert.throws(() => encodeShapeSession(state, presets), /positive/);
    }
  }
  for (const bad of [-1, 101, NaN, Infinity, "10"]) {
    const state = panel(); state.yarn.waste_factor_pct = bad;
    assert.throws(() => encodeShapeSession(state, presets), /between 0 and 100/);
  }
  const contradictory = panel(); contradictory.gauge.yarn_tex = 199;
  assert.throws(() => encodeShapeSession(contradictory, presets), /differs/);
  const noLabel = panel(); noLabel.yarn = {};
  assert.deepEqual(decodeShapeSession(encodeShapeSession(noLabel, presets), presets), noLabel);
});

test("finite drawing coordinates and both point and encoded-length budgets are enforced", () => {
  for (const points of [[], [[1, 2], [3, 4]], [[0, 0], [1, Infinity], [2, 3]], [[0, 0], [1, 2, 3], [2, 3]], [[0, 0], [10001, 0], [2, 3]], new Array(3), Array.from({ length: 2001 }, () => [0, 0])]) {
    assert.throws(() => encodeShapeSession({ ...drawing(), outline: points }, presets), /Shared shape:/);
  }
  const boundaries = { ...drawing(), outline: [[-10000, -10000], [10000, -10000], [0, 10000]] };
  assert.deepEqual(decodeShapeSession(encodeShapeSession(boundaries, presets), presets), boundaries);
  const tooLong = { ...drawing(), outline: Array.from({ length: 2000 }, (_, i) => [i / 7, (i + 1) / 11]) };
  assert.throws(() => encodeShapeSession(tooLong, presets), /link exceeds/);
  assert.throws(() => decodeShapeSession(SHAPE_SESSION_PREFIX + "x".repeat(MAX_SHAPE_SESSION_LENGTH), presets), /too long/);
});

test("validation copies geometry and rejects unknown nested fields", () => {
  const source = drawing(), copy = validateShapeSession(source, presets);
  copy.outline[1][0] = 0;
  assert.equal(source.outline[1][0], 100.125);
  const extraGauge = panel(); extraGauge.gauge.unrecognized = 1;
  const extraYarn = panel(); extraYarn.yarn.material = "unknown";
  assert.throws(() => encodeShapeSession(extraGauge, presets), /unsupported field/);
  assert.throws(() => encodeShapeSession(extraYarn, presets), /unsupported field/);
});


test("painted motifs round-trip independently and malformed texture state never silently changes", () => {
  const source = { ...panel(), texture: { kind: "stranded_fair_isle",
    motif_rows: Array.from({ length: 8 }, (_, i) => i % 2 ? "#.#.#.#." : ".#.#.#.#"), trap_long_floats: true } };
  const copy = decodeShapeSession(encodeShapeSession(source, presets), presets);
  assert.deepEqual(copy, source);
  copy.texture.motif_rows[0] = "........";
  assert.equal(source.texture.motif_rows[0], ".#.#.#.#");
  for (const texture of [null, { ...source.texture, kind: "magic" }, { ...source.texture, motif_rows: ["#"] },
    { ...source.texture, motif_rows: Array(8).fill("abcdefgh") }, { ...source.texture, motif_rows: new Array(8) },
    { ...source.texture, trap_long_floats: "true" }, { ...source.texture, cached_pattern: {} }]) {
    assert.throws(() => encodeShapeSession({ ...source, texture }, presets), /Shared shape:/);
  }
});

test("two-row stripe selection survives sharing without discarding a saved motif", () => {
  const source = { ...drawing(), texture: { kind: "horizontal_stripes",
    motif_rows: Array(8).fill(".#.#.#.#"), trap_long_floats: true } };
  const copy = decodeShapeSession(encodeShapeSession(source, presets), presets);
  assert.deepEqual(copy, source);
  copy.texture.motif_rows[0] = "........";
  assert.equal(source.texture.motif_rows[0], ".#.#.#.#");
});

test("texture course ranges round-trip exactly and copy independently without inserting defaults", () => {
  for (const range of [{}, { start_course: 1 }, { end_course: 4294967295 },
    { start_course: 11, end_course: 25 }, { start_course: 1, end_course: 1 },
    { start_course: 4294967295, end_course: 4294967295 }]) {
    const source = { ...drawing(), texture: { kind: "horizontal_stripes",
      motif_rows: Array(8).fill(".#.#.#.#"), trap_long_floats: true, ...range } };
    const hash = encodeShapeSession(source, presets);
    const reopened = decodeShapeSession(hash, presets);
    assert.deepEqual(reopened, source);
    assert.equal(encodeShapeSession(reopened, presets), hash);
    for (const key of ["start_course", "end_course"]) {
      assert.equal(Object.hasOwn(reopened.texture, key), Object.hasOwn(range, key));
    }
    const copy = validateShapeSession(source, presets);
    assert.notEqual(copy.texture, source.texture);
    copy.texture.start_course = 2;
    copy.texture.end_course = 3;
    copy.texture.motif_rows[0] = "........";
    assert.equal(source.texture.start_course, range.start_course);
    assert.equal(source.texture.end_course, range.end_course);
    assert.equal(source.texture.motif_rows[0], ".#.#.#.#");
  }
});

test("legacy texture links retain their exact payload when no course range was authored", () => {
  // This is the pre-range encoder's canonical field order, retained as an independent legacy payload.
  const legacy = { v: 1, preset: "panel", gauge: { ...gauge }, yarn: { ...yarn },
    texture: { kind: "seed", motif_rows: Array(8).fill("........"), trap_long_floats: false },
    handles: { hem: [125, 0], neck: [55, 310] } };
  const hash = uncheckedHash(legacy);
  const reopened = decodeShapeSession(hash, presets);
  assert.deepEqual(reopened, legacy);
  assert.equal(encodeShapeSession(reopened, presets), hash);
  assert.equal(Object.hasOwn(reopened.texture, "start_course"), false);
  assert.equal(Object.hasOwn(reopened.texture, "end_course"), false);
});

test("invalid texture course bounds and reversed ranges refuse without coercion or clamping", () => {
  const texture = { kind: "horizontal_stripes", motif_rows: Array(8).fill("........"), trap_long_floats: true };
  for (const key of ["start_course", "end_course"]) {
    for (const value of [0, -0, -1, 1.5, 4294967296, Infinity, -Infinity, NaN, "12", null, undefined, {}, []]) {
      const source = { ...panel(), texture: { ...texture, [key]: value } };
      assert.throws(() => encodeShapeSession(source, presets), /finite integer from 1 to 4294967295/);
      if (value !== undefined) {
        // JSON encodes non-finite numbers as null, which must also remain invalid when opening a link.
        assert.throws(() => decodeShapeSession(uncheckedHash(source), presets), /finite integer from 1 to 4294967295/);
      }
      assert.equal(source.texture[key], value);
    }
  }
  const reversed = { ...panel(), texture: { ...texture, start_course: 25, end_course: 24 } };
  assert.throws(() => encodeShapeSession(reversed, presets), /start course must not exceed/);
  assert.throws(() => decodeShapeSession(uncheckedHash(reversed), presets), /start course must not exceed/);
  const unknown = { ...panel(), texture: { ...texture, course_start: 12 } };
  assert.throws(() => encodeShapeSession(unknown, presets), /unsupported field course_start/);
  assert.throws(() => decodeShapeSession(uncheckedHash(unknown), presets), /unsupported field course_start/);
});
