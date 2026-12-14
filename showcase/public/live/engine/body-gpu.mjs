// The posed body on the GPU: linear blend skinning of the collision surface each frame, a uniform grid of its
// triangles, and per-substep contact planes for every cloth vertex (closest point on the body, outward normal,
// the body's motion there), consumed by cloth-gpu.mjs.
//
// Skinning follows ftx-body (kinematics.rs linear_blend_skinning): v = Σ w_k · M_k · v_rest with the bone
// transforms M_k = pose_k ∘ rest_k⁻¹ computed on the CPU by rig.mjs. Normals are the rest vertex normals turned by
// the blended rotation (smoothN, for the inside/outside sign near edges and vertices). The bake's derived-vertex pass
// (rig.mjs applyDerived: trunk-cut points and cap centres rebuilt from other rows) is not applied here: those few
// vertices are plainly skinned, at most 2 mm from the CPU surface on the baked forms (the bolero form's trunk cut in
// "bend and turn"), far below any live garment.
// Within one frame the body moves along the straight line from its frame-start to its frame-end positions; substep
// s of S sees it at (s+1)/S of the way, as the production session moves a body between two poses.
//
// The grid is rebuilt every frame from the union of each triangle's start and end boxes, grown by the query
// radius: count (u32 atomics), exclusive scan (one workgroup), fill. A cloth vertex looks only in its own cell.
// Atomic writes may permute a cell. Break equal-distance ties by triangle index.

const SKIN = /* wgsl */ `
struct BodyCounts { nv: u32, nt: u32, nb: u32, k: u32 };
@group(0) @binding(0) var<uniform> B: BodyCounts;
@group(0) @binding(1) var<storage, read> rest: array<vec4f>;      // rest position xyz | rest normal in next slot
@group(0) @binding(2) var<storage, read> bones: array<u32>;       // nv * k
@group(0) @binding(3) var<storage, read> weights: array<f32>;     // nv * k
@group(0) @binding(4) var<storage, read> mats: array<vec4f>;      // 3 rows (3x4) per bone
@group(0) @binding(5) var<storage, read_write> body: array<vec4f>; // [start pos | end pos | start nrm | end nrm]
@group(0) @binding(6) var<uniform> first: vec4u;                    // x = 1 on the first frame (start = end)
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= B.nv) { return; }
  var r0 = vec4f(0.0); var r1 = vec4f(0.0); var r2 = vec4f(0.0);
  for (var s = 0u; s < B.k; s++) {
    let w = weights[i * B.k + s];
    if (w == 0.0) { continue; }
    let b = bones[i * B.k + s];
    r0 += w * mats[3u * b]; r1 += w * mats[3u * b + 1u]; r2 += w * mats[3u * b + 2u];
  }
  let p = vec4f(rest[2u * i].xyz, 1.0);
  let n = vec4f(rest[2u * i + 1u].xyz, 0.0);
  let pos = vec4f(dot(r0, p), dot(r1, p), dot(r2, p), 1.0);
  let rn = vec3f(dot(r0, n), dot(r1, n), dot(r2, n));
  let rnl = length(rn);
  let nrm = vec4f(select(vec3f(0.0, 0.0, 1.0), rn / rnl, rnl > 1e-12), 0.0);
  let nv = B.nv;
  // the frame's start is the previous frame's end (each thread moves only its own vertex)
  if (first.x == 1u) { body[i] = pos; body[2u * nv + i] = nrm; }
  else { body[i] = body[nv + i]; body[2u * nv + i] = body[3u * nv + i]; }
  body[nv + i] = pos;
  body[3u * nv + i] = nrm;
}`;

