// The live cloth time step on WebGPU, solved by vertex block descent (default) or by NeDO.
//
// Per substep (h, default 1/300 s, the checkpoint's own step):
//   begin    x_prev = x, x̃ = x_prev + h·v (damped), candidate x = x̃ (block descent: plus its share of gravity); contact
//            planes from the colliders at the substep's end (closest point, outward normal, body motion) and the lagged
//            normal force at x_prev; with cloth-cloth contact (self-gpu.mjs) the closest other cloth triangle's plane
//            per vertex and edge midpoint
//   solve    the minimum of the incremental potential G: inertia ½·m/h²·|x − x̃|², gravity, membrane, hinge and elastic
//            energies, body penalty ½·k·max(0, r − d)², smoothed lagged Coulomb friction and the cloth-cloth pair
//            penalty. Block descent: colour sweeps of per-vertex Newton steps (VBD). NeDO: k times element
//            gradients -> per-vertex gather (G's gradient and each vertex's share of G) -> GUARD keeps the lowest-G
//            iterate -> NeDO forward pass -> x += update; then the best iterate, polished by block-descent sweeps
//   end      v = (x − x_prev)/h
// The incremental potential is the production solver's discretisation (crates/ftx-drape/src/elements.rs:
// `MembraneElement::local_with_model` gradient with axis-aligned or principal-strain compression softening,
// `Hinge::local_with_model` gradient, quadratic or Discrete Shells, and `ElasticSegment::local` gradient),
// in f32. The optional preview penalty acts on raw membrane strain in TRI and VBD only.
// Body contact follows upstream NeDO (a plane per vertex and a penalty), not the production IPC barrier: a body
// that overtakes a vertex within one substep yields a restoring force instead of an infeasible start.
// No float atomics: elements write their per-vertex forces, vertices gather them through a CSR.

import { NedoNet, buildGraph, readBuffer } from "./nedo-net.mjs";
import { meshEdges } from "./cloth-mesh.mjs";
import { SelfContact, selfContactOptions, SELF_LIST_CAP, SELF_SLOTS } from "./self-gpu.mjs?sweep=2";

/** Block-descent sweeps per substep by default (docs/live-cloth-plan.md, "Why block descent"). */
export const VBD_ITERATIONS = 14;

// flags: 1 = principal-strain compression softening (CompressionModel::Principal), 2 = Discrete Shells hinges
// (BendingModel::DiscreteShells), 4 = cloth-cloth contact (self-gpu.mjs), 8 = block descent starts from the last
// step's acceleration (the option steady: false), 16 = rigid translation correction, 32 = bound the deforming part of
// the initial VBD guess.
const STRUCTS = /* wgsl */ `
// eList: the edge endpoint pairs in inc; selfLists: the cloth-cloth pair lists' first vec4 in the contact buffer
struct Counts { n: u32, T: u32, H: u32, nColl: u32, E: u32, eBase: u32, eList: u32, flags: u32, S: u32, selfLists: u32, pad2: u32, pad3: u32 };
// a = (1/h², h, r, k)  b = (gravity.xyz, mu)  c = (eps, self r, self k, block-descent step cap)
// d = (velocity kept per step exp(−c·h), rayleighMem/h, rayleighBend/h, -)
struct Phys { a: vec4f, b: vec4f, c: vec4f, d: vec4f };
fn finite1(v: f32) -> bool { return (bitcast<u32>(v) & 0x7f800000u) != 0x7f800000u; }
fn finite3(v: vec3f) -> bool {
  let m = 0x7f800000u;
  return (bitcast<u32>(v.x) & m) != m && (bitcast<u32>(v.y) & m) != m && (bitcast<u32>(v.z) & m) != m;
}
// tanh without overflow for any finite input
fn tanhs(x: f32) -> f32 { let t = exp(-2.0 * abs(x)); let r = (1.0 - t) / (1.0 + t); return select(-r, r, x >= 0.0); }
// f1(y)/y of the smoothed lagged Coulomb friction (IPC's f1, slip y per step, eps the static band)
fn frictionScale(y: f32, eps: f32) -> f32 { if (y < eps) { return 2.0 / eps - y / (eps * eps); } return 1.0 / max(y, 1e-30); }
// f0(y), the potential whose derivative is f1 (IPC's f0: y²/ε − y³/(3ε²) + ε/3 inside the static band, else y)
fn frictionPotential(y: f32, eps: f32) -> f32 { if (y < eps) { return y * y / eps - y * y * y / (3.0 * eps * eps) + eps / 3.0; } return y; }
`;

// The principal-strain compression softening of elements/compression.rs (value and first derivative only: the GPU
// needs the gradient): the C² tanh blend φ applied to the eigenvalues of the 2×2 Green strain through the spectral
// formula, with its Fréchet derivative from projectors and the first divided difference of φ.
const PRINCIPAL = /* wgsl */ `
// φ(e), φ'(e) and the negative branch's tanh, reused in the exact secant.
fn blend(e: f32, r: f32, delta: f32) -> vec3f {
  if (e >= 0.0 || r >= 1.0) { return vec3f(e, 1.0, 0.0); }
  let t = tanhs(e / delta);
  return vec3f(r * e + (1.0 - r) * delta * t, r + (1.0 - r) * (1.0 - t * t), t);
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
fn slopeOf(mean: f32, radius: f32, r: f32, delta: f32, tl: f32, th: f32) -> f32 {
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
  if (hi < 0.0) { return r + (1.0 - r) * delta * (th - tl) / gap; }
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
  let slope = slopeOf(mean, radius, r, delta, lower.z, upper.z);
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
// Value-only principal compression softening Φ(e) (no Jacobian or Gauss quadrature) for xPrev Rayleigh reference strain.
fn principalSoftenEff(e: vec3f, r: f32, delta: f32) -> vec3f {
  let mean = 0.5 * (e.x + e.y);
  let diff = 0.5 * (e.x - e.y);
  let shear = 0.5 * e.z;
  let radius = length(vec2f(diff, shear));
  let lo = mean - radius; let hi = mean + radius;
  if (r >= 1.0 || lo >= 0.0) { return e; }
  let lower = blend(lo, r, delta);
  if (radius == 0.0) { return vec3f(lower.x, lower.x, 0.0); }
  let upper = blend(hi, r, delta);
  let a = 0.5 * (lower.x + upper.x);
  let s = select(lower.y, 0.5 * (upper.x - lower.x) / radius, radius > 1e-5 * delta);
  return vec3f(a + s * diff, a - s * diff, s * e.z);
}
`;

const TRI = STRUCTS + PRINCIPAL + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> tri: array<vec4u>;
@group(0) @binding(3) var<storage, read> triG: array<vec4f>;
@group(0) @binding(4) var<storage, read> mats: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> triForce: array<vec4f>;
@group(0) @binding(6) var<uniform> P: Phys;
@group(0) @binding(7) var<storage, read> xPrev: array<vec4f>;
fn triStrainPrev(v: vec3u, g1: vec2f, g2: vec2f, m0w: f32, m1w: f32, delta: f32) -> vec3f {
  let x0 = xPrev[v.x].xyz;
  let d1 = xPrev[v.y].xyz - x0; let d2 = xPrev[v.z].xyz - x0;
  let f1 = d1 * g1.x + d2 * g2.x; let f2 = d1 * g1.y + d2 * g2.y;
  let e = vec3f(0.5 * (dot(f1, f1) - 1.0), 0.5 * (dot(f2, f2) - 1.0), dot(f1, f2));
  if ((C.flags & 1u) != 0u) {
    let r = select(sqrt(sqrt(m0w)) * sqrt(sqrt(m1w)), sqrt(m0w), m0w == m1w);
    return principalSoftenEff(e, r, delta);
  }
  var eff = e;
  let comp = vec2f(m0w, m1w);
  for (var i = 0u; i < 2u; i++) {
    let r = sqrt(comp[i]);
    if (e[i] < 0.0 && r < 1.0) { eff[i] = r * e[i] + (1.0 - r) * delta * tanhs(e[i] / delta); }
  }
  return eff;
}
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
  let rMem = P.d.y;
  if ((C.flags & 1u) != 0u) {
    // principal-strain softening with the scalar ratio r = (c0·c1)^(1/4) (elements.rs principal_ratio)
    let r = select(sqrt(sqrt(m0.w)) * sqrt(sqrt(m1.w)), sqrt(m0.w), m0.w == m1.w);
    let soft = principalSoften(e, r, delta);
    let sig = vec3f(dot(m0.xyz, soft.eff), dot(m1.xyz, soft.eff), dot(m2.xyz, soft.eff));
    var sigTot = sig;
    var psi = area * dot(sig, soft.eff) / 6.0;
    if (rMem > 0.0) {
      let deff = soft.eff - triStrainPrev(v.xyz, g1, g2, m0.w, m1.w, delta);
      let sigD = rMem * vec3f(dot(m0.xyz, deff), dot(m1.xyz, deff), dot(m2.xyz, deff));
      sigTot += sigD;
      psi += area * dot(sigD, deff) / 6.0;
    }
    // stress pulled back to the raw strain: Σ_r σ_r ∂Φ_r/∂e_p
    var sr = area * vec3f(dot(sigTot, soft.jac[0]), dot(sigTot, soft.jac[1]), dot(sigTot, soft.jac[2]));
    // Preview regularization Ak(E:E)³/6 on raw Green strain. e.z is engineering shear.
    // Each corner contributes one third of the energy to the NeDO objective.
    if (gb.w > 0.0) {
      let g = vec3f(e.xy, 0.5 * e.z);
      let q = dot(e, g);
      let w = area * gb.w * q * q;
      sr += w * g;
      psi += w * q / 18.0;
    }
    triForce[3u * t] = vec4f(sr.x * g0.x * f1 + sr.y * g0.y * f2 + sr.z * (g0.x * f2 + g0.y * f1), psi);
    triForce[3u * t + 1u] = vec4f(sr.x * g1.x * f1 + sr.y * g1.y * f2 + sr.z * (g1.x * f2 + g1.y * f1), psi);
    triForce[3u * t + 2u] = vec4f(sr.x * g2.x * f1 + sr.y * g2.y * f2 + sr.z * (g2.x * f2 + g2.y * f1), psi);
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
  var sigTot = sigma;
  var psi = area * dot(sigma, eff) / 6.0;
  if (rMem > 0.0) {
    let deff = eff - triStrainPrev(v.xyz, g1, g2, m0.w, m1.w, delta);
    let sigD = rMem * vec3f(dot(m0.xyz, deff), dot(m1.xyz, deff), dot(m2.xyz, deff));
    sigTot += sigD;
    psi += area * dot(sigD, deff) / 6.0;
  }
  let s0 = area * sigTot.x * dphi.x; let s1 = area * sigTot.y * dphi.y; let s2 = area * sigTot.z;
  triForce[3u * t] = vec4f(s0 * g0.x * f1 + s1 * g0.y * f2 + s2 * (g0.x * f2 + g0.y * f1), psi);
  triForce[3u * t + 1u] = vec4f(s0 * g1.x * f1 + s1 * g1.y * f2 + s2 * (g1.x * f2 + g1.y * f1), psi);
  triForce[3u * t + 2u] = vec4f(s0 * g2.x * f1 + s1 * g2.y * f2 + s2 * (g2.x * f2 + g2.y * f1), psi);
}`;

const HINGE = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> hinge: array<vec4u>;
@group(0) @binding(3) var<storage, read> hingeK: array<vec4f>;
@group(0) @binding(4) var<storage, read> hingeW: array<f32>;
@group(0) @binding(5) var<storage, read_write> hingeForce: array<vec4f>;
@group(0) @binding(6) var<uniform> P: Phys;
@group(0) @binding(7) var<storage, read> xPrev: array<vec4f>;
fn wrapPi(a: f32) -> f32 {
  if (a > 3.14159265) { return a - 6.2831853; }
  if (a < -3.14159265) { return a + 6.2831853; }
  return a;
}
fn dihedralPrev(v: vec4u, orient: f32) -> vec2f {
  let p0 = xPrev[v.x].xyz; let p1 = xPrev[v.y].xyz; let p2 = xPrev[v.z].xyz; let p3 = xPrev[v.w].xyz;
  let e = p1 - p0; let l2 = dot(e, e);
  let n0 = cross(e, p2 - p0); let n1 = cross(p3 - p0, e);
  let a0 = dot(n0, n0); let a1 = dot(n1, n1);
  if (!(l2 > 0.0 && a0 > 0.0 && a1 > 0.0)) { return vec2f(0.0, 0.0); }
  let y = dot(cross(n1, n0), e) / sqrt(l2); let c0 = dot(n0, n1);
  let sc = max(abs(c0), abs(y));
  return vec2f(orient * atan2(y / sc, c0 / sc), 1.0);
}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let h = gid.x;
  if (h >= C.H) { return; }
  let v = hinge[h];
  let k = hingeK[h];
  let rBend = P.d.z;
  if ((C.flags & 2u) != 0u) {
    // Discrete Shells (elements.rs dihedral_local): ½·c·(θ − θ₀)² + ½·(β/h)·c·(θ − θ_prev)²
    let p0 = x[v.x].xyz; let p1 = x[v.y].xyz; let p2 = x[v.z].xyz; let p3 = x[v.w].xyz;
    let e = p1 - p0;
    let l2 = dot(e, e);
    let n0 = cross(e, p2 - p0); let n1 = cross(p3 - p0, e);
    let a0 = dot(n0, n0); let a1 = dot(n1, n1);
    var f0 = vec3f(0.0); var f1 = vec3f(0.0); var f2 = vec3f(0.0); var f3 = vec3f(0.0);
    var psi = 0.0;
    if (l2 > 0.0 && a0 > 0.0 && a1 > 0.0) {
      let l = sqrt(l2);
      let y = dot(cross(n1, n0), e) / l; let c0 = dot(n0, n1);
      let sc = max(abs(c0), abs(y));
      let theta = k.y * atan2(y / sc, c0 / sc);
      var dStep = 0.0;
      if (rBend > 0.0) {
        let prev = dihedralPrev(v, k.y);
        if (prev.y != 0.0) { dStep = wrapPi(theta - prev.x); }
      }
      let c = k.x * ((theta - k.z) + rBend * dStep) * k.y;
      psi = 0.125 * k.x * ((theta - k.z) * (theta - k.z) + rBend * dStep * dStep);
      let g2 = n0 * (l / a0); let g3 = n1 * (l / a1);
      let t0 = dot(p2 - p0, e) / l2; let t1 = dot(p3 - p0, e) / l2;
      f0 = c * (-(1.0 - t0) * g2 - (1.0 - t1) * g3);
      f1 = c * (-t0 * g2 - t1 * g3);
      f2 = c * g2; f3 = c * g3;
    }
    hingeForce[4u * h] = vec4f(f0, psi);
    hingeForce[4u * h + 1u] = vec4f(f1, psi);
    hingeForce[4u * h + 2u] = vec4f(f2, psi);
    hingeForce[4u * h + 3u] = vec4f(f3, psi);
    return;
  }
  // Σ_i k_i x_i with Σ_i k_i = 0, from differences (exact in f32 for nearby vertices), as the membrane does
  let x0 = x[v.x].xyz;
  let s = k.y * (x[v.y].xyz - x0) + k.z * (x[v.z].xyz - x0) + k.w * (x[v.w].xyz - x0);
  var c = hingeW[h] * s;
  var psi = 0.125 * dot(c, s);
  if (rBend > 0.0) {
    let xp0 = xPrev[v.x].xyz;
    let ds = s - (k.y * (xPrev[v.y].xyz - xp0) + k.z * (xPrev[v.z].xyz - xp0) + k.w * (xPrev[v.w].xyz - xp0));
    c += (rBend * hingeW[h]) * ds;
    psi += 0.125 * rBend * hingeW[h] * dot(ds, ds);
  }
  hingeForce[4u * h] = vec4f(k.x * c, psi);
  hingeForce[4u * h + 1u] = vec4f(k.y * c, psi);
  hingeForce[4u * h + 2u] = vec4f(k.z * c, psi);
  hingeForce[4u * h + 3u] = vec4f(k.w * c, psi);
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
  // g'(e) and g(e): the C² blend's slope and its integral (zero when slack)
  var g1 = 0.0;
  var g0 = 0.0;
  if (e >= 0.0) {
    g1 = e + 0.5 * onset;
    g0 = 0.5 * e * e + 0.5 * onset * e + onset * onset / 6.0;
  } else if (e > -onset) {
    let t = e + onset;
    g1 = (t * t) / (2.0 * onset);
    g0 = t * t * t / (6.0 * onset);
  }
  var f = vec3f(0.0);
  var psi = 0.0;
  if (l > 0.0 && g1 > 0.0 && rest > 0.0) {
    f = ((ea / rest) * g1 / l) * d;
    psi = 0.5 * (ea / rest) * g0;
  }
  let base = 4u * C.H + 2u * s;
  hingeForce[base] = vec4f(-f, psi);
  hingeForce[base + 1u] = vec4f(f, psi);
}`;

