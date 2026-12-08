// The live cloth time step on WebGPU, solved by NeDO.
//
// Per substep (h, default 1/300 s, the checkpoint's own step):
//   begin    x_prev = x, x̃ = x + h·v, candidate x = x̃; contact planes from the colliders at the substep's end
//            (closest point, outward normal, body motion) and the lagged normal force at x_prev; with cloth-cloth
//            contact (self-gpu.mjs) the step x_prev -> x̃ is first truncated against the cloth's own pairs
//   k times  element gradients (membrane per triangle, hinge per interior edge) -> per-vertex gather with inertia
//            m/h²·(x − x̃), gravity, body penalty ½·k·max(0, r − d)², smoothed lagged Coulomb friction and the
//            cloth-cloth penalty -> NeDO forward pass -> x += admitted update (truncated per vertex by cloth-cloth DAT)
//   end      v = (x − x_prev)/h
// The incremental potential is the production solver's discretisation (crates/ftx-drape/src/elements.rs:
// `MembraneElement::local_with_model` gradient with axis-aligned or principal-strain compression softening,
// `Hinge::local_with_model` gradient, quadratic or Discrete Shells, and `ElasticSegment::local` gradient),
// in f32, chosen by the export's models.
// Body contact follows upstream NeDO (a plane per vertex and a penalty), not the production IPC barrier: a body
// that overtakes a vertex within one substep yields a restoring force instead of an infeasible start.
// No float atomics: elements write their per-vertex forces, vertices gather them through a CSR.

import { NedoNet, buildGraph } from "./nedo-net.mjs";
import { meshEdges } from "./cloth-mesh.mjs";
import { SelfContact } from "./self-gpu.mjs";

// flags: 1 = principal-strain compression softening (CompressionModel::Principal), 2 = Discrete Shells hinges
// (BendingModel::DiscreteShells), 4 = cloth-cloth contact (self-gpu.mjs); otherwise the production defaults
// (axis-aligned softening, quadratic hinges, no cloth-cloth contact).
const STRUCTS = /* wgsl */ `
struct Counts { n: u32, T: u32, H: u32, nColl: u32, E: u32, eBase: u32, pad0: u32, flags: u32, S: u32, pad1: u32, pad2: u32, pad3: u32 };
struct Phys { a: vec4f, b: vec4f, c: vec4f };   // a = (1/h², h, r, k)  b = (gravity.xyz, mu)  c = (eps, self r, self k, -)
fn finite3(v: vec3f) -> bool {
  let m = 0x7f800000u;
  return (bitcast<u32>(v.x) & m) != m && (bitcast<u32>(v.y) & m) != m && (bitcast<u32>(v.z) & m) != m;
}
// tanh without overflow for any finite input
fn tanhs(x: f32) -> f32 { let t = exp(-2.0 * abs(x)); let r = (1.0 - t) / (1.0 + t); return select(-r, r, x >= 0.0); }
`;

// The principal-strain compression softening of elements/compression.rs (value and first derivative only: the GPU
// needs the gradient): the C² tanh blend φ applied to the eigenvalues of the 2×2 Green strain through the spectral
// formula, with its Fréchet derivative from projectors and the first divided difference of φ.
const PRINCIPAL = /* wgsl */ `
// φ(e), φ'(e) of the blend (compression.rs scalar)
fn blend(e: f32, r: f32, delta: f32) -> vec2f {
  if (e >= 0.0 || r >= 1.0) { return vec2f(e, 1.0); }
  let t = tanhs(e / delta);
  return vec2f(r * e + (1.0 - r) * delta * t, r + (1.0 - r) * (1.0 - t * t));
}
fn gaussPair(node: f32, weight: f32, half: f32, lo: f32, gap: f32, r: f32, delta: f32) -> f32 {
  var s = 0.0;
  for (var k = 0u; k < 2u; k++) {
    let t = half * (1.0 + select(-node, node, k == 1u));
    let th = tanhs((lo + t * gap) / delta);
    s += half * weight * (1.0 - r) * (1.0 - th * th);
  }
  return s;
}
// First divided difference (φ(hi) − φ(lo))/(hi − lo), as compression.rs divided()[0]: Gauss quadrature of φ' over
// the negative part when the eigenvalues are close (or the negative part short), else the exact secant.
fn slopeOf(mean: f32, radius: f32, r: f32, delta: f32) -> f32 {
  let lo = mean - radius; let hi = mean + radius; let gap = 2.0 * radius;
  if (gap <= 0.05 * delta || (hi >= 0.0 && -lo <= 0.05 * delta)) {
    let end = select(1.0, -lo / gap, hi > 0.0);
    let half = 0.5 * end;
    let s = gaussPair(0.1834346424956498, 0.3626837833783620, half, lo, gap, r, delta)
      + gaussPair(0.5255324099163290, 0.3137066458778873, half, lo, gap, r, delta)
      + gaussPair(0.7966664774136267, 0.2223810344533745, half, lo, gap, r, delta)
      + gaussPair(0.9602898564975363, 0.1012285362903763, half, lo, gap, r, delta);
    return s + (1.0 - end) + end * r;
  }
  let tl = tanhs(lo / delta);
  if (hi < 0.0) { return r + (1.0 - r) * delta * (tanhs(hi / delta) - tl) / gap; }
  return r + (1.0 - r) * (hi / gap - (delta / gap) * tl);
}
fn voigt2(m: mat2x2f) -> vec3f { return vec3f(m[0][0], m[1][1], m[0][1] + m[1][0]); }
// Effective strain Φ(e) and its Jacobian: column j of jac is ∂Φ/∂e_j (Voigt, engineering shear).
struct Soft { eff: vec3f, jac: mat3x3f };
fn principalSoften(e: vec3f, r: f32, delta: f32) -> Soft {
  let mean = 0.5 * (e.x + e.y);
  let diff = 0.5 * (e.x - e.y);
  let shear = 0.5 * e.z;
  let radius = length(vec2f(diff, shear));
  let lo = mean - radius; let hi = mean + radius;
  let identity = mat3x3f(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0);
  if (r >= 1.0 || lo >= 0.0) { return Soft(e, identity); }
  let lower = blend(lo, r, delta);
  if (radius == 0.0) { return Soft(vec3f(lower.x, lower.x, 0.0), lower.y * identity); }
  let upper = blend(hi, r, delta);
  let slope = slopeOf(mean, radius, r, delta);
  let a = 0.5 * (lower.x + upper.x);
  let u = diff / radius; let v = shear / radius;
  let p1 = mat2x2f(0.5 * (1.0 + u), 0.5 * v, 0.5 * v, 0.5 * (1.0 - u));   // projector on the upper eigenvector
  let p0 = mat2x2f(1.0, 0.0, 0.0, 1.0) - p1;
  var jac: mat3x3f;
  for (var j = 0u; j < 3u; j++) {
    // the strain basis tensor of e_j (symmetric, so row/column order does not matter)
    let h = select(0.0, 0.5, j == 2u);
    let b = mat2x2f(select(0.0, 1.0, j == 0u), h, h, select(0.0, 1.0, j == 1u));
    let m = lower.y * (p0 * b * p0) + slope * (p0 * b * p1 + p1 * b * p0) + upper.y * (p1 * b * p1);
    jac[j] = voigt2(m);
  }
  return Soft(vec3f(a + slope * diff, a - slope * diff, slope * e.z), jac);
}
`;

