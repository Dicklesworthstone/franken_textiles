// Cloth-cloth contact for the live cloth on WebGPU (cloth-gpu.mjs), two parts:
//
//  - Divide-and-Truncate (DAT, a port of crates/ftx-drape/src/nedo/dat.rs after zhojyu/nedo
//    nedo/collision/{dat,separators}.py, Apache-2.0): each displacement (VBD result or NeDO predictor, updates
//    and final polish) is cut, per vertex, to a fraction that keeps every nearby vertex-triangle and edge-edge pair on its
//    own side of a certified separating plane with the cloth's half thickness to spare (dat.rs vt_division_plane,
//    ee_division_plane, plane_truncation_t; fractions combined by atomicMin on the f32 bits, which order like the
//    numbers for t in [0, 1]).
//  - a lagged penalty ½·k·max(0, r − d)² between a vertex or an edge anchor and another cloth triangle
//    at the substep's start, with equal and opposite reactions on the two primitives.
//
// Candidate pairs come from a hashed grid built every substep from each cloth triangle's box swept from its position
// at the substep's start to its inertial prediction. Queries sweep the whole edge over the same interval.
// DAT allows each vertex to move up to R = ½·γ·q from its own swept segment, so the grid covers both budgets
// plus the two half-gaps. Unlike a sphere around the start, the segment lets cloth carried by a
// moving arm keep its speed.
//
// Buffers: `grid` = [bucket offsets (H + 1) | entries]; trunc (n fractions, atomicMin as u32 bits); applied (n vec4,
// the displacement each vertex takes, read by the predictor's and NeDO's apply passes).
//
// The body wins a squeeze: the form is kinematic, so cloth caught between it and another layer cannot satisfy both
// contacts. Within `band` of its body contact plane, the outward part of a vertex's step is never truncated (only the
// tangential and inward parts are), so the form pushes cloth ahead of it even through another layer, instead of
// overtaking it and showing through.

const COMMON = /* wgsl */ `
struct SelfParams { n: u32, T: u32, E: u32, mask: u32, capacity: u32, edgeList: u32, band: f32, points: u32,
  cell: f32, pad: f32, query: f32, budget: f32, margin: f32, gamma: f32, penaltyR: f32, penaltyK: f32,
  thickness: f32 };
fn cellOf(p: vec3f, c: f32) -> vec3i { return vec3i(floor(p / c)); }
fn bucket(c: vec3i, mask: u32) -> u32 {
  let u = bitcast<vec3u>(c);
  return ((u.x * 73856093u) ^ (u.y * 19349663u) ^ (u.z * 83492791u)) & mask;
}
`;

// A triangle's swept box (start and predicted end), grown by the grid pad.
const SWEPT = /* wgsl */ `
fn sweptBox(t: u32) -> array<vec3f, 2> {
  let v = tri[t].xyz;
  let a0 = xPrev[v.x].xyz; let b0 = xPrev[v.y].xyz; let c0 = xPrev[v.z].xyz;
  let a1 = xt[v.x].xyz; let b1 = xt[v.y].xyz; let c1 = xt[v.z].xyz;
  let lo = min(min(min(a0, b0), min(c0, a1)), min(b1, c1)) - vec3f(S.pad);
  let hi = max(max(max(a0, b0), max(c0, a1)), max(b1, c1)) + vec3f(S.pad);
  return array<vec3f, 2>(lo, hi);
}`;

const CLEAR = COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(2) var<storage, read_write> cursor: array<atomic<u32>>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  if (gid.x <= S.mask) { atomicStore(&counts[gid.x], 0u); atomicStore(&cursor[gid.x], 0u); }
}`;

const COUNT = COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read> tri: array<vec4u>;
@group(0) @binding(2) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(3) var<storage, read> xt: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> counts: array<atomic<u32>>;
${SWEPT}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let t = gid.x;
  if (t >= S.T) { return; }
  let box = sweptBox(t);
  let c0 = cellOf(box[0], S.cell); let c1 = cellOf(box[1], S.cell);
  for (var z = c0.z; z <= c1.z; z++) { for (var y = c0.y; y <= c1.y; y++) { for (var x = c0.x; x <= c1.x; x++) {
    atomicAdd(&counts[bucket(vec3i(x, y, z), S.mask)], 1u);
  } } }
}`;

const SCAN = COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read> counts: array<u32>;
@group(0) @binding(2) var<storage, read_write> grid: array<u32>;
var<workgroup> partial: array<u32, 256>;
@compute @workgroup_size(256)
fn main(@builtin(local_invocation_index) li: u32) {
  let n = S.mask + 1u;
  let chunk = (n + 255u) / 256u;
  let a = li * chunk;
  let b = min(a + chunk, n);
  var s = 0u;
  for (var i = a; i < b; i++) { s += counts[i]; }
  partial[li] = s;
  workgroupBarrier();
  if (li == 0u) {
    var run = 0u;
    for (var k = 0u; k < 256u; k++) { let v = partial[k]; partial[k] = run; run += v; }
    grid[n] = run;
  }
  workgroupBarrier();
  var run = partial[li];
  for (var i = a; i < b; i++) { grid[i] = run; run += counts[i]; }
}`;

const FILL = COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read> tri: array<vec4u>;
@group(0) @binding(2) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(3) var<storage, read> xt: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> cursor: array<atomic<u32>>;
@group(0) @binding(5) var<storage, read_write> grid: array<u32>;
@group(0) @binding(6) var<storage, read_write> overflow: array<atomic<u32>>;
${SWEPT}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let t = gid.x;
  if (t >= S.T) { return; }
  let box = sweptBox(t);
  let c0 = cellOf(box[0], S.cell); let c1 = cellOf(box[1], S.cell);
  let base = S.mask + 2u;
  for (var z = c0.z; z <= c1.z; z++) { for (var y = c0.y; y <= c1.y; y++) { for (var x = c0.x; x <= c1.x; x++) {
    let b = bucket(vec3i(x, y, z), S.mask);
    let slot = grid[b] + atomicAdd(&cursor[b], 1u);
    if (slot < S.capacity) { grid[base + slot] = t; }
    else { atomicAdd(&overflow[0], 1u); atomicStore(&overflow[1], 1u); }
  } } }
}`;

