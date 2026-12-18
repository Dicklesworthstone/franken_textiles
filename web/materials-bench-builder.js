// Native bench code owns the protocol, reduction, uncertainty and CHECK admission.
export const MAX_BENCH_OBSERVATION_BYTES = 4 * 1024 * 1024;
export const KIT_FIELDS = ["Material", "Name", "Form", "Lot", "Supplier", "Date", "Construction", "Finish",
  "Surface", "Width", "Gauge", "Repeats", "Partner"];

export function buildBenchKitRequest(fields) {
  const read = (key, label) => {
    const value = fields[key].trim();
    if (!value || value.length > 2048) throw Error(`Supply the ${label} (at most 2048 characters).`);
    return value;
  };
  const request = {
    material_id: read("Material", "material ID"), name: read("Name", "material name"),
    form: read("Form", "sheet form"), lot_id: read("Lot", "lot ID"), supplier_id: read("Supplier", "supplier ID"),
    test_date: read("Date", "planned test date"), body_counterface: read("Surface", "body or form surface"),
    structure: {}, include_bias_45: true,
  };
  for (const key of ["Construction", "Finish"]) {
    if (fields[key].trim()) request.structure[key.toLowerCase()] = read(key, key.toLowerCase());
  }
  if (fields.Partner?.trim()) {
    request.unlike_counterface = read("Partner", "partner material ID");
    if (request.unlike_counterface === request.material_id) throw Error("Use self-friction for the same material.");
  }
  // Omit blank settings so both Rust entry points use the same defaults.
  for (const [key, property, label] of [["Width", "strip_width_mm", "strip width"],
    ["Gauge", "strip_gauge_mm", "free gauge"], ["Repeats", "min_repeats", "FIT repeat count"]]) {
    if (fields[key].trim()) request[property] = number(fields[key], label, true, true);
  }
  if (request.min_repeats !== undefined && !Number.isSafeInteger(request.min_repeats)) {
    throw Error("Use a whole number of FIT repeats.");
  }
  return JSON.stringify(request, null, 2) + "\n";
}