const GRID_COMMON = /* wgsl */ `
struct Grid { origin: vec4f, dims: vec4u, info: vec4f };   // origin.xyz, cell size in origin.w; dims.xyz, capacity in dims.w; info.x = margin
struct BodyCounts { nv: u32, nt: u32, nb: u32, k: u32 };
// A bent torso plus outstretched hands can leave the rest grid. Share the
// outer bins for those addresses. All distance tests use the real positions.
fn cellOf(p: vec3f, G: Grid) -> vec3i {
  return clamp(vec3i(floor((p - G.origin.xyz) / G.origin.w)), vec3i(0), vec3i(G.dims.xyz) - vec3i(1));
}
fn cellIndex(c: vec3i, G: Grid) -> u32 { return (u32(c.z) * G.dims.y + u32(c.y)) * G.dims.x + u32(c.x); }
`;

const GRID_CLEAR = GRID_COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> G: Grid;
@group(0) @binding(1) var<storage, read_write> counts: array<atomic<u32>>;
@group(0) @binding(2) var<storage, read_write> cursor: array<atomic<u32>>;
@compute @workgroup_size(256)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let n = G.dims.x * G.dims.y * G.dims.z;
  if (gid.x < n) { atomicStore(&counts[gid.x], 0u); atomicStore(&cursor[gid.x], 0u); }
}`;

const TRI_BOX = /* wgsl */ `
fn triBox(t: u32) -> array<vec3f, 2> {
  let v = vec3u(tris[3u * t], tris[3u * t + 1u], tris[3u * t + 2u]);
  let n = BC.nv;
  let a0 = body[v.x].xyz; let b0 = body[v.y].xyz; let c0 = body[v.z].xyz;
  let a1 = body[n + v.x].xyz; let b1 = body[n + v.y].xyz; let c1 = body[n + v.z].xyz;
  let lo = min(min(min(a0, b0), min(c0, a1)), min(b1, c1)) - vec3f(G.info.x);
  let hi = max(max(max(a0, b0), max(c0, a1)), max(b1, c1)) + vec3f(G.info.x);
  return array<vec3f, 2>(lo, hi);
}`;

const GRID_COUNT = GRID_COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> G: Grid;
@group(0) @binding(1) var<uniform> BC: BodyCounts;
@group(0) @binding(2) var<storage, read> tris: array<u32>;
@group(0) @binding(3) var<storage, read> body: array<vec4f>;      // [start pos | end pos | start nrm | end nrm]
@group(0) @binding(5) var<storage, read_write> counts: array<atomic<u32>>;
${TRI_BOX}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let t = gid.x;
  if (t >= BC.nt) { return; }
  let box = triBox(t);
  let c0 = cellOf(box[0], G);
  let c1 = cellOf(box[1], G);
  for (var z = c0.z; z <= c1.z; z++) { for (var y = c0.y; y <= c1.y; y++) { for (var x = c0.x; x <= c1.x; x++) {
    atomicAdd(&counts[cellIndex(vec3i(x, y, z), G)], 1u);
  } } }
}`;

