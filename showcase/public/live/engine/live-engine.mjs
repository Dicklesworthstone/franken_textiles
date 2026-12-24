// The live figure's engine: a posable form (rig.mjs, ik.mjs), its collision surface skinned on the GPU
// (body-gpu.mjs), and a production garment solved on the GPU every frame (cloth-gpu.mjs): by vertex block descent by
// default, or by the NeDO learned optimizer (nedo-net.mjs, `solver: "nedo"`, needs the weights).
// Positions come back to the page through a small ring of staging buffers, read asynchronously, so the page draws
// the cloth one or two frames behind the GPU and never waits on it.
//
// Inputs are the files that showcase/scripts/bake-live-garment.mjs writes for one garment: the rigged form
// (`ftx-posable-body/1` header with `rig`, and its arrays) and the garment (`ftx-live-garment/1` from
// WebDrapeSession.live_export, plus display topology).

import { ClothSim } from "./cloth-gpu.mjs?pairs=2";
import { legacyCompression } from "./cloth-mesh.mjs";
import { BodyCollider } from "./body-gpu.mjs?contact=3"; // in-place swept grid
import { parseFtxnedo } from "./nedo-weights.mjs";
import { parseRig, forwardKinematics, liveArrayReader, packTransforms, skin } from "./rig.mjs?views=2";
import { Poser } from "./ik.mjs";

/**
 * Extension relative to the cut pattern, on the actual welded solver mesh.
 * The exported shape gradients are already in warp/weft coordinates. F is
 * 3×2, so C = FᵀF measures stretch even on a sleeve rotated through 180°.
 * Neither strain nor the sign of a projected face is a contact test.
 */
export function materialStrain(x, { tris, triG, triArea }) {
  const samples = [];
  let totalArea = 0, peak = null;
  let minorMin = Infinity, minorTriangle = -1, minorArea = 0;
  const ab = [0, 0, 0], ac = [0, 0, 0];
  for (let t = 0; t < tris.length / 3; t++) {
    const a = tris[3 * t], b = tris[3 * t + 1], c = tris[3 * t + 2];
    const g = 6 * t;
    let uu = 0, uv = 0, vv = 0;
    for (let k = 0; k < 3; k++) {
      ab[k] = x[3 * b + k] - x[3 * a + k];
      ac[k] = x[3 * c + k] - x[3 * a + k];
      const u = ab[k] * triG[g + 2] + ac[k] * triG[g + 4];
      const v = ab[k] * triG[g + 3] + ac[k] * triG[g + 5];
      uu += u * u;
      uv += u * v;
      vv += v * v;
    }
    // |F₁ × F₂| = |ab × ac| |det G|. Forming uu·vv − uv² instead can
    // round a narrow triangle down to zero, losing the entire comparison.
    const area = triArea[t];
    const areaRatio = Math.hypot(ab[1] * ac[2] - ab[2] * ac[1], ab[2] * ac[0] - ab[0] * ac[2],
      ab[0] * ac[1] - ab[1] * ac[0]) * Math.abs(triG[g + 2] * triG[g + 5] - triG[g + 3] * triG[g + 4]);
    const gap = Math.hypot(uu - vv, 2 * uv);
    const major = Math.sqrt(0.5 * (uu + vv + gap));
    const minor = areaRatio / major;
    if (!(area > 0 && Number.isFinite(area) && minor > 0 && Number.isFinite(minor) && Number.isFinite(major))) {
      throw Error(`Degenerate material triangle ${t}`);
    }
    if (minor < minorMin) { minorMin = minor; minorTriangle = t; minorArea = areaRatio; }
    samples.push({ value: major - 1, area });
    totalArea += area;
    if (!peak || major > peak.major) {
      peak = { major, triangle: t, vertices: [a, b, c], warp: Math.sqrt(uu) - 1, weft: Math.sqrt(vv) - 1,
        logPrincipal: [Math.log(major), Math.log(minor)],
        angleFromWarpDeg: gap === 0 ? null : Math.atan2(2 * uv, uu - vv) * 90 / Math.PI,
        shearCos: uv / Math.sqrt(uu * vv) };
    }
  }
  if (!peak) throw Error("No membrane triangles");
  samples.sort((p, q) => p.value - q.value);
  const pct = value => Number((100 * value).toFixed(2)) + 0; // normalize -0 at display precision
  const at = q => pct(samples[Math.floor(q * samples.length)].value);
  let area = 0;
  const area95 = samples.find(el => (area += el.area) >= 0.95 * totalArea);
  return { p50: at(0.5), p95: at(0.95), areaP95: pct(area95.value), max: pct(peak.major - 1),
    minimum: { change: pct(minorMin - 1), triangle: minorTriangle, areaRatio: minorArea },
    peak: { triangle: peak.triangle, vertices: peak.vertices, warp: pct(peak.warp), weft: pct(peak.weft),
      logPrincipal: peak.logPrincipal, angleFromWarpDeg: peak.angleFromWarpDeg, shearCos: +peak.shearCos.toFixed(5) } };
}