export const BENCH_FIELDS = [
  ["Humidity", "conditioning.relative_humidity_pct", "number", "relative humidity", 10, 95],
  ["Temperature", "conditioning.temperature_c", "number", "conditioning temperature", 5, 45],
  ["Hours", "conditioning.conditioning_hours", "positive", "conditioning duration"],
  ["Lot", "conditioning.lot_id", "text", "actual specimen lot"],
  ["Supplier", "conditioning.supplier_id", "text", "actual specimen supplier/source"],
  ["Date", "conditioning.test_date", "date", "observation date"],
  ["OperatorSigma", "conditioning.operator_uncertainty_rel", "positive", "relative operator uncertainty"],
  ["MassSigma", "mass.instrument_sigma", "positive", "mass instrument uncertainty"],
  ["MassLimit", "mass.max_check_rel_residual", "positive", "mass CHECK limit"],
  ["MassFit", "mass.fit_values", "fit", "mass FIT readings"],
  ["MassCheck", "mass.check_values", "check", "mass CHECK readings"],
  ["Plies", "thickness.plies", "integer", "stack ply count"],
  ["ThicknessSigma", "thickness.instrument_sigma", "positive", "stack-height uncertainty"],
  ["ThicknessLimit", "thickness.max_check_rel_residual", "positive", "thickness CHECK limit"],
  ["ThicknessFit", "thickness.fit_stack_values", "fit", "stack-height FIT readings"],
  ["ThicknessCheck", "thickness.check_stack_values", "check", "stack-height CHECK readings"],
  ["BendingAngle", "bending.incline_angle_deg", "number", "cantilever incline angle", 30, 60],
  ["BendingSigma", "bending.instrument_sigma", "positive", "overhang uncertainty"],
  ["BendingLimit", "bending.max_check_rel_residual", "positive", "bending CHECK limit"],
  ["BendingRows", "bending.samples", "bending", "cantilever observations"],
  ["BodyCounterface", "friction_skin.counterface", "text", "body/form counterface"],
  ["BodySigma", "friction_skin.instrument_sigma", "positive", "body/form angle uncertainty"],
  ["BodyLimit", "friction_skin.max_check_abs_mu", "positive", "body/form friction CHECK limit"],
  ["BodyFit", "friction_skin.fit_angles", "fit", "body/form FIT angles"],
  ["BodyCheck", "friction_skin.check_angles", "check", "body/form CHECK angles"],
  ["SelfCounterface", "friction_self.counterface", "text", "self-friction counterface"],
  ["SelfSigma", "friction_self.instrument_sigma", "positive", "self-friction angle uncertainty"],
  ["SelfLimit", "friction_self.max_check_abs_mu", "positive", "self-friction CHECK limit"],
  ["SelfFit", "friction_self.fit_angles", "fit", "self-friction FIT angles"],
  ["SelfCheck", "friction_self.check_angles", "check", "self-friction CHECK angles"],
  ["PairSurface", "unlike_friction.0.series.counterface", "text", "tested faces and direction"],
  ["PairSigma", "unlike_friction.0.series.instrument_sigma", "positive", "partner angle uncertainty"],
  ["PairLimit", "unlike_friction.0.series.max_check_abs_mu", "positive", "partner CHECK limit"],
  ["PairFit", "unlike_friction.0.series.fit_angles", "fit", "partner FIT angles"],
  ["PairCheck", "unlike_friction.0.series.check_angles", "check", "partner CHECK angles"],
  ["StripForceSigma", "membrane_strips.force_sigma_n", "positive", "strip-force uncertainty"],
  ["StripLengthSigma", "membrane_strips.length_sigma", "positive", "strip-length uncertainty"],
  ["StripLimit", "membrane_strips.max_check_rel_residual", "positive", "strip CHECK limit"],
  ["StripRows", "membrane_strips.strips", "strips", "directional strip observations"],
];
const clone = value => JSON.parse(JSON.stringify(value));
const get = (value, path) => path.split(".").reduce((v, key) => v?.[key], value);
function set(value, path, next) {
  const keys = path.split("."), key = keys.pop();
  keys.reduce((v, k) => v[k], value)[key] = next;
}
function object(value, label) {
  if (!value || typeof value !== "object" || Array.isArray(value)) throw Error(`Supply the ${label} object.`);
}
function number(raw, label, complete, positive = false) {
  const value = String(raw ?? "").trim();
  if (!value && !complete) return null;
  if (!/^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(value) || !Number.isFinite(Number(value)) ||
      (positive && Number(value) <= 0)) throw Error(`Supply a finite ${positive ? "positive " : ""}${label}.`);
  return Number(value);
}
function table(raw, columns, label) {
  const lines = String(raw).split(/\r?\n/).filter(line => line.trim());
  if (lines.length > 4096) throw Error(`${label} is limited to 4096 rows.`);
  return lines.map((line, i) => {
    const row = line.split(/\t|,/).map(cell => cell.trim());
    if (!columns.includes(row.length)) throw Error(`${label}, row ${i + 1}: use ${columns.join(" or ")} comma/tab-separated columns.`);
    return row;
  });
}
function identity(value, label) {
  if (!value || value.length > 2048 || /[\r\n\t,]/.test(value)) throw Error(`Supply ${label} without commas, tabs or newlines.`);
  return value;
}
function partition(value) {
  const part = value.toLowerCase();
  if (!["fit", "check"].includes(part)) throw Error("Assign each sample explicitly to FIT or CHECK.");
  return part;
}
function direction(value) {
  const angle = number(value, "sample direction", true);
  if (![0, 45, 90].includes(angle)) throw Error("Sample direction must be 0, 45 or 90 degrees.");
  return angle;
}
function readings(raw, kind, label, complete) {
  const tokens = String(raw).trim() ? String(raw).trim().split(/[\s,]+/) : [];
  if (tokens.length > 512 || (complete && tokens.length < (kind === "fit" ? 3 : 1))) {
    throw Error(`${label} requires ${kind === "fit" ? "3" : "1"}–512 independent readings.`);
  }
  return tokens.map(token => number(token, label, true, true));
}
// Keep the original instrument strings with the observation file. Both native
// consumers already take independent arrays in the specimen's areal mass unit.
const MASS_NOTE = "scale_id_role_width_mm_length_mm_mass_g";
export function benchScaleReadings(raw, unit, complete = false) {
  const factor = unit === "g/m2" ? 1e6 : unit === "kg/m2" ? 1e3 : null;
  if (!factor) throw Error("Use g/m2 or kg/m2 for areal mass.");
  const ids = new Set(), fit_values = [], check_values = [];
  const samples = table(raw, [5], "Weighed squares").map(([id, role, w, h, g]) => {
    identity(id, "a square ID");
    if (ids.has(id)) throw Error("Each mass square needs a unique ID across FIT and CHECK.");
    ids.add(id);
    const part = partition(role);
    if (/_(FIT|CHECK)$/i.test(id) && !id.toLowerCase().endsWith("_" + part)) {
      throw Error("Keep the FIT or CHECK assignment printed on each square.");
    }
    const width = number(w, id + " width in mm", complete, true);
    const length = number(h, id + " length in mm", complete, true);
    const grams = number(g, id + " net mass in grams", complete, true);
    const value = [width, length, grams].includes(null) ? null : grams * factor / (width * length);
    if (value !== null && (!Number.isFinite(value) || value <= 0)) throw Error("Check the dimensions and mass of " + id + ".");
    (part === "fit" ? fit_values : check_values).push(value);
    return {id, part, value};
  });
  if (fit_values.length > 512 || check_values.length > 512 ||
      (complete && (fit_values.length < 3 || check_values.length < 1))) {
    throw Error("Weigh 3–512 FIT squares and 1–512 independent CHECK squares.");
  }
  return {samples, fit_values, check_values};
}
function bending(raw, complete) {
  const ids = new Set();
  const samples = table(raw, [4], "Cantilever table").map(([id, angle, overhang, part]) => {
    identity(id, "a cantilever sample ID");
    if (ids.has(id)) throw Error("Cantilever sample IDs must be unique."); ids.add(id);
    return { id, direction_deg: direction(angle), overhang: number(overhang, "overhang", complete, true), partition: partition(part) };
  });
  if (complete && (!samples.some(s => s.partition === "check") ||
      samples.filter(s => s.partition === "fit").length < 3 ||
      ![0, 90].every(angle => samples.some(s => s.partition === "fit" && s.direction_deg === angle)))) {
    throw Error("Supply at least three cantilever FIT observations covering 0° and 90°, plus an independent CHECK.");
  }
  return samples;
}
function strips(raw, complete) {
  const records = new Map();
  for (const [id, angle, width, gauge, part, load, extension, midWidth] of table(raw, [7, 8], "Strip table")) {
    identity(id, "a strip ID");
    const record = { id, orientation_deg: direction(angle), width: number(width, "strip width", complete, true),
      gauge: number(gauge, "strip gauge length", complete, true), partition: partition(part) };
    const previous = records.get(id);
    if (previous && Object.keys(record).some(key => record[key] !== previous[key])) {
      throw Error(`Strip ${id}: every station must retain the same direction, dimensions and FIT/CHECK role.`);
    }
    if (!previous) records.set(id, { ...record, stations: [] });
    const station = { load_n: number(load, "strip load in newtons", complete, true),
      extension: number(extension, "strip extension", complete, true) };
    if (midWidth?.trim()) station.mid_width_after = number(midWidth, "measured mid-gauge width", true, true);
    records.get(id).stations.push(station);
  }
  const result = [...records.values()];
  if (complete && (![0, 45, 90].every(angle => result.some(s => s.partition === "fit" && s.orientation_deg === angle)) ||
      !result.some(s => s.partition === "check") ||
      !result.some(s => s.partition === "fit" && s.orientation_deg !== 45 && s.stations.some(x => x.mid_width_after != null)))) {
    throw Error("Supply 0°, 90° and 45° FIT strips, an independent CHECK strip, and measured width on an axial FIT station.");
  }
  return result;
}
function display(value, kind) {
  if (value == null) return "";
  if (kind === "fit" || kind === "check") return value.map(v => v ?? "").join(", ");
  if (kind === "bending") return value.map(s => [s.id, s.direction_deg, s.overhang, s.partition].join(", ")).join("\n");
  if (kind === "strips") return value.flatMap(s => s.stations.map(st =>
    [s.id, s.orientation_deg, s.width, s.gauge, s.partition, st.load_n, st.extension, st.mid_width_after ?? ""].join(", "))).join("\n");
  return String(value);
}

