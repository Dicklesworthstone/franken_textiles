// The NeDO learned optimizer on WebGPU: one forward pass per solver iteration, all on the GPU.
//
// Port of zhojyu/nedo@ef77a7c9 `nedo/nn/network.py` (Apache-2.0; Zhou, Zhou, Cao, Macklin, Chen, "Neural
// Deformable Optimizer", 2026), following FrankenTextiles' own CPU port (crates/ftx-drape/src/nedo/model.rs,
// docs/nedo-solver-plan.md §2.2-2.3), in f32. Passes per iteration:
//   prep   per vertex: rotate the world gradient into the network frame, mask pinned vertices, workgroup
//          partials of the peak and the peak-scaled sum of squares (overflow-safe RMS, as upstream free_rms)
//   stats  one workgroup: global RMS (TINY floor) and the previous update scale exp(log_scale)
//   net1   per tile of TV vertices: 9 soft-clipped features -> encoder (SiLU) -> h, and LayerNorm1 -> z
//   net2   per tile, per block: 1-ring mean of z (CSR with self loops) -> projection + residual -> LayerNorm2
//          -> MLP W->4W (GELU, erf) ->W in four W-wide chunks + residual; the last block also applies the
//          output norm, writes per-tile sums for the global scale head and runs the direction head
//   scale  one workgroup: mean over vertices -> scale head -> log_scale += 2·tanh(x/2) − 1
//   update per vertex: update = exp(log_scale)·tanh(direction), rotated back to the world frame; the applied
//          update (× truncation factor, 0 when pinned) is added to x and recorded as history
// No float atomics; every reduction has a fixed order, so a run is repeatable on one device. Results are
// not bit-identical to the CPU port (GPU f32, fused multiply-adds): parity is a tolerance test.

import { tensorTable } from "./nedo-weights.mjs";

const TINY = 1.1754943508222875e-38; // f32::MIN_POSITIVE, upstream torch.finfo(float32).tiny

/** Build the 1-ring graph (CSR with self loops, neighbours sorted ascending, duplicates removed). */
export function buildGraph(n, edges) {
  const sets = Array.from({ length: n }, (_, i) => new Set([i]));
  for (const [a, b] of edges) {
    if (a === b) continue;
    sets[a].add(b); sets[b].add(a);
  }
  const rowPtr = new Uint32Array(n + 1);
  for (let i = 0; i < n; i++) rowPtr[i + 1] = rowPtr[i] + sets[i].size;
  const cols = new Uint32Array(rowPtr[n]);
  for (let i = 0; i < n; i++) {
    const sorted = [...sets[i]].sort((x, y) => x - y);
    cols.set(sorted, rowPtr[i]);
  }
  return { rowPtr, cols };
}

/** Pack a row-major (O × I) matrix as vec4 blocks [q][o] = W[o][4q..4q+3] (I zero-padded to a multiple of 4). */
function packLinear(params, offset, O, I) {
  const I4 = Math.ceil(I / 4);
  const out = new Float32Array(I4 * O * 4);
  for (let q = 0; q < I4; q++) {
    for (let o = 0; o < O; o++) {
      for (let r = 0; r < 4; r++) {
        const k = 4 * q + r;
        out[(q * O + o) * 4 + r] = k < I ? params[offset + o * I + k] : 0;
      }
    }
  }
  return out;
}

/** Lay the parameters out for the shaders: matrices as vec4 blocks, vectors as plain f32. */
export function packWeights(params, W, D) {
  const table = Object.fromEntries(tensorTable(W, D).map(t => [t.name, t]));
  const mats = [];
  const vecs = [];
  const matOff = {};
  const vecOff = {};
  let mo = 0; // in vec4 units
  let vo = 0; // in f32 units
  for (const t of Object.values(table)) {
    if (t.cols > 1) {
      const packed = packLinear(params, t.offset, t.rows, t.cols);
      matOff[t.name] = mo; mats.push(packed); mo += packed.length / 4;
    } else {
      vecOff[t.name] = vo; vecs.push(params.subarray(t.offset, t.offset + t.rows)); vo += t.rows;
    }
  }
  const wv = new Float32Array(mo * 4);
  let p = 0;
  for (const m of mats) { wv.set(m, p); p += m.length; }
  const wb = new Float32Array(Math.max(4, Math.ceil(vo / 4) * 4));
  p = 0;
  for (const v of vecs) { wb.set(v, p); p += v.length; }
  return { wv, wb, matOff, vecOff };
}