/** Measure bulk cloth properties (areal density kg/m², mean bending rigidity N·m, warp stiffness N/m) from a model. */
export function fabricMetrics(model) {
  let area = 0, mass = 0;
  for (let t = 0; t < model.triArea.length; t++) area += model.triArea[t];
  for (let i = 0; i < model.mass.length; i++) mass += model.mass[i];
  const areal = area > 0 ? mass / area : 0.25;
  let bending = model.bending ?? 1e-5;
  if (model.hingeBending && model.hingeBending.length > 0) {
    let sum = 0;
    for (let h = 0; h < model.hingeBending.length; h++) sum += model.hingeBending[h];
    bending = sum / model.hingeBending.length;
  }
  const q00 = model.materials?.[0]?.q?.[0]?.[0] ?? 10000;
  const isLeather = areal >= 0.65 && bending >= 2e-4;
  const isHeavy = areal >= 0.30 && bending >= 7e-5;
  return { areal, bending, q00, stiffRatio: q00 / Math.max(areal, 0.02), isLeather, isHeavy };
}

/**
 * Reconstruct exact Discrete Shells hinge data (`hingeDihedralWeight`, `hingeOrient`, `hingeRest`) from the flat
 * pattern chart (`mesh_triangles` + `mesh_pattern_mm` + `weld`), matching `crates/ftx-drape/src/elements.rs`.
 * Returns null if the export lacks pattern arrays or any hinge cannot be matched cleanly.
 */
export function reconstructDiscreteShells(header, blob, model) {
  const H = model.hinges ? model.hinges.length / 4 : 0;
  if (H === 0) return null;
  if (!header.arrays?.mesh_triangles || !header.arrays.mesh_pattern_mm) return null;
  const view = liveArrayReader(blob, header.arrays);
  const meshTris = view("mesh_triangles", Uint32Array);
  const flatMm = view("mesh_pattern_mm", Float32Array);
  const weld = model.weld;
  const nVerts = Math.max(1, model.n);
  // Map unordered welded edge (lo * nVerts + hi) -> incident flat-pattern triangles { s0, s1, opp, len, area, cross }
  const edgeMap = new Map();
  for (let t = 0; t < meshTris.length; t += 3) {
    const m = [meshTris[t], meshTris[t + 1], meshTris[t + 2]];
    const s = weld ? [weld[m[0]], weld[m[1]], weld[m[2]]] : m;
    for (let e = 0; e < 3; e++) {
      const a = m[e], b = m[(e + 1) % 3], c = m[(e + 2) % 3];
      const sa = s[e], sb = s[(e + 1) % 3], sc = s[(e + 2) % 3];
      const ax = flatMm[2 * a] * 1e-3, ay = flatMm[2 * a + 1] * 1e-3;
      const bx = flatMm[2 * b] * 1e-3, by = flatMm[2 * b + 1] * 1e-3;
      const cx = flatMm[2 * c] * 1e-3, cy = flatMm[2 * c + 1] * 1e-3;
      const ex = bx - ax, ey = by - ay;
      const cross = ex * (cy - ay) - ey * (cx - ax);
      const area = 0.5 * Math.abs(cross);
      const len = Math.hypot(ex, ey);
      const lo = Math.min(sa, sb), hi = Math.max(sa, sb);
      const key = lo * nVerts + hi;
      let list = edgeMap.get(key);
      if (!list) { list = []; edgeMap.set(key, list); }
      list.push({ s0: sa, s1: sb, opp: sc, len, area, cross });
    }
  }
  const hingeDihedralWeight = new Float32Array(H);
  const hingeOrient = new Float32Array(H);
  const hingeRest = new Float32Array(H);
  for (let h = 0; h < H; h++) {
    const v0 = model.hinges[4 * h], v1 = model.hinges[4 * h + 1];
    const v2 = model.hinges[4 * h + 2], v3 = model.hinges[4 * h + 3];
    const key = Math.min(v0, v1) * nVerts + Math.max(v0, v1);
    const list = edgeMap.get(key);
    if (!list) return null;
    const t0 = list.find(e => e.opp === v2);
    const t1 = list.find(e => e.opp === v3 && e !== t0);
    if (!t0 || !t1 || !(t0.len > 0 && t1.len > 0 && t0.area > 0 && t1.area > 0)) return null;
    const common = t0.len === t1.len ? t0.len : (t0.area + t1.area) / (t0.area / t0.len + t1.area / t1.len);
    const wd = model.hingeWeight[h] * common * common;
    if (!Number.isFinite(wd) || !(wd > 0)) return null;
    hingeDihedralWeight[h] = wd;
    // Signed cross of (p(v1) - p(v0)) × (p(v2) - p(v0)); flip sign if mesh half-edge ran v1 -> v0.
    const cross0 = t0.s0 === v0 && t0.s1 === v1 ? t0.cross : -t0.cross;
    hingeOrient[h] = cross0 >= 0 ? 1 : -1;
    hingeRest[h] = 0;
  }
  return { hingeDihedralWeight, hingeOrient, hingeRest };
}