// Vertex block descent (Chen, Liu, Yang & Yuksel, "Vertex Block Descent", SIGGRAPH 2024) on the same incremental
// potential G: per vertex the 3×3 Newton step on G with every other vertex held, x_i += H_ii⁻¹·(−∂G/∂x_i); vertices of
// one colour share no element (triangle, hinge, elastic segment), so a colour runs in parallel and colours run in
// sequence (Gauss–Seidel). H_ii is a positive definite Gauss–Newton block: inertia m/h²·I; membrane area·Jᵀ(jacᵀQ jac)J
// plus the geometric term clamped at zero (compression); quadratic hinge w·k_j²·I or Discrete Shells c·∇θ∇θᵀ; elastic
// tension; penalty k·n nᵀ (vertex and edge-midpoint planes); friction μλ·f1(y)/y·(I − n nᵀ) at both. Gradients are the
// same formulas as TRI/HINGE/ELASTIC/VERTEX above. One step is capped at P.c.w metres. Every sweep lowers G (checked
// against an f64 evaluation of G on the bolero, docs/live-cloth-plan.md).
const SELF_FNS = /* wgsl */ `
// Cloth-cloth pairs (self-gpu.mjs PENALTY): SELF_SLOTS planes per point P (vertex i < n, edge anchor n + e) after the
// body planes, each 3 vec4: (b, weight or 0 if absent), (n, r), (tri vertices, lamSelf).
// Lists per vertex store pSlot = SELF_SLOTS*P + sl.
const SELF_SLOTS: u32 = ${SELF_SLOTS}u;
fn selfPlane(pSlot: u32) -> u32 { return 3u * (C.n + C.E) + 3u * pSlot; }
// The two ends traverse the same edge in opposite directions. Use the stored
// edge order so the normal force and Coulomb reaction have the same lever arm.
fn selfWeight(k: u32, e: u32, i: u32) -> f32 {
  let t = contact[k].w;
  return select(1.0 - t, t, inc[C.eList + 2u * e + 1u] == i);
}
fn selfTriPoint(k: u32) -> vec3f {
  let b = contact[k]; let t = contact[k + 2u];
  return b.x * x[u32(t.x)].xyz + b.y * x[u32(t.y)].xyz + b.z * x[u32(t.z)].xyz;
}
fn selfTriDisp(k: u32) -> vec3f {
  let b = contact[k]; let t = contact[k + 2u];
  let a = u32(t.x); let c = u32(t.y); let d = u32(t.z);
  return b.x * (x[a].xyz - xPrev[a].xyz) + b.y * (x[c].xyz - xPrev[c].xyz) + b.z * (x[d].xyz - xPrev[d].xyz);
}
fn selfPoint(pSlot: u32) -> vec3f {
  let p = pSlot / SELF_SLOTS;
  if (p < C.n) { return x[p].xyz; }
  let e = p - C.n;
  return mix(x[inc[C.eList + 2u * e]].xyz, x[inc[C.eList + 2u * e + 1u]].xyz, contact[selfPlane(pSlot)].w);
}
fn selfPointDisp(pSlot: u32) -> vec3f {
  let p = pSlot / SELF_SLOTS;
  if (p < C.n) { return x[p].xyz - xPrev[p].xyz; }
  let e = p - C.n;
  let a = inc[C.eList + 2u * e]; let b = inc[C.eList + 2u * e + 1u];
  return mix(x[a].xyz - xPrev[a].xyz, x[b].xyz - xPrev[b].xyz, contact[selfPlane(pSlot)].w);
}
fn selfBary(k: u32, v: u32) -> f32 {
  let b = contact[k]; let t = contact[k + 2u];
  return select(select(b.z, b.y, u32(t.y) == v), b.x, u32(t.x) == v);
}
fn selfWord(w: u32) -> u32 { let q = contact[C.selfLists + w / 4u]; return bitcast<u32>(q[w % 4u]); }
const SELF_LIST_CAP: u32 = ${SELF_LIST_CAP}u;
`;

// A learned step can clear a new contact by too much. Block descent
// relaxes the resulting rigid motion very slowly on a stiff sheet.
// Try returning towards free flight along the line from the guarded
// iterate. Each frozen pair's signed gap is affine along this line.
// Stop at the first penalty boundary, including body and floor planes.
const CONTACT_TRIAL = STRUCTS + SELF_FNS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;       // xBest
@group(0) @binding(2) var<storage, read> xPrev: array<vec4f>;   // reference for *Disp here is free flight (xt)
@group(0) @binding(3) var<storage, read> inc: array<u32>;
@group(0) @binding(4) var<storage, read> contact: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> trial: array<vec4f>;
@group(0) @binding(6) var<storage, read_write> groups: array<vec4u>;
@group(0) @binding(7) var<uniform> P: Phys;
var<workgroup> fraction: array<vec2f, 256>;
@compute @workgroup_size(256)
fn main(@builtin(local_invocation_index) li: u32) {
  var t = vec2f(1.0);
  for (var s = li; s < SELF_SLOTS * (C.n + C.E); s += 256u) {
    let q = selfPlane(s);
    if (contact[q].w == 0.0) { continue; }
    let plane = contact[q + 1u];
    let closing = dot(plane.xyz, selfPointDisp(s) - selfTriDisp(q));
    if (closing <= 0.0) { continue; }
    let slack = dot(plane.xyz, selfPoint(s) - selfTriPoint(q)) - plane.w;
    if (slack < closing) { t.x = min(t.x, max(slack, 0.0) / closing); }
  }
  // Body contacts constrain the return but never trigger it on their own.
  for (var i = li; i < C.n + C.E; i += 256u) {
    let cp = contact[3u * i];
    if (cp.w == 0.0) { continue; }
    var a = i;
    var b = i;
    if (i >= C.n) {
      let j = C.eList + 2u * (i - C.n);
      a = inc[j]; b = inc[j + 1u];
    }
    let n = contact[3u * i + 1u].xyz;
    let closing = dot(n, 0.5 * ((x[a].xyz - xPrev[a].xyz) + (x[b].xyz - xPrev[b].xyz)));
    if (closing <= 0.0) { continue; }
    let slack = dot(n, 0.5 * (x[a].xyz + x[b].xyz) - cp.xyz) - P.a.z;
    if (slack < closing) { t.y = min(t.y, max(slack, 0.0) / closing); }
  }
  fraction[li] = t;
  workgroupBarrier();
  for (var w = 128u; w > 0u; w >>= 1u) {
    if (li < w) { fraction[li] = min(fraction[li], fraction[li + w]); }
    workgroupBarrier();
  }
  let step = min(fraction[0].x, fraction[0].y);
  let evaluate = step > 0.0 && fraction[0].x < 1.0;
  // Zero workgroups skip the extra gradient and guard on a clear step.
  if (li < arrayLength(&groups)) { groups[li].z = select(0u, 1u, evaluate); }
  if (evaluate) {
    for (var i = li; i < C.n; i += 256u) {
      trial[i] = vec4f(x[i].xyz + step * (xPrev[i].xyz - x[i].xyz), trial[i].w);
    }
  }
}`;

const four = line => [0, 1, 2, 3].map(line).join("\n    ");
const VBD = STRUCTS + PRINCIPAL + SELF_FNS + /* wgsl */ `
// where each table starts in topo and coef
struct Layout { colourBase: u32, hingeBase: u32, elBase: u32, matBase: u32, hkBase: u32, hwBase: u32, epBase: u32, cornerBase: u32,
  firstBase: u32, pairHeads: u32, pairBase: u32, pairRows: u32, edgeBase: u32, edgeFirst: u32, edgeRows: u32, pad: u32 };