const COMMON = /* wgsl */ `
const TINY: f32 = ${TINY.toExponential(16)};
struct Params { n: u32, nTiles: u32, frameYUp: u32, nPrep: u32, gTol: f32, maxLogScale: f32, pad0: f32, pad1: f32 };
fn toNet(v: vec3f, yup: u32) -> vec3f { if (yup == 1u) { return vec3f(v.x, v.z, -v.y); } return v; }
fn fromNet(v: vec3f, yup: u32) -> vec3f { if (yup == 1u) { return vec3f(v.x, -v.z, v.y); } return v; }
fn finite(x: f32) -> bool { return (bitcast<u32>(x) & 0x7f800000u) != 0x7f800000u; }
// tanh without overflow for any finite input (some backends compute tanh through exp(2x)).
fn tanhs(x: f32) -> f32 { let t = exp(-2.0 * abs(x)); let r = (1.0 - t) / (1.0 + t); return select(-r, r, x >= 0.0); }
fn sigmoid(x: f32) -> f32 { if (x >= 0.0) { return 1.0 / (1.0 + exp(-x)); } let e = exp(x); return e / (1.0 + e); }
fn silu(x: f32) -> f32 { return x * sigmoid(x); }
// erf from the Chebyshev fit of erfc in Numerical Recipes (fractional error < 1.2e-7), for exact GELU.
fn erf_(x: f32) -> f32 {
  let z = abs(x);
  let t = 1.0 / (1.0 + 0.5 * z);
  let r = t * exp(-z * z - 1.26551223 + t * (1.00002368 + t * (0.37409196 + t * (0.09678418 + t * (-0.18628806
    + t * (0.27886807 + t * (-1.13520398 + t * (1.48851587 + t * (-0.82215223 + t * 0.17087277)))))))));
  return select(r - 1.0, 1.0 - r, x >= 0.0);
}
fn gelu(x: f32) -> f32 { return 0.5 * x * (1.0 + erf_(x * 0.70710678118654752)); }
fn softClip(x: f32) -> f32 { return 10.0 * tanhs(x / 10.0); }
`;

function prepShader() {
  return COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> grad: array<vec4f>;
@group(0) @binding(2) var<storage, read> freeMask: array<u32>;
@group(0) @binding(3) var<storage, read_write> rawg: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> partials: array<vec4f>;
var<workgroup> sPeak: array<f32, 256>;
var<workgroup> sSum: array<f32, 256>;
var<workgroup> sCnt: array<f32, 256>;
var<workgroup> sBad: array<f32, 256>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u, @builtin(local_invocation_index) li: u32, @builtin(workgroup_id) wid: vec3u) {
  let i = gid.x;
  var r = vec3f(0.0);
  var cnt = 0.0;
  var bad = 0.0;
  if (i < P.n) {
    let g = grad[i].xyz;
    if (!(finite(g.x) && finite(g.y) && finite(g.z))) { bad = 1.0; }
    let free = freeMask[i] != 0u;
    if (free && bad == 0.0) { r = toNet(g, P.frameYUp); }
    if (free) { cnt = 3.0; }
    rawg[i] = vec4f(r, select(0.0, 1.0, free));
  }
  sPeak[li] = max(max(abs(r.x), abs(r.y)), abs(r.z));
  sCnt[li] = cnt;
  sBad[li] = bad;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) { sPeak[li] = max(sPeak[li], sPeak[li + s]); sCnt[li] += sCnt[li + s]; sBad[li] += sBad[li + s]; }
    workgroupBarrier();
  }
  let peak = sPeak[0];
  var q = 0.0;
  if (peak > 0.0) { let u = r / peak; q = dot(u, u); }
  workgroupBarrier();
  sSum[li] = q;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) { sSum[li] += sSum[li + s]; }
    workgroupBarrier();
  }
  if (li == 0u) { partials[wid.x] = vec4f(peak, sSum[0], sCnt[0], sBad[0]); }
}`;
}

// stats layout (f32): 0 rms, 1 1/rms, 2 non-finite count, 3 -, 4..6 previous update scale, 7 -,
// 8..10 log_scale, 11 -, 12..14 new scale exp(log_scale) after the scale head, 15 -
function statsShader() {
  return COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> partials: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> stats: array<f32>;
var<workgroup> sPeak: array<f32, 256>;
var<workgroup> sSum: array<f32, 256>;
var<workgroup> sCnt: array<f32, 256>;
var<workgroup> sBad: array<f32, 256>;
fn combine(p0: f32, s0: f32, p1: f32, s1: f32) -> vec2f {
  let p = max(p0, p1);
  var s = 0.0;
  if (p0 > 0.0) { let k = p0 / p; s += s0 * k * k; }
  if (p1 > 0.0) { let k = p1 / p; s += s1 * k * k; }
  return vec2f(p, s);
}
@compute @workgroup_size(256)
fn main(@builtin(local_invocation_index) li: u32) {
  var acc = vec2f(0.0);
  var cnt = 0.0;
  var bad = 0.0;
  for (var k = li; k < P.nPrep; k += 256u) {
    let q = partials[k];
    acc = combine(acc.x, acc.y, q.x, q.y);
    cnt += q.z; bad += q.w;
  }
  sPeak[li] = acc.x; sSum[li] = acc.y; sCnt[li] = cnt; sBad[li] = bad;
  workgroupBarrier();
  for (var s = 128u; s > 0u; s >>= 1u) {
    if (li < s) {
      let c = combine(sPeak[li], sSum[li], sPeak[li + s], sSum[li + s]);
      sPeak[li] = c.x; sSum[li] = c.y; sCnt[li] += sCnt[li + s]; sBad[li] += sBad[li + s];
    }
    workgroupBarrier();
  }
  if (li == 0u) {
    let peak = sPeak[0];
    let nfree = max(sCnt[0], 1.0);
    let ms = sSum[0] / nfree;
    let rms = max(peak * sqrt(max(ms, TINY)), TINY);
    stats[0] = rms;
    stats[1] = 1.0 / rms;
    stats[2] = sBad[0];
    for (var a = 0u; a < 3u; a++) { stats[4u + a] = max(exp(stats[8u + a]), TINY); }
  }
}`;
}