/**
 * Upgrade legacy baked garments (`axis_aligned` with `compression=[1,1]` and `quadratic` bending) to the production
 * `principal` compression-softening + `discrete_shells` dihedral bending model so fabric drapes fold and buckle like
 * real woven cloth / leather instead of stiff rubber sheets. Garments already baked with `principal` +
 * `discrete_shells` (e.g. `sundress`) pass through untouched.
 */
export function upgradeLegacyClothModel(header, blob, model) {
  const comp = legacyCompression(header);
  const needsBend = model.bendingModel !== "discrete_shells";
  if (comp === null && !needsBend) return model;
  const next = { ...model };
  if (comp !== null) {
    next.compressionModel = "principal";
    next.materials = model.materials.map(m => ({
      ...m,
      compression: [comp, comp],
      // Keep the production blend width. Widening it makes the preview artificially
      // stiff on the compressive side before a fold starts.
      transition: m.transition ?? 0.001,
    }));
  }
  if (needsBend) {
    const ds = reconstructDiscreteShells(header, blob, model);
    if (ds) {
      next.bendingModel = "discrete_shells";
      next.hingeDihedralWeight = ds.hingeDihedralWeight;
      next.hingeOrient = ds.hingeOrient;
      next.hingeRest = ds.hingeRest;
    }
  }
  return next;
}

/** Typed views of an `ftx-live-garment/1` export (header JSON + little-endian blob). */
export function garmentModel(header, blob) {
  const arr = liveArrayReader(blob, header.arrays);
  const f = name => arr(name, Float32Array);
  const u = name => arr(name, Uint32Array);
  const n = header.counts?.vertices ?? f("x").length / 3;
  return {
    n,
    x: f("x"), v: f("v"), mass: f("mass"),
    tris: u("tri_v"), triArea: f("tri_area"), triG: f("tri_g"), triMat: u("tri_material"),
    materials: header.materials,
    hinges: u("hinge_v"), hingeK: f("hinge_k"), hingeWeight: f("hinge_weight"),
    hingeBending: f("hinge_bending"), bending: header.bending,
    // the production models (serde snake_case): axis_aligned | principal, quadratic | discrete_shells
    compressionModel: header.compression_model ?? "axis_aligned", bendingModel: header.bending_model ?? "quadratic",
    hingeRest: f("hinge_rest_angle"), hingeDihedralWeight: f("hinge_dihedral_weight"), hingeOrient: f("hinge_orient"),
    elastics: u("elastic_v"), elasticRest: f("elastic_rest"), elasticEa: f("elastic_ea"),
    weld: u("weld"),
  };
}

/** Is WebGPU usable here with the limits the engine needs? Resolves to an adapter or null. */
export async function webGpuAdapter() {
  if (typeof navigator === "undefined" || !navigator.gpu) return null;
  try {
    const adapter = await navigator.gpu.requestAdapter({ powerPreference: "high-performance" });
    if (!adapter) return null;
    const l = adapter.limits;
    if (l.maxStorageBuffersPerShaderStage < 8 || l.maxComputeWorkgroupStorageSize < 16384 || l.maxComputeInvocationsPerWorkgroup < 256) return null;
    return adapter;
  } catch {
    return null;
  }
}

// Default damping bounds: aerodynamic drag scales inversely with √(areal density) so gossamer silk loses flutter
// swiftly while heavy wool and leather keep natural drape weight, while internal Rayleigh damping (strictly invariant
// to rigid body motion, cloth-gpu.mjs) dissipates high-frequency stretch/bend oscillation without molasses drag.
function defaultFabricDamping(stats) {
  const damping = Math.min(8.0, Math.max(2.6, 3.6 * Math.sqrt(0.20 / Math.max(stats.areal, 0.03))));
  const rayleighMem = stats.stiffRatio > 1e5 ? 0.0012 : 0.0018;
  const rayleighBend = stats.isLeather ? 0.008 : stats.isHeavy ? 0.004 : stats.bending < 1e-5 ? 0.0012 : 0.002;
  return { damping, rayleighMem, rayleighBend };
}