// Separators (dat.rs): certified plane between a positive and a negative point set along an axis, the maximal-gap
// choice over a few axes, the approach-weighted division point, and the truncation fraction.
const DAT_COMMON = COMMON + /* wgsl */ `
const SMALL: f32 = 1e-9;
struct Plane { n: vec3f, support: vec3f, gap: f32, ok: bool };
fn certify(raw: vec3f, pos: array<vec3f, 3>, np: u32, neg: array<vec3f, 3>, nn: u32) -> Plane {
  let l = length(raw);
  var out: Plane; out.ok = false;
  if (!(l > SMALL)) { return out; }
  let n = raw / l;
  let origin = neg[0];
  var posMin = dot(n, pos[0] - origin);
  for (var k = 1u; k < np; k++) { posMin = min(posMin, dot(n, pos[k] - origin)); }
  var negMax = 0.0; var support = neg[0];
  for (var k = 1u; k < nn; k++) { let p = dot(n, neg[k] - origin); if (p > negMax) { negMax = p; support = neg[k]; } }
  let gap = posMin - negMax;
  if (gap > 0.0) { out = Plane(n, support, gap, true); }
  return out;
}
fn certifyEither(axis: vec3f, pos: array<vec3f, 3>, np: u32, neg: array<vec3f, 3>, nn: u32) -> Plane {
  let a = certify(axis, pos, np, neg, nn);
  if (a.ok) { return a; }
  return certify(-axis, pos, np, neg, nn);
}
fn better(best: Plane, cand: Plane) -> Plane { if (cand.ok && (!best.ok || cand.gap > best.gap)) { return cand; } return best; }
fn featureCross(u: vec3f, v: vec3f) -> vec3f {
  let u2 = dot(u, u); let v2 = dot(v, v);
  if (u2 <= SMALL * SMALL || v2 <= SMALL * SMALL) { return vec3f(0.0); }
  let c = cross(u, v); let c2 = dot(c, c);
  if (c2 <= 1e-8 * u2 * v2) { return vec3f(0.0); }
  return c / sqrt(c2);
}
// Carry the interpolation weights that produced the closest point. A
// second solve using the Gram determinant can lose an entire coordinate
// on a thin fold, or apply an edge reaction to the opposite corner.
struct Closest { point: vec3f, weights: vec3f }
fn edgeWeights(i: u32, t: f32) -> vec3f {
  var w = vec3f(0.0);
  w[i] = 1.0 - t;
  w[(i + 1u) % 3u] = t;
  return w;
}
fn closestOnTri(a: vec3f, b: vec3f, c: vec3f, p: vec3f) -> Closest {
  let ab = b - a; let ac = c - a; let nrm = cross(ab, ac); let area2 = dot(nrm, nrm);
  if (area2 > 0.0) {
    let v = dot(cross(p - a, ac), nrm) / area2; let w = dot(cross(ab, p - a), nrm) / area2;
    if (min(min(1.0 - v - w, v), w) >= 0.0) { return Closest(a + ab * v + ac * w, vec3f(1.0 - v - w, v, w)); }
  }
  var best = Closest(a, vec3f(1.0, 0.0, 0.0)); var bd = dot(p - a, p - a);
  let vs = array<vec3f, 3>(a, b, c);
  for (var i = 0u; i < 3u; i++) {
    let s = vs[i]; let e = vs[(i + 1u) % 3u] - s; let l2 = dot(e, e);
    if (l2 > 0.0) {
      let t = clamp(dot(p - s, e) / l2, 0.0, 1.0);
      let q = s + e * t;
      let d = dot(p - q, p - q);
      if (d < bd) { bd = d; best = Closest(q, edgeWeights(i, t)); }
    }
  }
  return best;
}
fn closestOnSeg(p: vec3f, a: vec3f, b: vec3f) -> vec3f {
  let d = b - a; let d2 = dot(d, d);
  if (d2 <= SMALL * SMALL) { return a; }
  return a + d * clamp(dot(p - a, d) / d2, 0.0, 1.0);
}
// division point: neg support + ratio·gap·n, ratio from the two sides' approach speeds (dat.rs place_division_plane)
fn divisionPoint(pl: Plane, posApproach: f32, negApproach: f32, margin: f32) -> vec3f {
  var ratio = 0.5;
  if (pl.gap >= 2.0 * margin) {
    let total = posApproach + negApproach;
    if (total > 0.0) { ratio = negApproach / total; }
    let lo = max(0.05, margin / pl.gap);
    ratio = clamp(ratio, lo, 1.0 - lo);
  }
  return pl.support + pl.n * (ratio * pl.gap);
}
// largest fraction keeping v + t·dv at least min_dist on the positive side of (plane, n), damped by gamma
fn truncT(v: vec3f, dv: vec3f, n: vec3f, plane: vec3f, gamma: f32, minDist: f32) -> f32 {
  let s0 = dot(n, v - plane) - minDist;
  let s1 = s0 + dot(n, dv);
  if (s0 < 0.0) { return select(0.0, 1.0, s1 >= s0); }
  if (s1 >= 0.0) { return 1.0; }
  return clamp((s0 / (s0 - s1)) * gamma, 0.0, 1.0);
}
`;