function gemmHelpers(W, TV) {
  // acc[v] += W_block(q, o) · X[v][4q..4q+3] over q < I4, for the TV vertices of the tile.
  return /* wgsl */ `
const W: u32 = ${W}u;
const TV: u32 = ${TV}u;
const WG: u32 = ${Math.max(32, Math.ceil(W / 32) * 32)}u;
`;
}

function net1Shader(W, TV, pw, eps) {
  const m = pw.matOff, v = pw.vecOff;
  return COMMON + gemmHelpers(W, TV) + /* wgsl */ `
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> rawg: array<vec4f>;
@group(0) @binding(2) var<storage, read> hist: array<vec4f>;
@group(0) @binding(3) var<storage, read> stats: array<f32>;
@group(0) @binding(4) var<storage, read_write> H: array<f32>;
@group(0) @binding(5) var<storage, read_write> Z: array<f32>;
@group(0) @binding(6) var<storage, read> wv: array<vec4f>;
@group(0) @binding(7) var<storage, read> wb: array<f32>;
var<workgroup> feat: array<f32, ${TV * 12}>;
var<workgroup> A: array<f32, ${TV * W}>;
var<workgroup> B: array<f32, ${TV * W}>;
var<workgroup> mu: array<f32, ${TV}>;
var<workgroup> rs: array<f32, ${TV}>;
@compute @workgroup_size(WG)
fn main(@builtin(local_invocation_index) li: u32, @builtin(workgroup_id) wid: vec3u) {
  let tile = wid.x;
  let invRms = stats[1];
  let us = vec3f(stats[4], stats[5], stats[6]);
  for (var t = li; t < TV; t += WG) {
    let gi = tile * TV + t;
    var f = array<f32, 9>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    if (gi < P.n) {
      let rg = rawg[gi];
      let free = rg.w != 0.0;
      let lg = select(vec3f(0.0), hist[2u * gi].xyz, free);
      let lu = select(vec3f(0.0), hist[2u * gi + 1u].xyz, free);
      f[0] = softClip(rg.x * invRms); f[1] = softClip(rg.y * invRms); f[2] = softClip(rg.z * invRms);
      f[3] = softClip(lg.x * invRms); f[4] = softClip(lg.y * invRms); f[5] = softClip(lg.z * invRms);
      f[6] = softClip(lu.x / us.x); f[7] = softClip(lu.y / us.y); f[8] = softClip(lu.z / us.z);
    }
    for (var k = 0u; k < 9u; k++) { feat[t * 12u + k] = f[k]; }
    feat[t * 12u + 9u] = 0.0; feat[t * 12u + 10u] = 0.0; feat[t * 12u + 11u] = 0.0;
  }
  workgroupBarrier();
  let c = li;
  if (c < W) {
    var acc: array<f32, TV>;
    for (var t = 0u; t < TV; t++) { acc[t] = wb[${v["enc0.b"]}u + c]; }
    for (var q = 0u; q < 3u; q++) {
      let w = wv[${m["enc0.w"]}u + q * W + c];
      for (var t = 0u; t < TV; t++) {
        let b = t * 12u + 4u * q;
        acc[t] += w.x * feat[b] + w.y * feat[b + 1u] + w.z * feat[b + 2u] + w.w * feat[b + 3u];
      }
    }
    for (var t = 0u; t < TV; t++) { A[t * W + c] = silu(acc[t]); }
  }
  workgroupBarrier();
  if (c < W) {
    var acc: array<f32, TV>;
    for (var t = 0u; t < TV; t++) { acc[t] = wb[${v["enc2.b"]}u + c]; }
    for (var q = 0u; q < W / 4u; q++) {
      let w = wv[${m["enc2.w"]}u + q * W + c];
      for (var t = 0u; t < TV; t++) {
        let b = t * W + 4u * q;
        acc[t] += w.x * A[b] + w.y * A[b + 1u] + w.z * A[b + 2u] + w.w * A[b + 3u];
      }
    }
    for (var t = 0u; t < TV; t++) {
      B[t * W + c] = acc[t];
      let gi = tile * TV + t;
      if (gi < P.n) { H[gi * W + c] = acc[t]; }
    }
  }
  workgroupBarrier();
  for (var t = li; t < TV; t += WG) {
    var s = 0.0;
    for (var k = 0u; k < W; k++) { s += B[t * W + k]; }
    let mean = s / f32(W);
    var q = 0.0;
    for (var k = 0u; k < W; k++) { let d = B[t * W + k] - mean; q += d * d; }
    mu[t] = mean; rs[t] = 1.0 / sqrt(q / f32(W) + ${eps});
  }
  workgroupBarrier();
  if (c < W) {
    let g = wb[${v["b0.n1.g"]}u + c];
    let b = wb[${v["b0.n1.b"]}u + c];
    for (var t = 0u; t < TV; t++) {
      let gi = tile * TV + t;
      if (gi < P.n) { Z[gi * W + c] = g * (B[t * W + c] - mu[t]) * rs[t] + b; }
    }
  }
}`;
}