function defaultSweeps(model, stats) {
  if (model.n <= 1500 && stats.stiffRatio > 1e5) return 18;
  if (model.n <= 1500) return 14;
  return 12;
}

// The saved production mesh stops at a fan across each wrist. For sleeve
// contact, replace just those fans with the hands already on the posed form
// (spec 05, Full). Keep the session's original indexing for IPC. The GPU
// skins the rows directly, including the other caps, as in body-gpu.mjs.
export function sleeveCollider(rig) {
  const { collision: col, display } = rig.surfaces;
  const { k, vertices } = col;
  const dominant = (s, i) => {
    let best = i * k;
    for (let j = best + 1; j < (i + 1) * k; j++) if (s.weights[j] > s.weights[best]) best = j;
    return s.bones[best];
  };
  const caps = new Set(col.derived?.filter(i => rig.bones[dominant(col, i)].name.startsWith("lowerarm")));
  if (!caps.size) return col;
  if (caps.size !== 2 || !display || display.k !== k) throw Error("Cannot match the form's two wrist caps");

  // Rows on the same ring must coincide under every pose, not just at rest.
  const key = (s, i) => [s.rest.subarray(3*i, 3*i+3), s.bones.subarray(k*i, k*i+k), s.weights.subarray(k*i, k*i+k)].join("|");
  const ring = new Map(), boundary = new Set(), tris = [];
  for (let t = 0; t < col.tris.length; t += 3) {
    const a = col.tris[t], b = col.tris[t+1], c = col.tris[t+2];
    if (caps.has(a) || caps.has(b) || caps.has(c)) {
      const [u, v] = caps.has(a) ? [b, c] : caps.has(b) ? [c, a] : [a, b];
      ring.set(key(col, u), u);
      ring.set(key(col, v), v);
      boundary.add(u * vertices + v);
    } else tris.push(a, b, c);
  }
  const handBones = new Uint8Array(rig.bones.length);
  rig.bones.forEach(({ name, parent }, i) => {
    handBones[i] = name.startsWith("wrist.") ? 1 : handBones[parent] ?? 0;
  });
  const hand = new Uint8Array(display.vertices);
  for (let i = 0; i < hand.length; i++) hand[i] = handBones[dominant(display, i)];
  const ids = new Map(), added = [], slots = [...caps];
  const handStart = tris.length;
  const index = i => {
    if (ids.has(i)) return ids.get(i);
    // Reuse the two removed cap centres before appending new rows.
    const v = hand[i] ? (slots[added.length] ?? vertices + added.length - slots.length) : ring.get(key(display, i));
    if (v === undefined) throw Error("The hand does not meet the collision wrist");
    if (hand[i]) added.push(i);
    ids.set(i, v);
    return v;
  };
  for (let t = 0; t < display.tris.length; t += 3) {
    const a = display.tris[t], b = display.tris[t+1], c = display.tris[t+2];
    if (!(hand[a] || hand[b] || hand[c])) continue;
    tris.push(index(a), index(b), index(c));
    if (hand[a] + hand[b] + hand[c] === 1) {
      const [u, v] = hand[a] ? [b, c] : hand[b] ? [c, a] : [a, b];
      if (!boundary.delete(index(u) * vertices + index(v))) throw Error("Inconsistent wrist edge on the posed hand");
    }
  }
  if (!ring.size || boundary.size) throw Error("Incomplete hand at the collision wrist");
  const rows = vertices + added.length - slots.length;
  const extend = (name, stride) => {
    const out = new col[name].constructor(rows * stride);
    out.set(col[name].subarray(0, vertices * stride));
    for (const v of added) out.set(display[name].subarray(v * stride, (v+1) * stride), ids.get(v) * stride);
    return out;
  };
  return { vertices: rows, rows, k, handStart, tris: Uint32Array.from(tris), base: extend("base", 3),
    rest: extend("rest", 3), bones: extend("bones", k), weights: extend("weights", k) };
}