// An ID alone cannot identify the tested revision. Older files and multi-pair
// acquisitions remain intact and never acquire a snapshot by name matching.
function recordedPartner(doc) {
  const digest = doc.conditioning.notes?.bench_partner_sha256;
  if (digest === undefined) return null;
  const pair = doc.unlike_friction?.[0], series = pair?.series;
  if (doc.unlike_friction?.length !== 1 || typeof digest !== "string" || !/^[0-9a-f]{64}$/.test(digest) ||
      typeof pair?.partner_material_id !== "string" || !pair.partner_material_id.trim() ||
      pair.partner_material_id === doc.material_id || series?.angle_unit !== "deg" ||
      series.evidence !== "measured" || !Array.isArray(series.fit_angles) || !Array.isArray(series.check_angles)) {
    throw Error("The recorded partner must identify one distinct frozen sheet and one slip series in degrees.");
  }
  return {id:pair.partner_material_id, digest};
}

export function attachBenchPartner(source, selectionJson) {
  const doc = source.document, partner = JSON.parse(selectionJson);
  const {id, expected_sha256:digest, record} = partner;
  if (typeof id !== "string" || !id.trim() || id === doc.material_id || record?.id !== id ||
      typeof digest !== "string" || !/^[0-9a-f]{64}$/.test(digest) ||
      !["sheet","woven","knit","hide","nonwoven","laminate"].includes(record.form)) {
    throw Error("Inspect a different sheet material with a frozen revision first.");
  }
  if (record.structure?.specimen_origin === "synthetic_lab_test_only" && doc.synthetic_lab_only !== true) {
    throw Error("A synthetic partner requires a synthetic practice record. Keep real measurements separate.");
  }
  const planned = doc.conditioning.notes?.bench_planned_partner;
  if (planned && planned !== id) throw Error("Inspect the partner named on the worksheet.");
  if (source.partner) {
    if (source.partner.id !== id || source.partner.digest !== digest) throw Error("This record already names a different partner revision.");
  } else {
    if (doc.unlike_friction?.length) throw Error("Keep existing partner observations in their original file.");
    doc.conditioning.notes ??= {};
    object(doc.conditioning.notes, "conditioning notes");
    doc.conditioning.notes.bench_partner_sha256 = digest;
    doc.unlike_friction = [{partner_material_id:id, series:{counterface:"", angle_unit:"deg", evidence:"measured",
      instrument_sigma:null, fit_angles:[], check_angles:[], max_check_abs_mu:null}}];
  }
  source.partner = {id, digest, selectionJson, added:!source.partner};
}