function net2Shader(W, TV, pw, eps, block, last) {
  const m = pw.matOff, v = pw.vecOff;
  const pre = `b${block}`;
  const next = `b${block + 1}`;
  const tail = last ? /* wgsl */ `
  // output LayerNorm, per-tile sums for the scale head, direction head
  if (c < W) { for (var t = 0u; t < TV; t++) { B[t * W + c] = out[t]; } }
  workgroupBarrier();
  layerNormStats(li);
  workgroupBarrier();
  if (c < W) {
    let g = wb[${v["out.g"]}u + c];
    let b = wb[${v["out.b"]}u + c];
    var sum = 0.0;
    for (var t = 0u; t < TV; t++) {
      let gi = tile * TV + t;
      var y = 0.0;
      if (gi < P.n) { y = g * (B[t * W + c] - mu[t]) * rs[t] + b; sum += y; }
      A[t * W + c] = y;
    }
    hsum[tile * W + c] = sum;
  }
  workgroupBarrier();
  if (c < W) {
    var acc: array<f32, TV>;
    for (var t = 0u; t < TV; t++) { acc[t] = wb[${v["dir0.b"]}u + c]; }
    for (var q = 0u; q < W / 4u; q++) {
      let w = wv[${m["dir0.w"]}u + q * W + c];
      for (var t = 0u; t < TV; t++) {
        let b = t * W + 4u * q;
        acc[t] += w.x * A[b] + w.y * A[b + 1u] + w.z * A[b + 2u] + w.w * A[b + 3u];
      }
    }
    for (var t = 0u; t < TV; t++) { B[t * W + c] = silu(acc[t]); }
  }
  workgroupBarrier();
  for (var k = li; k < TV * 3u; k += WG) {
    let t = k / 3u;
    let a = k % 3u;
    let gi = tile * TV + t;
    var acc = wb[${v["dir2.b"]}u + a];
    for (var q = 0u; q < W / 4u; q++) {
      let w = wv[${m["dir2.w"]}u + q * 3u + a];
      let b = t * W + 4u * q;
      acc += w.x * B[b] + w.y * B[b + 1u] + w.z * B[b + 2u] + w.w * B[b + 3u];
    }
    if (gi < P.n) { dirRaw[gi * 4u + a] = acc; }
  }` : /* wgsl */ `
  // next block's input h and its LayerNorm1 z
  if (c < W) {
    for (var t = 0u; t < TV; t++) {
      B[t * W + c] = out[t];
      let gi = tile * TV + t;
      if (gi < P.n) { H[gi * W + c] = out[t]; }
    }
  }
  workgroupBarrier();
  layerNormStats(li);
  workgroupBarrier();
  if (c < W) {
    let g = wb[${v[`${next}.n1.g`] ?? 0}u + c];
    let b = wb[${v[`${next}.n1.b`] ?? 0}u + c];
    for (var t = 0u; t < TV; t++) {
      let gi = tile * TV + t;
      if (gi < P.n) { Zout[gi * W + c] = g * (B[t * W + c] - mu[t]) * rs[t] + b; }
    }
  }`;
  const bindings = last ? /* wgsl */ `
@group(0) @binding(4) var<storage, read> H: array<f32>;
@group(0) @binding(7) var<storage, read_write> hsum: array<f32>;
@group(0) @binding(8) var<storage, read_write> dirRaw: array<f32>;` : /* wgsl */ `
@group(0) @binding(4) var<storage, read_write> H: array<f32>;
@group(0) @binding(7) var<storage, read_write> Zout: array<f32>;`;
  return COMMON + gemmHelpers(W, TV) + /* wgsl */ `
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> graph: array<u32>;
@group(0) @binding(2) var<storage, read> Zin: array<f32>;
@group(0) @binding(5) var<storage, read> wv: array<vec4f>;
@group(0) @binding(6) var<storage, read> wb: array<f32>;
${bindings}
var<workgroup> A: array<f32, ${TV * W}>;
var<workgroup> B: array<f32, ${TV * W}>;
var<workgroup> mu: array<f32, ${TV}>;
var<workgroup> rs: array<f32, ${TV}>;
fn layerNormStats(li: u32) {
  for (var t = li; t < TV; t += WG) {
    var s = 0.0;
    for (var k = 0u; k < W; k++) { s += B[t * W + k]; }
    let mean = s / f32(W);
    var q = 0.0;
    for (var k = 0u; k < W; k++) { let d = B[t * W + k] - mean; q += d * d; }
    mu[t] = mean; rs[t] = 1.0 / sqrt(q / f32(W) + ${eps});
  }
}
@compute @workgroup_size(WG)
fn main(@builtin(local_invocation_index) li: u32, @builtin(workgroup_id) wid: vec3u) {
  let tile = wid.x;
  let c = li;
  let n = P.n;
  // 1-ring mean of z (row r of the CSR lives at graph[r], cols at graph[n + 1 + j])
  if (c < W) {
    for (var t = 0u; t < TV; t++) {
      let gi = tile * TV + t;
      var s = 0.0;
      if (gi < n) {
        let j0 = graph[gi];
        let j1 = graph[gi + 1u];
        for (var j = j0; j < j1; j++) { s += Zin[graph[n + 1u + j] * W + c]; }
        s = s / f32(j1 - j0);
      }
      A[t * W + c] = s;
    }
  }
  workgroupBarrier();
  var r: array<f32, TV>;
  if (c < W) {
    for (var t = 0u; t < TV; t++) {
      let gi = tile * TV + t;
      var h = 0.0;
      if (gi < n) { h = H[gi * W + c]; }
      r[t] = h + wb[${v[`${pre}.proj.b`]}u + c];
    }
    for (var q = 0u; q < W / 4u; q++) {
      let w = wv[${m[`${pre}.proj.w`]}u + q * W + c];
      for (var t = 0u; t < TV; t++) {
        let b = t * W + 4u * q;
        r[t] += w.x * A[b] + w.y * A[b + 1u] + w.z * A[b + 2u] + w.w * A[b + 3u];
      }
    }
    for (var t = 0u; t < TV; t++) { B[t * W + c] = r[t]; }
  }
  workgroupBarrier();
  layerNormStats(li);
  workgroupBarrier();
  if (c < W) {
    let g = wb[${v[`${pre}.n2.g`]}u + c];
    let b = wb[${v[`${pre}.n2.b`]}u + c];
    for (var t = 0u; t < TV; t++) { A[t * W + c] = g * (B[t * W + c] - mu[t]) * rs[t] + b; }
  }
  workgroupBarrier();
  var out: array<f32, TV>;
  for (var t = 0u; t < TV; t++) { out[t] = 0.0; }
  if (c < W) { for (var t = 0u; t < TV; t++) { out[t] = r[t] + wb[${v[`${pre}.mlp2.b`]}u + c]; } }
  for (var chunk = 0u; chunk < 4u; chunk++) {
    if (c < W) {
      let o = chunk * W + c;
      var acc: array<f32, TV>;
      for (var t = 0u; t < TV; t++) { acc[t] = wb[${v[`${pre}.mlp0.b`]}u + o]; }
      for (var q = 0u; q < W / 4u; q++) {
        let w = wv[${m[`${pre}.mlp0.w`]}u + q * 4u * W + o];
        for (var t = 0u; t < TV; t++) {
          let b = t * W + 4u * q;
          acc[t] += w.x * A[b] + w.y * A[b + 1u] + w.z * A[b + 2u] + w.w * A[b + 3u];
        }
      }
      for (var t = 0u; t < TV; t++) { B[t * W + c] = gelu(acc[t]); }
    }
    workgroupBarrier();
    if (c < W) {
      for (var q = 0u; q < W / 4u; q++) {
        let w = wv[${m[`${pre}.mlp2.w`]}u + (chunk * (W / 4u) + q) * W + c];
        for (var t = 0u; t < TV; t++) {
          let b = t * W + 4u * q;
          out[t] += w.x * B[b] + w.y * B[b + 1u] + w.z * B[b + 2u] + w.w * B[b + 3u];
        }
      }
    }
    workgroupBarrier();
  }
${tail}
}`;
}