// The IPC session still ends at the wrists. Before displaying its result,
// test both directions of edge/face piercing on the extra skin. This is a
// discrete intersection check, with no clearance or swept-contact claim.
export function handCrossing(surface, transforms, cloth, tris) {
  if (surface.handStart === undefined) return false;
  function faces(points, indices) {
    const rows = [];
    const at = i => points.subarray(3*i, 3*i+3);
    for (let t = 0; t < indices.length; t += 3) {
      const a = at(indices[t]), b = at(indices[t+1]), c = at(indices[t+2]);
      rows.push({ a, b, c, x0: Math.min(a[0],b[0],c[0]), x1: Math.max(a[0],b[0],c[0]),
        y0: Math.min(a[1],b[1],c[1]), y1: Math.max(a[1],b[1],c[1]),
        z0: Math.min(a[2],b[2],c[2]), z1: Math.max(a[2],b[2],c[2]) });
    }
    return rows.sort((a, b) => a.x0 - b.x0);
  }
  function side(a, b, c, p) {
    const x = b[0]-a[0], y = b[1]-a[1], z = b[2]-a[2];
    const u = c[0]-a[0], v = c[1]-a[1], w = c[2]-a[2];
    return (y*w-z*v)*(p[0]-a[0]) + (z*u-x*w)*(p[1]-a[1]) + (x*v-y*u)*(p[2]-a[2]);
  }
  function pierces(p, q, { a, b, c }) {
    const s = side(a,b,c,p), t = side(a,b,c,q);
    if (s*t > 0 || (s === 0 && t === 0)) return false;
    const u = side(p,q,a,b), v = side(p,q,b,c), w = side(p,q,c,a);
    return Math.min(u,v,w) >= 0 || Math.max(u,v,w) <= 0;
  }
  const hits = (f, g) => pierces(f.a,f.b,g) || pierces(f.b,f.c,g) || pierces(f.c,f.a,g);
  const hands = faces(skin(surface, transforms), surface.tris.subarray(surface.handStart));
  let start = 0;
  for (const f of faces(cloth, tris)) {
    while (start < hands.length && hands[start].x1 < f.x0) start++;
    for (let j = start; j < hands.length && hands[j].x0 <= f.x1; j++) {
      const g = hands[j];
      if (g.x1 < f.x0 || g.y1 < f.y0 || g.y0 > f.y1 || g.z1 < f.z0 || g.z0 > f.z1) continue;
      if (hits(f,g) || hits(g,f)) return true;
    }
  }
  return false;
}

export class LiveEngine {
  /**
   * @param {GPUAdapter} adapter
   * @param {{weights?: ArrayBuffer, body: {header: object, bin: Uint8Array}, garment: {header: object, bin: Uint8Array},
   *   solver?: "vbd"|"nedo", dt?: number, iterations?: number, polish?: number, measure?: boolean, substeps?: number,
   *   selfContact?: object|false|null, handContact?: boolean, strainRegularization?: number}} o
   *   solver: vertex block descent by default; NeDO (weights required) when asked for, guarded and polished by
   *   `polish` block-descent sweeps (cloth-gpu.mjs). Both solve the same incremental potential: the same damping,
   *   friction and cloth-cloth contact.
   */
  static async create(adapter, o) {
    const device = await adapter.requestDevice({ label: "ftx-live" });
    try {
      const engine = new LiveEngine(device, o, o.weights ? await parseFtxnedo(o.weights) : null);
      await engine.ready;
      return engine;
    } catch (error) {
      device.destroy();  // a figure that could not start holds no GPU memory
      throw error;
    }
  }