// one colour: its vertices in the colour lists, their element corners in the corner list, the colour solved just before
// it, whose new positions are still to be published to xSnap (prevCount 0: none), and its vertices' edges in the edge list
struct Colour { start: u32, count: u32, corner: u32, corners: u32, prevStart: u32, prevCount: u32, edge: u32, edges: u32 };
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<uniform> P: Phys;
@group(0) @binding(2) var<uniform> V: Layout;
@group(0) @binding(3) var<storage, read_write> x: array<vec4f>;
@group(0) @binding(4) var<storage, read> xt: array<vec4f>;       // x̃.xyz, mass in w
@group(0) @binding(5) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(6) var<storage, read> inc: array<u32>;        // element CSR | edge CSR | edge endpoints (as VERTEX)
// tri (v0, v1, v2, material) | hinge (4) | elastic (2) | vertices by colour | their element corners, colour by colour |
// each colour-ordered vertex's first corner within its colour | their edges (vertex, other end, edge), colour by colour |
// each colour-ordered vertex's first edge within its colour
@group(0) @binding(7) var<storage, read> topo: array<u32>;
@group(0) @binding(8) var<storage, read> coef: array<vec4f>;     // tri g (2 per tri, area in [1].z) | Q rows (3 per material) | hinge k | hinge w (4 per vec4) | (rest, EA)
@group(0) @binding(9) var<storage, read> contact: array<vec4f>;
// Colour-start positions [n], the substep's Rayleigh references [T, H], then three scratch rows per block: a colour's
// element corners before its solve, every vertex's exterior block before the rigid translation. Then two rows per edge of
// the colour's vertices (edgePlane). With cloth-cloth contact also three rows per contact pair of the colour, each vertex's
// (first pair, count) [n] and the pairs themselves, in the vertices' colour order.
@group(0) @binding(10) var<storage, read_write> xSnap: array<vec4f>;
@group(0) @binding(11) var<uniform> Q: Colour;
fn scratchRow(k: u32) -> u32 { return C.n + C.T + C.H + 3u * k; }
// Cloth-cloth contact, one row per pair of a vertex and a penalty plane it takes part in. Most vertices have none and a
// few have dozens, so walked vertex by vertex the busiest one set the time of its whole colour. Once per substep they are
// counted, placed and stored in colour order: (vertex, plane slot, weight, role), the role 0 for the plane's own point, 1
// for an end of its edge, 2 for a corner of its triangle (weight negative: the reaction). elements() evaluates a colour's
// pairs into rows. The friction force on the vertex is -drag * slide; drag has the weight's sign.
struct Pair { n: vec3f, d: f32, slide: vec3f, drag: f32, weight: f32, r: f32 };
// Where the opposing cloth was when the colour started: elements() runs before the colour moves and reads x while it is
// still publishing xSnap; colour() reads xSnap.
var<private> beforeColour: bool = false;
fn seen(v: u32) -> vec3f { if (beforeColour) { return x[v].xyz; } return xSnap[v].xyz; }
fn seenMove(v: u32) -> vec3f { return seen(v) - xPrev[v].xyz; }
fn evaluatePair(entry: vec4f) -> Pair {
  let i = u32(entry.x); let pSlot = u32(entry.y); let w = entry.z;
  let q = selfPlane(pSlot);
  let b = contact[q]; let plane = contact[q + 1u]; let t = contact[q + 2u];
  let tri = vec3u(t.xyz);
  let p = pSlot / SELF_SLOTS;
  var at: vec3f; var moved: vec3f;
  if (p < C.n) {
    at = seen(p); moved = seenMove(p);
  } else {
    // the ends in stored order for a reaction, this vertex last for its own end
    var ends = vec2u(inc[C.eList + 2u * (p - C.n)], inc[C.eList + 2u * (p - C.n) + 1u]);
    var share = b.w;
    if (entry.w == 1.0) { ends = vec2u(select(ends.x, ends.y, ends.x == i), i); share = w; }
    at = mix(seen(ends.x), seen(ends.y), share);
    moved = mix(seenMove(ends.x), seenMove(ends.y), share);
  }
  let d = dot(plane.xyz, at - (b.x * seen(tri.x) + b.y * seen(tri.y) + b.z * seen(tri.z)));
  var slide = vec3f(0.0); var drag = 0.0;
  if (t.w > 0.0 && P.b.w > 0.0) {
    let u = moved - (b.x * seenMove(tri.x) + b.y * seenMove(tri.y) + b.z * seenMove(tri.z));
    slide = u - dot(u, plane.xyz) * plane.xyz;
    drag = w * (P.b.w * t.w * frictionScale(length(slide), P.c.x));
  }
  return Pair(plane.xyz, d, slide, drag, w, plane.w);
}
// The current colour's pairs: the first, and how many.
fn colourPairs() -> vec2u {
  let first = u32(xSnap[V.pairHeads + topo[V.colourBase + Q.start]].x);
  let last = xSnap[V.pairHeads + topo[V.colourBase + Q.start + Q.count - 1u]];
  return vec2u(first, u32(last.x) + u32(last.y) - first);
}
// Pair k, the current colour's pairs starting at first: its row, or evaluated here if the colour has more pairs than
// elements() has invocations. Pairs are placed in a fixed order: which ones are left for here must not depend on timing.
fn pairAt(k: u32, first: u32) -> Pair {
  if (k - first >= Q.corners) { return evaluatePair(xSnap[V.pairBase + k]); }
  return pairRow(k - first);
}
fn pairRow(k: u32) -> Pair {
  let at = V.pairRows + 3u * k;
  let a = xSnap[at]; let b = xSnap[at + 1u]; let c = xSnap[at + 2u];
  return Pair(a.xyz, a.w, b.xyz, b.w, c.x, c.y);
}
// Vertex i's pairs in the order its forces are added: its own planes, its edges', then the triangles it is a corner of.
fn listPairs(i: u32, at: u32, store: bool) -> u32 {
  var k = 0u;
  // The grid fills a point's tightest plane first. A second normal
  // cannot be present after an empty slot, even on a pinched edge.
  for (var sl = 0u; sl < SELF_SLOTS; sl++) {
    let pSlot = SELF_SLOTS * i + sl;
    if (contact[selfPlane(pSlot)].w == 0.0) { break; }
    if (store) { xSnap[at + k] = vec4f(f32(i), f32(pSlot), 1.0, 0.0); }
    k++;
  }
  for (var j = inc[C.eBase + i]; j < inc[C.eBase + i + 1u]; j++) {
    let e = inc[C.eBase + C.n + 1u + 2u * j];
    for (var sl = 0u; sl < SELF_SLOTS; sl++) {
      let pSlot = SELF_SLOTS * (C.n + e) + sl;
      let q = selfPlane(pSlot);
      if (contact[q].w == 0.0) { break; }
      if (store) { xSnap[at + k] = vec4f(f32(i), f32(pSlot), selfWeight(q, e, i), 1.0); }
      k++;
    }
  }
  let list = i * (SELF_LIST_CAP + 1u);
  for (var s = 0u; s < min(selfWord(list), SELF_LIST_CAP); s++) {
    let pSlot = selfWord(list + 1u + s);
    if (store) { xSnap[at + k] = vec4f(f32(i), f32(pSlot), -selfBary(selfPlane(pSlot), i), 2.0); }
    k++;
  }
  return k;
}
@compute @workgroup_size(64)
fn countPairs(@builtin(global_invocation_id) id: vec3u) {
  if (id.x < C.n) { xSnap[V.pairHeads + id.x] = vec4f(0.0, f32(listPairs(id.x, 0u, false)), 0.0, 0.0); }
}
var<workgroup> wPairs: array<u32, 256>;
// Each vertex's first pair: a prefix sum over the vertices in colour order, one run of them per invocation.
@compute @workgroup_size(256)
fn placePairs(@builtin(local_invocation_index) li: u32) {
  let run = (C.n + 255u) / 256u;
  let begin = min(li * run, C.n); let end = min(begin + run, C.n);
  var sum = 0u;
  for (var o = begin; o < end; o++) { sum += u32(xSnap[V.pairHeads + topo[V.colourBase + o]].y); }
  wPairs[li] = sum;
  workgroupBarrier();
  var first = 0u;
  for (var k = 0u; k < li; k++) { first += wPairs[k]; }
  for (var o = begin; o < end; o++) {
    let head = V.pairHeads + topo[V.colourBase + o];
    let count = xSnap[head].y;
    xSnap[head] = vec4f(f32(first), count, 0.0, 0.0);
    first += u32(count);
  }
}
@compute @workgroup_size(64)
fn storePairs(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= C.n) { return; }
  let head = xSnap[V.pairHeads + id.x];
  if (head.y > 0.0) { listPairs(id.x, V.pairBase + u32(head.x), true); }
}
struct Blk { g: vec3f, h: mat3x3f };
fn outer(a: vec3f, b: vec3f) -> mat3x3f { return mat3x3f(a * b.x, a * b.y, a * b.z); }
const I3 = mat3x3f(1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0);
// solve A·u = b for a symmetric positive definite 3×3 A (adjugate); 0 if singular
fn solve3(a: mat3x3f, b: vec3f) -> vec3f {
  let r0 = cross(a[1], a[2]); let r1 = cross(a[2], a[0]); let r2 = cross(a[0], a[1]);
  let det = dot(a[0], r0);
  if (!(det > 0.0)) { return vec3f(0.0); }
  return vec3f(dot(r0, b), dot(r1, b), dot(r2, b)) / det;
}
fn vbdTriStrainPrev(v: vec3u, g1: vec2f, g2: vec2f, m0w: f32, m1w: f32, delta: f32) -> vec3f {
  let x0 = xPrev[v.x].xyz;
  let d1 = xPrev[v.y].xyz - x0; let d2 = xPrev[v.z].xyz - x0;
  let f1 = d1 * g1.x + d2 * g2.x; let f2 = d1 * g1.y + d2 * g2.y;
  let e = vec3f(0.5 * (dot(f1, f1) - 1.0), 0.5 * (dot(f2, f2) - 1.0), dot(f1, f2));
  if ((C.flags & 1u) != 0u) {
    let r = select(sqrt(sqrt(m0w)) * sqrt(sqrt(m1w)), sqrt(m0w), m0w == m1w);
    return principalSoftenEff(e, r, delta);
  }
  var eff = e;
  let comp = vec2f(m0w, m1w);
  for (var k = 0u; k < 2u; k++) {
    let r = sqrt(comp[k]);
    if (e[k] < 0.0 && r < 1.0) { eff[k] = r * e[k] + (1.0 - r) * delta * tanhs(e[k] / delta); }
  }
  return eff;
}
fn vbdWrapPi(a: f32) -> f32 {
  if (a > 3.14159265) { return a - 6.2831853; }
  if (a < -3.14159265) { return a + 6.2831853; }
  return a;
}
fn vbdDihedralPrev(v: vec4u, orient: f32) -> vec2f {
  let p0 = xPrev[v.x].xyz; let p1 = xPrev[v.y].xyz; let p2 = xPrev[v.z].xyz; let p3 = xPrev[v.w].xyz;
  let e = p1 - p0; let l2 = dot(e, e);
  let n0 = cross(e, p2 - p0); let n1 = cross(p3 - p0, e);
  let a0 = dot(n0, n0); let a1 = dot(n1, n1);
  if (!(l2 > 0.0 && a0 > 0.0 && a1 > 0.0)) { return vec2f(0.0, 0.0); }
  let y = dot(cross(n1, n0), e) / sqrt(l2); let c0 = dot(n0, n1);
  let sc = max(abs(c0), abs(y));
  return vec2f(orient * atan2(y / sc, c0 / sc), 1.0);
}
fn indices(base: u32) -> vec4u {
  return vec4u(topo[base], topo[base + 1u], topo[base + 2u], topo[base + 3u]);
}
// xPrev is immutable through all colours and sweeps, including a NeDO polish.
// Only the reference is shared. The current strain and angle change at every corner.
@compute @workgroup_size(64)
fn damping(@builtin(global_invocation_id) id: vec3u) {
  let t = id.x;
  if (P.d.y > 0.0 && t < C.T) {
    let v = indices(4u * t);
    let mb = V.matBase + 3u * v.w;
    let eff = vbdTriStrainPrev(v.xyz, coef[2u * t].zw, coef[2u * t + 1u].xy,
                               coef[mb].w, coef[mb + 1u].w, coef[mb + 2u].w);
    xSnap[C.n + t] = vec4f(eff, 0.0);
  }
  let h = id.x;
  if (P.d.z > 0.0 && h < C.H) {
    let v = indices(V.hingeBase + 4u * h);
    let k = coef[V.hkBase + h];
    if ((C.flags & 2u) != 0u) {
      xSnap[C.n + C.T + h] = vec4f(vbdDihedralPrev(v, k.y), 0.0, 0.0);
    } else {
      let x0 = xPrev[v.x].xyz;
      let s = k.y * (xPrev[v.y].xyz - x0) + k.z * (xPrev[v.z].xyz - x0) + k.w * (xPrev[v.w].xyz - x0);
      xSnap[C.n + C.T + h] = vec4f(s, 0.0);
    }
  }
}
// membrane triangle t seen from its corner c: gradient and Gauss–Newton block (TRI's strain, softening, Rayleigh damping)
fn membrane(t: u32, c: u32) -> Blk {
  let v = indices(4u * t);
  let ga = coef[2u * t]; let gb = coef[2u * t + 1u];
  let g0 = ga.xy; let g1 = ga.zw; let g2 = gb.xy; let area = gb.z;
  let x0 = x[v.x].xyz;
  let d1 = x[v.y].xyz - x0; let d2 = x[v.z].xyz - x0;
  let f1 = d1 * g1.x + d2 * g2.x;
  let f2 = d1 * g1.y + d2 * g2.y;
  let e = vec3f(0.5 * (dot(f1, f1) - 1.0), 0.5 * (dot(f2, f2) - 1.0), dot(f1, f2));
  let mb = V.matBase + 3u * v.w;
  let m0 = coef[mb]; let m1 = coef[mb + 1u]; let m2 = coef[mb + 2u];
  let delta = m2.w;
  var eff = e;
  var jac = I3;   // column j = ∂Φ/∂e_j
  if ((C.flags & 1u) != 0u) {
    let r = select(sqrt(sqrt(m0.w)) * sqrt(sqrt(m1.w)), sqrt(m0.w), m0.w == m1.w);
    let soft = principalSoften(e, r, delta);
    eff = soft.eff; jac = soft.jac;
  } else {
    let comp = vec2f(m0.w, m1.w);
    for (var k = 0u; k < 2u; k++) {
      let r = sqrt(comp[k]);
      if (e[k] < 0.0 && r < 1.0) {
        let th = tanhs(e[k] / delta);
        eff[k] = r * e[k] + (1.0 - r) * delta * th;
        jac[k][k] = r + (1.0 - r) * (1.0 - th * th);
      }
    }
  }
  let rMem = P.d.y;
  var sig = vec3f(dot(m0.xyz, eff), dot(m1.xyz, eff), dot(m2.xyz, eff));
  if (rMem > 0.0) {
    let deff = eff - xSnap[C.n + t].xyz;
    sig += rMem * vec3f(dot(m0.xyz, deff), dot(m1.xyz, deff), dot(m2.xyz, deff));
  }
  var s = area * vec3f(dot(sig, jac[0]), dot(sig, jac[1]), dot(sig, jac[2]));
  let gc = select(select(g2, g1, c == 1u), g0, c == 0u);
  // ∂e_p/∂x_c for p = 0, 1, 2
  let j0 = gc.x * f1; let j1 = gc.y * f2; let j2 = gc.x * f2 + gc.y * f1;
  // strain stiffness (1 + rMem)·area·jacᵀ Q jac
  let q0 = vec3f(dot(m0.xyz, jac[0]), dot(m1.xyz, jac[0]), dot(m2.xyz, jac[0]));
  let q1 = vec3f(dot(m0.xyz, jac[1]), dot(m1.xyz, jac[1]), dot(m2.xyz, jac[1]));
  let q2 = vec3f(dot(m0.xyz, jac[2]), dot(m1.xyz, jac[2]), dot(m2.xyz, jac[2]));
  var cs = ((1.0 + rMem) * area) * mat3x3f(vec3f(dot(jac[0], q0), dot(jac[1], q0), dot(jac[2], q0)),
                          vec3f(dot(jac[0], q1), dot(jac[1], q1), dot(jac[2], q1)),
                          vec3f(dot(jac[0], q2), dot(jac[1], q2), dot(jac[2], q2)));
  // Same elastic correction as TRI. Its strain Hessian is PSD and zero at rest.
  if (gb.w > 0.0) {
    let g = vec3f(e.xy, 0.5 * e.z);
    let q = dot(e, g);
    let akq = area * gb.w * q;
    s += (akq * q) * g;
    cs += akq * (q * mat3x3f(I3[0], I3[1], 0.5 * I3[2]) + 4.0 * outer(g, g));
  }
  let jm = mat3x3f(j0, j1, j2);
  let geo = s.x * gc.x * gc.x + s.y * gc.y * gc.y + 2.0 * s.z * gc.x * gc.y;
  return Blk(s.x * j0 + s.y * j1 + s.z * j2, jm * cs * transpose(jm) + max(geo, 0.0) * I3);
}
// hinge h seen from its slot j (HINGE's two models + Rayleigh bending damping)
fn hinge(h: u32, j: u32) -> Blk {
  let v = indices(V.hingeBase + 4u * h);
  let k = coef[V.hkBase + h];
  let rBend = P.d.z;
  if ((C.flags & 2u) != 0u) {
    let p0 = x[v.x].xyz; let p1 = x[v.y].xyz; let p2 = x[v.z].xyz; let p3 = x[v.w].xyz;
    let e = p1 - p0;
    let l2 = dot(e, e);
    let n0 = cross(e, p2 - p0); let n1 = cross(p3 - p0, e);
    let a0 = dot(n0, n0); let a1 = dot(n1, n1);
    if (!(l2 > 0.0 && a0 > 0.0 && a1 > 0.0)) { return Blk(vec3f(0.0), mat3x3f()); }
    let l = sqrt(l2);
    let y = dot(cross(n1, n0), e) / l; let c0 = dot(n0, n1);
    let sc = max(abs(c0), abs(y));
    let theta = k.y * atan2(y / sc, c0 / sc);
    var dStep = 0.0;
    var rEff = 0.0;
    if (rBend > 0.0) {
      let prev = xSnap[C.n + C.T + h].xy;
      if (prev.y != 0.0) { dStep = vbdWrapPi(theta - prev.x); rEff = rBend; }
    }
    let gt2 = n0 * (l / a0); let gt3 = n1 * (l / a1);
    var dth = select(gt3, gt2, j == 2u);
    if (j < 2u) {
      let t0 = dot(p2 - p0, e) / l2; let t1 = dot(p3 - p0, e) / l2;
      if (j == 0u) { dth = -(1.0 - t0) * gt2 - (1.0 - t1) * gt3; }
      else { dth = -t0 * gt2 - t1 * gt3; }
    }
    dth = k.y * dth;
    return Blk(k.x * ((theta - k.z) + rEff * dStep) * dth, ((1.0 + rEff) * k.x) * outer(dth, dth));
  }
  let x0 = x[v.x].xyz;
  let s = k.y * (x[v.y].xyz - x0) + k.z * (x[v.z].xyz - x0) + k.w * (x[v.w].xyz - x0);
  var sTot = s;
  if (rBend > 0.0) {
    sTot += rBend * (s - xSnap[C.n + C.T + h].xyz);
  }
  let w = coef[V.hwBase + h / 4u][h % 4u];
  let kj = k[j];
  return Blk(w * kj * sTot, ((1.0 + rBend) * w * kj * kj) * I3);
}
// elastic segment s seen from its end j (ELASTIC's tension-only spring)
fn elastic(s: u32, j: u32) -> Blk {
  let v = vec2u(topo[V.elBase + 2u * s], topo[V.elBase + 2u * s + 1u]);
  let p = coef[V.epBase + s];
  let rest = p.x;
  let d = x[v.y].xyz - x[v.x].xyz;
  let l = length(d);
  let e = l - rest;
  let onset = 1e-4;
  var g1 = 0.0; var g2 = 0.0;
  if (e >= 0.0) { g1 = e + 0.5 * onset; g2 = 1.0; }
  else if (e > -onset) { let t = e + onset; g1 = (t * t) / (2.0 * onset); g2 = t / onset; }
  if (!(l > 0.0 && g1 > 0.0 && rest > 0.0)) { return Blk(vec3f(0.0), mat3x3f()); }
  let kk = p.y / rest;
  let u = d / l;
  let f = (kk * g1) * u;
  let h = kk * (g2 * outer(u, u) + (g1 / l) * (I3 - outer(u, u)));
  return Blk(select(-f, f, j == 1u), h);
}
// The body's plane at an edge's midpoint, seen from one end: (normal, distance) and (sliding part of the midpoint's step,
// friction per metre of it), into the k-th edge row. No plane: a distance beyond any radius.
fn edgePlane(k: u32) {
  let entry = V.edgeBase + 3u * (Q.edge + k);
  let i = topo[entry]; let o = topo[entry + 1u];
  let q = 3u * (C.n + topo[entry + 2u]);
  let anchor = contact[q];
  var near = vec4f(0.0, 0.0, 0.0, 1e30);
  var slide = vec4f(0.0);
  if (anchor.w != 0.0) {
    let plane = contact[q + 1u];
    let xi = x[i].xyz; let xo = x[o].xyz;
    near = vec4f(plane.xyz, dot(plane.xyz, 0.5 * (xi + xo) - anchor.xyz));
    if (plane.w > 0.0 && P.b.w > 0.0) {
      let u = 0.5 * ((xi - xPrev[i].xyz) + (xo - xPrev[o].xyz)) - contact[q + 2u].xyz;
      let ut = u - dot(u, plane.xyz) * plane.xyz;
      slide = vec4f(ut, 0.5 * P.b.w * plane.w * frictionScale(length(ut), P.c.x));
    }
  }
  xSnap[V.edgeRows + 2u * k] = near;
  xSnap[V.edgeRows + 2u * k + 1u] = slide;
}
// The elements around one colour's vertices, one invocation per corner, into the scratch rows (block columns, gradient
// in w). A vertex has about twenty of them, and evaluated one after another they set the time of the whole colour.
// The same dispatch evaluates the body planes at the vertices' edges and the colour's contact pairs, and publishes the
// colour solved before: the first three read x, which no one writes here, and all four write different rows.
@compute @workgroup_size(64)
fn elements(@builtin(global_invocation_id) id: vec3u) {
  if (id.x < Q.edges) { edgePlane(id.x); }
  if (id.x < Q.corners) {
    let e = topo[V.cornerBase + Q.corner + id.x];
    let nt = 3u * C.T;
    let nh = nt + 4u * C.H;
    var b: Blk;
    if (e < nt) { b = membrane(e / 3u, e % 3u); }
    else if (e < nh) { b = hinge((e - nt) / 4u, (e - nt) % 4u); }
    else { b = elastic((e - nh) / 2u, (e - nh) % 2u); }
    let k = scratchRow(id.x);
    xSnap[k] = vec4f(b.h[0], b.g.x);
    xSnap[k + 1u] = vec4f(b.h[1], b.g.y);
    xSnap[k + 2u] = vec4f(b.h[2], b.g.z);
    if ((C.flags & 4u) != 0u) {
      let mine = colourPairs();
      if (id.x < mine.y) {
        beforeColour = true;
        let p = evaluatePair(xSnap[V.pairBase + mine.x + id.x]);
        let at = V.pairRows + 3u * id.x;
        xSnap[at] = vec4f(p.n, p.d);
        xSnap[at + 1u] = vec4f(p.slide, p.drag);
        xSnap[at + 2u] = vec4f(p.weight, p.r, 0.0, 0.0);
      }
    }
  }
  if (id.x < Q.prevCount) {
    let i = topo[V.colourBase + Q.prevStart + id.x];
    xSnap[i] = x[i];
  }
}
// The penalty and friction of one contact pair, added to a vertex's force and block. A plane it stands clear of adds no
// penalty and lowers clear, the length of the shortest step that could reach any such plane.
fn addPair(p: Pair, f: ptr<function, vec3f>, H: ptr<function, mat3x3f>, clear: ptr<function, f32>) {
  let ks = P.c.z;
  let nn = outer(p.n, p.n);
  if (p.d < p.r) { *f += (p.weight * ks * (p.r - p.d)) * p.n; *H += (2.0 * abs(p.weight) * ks) * nn; }
  else { *clear = min(*clear, (p.d - p.r) / max(abs(p.weight), 1e-9)); }
  if (p.drag != 0.0) { *f -= p.drag * p.slide; *H += (2.0 * abs(p.drag)) * (I3 - nn); }
}
// one block-descent step of vertex i, whose elements start at the scratch block numbered first and its edges at the edge
// row numbered firstEdge
fn relax(i: u32, first: u32, firstEdge: u32) {
  let xi = x[i].xyz;
  let t = xt[i];
  let mh = t.w * P.a.x;
  // f = −∂G/∂x_i, H = ∂²G/∂x_i² (Gauss–Newton)
  var f = -mh * (xi - t.xyz) + t.w * P.b.xyz;
  var H = mh * I3;
  // Four rows are read before the first is used, here and for the pairs: read one by one, the waits for memory add up.
  // They are added in the same order either way.
  let rows = inc[i + 1u] - inc[i];
  var j = 0u;
  for (; j + 4u <= rows; j += 4u) {
    let k = scratchRow(first + j);
    ${four(s => `let a${s} = xSnap[k + ${3 * s}u]; let b${s} = xSnap[k + ${3 * s + 1}u]; let c${s} = xSnap[k + ${3 * s + 2}u];`)}
    ${four(s => `f -= vec3f(a${s}.w, b${s}.w, c${s}.w); H += mat3x3f(a${s}.xyz, b${s}.xyz, c${s}.xyz);`)}
  }
  for (; j < rows; j++) {
    let k = scratchRow(first + j);
    let a = xSnap[k]; let b = xSnap[k + 1u]; let c = xSnap[k + 2u];
    f -= vec3f(a.w, b.w, c.w); H += mat3x3f(a.xyz, b.xyz, c.xyz);
  }
  let r = P.a.z; let kc = P.a.w;
  let c0 = contact[3u * i];
  var n0 = vec3f(0.0);
  var d0 = 1e30;
  if (c0.w != 0.0) {
    let c1 = contact[3u * i + 1u];
    n0 = c1.xyz;
    d0 = dot(n0, xi - c0.xyz);
    if (d0 < r) { f += kc * (r - d0) * n0; H += kc * outer(n0, n0); }
    let lam = c1.w; let mu = P.b.w;
    if (lam > 0.0 && mu > 0.0) {
      let u = (xi - xPrev[i].xyz) - contact[3u * i + 2u].xyz;
      let ut = u - dot(u, n0) * n0;
      let f1y = frictionScale(length(ut), P.c.x);
      f -= mu * lam * f1y * ut;
      H += (mu * lam * f1y) * (I3 - outer(n0, n0));
    }
  }
  // edge-midpoint planes: ½·k·max(0, r − d)² at m = (x_i + x_o)/2
  let e0 = V.edgeRows + 2u * firstEdge;
  let e1 = e0 + 2u * (inc[C.eBase + i + 1u] - inc[C.eBase + i]);
  var clear = 1e30;
  for (var k = e0; k < e1; k += 2u) {
    let near = xSnap[k]; let slide = xSnap[k + 1u];
    let nn = outer(near.xyz, near.xyz);
    if (near.w < r) { f += 0.5 * kc * (r - near.w) * near.xyz; H += (0.25 * kc) * nn; }
    else { clear = min(clear, 2.0 * (near.w - r)); }
    if (slide.w > 0.0) { f -= slide.w * slide.xyz; H += (0.5 * slide.w) * (I3 - nn); }
  }
  // cloth-cloth penalty + lagged Coulomb friction (self-gpu.mjs PENALTY, SELF_SLOTS planes/point): opposing layer read
  // from colour-start xSnap with Cauchy–Schwarz majorization-minimization Hessian diagonal (2·|α|·k) so concurrent
  // updates across same-colour colliding layers are race-free.
  let ks = P.c.z;
  var firstPair = 0u; var endPair = 0u; var ofColour = 0u;
  if ((C.flags & 4u) != 0u) {
    let head = xSnap[V.pairHeads + i];
    firstPair = u32(head.x); endPair = firstPair + u32(head.y); ofColour = colourPairs().x;
  }
  var k = firstPair;
  if (endPair - ofColour <= Q.corners) {
    for (; k + 4u <= endPair; k += 4u) {
      ${four(s => `let p${s} = pairRow(k + ${s}u - ofColour);`)}
      ${four(s => `addPair(p${s}, &f, &H, &clear);`)}
    }
  }
  for (; k < endPair; k++) { addPair(pairAt(k, ofColour), &f, &H, &clear); }
  var dx = solve3(H, f);
  // A step that ends inside a penalty it started outside of would land deep behind it (the model left the penalty out):
  // add those planes (their quadratic on the penalty side) and solve again. One active-set refinement.
  var more = false;
  if (c0.w != 0.0 && d0 >= r && d0 + dot(n0, dx) < r) { f += kc * (r - d0) * n0; H += kc * outer(n0, n0); more = true; }
  // Few steps are long enough to reach any plane, so most vertices need no second look (the margin covers rounding).
  if (1.001 * length(dx) >= clear) {
    for (var k = e0; k < e1; k += 2u) {
      let near = xSnap[k];
      if (near.w >= r && near.w + 0.5 * dot(near.xyz, dx) < r) {
        f += 0.5 * kc * (r - near.w) * near.xyz; H += (0.25 * kc) * outer(near.xyz, near.xyz); more = true;
      }
    }
    for (var k = firstPair; k < endPair; k++) {
      let p = pairAt(k, ofColour);
      if (p.d >= p.r && p.d + p.weight * dot(p.n, dx) < p.r) {
        f += (p.weight * ks * (p.r - p.d)) * p.n; H += (2.0 * abs(p.weight) * ks) * outer(p.n, p.n); more = true;
      }
    }
  }
  if (more) { dx = solve3(H, f); }
  let len = length(dx);
  if (len > P.c.w) { dx *= P.c.w / len; }
  if (finite3(dx)) { x[i] = vec4f(xi + dx, x[i].w); }
}
// The part of vertex i's block a rigid translation of the whole cloth sees: inertia, gravity, the body penalties and
// friction (an edge-midpoint plane counts half at each end, so summed over the cloth it is whole). Elastic forces are
// translation invariant: they cancel in the sum.
fn exterior(i: u32) -> Blk {
  let xi = x[i].xyz;
  let t = xt[i];
  let mh = t.w * P.a.x;
  var f = -mh * (xi - t.xyz) + t.w * P.b.xyz;
  var H = mh * I3;
  let r = P.a.z; let kc = P.a.w; let mu = P.b.w;
  let c0 = contact[3u * i];
  if (c0.w != 0.0) {
    let c1 = contact[3u * i + 1u];
    let d = dot(c1.xyz, xi - c0.xyz);
    if (d < r) { f += kc * (r - d) * c1.xyz; H += kc * outer(c1.xyz, c1.xyz); }
    if (c1.w > 0.0 && mu > 0.0) {
      let u = (xi - xPrev[i].xyz) - contact[3u * i + 2u].xyz;
      let ut = u - dot(u, c1.xyz) * c1.xyz;
      let f1y = frictionScale(length(ut), P.c.x);
      f -= mu * c1.w * f1y * ut;
      H += (mu * c1.w * f1y) * (I3 - outer(c1.xyz, c1.xyz));
    }
  }
  for (var j = inc[C.eBase + i]; j < inc[C.eBase + i + 1u]; j++) {
    let slot = C.eBase + C.n + 1u + 2u * j;
    let q = 3u * (C.n + inc[slot]);
    let ce = contact[q];
    if (ce.w == 0.0) { continue; }
    let c1 = contact[q + 1u];
    let o = inc[slot + 1u];
    let d = dot(c1.xyz, 0.5 * (xi + x[o].xyz) - ce.xyz);
    if (d < r) { f += 0.5 * kc * (r - d) * c1.xyz; H += (0.5 * kc) * outer(c1.xyz, c1.xyz); }
    if (c1.w > 0.0 && mu > 0.0) {
      let u = 0.5 * ((xi - xPrev[i].xyz) + (x[o].xyz - xPrev[o].xyz)) - contact[q + 2u].xyz;
      let ut = u - dot(u, c1.xyz) * c1.xyz;
      let f1y = frictionScale(length(ut), P.c.x);
      f -= (0.5 * mu * c1.w * f1y) * ut;
      H += (0.5 * mu * c1.w * f1y) * (I3 - outer(c1.xyz, c1.xyz));
    }
  }
  return Blk(f, H);
}
var<workgroup> wF: array<vec4f, 256>;
var<workgroup> wD: array<vec3f, 256>;
var<workgroup> wO: array<vec3f, 256>;
// Fit the mass-weighted rigid velocity field over one time step. A fast
// loose hem can extrapolate through a fold before the first sweep, but a
// common translation or spin should pass through unchanged. The angular
// increment solves I w = sum m r × (dx - shift) about the centre of mass.
struct RigidStep { centre: vec3f, shift: vec3f, spin: vec3f };
fn rigidStep(li: u32) -> RigidStep {
  var total = vec4f(0.0);
  var moment = vec3f(0.0);
  // Accumulate differences, so a uniform drift along one axis cannot
  // introduce a tiny out-of-plane kick when the other axes are limited.
  let reference = xt[0].xyz - xPrev[0].xyz;
  for (var j = li; j < C.n; j += 256u) {
    let mass = xt[j].w;
    total += vec4f(mass * ((x[j].xyz - xPrev[j].xyz) - reference), mass);
    moment += mass * xPrev[j].xyz;
  }
  wF[li] = total; wD[li] = moment;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) { wF[li] += wF[li + s]; wD[li] += wD[li + s]; }
    workgroupBarrier();
  }
  let shift = reference + wF[0].xyz / wF[0].w;
  let centre = wD[0] / wF[0].w;
  var angular = vec3f(0.0);
  var inertia = mat3x3f();
  for (var j = li; j < C.n; j += 256u) {
    let mass = xt[j].w;
    let r = xPrev[j].xyz - centre;
    angular += mass * cross(r, (x[j].xyz - xPrev[j].xyz) - shift);
    inertia += mass * (dot(r, r) * I3 - outer(r, r));
  }
  workgroupBarrier();
  let spin = reducedStep(li, angular, vec3f(inertia[0][0], inertia[1][1], inertia[2][2]),
    vec3f(inertia[1][0], inertia[2][0], inertia[2][1]));
  return RigidStep(centre, shift, spin);
}
// Sum a symmetric 3x3 system in fixed order, sharing the sweep's scratch.
fn reducedStep(li: u32, f: vec3f, d: vec3f, o: vec3f) -> vec3f {
  wF[li] = vec4f(f, 0.0); wD[li] = d; wO[li] = o;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) { wF[li] += wF[li + s]; wD[li] += wD[li + s]; wO[li] += wO[li + s]; }
    workgroupBarrier();
  }
  let hd = wD[0]; let ho = wO[0];
  return solve3(mat3x3f(hd.x, ho.x, ho.y, ho.x, hd.y, ho.z, ho.y, ho.z, hd.z), wF[0].xyz);
}
// Coarse correction: the Newton step of G restricted to a rigid translation of the whole cloth (Σ of the external
// blocks), at most a tenth of the vertex step cap. Gauss–Seidel carries a garment's support from its contacts to the
// far cloth slowly; without this a garment hung from an elastic waistband slid down as a whole between sweeps.
// The blocks are evaluated over many workgroups; one workgroup then adds them up in a fixed order and moves the cloth.
@compute @workgroup_size(64)
fn blocks(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= C.n) { return; }
  let b = exterior(id.x);
  let k = scratchRow(id.x);
  xSnap[k] = vec4f(b.g, 0.0);
  xSnap[k + 1u] = vec4f(b.h[0][0], b.h[1][1], b.h[2][2], 0.0);
  xSnap[k + 2u] = vec4f(b.h[1][0], b.h[2][0], b.h[2][1], 0.0);
}
// This pass visits every vertex, so with cloth-cloth contact it also publishes the next sweep's snapshot.
override SNAPSHOT: bool = false;
// With TURN the cloth may turn about its centre of mass as well as shift. The forces inside the cloth have no moment
// either, so the same external blocks serve; an edge-midpoint plane's stiffness, split over the edge's ends, only grows.
override TURN: bool = false;
struct Turn { centre: vec3f, shift: vec3f, spin: vec3f };
// Sum ten numbers per lane in fixed order; every lane then reads the sums at index 0.
fn gather(li: u32, a: vec4f, b: vec3f, c: vec3f) {
  workgroupBarrier();
  wF[li] = a; wD[li] = b; wO[li] = c;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) { wF[li] += wF[li + s]; wD[li] += wD[li + s]; wO[li] += wO[li + s]; }
    workgroupBarrier();
  }
}
fn symmetric(d: vec3f, o: vec3f) -> mat3x3f { return mat3x3f(d.x, o.x, o.y, o.x, d.y, o.z, o.y, o.z, d.z); }
// The Newton step of G over dx = shift + spin × r: [A Mᵀ; M D] (shift, spin) = (force, moment), M = Σ [r]× H, D = Σ [r]× H [r]×ᵀ.
fn turnStep(li: u32, f: vec3f, d: vec3f, o: vec3f) -> Turn {
  var weighed = vec4f(0.0);
  for (var j = li; j < C.n; j += 256u) { weighed += xt[j].w * vec4f(x[j].xyz, 1.0); }
  gather(li, weighed, f, vec3f(0.0));
  let centre = wF[0].xyz / wF[0].w;
  let force = wD[0];
  var moment = vec3f(0.0); var M = mat3x3f(); var D = mat3x3f();
  for (var j = li; j < C.n; j += 256u) {
    let k = scratchRow(j);
    let r = x[j].xyz - centre;
    let H = symmetric(xSnap[k + 1u].xyz, xSnap[k + 2u].xyz);
    let m = mat3x3f(cross(r, H[0]), cross(r, H[1]), cross(r, H[2]));
    let mt = transpose(m);
    moment += cross(r, xSnap[k].xyz);
    M += m;
    D += mat3x3f(cross(r, mt[0]), cross(r, mt[1]), cross(r, mt[2]));
  }
  gather(li, vec4f(d, 0.0), o, moment);
  let A = symmetric(wF[0].xyz, wD[0]);
  let torque = wO[0];
  gather(li, vec4f(D[0][0], D[1][1], D[2][2], 0.0), vec3f(D[1][0], D[2][0], D[2][1]), M[0]);
  let turning = symmetric(wF[0].xyz, wD[0]);
  let m0 = wO[0];
  gather(li, vec4f(M[1], 0.0), M[2], vec3f(0.0));
  let coupling = mat3x3f(m0, wF[0].xyz, wD[0]);
  let back = transpose(coupling);
  let relieved = mat3x3f(solve3(A, back[0]), solve3(A, back[1]), solve3(A, back[2]));
  let spin = solve3(turning - coupling * relieved, torque - coupling * solve3(A, force));
  return Turn(centre, solve3(A, force - back * spin), spin);
}
@compute @workgroup_size(256)
fn translate(@builtin(local_invocation_index) li: u32) {
  var f = vec3f(0.0); var d = vec3f(0.0); var o = vec3f(0.0);
  for (var j = li; j < C.n; j += 256u) {
    let k = scratchRow(j);
    f += xSnap[k].xyz; d += xSnap[k + 1u].xyz; o += xSnap[k + 2u].xyz;
  }
  var step = Turn();
  if (TURN) { step = turnStep(li, f, d, o); } else { step.shift = reducedStep(li, f, d, o); }
  // No part of the cloth lies a metre from its centre, so the spin's length bounds what the turn moves.
  let len = length(step.shift) + length(step.spin);
  let cap = 0.1 * P.c.w;
  if (len > cap) { step.shift *= cap / len; step.spin *= cap / len; }
  let valid = finite3(step.shift) && finite3(step.spin);
  for (var j = li; j < C.n; j += 256u) {
    var p = x[j];
    if (valid) {
      p = vec4f(p.xyz + step.shift, p.w);
      if (TURN) { p = vec4f(p.xyz + cross(step.spin, x[j].xyz - step.centre), p.w); }
      x[j] = p;
    }
    if (SNAPSHOT) { xSnap[j] = p; }
  }
}
// The first sweep's starting positions and snapshot (cloth-cloth contact, or a limited prediction).
@compute @workgroup_size(256)
fn prepare(@builtin(local_invocation_index) li: u32) {
  let limitStart = (C.flags & 32u) != 0u;
  var motion: RigidStep;
  if (limitStart) { motion = rigidStep(li); }
  for (var j = li; j < C.n; j += 256u) {
    var p = x[j];
    if (limitStart) {
      // Only the initial iterate changes. Inertia, swept contact and
      // the solved velocity all use the unmodified physical inputs.
      let shift = motion.shift + cross(motion.spin, xPrev[j].xyz - motion.centre);
      let delta = (p.xyz - xPrev[j].xyz) - shift;
      let len = length(delta);
      // An edge shorter than the step radius can reverse in free flight.
      // Back off when the projected closing motion exceeds a third of
      // its current length. Use immutable targets for both endpoints:
      // neighbours may already be writing their starting guesses to x.
      var radius = P.c.w;
      for (var k = inc[C.eBase + j]; k < inc[C.eBase + j + 1u]; k++) {
        let other = inc[C.eBase + C.n + 2u + 2u * k];
        let edge = xPrev[j].xyz - xPrev[other].xyz;
        let projected = dot(edge, xt[j].xyz - xt[other].xyz);
        let length2 = dot(edge, edge);
        let closing = length2 - projected;
        if (3.0 * closing > length2) { radius = min(radius, len * length2 / (3.0 * closing)); }
      }
      if (len > radius) {
        p = vec4f(xPrev[j].xyz + shift + delta * (radius / len), p.w);
        x[j] = p;
      }
    }
    xSnap[j] = p;
  }
}
// One colour of one sweep. Its vertices share no element, and they read opposing cloth from the colour-start snapshot,
// so the result does not depend on how they are spread over workgroups.
@compute @workgroup_size(64)
fn colour(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= Q.count) { return; }
  let o = Q.start + id.x;
  relax(topo[V.colourBase + o], topo[V.firstBase + o], topo[V.edgeFirst + o]);
}`;

const VERTEX = STRUCTS + SELF_FNS + /* wgsl */ `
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
  // this vertex's share of G (grad.w, summed by GUARD): inertia and gravity measured from x̃ (a constant offset within
  // the substep, kept small so f32 resolves changes), its elements' shares (their kernels' .w), the penalties and
  // friction at its own point, half of those at its edges' midpoints; a cloth-cloth pair counts at its point only
  var en = 0.5 * m * P.a.x * dot(xi - t.xyz, xi - t.xyz) - m * dot(P.b.xyz, xi - t.xyz);
  let j0 = inc[i];
  let j1 = inc[i + 1u];
  let nt = 3u * C.T;
  for (var j = j0; j < j1; j++) {
    let e = inc[C.n + 1u + j];
    var f: vec4f;
    if (e < nt) { f = triForce[e]; } else { f = hingeForce[e - nt]; }
    g += f.xyz;
    en += f.w;
  }
  let c0 = contact[3u * i];
  if (c0.w != 0.0) {
    let c1 = contact[3u * i + 1u];
    let nrm = c1.xyz;
    let d = dot(nrm, xi - c0.xyz);
    let r = P.a.z;
    if (d < r) { g -= P.a.w * (r - d) * nrm; en += 0.5 * P.a.w * (r - d) * (r - d); }
    let lam = c1.w;
    let mu = P.b.w;
    if (lam > 0.0 && mu > 0.0) {
      let u = (xi - xPrev[i].xyz) - contact[3u * i + 2u].xyz;
      let ut = u - dot(u, nrm) * nrm;
      g += mu * lam * frictionScale(length(ut), P.c.x) * ut;
      en += mu * lam * frictionPotential(length(ut), P.c.x);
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
    if (d < r) { g -= 0.5 * k * (r - d) * nrm; en += 0.25 * k * (r - d) * (r - d); }
    // lagged friction at the midpoint: μ·λ_e·f0(|u_t|), u the midpoint's slip over the step, half of it on each end
    let lamE = contact[q + 1u].w;
    if (lamE > 0.0 && P.b.w > 0.0) {
      let u = 0.5 * ((xi - xPrev[i].xyz) + (x[other].xyz - xPrev[other].xyz)) - contact[q + 2u].xyz;
      let ut = u - dot(u, nrm) * nrm;
      g += 0.5 * P.b.w * lamE * frictionScale(length(ut), P.c.x) * ut;
      en += 0.5 * P.b.w * lamE * frictionPotential(length(ut), P.c.x);
    }
  }
  // cloth-cloth penalty + symmetric lagged Coulomb friction (self-gpu.mjs PENALTY, SELF_SLOTS planes/point)
  if ((C.flags & 4u) != 0u) {
    let muS = P.b.w;
    for (var sl = 0u; sl < SELF_SLOTS; sl++) {
      let q = selfPlane(SELF_SLOTS * i + sl);
      if (contact[q].w == 0.0) { continue; }
      let sn = contact[q + 1u].xyz;
      let d = dot(sn, xi - selfTriPoint(q));
      let sr = contact[q + 1u].w;
      if (d < sr) { g -= P.c.z * (sr - d) * sn; en += 0.5 * P.c.z * (sr - d) * (sr - d); }
      let lamS = contact[q + 2u].w;
      if (lamS > 0.0 && muS > 0.0) {
        let uRel = (xi - xPrev[i].xyz) - selfTriDisp(q);
        let ut = uRel - dot(uRel, sn) * sn;
        let lenUt = length(ut);
        g += (muS * lamS * frictionScale(lenUt, P.c.x)) * ut;
        en += muS * lamS * frictionPotential(lenUt, P.c.x);
      }
    }
    for (var j = e0; j < e1; j++) {
      let slot = C.eBase + C.n + 1u + 2u * j;
      let o = inc[slot + 1u];
      let edgePt = C.n + inc[slot];
      for (var sl = 0u; sl < SELF_SLOTS; sl++) {
        let qe = selfPlane(SELF_SLOTS * edgePt + sl);
        if (contact[qe].w == 0.0) { continue; }
        let pe = contact[qe + 1u];
        let w = selfWeight(qe, inc[slot], i);
        let d = dot(pe.xyz, mix(x[o].xyz, xi, w) - selfTriPoint(qe));
        if (d < pe.w) { g -= w * P.c.z * (pe.w - d) * pe.xyz; en += 0.5 * w * P.c.z * (pe.w - d) * (pe.w - d); }
        let lamS = contact[qe + 2u].w;
        if (lamS > 0.0 && muS > 0.0) {
          let uRel = mix(x[o].xyz - xPrev[o].xyz, xi - xPrev[i].xyz, w) - selfTriDisp(qe);
          let ut = uRel - dot(uRel, pe.xyz) * pe.xyz;
          let lenUt = length(ut);
          g += (w * muS * lamS * frictionScale(lenUt, P.c.x)) * ut;
          en += w * muS * lamS * frictionPotential(lenUt, P.c.x);
        }
      }
    }
    let lb = i * (SELF_LIST_CAP + 1u);
    let lc = min(selfWord(lb), SELF_LIST_CAP);
    for (var s = 0u; s < lc; s++) {
      let pSlot = selfWord(lb + 1u + s);
      let k = selfPlane(pSlot);
      let pn = contact[k + 1u];
      let bi = selfBary(k, i);
      let d = dot(pn.xyz, selfPoint(pSlot) - selfTriPoint(k));
      if (d < pn.w) { g += (P.c.z * bi * (pn.w - d)) * pn.xyz; }
      let lamS = contact[k + 2u].w;
      if (lamS > 0.0 && muS > 0.0) {
        let uRel = selfPointDisp(pSlot) - selfTriDisp(k);
        let ut = uRel - dot(uRel, pn.xyz) * pn.xyz;
        g -= (bi * muS * lamS * frictionScale(length(ut), P.c.x)) * ut;
      }
    }
  }
  grad[i] = vec4f(g, en);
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
  var startD = 1e30;
  var cp = vec3f(0.0); var cn = vec3f(0.0, 0.0, 1.0); var motion = vec3f(0.0);
  var found = false;
  if (K.floorZ.y != 0.0) {
    bestD = p.z - K.floorZ.x; startD = bestD;
    cp = vec3f(p.x, p.y, K.floorZ.x); cn = vec3f(0.0, 0.0, 1.0); found = true;
  }
  for (var s = 0u; s < C.nColl; s++) {
    let e = K.sph[2u * s];
    let b = K.sph[2u * s + 1u];
    let rel = p - e.xyz;
    let len = length(rel);
    let d = len - e.w;
    if (d < bestD) {
      bestD = d;
      startD = length(p - b.xyz) - e.w;
      cn = select(vec3f(0.0, 0.0, 1.0), rel / len, len > 1e-12);
      cp = e.xyz + e.w * cn;
      motion = e.xyz - b.xyz;
      found = true;
    }
  }
  let r = P.a.z;
  let lam = P.a.w * max(0.0, r - startD);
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
  // air drag and the cloth's internal friction as a velocity damping rate (upstream NeDO's damping_rate)
  let predicted = p.xyz + P.a.y * P.d.x * v[i].xyz;
  xt[i] = vec4f(predicted, xt[i].w);
  // Bit 8: block descent starts from x + h·v + h²·ã, ã the part of gravity this vertex last accelerated with (v.w,
  // written by END; VBD's adaptive initialisation), so a large garment follows the body more closely. That also carries
  // the unconverged part of one solve into the next, which keeps light cloth moving (ftx-1dou): without the bit the
  // start is free flight. Gravity itself stays in G, not in x̃.
  var start = predicted;
  let gl = length(P.b.xyz);
  if ((C.flags & 8u) != 0u && gl > 0.0) { start += (P.a.y * P.a.y * clamp(v[i].w, 0.0, gl) / gl) * P.b.xyz; }
  x[i] = vec4f(start, p.w);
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
  let vn = (x[i].xyz - xPrev[i].xyz) / P.a.y;
  // w: this step's acceleration along gravity (m/s²), for BEGIN's bit 8 start
  let gl = length(P.b.xyz);
  var along = 0.0;
  if (gl > 0.0) { along = dot(vn - v[i].xyz, P.b.xyz / gl) / P.a.y; }
  v[i] = vec4f(vn, along);
}`;

// Diagnostics: the same n + E body samples as body-gpu, never the self-contact slots that follow.
const DIAG = STRUCTS + /* wgsl */ `
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> x: array<vec4f>;
@group(0) @binding(2) var<storage, read> v: array<vec4f>;
@group(0) @binding(3) var<storage, read> contact: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> diag: array<vec4f>;
@group(0) @binding(5) var<storage, read> inc: array<u32>;
var<workgroup> sMin: array<f32, 256>;
var<workgroup> sMax: array<f32, 256>;
var<workgroup> sBad: array<f32, 256>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u, @builtin(local_invocation_index) li: u32, @builtin(workgroup_id) wid: vec3u) {
  let i = gid.x;
  var dmin = 1e30; var vmax = 0.0; var bad = 0.0;
  if (i < C.n) {
    let vi = v[i].xyz;
    if (!finite3(x[i].xyz) || !finite3(vi)) { bad = 1.0; }
    vmax = length(vi);
  }
  if (i < C.n + C.E) {
    let c0 = contact[3u * i];
    if (c0.w != 0.0) {
      var p: vec3f;
      if (i < C.n) {
        p = x[i].xyz;
      } else {
        let j = C.eList + 2u * (i - C.n);
        p = 0.5 * (x[inc[j]].xyz + x[inc[j + 1u]].xyz);
      }
      dmin = dot(contact[3u * i + 1u].xyz, p - c0.xyz);
    }
  }
  sMin[li] = dmin; sMax[li] = vmax; sBad[li] = bad;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) { sMin[li] = min(sMin[li], sMin[li + s]); sMax[li] = max(sMax[li], sMax[li + s]); sBad[li] += sBad[li + s]; }
    workgroupBarrier();
  }
  if (li == 0u) { diag[wid.x] = vec4f(sMin[0], sMax[0], sBad[0], 0.0); }
}`;

// NeDO's monotone guard (production cloth.rs `monotone_guard`): after each gradient pass, G at the current iterate is
// the sum of grad.w; the substep keeps its lowest-G iterate in xBest, and MODE 1 (after the last proposal's gradient)
// returns it, so a learned step that raises G is never kept. MODE 2 (opt-in, after the polish) only measures what the
// polish lowered G by. One workgroup.
// Iterates are ranked by Σ_i (share_i − best share_i), the best iterate's shares kept in xBest.w: nearby f32 values
// subtract exactly, so an unchanged iterate is exactly a tie (kept, not refused) and the ranking does not drown in the
// rounding of the absolute G (0.6 J on the trousers, resolved to ~4e-8 J, against ~1e-8 J of kinetic energy at rest).
// guard (f32): 0 best G, 1 G at the start, 2 evaluations this substep, 3 the best one's index; totals since creation:
// 4 substeps, 5 substeps a proposal improved on the start, 6 Σ(G start − G best), 7 Σ(G last − G best) where the last
// proposal was rolled back, 8 those roll-backs, 9 evaluations, 10 Σ G start, 11 Σ(G kept − G polished), 12 substeps
// measured (J).
const GUARD = STRUCTS + /* wgsl */ `
override MODE: u32 = 0u;   // 0 track, 1 finish, 2 measure, 3 contact trial
override FINISH: bool = MODE == 1u;
@group(0) @binding(0) var<uniform> C: Counts;
@group(0) @binding(1) var<storage, read> grad: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> x: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> xBest: array<vec4f>;   // best iterate's positions, its shares of G in w
@group(0) @binding(4) var<storage, read_write> guard: array<f32>;
@group(0) @binding(5) var<storage, read_write> hist: array<vec4f>;    // NedoNet history: (last gradient, last update) per vertex
var<workgroup> sAbs: array<f32, 256>;
var<workgroup> sDif: array<f32, 256>;
var<workgroup> keep: u32;
@compute @workgroup_size(256)
fn main(@builtin(local_invocation_index) li: u32) {
  var a = 0.0;
  var d = 0.0;
  for (var i = li; i < C.n; i += 256u) { let e = grad[i].w; a += e; d += e - xBest[i].w; }
  sAbs[li] = a;
  sDif[li] = d;
  workgroupBarrier();
  for (var w = 128u; w > 0u; w >>= 1u) {
    if (li < w) { sAbs[li] += sAbs[li + w]; sDif[li] += sDif[li + w]; }
    workgroupBarrier();
  }
  if (MODE == 3u) {
    // The trial starts the polish only on strict improvement. Leave
    // xBest intact as the measurement baseline for the entire polish.
    let better = finite1(sAbs[0]) && finite1(sDif[0]) && sDif[0] < 0.0;
    for (var i = li; i < C.n; i += 256u) {
      if (better) { hist[2u * i + 1u] = vec4f(0.0); }
      else { x[i] = vec4f(xBest[i].xyz, x[i].w); }
    }
    return;
  }
  if (MODE == 2u) {
    if (li == 0u) {
      let dG = sDif[0];
      if (finite1(dG) && finite1(guard[0])) { guard[11] -= dG; }
      guard[12] += 1.0;
    }
    return;
  }
  if (li == 0u) {
    let G = sAbs[0];
    let dG = sDif[0];
    let okG = finite1(G);
    let bestOk = finite1(guard[0]);
    let k = guard[2];
    // the first evaluation of a substep is the start; later ones win by lowering the shares' sum; a non-finite G
    // (including -Inf) never wins, and any finite G beats a non-finite best
    let better = k == 0.0 || (okG && (!bestOk || (finite1(dG) && dG < 0.0)));
    let tie = !better && okG && bestOk && dG == 0.0;
    if (k == 0.0) { guard[1] = G; if (okG) { guard[10] += G; } }
    if (better) { guard[0] = select(guard[0] + dG, G, k == 0.0 || !bestOk); guard[3] = k; }
    guard[2] = k + 1.0;
    guard[9] += 1.0;
    if (FINISH) {
      guard[4] += 1.0;
      if (guard[3] > 0.0) { guard[5] += 1.0; }
      if (finite1(guard[1]) && finite1(guard[0])) { guard[6] += guard[1] - guard[0]; }
      if (!better && !tie) { if (okG && finite1(dG)) { guard[7] += dG; } guard[8] += 1.0; }
      guard[2] = 0.0;
    }
    keep = select(0u, 1u, better || tie);
  }
  workgroupBarrier();
  let kept = keep != 0u;
  // track: a new best becomes xBest; finish: a kept last iterate becomes xBest too (MODE 2's baseline), a refused one
  // is replaced by xBest (x.w is carried, not used) and NeDO forgets the update it never kept: its history's last
  // update is zeroed, as production's guard does on a roll-back (NedoHistory::clear_last_update)
  for (var i = li; i < C.n; i += 256u) {
    if (kept) { xBest[i] = vec4f(x[i].xyz, grad[i].w); }
    if (FINISH && !kept) { x[i] = vec4f(xBest[i].xyz, x[i].w); hist[2u * i + 1u] = vec4f(0.0); }
  }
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

/** A colouring by DSATUR: next the vertex whose neighbours show the most colours, then the most connected, then the first. */
function saturationColours(adj) {
  const n = adj.length, colour = new Int32Array(n).fill(-1), seen = adj.map(() => new Set());
  for (let step = 0; step < n; step++) {
    let v = -1;
    for (let i = 0; i < n; i++) {
      if (colour[i] >= 0) continue;
      if (v < 0 || seen[i].size > seen[v].size || (seen[i].size === seen[v].size && adj[i].length > adj[v].length)) v = i;
    }
    let c = 0;
    while (seen[v].has(c)) c++;
    colour[v] = c;
    for (const u of adj[v]) seen[u].add(c);
  }
  return colour;
}

/**
 * The colouring `from` brought to `k` colours, or null: tabu search from the vertices of the dropped colour, moving one
 * conflicting vertex a step to where it clashes least. Bounded, and the same on every machine (its own generator).
 */
function recolour(adj, from, k) {
  const n = adj.length, colour = from.map(c => (c < k ? c : 0));
  const near = new Int32Array(n * k), tabu = new Int32Array(n * k); // neighbours of each colour; the move a colour is barred to
  for (let v = 0; v < n; v++) for (const u of adj[v]) near[v * k + colour[u]]++;
  let clashes = 0, seed = 1;
  for (let v = 0; v < n; v++) clashes += near[v * k + colour[v]];
  clashes /= 2;
  const random = m => { seed = (Math.imul(seed, 1103515245) + 12345) >>> 0; return (seed >>> 8) % m; };
  for (let move = 1; clashes && move <= 10_000; move++) {
    let best = Infinity, v = -1, to = 0, ties = 0, clashing = 0;
    for (let i = 0; i < n; i++) {
      const own = near[i * k + colour[i]];
      if (!own) continue;
      clashing++;
      for (let c = 0; c < k; c++) {
        const change = near[i * k + c] - own;
        if (c === colour[i] || change > best || (tabu[i * k + c] > move && clashes + change > 0)) continue;
        ties = change < best ? 1 : ties + 1;
        if (ties === 1 || random(ties) === 0) [best, v, to] = [change, i, c];
      }
    }
    if (v < 0) continue;
    const old = colour[v];
    for (const u of adj[v]) { near[u * k + old]--; near[u * k + to]++; }
    colour[v] = to;
    clashes += best;
    tabu[v * k + old] = move + 10 + random(10) + Math.floor(0.6 * clashing);
  }
  return clashes ? null : colour;
}

/**
 * Vertex colours for block descent: two vertices that share a triangle, a hinge or an elastic segment never share a
 * colour. Each colour costs two dispatches a sweep, so fewer is faster: DSATUR, then one colour fewer at a time down to
 * six. The four live garments all reach six in under 0.1 s, and none was found to reach five. Returns the vertices
 * grouped by colour and each colour's [start, count).
 */
export function colourVertices(n, tris, hinges, elastics) {
  const sets = Array.from({ length: n }, () => new Set());
  const clique = vs => { for (const a of vs) for (const b of vs) if (a !== b) sets[a].add(b); };
  for (let t = 0; t < tris.length; t += 3) clique([tris[t], tris[t + 1], tris[t + 2]]);
  for (let h = 0; h < hinges.length; h += 4) clique([hinges[h], hinges[h + 1], hinges[h + 2], hinges[h + 3]]);
  for (let k = 0; elastics && k < elastics.length; k += 2) clique([elastics[k], elastics[k + 1]]);
  const adj = sets.map(s => [...s]);
  const byDegree = Array.from({ length: n }, (_, i) => i).sort((a, b) => adj[b].length - adj[a].length || a - b);
  let colour = saturationColours(adj), colours = colour.reduce((m, c) => Math.max(m, c + 1), 0);
  for (let fewer; colours > 6 && (fewer = recolour(adj, colour, colours - 1)); colours--) colour = fewer;
  const ranges = Array.from({ length: colours }, () => [0, 0]);
  for (let i = 0; i < n; i++) ranges[colour[i]][1]++;
  for (let c = 1; c < colours; c++) ranges[c][0] = ranges[c - 1][0] + ranges[c - 1][1];
  const fill = ranges.map(r => r[0]), order = new Uint32Array(n);
  // Keep lanes with similar numbers of incident elements together within
  // each independent colour. Neither colour order nor summation changes.
  for (const i of byDegree) order[fill[colour[i]]++] = i;
  return { order, ranges, colour };
}

/**
 * The element corners around each colour's vertices, listed colour by colour in the vertices' colour order and in each
 * vertex's own CSR order, so a sweep adds them up as the vertex would. `first` is each colour-ordered vertex's offset
 * within its colour, `ranges` each colour's (start, count) in `list`.
 */
function colourCorners({ order, ranges }, inc, n) {
  const list = new Uint32Array(inc[n]), first = new Uint32Array(n), out = [];
  let end = 0;
  for (const [start, count] of ranges) {
    const from = end;
    for (let o = start; o < start + count; o++) {
      first[o] = end - from;
      for (let j = inc[order[o]]; j < inc[order[o] + 1]; j++) list[end++] = inc[n + 1 + j];
    }
    out.push([from, end - from]);
  }
  return { list, first, ranges: out };
}

/** The same for the edges at each colour's vertices: `list` holds (vertex, other end, edge), three words per edge end. */
function colourEdges({ order, ranges }, inc, n) {
  const list = new Uint32Array(3 * inc[n]), first = new Uint32Array(n), out = [];
  let end = 0;
  for (const [start, count] of ranges) {
    const from = end;
    for (let o = start; o < start + count; o++) {
      first[o] = end - from;
      for (let j = inc[order[o]]; j < inc[order[o] + 1]; j++) list.set([order[o], inc[n + 2 + 2 * j], inc[n + 1 + 2 * j]], 3 * end++);
    }
    out.push([from, end - from]);
  }
  return { list, first, ranges: out };
}

function positiveF32(value) {
  if (!Number.isFinite(value)) return false;
  const f = Math.fround(value);
  return f > 0 && Number.isFinite(f);
}

export class ClothSim {
  /**
   * @param {GPUDevice} device
   * @param {object} model see cloth-mesh.mjs buildModel / WebDrapeSession.live_export
   * @param {{solver?:"vbd"|"nedo", dt?:number, iterations?:number, polish?:number, measure?:boolean, maxStep?:number,
   *          gravity?:number[], limitPrediction?:boolean, steady?:boolean, turn?:boolean, strainRegularization?:number,
   *          contact?:{radius:number, stiffness:number, friction:number, eps?:number},
   *          nedo?:{W:number, D:number, params:Float32Array, eps?:number, initialScale?:number},
   *          selfContact?:object|null}} o
   *   solver: "vbd" (vertex block descent, the default) or "nedo" (the learned optimizer; needs `nedo` weights);
   *   iterations: block-descent sweeps or NeDO passes per substep; maxStep: the longest block-descent move (m);
   *   steady: "vbd" only, on unless false: solve so that light cloth comes to rest; false lags less behind a moving
   *   body on a large garment, whose sweeps stop further from convergence;
   *   turn: "vbd" only: once a substep the whole-cloth correction may turn as well as shift, so a large garment
   *   follows a limb instead of trailing it;
   *   limitPrediction: limit the initial VBD guess relative to rigid motion by maxStep and projected edge closure;
   *   strainRegularization: dimensionless multiple of √(Q₁₁ Q₂₂) for principal materials, zero by default;
   *   polish: NeDO only, block-descent sweeps after the guarded NeDO passes (production's default NeDO hands its
   *   best iterate to a second-order polish; 0 = the neural passes alone); measure: NeDO only, also evaluate G after
   *   the polish (one more gradient pass per substep) so diagnostics() reports what the polish lowered G by;
   *   selfContact: cloth-cloth contact (self-gpu.mjs options)
   */
  constructor(device, model, o) {
    this.device = device;
    this.model = model;
    const self = selfContactOptions(o.selfContact ?? {});
    const n = (this.n = model.n);
    const T = (this.T = model.tris.length / 3);
    const H = (this.H = model.hinges.length / 4);
    const nEl = (this.S = model.elastics ? model.elastics.length / 2 : 0);
    if (nEl > 0 && !(model.elasticRest && model.elasticEa)) {
      throw new Error("a garment with elastic segments needs elastic_rest and elastic_ea (re-bake it)");
    }
    this.dt = o.dt ?? 1 / 300;
    this.solver = o.solver ?? "vbd";
    this.strainRegularization = o.strainRegularization ?? 0;
    if (this.strainRegularization !== 0) {
      if (model.compressionModel !== "principal" || !positiveF32(this.strainRegularization)) {
        throw new RangeError("Strain regularization needs principal compression and a positive finite scale");
      }
      this.strainStiffness = model.materials.map(({ q }) => {
        const k = this.strainRegularization * Math.sqrt(q[0][0] * q[1][1]);
        if (!positiveF32(q[0][0]) || !positiveF32(q[1][1]) || !positiveF32(k)) {
          throw new RangeError("Strain regularization needs positive finite membrane stiffness");
        }
        return k;
      });
    }
    if (this.solver !== "vbd" && this.solver !== "nedo") throw new Error(`unknown cloth solver ${this.solver}`);
    if (this.solver === "nedo" && !o.nedo) throw new Error("the NeDO solver needs its weights (o.nedo)");
    this.iterations = o.iterations ?? (this.solver === "vbd" ? VBD_ITERATIONS : 5);
    this.polish = this.solver === "nedo" ? o.polish ?? VBD_ITERATIONS : 0;
    // block-descent sweeps run for the block-descent solver and for NeDO's polish
    const sweeping = this.solver === "vbd" || this.polish > 0;
    this.maxStep = o.maxStep ?? 0.005;
    if (!positiveF32(this.maxStep)) {
      throw new RangeError("VBD needs a positive finite step radius in metres");
    }
    if (this.solver === "vbd" && o.limitPrediction) {
      if (!(n > 0 && model.mass?.length === n)) throw new RangeError("Missing garment vertex masses");
      for (let i = 0; i < n; i++) {
        if (!positiveF32(model.mass[i])) throw new RangeError(`Invalid garment vertex mass at ${i}`);
      }
    }
    // velocity damping rate (1/s): v·exp(−damping·h) enters each step's inertial prediction;
    // internal Rayleigh damping (s) dissipates membrane stretch-rate and dihedral bend-rate vibrations with zero drag on rigid motion
    this.damping = o.damping ?? 0;
    this.turn = this.solver === "vbd" && o.turn === true;
    this.rayleighMem = o.rayleighMem ?? 0;
    this.rayleighBend = o.rayleighBend ?? 0;
    const contact = { radius: 2e-3, stiffness: 1000, friction: 0.5, ...o.contact };
    contact.eps = contact.eps ?? 0.01 * this.dt;
    this.contact = contact;
    device.pushErrorScope("validation");
    const S = GPUBufferUsage.STORAGE, CD = GPUBufferUsage.COPY_DST, CS = GPUBufferUsage.COPY_SRC;
    const owned = (this.owned = []);
    const buf = (size, usage = S | CD | CS) => { const b = device.createBuffer({ size: Math.max(16, Math.ceil(size / 16) * 16), usage }); owned.push(b); return b; };
    const U = GPUBufferUsage.UNIFORM | CD;
    this.counts = buf(48, U);
    this.phys = buf(64, U);
    this.coll = buf(16 + 8 * 16, U);
    // edges for edge-midpoint contact (cloth-gpu VERTEX, body-gpu CONTACT)
    this.edges = uniqueEdges(model.tris);
    this.E = this.edges.length / 2;
    // cloth-cloth penalty ½·k·max(0, r − d)² (upstream NeDO's k and r); its planes come from self-gpu.mjs
    this.selfPenalty = { radius: self.penaltyRadius, stiffness: self.penaltyStiffness };
    this.writePhys(o.gravity ?? [0, 0, -9.81]);
    device.queue.writeBuffer(this.coll, 0, new Float32Array(36));

    this.x = buf(n * 16); this.v = buf(n * 16); this.xPrev = buf(n * 16); this.xt = buf(n * 16);
    this.grad = buf(n * 16);
    // vertex + edge body planes (1×), then SELF_SLOTS cloth-cloth penalty planes per point, then reaction lists
    const listOffset = Math.ceil((n + this.E) * (1 + SELF_SLOTS) * 48 / 256) * 256;
    this.selfLists = o.selfContact ? { offset: listOffset, size: n * 4 * (SELF_LIST_CAP + 1) } : null;
    this.contactBuf = buf(o.selfContact ? listOffset + this.selfLists.size : (n + this.E) * 48);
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
      | (o.selfContact ? 4 : 0) | (this.solver === "vbd" && o.steady === false ? 8 : 0) | (sweeping && o.coarse !== false ? 16 : 0)
      | (this.solver === "vbd" && o.limitPrediction ? 32 : 0);
    if ((this.flags & 2) && H > 0 && !(model.hingeDihedralWeight && model.hingeOrient && model.hingeRest)) {
      throw new Error("a Discrete Shells garment needs hinge_dihedral_weight, hinge_orient and hinge_rest_angle (re-bake it)");
    }
    device.queue.writeBuffer(this.counts, 0, new Uint32Array([n, T, H, 0, this.E, this.edgeBase, this.edgeListBase, this.flags, nEl, listOffset / 16, 0, 0]));
    this.inc = buf(incData.byteLength);
    this.nDiag = Math.ceil((n + this.E) / 256);
    this.diag = buf(this.nDiag * 16);
    device.queue.writeBuffer(this.inc, 0, incData);
    if (sweeping) {
      this.colours = colourVertices(n, model.tris, model.hinges, model.elastics);
      this.corners = colourCorners(this.colours, incVertex, n);
      this.colourEdges = colourEdges(this.colours, incEdge, n);
      // topo = [tri (v0, v1, v2, material) | hinge (4) | elastic (2) | vertices by colour | their element corners | first
      // corner per vertex | their edges (3) | first edge per vertex], coef (vec4) = [tri g (2) | Q rows (3 per material) |
      // hinge k | hinge w (4 per vec4) | (rest, EA, -, -)]
      const M = model.materials.length;
      const colourBase = 4 * T + 4 * H + 2 * nEl, cornerBase = colourBase + n, firstBase = cornerBase + this.corners.list.length;
      this.vbdLayout = { hingeBase: 4 * T, elBase: 4 * T + 4 * H, colourBase, cornerBase, firstBase,
        edgeBase: firstBase + n, edgeFirst: firstBase + n + this.colourEdges.list.length,
        matBase: 2 * T, hkBase: 2 * T + 3 * M, hwBase: 2 * T + 3 * M + H, epBase: 2 * T + 3 * M + H + Math.ceil(H / 4) };
      this.topo = buf((this.vbdLayout.edgeFirst + n) * 4);
      this.coef = buf((this.vbdLayout.epBase + nEl) * 16);
    }
    this.upload(model);

    // with cloth-cloth contact each vertex's displacement may be truncated (self-gpu.mjs `truncate`): its fraction
    // (trunc) and the displacement it takes (applied); NeDO truncates each proposed update, block descent the solved substep
    // NeDO's unsplit update also reads the fractions (all ones).
    this.trunc = self.truncate || this.solver === "nedo" ? buf(n * 4) : null;
    if (this.trunc) device.queue.writeBuffer(this.trunc, 0, new Float32Array(n).fill(1));
    this.applied = self.truncate ? buf(n * 16) : null;
    this.net = null;
    if (this.solver === "nedo") {
      const graphEdges = meshEdges(model.tris);
      for (let s = 0; s < nEl; s++) graphEdges.push([model.elastics[2 * s], model.elastics[2 * s + 1]]);
      const graph = buildGraph(n, graphEdges);
      // with DAT truncation NeDO's update is cut per vertex between its proposal and its application: self-gpu.mjs
      // writes each vertex's fraction (trunc) and then the displacement it takes (applied)
      this.net = new NedoNet(device, { ...o.nedo, n, graph, frame: "yup", split: !!o.selfContact?.truncate,
        gTol: o.nedo.gTol ?? 1e-5, maxLogScale: o.nedo.maxLogScale ?? Math.log(0.0025),
        buffers: { grad: this.grad, x: this.x, trunc: this.trunc, ...(this.applied ? { applied: this.applied } : {}) } });
      // the monotone guard's best iterate and its state (GUARD)
      this.xBest = buf(n * 16);
      this.guard = buf(64);
    }

    const pipe = (code, label, constants) => device.createComputePipeline({ label, layout: "auto",
      compute: { module: device.createShaderModule({ code, label }), entryPoint: "main", ...(constants ? { constants } : {}) } });
    const group = (p, entries) => device.createBindGroup({ layout: p.getBindGroupLayout(0),
      entries: entries.map(([binding, buffer]) => ({ binding, resource: { buffer } })) });
    const p = {
      tri: pipe(TRI, "cloth-tri"), hinge: pipe(HINGE, "cloth-hinge"), elastic: pipe(ELASTIC, "cloth-elastic"),
      vertex: pipe(VERTEX, "cloth-vertex"), coll: pipe(COLLIDERS, "cloth-colliders"), begin: pipe(BEGIN, "cloth-begin"),
      end: pipe(END, "cloth-end"), diag: pipe(DIAG, "cloth-diag"),
      ...(this.net ? { track: pipe(GUARD, "cloth-guard"), finish: pipe(GUARD, "cloth-guard-finish", { MODE: 1 }) } : {}),
      ...(this.net && o.measure ? { measure: pipe(GUARD, "cloth-guard-measure", { MODE: 2 }) } : {}),
    };
    const nv = Math.ceil(n / 256);
    this.passes = {
      begin: [{ p: p.begin, g: group(p.begin, [[0, this.counts], [1, this.phys], [2, this.x], [3, this.v], [4, this.xPrev], [5, this.xt]]), n: nv }],
      collide: [{ p: p.coll, g: group(p.coll, [[0, this.counts], [1, this.phys], [2, this.coll], [3, this.xPrev], [4, this.contactBuf]]), n: nv }],
      gradient: [
        { p: p.tri, g: group(p.tri, [[0, this.counts], [1, this.x], [2, this.tri], [3, this.triG], [4, this.mats], [5, this.triForce], [6, this.phys], [7, this.xPrev]]), n: Math.ceil(T / 64) },
        ...(H > 0 ? [{ p: p.hinge, g: group(p.hinge, [[0, this.counts], [1, this.x], [2, this.hinge], [3, this.hingeK], [4, this.hingeW], [5, this.hingeForce], [6, this.phys], [7, this.xPrev]]), n: Math.ceil(H / 64) }] : []),
        ...(nEl > 0 ? [{ p: p.elastic, g: group(p.elastic, [[0, this.counts], [1, this.x], [2, this.elasticV], [3, this.elasticP], [4, this.hingeForce]]), n: Math.ceil(nEl / 64) }] : []),
        { p: p.vertex, g: group(p.vertex, [[0, this.counts], [1, this.phys], [2, this.x], [3, this.xt], [4, this.xPrev], [5, this.inc], [6, this.triForce], [7, this.contactBuf], [8, this.grad], [9, this.hingeForce]]), n: nv },
      ],
      end: [{ p: p.end, g: group(p.end, [[0, this.counts], [1, this.phys], [2, this.x], [3, this.xPrev], [4, this.v]]), n: nv }],
      diag: [{ p: p.diag, g: group(p.diag, [[0, this.counts], [1, this.x], [2, this.v], [3, this.contactBuf], [4, this.diag], [5, this.inc]]), n: this.nDiag }],
    };
    if (this.net) {
      const guarded = [[0, this.counts], [1, this.grad], [2, this.x], [3, this.xBest], [4, this.guard], [5, this.net.hist]];
      this.passes.track = [{ p: p.track, g: group(p.track, guarded), n: 1 }];
      this.passes.finish = [{ p: p.finish, g: group(p.finish, guarded), n: 1 }];
      // opt-in (o.measure): G after the polish too, so diagnostics() can split each step's drop between NeDO and the polish
      this.passes.measure = p.measure ? [{ p: p.measure, g: group(p.measure, guarded), n: 1 }] : null;
      if (sweeping && o.selfContact && !self.truncate) {
        const trial = pipe(CONTACT_TRIAL, "cloth-contact-trial");
        const accept = pipe(GUARD, "cloth-contact-accept", { MODE: 3 });
        const checks = [...this.passes.gradient, { p: accept, g: group(accept, guarded), n: 1 }];
        const groups = buf(checks.length * 16, S | CD | GPUBufferUsage.INDIRECT);
        device.queue.writeBuffer(groups, 0, new Uint32Array(checks.flatMap(({ n }) => [n, 1, 0, 0])));
        const g = group(trial, [[0, this.counts], [1, this.xBest], [2, this.xt], [3, this.inc],
          [4, this.contactBuf], [5, this.x], [6, groups], [7, this.phys]]);
        this.contactTrial = { trial, g, groups, checks };
      }
    }
    if (sweeping) {
      const L = this.vbdLayout, colours = this.colours.ranges, corners = this.corners.ranges, edges = this.colourEdges.ranges;
      const layout = buf(64, U), self = (this.flags & 4) !== 0, most = Math.max(...corners.map(r => r[1]));
      const edgeRows = n + T + H + 3 * Math.max(n, most), pairRows = edgeRows + 2 * Math.max(...edges.map(r => r[1]));
      // Room for the most contact pairs there can be: a plane acts on its vertex or its edge's two ends, and on the three
      // corners of its triangle.
      const pairHeads = pairRows + 3 * most, pairBase = pairHeads + n;
      const pairRoom = SELF_SLOTS * (4 * n + 5 * this.E);
      device.queue.writeBuffer(layout, 0, new Uint32Array([L.colourBase, L.hingeBase, L.elBase, L.matBase, L.hkBase, L.hwBase, L.epBase,
        L.cornerBase, L.firstBase, pairHeads, pairBase, pairRows, L.edgeBase, L.edgeFirst, edgeRows, 0]));
      this.xSnap = buf((self ? pairBase + pairRoom : pairRows) * 16);
      const bound = [this.counts, this.phys, layout, this.x, this.xt, this.xPrev, this.inc, this.topo, this.coef, this.contactBuf, this.xSnap];
      const module = device.createShaderModule({ code: VBD, label: "cloth-vbd" });
      // each entry point with the bindings it uses
      const entry = (entryPoint, bindings, constants) => {
        const pipeline = device.createComputePipeline({ label: `cloth-vbd-${entryPoint}`, layout: "auto",
          compute: { module, entryPoint, ...(constants ? { constants } : {}) } });
        return (count, size, colour) => ({ p: pipeline, n: Math.ceil(count / size),
          g: group(pipeline, [...bindings.map(b => [b, bound[b]]), ...(colour ? [[11, colour]] : [])]) });
      };
      const uniform = (c, prev) => {
        const b = buf(32, U);
        device.queue.writeBuffer(b, 0, new Uint32Array([...colours[c], ...corners[c], ...(prev < 0 ? [0, 0] : colours[prev]), ...edges[c]]));
        return b;
      };
      const elements = entry("elements", [0, 1, 2, 3, 5, 6, 7, 8, 9, 10]), colour = entry("colour", [0, 1, 2, 3, 4, 5, 6, 7, 9, 10]);
      const published = new Map();
      this.sweepParts = {
        damping: entry("damping", [0, 1, 2, 5, 7, 8, 10])(Math.max(T, H), 64),
        pairs: self ? [entry("countPairs", [0, 2, 6, 9, 10])(n, 64), entry("placePairs", [0, 2, 7, 10])(1, 1),
          entry("storePairs", [0, 2, 6, 9, 10])(n, 64)] : [],
        prepare: entry("prepare", [0, 1, 3, 4, 5, 6, 10])(1, 1),
        blocks: entry("blocks", [0, 1, 3, 4, 5, 6, 9, 10])(n, 64),
        translate: entry("translate", [0, 1, 3, 4, 10])(1, 1),
        translateSnapshot: entry("translate", [0, 1, 3, 4, 10], { SNAPSHOT: 1 })(1, 1),
        turn: entry("translate", [0, 1, 3, 4, 10], { SNAPSHOT: 1, TURN: 1 })(1, 1),
        colour: colours.map(([, count], c) => colour(count, 64, uniform(c, -1))),
        // colour c's elements, publishing colour prev's new positions first (-1: none)
        elements: (c, prev) => {
          const key = `${c} ${prev}`;
          if (!published.has(key)) published.set(key, elements(Math.max(corners[c][1], edges[c][1], prev < 0 ? 0 : colours[prev][1]), 64, uniform(c, prev)));
          return published.get(key);
        },
      };
      this.passes.vbd = this.sweepPasses();
    }
    this.colliderPass = this.passes.collide; // replaced by a mesh collider for bodies
    this.time = 0;
    this.self = o.selfContact ? new SelfContact(device, this, self) : null;
    /** Resolves when every shader and pipeline compiled; rejects with the first validation error. */
    this.ready = Promise.all([this.net?.ready, this.self?.ready, device.popErrorScope().then(e => { if (e) throw new Error(`cloth GPU setup: ${e.message}`); })]);
  }

  /** Block-descent sweeps per substep: the solver's iterations, or NeDO's polish. */
  get sweepCount() { return this.solver === "vbd" ? this.iterations : this.polish; }

  /**
   * Every pass of one substep's block descent, in order. Per colour: its elements over many workgroups, then its vertices;
   * per sweep, the rigid-translation correction. WebGPU orders dispatches that share a buffer, so each colour sees the
   * one before it.
   */
  sweepPasses() {
    const w = this.sweepParts, colours = this.colours.ranges.length, sweeps = this.sweepCount, list = [];
    const self = (this.flags & 4) !== 0, coarse = (this.flags & 16) !== 0;
    if (this.rayleighMem > 0 || this.rayleighBend > 0) list.push(w.damping);
    list.push(...w.pairs);
    if (self || (this.flags & 32)) list.push(w.prepare);
    let unpublished = -1;
    for (let k = 0; k < sweeps; k++) {
      // Standalone block descent goes up through the colours for the first half of the sweeps and down for the second.
      // A substep stops well short of convergence, and with one fixed order its error is lopsided: that feeds energy
      // into motion the sweeps correct slowly, and light, stiff cloth starts to shake while it hangs (ftx-1dou).
      // Turning round after every sweep is as even-handed, but a free strip of satin then speeds up by itself.
      // With bit 8 (steady: false) the order stays fixed.
      // NeDO's polish alternates around colour zero. This propagates
      // reactions across folds both ways without repeating the last group
      // at a sweep boundary.
      const vbd = this.solver === "vbd", back = (vbd ? 2 * k >= sweeps : (k & 1) === 1) && !(this.flags & 8);
      for (let visit = 0; visit < colours; visit++) {
        const c = !back ? visit : vbd ? colours - 1 - visit : self && visit > 0 ? colours - visit : visit;
        list.push(w.elements(c, unpublished), w.colour[c]);
        // Same-colour contact reactions read the old snapshot, so the
        // new positions are published only once the colour has finished.
        unpublished = self ? c : -1;
      }
      if (coarse) {
        // Halfway through, the garment may also turn: trousers then trail a lifted knee by 6 mm, not 24 (ftx-x0vx). Once
        // a substep does better than twice or after every sweep.
        const turn = this.turn && k + 1 === sweeps >> 1;
        list.push(w.blocks, turn ? w.turn : self && k + 1 < sweeps ? w.translateSnapshot : w.translate);
        unpublished = -1;
      }
    }
    this.sweepsListed = sweeps;
    return list;
  }

  /** The block-descent passes, listed again when the sweep count changed. */
  encodeSweeps(pass) {
    if (this.sweepCount !== this.sweepsListed) this.passes.vbd = this.sweepPasses();
    this.encodePasses(pass, this.passes.vbd);
  }

  writePhys(gravity) {
    const c = this.contact;
    this.device.queue.writeBuffer(this.phys, 0, new Float32Array([
      1 / (this.dt * this.dt), this.dt, c.radius, c.stiffness,
      gravity[0], gravity[1], gravity[2], c.friction,
      c.eps, this.selfPenalty.radius, this.selfPenalty.stiffness, this.maxStep ?? 0.005,
      Math.exp(-(this.damping ?? 0) * this.dt), (this.rayleighMem ?? 0) / this.dt, (this.rayleighBend ?? 0) / this.dt, 0]));
  }

  /** Replace the solver positions (m, 3·n) and zero velocities — used after production IPC refinement settles a pose. */
  setPositions(x3) {
    const { device, n, model } = this;
    const x4 = new Float32Array(4 * n), xt4 = new Float32Array(4 * n), v4 = new Float32Array(4 * n);
    for (let i = 0; i < n; i++) {
      x4[4 * i] = xt4[4 * i] = x3[3 * i];
      x4[4 * i + 1] = xt4[4 * i + 1] = x3[3 * i + 1];
      x4[4 * i + 2] = xt4[4 * i + 2] = x3[3 * i + 2];
      xt4[4 * i + 3] = model.mass[i];
    }
    device.queue.writeBuffer(this.x, 0, x4);
    device.queue.writeBuffer(this.xPrev, 0, x4);
    device.queue.writeBuffer(this.xt, 0, xt4);
    device.queue.writeBuffer(this.v, 0, v4);
    // Clear stale body/self contact planes (including temporal side-coherence normals) from before refinement.
    const contactBytes = this.selfLists ? this.selfLists.offset + this.selfLists.size : (n + this.E) * 48;
    device.queue.writeBuffer(this.contactBuf, 0, new Uint8Array(contactBytes));
    if (this.net) this.net.resetHistory();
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
      if (this.strainStiffness) triG[8 * t + 7] = this.strainStiffness[model.triMat[t]]; // k, N/m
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
    let hk = null, w = null, ep = null;
    if (H > 0) {
      device.queue.writeBuffer(this.hinge, 0, model.hinges);
      const rigidity = h => (model.hingeBending ? model.hingeBending[h] : model.bending);
      if (this.flags & 2) {
        // Discrete Shells: per hinge (B·w_d, orient, θ₀, -) in place of the quadratic stencil
        hk = new Float32Array(4 * H);
        for (let h = 0; h < H; h++) hk.set([rigidity(h) * model.hingeDihedralWeight[h], model.hingeOrient[h], model.hingeRest[h], 0], 4 * h);
      } else {
        hk = model.hingeK;
      }
      device.queue.writeBuffer(this.hingeK, 0, hk);
      w = new Float32Array(H);
      for (let h = 0; h < H; h++) w[h] = rigidity(h) * model.hingeWeight[h];
      device.queue.writeBuffer(this.hingeW, 0, w);
    }
    if (nEl > 0) {
      device.queue.writeBuffer(this.elasticV, 0, model.elastics);
      ep = new Float32Array(2 * nEl);
      for (let s = 0; s < nEl; s++) { ep[2 * s] = model.elasticRest[s]; ep[2 * s + 1] = model.elasticEa[s]; }
      device.queue.writeBuffer(this.elasticP, 0, ep);
    }
    if (this.vbdLayout) {
      const L = this.vbdLayout;
      const topo = new Uint32Array(L.edgeFirst + n);
      topo.set(tri, 0);
      if (H > 0) topo.set(model.hinges, L.hingeBase);
      if (nEl > 0) topo.set(model.elastics, L.elBase);
      topo.set(this.colours.order, L.colourBase);
      topo.set(this.corners.list, L.cornerBase);
      topo.set(this.corners.first, L.firstBase);
      topo.set(this.colourEdges.list, L.edgeBase);
      topo.set(this.colourEdges.first, L.edgeFirst);
      device.queue.writeBuffer(this.topo, 0, topo);
      const coef = new Float32Array(4 * (L.epBase + nEl));
      coef.set(triG, 0);
      coef.set(mats, 4 * L.matBase);
      if (H > 0) { coef.set(hk, 4 * L.hkBase); coef.set(w, 4 * L.hwBase); }
      for (let s = 0; s < nEl; s++) coef.set([ep[2 * s], ep[2 * s + 1]], 4 * (L.epBase + s));
      device.queue.writeBuffer(this.coef, 0, coef);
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

  /** One substep into an open compute pass; `s` is its index within the frame (a body collider uses it).
   *  `vbdOnly` runs the VBD sweeps on the identical incremental potential G (used during static initial settle so
   *  NeDO pages open swiftly without running hundreds of neural forward passes on a stationary rest pose). */
  encodeSubstep(pass, s = 0, vbdOnly = false) {
    this.encodePasses(pass, this.passes.begin);
    this.encodePasses(pass, this.colliderPassFor ? this.colliderPassFor(s) : this.colliderPass);
    if (this.solver === "vbd" || (vbdOnly && this.passes.vbd)) {
      this.self?.encodeGrid(pass);
      this.encodeSweeps(pass);
      if (this.self?.truncate) this.self.encodeSolved(pass);
    } else {
      // NeDO as production runs it: guarded neural passes (each gradient pass also gives G, GUARD keeps the best
      // iterate and returns it after the last proposal), then block-descent polish from there
      if (this.self?.truncate) this.self.encodeSubstepStart(pass); else this.self?.encodeGrid(pass);
      for (let k = 0; k < this.iterations; k++) {
        this.encodePasses(pass, this.passes.gradient);
        this.encodePasses(pass, this.passes.track);
        this.net.encodeInto(pass);
        if (this.self?.truncate) { this.self.encodeTruncation(pass); this.net.encodeApply(pass); }
      }
      this.encodePasses(pass, this.passes.gradient);
      this.encodePasses(pass, this.passes.finish);
      if (this.polish > 0) {
        if (this.contactTrial) {
          const { trial, g, groups, checks } = this.contactTrial;
          pass.setPipeline(trial);
          pass.setBindGroup(0, g);
          pass.dispatchWorkgroups(1);
          for (let j = 0; j < checks.length; j++) {
            pass.setPipeline(checks[j].p);
            pass.setBindGroup(0, checks[j].g);
            pass.dispatchWorkgroupsIndirect(groups, 16 * j);
          }
        }
        this.encodeSweeps(pass);
        if (this.self?.truncate) this.self.encodeSolved(pass, true);
      }
      if (this.passes.measure) { this.encodePasses(pass, this.passes.gradient); this.encodePasses(pass, this.passes.measure); }
    }
    this.encodePasses(pass, this.passes.end);
    this.time += this.dt;
  }

  /** `count` substeps as one submission. */
  step(count = 1) {
    const enc = this.device.createCommandEncoder();
    const pass = enc.beginComputePass();
    for (let s = 0; s < count; s++) this.encodeSubstep(pass);
    pass.end();
    this.device.queue.submit([enc.finish()]);
  }

  async readPositions() {
    const raw = new Float32Array(await readBuffer(this.device, this.x, this.n * 16));
    const out = new Float32Array(3 * this.n);
    for (let i = 0; i < this.n; i++) { out[3 * i] = raw[4 * i]; out[3 * i + 1] = raw[4 * i + 1]; out[3 * i + 2] = raw[4 * i + 2]; }
    return out;
  }

  async readGradient() {
    const raw = new Float32Array(await readBuffer(this.device, this.grad, this.n * 16));
    const out = new Float32Array(3 * this.n);
    for (let i = 0; i < this.n; i++) { out[3 * i] = raw[4 * i]; out[3 * i + 1] = raw[4 * i + 1]; out[3 * i + 2] = raw[4 * i + 2]; }
    return out;
  }

  /**
   * Min signed gap to active body planes at vertices and edge midpoints (m, Infinity if none),
   * max speed (m/s), non-finite vertex count, and NeDO stats (NeDO only):
   * the network's gradient RMS and log scales, and the guard's totals since creation (substeps, substeps where a
   * proposal beat the start, roll-backs of the last proposal, the summed G drop the proposals bought and the summed
   * rise the guard refused, J; with `measure`, also polishDrop, what the polish lowered G by, over `measured` substeps).
   */
  async diagnostics() {
    // Reduce on request, including after settle or an IPC sync. Queue all
    // copies before yielding so a later frame cannot change the sample.
    const time = this.time;
    const enc = this.device.createCommandEncoder();
    const pass = enc.beginComputePass();
    this.encodePasses(pass, this.passes.diag);
    pass.end();
    this.device.queue.submit([enc.finish()]);
    const [d, s, gd] = await Promise.all([readBuffer(this.device, this.diag, this.nDiag * 16),
      this.net ? readBuffer(this.device, this.net.stats, 64) : null, this.net ? readBuffer(this.device, this.guard, 64) : null]);
    const a = new Float32Array(d), st = s ? new Float32Array(s) : null, g = gd ? new Float32Array(gd) : null;
    let minD = Infinity, maxV = 0, bad = 0;
    for (let k = 0; k < this.nDiag; k++) { minD = Math.min(minD, a[4 * k]); maxV = Math.max(maxV, a[4 * k + 1]); bad += a[4 * k + 2]; }
    if (minD === Math.fround(1e30)) minD = Infinity;
    return { minDistance: minD, maxSpeed: maxV, nonFinite: bad, rms: st ? st[0] : null, logScale: st ? [st[8], st[9], st[10]] : null,
      guard: g ? { substeps: g[4], improved: g[5], rolledBack: g[8], drop: g[6], refused: g[7], evaluations: g[9], startEnergy: g[10],
        ...(g[12] > 0 ? { polishDrop: g[11], measured: g[12] } : {}) } : null,
      time };
  }

  destroy() { this.self?.destroy(); this.net?.destroy(); for (const b of this.owned) b.destroy(); }
}