const TRI = STRUCTS + PRINCIPAL + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> tri: array<vec4u>;
@group(0) @binding(3) var<storage, read> triG: array<vec4f>;
@group(0) @binding(4) var<storage, read> mats: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> triForce: array<vec4f>;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let t = gid.x;
  if (t >= C.T) { return; }
  let v = tri[t];
  let ga = triG[2u * t];
  let gb = triG[2u * t + 1u];
  let g0 = ga.xy; let g1 = ga.zw; let g2 = gb.xy; let area = gb.z;
  let x0 = x[v.x].xyz; let x1 = x[v.y].xyz; let x2 = x[v.z].xyz;
  // Σ_a x_a g_a with Σ_a g_a = 0, from edge vectors: the f32 differences of nearby positions are exact, where the sum
  // of absolute positions (about a metre from the origin) would lose ~1e-5 of strain to rounding
  let d1 = x1 - x0; let d2 = x2 - x0;
  let f1 = d1 * g1.x + d2 * g2.x;
  let f2 = d1 * g1.y + d2 * g2.y;
  var e = vec3f(0.5 * (dot(f1, f1) - 1.0), 0.5 * (dot(f2, f2) - 1.0), dot(f1, f2));
  let m0 = mats[3u * v.w]; let m1 = mats[3u * v.w + 1u]; let m2 = mats[3u * v.w + 2u];
  let delta = m2.w;
  if ((C.flags & 1u) != 0u) {
    // principal-strain softening with the scalar ratio r = (c0·c1)^(1/4) (elements.rs principal_ratio)
    let r = select(sqrt(sqrt(m0.w)) * sqrt(sqrt(m1.w)), sqrt(m0.w), m0.w == m1.w);
    let soft = principalSoften(e, r, delta);
    let sig = vec3f(dot(m0.xyz, soft.eff), dot(m1.xyz, soft.eff), dot(m2.xyz, soft.eff));
    // stress pulled back to the raw strain: Σ_r σ_r ∂Φ_r/∂e_p
    let sr = area * vec3f(dot(sig, soft.jac[0]), dot(sig, soft.jac[1]), dot(sig, soft.jac[2]));
    triForce[3u * t] = vec4f(sr.x * g0.x * f1 + sr.y * g0.y * f2 + sr.z * (g0.x * f2 + g0.y * f1), 0.0);
    triForce[3u * t + 1u] = vec4f(sr.x * g1.x * f1 + sr.y * g1.y * f2 + sr.z * (g1.x * f2 + g1.y * f1), 0.0);
    triForce[3u * t + 2u] = vec4f(sr.x * g2.x * f1 + sr.y * g2.y * f2 + sr.z * (g2.x * f2 + g2.y * f1), 0.0);
    return;
  }
  // axis-aligned compression softening of the two normal strains (elements.rs soften): factor c, blend width delta
  var eff = e;
  var dphi = vec2f(1.0, 1.0);
  let comp = vec2f(m0.w, m1.w);
  for (var i = 0u; i < 2u; i++) {
    let r = sqrt(comp[i]);
    if (e[i] < 0.0 && r < 1.0) {
      let s = exp(-2.0 * abs(e[i] / delta));
      let th = select(-1.0, 1.0, e[i] >= 0.0) * (1.0 - s) / (1.0 + s);
      eff[i] = r * e[i] + (1.0 - r) * delta * th;
      dphi[i] = r + (1.0 - r) * (1.0 - th * th);
    }
  }
  let sigma = vec3f(dot(m0.xyz, eff), dot(m1.xyz, eff), dot(m2.xyz, eff));
  let s0 = area * sigma.x * dphi.x; let s1 = area * sigma.y * dphi.y; let s2 = area * sigma.z;
  triForce[3u * t] = vec4f(s0 * g0.x * f1 + s1 * g0.y * f2 + s2 * (g0.x * f2 + g0.y * f1), 0.0);
  triForce[3u * t + 1u] = vec4f(s0 * g1.x * f1 + s1 * g1.y * f2 + s2 * (g1.x * f2 + g1.y * f1), 0.0);
  triForce[3u * t + 2u] = vec4f(s0 * g2.x * f1 + s1 * g2.y * f2 + s2 * (g2.x * f2 + g2.y * f1), 0.0);
}`;

const HINGE = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> hinge: array<vec4u>;
@group(0) @binding(3) var<storage, read> hingeK: array<vec4f>;
@group(0) @binding(4) var<storage, read> hingeW: array<f32>;
@group(0) @binding(5) var<storage, read_write> hingeForce: array<vec4f>;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let h = gid.x;
  if (h >= C.H) { return; }
  let v = hinge[h];
  let k = hingeK[h];
  if ((C.flags & 2u) != 0u) {
    // Discrete Shells (elements.rs dihedral_local): ½·c·(θ − θ₀)² with k = (c = B·w_d, orient, θ₀, -) and
    // θ = orient·atan2((n1 × n0)·ê, n0·n1). ∂θ/∂x2 = |e| n0/|n0|², ∂θ/∂x3 = |e| n1/|n1|², the edge ends take
    // minus their projections (translation invariance), all times orient.
    let p0 = x[v.x].xyz; let p1 = x[v.y].xyz; let p2 = x[v.z].xyz; let p3 = x[v.w].xyz;
    let e = p1 - p0;
    let l2 = dot(e, e);
    let n0 = cross(e, p2 - p0); let n1 = cross(p3 - p0, e);
    let a0 = dot(n0, n0); let a1 = dot(n1, n1);
    var f0 = vec3f(0.0); var f1 = vec3f(0.0); var f2 = vec3f(0.0); var f3 = vec3f(0.0);
    if (l2 > 0.0 && a0 > 0.0 && a1 > 0.0) {
      let l = sqrt(l2);
      let y = dot(cross(n1, n0), e) / l; let c0 = dot(n0, n1);
      let sc = max(abs(c0), abs(y));
      let theta = k.y * atan2(y / sc, c0 / sc);
      let c = k.x * (theta - k.z) * k.y;
      let g2 = n0 * (l / a0); let g3 = n1 * (l / a1);
      let t0 = dot(p2 - p0, e) / l2; let t1 = dot(p3 - p0, e) / l2;
      f0 = c * (-(1.0 - t0) * g2 - (1.0 - t1) * g3);
      f1 = c * (-t0 * g2 - t1 * g3);
      f2 = c * g2; f3 = c * g3;
    }
    hingeForce[4u * h] = vec4f(f0, 0.0);
    hingeForce[4u * h + 1u] = vec4f(f1, 0.0);
    hingeForce[4u * h + 2u] = vec4f(f2, 0.0);
    hingeForce[4u * h + 3u] = vec4f(f3, 0.0);
    return;
  }
  // Σ_i k_i x_i with Σ_i k_i = 0, from differences (exact in f32 for nearby vertices), as the membrane does
  let x0 = x[v.x].xyz;
  let s = k.y * (x[v.y].xyz - x0) + k.z * (x[v.z].xyz - x0) + k.w * (x[v.w].xyz - x0);
  let c = hingeW[h] * s;
  hingeForce[4u * h] = vec4f(k.x * c, 0.0);
  hingeForce[4u * h + 1u] = vec4f(k.y * c, 0.0);
  hingeForce[4u * h + 2u] = vec4f(k.z * c, 0.0);
  hingeForce[4u * h + 3u] = vec4f(k.w * c, 0.0);
}`;