  constructor(device, o, weights) {
    this.device = device;
    this.destroyed = false;
    this.lost = false;
    this.failure = null;
    device.lost.then(info => { this.lost = info; });
    this.rig = parseRig(o.body.header, o.body.bin);
    this.poser = new Poser(this.rig, { maxSpeed: o.maxSpeed ?? 1 });
    const rawModel = garmentModel(o.garment.header, o.garment.bin);
    this.model = o.legacyConstitutive === true ? rawModel : upgradeLegacyClothModel(o.garment.header, o.garment.bin, rawModel);
    const stats = fabricMetrics(this.model);
    const defaults = defaultFabricDamping(stats);
    const sweeps = defaultSweeps(this.model, stats);
    const contact = o.garment.header.contact ?? {};
    this.dt = o.dt ?? 1 / 300;
    this.substeps = o.substeps ?? 5;
    this.solver = o.solver ?? "vbd";
    // Trousers trailed a lifted knee by 24 mm. Letting the whole garment turn once a substep brings that to 6 and helps
    // the sundress a little (ftx-x0vx). The turn itself costs nothing measurable, but trousers that keep up with the leg
    // take longer to solve, so these garments do one sweep less. The dolman stays within 2 mm without it.
    const turn = o.turn ?? (this.solver === "vbd" && this.model.n > 3000);
    // Smoothed lagged friction treats slip below ε_v·h per step as sticking, so a resting garment can creep at up to
    // about ε_v: the production session's ε_v (1 mm/s for these garments). NeDO used to keep the 1 cm/s it was trained
    // with (upstream friction_eps 0.01), and a held garment crept at up to that speed.
    const frictionEpsV = o.frictionEpsV ?? contact.friction_eps_v_m_s ?? 0.01;
    const defaultSelfK = Math.max(20000, Math.round(2.5 * stats.q00));
    const selfContact = o.selfContact === false || o.selfContact === null
      ? null
      : { penaltyRadius: 3e-3, penaltyStiffness: defaultSelfK, ...o.selfContact };
    // Only counter the softening we introduced for coarse legacy cloth. At
    // E:E = compression the extra stress reaches the scale of the unsoftened
    // response. This is a preview choice, never an IPC material parameter.
    const compression = o.legacyConstitutive === true ? null : legacyCompression(o.garment.header);
    this.sim = new ClothSim(device, this.model, {
      strainRegularization: o.strainRegularization ?? (compression === null ? 0 : 1 / compression ** 2),
      solver: this.solver, dt: this.dt,
      iterations: o.iterations ?? (this.solver === "vbd" ? sweeps - (turn ? 1 : 0) : undefined),
      polish: o.polish ?? (this.solver === "nedo" ? sweeps : undefined),
      measure: o.measure, maxStep: o.maxStep, coarse: o.coarse, limitPrediction: true,
      // The light boleros shook while they hung (ftx-1dou). The larger garments hang still without this, and the
      // sundress and trousers lagged up to 1.6 times as far behind a moving body with it (docs/live-cloth-plan.md).
      steady: o.steady ?? this.model.n <= 1500,
      turn,
      damping: o.damping ?? defaults.damping,
      rayleighMem: o.rayleighMem ?? defaults.rayleighMem,
      rayleighBend: o.rayleighBend ?? defaults.rayleighBend,
      gravity: o.garment.header.gravity ?? [0, 0, -9.81],
      contact: { radius: o.contactRadius ?? Math.max(2e-3, contact.body_offset_m ?? 0), stiffness: o.contactStiffness ?? 20000,  // stiffness experiment (docs/live-cloth-plan.md): 1000 N/m let a rising arm push 3 mm in, 5000 kept +0.07 mm, 20000 +1.39 mm
        friction: contact.friction ?? 0.4, eps: frictionEpsV * this.dt },
      nedo: weights ? { W: weights.W, D: weights.D, params: weights.params, eps: weights.header.layer_norm_eps, initialScale: weights.header.initial_scale } : undefined,
      // Cloth-cloth contact (self-gpu.mjs), at the production session's own cloth thickness where it simulates self
      // contact (else 1 mm), on by default for both solvers (`selfContact: false` turns it off) as penalty planes
      // inside the solve, 3 mm and 20,000 N/m (the body contact's stiffness): with them the bolero's arms up to 90° and
      // down again ended with no cloth edge through the cloth (10 without), 7 mm RMS from production. Cutting the
      // solved step back with DAT as well (`truncate: true`) tore triangles and left more crossings (43); NeDO without
      // any cloth-cloth contact passed cloth through cloth (docs/live-cloth-plan.md, Measurements).
      selfContact: selfContact ? { thickness: contact.self?.thickness_m ?? 1e-3, ...selfContact } : null,
    });
    const sleeves = o.garment.header.display?.pieces?.some(p => p.id.includes("sleeve"));
    const col = (o.handContact ?? sleeves) ? sleeveCollider(this.rig) : this.rig.surfaces.collision;
    this.contactSurface = col;
    // the collision surface's own rows (the extra source rows only feed derived vertices)
    const rows = col.vertices;
    const rest = col.rest.subarray(0, 3 * rows);
    let lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
    for (let i = 0; i < col.base.length; i += 3) for (let a = 0; a < 3; a++) { lo[a] = Math.min(lo[a], col.base[i + a]); hi[a] = Math.max(hi[a], col.base[i + a]); }
    // room for raised arms: the reach of the arms around the shoulders
    const reach = 0.45;
    lo = lo.map((v, a) => v - (a === 2 ? 0.05 : reach));
    hi = hi.map((v, a) => v + reach);
    this.collider = new BodyCollider(device, {
      rest, tris: col.tris, bones: col.bones.subarray(0, rows * col.k), weights: col.weights.subarray(0, rows * col.k),
      k: col.k, boneCount: this.rig.bones.length,
    }, { cell: 0.03, margin: 0.02, bounds: { lo, hi } });
    this.collider.attach(this.sim);
    this.ring = Array.from({ length: 3 }, () => ({
      buffer: device.createBuffer({ size: this.model.n * 16 + 8, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST }), busy: false,
    }));
    this.latest = { positions: Float32Array.from(this.model.x), frame: -1, time: 0 };
    this.waiting = null;  // the frame before `latest`, while it has not been drawn
    this.drawn = -1;      // the last frame nextFrame() handed out
    this.frame = 0;
    this.clothTime = 0;
    this.inFlight = 0;  // frames submitted and not yet finished on the GPU
    this.ready = Promise.all([this.sim.ready, this.collider.ready]);
  }

