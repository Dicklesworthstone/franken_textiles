// Share a shape's authored inputs. The engine still decides whether they can be
// knitted; a link never supplies a cached graph, machine approval or fit claim.

/** @typedef {[number, number]} ShapePoint */
/** @typedef {{wales_per_100mm:number, courses_per_100mm:number, needle_pitch_mm:number, yarn_tex:number, relaxed_after_wash:boolean}} ShapeGauge */
/** @typedef {{skein_length_m?:number, skein_weight_g?:number, waste_factor_pct?:number}} ShapeYarn */
/** @typedef {{id:string, handles:{key:string, min:ShapePoint, max:ShapePoint}[]}} ShapePreset */
/** @typedef {{kind:string, motif_rows:string[], trap_long_floats:boolean, start_course?:number, end_course?:number}} ShapeTexture */
/** @typedef {{v:1, preset:string, handles?:Record<string, ShapePoint>, outline?:ShapePoint[], gauge:ShapeGauge, yarn:ShapeYarn, texture?:ShapeTexture}} ShapeSession */

export const SHAPE_TEXTURE_KINDS = ["stockinette", "garter", "seed", "double_moss", "rib_1x1", "rib_2x2", "basketweave", "horizontal_stripes", "stranded_fair_isle"];

export const SHAPE_SESSION_PREFIX = "#kn-shape=";
export const MAX_SHAPE_SESSION_LENGTH = 24000;
const MAX_OUTLINE_POINTS = 2000;
const MAX_COORDINATE_MM = 10000;
const MAX_TEXTURE_COURSE = 4294967295;

/** @param {string} message @returns {never} */
function invalid(message) {
  throw new Error(`Shared shape: ${message}`);
}

/** @param {unknown} value @param {string} name @returns {Record<string, unknown>} */
function object(value, name) {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    invalid(`${name} must be an object.`);
  }
  const prototype = Object.getPrototypeOf(value);
  if (prototype !== Object.prototype && prototype !== null) {
    invalid(`${name} must contain plain data.`);
  }
  return /** @type {Record<string, unknown>} */ (value);
}

/** @param {Record<string, unknown>} value @param {string[]} required @param {string[]} optional @param {string} name */
function fields(value, required, optional, name) {
  for (const key of required) {
    if (!Object.hasOwn(value, key)) invalid(`${name} is missing ${key}.`);
  }
  for (const key of Object.keys(value)) {
    if (!required.includes(key) && !optional.includes(key)) {
      invalid(`${name} contains unsupported field ${key}.`);
    }
  }
}

/** @param {unknown} value @param {string} name @returns {number} */
function positive(value, name) {
  if (typeof value !== "number" || !Number.isFinite(value) || value <= 0) {
    invalid(`${name} must be a finite positive number.`);
  }
  return value;
}

/** @param {unknown} value @param {string} name @returns {number} */
function textureCourse(value, name) {
  if (typeof value !== "number" || !Number.isFinite(value) || !Number.isInteger(value) ||
      value < 1 || value > MAX_TEXTURE_COURSE) {
    invalid(`${name} must be a finite integer from 1 to ${MAX_TEXTURE_COURSE}.`);
  }
  return value;
}

/** @param {unknown} value @param {string} name @returns {ShapePoint} */
function point(value, name) {
  if (!Array.isArray(value) || value.length !== 2 ||
      typeof value[0] !== "number" || !Number.isFinite(value[0]) ||
      typeof value[1] !== "number" || !Number.isFinite(value[1])) {
    invalid(`${name} must be a finite coordinate pair.`);
  }
  return [value[0], value[1]];
}

/**
 * Validate and copy the exact authored state, using the page's preset definitions.
 * Geometry validity and machine feasibility remain the outline engine's work.
 * No defaults, coordinate rounding, gauge substitution or clamping is applied.
 *
 * @param {unknown} value
 * @param {readonly ShapePreset[]} presets
 * @returns {ShapeSession}
 */