// Tension-only elastic segments (elements.rs ElasticSegment::local): (EA/rest)·g'(l − rest)·(d/|d|) with C²
// slack-to-taut blend width δ = 1e-4 m (ELASTIC_ONSET). Writes (-f, +f) into hingeForce[4*H + 2*s .. +2]
// so VERTEX gathers membrane, hinge and elastic forces without exceeding WebGPU's 8-storage-buffer limit.
const ELASTIC = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> elasticV: array<vec2u>;
@group(0) @binding(3) var<storage, read> elasticP: array<vec2f>;   // (rest_m, ea_N)
@group(0) @binding(4) var<storage, read_write> hingeForce: array<vec4f>;
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let s = gid.x;
  if (s >= C.S) { return; }
  let v = elasticV[s];
  let p = elasticP[s];
  let rest = p.x;
  let ea = p.y;
  let d = x[v.y].xyz - x[v.x].xyz;
  let l = length(d);
  let e = l - rest;
  let onset = 1e-4;
  var g1 = 0.0;
  if (e >= 0.0) {
    g1 = e + 0.5 * onset;
  } else if (e > -onset) {
    let t = e + onset;
    g1 = (t * t) / (2.0 * onset);
  }
  var f = vec3f(0.0);
  if (l > 0.0 && g1 > 0.0 && rest > 0.0) {
    f = ((ea / rest) * g1 / l) * d;
  }
  let base = 4u * C.H + 2u * s;
  hingeForce[base] = vec4f(-f, 0.0);
  hingeForce[base + 1u] = vec4f(f, 0.0);
}`;

const VERTEX = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<uniform> P: Phys;
@group(0) @binding(2) var<storage, read> x: array<vec4f>;
@group(0) @binding(3) var<storage, read> xt: array<vec4f>;       // x̃.xyz, mass in w
@group(0) @binding(4) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(5) var<storage, read> inc: array<u32>;        // CSR: ptr[n+1] then entries
@group(0) @binding(6) var<storage, read> triForce: array<vec4f>;   // 3 per triangle
@group(0) @binding(7) var<storage, read> contact: array<vec4f>;    // per vertex: (p, active) (n, lambda) (body motion, -)
@group(0) @binding(8) var<storage, read_write> grad: array<vec4f>;
@group(0) @binding(9) var<storage, read> hingeForce: array<vec4f>; // 4 per hinge, then 2 per elastic segment
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= C.n) { return; }
  let xi = x[i].xyz;
  let t = xt[i];
  let m = t.w;
  var g = m * P.a.x * (xi - t.xyz) - m * P.b.xyz;
  let j0 = inc[i];
  let j1 = inc[i + 1u];
  let nt = 3u * C.T;
  for (var j = j0; j < j1; j++) {
    let e = inc[C.n + 1u + j];
    if (e < nt) { g += triForce[e].xyz; } else { g += hingeForce[e - nt].xyz; }
  }
  let c0 = contact[3u * i];
  if (c0.w != 0.0) {
    let c1 = contact[3u * i + 1u];
    let nrm = c1.xyz;
    let d = dot(nrm, xi - c0.xyz);
    let r = P.a.z;
    if (d < r) { g -= P.a.w * (r - d) * nrm; }
    let lam = c1.w;
    let mu = P.b.w;
    if (lam > 0.0 && mu > 0.0) {
      let u = (xi - xPrev[i].xyz) - contact[3u * i + 2u].xyz;
      let ut = u - dot(u, nrm) * nrm;
      let y = length(ut);
      let eps = P.c.x;
      var f1y = 1.0 / max(y, 1e-30);
      if (y < eps) { f1y = 2.0 / eps - y / (eps * eps); }
      g += mu * lam * f1y * ut;
    }
  }
  // Edge midpoints: inc[eBase + i] .. inc[eBase + i + 1] index pairs (edge, other end) after the edge CSR's n+1 offsets.
  let k = P.a.w;
  let r = P.a.z;
  let e0 = inc[C.eBase + i];
  let e1 = inc[C.eBase + i + 1u];
  for (var j = e0; j < e1; j++) {
    let slot = C.eBase + C.n + 1u + 2u * j;
    let e = inc[slot];
    let other = inc[slot + 1u];
    let q = 3u * (C.n + e);
    let c0e = contact[q];
    if (c0e.w == 0.0) { continue; }
    let nrm = contact[q + 1u].xyz;
    let m = 0.5 * (xi + x[other].xyz);
    let d = dot(nrm, m - c0e.xyz);
    if (d < r) { g -= 0.5 * k * (r - d) * nrm; }
  }
  // cloth-cloth penalty (self-gpu.mjs PENALTY): the closest other cloth triangle's plane, r and k in P.c.yz
  if ((C.flags & 4u) != 0u) {
    let q = 3u * (C.n + C.E) + 2u * i;
    let s0 = contact[q];
    if (s0.w != 0.0) {
      let sn = contact[q + 1u].xyz;
      let d = dot(sn, xi - s0.xyz);
      if (d < P.c.y) { g -= P.c.z * (P.c.y - d) * sn; }
    }
  }
  grad[i] = vec4f(g, 0.0);
}`;