  /** Bone transforms of the current pose (for drawing the form with the same skin). */
  transforms() { return forwardKinematics(this.rig, this.poser.deltas()).transforms; }

  /** Lower bound on the pair penalty target in motion, independent of the IPC configuration. */
  get layerOffsetMm() { return this.sim.self ? this.sim.self.params.thickness * 1000 : null; }

  // The body buffers store a sweep. After a change we must encode the first
  // stationary frame too, or the previous movement and its friction repeat.
  // Cloth queries still run every substep, even on a reused body grid.
  encodeBody(encoder, transforms = this.transforms()) {
    const pose = packTransforms(transforms);
    const same = this.lastBodyPose?.length === pose.length && pose.every((x, i) => x === this.lastBodyPose[i]);
    if (same && this.bodyStill && this.bodySubsteps === this.substeps) return;
    this.collider.setPose(pose, this.substeps);
    this.collider.encodeFrame(encoder);
    this.bodyStill = !this.lastBodyPose || same;
    this.lastBodyPose = pose;
    this.bodySubsteps = this.substeps;
  }

  // GPU work can finish while all three mappings are pending. Every submitted
  // pose needs its own coordinates and contact flags, including the last one.
  availableSlot() {
    if (this.destroyed || this.lost || this.failure || this.inFlight >= 2) return;
    return this.ring.find(r => !r.busy);
  }

  canStep() { return !!this.availableSlot(); }

  // The queue may be idle one task before the last mapAsync publishes its
  // positions and contact flags. Don't certify the previous frame in that gap.
  readbacksComplete() { return !this.inFlight && this.ring.every(r => !r.busy); }

  /** Called after the last step of a batch, outside the interactive loop. */
  async finishFrames() {
    await this.device.queue.onSubmittedWorkDone();
    await Promise.all(this.ring.map(r => r.readback));
    if (this.failure || this.lost) throw new Error(this.failure ?? this.lost.message);
  }

  /** Called on a checked pose, never on the per-frame path. */
  strain(positions) { return materialStrain(positions, this.model); }

  crossesHand(positions, transforms) {
    return handCrossing(this.contactSurface, transforms, positions, this.model.tris);
  }

  // Both contact flags travel with the coordinates from the same submission.
  // They persist across substeps and settling frames.
  stageFrame(enc, slot) {
    const bytes = this.model.n * 16;
    enc.copyBufferToBuffer(this.sim.x, 0, slot.buffer, 0, bytes);
    enc.copyBufferToBuffer(this.collider.dropped, 0, slot.buffer, bytes, 4);
    if (this.sim.self) enc.copyBufferToBuffer(this.sim.self.overflow, 4, slot.buffer, bytes + 4, 4);
  }

  async readFrame(slot, frame, time) {
    slot.busy = true;
    try {
      await slot.buffer.mapAsync(GPUMapMode.READ);
      if (this.destroyed || this.lost || this.failure) return;
      const n = this.model.n, data = slot.buffer.getMappedRange();
      const drops = new Uint32Array(data, n * 16, 2);
      if (drops[0]) this.failure = "Body contact grid overflow. The cloth simulation stopped before displaying an unreliable pose.";
      else if (drops[1]) this.failure = "Cloth contact overflow. The cloth simulation stopped before displaying an unreliable pose.";
      if (this.failure || frame < this.latest.frame) return;
      const raw = new Float32Array(data, 0, n * 4);
      // Validate the whole frame before touching the reused display array.
      for (let i = 0; i < raw.length; i += 4) {
        if (!Number.isFinite(raw[i]) || !Number.isFinite(raw[i + 1]) || !Number.isFinite(raw[i + 2])) {
          this.failure = "The cloth simulation stopped because a vertex position was not finite.";
          return;
        }
      }
      if (this.latest.frame > this.drawn) this.waiting = this.latest;
      const out = this.latest.frame < 0 || this.waiting === this.latest ? new Float32Array(3 * n) : this.latest.positions;
      for (let i = 0; i < n; i++) {
        out[3 * i] = raw[4 * i]; out[3 * i + 1] = raw[4 * i + 1]; out[3 * i + 2] = raw[4 * i + 2];
      }
      this.latest = { positions: out, frame, time };
    } catch (error) {
      if (!this.destroyed && !this.lost) this.failure ??= `Could not read the simulated cloth. ${error.message}`;
    } finally {
      if (slot.buffer.mapState === "mapped") slot.buffer.unmap();
      slot.busy = false;
    }
  }

