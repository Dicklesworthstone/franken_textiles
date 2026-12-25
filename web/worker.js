// FrankenTextiles in a worker: drafting and exports take a second or two, a fold-up half a minute or more,
// and neither may freeze the page. It answers the page's messages (init, fields, run, body, fold) as the
// Pyodide worker running webapp.py answered the first three.
let ftx = null;
let body = null; // the parsed body model, kept for every fold-up
let nedoWeights = null; // validated local .ftxnedo / NEDW bytes, kept in worker memory only
let docs = null; // the last round's pattern, measurements and fit spec (JSON text)
let keptCut = null; // only the chosen pattern and comparison digests survive a new round
let bodyRound = null; // body checking also works when the garment has no fold-up placement
let alterationRound = null; // exact successfully checked source; an operation never edits it in place
let rollRound = null; // layout uses a separate width-only binding, never the drape's fabric
let savedStock = null;
let bodyRequest, nedoWeightsRequest, foldRequest;

const pad = (n) => String(n).padStart(2, "0");
function clock() {
  // the wearer's local date (tape files, staleness) and minute (export stamps), as webapp.py reads them
  const d = new Date();
  const today = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  return { today, created: `${today}T${pad(d.getHours())}:${pad(d.getMinutes())}` };
}

// the drape's progress lines, called from inside the module while it works
self.ftxProgress = (line) => postMessage({ type: "foldProgress", request: foldRequest, text: line });

const text = (bytes) => (bytes ? new TextDecoder().decode(bytes) : null);
const roundInputs = ["pattern.json", "fit_spec.json", "measurements.json"];
const inputLimit = name => (name === "body_fit.json" ? 16 : 64) * 1024 * 1024;

// Only the ZIP layout emitted by ftx-wasm/src/zip.rs. Walk both indexes together, without
// extracting paths, loading old verdicts, or decompressing any export or viewer.
async function savedZip(file) {
  const bad = () => Error("Choose an original Pattern Workbench ZIP or the three separate JSON files.");
  if (file.size < 22 || file.size > 256 * 1024 * 1024) throw bad();
  const bytes = new Uint8Array(await file.arrayBuffer()), view = new DataView(bytes.buffer);
  const u16 = i => view.getUint16(i, true), u32 = i => view.getUint32(i, true);
  const end = bytes.length - 22;
  if (u32(end) !== 0x06054b50 || u32(end+4) || u16(end+20) || u16(end+8) !== u16(end+10)) throw bad();
  const directory = u32(end+16);
  if (directory + u32(end+12) !== end) throw bad();
  const inputs = new Map(), names = new Set();
  const decoder = new TextDecoder("utf-8", {fatal:true, ignoreBOM:true});
  let local = 0, entry = directory;
  for (let i = 0; i < u16(end+10); i++) {
    if (entry+46 > end || local+30 > directory || u32(entry) !== 0x02014b50 || u32(local) !== 0x04034b50
        || u32(entry+42) !== local || u16(entry+8) !== 0x0800 || u16(entry+10) !== 8
        || u32(entry+30) || u16(entry+34) || u16(local+28)) throw bad();
    const length = u16(entry+28), start = local+30+length, next = start+u32(entry+20);
    if (!length || entry+46+length > end || next > directory
        || !bytes.subarray(entry+6, entry+30).every((b,j) => b === bytes[local+4+j])
        || !bytes.subarray(entry+46, entry+46+length).every((b,j) => b === bytes[local+30+j])) throw bad();
    const name = decoder.decode(bytes.subarray(local+30, start));
    if (names.has(name)) throw Error("The round contains duplicate file names.");
    names.add(name);
    if (roundInputs.includes(name) || name === "body_fit.json" || name === "validation_body.json") {
      const size = u32(entry+24);
      if (!size || size > inputLimit(name)) throw Error(name + " is empty or exceeds its size limit.");
      let inflater;
      try { inflater = new DecompressionStream("deflate-raw"); }
      catch { throw Error("This browser needs the three extracted JSON files. It cannot read deflated ZIPs."); }
      const stream = new Blob([bytes.subarray(start,next)]).stream().pipeThrough(inflater);
      const data = new Uint8Array(size);
      let written = 0, crc = -1;
      for await (const block of stream) {
        if (written + block.length > size) throw bad();
        data.set(block,written);
        written += block.length;
        for (const b of block) {
          crc ^= b;
          for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) ? 0xedb88320 : 0);
        }
      }
      if (written !== size || (~crc >>> 0) !== u32(entry+16)) throw Error("Damaged round input " + name);
      inputs.set(name,new File([data],name,{type:"application/json"}));
    }
    local = next;
    entry += 46+length;
  }
  if (local !== directory || entry !== end || ((names.has("body_fit.json") || names.has("draft_body.json"))
      && !names.has("validation_body.json"))) throw bad();
  return inputs;
}

async function savedInputs(files) {
  const inputs = files.length === 1 ? await savedZip(files[0]) : new Map(files.map(f => [f.name,f]));
  if ((files.length !== 1 && files.length !== 3) || roundInputs.some(name => !inputs.has(name))) {
    throw Error("Choose one round ZIP or select pattern.json, fit_spec.json and measurements.json together.");
  }
  const sources = {};
  for (const [name,file] of inputs) {
    if (!file.size || file.size > inputLimit(name)) throw Error(name + " is empty or exceeds its size limit.");
    // Keep the original text for the ordinary Rust upload, including full-width integers.
    let raw, value;
    try {
      raw = new TextDecoder("utf-8", {fatal:true,ignoreBOM:true}).decode(await file.arrayBuffer());
      value = JSON.parse(raw);
    } catch { throw Error("Could not read " + name + " as UTF-8 JSON."); }
    if (!value || Array.isArray(value) || typeof value !== "object"
        || (name === "pattern.json" && !Array.isArray(value.pieces))
        || (name === "fit_spec.json" && !Array.isArray(value.points))) throw Error("Invalid round input " + name);
    sources[name] = raw;
  }
  return sources;
}

async function hash(value) {
  const bytes = new TextEncoder().encode(value);
  const digest = await crypto.subtle.digest("SHA-256", bytes);
  return Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2, "0")).join("");
}
function gardenSundress(data, fit) {
  return ["GARDEN_SUNDRESS", "SUNDRESS_REDRAFT"].includes(data.style)
    && JSON.parse(fit).garment === "Garden sundress";
}
// The comparison keeps digests in the tab, never a second wearer's measurements or body report.
async function flatIdentity(data, sources, validationBody) {
  if (!globalThis.crypto?.subtle || !Array.isArray(data?.pieces) || data.meta?.scale_status === "UNSCALED") return null;
  const pieces = data.pieces.map(p => [p.id, p.role, p.cut?.qty, p.cut?.on_fold,
    p.placement?.part, p.placement?.side, p.placement?.y0_landmark]);
  // The sundress lab changes the export stem to keep the original files.
  // Only the comparison scope uses the shared name. Keep the pattern digest,
  // complete fit contract, wearer, piece structure and seam checks intact.
  const garment = gardenSundress(data, sources.fit) ? "GARDEN_SUNDRESS" : data.style;
  const [pattern, fit, measurements, body, scope] = await Promise.all([
    hash(sources.pattern), hash(sources.fit), hash(sources.measurements),
    validationBody ? hash(validationBody) : null, hash(JSON.stringify([garment, pieces, data.seams]))
  ]);
  return { pattern, basis: { "fit targets": fit, measurements, "flat-check body": body, "garment, pieces or seams": scope } };
}
// Python truthiness, as webapp.py's has_fold_up reads a placement: {} and [] are false
const truthy = (v) => !(v === null || v === undefined || v === false || v === 0 || v === ""
  || (Array.isArray(v) && v.length === 0) || (typeof v === "object" && !Array.isArray(v) && Object.keys(v).length === 0));