function scaleShader(W, pw) {
  const m = pw.matOff, v = pw.vecOff;
  return COMMON + /* wgsl */ `
const W: u32 = ${W}u;
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> hsum: array<f32>;
@group(0) @binding(2) var<storage, read> wv: array<vec4f>;
@group(0) @binding(3) var<storage, read> wb: array<f32>;
@group(0) @binding(4) var<storage, read_write> stats: array<f32>;
var<workgroup> A: array<f32, ${W}>;
var<workgroup> B: array<f32, ${W}>;
@compute @workgroup_size(${Math.max(32, Math.ceil(W / 32) * 32)})
fn main(@builtin(local_invocation_index) c: u32) {
  if (c < W) {
    var s = 0.0;
    for (var t = 0u; t < P.nTiles; t++) { s += hsum[t * W + c]; }
    A[c] = s / f32(P.n);
  }
  workgroupBarrier();
  if (c < W) {
    var acc = wb[${v["scale0.b"]}u + c];
    for (var q = 0u; q < W / 4u; q++) {
      let w = wv[${m["scale0.w"]}u + q * W + c];
      acc += w.x * A[4u * q] + w.y * A[4u * q + 1u] + w.z * A[4u * q + 2u] + w.w * A[4u * q + 3u];
    }
    B[c] = silu(acc);
  }
  workgroupBarrier();
  if (c < 3u) {
    var acc = wb[${v["scale2.b"]}u + c];
    for (var q = 0u; q < W / 4u; q++) {
      let w = wv[${m["scale2.w"]}u + q * 3u + c];
      acc += w.x * B[4u * q] + w.y * B[4u * q + 1u] + w.z * B[4u * q + 2u] + w.w * B[4u * q + 3u];
    }
    if (P.gTol > 0.0 && (stats[0] < P.gTol || stats[2] > 0.0)) {
      stats[12u + c] = 0.0;
    } else {
      let ls = min(stats[8u + c] + 2.0 * tanhs(0.5 * acc) - 1.0, P.maxLogScale);
      stats[8u + c] = ls;
      stats[12u + c] = exp(ls);
    }
  }
}`;
}