// Analytic colliders: a floor (z = floorZ) and up to four spheres moving linearly over the substep.
const COLLIDERS = STRUCTS + /* wgsl */ `
struct Coll { floorZ: vec4f, sph: array<vec4f, 8> };   // floorZ = (z, enabled, -, -); sph[2s] = (centre at end, radius), sph[2s+1] = (centre at start, -)
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<uniform> P: Phys;
@group(0) @binding(2) var<uniform> K: Coll;
@group(0) @binding(3) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> contact: array<vec4f>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= C.n) { return; }
  let p = xPrev[i].xyz;
  var bestD = 1e30;
  var cp = vec3f(0.0); var cn = vec3f(0.0, 0.0, 1.0); var motion = vec3f(0.0);
  var found = false;
  if (K.floorZ.y != 0.0) {
    bestD = p.z - K.floorZ.x; cp = vec3f(p.x, p.y, K.floorZ.x); cn = vec3f(0.0, 0.0, 1.0); found = true;
  }
  for (var s = 0u; s < C.nColl; s++) {
    let e = K.sph[2u * s];
    let b = K.sph[2u * s + 1u];
    let rel = p - e.xyz;
    let len = length(rel);
    let d = len - e.w;
    if (d < bestD) {
      bestD = d;
      cn = select(vec3f(0.0, 0.0, 1.0), rel / len, len > 1e-12);
      cp = e.xyz + e.w * cn;
      motion = e.xyz - b.xyz;
      found = true;
    }
  }
  let r = P.a.z;
  let lam = P.a.w * max(0.0, r - bestD);
  contact[3u * i] = vec4f(cp, select(0.0, 1.0, found));
  contact[3u * i + 1u] = vec4f(cn, lam);
  contact[3u * i + 2u] = vec4f(motion, 0.0);
}`;