export function validateShapeSession(value, presets) {
  const input = object(value, "state");
  if (input.v !== 1) invalid("unsupported version; this page understands version 1.");
  if (typeof input.preset !== "string") invalid("preset must be a name.");
  const free = input.preset === "free";
  fields(input, ["v", "preset", free ? "outline" : "handles", "gauge", "yarn"], ["texture"], "state");

  const rawGauge = object(input.gauge, "gauge");
  fields(rawGauge, ["wales_per_100mm", "courses_per_100mm", "needle_pitch_mm", "yarn_tex", "relaxed_after_wash"], [], "gauge");
  const gauge = {
    wales_per_100mm: positive(rawGauge.wales_per_100mm, "stitches per 10 cm"),
    courses_per_100mm: positive(rawGauge.courses_per_100mm, "rows per 10 cm"),
    needle_pitch_mm: positive(rawGauge.needle_pitch_mm, "needle pitch"),
    yarn_tex: positive(rawGauge.yarn_tex, "yarn tex"),
    relaxed_after_wash: rawGauge.relaxed_after_wash,
  };
  if (typeof gauge.relaxed_after_wash !== "boolean") invalid("washed gauge must be true or false.");

  const rawYarn = object(input.yarn, "yarn");
  fields(rawYarn, [], ["skein_length_m", "skein_weight_g", "waste_factor_pct"], "yarn");
  /** @type {ShapeYarn} */
  const yarn = {};
  const hasLength = Object.hasOwn(rawYarn, "skein_length_m");
  const hasWeight = Object.hasOwn(rawYarn, "skein_weight_g");
  if (hasLength !== hasWeight) invalid("yarn label requires both its length and weight.");
  if (hasLength) {
    yarn.skein_length_m = positive(rawYarn.skein_length_m, "skein length");
    yarn.skein_weight_g = positive(rawYarn.skein_weight_g, "skein weight");
    if (1000 * yarn.skein_weight_g / yarn.skein_length_m !== gauge.yarn_tex) {
      invalid("yarn tex differs from the stated skein weight and length.");
    }
  }
  if (Object.hasOwn(rawYarn, "waste_factor_pct")) {
    const waste = rawYarn.waste_factor_pct;
    if (typeof waste !== "number" || !Number.isFinite(waste) || waste < 0 || waste > 100) {
      invalid("yarn allowance must be between 0 and 100 percent.");
    }
    yarn.waste_factor_pct = waste;
  }

  /** @type {ShapeSession} */
  const state = { v: 1, preset: input.preset, gauge: /** @type {ShapeGauge} */ (gauge), yarn };
  if (Object.hasOwn(input, "texture")) {
    const texture = object(input.texture, "texture");
    fields(texture, ["kind", "motif_rows", "trap_long_floats"], ["start_course", "end_course"], "texture");
    if (typeof texture.kind !== "string" || !SHAPE_TEXTURE_KINDS.includes(texture.kind)) {
      invalid("texture kind is not supported by this studio.");
    }
    if (!Array.isArray(texture.motif_rows) || texture.motif_rows.length !== 8 ||
        Array.from(texture.motif_rows).some(row => typeof row !== "string" || !/^[.#]{8}$/.test(row))) {
      invalid("painted motif must contain eight rows of eight '.' or '#' cells.");
    }
    if (typeof texture.trap_long_floats !== "boolean") invalid("float trapping must be true or false.");
    state.texture = { kind: texture.kind, motif_rows: [...texture.motif_rows], trap_long_floats: texture.trap_long_floats };
    // Missing bounds retain the engine's defaults; present bounds are authored inputs, never inferred or clamped.
    if (Object.hasOwn(texture, "start_course")) {
      state.texture.start_course = textureCourse(texture.start_course, "texture start course");
    }
    if (Object.hasOwn(texture, "end_course")) {
      state.texture.end_course = textureCourse(texture.end_course, "texture end course");
    }
    if (state.texture.start_course !== undefined && state.texture.end_course !== undefined &&
        state.texture.start_course > state.texture.end_course) {
      invalid("texture start course must not exceed its end course.");
    }
  }
  if (free) {
    const raw = input.outline;
    if (!Array.isArray(raw) || raw.length < 3 || raw.length > MAX_OUTLINE_POINTS) {
      invalid(`drawing must contain 3 to ${MAX_OUTLINE_POINTS} points.`);
    }
    state.outline = [];
    for (let i = 0; i < raw.length; i++) {
      const p = point(raw[i], `drawing point ${i + 1}`);
      if (p.some(n => Math.abs(n) > MAX_COORDINATE_MM)) {
        invalid(`drawing coordinates must be within ${MAX_COORDINATE_MM} mm of the origin.`);
      }
      state.outline.push(p);
    }
  } else {
    const preset = presets.find(p => p.id === input.preset);
    if (!preset) invalid(`unknown preset ${input.preset}.`);
    const raw = object(input.handles, "handles");
    fields(raw, preset.handles.map(h => h.key), [], "handles");
    state.handles = Object.fromEntries(preset.handles.map(handle => {
      const p = point(raw[handle.key], `handle ${handle.key}`);
      if (p.some((n, axis) => n < handle.min[axis] || n > handle.max[axis])) {
        invalid(`handle ${handle.key} is outside this preset's declared range.`);
      }
      return [handle.key, p];
    }));
  }
  return state;
}

// JSON's ordinary numeric spelling round-trips finite doubles, except -0.
// Retain that coordinate too, without tagging or changing the payload schema.
/** @param {unknown} value @returns {string} */
function exactJson(value) {
  if (typeof value === "number") return Object.is(value, -0) ? "-0" : String(value);
  if (Array.isArray(value)) return `[${value.map(exactJson).join(",")}]`;
  if (value && typeof value === "object") {
    return `{${Object.entries(value).map(([key, child]) => `${JSON.stringify(key)}:${exactJson(child)}`).join(",")}}`;
  }
  return /** @type {string} */ (JSON.stringify(value));
}

/**
 * Return a URL fragment only; callers retain their own page's origin and path.
 * Refuse oversized drawings rather than simplifying their geometry silently.
 * @param {unknown} value
 * @param {readonly ShapePreset[]} presets
 * @returns {string}
 */
export function encodeShapeSession(value, presets) {
  const state = validateShapeSession(value, presets);
  const hash = SHAPE_SESSION_PREFIX + encodeURIComponent(exactJson(state));
  if (hash.length > MAX_SHAPE_SESSION_LENGTH) {
    invalid(`link exceeds ${MAX_SHAPE_SESSION_LENGTH} characters; simplify the drawing before sharing.`);
  }
  return hash;
}

/**
 * An ordinary anchor (including #kn-shape) has no saved state. Malformed shared
 * state throws a message the UI must show, rather than selecting another shape.
 * @param {string} hash
 * @param {readonly ShapePreset[]} presets
 * @returns {ShapeSession | null}
 */
export function decodeShapeSession(hash, presets) {
  if (!hash.startsWith(SHAPE_SESSION_PREFIX)) return null;
  if (hash.length > MAX_SHAPE_SESSION_LENGTH) invalid("link is too long to open.");
  let value;
  try {
    value = JSON.parse(decodeURIComponent(hash.slice(SHAPE_SESSION_PREFIX.length)));
  } catch {
    invalid("link is incomplete or corrupt; copy the complete shape link again.");
  }
  return validateShapeSession(value, presets);
}