const DAT_BINDINGS = /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> dx: array<vec4f>;
@group(0) @binding(3) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(4) var<storage, read> xt: array<vec4f>;
@group(0) @binding(5) var<storage, read> tri: array<vec4u>;
@group(0) @binding(6) var<storage, read> grid: array<u32>;
@group(0) @binding(7) var<storage, read_write> trunc: array<atomic<u32>>;
${SWEPT}
// An endpoint-only query can skip a sheet between the two cells. Scan
// the whole swept box, including the actual span of a stretched edge.
// Only the first cell common to both boxes needs the narrow phase.
fn visit(a: u32, b: u32) {
  let lo = min(min(xPrev[a].xyz, xPrev[b].xyz), min(xt[a].xyz, xt[b].xyz));
  let hi = max(max(xPrev[a].xyz, xPrev[b].xyz), max(xt[a].xyz, xt[b].xyz));
  let c0 = cellOf(lo, S.cell); let c1 = cellOf(hi, S.cell);
  for (var z = c0.z; z <= c1.z; z++) { for (var y = c0.y; y <= c1.y; y++) { for (var u = c0.x; u <= c1.x; u++) {
    let cell = vec3i(u, y, z);
    let h = bucket(cell, S.mask);
    let end = min(grid[h + 1u], S.capacity);
    for (var j = grid[h]; j < end; j++) {
      let t = grid[S.mask + 2u + j];
      let box = sweptBox(t);
      if (any(box[1] < lo) || any(box[0] > hi)) { continue; }
      if (any(max(c0, cellOf(box[0], S.cell)) != cell)) { continue; }
      checkPair(a, b, tri[t].xyz);
    }
  } } }
}
fn clip(v: u32, n: vec3f, plane: vec3f) {
  let t = truncT(x[v].xyz, dx[v].xyz, n, plane, S.gamma, S.margin);
  if (t < 1.0) { atomicMin(&trunc[v], bitcast<u32>(t)); }
}
// do the boxes of two primitives' current positions and motions miss each other by more than the pair thickness
// (2·margin, the gap the planes keep)?
fn apart(lo0: vec3f, hi0: vec3f, lo1: vec3f, hi1: vec3f) -> bool {
  let g = vec3f(2.0 * S.margin + 1e-6);
  return any(hi0 + g < lo1) || any(hi1 + g < lo0);
}
`;

// Vertex against cloth triangle. The query segment has two identical endpoints.
const VT = DAT_COMMON + DAT_BINDINGS + /* wgsl */ `
fn checkPair(i: u32, unused: u32, v: vec3u) {
  if (v.x == i || v.y == i || v.z == i) { return; }
  let p = x[i].xyz; let dp = dx[i].xyz;
  let a = x[v.x].xyz; let b = x[v.y].xyz; let c = x[v.z].xyz;
  let da = dx[v.x].xyz; let db = dx[v.y].xyz; let dc = dx[v.z].xyz;
  if (dot(dp, dp) == 0.0 && dot(da, da) == 0.0 && dot(db, db) == 0.0 && dot(dc, dc) == 0.0) { return; }
  let mp = length(dp); let mt = sqrt(max(max(dot(da, da), dot(db, db)), dot(dc, dc)));
  if (apart(p - vec3f(mp), p + vec3f(mp), min(min(a, b), c) - vec3f(mt), max(max(a, b), c) + vec3f(mt))) { return; }
  let pos = array<vec3f, 3>(p, p, p);
  let neg = array<vec3f, 3>(a, b, c);
  var best = certifyEither(p - closestOnTri(a, b, c, p).point, pos, 1u, neg, 3u);
  if (!(best.ok && best.gap >= 2.0 * S.margin)) {
    let fnorm = featureCross(b - a, c - a);
    best = better(best, certifyEither(fnorm, pos, 1u, neg, 3u));
    best = better(best, certifyEither(cross(fnorm, b - a), pos, 1u, neg, 3u));
    best = better(best, certifyEither(cross(fnorm, c - a), pos, 1u, neg, 3u));
    best = better(best, certifyEither(cross(fnorm, c - b), pos, 1u, neg, 3u));
  }
  if (!best.ok) { return; }
  let posApproach = max(-dot(best.n, dp), 0.0);
  let negApproach = max(max(max(dot(best.n, da), dot(best.n, db)), dot(best.n, dc)), 0.0);
  // A separating gap sufficient for every fraction of both steps needs
  // no plane. Placing one exactly at the margin can pin a tangential
  // vertex when one approach is only floating-point noise.
  if (best.gap >= 2.0 * S.margin + posApproach + negApproach) { return; }
  let plane = divisionPoint(best, posApproach, negApproach, S.margin);
  clip(i, best.n, plane);
  clip(v.x, -best.n, plane); clip(v.y, -best.n, plane); clip(v.z, -best.n, plane);
}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= S.n) { return; }
  visit(i, i);
}`;

// Edge against edge: one thread per cloth edge, the edges of the triangles in its swept box. Each
// unordered pair is handled by the edge with the smaller (lo, hi) key.
const EE = DAT_COMMON + DAT_BINDINGS + /* wgsl */ `
@group(0) @binding(8) var<storage, read> edges: array<u32>;   // the cloth's inc buffer: edge endpoints at S.edgeList
fn eePair(a0i: u32, a1i: u32, b0i: u32, b1i: u32) {
  if (b0i == a0i || b0i == a1i || b1i == a0i || b1i == a1i) { return; }
  let ka = vec2u(min(a0i, a1i), max(a0i, a1i)); let kb = vec2u(min(b0i, b1i), max(b0i, b1i));
  if (!(ka.x < kb.x || (ka.x == kb.x && ka.y < kb.y))) { return; }
  let a0 = x[a0i].xyz; let a1 = x[a1i].xyz; let b0 = x[b0i].xyz; let b1 = x[b1i].xyz;
  let da0 = dx[a0i].xyz; let da1 = dx[a1i].xyz; let db0 = dx[b0i].xyz; let db1 = dx[b1i].xyz;
  let ma = sqrt(max(dot(da0, da0), dot(da1, da1))); let mb = sqrt(max(dot(db0, db0), dot(db1, db1)));
  if (ma == 0.0 && mb == 0.0) { return; }
  if (apart(min(a0, a1) - vec3f(ma), max(a0, a1) + vec3f(ma), min(b0, b1) - vec3f(mb), max(b0, b1) + vec3f(mb))) { return; }
  let pos = array<vec3f, 3>(a0, a1, a1);
  let neg = array<vec3f, 3>(b0, b1, b1);
  // closest points of the two segments (dat.rs closest_edge_edge_st)
  let d1 = a1 - a0; let d2 = b1 - b0; let r = a0 - b0;
  let aa = dot(d1, d1); let ee = dot(d2, d2); let f = dot(d2, r);
  var s = 0.0; var t = 0.0;
  let eps = SMALL * SMALL;
  if (aa <= eps && ee <= eps) { s = 0.0; t = 0.0; }
  else if (aa <= eps) { t = clamp(f / ee, 0.0, 1.0); }
  else {
    let c = dot(d1, r);
    if (ee <= eps) { s = clamp(-c / aa, 0.0, 1.0); }
    else {
      let bb = dot(d1, d2); let den = aa * ee - bb * bb;
      if (den > 0.0) { s = clamp((bb * f - c * ee) / den, 0.0, 1.0); }
      t = (bb * s + f) / ee;
      if (t < 0.0) { t = 0.0; s = clamp(-c / aa, 0.0, 1.0); } else if (t > 1.0) { t = 1.0; s = clamp((bb - c) / aa, 0.0, 1.0); }
    }
  }
  let axis0 = (a0 + d1 * s) - (b0 + d2 * t);
  var best = certifyEither(axis0, pos, 2u, neg, 2u);
  if (!(best.ok && best.gap >= 2.0 * S.margin)) {
    best = better(best, certifyEither(featureCross(d2, d1), pos, 2u, neg, 2u));
    best = better(best, certifyEither(a0 - closestOnSeg(a0, b0, b1), pos, 2u, neg, 2u));
    best = better(best, certifyEither(a1 - closestOnSeg(a1, b0, b1), pos, 2u, neg, 2u));
    best = better(best, certifyEither(closestOnSeg(b0, a0, a1) - b0, pos, 2u, neg, 2u));
    best = better(best, certifyEither(closestOnSeg(b1, a0, a1) - b1, pos, 2u, neg, 2u));
    if (aa > eps) { best = better(best, certifyEither(axis0 - d1 * (dot(axis0, d1) / aa), pos, 2u, neg, 2u)); }
    if (ee > eps) { best = better(best, certifyEither(axis0 - d2 * (dot(axis0, d2) / ee), pos, 2u, neg, 2u)); }
  }
  if (!best.ok) { return; }
  let posApproach = max(max(-dot(best.n, da0), -dot(best.n, da1)), 0.0);
  let negApproach = max(max(dot(best.n, db0), dot(best.n, db1)), 0.0);
  if (best.gap >= 2.0 * S.margin + posApproach + negApproach) { return; }
  let plane = divisionPoint(best, posApproach, negApproach, S.margin);
  clip(a0i, best.n, plane); clip(a1i, best.n, plane);
  clip(b0i, -best.n, plane); clip(b1i, -best.n, plane);
}
fn checkPair(a0i: u32, a1i: u32, v: vec3u) {
  eePair(a0i, a1i, v.x, v.y); eePair(a0i, a1i, v.y, v.z); eePair(a0i, a1i, v.z, v.x);
}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let e = gid.x;
  if (e >= S.E) { return; }
  let a0i = edges[S.edgeList + 2u * e]; let a1i = edges[S.edgeList + 2u * e + 1u];
  visit(a0i, a1i);
}`;

const RESET = COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read_write> trunc: array<u32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) { if (gid.x < S.n) { trunc[gid.x] = 0x3f800000u; } }`;