function checkedArmPose(value) {
  const keys = value && typeof value === "object" && !Array.isArray(value) ? Object.keys(value) : null;
  if (!keys || keys.length !== 2 || !Object.hasOwn(value, "left_abduction_deg") || !Object.hasOwn(value, "right_abduction_deg") ||
      [value.left_abduction_deg, value.right_abduction_deg].some(angle => !Number.isFinite(angle) || angle < 0 || angle > 180)) {
    throw Error("Independent arm pose needs only finite left_abduction_deg and right_abduction_deg from 0 to 180 degrees.");
  }
  return { left_abduction_deg: value.left_abduction_deg, right_abduction_deg: value.right_abduction_deg };
}
function checkedThumbPose(value) {
  const keys = value && typeof value === "object" && !Array.isArray(value) ? Object.keys(value) : null;
  if (!keys || keys.length !== 2 || !Object.hasOwn(value, "left_rotation_vector_rad") || !Object.hasOwn(value, "right_rotation_vector_rad")) {
    throw new Error("Thumb pose must be an object with only left_rotation_vector_rad and right_rotation_vector_rad.");
  }
  const out = {};
  for (const key of ["left_rotation_vector_rad", "right_rotation_vector_rad"]) {
    const vec = value[key];
    if (!Array.isArray(vec) || vec.length !== 3 || vec.some(v => typeof v !== "number" || !Number.isFinite(v))) {
      throw new Error("Each thumb rotation vector must contain 3 finite radian numbers.");
    }
    const scale = Math.max(Math.abs(vec[0]), Math.abs(vec[1]), Math.abs(vec[2]));
    const angle = scale === 0 ? 0 : scale * Math.sqrt((vec[0] / scale) ** 2 + (vec[1] / scale) ** 2 + (vec[2] / scale) ** 2);
    if (angle > Math.PI) {
      throw new Error(`Thumb rotation magnitude ${angle} exceeds π radians.`);
    }
    out[key] = [vec[0], vec[1], vec[2]];
  }
  return out;
}
async function openStock(msg) {
  const slot = { request: msg.request };
  savedStock = slot;
  const bad = () => Error("Choose the original Remaining stock download from a rectangular Pattern Workbench remnant. Use Choose materials for other inventories.");
  if (!msg.file || msg.file.size > 64 * 1024 * 1024) throw bad();
  const raw = new TextDecoder("utf-8", {fatal:true}).decode(await msg.file.arrayBuffer()).trim();
  if (slot !== savedStock) return;
  let inventory;
  try { inventory = JSON.parse(raw); } catch { throw bad(); }
  const { stocks, options } = inventory ?? {};
  const stock = stocks?.[0];
  const widthRecord = stock?.material?.record?.properties?.width;
  if (inventory?.schema !== "ftx-finite-stock-request/1" || !Array.isArray(stocks) || stocks.length !== 1 ||
      stock?.geometry_source?.reference !== "local:remnant" || stock.material?.id !== "workbench-remnant" ||
      stock.material.record?.form !== "woven" || stock.material.allow_estimates !== true ||
      widthRecord?.unit !== "m" || widthRecord.evidence !== "estimate" ||
      !/^[a-f0-9]{64}$/.test(stock.material.expected_sha256) || typeof stock.id !== "string" || !stock.id.trim() ||
      !Array.isArray(stock.occupied_mm) || !stock.occupied_mm.length || typeof stock.occupied_basis !== "string" ||
      !stock.occupied_basis.trim() || !Array.isArray(stock.defects_mm) || stock.zones ||
      Object.keys(options ?? {}).filter(key => key !== "grain_reversal_materials" && key !== "backtrack_limit").join() !==
        "copies,gap_mm,boundary_margin_mm,step_mm,work_limit,seam_allowance_mm" ||
      ![options.gap_mm, options.boundary_margin_mm, options.step_mm].every(Number.isFinite)) throw bad();
  if ("grain_reversal_materials" in options) {
    const locks = options.grain_reversal_materials;
    if (!Array.isArray(locks) || locks.length !== 1 || locks[0] !== stock.material.expected_sha256) throw bad();
  }
  if ("backtrack_limit" in options && !validRetries(options.backtrack_limit)) throw bad();
  const width = stock.outline_mm?.[1]?.[0], length = stock.outline_mm?.[2]?.[1];
  if (![width,length].every(n => Number.isFinite(n) && n > 0) ||
      JSON.stringify(stock.outline_mm) !== JSON.stringify([[0,0],[width,0],[width,length],[0,length]]) ||
      JSON.stringify(stock.grain_mm) !== JSON.stringify([[0,0],[0,length]]) ||
      widthRecord.value !== width / 1000) throw bad();
  // The compact Rust download ends with the job options. Keep every byte of the
  // inventory, including signed zeros, source locks and previous cut coordinates.
  const split = raw.lastIndexOf(',"options":');
  if (split < 0 || raw[split - 1] !== "]" || Object.keys(inventory).join() !== "schema,stocks,options") throw bad();
  slot.raw = raw;
  slot.split = split;
  slot.options = options;
  slot.material = stock.material;
  slot.info = { id: stock.id, width, length, prior: stock.occupied_mm.length, defects: stock.defects_mm.length,
    gap: options.gap_mm, margin: options.boundary_margin_mm, step: options.step_mm };
  postMessage({ type: "stockOpened", request: msg.request, ...slot.info });
}
function validRetries(n) {
  return Number.isSafeInteger(n) && n >= 1 && n <= 100000;
}
function remnantSearch(msg, binding) {
  // A previous cut's nap decision is never permission to reverse the next cut.
  const hash = binding.pattern?.fabric?.material?.expected_sha256;
  if (msg.turn === true && !/^[a-f0-9]{64}$/.test(hash)) throw Error("The layout material has no frozen identity.");
  if (msg.retries != null && !validRetries(msg.retries)) {
    throw Error("Enter a whole placement limit from 1 to 100000 or leave it blank.");
  }
  return { grain_reversal_materials: msg.turn === true ? [hash] : undefined, backtrack_limit: msg.retries ?? undefined };
}
function planRemnant(msg, binding, material) {
  const { id, length, margin, step, defects } = msg.remnant;
  if (!id.trim() || id.length > 80) throw Error("Give this remnant a short, unique stock ID.");
  if (![length, margin, step].every(Number.isFinite) || length <= 0 || margin < 0 || step <= 0) {
    throw Error("Enter a positive remnant length and search step, and a nonnegative margin.");
  }
  const rectangle = (x, y, w, h) => [[x, y], [x + w, y], [x + w, y + h], [x, y + h]];
  const defects_mm = defects.map(([x, y, w, h], i) => {
    if (![x, y, w, h].every(n => Number.isFinite(n) && n > 0) || x + w >= msg.width || y + h >= length) {
      throw Error(`Defect ${i + 1} must have positive dimensions and lie strictly inside the remnant. Trim edge damage from the rectangle first.`);
    }
    return rectangle(x, y, w, h);
  });
  const options = JSON.stringify({
    schema: "ftx-finite-stock-request/1",
    stocks: [{ id, material, outline_mm: rectangle(0, 0, msg.width, length), defects_mm,
      grain_mm: [[0, 0], [0, length]], geometry_source: { reference: "local:remnant", accessed_on: clock().today,
        note: "User-entered rectangle and exclusions in mm, grain along length. Layout estimate only." } }],
    options: { copies: msg.copies, gap_mm: msg.gap, boundary_margin_mm: margin, step_mm: step,
      seam_allowance_mm: rollRound.sa, work_limit: 20000000, ...remnantSearch(msg, binding) }
  });
  return stockLayout(msg, binding, options, { id, width: msg.width, length, prior: 0 });
}
// The preview groups are numbered in native placement order. Keep path geometry in the downloads.
function placementGuide(placements) {
  return placements.map(({ piece, instance, copy, grain_mm, bounds_mm, grain_reversed }) =>
    ({ piece, instance, copy, grain_mm, bounds_mm, grain_reversed }));
}
function stockLayout(msg, binding, options, { id, width, length, prior }) {
  // This one search owns all three outputs, including occupied regions for the next job.
  const job = JSON.parse(ftx.stock_job(binding.pattern_json, options));
  const plan = JSON.parse(job.plan_json);
  if (job.schema !== "ftx-stock-job/1" || job.stock_index !== 0 || typeof job.residual_json !== "string" ||
      plan.schema !== "ftx-finite-stock-plan/1" || plan.pattern_sha256 !== binding.pattern_sha256 ||
      plan.markers.length !== 1 || plan.markers[0].id !== id || plan.markers[0].occupied_mm.length !== prior) {
    throw Error("The layout does not match this remnant and cut.");
  }
  const marker = plan.markers[0];
  const turns = marker.placements.filter(p => p.grain_reversed);
  return { type: "rollReady", request: msg.request, round: msg.round, pattern: binding.pattern_json, options,
    plan: job.plan_json, preview: job.preview_svg, refusal: job.preview_refusal?.message, residual: job.residual_json,
    undone: plan.backtracks_used, turns: msg.turn === true ? turns.length : null,
    turned: turns.slice(0, 8).map(p => p.instance + (msg.copies > 1 ? " / copy " + p.copy : "")),
    placements: placementGuide(marker.placements),
    stock: id, prior, width: width / 1000, length: length / 1000, count: marker.placements.length,
    utilization: marker.utilization, remaining: marker.available_area_m2 - marker.external_cut_area_m2 };
}
function enteredMaterial(msg) {
  if (!Number.isFinite(msg.width) || msg.width <= 0) throw Error("Enter the full fabric width in millimetres.");
  if (!Number.isFinite(msg.gap) || (!msg.remnant && ![msg.edge, msg.end].every(Number.isFinite))) {
    throw Error("Fill in all clearances.");
  }
  const kind = msg.remnant ? "remnant" : "roll";
  const record = {
    id: "workbench-" + kind, name: "Entered woven " + kind, form: "woven",
    properties: { width: { value: msg.width / 1000, unit: "m", evidence: "estimate",
      source: "entry", method: msg.remnant ? "Width of the entered remnant" : "Roll width entered for a single-ply layout" } },
    sources: { entry: { reference: "local:" + kind + "-width", accessed_on: clock().today, note: "Estimate for layout only" } }
  };
  return { id: record.id, record, allow_estimates: true };
}
function planRoll(msg) {
  if (!rollRound || msg.round !== rollRound.request) throw Error("Check the current pattern before planning fabric.");
  if (typeof ftx.material_bind !== "function" || typeof (msg.remnant ? ftx.stock_job : ftx.roll_job) !== "function") {
    throw Error("Rebuild web/pkg via ./tools/build_web.sh to plan fabric.");
  }
  const saved = msg.remnant?.saved;
  if (saved && (savedStock?.request !== saved || !savedStock.info)) throw Error("Open the remaining stock file again.");
  if (!Number.isSafeInteger(msg.copies)) throw Error("Enter a whole number of garments.");
  const material = saved ? savedStock.material : enteredMaterial(msg);
  const binding = JSON.parse(ftx.material_bind(rollRound.pattern, JSON.stringify({
    schema: "ftx-material-bindings/1", default: material
  })));
  if (binding.geometry_changed !== false) throw Error("The layout binding changed the cut geometry.");
  if (saved) {
    const { raw, split, options, info } = savedStock;
    const next = JSON.stringify({ ...options, copies: msg.copies, seam_allowance_mm: rollRound.sa,
      ...remnantSearch(msg, binding) });
    const request = next === JSON.stringify(options) ? raw : raw.slice(0, split) + ',"options":' + next + '}';
    return stockLayout(msg, binding, request, info);
  }
  if (msg.remnant) return planRemnant(msg, binding, material);
  const options = JSON.stringify({ copies: msg.copies, gap_mm: msg.gap, edge_margin_mm: msg.edge,
    end_margin_mm: msg.end, seam_allowance_mm: rollRound.sa, ...(msg.compact ? { nesting: {} } : {}) });
  const job = JSON.parse(ftx.roll_job(binding.pattern_json, options, 0));
  const plan = JSON.parse(job.plan_json);
  if (job.schema !== "ftx-roll-job/1" || job.roll_index !== 0 || plan.schema !== "ftx-roll-cut-plan/1" ||
      plan.rolls.length !== 1 || plan.pattern_sha256 !== binding.pattern_sha256) {
    throw Error("The layout does not match this single-roll cut.");
  }
  const roll = plan.rolls[0];
  return { type: "rollReady", request: msg.request, round: msg.round, pattern: binding.pattern_json, options,
    plan: job.plan_json, preview: job.preview_svg, refusal: job.preview_refusal?.message,
    width: roll.width_m, length: roll.length_m, count: roll.placements.length,
    placements: placementGuide(roll.placements),
    utilization: roll.utilization, nesting: roll.nesting };
}
// The report's hem coordinates use the pose origin. Use the same displayed skin
// as the viewer's cross-section ruler, without decoding the entire frame cache.
function displayFloorMm(viewer) {
  const prefix = '\nconst D = {"body":';
  const start = viewer.indexOf(prefix);
  if (start < 0) return null;
  const end = viewer.indexOf("}", start + prefix.length);
  if (end < 0 || !viewer.includes('"schema":"fabric-fold-viewer/1"', end)) return null;
  try {
    const body = JSON.parse(viewer.slice(start + prefix.length, end + 1));
    if (!body.vertices) return null;
    const bytes = Uint8Array.from(atob(body.vertices), c => c.charCodeAt(0));
    if (!bytes.length || bytes.length % 12) return null;
    const view = new DataView(bytes.buffer);
    let low = Infinity;
    for (let i = 8; i < bytes.length; i += 12) low = Math.min(low, view.getFloat32(i, true));
    return Number.isFinite(low) ? low * 1000 : null;
  } catch {
    return null; // An unavailable display reference must never imply a zero origin.
  }
}