  /**
   * The frame to draw at this refresh. Two can finish between refreshes: the older one is drawn now and the newer at the
   * next refresh, so none is skipped and the picture is at most one frame late. `latest` is always the newest.
   */
  nextFrame() {
    const next = this.waiting ?? this.latest;
    this.waiting = null;
    this.drawn = next.frame;
    return next;
  }

  /**
   * Let the exported drape come to rest on this engine's contact model before anyone sees it: `frames` frames at the
   * current pose with the velocity cleared after every substep, so the cloth creeps onto the form (held by friction)
   * instead of falling and sliding, then `freeFrames` ordinary frames so it also finds its rest with momentum (the
   * trousers, hung from their waistband, sagged 4 mm in the first 0.4 s after the creeping part alone, then stopped).
   * The production drape rests partly on body-vertex-against-cloth-face contacts that the live model (cloth vertices
   * and edge midpoints against the body) does not have, so it settles a few millimetres.
   * Resolves with the settled positions when the GPU is done; the figure's cloth time (`clothTime`) does not advance.
   */
  async settle(frames = 20, freeFrames = 20, checked = () => false) {
    if (this.failure) throw new Error(this.failure);
    const { device, sim } = this;
    const S = this.substeps;
    for (let f = 0; f < frames + freeFrames; f++) {
      if (this.destroyed || this.lost) return this.latest.positions;
      const enc = device.createCommandEncoder({ label: `live settle ${f}` });
      this.encodeBody(enc);
      for (let s = 0; s < S; s++) {
        const pass = enc.beginComputePass();
        sim.encodeSubstep(pass, s, true);
        pass.end();
        if (f < frames) enc.clearBuffer(sim.v);
      }
      device.queue.submit([enc.finish()]);
      if (f % 5 === 4) {
        await device.queue.onSubmittedWorkDone();  // keep the queue short on a slow GPU
        if (this.destroyed || this.lost) return this.latest.positions;
        // The caller has a confirmed IPC endpoint at this same pose. Still
        // read the GPU contact flags before handing the buffers back.
        if (checked()) break;
      }
    }
    await device.queue.onSubmittedWorkDone();
    if (this.destroyed || this.lost) return this.latest.positions;
    const slot = this.ring.find(r => !r.busy);
    if (!slot) throw new Error("No staging buffer available for the settled cloth.");
    const enc = device.createCommandEncoder({ label: "settled cloth" });
    this.stageFrame(enc, slot);
    device.queue.submit([enc.finish()]);
    await this.readFrame(slot, -1, 0);
    if (this.failure) throw new Error(this.failure);
    return this.latest.positions;
  }

  /**
   * Advance one display frame: the form moves from its last pose to the poser's current one over `substeps`
   * substeps of `dt`. Returns false without advancing if the queue or readback ring is full, otherwise submits and
   * returns true at once. Positions arrive in `latest` when the GPU is done.
   * A viewer retaining the current pose for delayed readbacks can supply that same transforms() result.
   */
  step(transforms) {
    const slot = this.availableSlot();
    if (!slot) return false;
    const { device } = this;
    const S = this.substeps;
    const enc = device.createCommandEncoder({ label: `live frame ${this.frame}` });
    this.encodeBody(enc, transforms);
    const pass = enc.beginComputePass();
    for (let s = 0; s < S; s++) this.sim.encodeSubstep(pass, s);
    pass.end();
    const frame = this.frame++;
    this.clothTime += S * this.dt;
    this.stageFrame(enc, slot);
    device.queue.submit([enc.finish()]);
    this.inFlight++;
    device.queue.onSubmittedWorkDone().then(() => { this.inFlight--; }, () => { this.inFlight--; });
    slot.readback = this.readFrame(slot, frame, this.clothTime);
    return true;
  }

  /** Sync production-refined positions (m, 3·n) back into GPU buffers so future drags start from the exact state. */
  syncPositions(x3) {
    if (this.destroyed || this.lost || this.failure) return;
    const copy = Float32Array.from(x3);
    this.sim.setPositions(copy);
    const synced = this.frame++;
    this.latest = { positions: copy, frame: synced, time: this.clothTime };
    this.waiting = null;
  }

  /** Telemetry: contact clearance, speed, NeDO state (reads back; call a few times a second at most). */
  diagnostics() { return this.sim.diagnostics(); }

  destroy() {
    if (this.destroyed) return;
    this.destroyed = true;
    for (const r of this.ring) r.buffer.destroy();
    this.collider.destroy();
    this.sim.destroy();
    this.device.destroy();
  }
}