const BEGIN = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<uniform> P: Phys;
@group(0) @binding(2) var<storage, read_write> x: array<vec4f>;
@group(0) @binding(3) var<storage, read> v: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> xPrev: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> xt: array<vec4f>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= C.n) { return; }
  let p = x[i];
  xPrev[i] = p;
  let predicted = p.xyz + P.a.y * v[i].xyz;
  xt[i] = vec4f(predicted, xt[i].w);
  x[i] = vec4f(predicted, p.w);
}`;

const END = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<uniform> P: Phys;
@group(0) @binding(2) var<storage, read> x: array<vec4f>;
@group(0) @binding(3) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> v: array<vec4f>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= C.n) { return; }
  v[i] = vec4f((x[i].xyz - xPrev[i].xyz) / P.a.y, 0.0);
}`;

// Diagnostics: per workgroup (min signed distance to the contact plane, max speed, non-finite count, -).
const DIAG = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> v: array<vec4f>;
@group(0) @binding(3) var<storage, read> contact: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> diag: array<vec4f>;
var<workgroup> sMin: array<f32, 256>;
var<workgroup> sMax: array<f32, 256>;
var<workgroup> sBad: array<f32, 256>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u, @builtin(local_invocation_index) li: u32, @builtin(workgroup_id) wid: vec3u) {
  let i = gid.x;
  var dmin = 1e30; var vmax = 0.0; var bad = 0.0;
  if (i < C.n) {
    let xi = x[i].xyz;
    let vi = v[i].xyz;
    if (!finite3(xi) || !finite3(vi)) { bad = 1.0; }
    let c0 = contact[3u * i];
    if (c0.w != 0.0) { dmin = dot(contact[3u * i + 1u].xyz, xi - c0.xyz); }
    vmax = length(vi);
  }
  sMin[li] = dmin; sMax[li] = vmax; sBad[li] = bad;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) { sMin[li] = min(sMin[li], sMin[li + s]); sMax[li] = max(sMax[li], sMax[li + s]); sBad[li] += sBad[li + s]; }
    workgroupBarrier();
  }
  if (li == 0u) { diag[wid.x] = vec4f(sMin[0], sMax[0], sBad[0], 0.0); }
}`;

/** Unique edges of the triangles as [a0, b0, a1, b1, ...] (a < b). */
function uniqueEdges(tris) {
  const seen = new Set(), out = [];
  for (let t = 0; t < tris.length; t += 3) for (let e = 0; e < 3; e++) {
    const a = tris[t + e], b = tris[t + (e + 1) % 3];
    const lo = Math.min(a, b), hi = Math.max(a, b), key = lo * 4294967296 + hi;
    if (!seen.has(key)) { seen.add(key); out.push(lo, hi); }
  }
  return Uint32Array.from(out);
}

/** Vertex -> incident edges CSR: offsets (n+1) then (edge, other end) pairs. */
function edgeIncidence(n, edges) {
  const E = edges.length / 2, count = new Uint32Array(n);
  for (let k = 0; k < edges.length; k++) count[edges[k]]++;
  const ptr = new Uint32Array(n + 1);
  for (let i = 0; i < n; i++) ptr[i + 1] = ptr[i] + count[i];
  const fill = ptr.slice(0, n), pairs = new Uint32Array(2 * ptr[n]);
  for (let e = 0; e < E; e++) {
    const a = edges[2 * e], b = edges[2 * e + 1];
    pairs[2 * fill[a]] = e; pairs[2 * fill[a]++ + 1] = b;
    pairs[2 * fill[b]] = e; pairs[2 * fill[b]++ + 1] = a;
  }
  const out = new Uint32Array(n + 1 + pairs.length);
  out.set(ptr, 0);
  out.set(pairs, n + 1);
  return out;
}

function incidence(n, tris, hinges, elastics) {
  const T = tris.length / 3, H = hinges.length / 4;
  const el = elastics ?? [];
  const counts = new Uint32Array(n);
  for (let k = 0; k < tris.length; k++) counts[tris[k]]++;
  for (let k = 0; k < hinges.length; k++) counts[hinges[k]]++;
  for (let k = 0; k < el.length; k++) counts[el[k]]++;
  const ptr = new Uint32Array(n + 1);
  for (let i = 0; i < n; i++) ptr[i + 1] = ptr[i] + counts[i];
  const fill = ptr.slice(0, n);
  const entries = new Uint32Array(ptr[n]);
  for (let k = 0; k < tris.length; k++) entries[fill[tris[k]]++] = k;                       // triangle t corner a -> 3t + a
  for (let k = 0; k < hinges.length; k++) entries[fill[hinges[k]]++] = 3 * T + k;          // hinge h slot j -> 3T + 4h + j
  for (let k = 0; k < el.length; k++) entries[fill[el[k]]++] = 3 * T + 4 * H + k;          // elastic s end j -> 3T + 4H + 2s + j
  const out = new Uint32Array(n + 1 + entries.length);
  out.set(ptr, 0);
  out.set(entries, n + 1);
  return out;
}

export class ClothSim {
  /**
   * @param {GPUDevice} device
   * @param {object} model see cloth-mesh.mjs buildModel / WebDrapeSession.live_export
   * @param {{dt?:number, iterations?:number, gravity?:number[], contact?:{radius:number, stiffness:number,
   *          friction:number, eps?:number}, nedo:{W:number, D:number, params:Float32Array, eps?:number,
   *          initialScale?:number}, selfContact?:object|null}} o  selfContact: cloth-cloth contact (self-gpu.mjs options)
   */
  constructor(device, model, o) {
    this.device = device;
    this.model = model;
    device.pushErrorScope("validation");
    const n = (this.n = model.n);
    const T = (this.T = model.tris.length / 3);
    const H = (this.H = model.hinges.length / 4);
    const nEl = (this.S = model.elastics ? model.elastics.length / 2 : 0);
    if (nEl > 0 && !(model.elasticRest && model.elasticEa)) {
      throw new Error("a garment with elastic segments needs elastic_rest and elastic_ea (re-bake it)");
    }
    this.dt = o.dt ?? 1 / 300;
    this.iterations = o.iterations ?? 5;
    const contact = { radius: 2e-3, stiffness: 1000, friction: 0.5, ...o.contact };
    contact.eps = contact.eps ?? 0.01 * this.dt;
    this.contact = contact;
    const S = GPUBufferUsage.STORAGE, CD = GPUBufferUsage.COPY_DST, CS = GPUBufferUsage.COPY_SRC;
    const owned = (this.owned = []);
    const buf = (size, usage = S | CD | CS) => { const b = device.createBuffer({ size: Math.max(16, Math.ceil(size / 16) * 16), usage }); owned.push(b); return b; };
    const U = GPUBufferUsage.UNIFORM | CD;
    this.counts = buf(48, U);
    this.phys = buf(48, U);
    this.coll = buf(16 + 8 * 16, U);
    // edges for edge-midpoint contact (cloth-gpu VERTEX, body-gpu CONTACT)
    this.edges = uniqueEdges(model.tris);
    this.E = this.edges.length / 2;
    // cloth-cloth penalty ½·k·max(0, r − d)² (upstream NeDO's k and r); its planes come from self-gpu.mjs
    this.selfPenalty = { radius: o.selfContact?.penaltyRadius ?? 2e-3, stiffness: o.selfContact?.penaltyStiffness ?? 1000 };
    this.writePhys(o.gravity ?? [0, 0, -9.81]);
    device.queue.writeBuffer(this.coll, 0, new Float32Array(36));

    this.x = buf(n * 16); this.v = buf(n * 16); this.xPrev = buf(n * 16); this.xt = buf(n * 16);
    this.grad = buf(n * 16);
    // vertex planes, then edge-midpoint planes, then (cloth-cloth contact) a penalty plane per vertex
    this.contactBuf = buf((n + this.E) * 48 + (o.selfContact ? n * 32 : 0));
    this.triForce = buf(3 * T * 16);
    this.hingeForce = buf(Math.max(1, 4 * H + 2 * nEl) * 16);
    this.tri = buf(T * 16); this.triG = buf(T * 32); this.mats = buf(model.materials.length * 48);
    this.hinge = buf(Math.max(1, H) * 16); this.hingeK = buf(Math.max(1, H) * 16); this.hingeW = buf(Math.max(1, H) * 4);
    this.elasticV = buf(Math.max(1, nEl) * 8); this.elasticP = buf(Math.max(1, nEl) * 8);
    const incVertex = incidence(n, model.tris, model.hinges, model.elastics);
    const incEdge = edgeIncidence(n, this.edges);
    // inc = [element CSR | edge CSR | edge endpoints (a, b) per edge]
    const incData = new Uint32Array(incVertex.length + incEdge.length + this.edges.length);
    incData.set(incVertex, 0);
    incData.set(incEdge, incVertex.length);
    incData.set(this.edges, incVertex.length + incEdge.length);
    this.edgeBase = incVertex.length;
    this.edgeListBase = incVertex.length + incEdge.length;
    // the production models of this garment (live_export header compression_model / bending_model)
    this.flags = (model.compressionModel === "principal" ? 1 : 0) | (model.bendingModel === "discrete_shells" ? 2 : 0)
      | (o.selfContact ? 4 : 0);
    if ((this.flags & 2) && H > 0 && !(model.hingeDihedralWeight && model.hingeOrient && model.hingeRest)) {
      throw new Error("a Discrete Shells garment needs hinge_dihedral_weight, hinge_orient and hinge_rest_angle (re-bake it)");
    }
    device.queue.writeBuffer(this.counts, 0, new Uint32Array([n, T, H, 0, this.E, this.edgeBase, this.edgeListBase, this.flags, nEl, 0, 0, 0]));
    this.inc = buf(incData.byteLength);
    this.nDiag = Math.ceil(n / 256);
    this.diag = buf(this.nDiag * 16);
    device.queue.writeBuffer(this.inc, 0, incData);
    this.upload(model);

    const graphEdges = meshEdges(model.tris);
    for (let s = 0; s < nEl; s++) graphEdges.push([model.elastics[2 * s], model.elastics[2 * s + 1]]);
    const graph = buildGraph(n, graphEdges);
    // with cloth-cloth contact NeDO's update is truncated per vertex between its proposal and its application:
    // self-gpu.mjs writes each vertex's fraction (trunc) and then the displacement it takes (applied)
    this.trunc = buf(n * 4);
    device.queue.writeBuffer(this.trunc, 0, new Float32Array(n).fill(1));
    this.applied = o.selfContact ? buf(n * 16) : null;
    this.net = new NedoNet(device, { ...o.nedo, n, graph, frame: "yup", split: !!o.selfContact,
      buffers: { grad: this.grad, x: this.x, trunc: this.trunc, ...(this.applied ? { applied: this.applied } : {}) } });

    const pipe = (code, label) => device.createComputePipeline({ label, layout: "auto",
      compute: { module: device.createShaderModule({ code, label }), entryPoint: "main" } });
    const group = (p, entries) => device.createBindGroup({ layout: p.getBindGroupLayout(0),
      entries: entries.map(([binding, buffer]) => ({ binding, resource: { buffer } })) });
    const p = {
      tri: pipe(TRI, "cloth-tri"), hinge: pipe(HINGE, "cloth-hinge"), elastic: pipe(ELASTIC, "cloth-elastic"),
      vertex: pipe(VERTEX, "cloth-vertex"), coll: pipe(COLLIDERS, "cloth-colliders"), begin: pipe(BEGIN, "cloth-begin"),
      end: pipe(END, "cloth-end"), diag: pipe(DIAG, "cloth-diag"),
    };
    const nv = Math.ceil(n / 256);
    this.passes = {
      begin: [{ p: p.begin, g: group(p.begin, [[0, this.counts], [1, this.phys], [2, this.x], [3, this.v], [4, this.xPrev], [5, this.xt]]), n: nv }],
      collide: [{ p: p.coll, g: group(p.coll, [[0, this.counts], [1, this.phys], [2, this.coll], [3, this.xPrev], [4, this.contactBuf]]), n: nv }],
      gradient: [
        { p: p.tri, g: group(p.tri, [[0, this.counts], [1, this.x], [2, this.tri], [3, this.triG], [4, this.mats], [5, this.triForce]]), n: Math.ceil(T / 64) },
        ...(H > 0 ? [{ p: p.hinge, g: group(p.hinge, [[0, this.counts], [1, this.x], [2, this.hinge], [3, this.hingeK], [4, this.hingeW], [5, this.hingeForce]]), n: Math.ceil(H / 64) }] : []),
        ...(nEl > 0 ? [{ p: p.elastic, g: group(p.elastic, [[0, this.counts], [1, this.x], [2, this.elasticV], [3, this.elasticP], [4, this.hingeForce]]), n: Math.ceil(nEl / 64) }] : []),
        { p: p.vertex, g: group(p.vertex, [[0, this.counts], [1, this.phys], [2, this.x], [3, this.xt], [4, this.xPrev], [5, this.inc], [6, this.triForce], [7, this.contactBuf], [8, this.grad], [9, this.hingeForce]]), n: nv },
      ],
      end: [{ p: p.end, g: group(p.end, [[0, this.counts], [1, this.phys], [2, this.x], [3, this.xPrev], [4, this.v]]), n: nv }],
      diag: [{ p: p.diag, g: group(p.diag, [[0, this.counts], [1, this.x], [2, this.v], [3, this.contactBuf], [4, this.diag]]), n: this.nDiag }],
    };
    this.colliderPass = this.passes.collide; // replaced by a mesh collider for bodies
    this.time = 0;
    this.self = o.selfContact ? new SelfContact(device, this, o.selfContact) : null;
    /** Resolves when every shader and pipeline compiled; rejects with the first validation error. */
    this.ready = Promise.all([this.net.ready, this.self?.ready, device.popErrorScope().then(e => { if (e) throw new Error(`cloth GPU setup: ${e.message}`); })]);
  }

  writePhys(gravity) {
    const c = this.contact;
    this.device.queue.writeBuffer(this.phys, 0, new Float32Array([
      1 / (this.dt * this.dt), this.dt, c.radius, c.stiffness,
      gravity[0], gravity[1], gravity[2], c.friction,
      c.eps, this.selfPenalty.radius, this.selfPenalty.stiffness, 0]));
  }

  upload(model) {
    const { device, n } = this;
    const T = this.T, H = this.H, nEl = this.S;
    const x4 = new Float32Array(4 * n), xt4 = new Float32Array(4 * n), v4 = new Float32Array(4 * n);
    for (let i = 0; i < n; i++) {
      for (let a = 0; a < 3; a++) { x4[4 * i + a] = model.x[3 * i + a]; xt4[4 * i + a] = model.x[3 * i + a]; v4[4 * i + a] = model.v?.[3 * i + a] ?? 0; }
      xt4[4 * i + 3] = model.mass[i];
    }
    device.queue.writeBuffer(this.x, 0, x4);
    device.queue.writeBuffer(this.xPrev, 0, x4);
    device.queue.writeBuffer(this.xt, 0, xt4);
    device.queue.writeBuffer(this.v, 0, v4);
    const tri = new Uint32Array(4 * T), triG = new Float32Array(8 * T);
    for (let t = 0; t < T; t++) {
      tri.set([model.tris[3 * t], model.tris[3 * t + 1], model.tris[3 * t + 2], model.triMat[t]], 4 * t);
      triG.set(model.triG.subarray(6 * t, 6 * t + 6), 8 * t);
      triG[8 * t + 6] = model.triArea[t];
    }
    device.queue.writeBuffer(this.tri, 0, tri);
    device.queue.writeBuffer(this.triG, 0, triG);
    const mats = new Float32Array(12 * model.materials.length);
    model.materials.forEach((m, k) => {
      mats.set([m.q[0][0], m.q[0][1], m.q[0][2], m.compression[0],
        m.q[1][0], m.q[1][1], m.q[1][2], m.compression[1],
        m.q[2][0], m.q[2][1], m.q[2][2], m.transition], 12 * k);
    });
    device.queue.writeBuffer(this.mats, 0, mats);
    if (H > 0) {
      device.queue.writeBuffer(this.hinge, 0, model.hinges);
      const rigidity = h => (model.hingeBending ? model.hingeBending[h] : model.bending);
      if (this.flags & 2) {
        // Discrete Shells: per hinge (B·w_d, orient, θ₀, -) in place of the quadratic stencil
        const k = new Float32Array(4 * H);
        for (let h = 0; h < H; h++) k.set([rigidity(h) * model.hingeDihedralWeight[h], model.hingeOrient[h], model.hingeRest[h], 0], 4 * h);
        device.queue.writeBuffer(this.hingeK, 0, k);
      } else {
        device.queue.writeBuffer(this.hingeK, 0, model.hingeK);
      }
      const w = new Float32Array(H);
      for (let h = 0; h < H; h++) w[h] = rigidity(h) * model.hingeWeight[h];
      device.queue.writeBuffer(this.hingeW, 0, w);
    }
    if (nEl > 0) {
      device.queue.writeBuffer(this.elasticV, 0, model.elastics);
      const ep = new Float32Array(2 * nEl);
      for (let s = 0; s < nEl; s++) { ep[2 * s] = model.elasticRest[s]; ep[2 * s + 1] = model.elasticEa[s]; }
      device.queue.writeBuffer(this.elasticP, 0, ep);
    }
  }

  /** Analytic colliders for tests and the benchmark: floor height (or null) and spheres {c0, c1, r}. */
  setColliders({ floorZ = null, spheres = [] }) {
    const d = new Float32Array(36);
    if (floorZ !== null) { d[0] = floorZ; d[1] = 1; }
    spheres.slice(0, 4).forEach((s, k) => {
      d.set([s.c1[0], s.c1[1], s.c1[2], s.r], 4 + 8 * k);
      d.set([s.c0[0], s.c0[1], s.c0[2], 0], 8 + 8 * k);
    });
    this.device.queue.writeBuffer(this.coll, 0, d);
    this.device.queue.writeBuffer(this.counts, 12, new Uint32Array([Math.min(4, spheres.length)]));
  }

  encodePasses(pass, list) {
    for (const { p, g, n } of list) { pass.setPipeline(p); pass.setBindGroup(0, g); pass.dispatchWorkgroups(n); }
  }

  /** One substep into an open compute pass; `s` is its index within the frame (a body collider uses it). */
  encodeSubstep(pass, s = 0) {
    this.encodePasses(pass, this.passes.begin);
    this.encodePasses(pass, this.colliderPassFor ? this.colliderPassFor(s) : this.colliderPass);
    this.self?.encodeSubstepStart(pass);
    for (let k = 0; k < this.iterations; k++) {
      this.encodePasses(pass, this.passes.gradient);
      this.net.encodeInto(pass);
      if (this.self) { this.self.encodeTruncation(pass); this.net.encodeApply(pass); }
    }
    this.encodePasses(pass, this.passes.end);
    this.time += this.dt;
  }

  /** `count` substeps as one submission. */
  step(count = 1) {
    const enc = this.device.createCommandEncoder();
    const pass = enc.beginComputePass();
    for (let s = 0; s < count; s++) this.encodeSubstep(pass);
    this.encodePasses(pass, this.passes.diag);
    pass.end();
    this.device.queue.submit([enc.finish()]);
  }

  async readPositions() {
    const { readBuffer } = await import("./nedo-net.mjs");
    const raw = new Float32Array(await readBuffer(this.device, this.x, this.n * 16));
    const out = new Float32Array(3 * this.n);
    for (let i = 0; i < this.n; i++) { out[3 * i] = raw[4 * i]; out[3 * i + 1] = raw[4 * i + 1]; out[3 * i + 2] = raw[4 * i + 2]; }
    return out;
  }

  async readGradient() {
    const { readBuffer } = await import("./nedo-net.mjs");
    const raw = new Float32Array(await readBuffer(this.device, this.grad, this.n * 16));
    const out = new Float32Array(3 * this.n);
    for (let i = 0; i < this.n; i++) { out[3 * i] = raw[4 * i]; out[3 * i + 1] = raw[4 * i + 1]; out[3 * i + 2] = raw[4 * i + 2]; }
    return out;
  }

  /** Min signed distance to the contact planes (m), max speed (m/s), non-finite vertex count, and NeDO stats. */
  async diagnostics() {
    const { readBuffer } = await import("./nedo-net.mjs");
    const [d, s] = await Promise.all([readBuffer(this.device, this.diag, this.nDiag * 16), readBuffer(this.device, this.net.stats, 64)]);
    const a = new Float32Array(d), st = new Float32Array(s);
    let minD = Infinity, maxV = 0, bad = 0;
    for (let k = 0; k < this.nDiag; k++) { minD = Math.min(minD, a[4 * k]); maxV = Math.max(maxV, a[4 * k + 1]); bad += a[4 * k + 2]; }
    return { minDistance: minD, maxSpeed: maxV, nonFinite: bad, rms: st[0], logScale: [st[8], st[9], st[10]], time: this.time };
  }

  destroy() { this.net.destroy(); for (const b of this.owned) b.destroy(); }
}