// Ordinary rounds and trial alterations must use the same measurement and body checks.
function checkedRound(requestText, selection) {
  const { today, created } = clock();
  if (selection.draftOnBody !== true) return ftx.run(requestText, today, created);
  if (!body || selection.body !== bodyRequest) throw Error("Load the current body model before using it for pattern dimensions or flat checks.");
  const fit = selection.bodyFit;
  if (fit != null && (typeof fit !== "string" || !fit.length || fit.length > 16 * 1024 * 1024)) {
    throw Error("An accepted body-fit report must be nonempty JSON text of at most 16 MiB.");
  }
  if (fit != null && selection.bodyFitConsent !== true) throw Error("Associate the accepted fit with this wearer before using it.");
  if (typeof ftx.run_on_selected_body !== "function") throw Error("Rebuild web/pkg via ./tools/build_web.sh to draft or check patterns on a fitted body.");
  return ftx.run_on_selected_body(body, requestText, today, created, fit ?? undefined);
}

// Read the evidence before freeing the handle. Digesting it can finish later.
function comparisonInputs(round, result, data, sources) {
  const {res} = result;
  if (!sources || !["CONVERGED", "NOT_CONVERGED"].includes(res.basis?.flat)) return;
  // The native master supplies outlines. Named corners align templates even
  // when the first corner itself moved.
  if (res.exports?.pass && res.preview_svg && data.pieces.every(p => p.edges?.length)) {
    result.paperCorners = data.pieces.map(p => ({
      id:p.id, vertices:p.edges.map(e => [e.from,p.vertices[e.from]]), first:p.edges[0].from,
      unfolded:p.edges.find(e => e.id === p.cut?.on_fold)?.to
    }));
  }
  const evidence = res.validation_body ? text(round.file("validation_body.json")) : null;
  if (!res.validation_body || evidence) return flatIdentity(data, sources, evidence);
}

function editedPattern(current, operation, source) {
  if (typeof operation !== "string") throw Error("The alteration must be an explicit operation JSON.");
  const edit = JSON.parse(ftx.alter_pattern(current.pattern, operation, source));
  if (typeof edit.pattern_json !== "string" || typeof edit.why !== "string" || !edit.targets) {
    throw Error("Incomplete alteration result. The source pattern was retained.");
  }
  return edit;
}

// A trial owns only its temporary round. Never publish trial files, replace
// the comparison cut or make the candidate available to the body or solver.
function checkEdit(current, msg, edit) {
  const request = `{"body":${msg.bodyText},"pattern":${edit.pattern_json},"fit_spec":${current.fit}${msg.options}}`;
  const trial = checkedRound(request, msg);
  try {
    const {validation, basis, exports, errors, title, preview_svg, validation_body} = JSON.parse(trial.page());
    if (errors?.length || !validation) throw Error(errors?.join("\n") || "No flat checks returned.");
    if (msg.type === "trySeam") return {why:edit.why, validation, basis, exports};
    const res = {validation, basis, exports, title, preview_svg, validation_body};
    const result = {why:edit.why, res};
    const pattern = text(trial.file("pattern.json")), fit = text(trial.file("fit_spec.json"));
    const measurements = text(trial.file("measurements.json"));
    if (pattern && fit && measurements) {
      const data = JSON.parse(pattern);
      res.garmentcodeReview = data.meta?.import?.status === "REVIEW_REQUIRED";
      result.identity = comparisonInputs(trial, result, data, {pattern, fit, measurements});
    }
    delete res.validation_body;
    if (!result.paperCorners) delete res.preview_svg;
    return result;
  } finally { trial.free(); }
}

let dead = false; // set when the module traps: its memory and handles can no longer be trusted

function checkStamp(engine) {
  if ((typeof engine.initSync === "function" || "wasm_interface_stamp" in engine) &&
      (typeof engine.wasm_interface_stamp !== "function" || engine.wasm_interface_stamp() !== "ftx-wasm-interface/2026-12-08.1")) {
    throw new Error("Stale web/pkg bundle: rebuild web/pkg via ./tools/build_web.sh");
  }
}

// The threaded engine computes the single-threaded one's drape bit for bit. It needs shared memory, which a
// browser grants only to a cross-origin isolated page: the public site is one, a plain local server is not.
// One core stays with the page; past six threads the solve gets no faster. A pool worker that fails to load
// never answers, so the pool has 15 s to start: drafting waits for this too. A solver thread that stops later
// leaves the solve, and this worker with it, waiting for ever, so each thread reports to the page itself, on
// the broadcast channel `alarm`.
// Safari's engine (WebKit) gets one thread. In macOS 26.2 the pool started in none of 8 page loads, and in 4 of
// them it blocked this worker for good, so the timer below never ran and the page stayed at "Loading".
async function threadedEngine(pkg, revision) {
  if (!self.crossOriginIsolated) return null;
  if (/AppleWebKit/.test(navigator.userAgent) && !/Chrom(e|ium)/.test(navigator.userAgent)) return null;
  const threads = Math.min(6, (navigator.hardwareConcurrency || 4) - 1);
  if (threads < 2) return null;
  const Plain = self.Worker, alarm = "ftx-solver-" + crypto.randomUUID();
  let timer;
  try {
    const dir = pkg.replace(/pkg\/$/, "pkg-threads/"), engine = await import(dir + "ftx_wasm.js" + revision);
    await engine.default({ module_or_path: dir + "ftx_wasm_bg.wasm" + revision });
    checkStamp(engine);
    self.Worker = class extends Plain {
      constructor(url, options) {
        super(URL.createObjectURL(new Blob([`import ${JSON.stringify(url)};
addEventListener("unhandledrejection", (e) => new BroadcastChannel(${JSON.stringify(alarm)}).postMessage(String(e.reason)));`],
        { type: "text/javascript" })), options);
      }
    };
    await Promise.race([engine.initThreadPool(threads),
      new Promise((_, refuse) => { timer = setTimeout(refuse, 15000, Error("The solver threads did not start")); })]);
    return { engine, threads, alarm };
  } catch {
    return null;
  } finally {
    self.Worker = Plain;
    clearTimeout(timer);
  }
}

