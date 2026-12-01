// Guided BodyKnitInput authoring only. Measurements and qualification documents stay
// outside this builder; the shared Rust drafter owns sizing, machine and export gates.

export const BODY_KNIT_FIELDS = Object.freeze({
  common: Object.freeze([
    "garment", "machine", "use_priors", "name", "wearer_age_class", "cam_setting", "yarn_id",
  ]),
  gauge: Object.freeze([
    "wales_per_100mm", "courses_per_100mm", "needle_pitch_mm",
    "yarn_tex", "thickness_mm", "relaxed_after_wash",
  ]),
  pullover: Object.freeze([
    "chest_ease_mm", "neck_ease_mm", "upper_arm_ease_mm", "wrist_ease_mm",
    "yoke_depth_mm", "body_length_below_arm_mm", "sleeve_length_below_arm_mm",
    "hem_rib_courses", "collar_rib_courses", "cuff_rib_courses",
    "rib_kind", "back_neck_short_row_pairs",
    "body_carrier_id", "left_sleeve_carrier_id", "right_sleeve_carrier_id",
    "has_hood_or_neck_drawstring",
  ]),
  beanie: Object.freeze([
    "head_ease_mm", "body_height_mm", "crown_depth_mm", "brim_rib_courses", "rib_kind",
    "carrier_id",
  ]),
  trousers: Object.freeze([
    "waist_ease_mm", "hip_ease_mm", "thigh_ease_mm", "ankle_ease_mm",
    "leg_length_below_crotch_mm", "crotch_to_hip_mm", "hip_to_waist_mm",
    "cuff_rib_courses", "waist_rib_courses", "rib_kind", "left_leg_carrier", "right_leg_carrier",
  ]),
});

const MACHINES = new Set([
  "kniterate-7e", "kniterate", "brother-kh930-ayab", "brother-kh930", "kh930",
  "brother-kh270-ayab", "brother-kh270", "kh270", "generic-vbed-12e", "generic-slider-12e",
  "shima-seiki-12e-handoff", "shima-12e", "shima", "stoll-12e-handoff", "stoll-12e", "stoll",
  "hand-knit", "hand",
]);
const AGE_CLASSES = new Set(["infant_under3", "child3_to14", "adult"]);
const RIB_KINDS = new Set(["rib_1x1", "rib_2x2", "garter", "seed"]);
const DECIMAL = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?$/;
const label = key => key.replace(/_/g, " ");

function text(values, key) {
  const value = values[key];
  if (typeof value !== "string" || !value.trim()) {
    throw new Error("Supply " + label(key) + ".");
  }
  return value.trim();
}

function number(values, key, positive = false) {
  const raw = values[key];
  if ((typeof raw !== "number" && typeof raw !== "string") ||
      (typeof raw === "string" && !DECIMAL.test(raw.trim()))) {
    throw new Error("Supply a finite decimal number for " + label(key) + ".");
  }
  const value = Number(raw);
  if (!Number.isFinite(value)) throw new Error(label(key) + " must be finite.");
  if (positive && value <= 0) throw new Error(label(key) + " must be positive.");
  return value;
}

function boolean(values, key) {
  if (typeof values[key] !== "boolean") {
    throw new Error("Declare " + label(key) + " explicitly.");
  }
  return values[key];
}

function count(values, key) {
  const value = number(values, key);
  if (!Number.isInteger(value) || value < 0 || value > 4294967295) {
    throw new Error(label(key) + " must be a whole number from 0 to 4294967295.");
  }
  return value;
}

function carrier(values, key) {
  const value = text(values, key);
  if (!/^[!-~]+$/.test(value) || /[;,]/.test(value)) {
    throw new Error(label(key) + " must be one ASCII token without whitespace, commas or semicolons.");
  }
  return value;
}

function machine(values) {
  const id = text(values, "machine");
  if (MACHINES.has(id)) return id;
  // MachineProfile::parse_hand_knit_id accepts one optional decimal digit, 1..25 mm.
  const match = /^hand-knit-([1-9]\d?)(?:\.(\d))?mm$/.exec(id);
  if (match && Number(match[1]) * 10 + Number(match[2] || "0") <= 250) return id;
  throw new Error("Choose a supported knitting machine or hand-knit-<pitch>mm from 1.0 to 25.0 mm in 0.1 mm steps.");
}

/**
 * Build the strict native BodyKnitInput from flat control values.
 * Numeric inputs may be decimal text; policy flags must be booleans.
 * Blank optional yarn density and thickness remain unknown and are omitted.
 * Only the selected garment's fields are consumed; inactive controls do not enter its design.
 * This supplies no physical defaults, source measurements, qualifications or fit claims.
 */
export function buildBodyKnitInput(values) {
  if (!values || typeof values !== "object" || Array.isArray(values)) {
    throw new Error("Supply measured garment design controls.");
  }
  const garment = text(values, "garment");
  if (!["pullover", "beanie", "trousers"].includes(garment)) {
    throw new Error("Choose pullover, beanie or trousers.");
  }
  const wearerAgeClass = text(values, "wearer_age_class");
  if (!AGE_CLASSES.has(wearerAgeClass)) {
    throw new Error("Choose infant_under3, child3_to14 or adult for a wearable garment.");
  }
  const gauge = {};
  for (const key of ["wales_per_100mm", "courses_per_100mm", "needle_pitch_mm"]) {
    gauge[key] = number(values, key, true);
  }
  for (const key of ["yarn_tex", "thickness_mm"]) {
    const value = values[key];
    if (value == null || (typeof value === "string" && !value.trim())) continue;
    gauge[key] = number(values, key, true);
  }
  gauge.relaxed_after_wash = boolean(values, "relaxed_after_wash");
  const design = {
    name: text(values, "name"),
    wearer_age_class: wearerAgeClass,
    cam_setting: number(values, "cam_setting"),
    yarn_id: text(values, "yarn_id"),
  };
  const carriers = [];
  for (const key of BODY_KNIT_FIELDS[garment]) {
    if (key === "has_hood_or_neck_drawstring") {
      design[key] = boolean(values, key);
    } else if (key === "rib_kind") {
      const raw = values[key];
      if (raw == null || (typeof raw === "string" && !raw.trim())) continue;
      if (typeof raw !== "string" || !RIB_KINDS.has(raw.trim())) {
        throw new Error("Choose rib_1x1, rib_2x2, garter or seed for rib kind.");
      }
      if (raw.trim() !== "rib_1x1") design[key] = raw.trim();
    } else if (key === "back_neck_short_row_pairs") {
      const raw = values[key];
      if (raw == null || (typeof raw === "string" && !raw.trim())) continue;
      const pairs = count(values, key);
      if (pairs > 0) design[key] = pairs;
    } else if (key.includes("carrier")) {
      design[key] = carrier(values, key);
      carriers.push(design[key]);
    } else if (key.endsWith("_courses")) {
      design[key] = count(values, key);
    } else {
      design[key] = number(values, key, !key.endsWith("_ease_mm"));
    }
  }
  if (new Set(carriers).size !== carriers.length) {
    throw new Error("Each garment branch requires a distinct yarn carrier.");
  }
  return {
    garment,
    machine: machine(values),
    use_priors: boolean(values, "use_priors"),
    gauge,
    design,
  };
}