const GRID_SCAN = GRID_COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> G: Grid;
@group(0) @binding(1) var<storage, read> counts: array<u32>;
@group(0) @binding(2) var<storage, read_write> offsets: array<u32>;   // n + 1
@group(0) @binding(3) var<storage, read_write> dropped: array<u32>;
var<workgroup> partial: array<u32, 256>;
@compute @workgroup_size(256)
fn main(@builtin(local_invocation_index) li: u32) {
  let n = G.dims.x * G.dims.y * G.dims.z;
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
    offsets[n] = run;
    // A later smaller sweep cannot undo a step taken without these triangles.
    if (run > G.dims.w) { dropped[0] = run - G.dims.w; }
  }
  workgroupBarrier();
  var run = partial[li];
  for (var i = a; i < b; i++) { offsets[i] = run; run += counts[i]; }
}`;

const GRID_FILL = GRID_COMMON + /* wgsl */ `
@group(0) @binding(0) var<uniform> G: Grid;
@group(0) @binding(1) var<uniform> BC: BodyCounts;
@group(0) @binding(2) var<storage, read> tris: array<u32>;
@group(0) @binding(3) var<storage, read> body: array<vec4f>;
@group(0) @binding(5) var<storage, read> offsets: array<u32>;
@group(0) @binding(6) var<storage, read_write> cursor: array<atomic<u32>>;
@group(0) @binding(7) var<storage, read_write> entries: array<u32>;
${TRI_BOX}
@compute @workgroup_size(64)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let t = gid.x;
  if (t >= BC.nt) { return; }
  let box = triBox(t);
  let c0 = cellOf(box[0], G);
  let c1 = cellOf(box[1], G);
  for (var z = c0.z; z <= c1.z; z++) { for (var y = c0.y; y <= c1.y; y++) { for (var x = c0.x; x <= c1.x; x++) {
    let cell = cellIndex(vec3i(x, y, z), G);
    let slot = offsets[cell] + atomicAdd(&cursor[cell], 1u);
    if (slot < G.dims.w) { entries[slot] = t; }
  } } }
}`;

// Per cloth vertex, at the start of a substep: closest point on the body at the substep's end, sign from the posed
// face or the blended corner normals at its boundary. On a miss, re-evaluate the last face at the new pose
// so a deep penetration still gets an outward push without extrapolating last substep's motion.
const CONTACT = GRID_COMMON + /* wgsl */ `
struct Phys { a: vec4f, b: vec4f, c: vec4f, d: vec4f };
struct Sub { alpha0: f32, alpha1: f32, nCloth: u32, nEdges: u32, edgeList: u32, pad0: u32, pad1: u32, pad2: u32 };
@group(0) @binding(0) var<uniform> G: Grid;
@group(0) @binding(1) var<uniform> P: Phys;
@group(0) @binding(2) var<uniform> S: Sub;
@group(0) @binding(3) var<storage, read> tris: array<u32>;
@group(0) @binding(4) var<storage, read> body: array<vec4f>;      // [start pos | end pos | start nrm | end nrm], nv each
@group(0) @binding(5) var<storage, read> grid: array<u32>;        // offsets (cells + 1) then entries
@group(0) @binding(6) var<storage, read> xPrev: array<vec4f>;
@group(0) @binding(7) var<storage, read_write> contact: array<vec4f>;
@group(0) @binding(8) var<uniform> BC: BodyCounts;
@group(0) @binding(9) var<storage, read> clothInc: array<u32>;    // the cloth's inc buffer: edge endpoints at S.edgeList
fn bodyAt(v: u32, a: f32) -> vec3f { return mix(body[v].xyz, body[BC.nv + v].xyz, a); }
fn nrmAt(v: u32, a: f32) -> vec3f { return mix(body[2u * BC.nv + v].xyz, body[3u * BC.nv + v].xyz, a); }
// Closest point on triangle (a, b, c) to p: barycentric weights (Ericson, Real-Time Collision Detection 5.1.5).
fn closestBary(p: vec3f, a: vec3f, b: vec3f, c: vec3f) -> vec3f {
  let ab = b - a; let ac = c - a; let ap = p - a;
  let d1 = dot(ab, ap); let d2 = dot(ac, ap);
  if (d1 <= 0.0 && d2 <= 0.0) { return vec3f(1.0, 0.0, 0.0); }
  let bp = p - b; let d3 = dot(ab, bp); let d4 = dot(ac, bp);
  if (d3 >= 0.0 && d4 <= d3) { return vec3f(0.0, 1.0, 0.0); }
  let vc = d1 * d4 - d3 * d2;
  if (vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0) { let v = d1 / (d1 - d3); return vec3f(1.0 - v, v, 0.0); }
  let cp = p - c; let d5 = dot(ab, cp); let d6 = dot(ac, cp);
  if (d6 >= 0.0 && d5 <= d6) { return vec3f(0.0, 0.0, 1.0); }
  let vb = d5 * d2 - d1 * d6;
  if (vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0) { let w = d2 / (d2 - d6); return vec3f(1.0 - w, 0.0, w); }
  let va = d3 * d6 - d5 * d4;
  if (va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0) { let w = (d4 - d3) / ((d4 - d3) + (d5 - d6)); return vec3f(0.0, 1.0 - w, w); }
  let denom = 1.0 / (va + vb + vc);
  let v = vb * denom; let w = vc * denom;
  return vec3f(1.0 - v - w, v, w);
}
fn clearContact(i: u32) {
  contact[3u * i] = vec4f(0.0);
  contact[3u * i + 1u] = vec4f(0.0, 0.0, 1.0, 0.0);
  contact[3u * i + 2u] = vec4f(0.0);
}
@compute @workgroup_size(128)
fn main(@builtin(global_invocation_id) gid: vec3u) {
  let i = gid.x;
  if (i >= S.nCloth + S.nEdges) { return; }
  // points 0..nCloth are cloth vertices; then each cloth edge's midpoint
  var p: vec3f;
  if (i < S.nCloth) { p = xPrev[i].xyz; }
  else {
    let e = i - S.nCloth;
    p = 0.5 * (xPrev[clothInc[S.edgeList + 2u * e]].xyz + xPrev[clothInc[S.edgeList + 2u * e + 1u]].xyz);
  }
  let cell = cellOf(p, G);
  // Opposite ends of a shared outer bin may be arbitrarily far apart.
  let border = any(cell == vec3i(0)) || any(cell == vec3i(G.dims.xyz) - vec3i(1));
  var best = select(1e30, G.info.x, border);
  var bestBary = vec3f(0.0);
  var bestTri = 0xffffffffu;
  let nCells = G.dims.x * G.dims.y * G.dims.z;
  let ci = cellIndex(cell, G);
  let j0 = grid[ci];
  let j1 = min(grid[ci + 1u], G.dims.w);
  for (var j = j0; j < j1; j++) {
    let t = grid[nCells + 1u + j];
    let a = bodyAt(tris[3u * t], S.alpha1); let b = bodyAt(tris[3u * t + 1u], S.alpha1); let c = bodyAt(tris[3u * t + 2u], S.alpha1);
    let w = closestBary(p, a, b, c);
    let q = w.x * a + w.y * b + w.z * c;
    let d = length(p - q);
    if (d < best || (d == best && t < bestTri)) { best = d; bestBary = w; bestTri = t; }
  }
  let recovering = bestTri == 0xffffffffu;
  if (recovering) {
    // motion.w holds a one-based face index (zero on reset or analytic contact).
    let last = u32(contact[3u * i + 2u].w);
    if (last == 0u || last > BC.nt) { clearContact(i); return; }
    bestTri = last - 1u;
  }
  let va = tris[3u * bestTri]; let vb = tris[3u * bestTri + 1u]; let vc = tris[3u * bestTri + 2u];
  let a1 = bodyAt(va, S.alpha1); let b1 = bodyAt(vb, S.alpha1); let c1 = bodyAt(vc, S.alpha1);
  if (recovering) { bestBary = closestBary(p, a1, b1, c1); }
  let q1 = bestBary.x * a1 + bestBary.y * b1 + bestBary.z * c1;
  let q0 = bestBary.x * bodyAt(va, S.alpha0) + bestBary.y * bodyAt(vb, S.alpha0) + bestBary.z * bodyAt(vc, S.alpha0);
  var outward = cross(b1 - a1, c1 - a1);
  if (any(bestBary <= vec3f(0.0)) || dot(outward, outward) <= 1e-24) {
    outward = bestBary.x * nrmAt(va, S.alpha1) + bestBary.y * nrmAt(vb, S.alpha1) + bestBary.z * nrmAt(vc, S.alpha1);
  }
  let len = length(outward);
  let rel = p - q1;
  let dist = length(rel);
  var nrm = select(vec3f(0.0, 0.0, 1.0), outward / len, len > 1e-12);
  var signedD = dot(rel, nrm);
  if (recovering) {
    // A sample sliding past a limb must not stay pinned to its tangent plane.
    let lateral = rel - signedD * nrm;
    if (signedD >= 0.0 || dot(lateral, lateral) > G.info.x * G.info.x) { clearContact(i); return; }
  }
  if (dist > 1e-6) {
    let s = select(-1.0, 1.0, signedD >= 0.0);
    nrm = s * rel / dist;
    signedD = s * dist;
  }
  // The normal penalty acts on the end plane. Freeze Coulomb's load at
  // the start of the substep, along that plane's normal. Comparing the
  // old cloth with q1 would add k times the arm's travel to the load.
  let startD = signedD + dot(nrm, q1 - q0);
  let lam = P.a.w * max(0.0, P.a.z - startD);
  contact[3u * i] = vec4f(q1, 1.0);
  contact[3u * i + 1u] = vec4f(nrm, lam);
  contact[3u * i + 2u] = vec4f(q1 - q0, f32(bestTri + 1u));
}`;

/** Corner-angle weighted contact normals. A long thin neighbour can dominate an
 * area-weighted normal and reverse the sign of the gap at a convex corner. */
export function vertexNormals(pos, tris) {
  const n = pos.length / 3, out = new Float32Array(3 * n);
  for (let t = 0; t < tris.length; t += 3) {
    const [a, b, c] = [tris[t], tris[t + 1], tris[t + 2]];
    const ux = pos[3 * b] - pos[3 * a], uy = pos[3 * b + 1] - pos[3 * a + 1], uz = pos[3 * b + 2] - pos[3 * a + 2];
    const vx = pos[3 * c] - pos[3 * a], vy = pos[3 * c + 1] - pos[3 * a + 1], vz = pos[3 * c + 2] - pos[3 * a + 2];
    const nx = uy * vz - uz * vy, ny = uz * vx - ux * vz, nz = ux * vy - uy * vx;
    const area2 = Math.hypot(nx, ny, nz);
    if (area2 === 0) continue;
    const uv = ux * vx + uy * vy + uz * vz;
    const add = (i, dot) => {
      const weight = Math.atan2(area2, dot) / area2;
      out[3 * i] += nx * weight;
      out[3 * i + 1] += ny * weight;
      out[3 * i + 2] += nz * weight;
    };
    add(a, uv);
    add(b, ux * ux + uy * uy + uz * uz - uv);
    add(c, vx * vx + vy * vy + vz * vz - uv);
  }
  for (let i = 0; i < n; i++) {
    const l = Math.hypot(out[3 * i], out[3 * i + 1], out[3 * i + 2]) || 1;
    out[3 * i] /= l; out[3 * i + 1] /= l; out[3 * i + 2] /= l;
  }
  return out;
}

export class BodyCollider {
  /**
   * @param {GPUDevice} device
   * @param {{rest:Float32Array, tris:Uint32Array, bones:Uint32Array, weights:Float32Array, k:number, boneCount:number}} body
   *   collision surface in its rest pose (m) with K bone weights per vertex
   * @param {{cell?:number, margin?:number, bounds:{lo:number[], hi:number[]}}} o grid cell size and query margin (m),
   *   and the typical pose bounds (exceptional reaches share the outermost bins)
   */
  constructor(device, body, o) {
    this.device = device;
    device.pushErrorScope("validation");
    const nv = (this.nv = body.rest.length / 3);
    const nt = (this.nt = body.tris.length / 3);
    this.nb = body.boneCount;
    const S = GPUBufferUsage.STORAGE, CD = GPUBufferUsage.COPY_DST, CS = GPUBufferUsage.COPY_SRC, U = GPUBufferUsage.UNIFORM | CD;
    const owned = (this.owned = []);
    const buf = (size, usage = S | CD | CS) => { const b = device.createBuffer({ size: Math.max(16, Math.ceil(size / 16) * 16), usage }); owned.push(b); return b; };
    const cell = (this.cell = o.cell ?? 0.03);
    const margin = (this.margin = o.margin ?? 0.02);
    const lo = o.bounds.lo.map(v => v - margin - cell), hi = o.bounds.hi.map(v => v + margin + cell);
    const dims = [0, 1, 2].map(a => Math.max(1, Math.ceil((hi[a] - lo[a]) / cell)));
    this.dims = dims;
    this.nCells = dims[0] * dims[1] * dims[2];
    // Grid entries: a triangle's grown box covers about 27 cells at rest and more during fast arm raises; 64 keeps
    // large posed forms well below capacity so contact triangles are never silently dropped.
    this.capacity = nt * 64;
    this.gridU = buf(48, U);
    const g = new ArrayBuffer(48);
    new Float32Array(g, 0, 4).set([lo[0], lo[1], lo[2], cell]);
    new Uint32Array(g, 16, 4).set([dims[0], dims[1], dims[2], this.capacity]);
    new Float32Array(g, 32, 4).set([margin, 0, 0, 0]);
    device.queue.writeBuffer(this.gridU, 0, g);
    this.countsU = buf(16, U);
    device.queue.writeBuffer(this.countsU, 0, new Uint32Array([nv, nt, this.nb, body.k]));
    const normals = vertexNormals(body.rest, body.tris);
    const rest = new Float32Array(8 * nv);
    for (let i = 0; i < nv; i++) {
      rest.set([body.rest[3 * i], body.rest[3 * i + 1], body.rest[3 * i + 2], 1], 8 * i);
      rest.set([normals[3 * i], normals[3 * i + 1], normals[3 * i + 2], 0], 8 * i + 4);
    }
    this.rest = buf(rest.byteLength); device.queue.writeBuffer(this.rest, 0, rest);
    this.bones = buf(body.bones.byteLength); device.queue.writeBuffer(this.bones, 0, body.bones);
    this.weights = buf(body.weights.byteLength); device.queue.writeBuffer(this.weights, 0, body.weights);
    this.tris = buf(body.tris.byteLength); device.queue.writeBuffer(this.tris, 0, body.tris);
    this.mats = buf(this.nb * 48);
    // body = [start pos | end pos | start nrm | end nrm]
    this.body = buf(4 * nv * 16);
    this.firstU = buf(16, U);
    this.counts = buf(this.nCells * 4); this.cursor = buf(this.nCells * 4);
    this.grid = buf((this.nCells + 1 + this.capacity) * 4);
    this.dropped = buf(16);
    this.offsetsView = { buffer: this.grid, offset: 0, size: Math.ceil((this.nCells + 1) * 4 / 4) * 4 };
    const pipe = (code, label) => device.createComputePipeline({ label, layout: "auto",
      compute: { module: device.createShaderModule({ code, label }), entryPoint: "main" } });
    const group = (p, entries) => device.createBindGroup({ layout: p.getBindGroupLayout(0),
      entries: entries.map(([binding, r]) => ({ binding, resource: r.buffer ? r : { buffer: r } })) });
    this.p = { skin: pipe(SKIN, "body-skin"), clear: pipe(GRID_CLEAR, "grid-clear"), count: pipe(GRID_COUNT, "grid-count"),
      scan: pipe(GRID_SCAN, "grid-scan"), fill: pipe(GRID_FILL, "grid-fill"), contact: pipe(CONTACT, "body-contact") };
    this.g = {
      skin: group(this.p.skin, [[0, this.countsU], [1, this.rest], [2, this.bones], [3, this.weights], [4, this.mats], [5, this.body], [6, this.firstU]]),
      clear: group(this.p.clear, [[0, this.gridU], [1, this.counts], [2, this.cursor]]),
      count: group(this.p.count, [[0, this.gridU], [1, this.countsU], [2, this.tris], [3, this.body], [5, this.counts]]),
      scan: group(this.p.scan, [[0, this.gridU], [1, this.counts], [2, this.offsetsView], [3, this.dropped]]),
    };
    // grid fill writes entries after the offsets inside the same buffer: needs its own entries buffer view at an
    // aligned offset, so entries live in a second buffer and are copied after the offsets each frame.
    this.entries = buf(this.capacity * 4);
    this.g.fill = group(this.p.fill, [[0, this.gridU], [1, this.countsU], [2, this.tris], [3, this.body], [5, this.offsetsView], [6, this.cursor], [7, this.entries]]);
    this.ready = device.popErrorScope().then(e => { if (e) throw new Error(`body GPU setup: ${e.message}`); });
    this.frames = 0;
  }

  /** Bind to a cloth simulation: replaces its analytic colliders with this body's contact pass. */
  attach(sim) {
    const device = this.device;
    this.sim = sim;
    this.contactPipe = this.p.contact;
    // one uniform per substep index (alpha differs): small ring of uniform buffers
    this.subRing = [];
    this.contactGroups = [];
    for (let s = 0; s < 16; s++) {
      const u = device.createBuffer({ size: 32, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
      this.owned.push(u);
      this.subRing.push(u);
      this.contactGroups.push(device.createBindGroup({ layout: this.p.contact.getBindGroupLayout(0), entries: [
        [0, this.gridU], [1, sim.phys], [2, u], [3, this.tris], [4, this.body], [5, this.grid], [6, sim.xPrev], [7, sim.contactBuf], [8, this.countsU], [9, sim.inc],
      ].map(([binding, buffer]) => ({ binding, resource: { buffer } })) }));
    }
    sim.colliderPassFor = (s) => [{ p: this.p.contact, g: this.contactGroups[s], n: Math.ceil((sim.n + sim.E) / 128) }];
  }

  /** Set the frame's end pose (bone matrices, 3x4 row-major per bone) and the substep count of this frame. */
  setPose(matrices, substeps) {
    const device = this.device;
    if (!this.sim) throw new Error("attach the body to a cloth simulation before posing it");
    if (!(substeps >= 1 && substeps <= this.subRing.length)) throw new Error(`1 to ${this.subRing.length} substeps per frame, not ${substeps}`);
    device.queue.writeBuffer(this.mats, 0, matrices);
    for (let s = 0; s < substeps; s++) {
      const u = new ArrayBuffer(32);
      new Float32Array(u, 0, 2).set([s / substeps, (s + 1) / substeps]);
      new Uint32Array(u, 8, 3).set([this.sim.n, this.sim.E, this.sim.edgeListBase]);
      device.queue.writeBuffer(this.subRing[s], 0, u);
    }
  }

  /**
   * Encode the per-frame body work: end pose skinned into slots 1 and 3; the previous end becomes this frame's
   * start (slots 0 and 2); the grid is rebuilt. The very first frame starts and ends at the same pose.
   */
  encodeFrame(encoder) {
    const nv = this.nv;
    this.device.queue.writeBuffer(this.firstU, 0, new Uint32Array([this.frames === 0 ? 1 : 0, 0, 0, 0]));
    let pass = encoder.beginComputePass();
    pass.setPipeline(this.p.skin); pass.setBindGroup(0, this.g.skin); pass.dispatchWorkgroups(Math.ceil(nv / 256));
    pass.end();
    pass = encoder.beginComputePass();
    pass.setPipeline(this.p.clear); pass.setBindGroup(0, this.g.clear); pass.dispatchWorkgroups(Math.ceil(this.nCells / 256));
    pass.setPipeline(this.p.count); pass.setBindGroup(0, this.g.count); pass.dispatchWorkgroups(Math.ceil(this.nt / 64));
    pass.setPipeline(this.p.scan); pass.setBindGroup(0, this.g.scan); pass.dispatchWorkgroups(1);
    pass.setPipeline(this.p.fill); pass.setBindGroup(0, this.g.fill); pass.dispatchWorkgroups(Math.ceil(this.nt / 64));
    pass.end();
    encoder.copyBufferToBuffer(this.entries, 0, this.grid, (this.nCells + 1) * 4, this.capacity * 4);
    this.frames++;
  }

  destroy() { for (const b of this.owned) b.destroy(); }
}