// The fraction combined with the travel budget: x + s·f·dx stays within R of the vertex's swept segment
// [x_prev, x̃] (bisection; the distance to a segment is convex along the step); then, within the body band, the
// outward normal part of the step is restored in full (the body wins a squeeze). Written as the applied displacement.
const FINALIZE = COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> dx: array<vec4f>;
@group(0) @binding(3) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(4) var<storage, read> xt: array<vec4f>;
@group(0) @binding(5) var<storage, read> trunc: array<f32>;
@group(0) @binding(6) var<storage, read> contact: array<vec4f>;   // body planes: (point, active), (normal, λ), ...
@group(0) @binding(7) var<storage, read_write> applied: array<vec4f>;
fn segDist(p: vec3f, a: vec3f, b: vec3f) -> f32 {
  let d = b - a; let d2 = dot(d, d);
  let s = select(0.0, clamp(dot(p - a, d) / d2, 0.0, 1.0), d2 > 0.0);
  return length(p - (a + d * s));
}
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= S.n) { return; }
  let f = trunc[i];
  let p = x[i].xyz; let full = dx[i].xyz; let step = full * f;
  let a = xPrev[i].xyz; let b = xt[i].xyz;
  var s = 1.0;
  if (segDist(p + step, a, b) > S.budget) {
    var lo = 0.0; var hi = 1.0;
    if (segDist(p, a, b) > S.budget) { hi = 0.0; }
    for (var k = 0u; k < 14u; k++) { let m = 0.5 * (lo + hi); if (segDist(p + step * m, a, b) <= S.budget) { lo = m; } else { hi = m; } }
    s = lo;
  }
  let frac = f * s;
  var out = full * frac;
  let c0 = contact[3u * i];
  if (frac < 1.0 && c0.w != 0.0) {
    let n = contact[3u * i + 1u].xyz;
    let push = dot(n, full);
    if (push > 0.0 && dot(n, p - c0.xyz) < S.band) { out += n * (push * (1.0 - frac)); }
  }
  applied[i] = vec4f(out, 0.0);
}`;

// Rewind to the start of block descent (the previous position for standalone
// VBD, the guarded iterate for NeDO polish). DAT limits just that displacement.
const SOLVED = /* wgsl */ `
@group(0) @binding(0) var<storage, read> origin: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> x: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> pred: array<vec4f>;
@group(0) @binding(4) var<uniform> n: vec4u;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= n.x) { return; }
  let p = origin[i];
  pred[i] = vec4f(x[i].xyz - p.xyz, 0.0);
  x[i] = vec4f(p.xyz, x[i].w);
}`;

// The predictor step: x stays at the substep's start, the inertial displacement x̃ − x_prev goes through DAT first.
const PREDICT = /* wgsl */ `
@group(0) @binding(0) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(1) var<storage, read> xt: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> x: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> pred: array<vec4f>;
@group(0) @binding(4) var<uniform> n: vec4u;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= n.x) { return; }
  let p = xPrev[i];
  pred[i] = vec4f(xt[i].xyz - p.xyz, 0.0);
  x[i] = p;
}`;

const APPLY_PREDICT = /* wgsl */ `
@group(0) @binding(1) var<storage, read> applied: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> x: array<vec4f>;
@group(0) @binding(3) var<uniform> n: vec4u;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= n.x) { return; }
  let p = x[i];
  x[i] = vec4f(p.xyz + applied[i].xyz, p.w);
}`;

// Penalty planes at the substep's start, for each vertex and each edge anchor: the closest cloth triangle within
// the query radius that shares no vertex with it, the barycentric coordinates b of its closest point and the unit
// direction n from that point to the point P (two-sided cloth: the side P is on), after the body planes in the contact
// buffer: contact[3(n + E) + 3·slot] = (b, weight), [.. + 1] = (n, P's radius), [.. + 2] = (the triangle's vertices as f32
// numbers, -), i < n a vertex, i = n + e edge e. The solve applies the pair potential ½·k·max(0, r − n·(x_P − Σ b_j x_j))²:
// to P along n and, weighted by b_j, to the triangle's vertices against it, so the cloth-cloth forces cancel in sum.
// A force on P alone (the first version) pushed cloth near other cloth along: the held trousers crept 4-7 mm in half a
// second, and held still (0.2 mm) without cloth-cloth contact. Each triangle vertex finds its pairs in a per-substep
// list (count, then up to SELF_LIST_CAP points) after the planes, appended here.
// An edge can slide through a neighbouring panel with both endpoints and the midpoint clear.
// Keep the midpoint for face contact, but move the anchor to a closer skew edge pair.
// For edges the found word is the second endpoint's positive interpolation weight.
// Per-pair rest exclusion: for each candidate triangle (a, b, c) not incident to point P, PENALTY evaluates the
// pair's own initial distance dRest in the immutable exported pose xRest. Inside the wider penalty radius, a
// gather can retain its spacing down to the garment's specified layer offset. The penalty is finite, so its
// target is not a guarantee of clearance. Candidates are ranked by signed clearance (d − rPair), so an approaching panel
// always beats a non-penetrating gather neighbor. The lagged normal force lamSelf = k·max(0, rPair − d) is stored in
// contact[k + 2].w so VBD and VERTEX apply symmetric lagged smoothed Coulomb cloth-cloth friction.
/** Cloth-cloth penalty planes kept per vertex or edge: primary + opposing fold wall. */
export const SELF_SLOTS = 2;
/** Pairs a triangle vertex can take part in per substep (the lists in the contact buffer). */
export const SELF_LIST_CAP = 95;  // sized for 2 planes/point on tightly piled multi-layer folds

const PENALTY = DAT_COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(3) var<storage, read> tri: array<vec4u>;
@group(0) @binding(4) var<storage, read> grid: array<u32>;
@group(0) @binding(5) var<storage, read_write> contact: array<vec4f>;
@group(0) @binding(6) var<storage, read> xRest: array<vec4f>;
@group(0) @binding(7) var<storage, read> xt: array<vec4f>;
@group(0) @binding(8) var<storage, read_write> lists: array<atomic<u32>>;
@group(0) @binding(9) var<storage, read_write> overflow: array<atomic<u32>>;
fn listAppend(v: u32, pSlot: u32) {
  let at = v * (${SELF_LIST_CAP}u + 1u);
  let s = atomicAdd(&lists[at], 1u);
  if (s < ${SELF_LIST_CAP}u) { atomicStore(&lists[at + 1u + s], pSlot); }
  else { atomicAdd(&overflow[0], 1u); atomicStore(&overflow[1], 1u); }
}
fn sharesAny(a: vec3u, b: vec3u) -> bool {
  return a.x == b.x || a.x == b.y || a.x == b.z || a.y == b.x || a.y == b.y || a.y == b.z || a.z == b.x || a.z == b.y || a.z == b.z;
}
fn coherentNormal(p: vec3f, cq: vec3f, d: f32, fnorm: vec3f, v: vec3u,
    oldOk0: bool, oldN0: vec3f, oldT0: vec3u, oldOk1: bool, oldN1: vec3f, oldT1: vec3u) -> vec3f {
  var nrm = select(fnorm * select(-1.0, 1.0, dot(p - cq, fnorm) >= 0.0), (p - cq) / d, d > 1e-6);
  // Temporal side coherence: if a point gets within 0.5 mm of the same opposing sheet as the previous substep
  // and its displacement vector flipped across the triangle plane, keep the previous outward side so penalty
  // contact pushes it BACK out instead of shoving it through the wrong side of the cloth.
  if (d < 5e-4) {
    if (oldOk0 && dot(nrm, oldN0) < -0.5 && sharesAny(v, oldT0)) { return oldN0; }
    if (oldOk1 && dot(nrm, oldN1) < -0.5 && sharesAny(v, oldT1)) { return oldN1; }
  }
  return nrm;
}
// The midpoint covers a face and each interior skew pair supplies a
// possible closer edge sample. Endpoints have their own vertex queries.
struct SamplePair { p: vec3f, q: vec3f, alpha: f32, d: f32, weights: vec3f }
// Keep the reaction collocated with the rounded world-space point used
// by the plane. If the Gram solve risks losing half the f32 significand
// or more, use the original feature coordinates instead. The squared
// trace bounds the square of the largest eigenvalue.
fn reactionWeights(a: vec3f, b: vec3f, c: vec3f, pair: SamplePair) -> vec3f {
  let v0 = b - a; let v1 = c - a; let v2 = pair.q - a;
  let d00 = dot(v0, v0); let d01 = dot(v0, v1); let d11 = dot(v1, v1);
  let den = d00 * d11 - d01 * d01;
  let trace = d00 + d11;
  if (!(den > trace * trace / 4096.0)) { return pair.weights; }
  let d20 = dot(v2, v0); let d21 = dot(v2, v1);
  let v = (d11 * d20 - d01 * d21) / den; let w = (d00 * d21 - d01 * d20) / den;
  let l = max(vec3f(1.0 - v - w, v, w), vec3f(0.0));
  return l / (l.x + l.y + l.z);
}
fn samplePair(start: vec3f, finish: vec3f, edge: bool, a: vec3f, b: vec3f, c: vec3f, reach: f32) -> SamplePair {
  let p = 0.5 * (start + finish);
  let cq = closestOnTri(a, b, c, p);
  var best = SamplePair(p, cq.point, select(1.0, 0.5, edge), length(p - cq.point), cq.weights);
  let u = finish - start;
  let uu = dot(u, u);
  if (!edge || best.d >= reach + 0.5 * sqrt(uu)) { return best; }
  let corners = array<vec3f, 3>(a, b, c);
  for (var side = 0u; side < 3u; side++) {
    let q = corners[side];
    let w = corners[(side + 1u) % 3u] - q;
    let n = cross(u, w);
    let nn = dot(n, n);
    if (nn <= 1e-8 * uu * dot(w, w)) { continue; }
    let s = dot(cross(q - start, w), n) / nn;
    let t = dot(cross(q - start, u), n) / nn;
    if (min(s, t) <= 0.0 || max(s, t) >= 1.0) { continue; }
    let pa = start + s * u; let pb = q + t * w;
    let gap = length(pa - pb);
    if (gap < best.d) { best = SamplePair(pa, pb, s, gap, edgeWeights(side, t)); }
  }
  return best;
}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= S.points) { return; }
  // A vertex has equal endpoints. For an edge use the deformed span.
  var ea = i; var eb = i;
  if (i >= S.n) { ea = u32(xRest[i].x); eb = u32(xRest[i].y); }
  var alpha0 = 0.0; var alpha1 = 0.0;
  let k0 = 3u * (S.n + S.E) + 3u * (${SELF_SLOTS}u * i);
  let k1 = k0 + 3u;
  // Read previous substep's planes before updating (for temporal side coherence).
  let oldOk0 = contact[k0].w != 0.0;
  let oldN0 = contact[k0 + 1u].xyz;
  let oldT0 = vec3u(u32(contact[k0 + 2u].x), u32(contact[k0 + 2u].y), u32(contact[k0 + 2u].z));
  let oldOk1 = contact[k1].w != 0.0;
  let oldN1 = contact[k1 + 1u].xyz;
  let oldT1 = vec3u(u32(contact[k1 + 2u].x), u32(contact[k1 + 2u].y), u32(contact[k1 + 2u].z));

  let startLo = min(xPrev[ea].xyz, xPrev[eb].xyz);
  let startHi = max(xPrev[ea].xyz, xPrev[eb].xyz);
  let lo = min(startLo, min(xt[ea].xyz, xt[eb].xyz));
  let hi = max(startHi, max(xt[ea].xyz, xt[eb].xyz));
  let edgeTravel = max(length(xt[ea].xyz - xPrev[ea].xyz), length(xt[eb].xyz - xPrev[eb].xyz));
  // Every point of the edge lies in this cell range. A face within query
  // of any such point is indexed in its cell even across a grid boundary.
  let c0 = cellOf(lo, S.cell);
  let c1 = cellOf(hi, S.cell);
  let base = S.mask + 2u;

  // Single-pass 2-slot search: Slot 0 = tightest approaching non-incident cloth triangle (ranked by signed clearance
  // so any slightly crossed sheet preserved by coherentNormal strictly outranks uncrossed sheets); Slot 1 = tightest
  // distinct-normal triangle (dot < 0.75, opposing wall of a sandwich fold / armpit / gather) so pushing away from
  // Slot 0 never drives a vertex straight through a second cloth layer.
  var bestClear0 = S.query; var bestSigned0 = S.query; var bestR0 = S.penaltyR;
  var nrm0 = vec3f(0.0); var found0 = false; var bt0 = vec3u(0u); var bw0 = vec3f(0.0);
  var bestClear1 = S.query; var bestSigned1 = S.query; var bestR1 = S.penaltyR;
  var nrm1 = vec3f(0.0); var found1 = false; var bt1 = vec3u(0u); var bw1 = vec3f(0.0);
  for (var z = c0.z; z <= c1.z; z++) { for (var y = c0.y; y <= c1.y; y++) { for (var x = c0.x; x <= c1.x; x++) {
  let b = bucket(vec3i(x, y, z), S.mask);
  let j1 = min(grid[b + 1u], S.capacity);
  for (var j = grid[b]; j < j1; j++) {
    let v = tri[grid[base + j]].xyz;
    if (any(v == vec3u(ea)) || any(v == vec3u(eb))) { continue; }
    let a = xPrev[v.x].xyz; let bb = xPrev[v.y].xyz; let c = xPrev[v.z].xyz;
    let ta = xt[v.x].xyz; let tb = xt[v.y].xyz; let tc = xt[v.z].xyz;
    let triLo = min(min(a, min(bb, c)), min(ta, min(tb, tc)));
    let triHi = max(max(a, max(bb, c)), max(ta, max(tb, tc)));
    if (any(triHi < lo - vec3f(S.query)) || any(triLo > hi + vec3f(S.query))) { continue; }
    // A triangle can occupy several cells. Visit it only in the first
    // shared cell of the swept boxes (also rejects hash collisions).
    let firstCell = max(c0, cellOf(triLo - vec3f(S.query), S.cell));
    if (any(firstCell != vec3i(x, y, z))) { continue; }
    // The largest motion of a pair of material points is bounded by the
    // two largest corner motions. Most candidates need no extra reach.
    let da = ta - a; let db = tb - bb; let dc = tc - c;
    let travel = edgeTravel + sqrt(max(dot(da, da), max(dot(db, db), dot(dc, dc))));
    // A pair can enter the penalty band without crossing the other
    // sheet's plane. Bound its motion to the band, not just to zero.
    let reach = max(S.query, travel + S.penaltyR);
    let pair = samplePair(xPrev[ea].xyz, xPrev[eb].xyz, ea != eb, a, bb, c, reach);
    let d = pair.d;
    if (d >= reach) { continue; }
    var alpha = pair.alpha;
    var weights = reactionWeights(a, bb, c, pair);
    var rankD = d;
    if (d >= S.penaltyR && d < travel + S.penaltyR) {
      let end = mix(xt[ea].xyz, xt[eb].xyz, alpha) - (weights.x * ta + weights.y * tb + weights.z * tc);
      let delta = pair.p - pair.q;
      let projected = dot(delta, end) / d;
      if (projected < S.penaltyR) {
        rankD = projected;
        // A sliding pair can meet away from both initial anchors, even
        // inside the query. Refit at the predicted crossing or step end.
        let time = min(1.0, d / (d - projected));
        if (length(mix(delta, end, time)) > S.penaltyR) {
          let at = mix(a, ta, time); let bt = mix(bb, tb, time); let ct = mix(c, tc, time);
          let hit = samplePair(mix(xPrev[ea].xyz, xt[ea].xyz, time), mix(xPrev[eb].xyz, xt[eb].xyz, time),
            ea != eb, at, bt, ct, S.penaltyR);
          if (hit.d >= S.penaltyR) { continue; }
          alpha = hit.alpha;
          weights = reactionWeights(at, bt, ct, hit);
          let next = mix(xt[ea].xyz, xt[eb].xyz, alpha) - (weights.x * ta + weights.y * tb + weights.z * tc);
          rankD = dot(delta, next) / d;
          if (rankD >= S.penaltyR) { continue; }
        }
      } else if (d >= S.query) {
        continue;
      }
    }
    let ra = xRest[v.x].xyz; let rb = xRest[v.y].xyz; let rc = xRest[v.z].xyz;
    let rest = mix(xRest[ea].xyz, xRest[eb].xyz, alpha);
    let dRest = length(rest - closestOnTri(ra, rb, rc, rest).point);
    let rPair = clamp(dRest, S.thickness, S.penaltyR);
    let fnorm = featureCross(bb - a, c - a);
    let candN = coherentNormal(pair.p, pair.q, d, fnorm, v, oldOk0, oldN0, oldT0, oldOk1, oldN1, oldT1);
    if (dot(candN, candN) <= 0.0) { continue; }
    let signedD = dot(candN, pair.p - pair.q);
    // Rank the predicted crossing without preloading friction at a distance.
    let clear = select(signedD, rankD, d >= S.penaltyR) - rPair;
    if (!found0 || clear < bestClear0) {
      if (found0) {
        if (dot(nrm0, candN) < 0.75) {
          if (!found1 || dot(nrm1, candN) >= 0.75 || bestClear0 < bestClear1) {
            bestClear1 = bestClear0; bestSigned1 = bestSigned0; bestR1 = bestR0;
            found1 = true; bt1 = bt0; bw1 = bw0; nrm1 = nrm0; alpha1 = alpha0;
          }
        } else if (found1 && dot(nrm1, candN) >= 0.75) {
          found1 = false; bestClear1 = S.query;
        }
      }
      bestClear0 = clear; bestSigned0 = signedD; bestR0 = rPair;
      found0 = true; bt0 = v; bw0 = weights; nrm0 = candN; alpha0 = alpha;
    } else if (dot(candN, nrm0) < 0.75 && (!found1 || clear < bestClear1)) {
      bestClear1 = clear; bestSigned1 = signedD; bestR1 = rPair;
      found1 = true; bt1 = v; bw1 = weights; nrm1 = candN; alpha1 = alpha;
    }
  }
  } } }

  let lamSelf0 = select(0.0, S.penaltyK * max(0.0, bestR0 - bestSigned0), found0);
  contact[k0] = vec4f(bw0, select(0.0, alpha0, found0));
  contact[k0 + 1u] = vec4f(nrm0, bestR0);
  contact[k0 + 2u] = vec4f(f32(bt0.x), f32(bt0.y), f32(bt0.z), lamSelf0);
  if (found0) {
    let pSlot0 = ${SELF_SLOTS}u * i;
    if (bw0.x > 0.0) { listAppend(bt0.x, pSlot0); }
    if (bw0.y > 0.0) { listAppend(bt0.y, pSlot0); }
    if (bw0.z > 0.0) { listAppend(bt0.z, pSlot0); }
  }

  let lamSelf1 = select(0.0, S.penaltyK * max(0.0, bestR1 - bestSigned1), found1);
  contact[k1] = vec4f(bw1, select(0.0, alpha1, found1));
  contact[k1 + 1u] = vec4f(nrm1, bestR1);
  contact[k1 + 2u] = vec4f(f32(bt1.x), f32(bt1.y), f32(bt1.z), lamSelf1);
  if (found1) {
    let pSlot1 = ${SELF_SLOTS}u * i + 1u;
    if (bw1.x > 0.0) { listAppend(bt1.x, pSlot1); }
    if (bw1.y > 0.0) { listAppend(bt1.y, pSlot1); }
    if (bw1.z > 0.0) { listAppend(bt1.z, pSlot1); }
  }
}`;