function updateShader() {
  return COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> dirRaw: array<vec4f>;
@group(0) @binding(2) var<storage, read> stats: array<f32>;
@group(0) @binding(3) var<storage, read> rawg: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> hist: array<vec4f>;
@group(0) @binding(5) var<storage, read> trunc: array<f32>;
@group(0) @binding(6) var<storage, read_write> upd: array<vec4f>;
@group(0) @binding(7) var<storage, read_write> x: array<vec4f>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= P.n) { return; }
  let d = dirRaw[i].xyz;
  let sc = vec3f(stats[12], stats[13], stats[14]);
  let u = sc * vec3f(tanhs(d.x), tanhs(d.y), tanhs(d.z));
  let rg = rawg[i];
  let applied = select(vec3f(0.0), u * trunc[i], rg.w != 0.0);
  upd[i] = vec4f(fromNet(u, P.frameYUp), 0.0);
  hist[2u * i] = vec4f(rg.xyz, 0.0);
  hist[2u * i + 1u] = vec4f(applied, 0.0);
  let p = x[i];
  x[i] = vec4f(p.xyz + fromNet(applied, P.frameYUp), p.w);
}`;
}

// The update split in two for cloth-cloth contact (self-gpu.mjs): propose writes the world-frame update, DAT writes
// the displacement each vertex actually takes (`applied`) between them, apply records it as history and moves x.
function proposeShader() {
  return COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> dirRaw: array<vec4f>;
@group(0) @binding(2) var<storage, read> stats: array<f32>;
@group(0) @binding(3) var<storage, read> rawg: array<vec4f>;
@group(0) @binding(4) var<storage, read_write> upd: array<vec4f>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= P.n) { return; }
  let d = dirRaw[i].xyz;
  let sc = vec3f(stats[12], stats[13], stats[14]);
  let u = sc * vec3f(tanhs(d.x), tanhs(d.y), tanhs(d.z));
  // a pinned vertex proposes nothing, so contact truncation never waits on it
  upd[i] = vec4f(select(vec3f(0.0), fromNet(u, P.frameYUp), rawg[i].w != 0.0), 0.0);
}`;
}