export function detachBlankPartner(source, fields) {
  if (!source.partner?.added || BENCH_FIELDS.some(([key]) => key.startsWith("Pair") && fields[key].trim())) {
    throw Error("Only a newly attached partner with empty readings can be detached.");
  }
  delete source.document.conditioning.notes.bench_partner_sha256;
  source.document.unlike_friction = [];
  source.partner = null;
}

export function openBenchObservations(raw, mode = "template") {
  if (typeof raw !== "string" || new TextEncoder().encode(raw).byteLength > MAX_BENCH_OBSERVATION_BYTES) {
    throw Error("Bench observations are limited to 4 MiB of UTF-8 JSON.");
  }
  if (!["template", "specimen", "observations"].includes(mode)) throw Error("Choose a blank template or recorded observations.");
  const doc = JSON.parse(raw); object(doc, "bench observations");
  if (doc.schema !== "ftx-bench-observations/1") throw Error("Choose an ftx-bench-observations/1 template or observation file.");
  for (const key of ["material_id", "name", "form"]) if (typeof doc[key] !== "string" || !doc[key].trim()) throw Error(`Missing specimen ${key}.`);
  for (const group of ["conditioning", "mass", "thickness", "bending", "friction_skin", "friction_self", "membrane_strips"]) object(doc[group], group);
  for (const group of ["mass", "thickness", "bending", "friction_skin", "friction_self", "membrane_strips"]) {
    if (!["measured", "published", "estimate"].includes(doc[group].evidence)) throw Error(`Unsupported ${group} evidence class; use the original file workflow.`);
  }
  for (const [path, allowed] of [["mass.unit", ["g/m2", "kg/m2"]], ["thickness.unit", ["mm", "m"]],
    ["bending.overhang_unit", ["mm", "m"]], ["friction_skin.angle_unit", ["deg", "rad"]],
    ["friction_self.angle_unit", ["deg", "rad"]], ["membrane_strips.length_unit", ["mm", "m"]]]) {
    if (!allowed.includes(get(doc, path))) throw Error(`Unsupported ${path}; use explicit supported units or the original file workflow.`);
  }
  if (doc.thickness.acquisition_mode !== "unloaded_stack_caliper") throw Error("The guided recorder requires unloaded stack-caliper thickness.");
  if (doc.unlike_friction !== undefined && !Array.isArray(doc.unlike_friction)) throw Error("Unlike-material friction must be an array.");
  const blank = mode !== "observations";
  if (blank && doc.unlike_friction?.length) throw Error("Use recorded-observation mode to retain existing unlike-material friction, or the advanced file workflow to author it.");
  const document = clone(doc), fields = {};
  const partner = blank ? null : recordedPartner(document);
  for (const [key, path, kind] of BENCH_FIELDS) {
    if (key.startsWith("Pair") && !partner) { fields[key] = ""; continue; }
    // A locally planned specimen can carry its identity, never a planned date or instrument settings.
    const keepIdentity = mode === "specimen" && ["Lot", "Supplier", "BodyCounterface", "SelfCounterface"].includes(key);
    if (blank && !keepIdentity) set(document, path, ["fit", "check", "bending", "strips"].includes(kind) ? [] : ["text", "date"].includes(kind) ? "" : null);
    const value = get(document, path);
    if (["fit", "check", "bending", "strips"].includes(kind) && !Array.isArray(value)) throw Error(`Missing ${path} array.`);
    fields[key] = display(value, kind);
  }
  if (blank) document.conditioning.notes = {};
  fields.MassRows = document.conditioning.notes?.[MASS_NOTE] ?? "";
  if (Object.hasOwn(document.conditioning.notes ?? {}, MASS_NOTE)) {
    if (typeof fields.MassRows !== "string" || !fields.MassRows.trim()) throw Error("Missing weighed square readings.");
    const scale = benchScaleReadings(fields.MassRows, document.mass.unit);
    for (const key of ["fit_values", "check_values"]) {
      if (JSON.stringify(document.mass[key]) !== JSON.stringify(scale[key])) {
        throw Error("Recorded weights and areal mass disagree. Check the source file and units before reopening.");
      }
    }
    fields.MassFit = fields.MassCheck = "";
  }
  return { raw, document, fields, partner };
}
export function buildBenchObservations(source, fields, { complete = true, confirmed = false } = {}) {
  if (!source?.document) throw Error("Load an observation template first.");
  if (complete && !confirmed) throw Error("Confirm that these are recorded observations and that stack thickness was measured unloaded.");
  const doc = clone(source.document);
  const rawMass = fields.MassRows ?? "", weighed = !!rawMass.trim();
  if (weighed) {
    if (fields.MassFit?.trim() || fields.MassCheck?.trim()) throw Error("Use either weighed squares or direct areal readings.");
    const {fit_values, check_values} = benchScaleReadings(rawMass, doc.mass.unit, complete);
    doc.mass.fit_values = fit_values;
    doc.mass.check_values = check_values;
    doc.conditioning.notes ??= {};
    object(doc.conditioning.notes, "conditioning notes");
    doc.conditioning.notes[MASS_NOTE] = rawMass;
  } else if (source.fields.MassRows) {
    delete doc.conditioning.notes[MASS_NOTE];
  }
  for (const [key, path, kind, label, min, max] of BENCH_FIELDS) {
    if (key.startsWith("Pair") && !source.partner) continue;
    const massList = key === "MassFit" || key === "MassCheck";
    if (weighed && massList) continue;
    const raw = String(fields[key] ?? ""), trimmed = raw.trim(); let value;
    if (kind === "fit" || kind === "check") value = readings(raw, kind, label, complete);
    else if (kind === "bending") value = bending(raw, complete);
    else if (kind === "strips") value = strips(raw, complete);
    else if (kind === "text" || kind === "date") {
      if ((complete && !trimmed) || raw.length > 2048) throw Error(`Supply ${label} (at most 2048 characters).`);
      if (trimmed && kind === "date") {
        const date = new Date(trimmed + "T00:00:00Z");
        if (!/^\d{4}-\d{2}-\d{2}$/.test(trimmed) || !Number.isFinite(date.getTime()) || date.toISOString().slice(0, 10) !== trimmed) throw Error("Supply a real calendar observation date, YYYY-MM-DD.");
      }
      value = trimmed;
    } else {
      value = number(raw, label, complete, kind === "positive" || kind === "integer");
      if (value !== null && ((min !== undefined && value < min) || (max !== undefined && value > max) ||
          (kind === "integer" && !Number.isSafeInteger(value)))) throw Error(`Correct the ${label}; ${kind === "integer" ? "a positive whole number is required" : `use ${min}–${max}`}.`);
    }
    // An unchanged recorded field retains optional values and original nested metadata exactly.
    if (raw !== source.fields[key] || (massList && source.fields.MassRows)) set(doc, path, value);
  }
  const text = JSON.stringify(doc, null, 2) + "\n";
  if (new TextEncoder().encode(text).byteLength > MAX_BENCH_OBSERVATION_BYTES) throw Error("The observation record exceeds 4 MiB.");
  return text;
}

// Carry the sample labels, never the nominal width or free length, into the
// measurement columns. The normal draft reader handles the remaining blanks.
export function benchCutDraft(template, mode, samples, plannedPartner) {
  const blank = openBenchObservations(template, mode);
  if (plannedPartner) blank.document.conditioning.notes.bench_planned_partner = plannedPartner;
  const mass = [], bending = [], strips = [];
  for (const {id, angle, part, strip, square} of samples) {
    if (square) mass.push([id,part,"","",""].join(", "));
    else if (strip) strips.push([id,angle,"","",part,"","",""].join(", "));
    else bending.push([id,angle,"",part].join(", "));
  }
  return buildBenchObservations(blank, { ...blank.fields, MassRows:mass.join("\n"),
    BendingRows:bending.join("\n"), StripRows:strips.join("\n") }, {complete:false});
}