// One invocation owns each disjoint range. Most have only a few entries.
// Use gapped insertion for crowded cells, finishing with a unit stride.
const ORDER = COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> S: SelfParams;
@group(0) @binding(1) var<storage, read_write> ids: array<u32>;
fn order(start: u32, count: u32) {
  if (count < 2u) { return; }
  var gap = 1u;
  while (gap < count / 3u) { gap = 3u * gap + 1u; }
  while (gap > 0u) {
    for (var i = start + gap; i < start + count; i++) {
      let v = ids[i];
      var j = i;
      while (j >= start + gap && ids[j - gap] > v) {
        ids[j] = ids[j - gap];
        j -= gap;
      }
      if (j != i) { ids[j] = v; }
    }
    gap /= 3u;
  }
}
`;
// The two-plane fold search depends on visitation order. Visit triangles
// in mesh order within each cell regardless of the order of atomic fills.
const ORDER_GRID = ORDER + /* wgsl */ `
@group(0) @binding(2) var<storage, read_write> lists: array<u32>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i < S.n) { lists[i * (${SELF_LIST_CAP}u + 1u)] = 0u; }
  if (i <= S.mask) {
    let start = min(ids[i], S.capacity);
    order(S.mask + 2u + start, min(ids[i + 1u], S.capacity) - start);
  }
}`;
// Sum the reaction forces on a vertex in point/slot order in both solvers.
const ORDER_REACTIONS = ORDER + /* wgsl */ `
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  if (gid.x >= S.n) { return; }
  let at = gid.x * (${SELF_LIST_CAP}u + 1u);
  order(at + 1u, min(ids[at], ${SELF_LIST_CAP}u));
}`;

const nextPow2 = v => 2 ** Math.ceil(Math.log2(Math.max(2, v)));

// Both the neighbour search and the penalty clamp must cover the layer offset.
// Validate before ClothSim allocates any buffers or opens a GPU error scope.
export function selfContactOptions(o) {
  const thickness = o.thickness ?? 1e-3, query = o.query ?? 5e-3;
  const penaltyRadius = o.penaltyRadius ?? 2e-3, penaltyStiffness = o.penaltyStiffness ?? 1000;
  const positive = x => Number.isFinite(x) && Number.isFinite(Math.fround(x)) && Math.fround(x) > 0;
  if (![thickness, penaltyRadius, query].every(positive) || thickness > penaltyRadius || penaltyRadius > query) {
    throw new RangeError("Self-contact requires 0 < thickness <= penalty radius <= query distance (metres)");
  }
  if (!positive(penaltyStiffness)) throw new RangeError("Self-contact needs positive finite penalty stiffness (N/m)");
  const gamma = o.gamma ?? 0.85;
  if (!positive(gamma) || gamma > 1) throw new RangeError("DAT requires 0 < gamma <= 1");
  if (o.bodyBand != null && !(Number.isFinite(o.bodyBand) && o.bodyBand >= 0 && Number.isFinite(Math.fround(o.bodyBand)))) {
    throw new RangeError("DAT needs a finite nonnegative body band in metres");
  }
  return { ...o, thickness, query, penaltyRadius, penaltyStiffness, gamma };
}

export class SelfContact {
  /**
   * @param {GPUDevice} device
   * @param {import("./cloth-gpu.mjs").ClothSim} sim  built with `selfContact` (its contact buffer has room for the
   *   penalty planes; with `truncate` its NeDO runs split: propose, truncate, apply)
   * @param {{thickness?:number, query?:number, gamma?:number, penaltyRadius?:number, penaltyStiffness?:number,
   *   bodyBand?:number, edgePlanes?:boolean, truncate?:boolean}} o
   *   Cloth thickness defaults to 1 mm. The 5 mm query and γ = 0.85 give DAT a 2.125 mm allowance
   *   from the inertial path per substep. Within the body band (body contact radius + 2 mm by default)
   *   the outward normal component can exceed that allowance. Penalty defaults here are 2 mm and
   *   1000 N/m. edgePlanes (default true) also checks edge anchors for nearby surfaces.
   */
  constructor(device, sim, o = {}) {
    const { thickness, query, penaltyRadius: penaltyR, penaltyStiffness: penaltyK, gamma } = selfContactOptions(o);
    this.device = device;
    this.sim = sim;
    // Both solvers use penalty planes. DAT also guards the VBD result
    // or the individual NeDO stages, including any VBD polish.
    this.truncate = o.truncate ?? false;
    device.pushErrorScope("validation");
    const n = sim.n, T = sim.T, E = sim.E;
    const owned = (this.owned = []);
    const buf = (size, usage = GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST | GPUBufferUsage.COPY_SRC) => {
      const b = device.createBuffer({ size: Math.max(16, Math.ceil(size / 16) * 16), usage }); owned.push(b); return b;
    };
    // The longest exported edge affects cell size only.
    let longest = 0;
    const x = sim.model.x;
    for (let e = 0; e < E; e++) {
      const a = sim.edges[2 * e], b = sim.edges[2 * e + 1];
      longest = Math.max(longest, Math.hypot(x[3 * a] - x[3 * b], x[3 * a + 1] - x[3 * b + 1], x[3 * a + 2] - x[3 * b + 2]));
    }
    const margin = 0.5 * thickness + 1e-6;
    // DAT can move both primitives off their inertial paths by one
    // budget each. Leave room for both half-gaps as well.
    const budget = 0.5 * gamma * query;
    const pad = this.truncate ? Math.max(query + margin, 2 * (budget + margin)) : query + margin;
    const cell = Math.max(1.5 * pad, 0.6 * longest);
    const H = nextPow2(4 * T);
    this.H = H;
    this.capacity = T * 64;
    this.params = { thickness, gamma, query, margin, pad, cell, budget, longest };
    // Keep the exact layer offset separate from DAT's padded half-gap.
    const u = new ArrayBuffer(80);
    this.uniform = buf(u.byteLength, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST);
    const points = o.edgePlanes === false ? n : n + E;  // penalty planes: the vertices, then the edges' midpoints
    new Uint32Array(u, 0, 8).set([n, T, E, H - 1, this.capacity, sim.edgeListBase, 0, points]);
    new Float32Array(u, 32, 8).set([cell, pad, query, budget, margin, gamma, penaltyR, penaltyK]);
    new Float32Array(u, 64, 1).set([thickness]);
    const band = o.bodyBand ?? sim.contact.radius + 2e-3;
    new Float32Array(u, 24, 1).set([band]);
    this.params.band = band;
    device.queue.writeBuffer(this.uniform, 0, u);
    this.counts = buf(4 * H); this.cursor = buf(4 * H);
    this.grid = buf(4 * (H + 2 + this.capacity));
    // Word 0 is reset by overflowCount(). Word 1 stays set across skipped readbacks.
    this.overflow = buf(16);
    // The immutable rest positions and edge indices share a binding so
    // the inertial prediction fits WebGPU's eight-storage-buffer limit.
    this.xRest = buf(16 * points);
    const xr = new Float32Array(4 * points);
    for (let i = 0; i < n; i++) { xr[4 * i] = x[3 * i]; xr[4 * i + 1] = x[3 * i + 1]; xr[4 * i + 2] = x[3 * i + 2]; }
    for (let i = n; i < points; i++) {
      xr[4 * i] = sim.edges[2 * (i - n)];
      xr[4 * i + 1] = sim.edges[2 * (i - n) + 1];
    }
    device.queue.writeBuffer(this.xRest, 0, xr);
    const pipe = (code, label) => device.createComputePipeline({ label, layout: "auto",
      compute: { module: device.createShaderModule({ code, label }), entryPoint: "main" } });
    const group = (p, entries) => device.createBindGroup({ layout: p.getBindGroupLayout(0),
      entries: entries.map(([binding, buffer, offset, size]) => ({ binding, resource: size ? { buffer, offset, size } : { buffer } })) });
    const p = {
      clear: pipe(CLEAR, "self-clear"), count: pipe(COUNT, "self-count"), scan: pipe(SCAN, "self-scan"), fill: pipe(FILL, "self-fill"),
      penalty: pipe(PENALTY, "self-penalty"), orderGrid: pipe(ORDER_GRID, "self-order-grid"),
      orderReactions: pipe(ORDER_REACTIONS, "self-order-reactions"),
    };
    // the contact buffer: body planes, these planes, then the pair lists (cloth-gpu.mjs sizes it; separate ranges)
    const L = sim.selfLists;
    const U = this.uniform;
    const nv = Math.ceil(n / 256), nt = Math.ceil(T / 64);
    this.gridPasses = [
      { p: p.clear, g: group(p.clear, [[0, U], [1, this.counts], [2, this.cursor]]), n: Math.ceil(H / 256) },
      { p: p.count, g: group(p.count, [[0, U], [1, sim.tri], [2, sim.xPrev], [3, sim.xt], [4, this.counts]]), n: nt },
      { p: p.scan, g: group(p.scan, [[0, U], [1, this.counts], [2, this.grid]]), n: 1 },
      { p: p.fill, g: group(p.fill, [[0, U], [1, sim.tri], [2, sim.xPrev], [3, sim.xt], [4, this.cursor], [5, this.grid], [6, this.overflow]]), n: nt },
      { p: p.orderGrid, g: group(p.orderGrid, [[0, U], [1, this.grid], [2, sim.contactBuf, L.offset, L.size]]), n: Math.ceil(Math.max(n, H) / 256) },
      { p: p.penalty, g: group(p.penalty, [[0, U], [1, sim.xPrev], [3, sim.tri], [4, this.grid], [5, sim.contactBuf, 0, L.offset],
        [6, this.xRest], [7, sim.xt], [8, sim.contactBuf, L.offset, L.size], [9, this.overflow]]), n: Math.ceil(points / 64) },
      { p: p.orderReactions, g: group(p.orderReactions, [[0, U], [1, sim.contactBuf, L.offset, L.size]]), n: nv },
    ];
    if (this.truncate) {
      const { trunc, applied } = sim;
      const nU = buf(16, GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST), pred = buf(16 * n);
      device.queue.writeBuffer(nU, 0, new Uint32Array([n, 0, 0, 0]));
      const reset = pipe(RESET, "self-reset"), vt = pipe(VT, "self-vt"), ee = pipe(EE, "self-ee");
      const finalize = pipe(FINALIZE, "self-finalize"), apply = pipe(APPLY_PREDICT, "self-apply-predict");
      const applyPass = { p: apply, g: group(apply, [[1, applied], [2, sim.x], [3, nU]]), n: nv };
      const truncation = dx => [
        { p: reset, g: group(reset, [[0, U], [1, trunc]]), n: nv },
        { p: vt, g: group(vt, [[0, U], [1, sim.x], [2, dx], [3, sim.xPrev], [4, sim.xt], [5, sim.tri], [6, this.grid], [7, trunc]]), n: Math.ceil(n / 64) },
        { p: ee, g: group(ee, [[0, U], [1, sim.x], [2, dx], [3, sim.xPrev], [4, sim.xt], [5, sim.tri], [6, this.grid], [7, trunc], [8, sim.inc]]), n: Math.ceil(E / 64) },
        { p: finalize, g: group(finalize, [[0, U], [1, sim.x], [2, dx], [3, sim.xPrev], [4, sim.xt], [5, trunc], [6, sim.contactBuf], [7, applied]]), n: nv },
      ];
      const limit = truncation(pred);
      if (sim.net) {
        const predict = pipe(PREDICT, "self-predict");
        this.predictPasses = [
          { p: predict, g: group(predict, [[0, sim.xPrev], [1, sim.xt], [2, sim.x], [3, pred], [4, nU]]), n: nv },
          ...limit, applyPass,
        ];
        this.updatePasses = truncation(sim.net.upd);
      }
      // A polished NeDO simulation also uses VBD alone during static settle.
      if (sim.passes.vbd) {
        const solved = pipe(SOLVED, "self-solved");
        const from = origin => [
          { p: solved, g: group(solved, [[0, origin], [2, sim.x], [3, pred], [4, nU]]), n: nv },
          ...limit, applyPass,
        ];
        this.solvedPasses = from(sim.xPrev);
        if (sim.net) this.polishPasses = from(sim.xBest);
      }
    }
    this.ready = device.popErrorScope().then(e => { if (e) throw new Error(`cloth self-contact GPU setup: ${e.message}`); });
  }

  /** After the substep's begin pass: the grid of swept triangles, the penalty planes, and the predictor through DAT. */
  encodeSubstepStart(pass) {
    this.sim.encodePasses(pass, this.gridPasses);
    this.sim.encodePasses(pass, this.predictPasses);
  }

  /** Block descent, before its sweeps: the grid of swept triangles and the penalty planes. */
  encodeGrid(pass) { this.sim.encodePasses(pass, this.gridPasses); }

  /** Limit the sweeps before measuring energy and deriving velocity. */
  encodeSolved(pass, polish = false) { this.sim.encodePasses(pass, polish ? this.polishPasses : this.solvedPasses); }

  /** Between NeDO's proposal and its apply pass: the per-vertex truncation of the proposed update. */
  encodeTruncation(pass) { this.sim.encodePasses(pass, this.updatePasses); }

  /** Grid and pair-list entries dropped for want of capacity since the last call (nonzero means missed pairs). */
  async overflowCount() {
    const { readBuffer } = await import("./nedo-net.mjs");
    const c = new Uint32Array(await readBuffer(this.device, this.overflow, 4))[0];
    this.device.queue.writeBuffer(this.overflow, 0, new Uint32Array([0]));
    return c;
  }

  destroy() { for (const b of this.owned) b.destroy(); }
}