function applyShader() {
  return COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> rawg: array<vec4f>;
@group(0) @binding(2) var<storage, read_write> hist: array<vec4f>;
@group(0) @binding(4) var<storage, read> displacement: array<vec4f>;
@group(0) @binding(5) var<storage, read_write> x: array<vec4f>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= P.n) { return; }
  let rg = rawg[i];
  let applied = displacement[i].xyz;
  hist[2u * i] = vec4f(rg.xyz, 0.0);
  hist[2u * i + 1u] = vec4f(toNet(applied, P.frameYUp), 0.0);
  let p = x[i];
  x[i] = vec4f(p.xyz + applied, p.w);
}`;
}

/**
 * NeDO on one mesh. Buffers that the physics shares (`grad` in, `x` updated in place, `trunc` from DAT) can be
 * supplied; otherwise they are created and written with the `write*` helpers (tests).
 */
export class NedoNet {
  /**
   * @param {GPUDevice} device
   * @param {{W:number, D:number, params:Float32Array, eps?:number, initialScale?:number, n:number,
   *          graph:{rowPtr:Uint32Array, cols:Uint32Array}, frame?:"yup"|"identity", tileVertices?:number,
   *          buffers?:{grad?:GPUBuffer, x?:GPUBuffer, trunc?:GPUBuffer, free?:GPUBuffer, applied?:GPUBuffer},
   *          split?:boolean}} o
   *   split: the update in two passes, propose (into `upd`) and `encodeApply` (x += buffers.applied), so the owner
   *   can decide in between what each vertex actually takes (cloth-cloth contact, self-gpu.mjs)
   */
  constructor(device, o) {
    this.device = device;
    const W = (this.W = o.W);
    const D = (this.D = o.D);
    const n = (this.n = o.n);
    const TV = (this.TV = o.tileVertices ?? 16);
    if (W % 4 !== 0) throw new Error("NeDO width must be a multiple of 4");
    device.pushErrorScope("validation");
    this.eps = o.eps ?? 1e-5;
    this.initialScale = o.initialScale ?? 1e-4;
    this.nTiles = Math.ceil(n / TV);
    this.nPrep = Math.ceil(n / 256);
    const pw = packWeights(o.params, W, D);
    const S = GPUBufferUsage.STORAGE, CD = GPUBufferUsage.COPY_DST, CS = GPUBufferUsage.COPY_SRC;
    const buf = (size, usage = S | CD | CS) => device.createBuffer({ size: Math.max(16, Math.ceil(size / 16) * 16), usage });
    const own = [];
    const mk = (size) => { const b = buf(size); own.push(b); return b; };
    this.params = device.createBuffer({ size: 32, usage: GPUBufferUsage.UNIFORM | CD });
    const pb = new ArrayBuffer(32);
    new Uint32Array(pb, 0, 4).set([n, this.nTiles, o.frame === "yup" ? 1 : 0, this.nPrep]);
    new Float32Array(pb, 16, 4).set([o.gTol ?? 0.0, o.maxLogScale ?? 1e9, 0.0, 0.0]);
    device.queue.writeBuffer(this.params, 0, pb);
    this.grad = o.buffers?.grad ?? mk(n * 16);
    this.x = o.buffers?.x ?? mk(n * 16);
    this.trunc = o.buffers?.trunc ?? mk(n * 4);
    this.free = o.buffers?.free ?? mk(n * 4);
    if (!o.buffers?.trunc) device.queue.writeBuffer(this.trunc, 0, new Float32Array(n).fill(1));
    if (!o.buffers?.free) device.queue.writeBuffer(this.free, 0, new Uint32Array(n).fill(1));
    this.rawg = mk(n * 16);
    this.hist = mk(n * 32);
    this.partials = mk(this.nPrep * 16);
    this.stats = mk(64);
    this.H = mk(n * W * 4);
    this.Z = [mk(n * W * 4), mk(n * W * 4)];
    this.hsum = mk(this.nTiles * W * 4);
    this.dirRaw = mk(n * 16);
    this.upd = mk(n * 16);
    this.wv = mk(pw.wv.byteLength);
    this.wb = mk(pw.wb.byteLength);
    device.queue.writeBuffer(this.wv, 0, pw.wv);
    device.queue.writeBuffer(this.wb, 0, pw.wb);
    const graphData = new Uint32Array(n + 1 + o.graph.cols.length);
    graphData.set(o.graph.rowPtr, 0);
    graphData.set(o.graph.cols, n + 1);
    this.graph = mk(graphData.byteLength);
    device.queue.writeBuffer(this.graph, 0, graphData);
    this.owned = own;
    this.resetHistory();

    const pipe = (code, label) => device.createComputePipeline({
      label, layout: "auto", compute: { module: device.createShaderModule({ code, label }), entryPoint: "main" },
    });
    const group = (pipeline, entries) => device.createBindGroup({
      layout: pipeline.getBindGroupLayout(0),
      entries: entries.map(([binding, buffer]) => ({ binding, resource: { buffer } })),
    });
    const prep = pipe(prepShader(), "nedo-prep");
    const stats = pipe(statsShader(), "nedo-stats");
    const net1 = pipe(net1Shader(W, TV, pw, this.eps), "nedo-net1");
    const scale = pipe(scaleShader(W, pw), "nedo-scale");
    const update = o.split ? null : pipe(updateShader(), "nedo-update");
    this.passes = [
      { p: prep, g: group(prep, [[0, this.params], [1, this.grad], [2, this.free], [3, this.rawg], [4, this.partials]]), n: this.nPrep },
      { p: stats, g: group(stats, [[0, this.params], [1, this.partials], [2, this.stats]]), n: 1 },
      { p: net1, g: group(net1, [[0, this.params], [1, this.rawg], [2, this.hist], [3, this.stats], [4, this.H], [5, this.Z[0]], [6, this.wv], [7, this.wb]]), n: this.nTiles },
    ];
    for (let b = 0; b < D; b++) {
      const last = b === D - 1;
      const p = pipe(net2Shader(W, TV, pw, this.eps, b, last), `nedo-net2-b${b}`);
      const zin = this.Z[b % 2];
      const entries = [[0, this.params], [1, this.graph], [2, zin], [4, this.H], [5, this.wv], [6, this.wb]];
      if (last) entries.push([7, this.hsum], [8, this.dirRaw]); else entries.push([7, this.Z[(b + 1) % 2]]);
      this.passes.push({ p, g: group(p, entries), n: this.nTiles });
    }
    this.passes.push({ p: scale, g: group(scale, [[0, this.params], [1, this.hsum], [2, this.wv], [3, this.wb], [4, this.stats]]), n: 1 });
    if (o.split) {
      // propose here; the owner works out what each vertex takes (buffers.applied), then encodeApply
      if (!o.buffers?.applied) throw new Error("a split NeDO update needs buffers.applied");
      const propose = pipe(proposeShader(), "nedo-propose"), apply = pipe(applyShader(), "nedo-apply");
      this.passes.push({ p: propose, g: group(propose, [[0, this.params], [1, this.dirRaw], [2, this.stats], [3, this.rawg], [4, this.upd]]), n: this.nPrep });
      this.applyPasses = [{ p: apply, g: group(apply, [[0, this.params], [1, this.rawg], [2, this.hist], [4, o.buffers.applied], [5, this.x]]), n: this.nPrep }];
    } else {
      this.passes.push({ p: update, g: group(update, [[0, this.params], [1, this.dirRaw], [2, this.stats], [3, this.rawg], [4, this.hist], [5, this.trunc], [6, this.upd], [7, this.x]]), n: this.nPrep });
    }
    /** Resolves when every shader and pipeline compiled; rejects with the first validation error. */
    this.ready = device.popErrorScope().then(e => { if (e) throw new Error(`NeDO GPU setup: ${e.message}`); });
  }

  /** Zero the history and set log_scale = ln(initial_scale) (a fresh solve, as NedoHistory::zeros). */
  resetHistory() {
    this.device.queue.writeBuffer(this.hist, 0, new Float32Array(this.n * 8));
    const s = new Float32Array(16);
    const ls = Math.log(this.initialScale);
    s[8] = s[9] = s[10] = ls;
    this.device.queue.writeBuffer(this.stats, 0, s);
  }

  /** Record the passes of one NeDO iteration into an open compute pass. */
  encodeInto(pass) {
    for (const { p, g, n } of this.passes) {
      pass.setPipeline(p);
      pass.setBindGroup(0, g);
      pass.dispatchWorkgroups(n);
    }
  }

  /** With `split`: apply the displacement the owner decided (buffers.applied), after its truncation passes. */
  encodeApply(pass) {
    for (const { p, g, n } of this.applyPasses ?? []) {
      pass.setPipeline(p);
      pass.setBindGroup(0, g);
      pass.dispatchWorkgroups(n);
    }
  }

  /** One iteration as its own command buffer (tests and benchmarks). */
  step() {
    const enc = this.device.createCommandEncoder();
    const pass = enc.beginComputePass();
    this.encodeInto(pass);
    pass.end();
    this.device.queue.submit([enc.finish()]);
  }

  writeGradient(g3) { this.device.queue.writeBuffer(this.grad, 0, pad4(g3)); }
  writePositions(x3) { this.device.queue.writeBuffer(this.x, 0, pad4(x3)); }
  writeFree(flags) { this.device.queue.writeBuffer(this.free, 0, Uint32Array.from(flags, f => (f ? 1 : 0))); }
  writeTrunc(t) { this.device.queue.writeBuffer(this.trunc, 0, Float32Array.from(t)); }

  /** Read back the raw update (world frame), log_scale and stats. */
  async read() {
    const [upd, stats] = await Promise.all([readBuffer(this.device, this.upd, this.n * 16), readBuffer(this.device, this.stats, 64)]);
    const u = new Float32Array(upd);
    const s = new Float32Array(stats);
    const update = new Float32Array(this.n * 3);
    for (let i = 0; i < this.n; i++) for (let a = 0; a < 3; a++) update[3 * i + a] = u[4 * i + a];
    return { update, logScale: [s[8], s[9], s[10]], rms: s[0], nonFinite: s[2] };
  }

  destroy() { for (const b of this.owned) b.destroy(); this.params.destroy(); }
}

export function pad4(a3) {
  const n = a3.length / 3;
  const out = new Float32Array(n * 4);
  for (let i = 0; i < n; i++) { out[4 * i] = a3[3 * i]; out[4 * i + 1] = a3[3 * i + 1]; out[4 * i + 2] = a3[3 * i + 2]; }
  return out;
}

export async function readBuffer(device, src, size) {
  const dst = device.createBuffer({ size, usage: GPUBufferUsage.MAP_READ | GPUBufferUsage.COPY_DST });
  const enc = device.createCommandEncoder();
  enc.copyBufferToBuffer(src, 0, dst, 0, size);
  device.queue.submit([enc.finish()]);
  await dst.mapAsync(GPUMapMode.READ);
  const copy = dst.getMappedRange().slice(0);
  dst.unmap();
  dst.destroy();
  return copy;
}