onmessage = async (ev) => {
  const msg = ev.data;
  if (dead) {
    return postMessage({ type: "error", op: msg.type, request: msg.request, fatal: true, message: "the module stopped after an internal error: reload the page" });
  }
  try {
    if (msg.type === "init") {
      postMessage({ type: "progress", text: "Loading FrankenTextiles…" });
      // Load bindings and module from the same numerical-engine revision.
      const revision = "?v=2026-12-08.1";
      const threaded = await threadedEngine(msg.pkg, revision);
      if (threaded) ftx = threaded.engine;
      else {
        ftx = await import(msg.pkg + "ftx_wasm.js" + revision);
        await ftx.default({ module_or_path: msg.pkg + "ftx_wasm_bg.wasm" + revision });
        checkStamp(ftx);
      }
      const info = JSON.parse(ftx.program_info());
      return postMessage({ type: "ready", info, sheetDictionaries: JSON.parse(ftx.calibration_dictionaries()),
        dxf: "every export built in", alarm: threaded?.alarm,
        version: "FrankenTextiles, WebAssembly" + (threaded ? `, ${threaded.threads} threads` : "") });
    }
    if (msg.type === "fields") {
      const rows = JSON.parse(ftx.form_fields(JSON.stringify(msg.args), clock().today));
      return postMessage({ type: "fields", request: msg.request, rows, program: msg.args.program });
    }
    if (msg.type === "keepReference") {
      if (docs?.request !== msg.round || !docs?.basis) return;
      const pattern = msg.request === docs.request ? docs.pattern
        : msg.request === docs.reference?.request ? docs.reference.pattern : null;
      if (pattern) keptCut = { request:msg.request, pattern, basis:docs.basis };
      return;
    }
    if (msg.type === "forgetReference") {
      if (docs?.reference?.request === msg.request) delete docs.reference;
      if (keptCut?.request === msg.request) keptCut = null;
      return;
    }
    if (msg.type === "openRound" || msg.type === "run") {
      const reference = msg.type === "openRound" && msg.compare;
      // Claim the slot before reading the ZIP. A late comparison cannot
      // replace a newer reference or attach to a different current round.
      const slot = reference && docs && docs.request === msg.round ? { request: msg.request } : null;
      if (slot) docs.reference = slot;
      let requestText;
      if (msg.type === "openRound") {
        const sources = await savedInputs(msg.files);
        const model = sources["validation_body.json"], measurements = sources["measurements.json"];
        if (!reference) {
          return postMessage({type:"roundInputs",request:msg.request,model:!!model,
            pattern:sources["pattern.json"],fit:sources["fit_spec.json"],measurements,bodyFit:sources["body_fit.json"]});
        }
        if (!!model !== msg.draftOnBody) throw Error("Choose a cut checked on the same flat-check body.");
        // A previous association applies only to the identical fit and measurement record.
        if (model && ((sources["body_fit.json"] ?? null) !== msg.bodyFit ||
            await hash(model) !== msg.basis["flat-check body"] || await hash(measurements) !== msg.basis.measurements)) {
          throw Error("The saved model evidence, measurements or accepted fit differ from the current selection.");
        }
        requestText = `{"pattern":${sources["pattern.json"]},"fit_spec":${sources["fit_spec.json"]},"body":{"mode":"file","measurements":${measurements}}${msg.options}}`;
      } else {
        docs = null; // a refused replacement must never leave the previous garment available
        bodyRound = null;
        alterationRound = null;
        rollRound = null;
        requestText = typeof msg.req === "string" ? msg.req : JSON.stringify(msg.req);
      }
      let result, identity;
      const round = checkedRound(requestText, msg);
      try {
        const res = JSON.parse(round.page());
        const blobs = {};
        if (!reference) {
          if (res.zip) blobs.zip = round.zip();
          for (const f of res.files || []) blobs[f.name] = round.file(f.name);
        }
        const pattern = text(round.file("pattern.json"));
        const data = pattern && !res.errors ? JSON.parse(pattern) : null;
        // A flat check cannot recover construction details missing from evaluated panels.
        const review = data?.meta?.import;
        if (review?.schema === "ftx-garmentcode-import/1" && review.status === "REVIEW_REQUIRED") {
          res.garmentcodeReview = true;
        }
        // a fold-up needs a pattern that validates, is to scale and has a piece with a fold-up placement
        const foldable = !!data && res.status !== "BLOCKED" && (data.meta || {}).scale_status !== "UNSCALED"
          && (data.pieces || []).some((p) => truthy(p.placement) && p.sim !== false);
        const measurements = text(round.file("measurements.json"));
        const fit = text(round.file("fit_spec.json"));
        // Running a comparison must leave the current garment, body and editable source intact.
        if (!reference) {
          if (foldable) docs = { request: msg.request, pattern, measurements, fit };
          if (!res.errors && measurements) bodyRound = { request: msg.request, measurements };
        }
        // These native saved texts outlive the round handle without a JavaScript numeric round-trip.
        const roundSources = res.zip && !res.errors && pattern && measurements && fit
          ? { pattern, measurements, fit } : null;
        let alterationSources = null, alterationUnavailable = null;
        if (!reference && data && fit) {
          const validation = text(round.file("validation.json"));
          try {
            if (typeof ftx.alteration_targets !== "function") throw Error("Rebuild the browser bundle to use direct alterations.");
            const targets = JSON.parse(ftx.alteration_targets(pattern));
            alterationRound = { request: msg.request, pattern, fit, targets, validation };
            alterationSources = { pattern, fit, targets };
          } catch (e) {
            if (e instanceof WebAssembly.RuntimeError) throw e;
            alterationUnavailable = String(e.message || e);
          }
        }
        result = { type: "result", request: msg.request, res, blobs, foldable,
          bodyCheckable: !!bodyRound, roundSources, alterationSources, alterationUnavailable };
        if (!reference && roundSources && res.status !== "BLOCKED" && data.meta?.scale_status !== "UNSCALED") {
          // Use the checked round's own blank-tile decisions. The paper grid changes with the cut.
          const master = res.files?.find(f => f.name.endsWith("_master_mm.svg"));
          if (master && res.preview_svg && res.exports?.pass) {
            const manifest = text(round.file(master.name.replace(/_master_mm\.svg$/, "_export_manifest.json")));
            if (manifest) {
              const { pdf_a4, pdf_letter, garmentcode } = JSON.parse(manifest).files;
              // Only the native export from this checked round can locate the seam walk.
              if (garmentcode?.stitches) result.sewing = JSON.parse(text(round.file(garmentcode.file)));
              if (pdf_a4 && pdf_letter && blobs[pdf_a4.file] && blobs[pdf_letter.file]) {
                result.homePrint = { A4: pdf_a4, LETTER: pdf_letter };
              }
            }
          }
          // A material label is informational, but different labels can denote different stock.
          const pieces = data.pieces;
          // The built-in woven drafts carry legacy simulation coefficients, not material selections.
          const fabric = data.fabric;
          const legacyWoven = fabric?.kind === "woven" && !("material" in fabric || "material_id" in fabric ||
            "interfaces" in fabric || "layers" in fabric);
          if (("fabric" in data && !legacyWoven) || pieces.some(p => "fabric" in p || "material_id" in p ||
              ("material" in p && typeof p.material !== "string") || p.material !== pieces[0].material)) {
            result.rollNeedsMaterials = true;
          } else {
            rollRound = { request: msg.request, pattern, sa: msg.sa ?? null };
            result.rollAvailable = true;
            result.rollAllowance = rollRound.sa;
            if (legacyWoven && Number.isFinite(fabric.width_mm)) result.rollNominal = fabric.width_mm;
          }
        }
        if (foldable && roundSources && gardenSundress(data, fit)) {
          result.sundress = { hasAge: Number.isFinite(JSON.parse(measurements).wearer?.age_months) };
        }
        // Validation walks the authored seams in order. Only side B can reverse (spec 01 §8.4).
        if (!reference && Array.isArray(data?.seams)) {
          result.reverseB = data.seams.map(s => s.reverse === undefined || truthy(s.reverse));
        }
        // A newer round may supersede this one while the digests are computed.
        identity = comparisonInputs(round, result, data, roundSources);
      } finally { round.free(); }
      // Digest availability only controls comparison. The ordinary checked exports remain usable.
      if (identity) result.flatIdentity = await identity.catch(() => null);
      if (reference) {
        const {title,basis,validation,errors,garmentcodeReview} = result.res;
        if (!result.flatIdentity) throw Error(errors?.[0] || "Reopen this cut separately to check its scale and validation errors.");
        // Only the pattern differs. Never hold a second set of wearer data.
        const saved = result.flatIdentity;
        if (slot && docs?.reference === slot && result.foldable && result.roundSources.pattern !== docs.pattern &&
            result.roundSources.measurements === docs.measurements && result.roundSources.fit === docs.fit &&
            Object.keys(saved.basis).every(key => saved.basis[key] === msg.basis[key])) {
          slot.pattern = result.roundSources.pattern;
        }
        return postMessage({type:"savedReference",request:msg.request,res:{title,basis,validation,garmentcodeReview,
          preview_svg:result.paperCorners ? result.res.preview_svg : null}, paperCorners:result.paperCorners,
          flatIdentity:saved, canDrape:!!slot?.pattern});
      }
      if (docs?.request === msg.request && result.flatIdentity) {
        docs.basis = result.flatIdentity.basis;
        if (keptCut && keptCut.request === msg.keepRequest && keptCut.pattern !== docs.pattern &&
            Object.keys(docs.basis).every(key => docs.basis[key] === keptCut.basis[key])) {
          docs.reference = keptCut;
          result.referenceRequest = keptCut.request;
        }
      }
      return postMessage(result, Object.values(result.blobs).map((b) => b.buffer));
    }
    if (msg.type === "openStock") return await openStock(msg);
    if (msg.type === "planRoll") return postMessage(planRoll(msg));
    if (msg.type === "trySeam") {
      const current = alterationRound;
      if (!current || current.request !== msg.round) throw Error("The seam source changed. Check the pattern again.");
      if (typeof msg.seam !== "string" || current.targets.seams.filter(s => s.id === msg.seam).length !== 1) {
        throw Error("Choose a uniquely named seam.");
      }
      // Evaluate both endpoints from the unchanged source. Keep no trial handles,
      // exports or edits in the live round, even when only one endpoint succeeds.
      const trials = ["start", "end"].map(end => {
        try {
          const op = JSON.stringify({op:"true-seam", seam:msg.seam, end});
          return {end, ...checkEdit(current, msg, editedPattern(current, op))};
        } catch (e) {
          if (e instanceof WebAssembly.RuntimeError) throw e;
          return {end, refusal:String(e.message || e)};
        }
      });
      return postMessage({type:"seamTrials", request:msg.request, trials});
    }
    if (msg.type === "flatPreview") {
      if (!alterationRound || msg.round !== alterationRound.request) throw Error("The pattern changed; run a current round first.");
      if (typeof ftx.flat_preview_png !== "function") throw Error("Rebuild web/pkg via ./tools/build_web.sh to render labelled PNG previews.");
      const labels = msg.labels !== false;
      const png = ftx.flat_preview_png(alterationRound.pattern, alterationRound.validation ?? undefined, labels);
      return postMessage({ type: "flatPreviewReady", request: msg.request, round: alterationRound.request, labels, png }, [png.buffer]);
    }
    if (msg.type === "alterSource") {
      if (typeof msg.source !== "string") throw Error("Choose an original source pattern JSON file.");
      const targets = JSON.parse(ftx.alteration_targets(msg.source));
      return postMessage({ type: "alterSourceReady", request: msg.request, targets });
    }
    if (msg.type === "alter" || msg.type === "tryAlter") {
      if (!alterationRound || msg.round !== alterationRound.request) throw Error("The alteration source changed; run a current round first.");
      // The page can discard this reply. Only a replacement run retires the
      // checked garment and measurements, including after a refused operation.
      const current = alterationRound;
      const result = editedPattern(current, msg.operation, msg.source);
      if (msg.type === "tryAlter") {
        const {identity, ...trial} = checkEdit(current, msg, result);
        const flatIdentity = await identity?.catch(() => null);
        return postMessage({type:"alterTrial", request:msg.request, round:current.request, ...trial, flatIdentity});
      }
      return postMessage({ type: "altered", request: msg.request, round: current.request,
        pattern: result.pattern_json, fit: current.fit, why: result.why, targets: result.targets });
    }
    if (msg.type === "clearBody") {
      if (body) body.free();
      body = null; bodyRequest = undefined;
      return;
    }
    if (msg.type === "body") {
      if (body) body.free();
      body = null; bodyRequest = msg.request;
      body = new ftx.WebBody(new Uint8Array(msg.bytes));
      return postMessage({ type: "bodyReady", request: msg.request });
    }
    if (msg.type === "clearNedoWeights") {
      nedoWeights = null; nedoWeightsRequest = undefined;
      return;
    }
    if (msg.type === "nedoWeights") {
      nedoWeights = null; nedoWeightsRequest = msg.request;
      if (typeof ftx.validate_nedo_weights !== "function") {
        throw new Error("Rebuild web/pkg via ./tools/build_web.sh: missing validate_nedo_weights.");
      }
      const arr = new Uint8Array(msg.bytes);
      if (!arr.byteLength || arr.byteLength > 16 * 1024 * 1024) {
        throw new Error("NeDO weights file must be nonempty and at most 16 MiB.");
      }
      const info = JSON.parse(ftx.validate_nedo_weights(arr));
      nedoWeights = arr;
      return postMessage({ type: "nedoWeightsReady", request: msg.request, info });
    }
    if (msg.type === "inspectBody") {
      if (!body || !bodyRound) throw new Error("load the body model and run a round first");
      if (msg.round !== bodyRound.request || msg.body !== bodyRequest) throw new Error("the round or body changed: check the current sources");
      if (msg.bodyFit != null && (typeof msg.bodyFit !== "string" || msg.bodyFit.length > 16 * 1024 * 1024)) {
        throw new Error("accepted body-fit report must be JSON text of at most 16 MiB");
      }
      if (msg.bodyFit != null && msg.bodyFitConsent !== true) throw new Error("associate the accepted fit with this wearer before checking");
      const reportText = ftx.inspect_body(body, bodyRound.measurements, msg.bodyFit ?? undefined);
      return postMessage({ type: "bodyChecked", request: msg.request, reportText,
        report: JSON.parse(reportText), bodyFitText: msg.bodyFit ?? null });
    }
    if (msg.type === "fold") {
      if (!body || !docs) throw new Error("load the body model and run a round first");
      if (msg.round !== docs.request || msg.body !== bodyRequest) throw new Error("the garment or body changed: run the current round and load its body first");
      const reference = msg.referenceRequest;
      if (reference != null && (!docs.reference?.pattern || reference !== docs.reference.request)) {
        throw Error("The reference cut changed. Reopen the matching saved cut before draping.");
      }
      const pattern = reference == null ? docs.pattern : docs.reference.pattern;
      foldRequest = msg.request;
      if (msg.bodyFit != null && (typeof msg.bodyFit !== "string" || msg.bodyFit.length > 16 * 1024 * 1024)) {
        throw new Error("accepted body-fit report must be JSON text of at most 16 MiB");
      }
      const imported = msg.bodyFit != null;
      if (imported && msg.bodyFitConsent !== true) throw new Error("associate the accepted fit with this wearer before folding");
      const armDeg = !imported && msg.armDeg === undefined ? 35 : msg.armDeg;
      if (!Number.isFinite(armDeg) || armDeg < 0 || armDeg > 180) {
        throw new Error("Supply a finite drape arm angle from 0 to 180 degrees.");
      }
      const skinning = msg.skinning ?? "lbs";
      if (!["lbs", "dqs"].includes(skinning)) {
        throw new Error("Choose lbs or dqs skinning.");
      }
      const handCollider = msg.handCollider ?? "convex";
      if (!["convex", "wrist", "palm", "knuckle", "full"].includes(handCollider)) {
        throw new Error("Choose convex, wrist, palm, knuckle or full hand collider.");
      }
      const footCollider = msg.footCollider ?? "convex";
      if (!["convex", "ankle"].includes(footCollider)) {
        throw new Error("Choose convex or ankle foot collider.");
      }
      const handPose = msg.handPose ?? "open";
      if (!["open", "tucked"].includes(handPose)) {
        throw new Error("Choose open or tucked hand pose.");
      }
      const settings = { self_contact_mm: msg.selfContactMm ?? 2, two_start: !!msg.twoStart,
        arm_abduction_deg: armDeg, legs: msg.legs ?? "standing",
        leg_fraction: msg.legFraction ?? 1,
        // Left out, the engine settles as needed on the ordinary schedule, as ftx drape does.
        ...(msg.maxSettleSteps !== undefined ? { max_settle_steps: msg.maxSettleSteps } : {}),
        ...(skinning !== "lbs" ? { skinning } : {}),
        ...(handCollider !== "convex" ? { hand_collider: handCollider } : {}),
        ...(footCollider !== "convex" ? { foot_collider: footCollider } : {}),
        ...(handPose !== "open" ? { hand_pose: handPose } : {}),
        ...(msg.thumbPose !== undefined ? { thumb_pose: checkedThumbPose(msg.thumbPose) } : {}),
        ...(msg.armPose !== undefined ? { arm_pose: checkedArmPose(msg.armPose) } : {}) };
      if (!["standing", "seated", "squat"].includes(settings.legs) ||
          !Number.isFinite(settings.leg_fraction) || settings.leg_fraction < 0 || settings.leg_fraction > 1) {
        throw new Error("Choose standing, seated or squat legs and a finite leg fraction from 0 to 1.");
      }
      if (settings.max_settle_steps !== undefined &&
          (!Number.isSafeInteger(settings.max_settle_steps) || settings.max_settle_steps < 0 || settings.max_settle_steps > 256)) {
        throw new Error("Maximum extra settling steps must be a whole number from 0 to 256.");
      }
      if (msg.hipAbductionDeg !== undefined) {
        if (!Number.isFinite(msg.hipAbductionDeg) || Math.abs(msg.hipAbductionDeg) > 180)
          throw Error("Supply a hip angle per leg from −180 to 180 degrees.");
        if (msg.hipAbductionDeg !== 0) settings.hip_abduction_deg = msg.hipAbductionDeg;
      }
      if (msg.spacingMm !== undefined) {
        if (!Number.isFinite(msg.spacingMm) || msg.spacingMm < 12 || msg.spacingMm > 24) {
          throw Error("Browser base mesh spacing must be between 12 and 24 mm.");
        }
        settings.spacing_mm = msg.spacingMm;
      }
      if (msg.compressionFactor !== undefined) {
        if (!Number.isFinite(msg.compressionFactor) || msg.compressionFactor <= 0 || msg.compressionFactor > 1) {
          throw Error("Compression factor must be positive and at most 1.");
        }
        settings.compression_factor = msg.compressionFactor;
      }
      if (msg.timeSubdivision !== undefined) {
        const value = msg.timeSubdivision;
        if (!value || typeof value !== "object" || Array.isArray(value) ||
            Object.keys(value).length !== 2 || Object.keys(value).some(key => !["max_halvings", "max_trials"].includes(key)) ||
            !Number.isSafeInteger(value.max_halvings) || value.max_halvings < 0 || value.max_halvings > 16 ||
            !Number.isSafeInteger(value.max_trials) || value.max_trials < 1 || value.max_trials > 65535) {
          throw Error("Time subdivision needs only max_halvings (whole 0–16) and max_trials (whole 1–65535).");
        }
        settings.time_subdivision = { max_halvings: value.max_halvings, max_trials: value.max_trials };
      }
      if (msg.newtonStrategy !== undefined) {
        const value = msg.newtonStrategy;
        if (!value || typeof value !== "object" || Array.isArray(value)) {
          throw Error("Newton strategy must be a valid tagged solver object.");
        }
        const keys = Object.keys(value);
        if (value.kind === "projected_newton" && keys.length === 1) {
          // Legacy default; omit from FoldSettings JSON.
        } else if (value.kind === "adaptive_ilu" && keys.length === 3 &&
            keys.every(key => ["kind", "pcg_iters", "max_shifts"].includes(key)) &&
            Number.isSafeInteger(value.pcg_iters) && value.pcg_iters >= 1 && value.pcg_iters <= 256 &&
            Number.isSafeInteger(value.max_shifts) && value.max_shifts >= 0 && value.max_shifts <= 16) {
          settings.newton_strategy = { kind: "adaptive_ilu", pcg_iters: value.pcg_iters, max_shifts: value.max_shifts };
        } else if (value.kind === "trust_region_steihaug" && keys.length === 5 &&
            keys.every(key => ["kind", "initial_radius", "max_radius", "min_radius", "cg_iters"].includes(key)) &&
            Number.isFinite(value.min_radius) && Number.isFinite(value.initial_radius) && Number.isFinite(value.max_radius) &&
            value.min_radius > 0 && value.initial_radius >= value.min_radius && value.max_radius >= value.initial_radius &&
            Number.isSafeInteger(value.cg_iters) && value.cg_iters >= 0 && value.cg_iters <= 4096) {
          settings.newton_strategy = { kind: "trust_region_steihaug", initial_radius: value.initial_radius,
            max_radius: value.max_radius, min_radius: value.min_radius, cg_iters: value.cg_iters };
        } else if (value.kind === "nedo" && keys.length === 6 &&
            keys.every(key => ["kind", "iterations", "polish", "truncation", "inertial_predictor", "monotone_guard"].includes(key)) &&
            Number.isSafeInteger(value.iterations) && value.iterations >= 1 && value.iterations <= 128 &&
            ["projected_newton", "trust_region", "fixed_iterations"].includes(value.polish) &&
            ["dat", "global_accd"].includes(value.truncation) &&
            typeof value.inertial_predictor === "boolean" && typeof value.monotone_guard === "boolean") {
          settings.newton_strategy = {
            kind: "nedo", iterations: value.iterations, polish: value.polish, truncation: value.truncation,
            inertial_predictor: value.inertial_predictor, monotone_guard: value.monotone_guard,
          };
        } else {
          throw Error("Newton strategy must be projected_newton, adaptive_ilu, trust_region_steihaug, or nedo with valid bounds.");
        }
      }
      if (msg.integrator !== undefined) {
        const value = msg.integrator;
        if (!value || typeof value !== "object" || Array.isArray(value)) {
          throw Error("Time integrator must be a valid tagged object.");
        }
        const keys = Object.keys(value);
        if (value.kind === "implicit_euler" && keys.length === 1) {
          // Legacy default; omit from FoldSettings JSON.
        } else if (value.kind === "generalized_alpha" && keys.length === 2 &&
            keys.every(key => ["kind", "rho_inf"].includes(key)) &&
            Number.isFinite(value.rho_inf) && value.rho_inf >= 0 && value.rho_inf <= 1) {
          settings.integrator = { kind: "generalized_alpha", rho_inf: value.rho_inf };
        } else {
          throw Error("Time integrator must be implicit_euler or generalized_alpha with finite rho_inf in [0, 1].");
        }
      }
      if (msg.schedule !== undefined) {
        const value = msg.schedule;
        const allowed = ["step_s", "sew_steps", "drape_steps", "newton_tol_m_s"];
        if (!value || typeof value !== "object" || Array.isArray(value) ||
            !Object.keys(value).length || Object.keys(value).some(key => !allowed.includes(key) || value[key] === undefined)) {
          throw Error("Custom integration schedule must specify only step_s, sew_steps, drape_steps, or newton_tol_m_s.");
        }
        if (value.step_s !== undefined) {
          if (typeof value.step_s !== "number" || !Number.isFinite(value.step_s) || value.step_s <= 0) {
            throw Error("Custom time step step_s must be finite and positive.");
          }
          settings.step_s = value.step_s;
        }
        if (value.sew_steps !== undefined) {
          if (!Number.isSafeInteger(value.sew_steps) || value.sew_steps < 0 || value.sew_steps > 512) {
            throw Error("Custom sewing step count must be a whole number from 0 to 512.");
          }
          settings.sew_steps = value.sew_steps;
        }
        if (value.drape_steps !== undefined) {
          if (!Number.isSafeInteger(value.drape_steps) || value.drape_steps < 0 || value.drape_steps > 512) {
            throw Error("Custom gravity step count must be a whole number from 0 to 512.");
          }
          settings.drape_steps = value.drape_steps;
        }
        if (value.newton_tol_m_s !== undefined) {
          if (typeof value.newton_tol_m_s !== "number" || !Number.isFinite(value.newton_tol_m_s) || value.newton_tol_m_s <= 0) {
            throw Error("Custom Newton tolerance newton_tol_m_s must be finite and positive.");
          }
          settings.newton_tol_m_s = value.newton_tol_m_s;
        }
        const effSew = settings.sew_steps ?? 12;
        const effDrape = settings.drape_steps ?? 36;
        if (effSew + effDrape < 6) {
          throw Error("Custom schedule needs at least 6 combined sewing and gravity steps.");
        }
        const longestSew = settings.two_start ? Math.max(effSew, 18) : effSew;
        if (longestSew + effDrape + (settings.max_settle_steps ?? 0) > 512) {
          throw Error("Configured fold exceeds the 512-step browser work budget per sewing path (sew + drape + settle).");
        }
      }
      if (msg.elasticHoldSteps !== undefined) {
        const effDrape = settings.drape_steps ?? 36;
        if (!Number.isSafeInteger(msg.elasticHoldSteps) || msg.elasticHoldSteps < 0 || msg.elasticHoldSteps > effDrape) {
          throw Error(`Elastic hold window must be a whole number from 0 to the declared gravity steps (${effDrape}).`);
        }
        if (msg.elasticHoldSteps > 0) settings.elastic_hold_steps = msg.elasticHoldSteps;
      }
      if (msg.elasticEaN !== undefined) {
        if (typeof msg.elasticEaN !== "number" || !Number.isFinite(msg.elasticEaN) || msg.elasticEaN < 0) {
          throw Error("Elastic stiffness must be a finite number of newtons, zero or more (0 is no elastic).");
        }
        if (msg.elasticEaN !== 15) settings.elastic_ea_n = msg.elasticEaN;
      }
      if (msg.staticEquilibrium !== undefined) {
        const value = msg.staticEquilibrium;
        if (!value || typeof value !== "object" || Array.isArray(value) ||
            Object.keys(value).length !== 2 ||
            Object.keys(value).some(key => !["correction_tolerance_m", "max_newton_iterations"].includes(key)) ||
            typeof value.correction_tolerance_m !== "number" || !Number.isFinite(value.correction_tolerance_m) ||
            value.correction_tolerance_m <= 0 || !Number.isFinite(value.correction_tolerance_m * 1e3) ||
            !Number.isSafeInteger(value.max_newton_iterations) || value.max_newton_iterations < 1 || value.max_newton_iterations > 1000) {
          throw Error("Static equilibrium needs finite positive correction_tolerance_m and max_newton_iterations (whole 1–1000).");
        }
        settings.static_equilibrium = {
          correction_tolerance_m: value.correction_tolerance_m,
          max_newton_iterations: value.max_newton_iterations,
        };
      }
      if (msg.bendingModel !== undefined) {
        if (msg.bendingModel === "quadratic") {
          // Legacy default; omit from FoldSettings JSON.
        } else if (msg.bendingModel === "discrete_shells") {
          settings.bending_model = "discrete_shells";
        } else {
          throw Error("Bending model must be quadratic or discrete_shells.");
        }
      }
      if (msg.compressionModel !== undefined) {
        if (msg.compressionModel === "axis_aligned") {
          // Legacy default; omit from FoldSettings JSON.
        } else if (msg.compressionModel === "principal") {
          settings.compression_model = "principal";
        } else {
          throw Error("Compression model must be axis_aligned or principal.");
        }
      }
      if (msg.damping !== undefined) {
        const value = msg.damping;
        const allowed = ["air_drag", "rayleigh_membrane_s", "rayleigh_bending_s"];
        if (!value || typeof value !== "object" || Array.isArray(value) ||
            Object.keys(value).some(key => !allowed.includes(key))) {
          throw Error("Damping options must contain only air_drag, rayleigh_membrane_s, or rayleigh_bending_s.");
        }
        const out = {};
        if (value.air_drag !== undefined) {
          const d = value.air_drag;
          const dReq = ["rho_air_kg_m3", "c_normal", "c_tangent", "eps_v_m_s"];
          const dKeys = [...dReq, "air_velocity_m_s"];
          if (!d || typeof d !== "object" || Array.isArray(d) ||
              Object.keys(d).some(k => !dKeys.includes(k)) ||
              dReq.some(k => !Object.hasOwn(d, k)) ||
              typeof d.rho_air_kg_m3 !== "number" || !Number.isFinite(d.rho_air_kg_m3) || d.rho_air_kg_m3 < 0 ||
              typeof d.c_normal !== "number" || !Number.isFinite(d.c_normal) || d.c_normal < 0 ||
              typeof d.c_tangent !== "number" || !Number.isFinite(d.c_tangent) || d.c_tangent < 0 ||
              typeof d.eps_v_m_s !== "number" || !Number.isFinite(d.eps_v_m_s) || d.eps_v_m_s <= 0) {
            throw Error("Air drag requires finite nonnegative rho_air_kg_m3, c_normal, c_tangent and positive eps_v_m_s.");
          }
          const dragOut = { rho_air_kg_m3: d.rho_air_kg_m3, c_normal: d.c_normal, c_tangent: d.c_tangent, eps_v_m_s: d.eps_v_m_s };
          if (Object.hasOwn(d, "air_velocity_m_s")) {
            const w = d.air_velocity_m_s;
            if (!Array.isArray(w) || w.length !== 3 || w.some(c => typeof c !== "number" || !Number.isFinite(c))) {
              throw Error("Air drag air_velocity_m_s must be a 3-element array of finite numbers in m/s.");
            }
            const w2 = w[0] * w[0] + w[1] * w[1] + w[2] * w[2];
            const w3 = w2 * Math.sqrt(w2);
            if (!Number.isFinite(w2) || !Number.isFinite(w3) || !Number.isFinite(d.rho_air_kg_m3 * (d.c_normal + d.c_tangent) * w3)) {
              throw Error("Air drag air_velocity_m_s overflows aerodynamic drag arithmetic.");
            }
            if (w[0] !== 0 || w[1] !== 0 || w[2] !== 0) {
              dragOut.air_velocity_m_s = [w[0] === 0 ? 0 : w[0], w[1] === 0 ? 0 : w[1], w[2] === 0 ? 0 : w[2]];
            }
          }
          out.air_drag = dragOut;
        }
        for (const key of ["rayleigh_membrane_s", "rayleigh_bending_s"]) {
          if (value[key] !== undefined) {
            if (typeof value[key] !== "number" || !Number.isFinite(value[key]) || value[key] < 0) {
              throw Error(`${key} must be a finite nonnegative duration in seconds.`);
            }
            if (value[key] > 0) out[key] = value[key];
          }
        }
        if (Object.keys(out).length > 0) settings.damping = out;
      }
      if (msg.adaptiveBarrier !== undefined) {
        const b = msg.adaptiveBarrier;
        const bKeys = ["target_gap_fraction", "min_gap_fraction", "growth_factor", "membrane_floor_scale", "kappa_min", "kappa_max"];
        if (!b || typeof b !== "object" || Array.isArray(b) ||
            Object.keys(b).length !== 6 || Object.keys(b).some(k => !bKeys.includes(k)) ||
            bKeys.some(k => typeof b[k] !== "number" || !Number.isFinite(b[k])) ||
            !(b.target_gap_fraction > 0 && b.target_gap_fraction < 1) ||
            !(b.min_gap_fraction > 0 && b.min_gap_fraction <= b.target_gap_fraction) ||
            !(b.growth_factor >= 1 && b.growth_factor <= 16) ||
            !(b.membrane_floor_scale >= 0 && b.membrane_floor_scale <= 1) ||
            b.kappa_min <= 0 || b.kappa_max < b.kappa_min) {
          throw Error("Adaptive barrier policy parameters are out of range.");
        }
        settings.adaptive_barrier = {
          target_gap_fraction: b.target_gap_fraction, min_gap_fraction: b.min_gap_fraction,
          growth_factor: b.growth_factor, membrane_floor_scale: b.membrane_floor_scale,
          kappa_min: b.kappa_min, kappa_max: b.kappa_max,
        };
      }
      for (const [msgKey, wireKey] of [["stickSlip", "stick_slip"], ["selfStickSlip", "self_stick_slip"]]) {
        if (msg[msgKey] !== undefined) {
          const s = msg[msgKey];
          const sKeys = ["mu_s", "mu_k", "transition_v_m_s"];
          if (!s || typeof s !== "object" || Array.isArray(s) ||
              Object.keys(s).length !== 3 || Object.keys(s).some(k => !sKeys.includes(k)) ||
              sKeys.some(k => typeof s[k] !== "number" || !Number.isFinite(s[k])) ||
              s.mu_k < 0 || s.mu_s < s.mu_k || s.transition_v_m_s <= 0) {
            throw Error("Stick-slip friction requires 0 <= mu_k <= mu_s and positive transition_v_m_s.");
          }
          if (wireKey === "self_stick_slip" && !(settings.self_contact_mm > 0)) {
            throw Error("Cloth-cloth self stick-slip friction requires self-contact to be enabled.");
          }
          settings[wireKey] = { mu_s: s.mu_s, mu_k: s.mu_k, transition_v_m_s: s.transition_v_m_s };
        }
      }
      if (msg.mesh !== undefined) {
        const m = msg.mesh;
        const mKeys = ["min_spacing_mm", "cvt_iterations", "max_turning_angle_rad", "gather_refinement"];
        if (!m || typeof m !== "object" || Array.isArray(m) ||
            Object.keys(m).some(k => !mKeys.includes(k))) {
          throw Error("Mesh options contain an unknown field.");
        }
        const out = {};
        if (m.min_spacing_mm !== undefined) {
          if (typeof m.min_spacing_mm !== "number" || !Number.isFinite(m.min_spacing_mm) || m.min_spacing_mm <= 0 || m.min_spacing_mm > 12 || 12 / m.min_spacing_mm > 8) {
            throw Error("Adaptive mesh min_spacing_mm must be in [1.5, 12] mm.");
          }
          out.min_spacing_mm = m.min_spacing_mm;
        }
        if (m.cvt_iterations !== undefined) {
          if (!Number.isSafeInteger(m.cvt_iterations) || m.cvt_iterations < 0 || m.cvt_iterations > 32) {
            throw Error("Mesh cvt_iterations must be a whole number in 0–32.");
          }
          if (m.cvt_iterations > 0) out.cvt_iterations = m.cvt_iterations;
        }
        if (m.max_turning_angle_rad !== undefined) {
          if (typeof m.max_turning_angle_rad !== "number" || !Number.isFinite(m.max_turning_angle_rad) || m.max_turning_angle_rad < 0.05 || m.max_turning_angle_rad > Math.PI) {
            throw Error("Mesh max_turning_angle_rad must be in [0.05, π].");
          }
          if (out.min_spacing_mm === undefined && m.max_turning_angle_rad !== 0.12) {
            throw Error("Mesh max_turning_angle_rad requires min_spacing_mm.");
          }
          if (m.max_turning_angle_rad !== 0.12) out.max_turning_angle_rad = m.max_turning_angle_rad;
        }
        if (m.gather_refinement !== undefined) {
          if (typeof m.gather_refinement !== "number" || !Number.isFinite(m.gather_refinement) || m.gather_refinement < 1 || m.gather_refinement > 8) {
            throw Error("Mesh gather_refinement must be in [1, 8].");
          }
          if (out.min_spacing_mm === undefined && m.gather_refinement !== 2) {
            throw Error("Mesh gather_refinement requires min_spacing_mm.");
          }
          if (m.gather_refinement !== 2) out.gather_refinement = m.gather_refinement;
        }
        if (Object.keys(out).length > 0) settings.mesh = out;
      }
      if (msg.construction !== undefined) {
        const c = msg.construction;
        const cKeys = ["hem_width_mm", "hem_mass_multiplier", "hem_bending_multiplier", "seam_width_mm", "seam_mass_multiplier", "seam_bending_multiplier"];
        if (!c || typeof c !== "object" || Array.isArray(c) ||
            Object.keys(c).length !== 6 || Object.keys(c).some(k => !cKeys.includes(k)) ||
            cKeys.some(k => typeof c[k] !== "number" || !Number.isFinite(c[k])) ||
            c.hem_width_mm < 0 || c.hem_width_mm > 200 || c.seam_width_mm < 0 || c.seam_width_mm > 100 ||
            c.hem_mass_multiplier < 1 || c.hem_mass_multiplier > 10 || c.seam_mass_multiplier < 1 || c.seam_mass_multiplier > 10 ||
            c.hem_bending_multiplier < 1 || c.hem_bending_multiplier > 32 || c.seam_bending_multiplier < 1 || c.seam_bending_multiplier > 32 ||
            ((c.hem_mass_multiplier > 1 || c.hem_bending_multiplier > 1) && c.hem_width_mm <= 0) ||
            (c.hem_width_mm > 0 && c.hem_mass_multiplier === 1 && c.hem_bending_multiplier === 1) ||
            (c.seam_mass_multiplier > 1 && c.seam_width_mm <= 0) ||
            (c.seam_width_mm > 0 && c.seam_mass_multiplier === 1 && c.seam_bending_multiplier === 1)) {
          throw Error("Construction mechanics widths or multipliers are out of range.");
        }
        if (c.hem_mass_multiplier > 1 || c.hem_bending_multiplier > 1 || c.seam_mass_multiplier > 1 || c.seam_bending_multiplier > 1) {
          settings.construction = {
            hem_width_mm: c.hem_width_mm, hem_mass_multiplier: c.hem_mass_multiplier, hem_bending_multiplier: c.hem_bending_multiplier,
            seam_width_mm: c.seam_width_mm, seam_mass_multiplier: c.seam_mass_multiplier, seam_bending_multiplier: c.seam_bending_multiplier,
          };
        }
      }
      if (msg.startSelfRepulsion !== undefined) {
        const r = msg.startSelfRepulsion;
        const rKeys = ["min_separation_m", "stiffness", "period", "max_candidate_checks"];
        if (!r || typeof r !== "object" || Array.isArray(r) ||
            Object.keys(r).some(k => !rKeys.includes(k)) ||
            typeof r.min_separation_m !== "number" || !Number.isFinite(r.min_separation_m) || r.min_separation_m <= 0 || r.min_separation_m > 0.1 ||
            typeof r.stiffness !== "number" || !Number.isFinite(r.stiffness) || r.stiffness <= 0 || r.stiffness > 1 ||
            !Number.isSafeInteger(r.period) || r.period < 1 || r.period > 25) {
          throw Error("Start self-repulsion requires min_separation_m in (0, 0.1] m, stiffness in (0, 1], and period in 1–25.");
        }
        const out = { min_separation_m: r.min_separation_m, stiffness: r.stiffness, period: r.period };
        if (Object.hasOwn(r, "max_candidate_checks")) {
          if (!Number.isSafeInteger(r.max_candidate_checks) || r.max_candidate_checks < 1 || r.max_candidate_checks > 128000000) {
            throw Error("Start self-repulsion max_candidate_checks must be an integer in 1–128000000.");
          }
          if (r.max_candidate_checks !== 32000000) out.max_candidate_checks = r.max_candidate_checks;
        }
        settings.start_self_repulsion = out;
      }
      const configured = (!imported && armDeg !== 35) ||
        settings.spacing_mm !== undefined || settings.compression_factor !== undefined ||
        settings.legs !== "standing" || settings.leg_fraction !== 1 || settings.hip_abduction_deg !== undefined || skinning !== "lbs" ||
        handCollider !== "convex" || footCollider !== "convex" || handPose !== "open" || settings.thumb_pose !== undefined || settings.arm_pose !== undefined ||
        settings.max_settle_steps !== 0 || settings.elastic_hold_steps !== undefined || settings.elastic_ea_n !== undefined ||
        settings.time_subdivision !== undefined ||
        settings.newton_strategy !== undefined || settings.integrator !== undefined ||
        settings.step_s !== undefined || settings.sew_steps !== undefined ||
        settings.drape_steps !== undefined || settings.newton_tol_m_s !== undefined ||
        settings.static_equilibrium !== undefined ||
        settings.bending_model !== undefined || settings.compression_model !== undefined ||
        settings.damping !== undefined || settings.adaptive_barrier !== undefined ||
        settings.stick_slip !== undefined || settings.self_stick_slip !== undefined ||
        settings.mesh !== undefined || settings.construction !== undefined ||
        settings.start_self_repulsion !== undefined;
      const useNedo = settings.newton_strategy?.kind === "nedo";
      if (useNedo) {
        if (!nedoWeights || msg.nedoWeights !== nedoWeightsRequest) {
          throw new Error("Load a validated local .ftxnedo or .nedo NeDO weights file before folding with NeDO.");
        }
        if (typeof ftx.fold_up_with_nedo !== "function") {
          throw new Error("Rebuild web/pkg via ./tools/build_web.sh: missing fold_up_with_nedo.");
        }
      } else if (configured && typeof ftx.fold_up_configured !== "function") {
        throw new Error("Rebuild web/pkg: missing configured pose and settling drape engine.");
      }
      const fold = useNedo
        ? ftx.fold_up_with_nedo(body, pattern, docs.measurements, docs.fit, JSON.stringify(settings), imported ? msg.bodyFit : undefined, nedoWeights)
        : configured
        ? ftx.fold_up_configured(body, pattern, docs.measurements, docs.fit, JSON.stringify(settings), imported ? msg.bodyFit : undefined)
        : imported
        ? ftx.fold_up_with_body_fit(body, pattern, docs.measurements, docs.fit, settings.self_contact_mm, !!msg.twoStart, msg.bodyFit, msg.armDeg)
        : ftx.fold_up(body, pattern, docs.measurements, docs.fit, settings.self_contact_mm, !!msg.twoStart);
      try {
        const reportText = fold.report(); // preserve numerical JSON for source-locked thermal replay
        const report = JSON.parse(reportText);
        const viewer = fold.viewer();
        return postMessage({ type: "folded", request: msg.request, referenceRequest: reference, report, reportText, viewer,
          floorMm: report.hem_heights_mm ? displayFloorMm(viewer) : null,
          // The short entry points use the same FoldSettings defaults. Keep
          // their recipe replayable through fold_up_configured as well.
          settingsText: JSON.stringify(settings),
          bodyFitText: imported ? msg.bodyFit : null });
      } finally { fold.free(); }
    }
  } catch (e) {
    const full = String((e && e.message) || e).trim();
    // a trap (a Rust panic: "unreachable") leaves the module's handles borrowed and its memory suspect
    const fatal = e instanceof WebAssembly.RuntimeError;
    if (fatal) dead = true;
    postMessage({
      type: "error", op: msg.type, request: msg.request, fatal,
      message: fatal ? "the module stopped after an internal error: reload the page" : full.split("\n").pop(),
      detail: full,
    });
  }
};
