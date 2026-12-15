import * as THREE from "three";

// Turns the solver's cloth surface (a sheet of triangles, one set of vertices per cut piece) into
// something with a face, a reverse and an edge.
//
// The solver's own vertices are never moved. Between them the surface is refined for display: each
// triangle edge gets a midpoint that follows the curvature implied by the vertex normals (Phong
// tessellation), so a sleeve reads as round and not as a ring of flat facets. The face and reverse
// then sit half a thickness either side of that surface.
//
// Vertex layout: [face M] [reverse M] [edge on face B] [edge on reverse B], where M counts refined
// vertices and B the vertices on a piece's outline. Material groups: 0 face, 1 reverse, 2 edge.

export interface ClothTopology {
  vertices: number;
  triangles: ArrayLike<number>;
  /** Pairs of vertex runs that the pattern sews together. */
  seams: { side_a: number[]; side_b: number[] }[];
  /** Optional display-vertex -> welded-solver-vertex map (unifies every welded seam/dart/corner normal and excludes sewn seams from the cut-edge rim). */
  weld?: ArrayLike<number>;
}

/** An indexed surface in the same display coordinates as the shell, after any visual inset. */
export interface FormSurface {
  points: Float32Array;
  triangles: ArrayLike<number>;
}

/** Apply once to a freshly posed display mesh, never to the rig. Drawing,
 * shadows, picking and clearance must all see the very same surface. */
export function insetDisplayForm(body: THREE.BufferGeometry, inset: number | ((x: number, y: number, z: number) => number), neckRing?: number[]): FormSurface {
  const { position, normal } = body.attributes;
  const points = position.array;
  if (!(points instanceof Float32Array)) throw Error("Expected a Float32 display form");
  if (neckRing) {
    // Some edges of the shoulder cut are shorter than the inset. Using
    // different facet normals at their ends can turn the collar inside out.
    // The last ring is rigid with the cap. Offset both ends of each strip
    // along the same smooth radial direction in the moving cap plane.
    const start = position.count - neckRing.length;
    const center = new THREE.Vector3(), radial = new THREE.Vector3();
    for (let i = start; i < position.count; i++) center.add(radial.fromBufferAttribute(position, i));
    center.divideScalar(neckRing.length);
    for (let i = 0; i < neckRing.length; i++) {
      radial.fromBufferAttribute(position, start + i).sub(center).normalize();
      normal.setXYZ(start + i, radial.x, radial.y, radial.z);
      normal.setXYZ(neckRing[i], radial.x, radial.y, radial.z);
    }
    normal.needsUpdate = true;
  }
  for (let i = 0; i < points.length; i += 3) {
    const offset = typeof inset === "number" ? inset : inset(points[i], points[i+1], points[i+2]);
    points[i] -= offset * normal.array[i];
    points[i+1] -= offset * normal.array[i+1];
    points[i+2] -= offset * normal.array[i+2];
  }
  position.needsUpdate = true;
  if (body.boundingSphere) body.computeBoundingSphere();
  if (body.boundingBox) body.computeBoundingBox();
  return { points, triangles: body.getIndex()!.array };
}

/** Close the distance from a cut below the jaw to the wooden cap. Join
 * the existing open edges so the plaster has no gap at a moving shoulder.
 * The new ring rides with the cap. Only the display mesh gains vertices. */
export function extendFormNeck(base: Float32Array, kept: number[], cutY: number, capY: number, standingCollar = false) {
  const n = base.length / 3, open = new Map<number, number>();
  for (let i = 0; i < kept.length; i += 3) for (let j = 0; j < 3; j++) {
    const a = kept[i+j], b = kept[i+(j+1)%3];
    if (Math.min(base[3*a+1], base[3*b+1]) < cutY - .04) continue;
    if (a === b || open.has(a*n+b)) throw Error("The displayed form has a repeated neck edge");
    if (!open.delete(b*n+a)) open.set(a*n+b, a);
  }
  const next = new Map([...open].map(([key,a]) => [a, key % n]));
  const ring: number[] = [];
  let current = next.keys().next().value;
  while (current !== undefined && next.has(current)) {
    ring.push(current);
    const end = next.get(current);
    next.delete(current);
    current = end;
  }
  if (ring.length < 3 || ring.length !== open.size || current !== ring[0]) {
    throw Error("The displayed form needs one closed neck opening");
  }
  const lower = ring.map(v => new THREE.Vector3().fromArray(base,3*v));
  const bounds = new THREE.Box3().setFromPoints(lower);
  const center = bounds.getCenter(new THREE.Vector3()), size = bounds.getSize(new THREE.Vector3());
  // Project onto the ellipse of the turned cap. Check the whole opening
  // before appending anything to the retained triangle list.
  // On the dolman the cap sits inside the standing collar. The ordinary
  // 80% mount cuts through both sides of that collar on the saved pose.
  const taper = standingCollar ? .60 : .80;
  const upper = lower.map(p => {
    p.sub(center);
    const radius = Math.hypot(p.x / size.x, p.z / size.z);
    if (!(radius > 0 && Number.isFinite(radius))) throw Error("Degenerate neck opening");
    return p.multiplyScalar(.5 * taper / radius).add(center).setY(capY);
  });
  const rest = new Float32Array(3 * (n + ring.length));
  rest.set(base);
  const neck = new THREE.Box3().setFromPoints(upper);
  for (const [i,a] of ring.entries()) {
    const j = (i+1) % ring.length, b = ring[j], u = n+i, v = n+j;
    kept.push(b,a,u, b,u,v);
    upper[i].toArray(rest,3*u);
  }
  return { ring, rest, neck };
}

// On a shallow circular arc the mean tangent-plane correction is twice
// the sagitta. Limit the display correction to 1.2 mm even in free space.
const CURVE = 0.5;
const MAX_SAG = 0.0012;

// Float32 positions, their differences and cross products fit comfortably
// when squared in double precision. These lengths run per corner per frame.
function length3(x: number, y: number, z: number) {
  return Math.sqrt(x*x + y*y + z*z);
}

// Two per-vertex readings of the solver's surface are passed to the material, which uses them for shading
// detail the solver's mesh is too coarse to carry as geometry:
//   `fold`  the surface's mean curvature in 1/m, positive at the bottom of a fold and negative on a ridge;
//   `press` how much the cloth is shortened relative to its flat pattern, and in which pattern direction,
//           as (Pxx − Pyy, 2Pxy, Pxx + Pyy) for the tensor of positive shortenings P. Its trace
//           survives interpolation between perpendicular folds and ties have no preferred direction.

export class ClothShell {
  readonly geometry = new THREE.BufferGeometry();
  private readonly n: number;                // solver vertices
  private readonly m: number;                // refined vertices; the first n are the solver's
  private readonly parents: Uint32Array;     // for each refined vertex past n, the two it lies between
  private readonly coarse: Uint32Array;      // the solver's triangles, for normals
  private readonly levels: number;
  private readonly rimVertex: Uint32Array;   // outline slot -> refined vertex
  private readonly rimEdges: Uint32Array;    // directed outline edges, as pairs of slots
  private readonly coarseRim: Uint32Array;   // original open edges, before display subdivision
  private readonly rimEnds: Int32Array;      // incoming and outgoing neighbour at a welded cut
  private readonly pairs: Uint32Array;       // sewn solver-vertex pairs
  private readonly points: Float32Array;     // refined mid-surface
  private readonly normals: Float32Array;
  private readonly out: Float32Array;        // per outline slot, pointing away from the piece
  private readonly position: THREE.BufferAttribute;
  private readonly normal: THREE.BufferAttribute;
  private readonly fold: Float32Array;       // local sag estimate for the thickness taper
  private readonly shade: Float32Array;      // mean curvature for fold lighting only
  private readonly press: Float32Array;      // per solver vertex, three pattern-space components
  private readonly edgeReach: Float32Array;  // per solver vertex, mean incident edge length
  private readonly minDot: Float32Array;     // per solver vertex, minimum dot(vertexNormal, incidentFaceNormal)
  private readonly firstCorner: Int32Array;  // incident faces grouped by the current weld
  private readonly nextCorner: Int32Array;
  private readonly faceNormals: Float32Array;
  private readonly offsetDir: Float32Array;  // guarded crease direction before normalization
  private readonly localHalf: Float32Array;  // per refined vertex, fold-safe half thickness
  private readonly around: Float32Array;     // neighbour sum (3), count, edge lengths, integrated curvature, area
  private readonly weight: Float32Array;     // scratch: triangle area gathered at each vertex
  private readonly seamParent: Int32Array;   // scratch: union-find roots for active sewn seam junctions
  private readonly buckets = new Int32Array(32 ** 3);
  private readonly nextFace: Int32Array;
  private readonly seen: Int32Array;
  private readonly boxes: Float32Array;
  private planes?: Float64Array;
  private readonly gaugeScale?: Float32Array;
  private readonly room: Float32Array;
  private readonly freeArc: Float32Array;    // remaining displacement inside separating planes (m)
  /** Additional taper for nearby layers, separate from the crease taper and solver contact. */
  readonly clearance = {
    reducedVertices: 0, collapsedVertices: 0, unresolvedPairs: 0, formChecked: false, unresolvedFormPairs: 0,
    firstUnresolved: null as [number, number] | null, firstFormPair: null as [number, number] | null,
  };
  private restInverse?: Float32Array;        // per solver triangle, the inverse of its two flat edge vectors
  /** Scales `press` before it reaches the material: 0 hides drawn wrinkles while pieces are still being assembled. */
  detail = 1;
  /**
   * Displayed thickness in metres, applied at the next `update`. A diagram view sets it near zero, so
   * that lines drawn on the solver's own surface (the mesh, a seam) are not buried inside the cloth.
   */
  thickness: number;

  /**
   * `sewn` is any pose in which the seams are closed; it settles which end of each run meets which.
   * `levels` is how many times each triangle is split in four for display.
   * `gaugeScale` gives each cut vertex a fraction of the maximum displayed thickness.
   */
  constructor(topology: ClothTopology, thickness: number, sewn?: ArrayLike<number>, levels = 2, gaugeScale?: Float32Array) {
    this.thickness = thickness;
    this.levels = levels;
    const n = this.n = topology.vertices;
    if (gaugeScale) {
      if (gaugeScale.length !== n || !gaugeScale.every(x => x >= 0 && x <= 1)) {
        throw new RangeError("Expected one thickness fraction in [0, 1] per cut vertex");
      }
      this.gaugeScale = gaugeScale.slice();
    }
    this.coarse = Uint32Array.from(topology.triangles);
    // Identify sewn boundary edges so thickness rims are built ONLY on true unsewn cut/hem edges,
    // never as duplicate internal walls z-fighting along sewn seams.
    const edgeKey = (a: number, b: number, stride: number) => (a < b ? a * stride + b : b * stride + a);
    let sewnEdges = new Set<number>();
    for (const seam of topology.seams) {
      for (const side of [seam.side_a, seam.side_b]) {
        for (let i = 1; i < side.length; i++) sewnEdges.add(edgeKey(side[i - 1], side[i], n));
      }
    }
    if (topology.weld && topology.weld.length === n) {
      const w = topology.weld;
      const coarseDir = new Set<number>();
      for (let t = 0; t < this.coarse.length; t += 3) for (let k = 0; k < 3; k++) {
        coarseDir.add(this.coarse[t + k] * n + this.coarse[t + (k + 1) % 3]);
      }
      const boundary: [number, number][] = [];
      const weldUse = new Map<string, number>();
      for (const key of coarseDir) {
        const a = Math.floor(key / n), b = key % n;
        if (!coarseDir.has(b * n + a)) {
          boundary.push([a, b]);
          const wa = w[a], wb = w[b];
          const wk = wa < wb ? `${wa}:${wb}` : `${wb}:${wa}`;
          weldUse.set(wk, (weldUse.get(wk) ?? 0) + 1);
        }
      }
      for (const [a, b] of boundary) {
        const wa = w[a], wb = w[b];
        const wk = wa < wb ? `${wa}:${wb}` : `${wb}:${wa}`;
        if ((weldUse.get(wk) ?? 0) >= 2) sewnEdges.add(edgeKey(a, b, n));
      }
    }
    // The fold guard needs the original cut neighbours even when the
    // visible rim has extra vertices between them.
    const outline = (faces: Uint32Array, stride: number) => {
      const directed = new Set<number>(), edges: number[] = [];
      for (let t = 0; t < faces.length; t += 3) for (let k = 0; k < 3; k++) {
        directed.add(faces[t + k] * stride + faces[t + (k + 1) % 3]);
      }
      for (const key of directed) {
        const a = Math.floor(key / stride), b = key % stride;
        if (!directed.has(b * stride + a) && !sewnEdges.has(edgeKey(a, b, stride))) edges.push(a, b);
      }
      return Uint32Array.from(edges);
    };
    this.coarseRim = outline(this.coarse, n);
    let tris = this.coarse, count = n;
    const parents: number[] = [];
    for (let level = 0; level < levels; level++) {
      const middle = new Map<number, number>(), next = new Uint32Array(tris.length * 4);
      const pendingSewn: number[] = [];
      const mid = (a: number, b: number) => {
        const key = edgeKey(a, b, count);   // `count` is fixed while this level's keys are made
        let v = middle.get(key);
        if (v === undefined) {
          v = base + middle.size; middle.set(key, v); parents.push(a, b);
          if (sewnEdges.has(key)) pendingSewn.push(a, v, v, b);
        }
        return v;
      };
      const base = count;
      for (let t = 0; t < tris.length; t += 3) {
        const a = tris[t], b = tris[t + 1], c = tris[t + 2], ab = mid(a, b), bc = mid(b, c), ca = mid(c, a);
        next.set([a, ab, ca, ab, b, bc, ca, bc, c, ab, bc, ca], t * 4);
      }
      count = base + middle.size;
      const nextSewn = new Set<number>();
      for (let i = 0; i < pendingSewn.length; i += 2) nextSewn.add(edgeKey(pendingSewn[i], pendingSewn[i + 1], count));
      sewnEdges = nextSewn;
      tris = next;
    }
    const m = this.m = count;
    this.parents = Uint32Array.from(parents);
    // An unsewn edge used by one triangle lies on the true cut/hem outline of the garment.
    const slot = new Map<number, number>(), rimVertex: number[] = [];
    const slotOf = (v: number) => { let s = slot.get(v); if (s === undefined) { s = rimVertex.length; slot.set(v, s); rimVertex.push(v); } return s; };
    const rimEdges = (m === n ? this.coarseRim : outline(tris, m)).map(slotOf);
    this.rimVertex = Uint32Array.from(rimVertex);
    this.rimEdges = rimEdges;
    this.rimEnds = new Int32Array(2 * n);
    const pairs: number[] = [];
    const seenPair = new Set<number>();
    const addPair = (a: number, b: number) => {
      if (a === b) return;
      const k = edgeKey(a, b, n);
      if (!seenPair.has(k)) { seenPair.add(k); pairs.push(a, b); }
    };
    const apart = (a: number, b: number) => sewn ? Math.hypot(sewn[a * 3] - sewn[b * 3], sewn[a * 3 + 1] - sewn[b * 3 + 1], sewn[a * 3 + 2] - sewn[b * 3 + 2]) : 0;
    for (const seam of topology.seams) {
      const length = Math.min(seam.side_a.length, seam.side_b.length);
      if (!length) continue;
      const flipped = apart(seam.side_a[0], seam.side_b[0]) > apart(seam.side_a[0], seam.side_b[length - 1]);
      for (let i = 0; i < length; i++) addPair(seam.side_a[i], seam.side_b[flipped ? length - 1 - i : i]);
    }
    if (topology.weld && topology.weld.length === n) {
      const firstOf = new Map<number, number>();
      for (let v = 0; v < n; v++) {
        const w = topology.weld[v];
        const root = firstOf.get(w);
        if (root === undefined) firstOf.set(w, v);
        else addPair(root, v);
      }
    }
    this.pairs = Uint32Array.from(pairs);
    const b = rimVertex.length, total = 2 * m + 2 * b;
    this.points = new Float32Array(m * 3);
    this.normals = new Float32Array(m * 3);
    this.out = new Float32Array(b * 3);
    this.fold = new Float32Array(n);
    this.shade = new Float32Array(n);
    this.press = new Float32Array(n * 3);
    this.edgeReach = new Float32Array(n);
    this.minDot = new Float32Array(n);
    this.firstCorner = new Int32Array(n);
    // One scratch plane can constrain the open sector of a folded cuff.
    this.nextCorner = new Int32Array(this.coarse.length + 1);
    this.faceNormals = new Float32Array(this.coarse.length + 3);
    this.offsetDir = new Float32Array(3 * n);
    this.localHalf = new Float32Array(m);
    this.around = new Float32Array(n * 7);
    this.weight = new Float32Array(n);
    this.seamParent = Int32Array.from({ length: n }, (_, i) => i);
    this.nextFace = new Int32Array(8 * this.coarse.length / 3);
    this.seen = new Int32Array(this.coarse.length / 3);
    this.boxes = new Float32Array(2 * this.coarse.length);
    this.room = new Float32Array(n);
    this.freeArc = new Float32Array(m === n ? 0 : m);
    this.position = new THREE.BufferAttribute(new Float32Array(total * 3), 3).setUsage(THREE.DynamicDrawUsage);
    this.normal = new THREE.BufferAttribute(new Float32Array(total * 3), 3).setUsage(THREE.DynamicDrawUsage);
    this.geometry.setAttribute("position", this.position);
    this.geometry.setAttribute("normal", this.normal);
    const index = new Uint32Array(tris.length * 2 + rimEdges.length * 3);
    index.set(tris, 0);
    for (let t = 0; t < tris.length; t += 3) {          // the reverse faces the other way
      index[tris.length + t] = tris[t] + m; index[tris.length + t + 1] = tris[t + 2] + m; index[tris.length + t + 2] = tris[t + 1] + m;
    }
    const face = 2 * m, back = 2 * m + b;
    for (let e = 0, o = tris.length * 2; e < rimEdges.length; e += 2, o += 6) {
      const s = rimEdges[e], t = rimEdges[e + 1];
      index.set([face + s, back + t, face + t, face + s, back + s, back + t], o);
    }
    this.geometry.setIndex(new THREE.BufferAttribute(index, 1));
    this.geometry.addGroup(0, tris.length, 0);
    this.geometry.addGroup(tris.length, tris.length, 1);
    this.geometry.addGroup(tris.length * 2, rimEdges.length * 3, 2);
  }

  /** Locate a solver triangle's barycentric anchor on the visible face.
   * Follow the same four children as subdivision, including the rotated
   * central triangle (ab, bc, ca). The positions include curvature and
   * the local thickness reduction where the cloth meets another layer. */
  facePoint(triangle: number, a: number, b: number, out: THREE.Vector3, faceNormal?: THREE.Vector3) {
    for (let i = 0; i < this.levels; i++) {
      const c = 1-a-b;
      triangle *= 4;
      if (a >= .5) { a = 2*a-1; b *= 2; }
      else if (b >= .5) { triangle++; a *= 2; b = 2*b-1; }
      else if (c >= .5) { triangle += 2; a *= 2; b *= 2; }
      else { triangle += 3; b = 1-2*a; a = 1-2*c; }
    }
    const t = 3*triangle, index = this.geometry.index!.array, p = this.position.array;
    const u = 3*index[t], v = 3*index[t+1], w = 3*index[t+2], c = 1-a-b;
    if (faceNormal) {
      // A rigid fitting sits on the facet itself, even when the shading
      // normal is smoothed across a crease.
      const x = p[v]-p[u], y = p[v+1]-p[u+1], z = p[v+2]-p[u+2];
      const l = p[w]-p[u], m = p[w+1]-p[u+1], n = p[w+2]-p[u+2];
      faceNormal.set(y*n-z*m, z*l-x*n, x*m-y*l).normalize();
    }
    return out.set(a*p[u]+b*p[v]+c*p[w], a*p[u+1]+b*p[v+1]+c*p[w+1], a*p[u+2]+b*p[v+2]+c*p[w+2]);
  }

  /** Spread a per-solver-vertex attribute over the refined face, reverse and edge vertices. */
  attribute(name: string, source: ArrayLike<number>, itemSize: number, dynamic = false) {
    const { n, m, parents } = this, b = this.rimVertex.length;
    const existing = this.geometry.getAttribute(name) as THREE.BufferAttribute | undefined;
    const target = existing ?? new THREE.BufferAttribute(new Float32Array((2 * m + 2 * b) * itemSize), itemSize);
    const array = target.array as Float32Array;
    for (let i = 0; i < n * itemSize; i++) array[i] = source[i];
    for (let v = n, p = 0; v < m; v++, p += 2) for (let k = 0; k < itemSize; k++) {
      array[v * itemSize + k] = 0.5 * (array[parents[p] * itemSize + k] + array[parents[p + 1] * itemSize + k]);
    }
    array.copyWithin(m * itemSize, 0, m * itemSize);
    for (let s = 0; s < b; s++) for (let k = 0; k < itemSize; k++) {
      array[(2 * m + s) * itemSize + k] = array[(2 * m + b + s) * itemSize + k] = array[this.rimVertex[s] * itemSize + k];
    }
    if (dynamic) target.setUsage(THREE.DynamicDrawUsage);
    if (existing) existing.needsUpdate = true; else this.geometry.setAttribute(name, target);
    return target;
  }

  /**
   * Give the cloth's flat pattern (two numbers per solver vertex, metres). With it, `update` also measures
   * how far each part of the surface is shortened relative to the pattern.
   */
  rest(flat: ArrayLike<number>) {
    const { coarse } = this, inverse = this.restInverse = new Float32Array((coarse.length / 3) * 4);
    for (let t = 0, o = 0; t < coarse.length; t += 3, o += 4) {
      const a = coarse[t] * 2, b = coarse[t + 1] * 2, c = coarse[t + 2] * 2;
      const ux = flat[b] - flat[a], uy = flat[b + 1] - flat[a + 1], vx = flat[c] - flat[a], vy = flat[c + 1] - flat[a + 1];
      const det = ux * vy - vx * uy;
      if (Math.abs(det) < 1e-12) continue;            // a degenerate flat triangle measures nothing
      inverse[o] = vy / det; inverse[o + 1] = -vx / det; inverse[o + 2] = -uy / det; inverse[o + 3] = ux / det;
    }
  }

  /** Measure `fold` and `press` on the solver's own triangles and hand them to the geometry. */
  private measure(hasSeam: boolean, recorded?: ArrayLike<number>) {
    const { n, coarse, points, normals, fold, shade, press, around, weight, restInverse, seamParent } = this;
    around.fill(0); press.fill(0); weight.fill(0);
    // Vertex `i` hears from the other two of its triangle, `j` and `k`, along edges of the given total length.
    // An interior edge is heard twice, which a mean ignores. (A function, so the loop below allocates nothing:
    // it runs for every triangle on every frame.)
    const hear = (i: number, j: number, k: number, lengths: number, bend: number, area: number) => {
      const at = i * 7, p = j * 3, q = k * 3;
      around[at] += points[p] + points[q]; around[at + 1] += points[p + 1] + points[q + 1]; around[at + 2] += points[p + 2] + points[q + 2];
      around[at + 3] += 2; around[at + 4] += lengths;
      around[at + 5] += bend; around[at + 6] += area;
    };
    for (let t = 0, o = 0; t < coarse.length; t += 3, o += 4) {
      const ia = coarse[t], ib = coarse[t + 1], ic = coarse[t + 2], a = ia * 3, b = ib * 3, c = ic * 3;
      let ux = points[b] - points[a], uy = points[b + 1] - points[a + 1], uz = points[b + 2] - points[a + 2];
      let vx = points[c] - points[a], vy = points[c + 1] - points[a + 1], vz = points[c + 2] - points[a + 2];
      const ab = length3(ux, uy, uz), bc = length3(vx - ux, vy - uy, vz - uz), ca = length3(vx, vy, vz);
      // Mean curvature is -½ the surface divergence of the interpolated normal.
      // Contract its differences along u,v with the inverse metric. Weight by
      // twice the area so a skinny triangle cannot dominate a sleeve's shading.
      let area = length3(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
      const dx = normals[b] - normals[a], dy = normals[b+1] - normals[a+1], dz = normals[b+2] - normals[a+2];
      const ex = normals[c] - normals[a], ey = normals[c+1] - normals[a+1], ez = normals[c+2] - normals[a+2];
      const du = dx*ux + dy*uy + dz*uz, ev = ex*vx + ey*vy + ez*vz;
      const mixed = dx*vx + dy*vy + dz*vz + ex*ux + ey*uy + ez*uz;
      const bend = area > 1e-12 ? -.5 * (du*ca*ca + ev*ab*ab - mixed*(ux*vx + uy*vy + uz*vz)) / area : 0;
      hear(ia, ib, ic, ab + ca, bend, area);
      hear(ib, ic, ia, bc + ab, bend, area);
      hear(ic, ia, ib, ca + bc, bend, area);
      if (!restInverse) continue;
      // The pattern-to-surface stretch: columns F1, F2 are where the pattern's x and y directions go.
      const p = restInverse[o], q = restInverse[o + 1], r = restInverse[o + 2], s = restInverse[o + 3];
      if (p === 0 && q === 0 && r === 0 && s === 0) continue;
      // Curvature follows the visible surface. A display pose changes lengths
      // and triangle areas, so use the recording for both strain and its weights.
      if (recorded) {
        ux = recorded[b] - recorded[a]; uy = recorded[b+1] - recorded[a+1]; uz = recorded[b+2] - recorded[a+2];
        vx = recorded[c] - recorded[a]; vy = recorded[c+1] - recorded[a+1]; vz = recorded[c+2] - recorded[a+2];
        area = length3(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
      }
      const f1x = ux * p + vx * r, f1y = uy * p + vy * r, f1z = uz * p + vz * r;
      const f2x = ux * q + vx * s, f2y = uy * q + vy * s, f2z = uz * q + vz * s;
      const c11 = f1x * f1x + f1y * f1y + f1z * f1z, c22 = f2x * f2x + f2y * f2y + f2z * f2z, c12 = f1x * f2x + f1y * f2y + f1z * f2z;
      const half = (c11 - c22) / 2, mean = (c11 + c22) / 2, root = Math.hypot(half, c12);
      const major = Math.max(0, 1 - Math.sqrt(Math.max(0, mean - root)));
      const minor = mean + root < 1 ? 1 - Math.sqrt(mean + root) : 0;
      // Only the difference is directional. Weight by area even on a stretched face with zero shortening.
      const scale = root > 0 ? (minor - major) * area / root : 0;
      const x = half * scale, y = c12 * scale, trace = (major + minor) * area;
      press[a] += x; press[a + 1] += y; press[a + 2] += trace; weight[ia] += area;
      press[b] += x; press[b + 1] += y; press[b + 2] += trace; weight[ib] += area;
      press[c] += x; press[c + 1] += y; press[c + 2] += trace; weight[ic] += area;
    }
    // A sewn seam is one surface: sum every vertex in an active seam component once without double-counting 3/4-way junctions.
    if (hasSeam) {
      for (let i = 0; i < n; i++) {
        const r = seamParent[i];
        if (r !== i) for (let k = 0; k < 7; k++) around[r * 7 + k] += around[i * 7 + k];
      }
      for (let i = 0; i < n; i++) {
        const r = seamParent[i];
        if (r !== i) for (let k = 0; k < 7; k++) around[i * 7 + k] = around[r * 7 + k];
      }
    }
    for (let i = 0; i < n; i++) {
      const at = i * 7, count = around[at + 3] || 1, reach = around[at + 4] / count || 1, a = i * 3;
      this.edgeReach[i] = reach;
      const lift = (around[at] / count - points[a]) * normals[a] + (around[at + 1] / count - points[a + 1]) * normals[a + 1] + (around[at + 2] / count - points[a + 2]) * normals[a + 2];
      fold[i] = 2 * lift / (reach * reach);      // a curvature in 1/m, so it does not depend on the mesh size
      shade[i] = around[at + 5] / (around[at + 6] || 1);
      const scale = this.detail / (weight[i] || 1);
      press[a] *= scale; press[a + 1] *= scale; press[a + 2] *= scale;
    }
    this.attribute("fold", shade, 1, true);
    this.attribute("press", press, 3, true);
  }

  /** Place the shell around the solver's vertex positions (x, y, z per vertex, y up). */
  update(solver: ArrayLike<number>, form?: FormSurface, recorded?: ArrayLike<number>) {
    const { n, m, coarse, points, normals, out, pairs, parents, seamParent } = this, b = this.rimVertex.length, half = this.thickness / 2;
    for (let i = 0; i < n * 3; i++) points[i] = solver[i];
    normals.fill(0, 0, n * 3);
    for (let t = 0; t < coarse.length; t += 3) {
      const a = coarse[t] * 3, c = coarse[t + 1] * 3, d = coarse[t + 2] * 3;
      const ux = points[c] - points[a], uy = points[c + 1] - points[a + 1], uz = points[c + 2] - points[a + 2];
      const vx = points[d] - points[a], vy = points[d + 1] - points[a + 1], vz = points[d + 2] - points[a + 2];
      const x = uy * vz - uz * vy, y = uz * vx - ux * vz, z = ux * vy - uy * vx;
      let wa = 1, wc = 1, wd = 1;
      if (m > n) {
        // A diagonal splits one panel corner in two. Sum the corner
        // angles so it has the same influence on curvature either way.
        const area2 = length3(x, y, z);
        if (area2 <= 1e-12) continue;
        const dot = ux*vx + uy*vy + uz*vz;
        const angleA = Math.atan2(area2, dot);
        const angleC = Math.atan2(area2, ux*ux + uy*uy + uz*uz - dot);
        wa = angleA / area2;
        wc = angleC / area2;
        wd = (Math.PI - angleA - angleC) / area2;
      }
      normals[a] += wa*x; normals[a + 1] += wa*y; normals[a + 2] += wa*z;
      normals[c] += wc*x; normals[c + 1] += wc*y; normals[c + 2] += wc*z;
      normals[d] += wd*x; normals[d + 1] += wd*y; normals[d + 2] += wd*z;
    }
    // Where pieces are sewn (their vertices coincide within 1 mm), group every welded 2/3/4-way corner into
    // one connected component so each incident face is summed once and every corner vertex gets the exact same
    // unit normal (preventing wedge cracks when the shell is extruded with nonzero thickness).
    let hasSeam = false;
    if (pairs.length > 0) {
      for (let i = 0; i < n; i++) seamParent[i] = i;
      const find = (x: number) => {
        while (seamParent[x] !== x) {
          seamParent[x] = seamParent[seamParent[x]];
          x = seamParent[x];
        }
        return x;
      };
      for (let p = 0; p < pairs.length; p += 2) {
        const i = pairs[p], j = pairs[p + 1], a = i * 3, c = j * 3;
        const dx = points[a] - points[c], dy = points[a + 1] - points[c + 1], dz = points[a + 2] - points[c + 2];
        if (dx * dx + dy * dy + dz * dz > 1e-6) continue;                            // more than 1 mm apart: not yet sewn
        const ri = find(i), rj = find(j);
        if (ri !== rj) {
          if (ri < rj) seamParent[rj] = ri; else seamParent[ri] = rj;
          hasSeam = true;
        }
      }
      if (hasSeam) {
        // Because union always picks the smaller index as root, an ascending pass flattens every root in O(n).
        for (let i = 0; i < n; i++) {
          const r = seamParent[seamParent[i]];
          seamParent[i] = r;
          if (r !== i) {
            normals[r * 3] += normals[i * 3];
            normals[r * 3 + 1] += normals[i * 3 + 1];
            normals[r * 3 + 2] += normals[i * 3 + 2];
          }
        }
        for (let i = 0; i < n; i++) {
          const r = seamParent[i];
          if (r !== i) {
            normals[i * 3] = normals[r * 3];
            normals[i * 3 + 1] = normals[r * 3 + 1];
            normals[i * 3 + 2] = normals[r * 3 + 2];
          }
        }
      }
    }
    for (let i = 0; i < n * 3; i += 3) {
      const length = length3(normals[i], normals[i + 1], normals[i + 2]) || 1;
      normals[i] /= length; normals[i + 1] /= length; normals[i + 2] /= length;
    }
    this.measure(hasSeam, recorded);
    const { freeArc } = this;
    freeArc.fill(half > 0 ? MAX_SAG : 0);
    const position = this.position.array as Float32Array, normal = this.normal.array as Float32Array;
    const { minDot, localHalf, fold, edgeReach, firstCorner, nextCorner, faceNormals, offsetDir } = this;
    this.clearance.reducedVertices = this.clearance.unresolvedPairs = this.clearance.unresolvedFormPairs = 0;
    this.clearance.collapsedVertices = 0;
    this.clearance.firstUnresolved = this.clearance.firstFormPair = null;
    this.clearance.formChecked = false;
    if (half > 0) {
      // First limit extrusion at sharp folds, then check nonincident layers.
      minDot.fill(1);
      firstCorner.fill(-1);
      for (let t = 0; t < coarse.length; t += 3) {
        const ia = coarse[t], ib = coarse[t + 1], ic = coarse[t + 2], a = ia * 3, c = ib * 3, d = ic * 3;
        const ux = points[c] - points[a], uy = points[c + 1] - points[a + 1], uz = points[c + 2] - points[a + 2];
        const vx = points[d] - points[a], vy = points[d + 1] - points[a + 1], vz = points[d + 2] - points[a + 2];
        const fx = uy * vz - uz * vy, fy = uz * vx - ux * vz, fz = ux * vy - uy * vx;
        const fl = length3(fx, fy, fz);
        if (m > n) {
          // Keep narrow triangles close to their chord, even at a free edge.
          const longest = Math.sqrt(Math.max(ux*ux + uy*uy + uz*uz, vx*vx + vy*vy + vz*vz,
            (ux-vx)**2 + (uy-vy)**2 + (uz-vz)**2));
          const limit = longest > 0 ? 0.1 * fl / longest : 0;
          for (let k = t; k < t + 3; k++) {
            const r = seamParent[coarse[k]];
            freeArc[r] = Math.min(freeArc[r], limit);
          }
        }
        if (fl <= 1e-12) {
          faceNormals.fill(0, t, t + 3);
          continue;
        }
        const inv = 1 / fl;
        const nfx = fx * inv, nfy = fy * inv, nfz = fz * inv;
        faceNormals[t] = nfx; faceNormals[t + 1] = nfy; faceNormals[t + 2] = nfz;
        for (let k = t; k < t + 3; k++) {
          const r = hasSeam ? seamParent[coarse[k]] : coarse[k];
          nextCorner[k] = firstCorner[r]; firstCorner[r] = k;
        }
        const da = nfx * normals[a] + nfy * normals[a + 1] + nfz * normals[a + 2];
        const db = nfx * normals[c] + nfy * normals[c + 1] + nfz * normals[c + 2];
        const dc = nfx * normals[d] + nfy * normals[d + 1] + nfz * normals[d + 2];
        if (da < minDot[ia]) minDot[ia] = da;
        if (db < minDot[ib]) minDot[ib] = db;
        if (dc < minDot[ic]) minDot[ic] = dc;
      }
      if (hasSeam) {
        for (let i = 0; i < n; i++) {
          const r = seamParent[i];
          if (r !== i && minDot[i] < minDot[r]) minDot[r] = minDot[i];
        }
        for (let i = 0; i < n; i++) {
          const r = seamParent[i];
          if (r !== i) minDot[i] = minDot[r];
        }
      }
      const { rimEnds, coarseRim } = this;
      rimEnds.fill(-1);
      for (let k = 0; k < coarseRim.length; k += 2) {
        const a = seamParent[coarseRim[k]], b = seamParent[coarseRim[k+1]];
        rimEnds[2*a+1] = rimEnds[2*a+1] === -1 ? b : -2;
        rimEnds[2*b] = rimEnds[2*b] === -1 ? a : -2;
      }
      // While sewing, a shared edge takes the thinner allowance. Rebuild
      // from the cut pieces on every pose so scrubbing backwards restores
      // both gauges as soon as the seam opens.
      if (this.gaugeScale) {
        localHalf.set(this.gaugeScale);
        if (hasSeam) for (let i = 0; i < n; i++) {
          const r = seamParent[i];
          localHalf[r] = Math.min(localHalf[r], localHalf[i]);
        }
      }
      for (let i = 0; i < n; i++) {
        const r = hasSeam ? seamParent[i] : i;
        if (r !== i) { localHalf[i] = localHalf[r]; minDot[i] = minDot[r]; continue; }
        let alignment = minDot[i] < 0.6 ? this.foldDirection(i) : minDot[i];
        if (alignment > 0 && rimEnds[2*i] >= 0 && rimEnds[2*i+1] >= 0) {
          alignment = this.openFold(i, rimEnds[2*i], rimEnds[2*i+1], alignment);
        }
        // Opposed faces get zero offset. Preserve sharp creases when subdividing.
        const foldAtten = Math.max(0, Math.min(1, alignment / 0.6));
        if (m > n) freeArc[i] *= Math.max(0, Math.min(1, (minDot[i] - 0.7) / 0.2));
        const h = this.gaugeScale ? half * localHalf[i] : half;
        const curvAtten = 1 / (1 + Math.abs(fold[i]) * h * 3.5);
        localHalf[i] = Math.min(h * foldAtten * curvAtten, 0.12 * (edgeReach[i] || 0.01));
      }
      this.limitLayers(half, form);
    } else {
      localHalf.fill(0);
    }
    for (let v = 0; v < n; v++) {
      const h = localHalf[v], o = v * 3;
      if (half > 0 && h === 0) this.clearance.collapsedVertices++;
      const adjusted = h > 0 && minDot[v] < 0.6;
      if (m > n) freeArc[v] = freeArc[seamParent[v]];
      // The smooth normal can point into a smaller neighbour. Light the
      // whole weld along its guarded offset, keeping the offset's magnitude
      // for thickness only. Crease vertices already have zero rounding room.
      const dir = adjusted ? offsetDir : normals, k = adjusted ? 3 * seamParent[v] : o;
      if (adjusted) {
        const length = length3(dir[k], dir[k+1], dir[k+2]);
        if (length > 0) for (let j = 0; j < 3; j++) normals[o+j] = dir[k+j] / length;
      }
      for (let j = 0; j < 3; j++) {
        const offset = dir[k + j] * h;
        const nv = normals[o + j];
        position[o + j] = points[o + j] + offset; normal[o + j] = nv;
        position[m * 3 + o + j] = points[o + j] - offset; normal[m * 3 + o + j] = -nv;
      }
    }
    // Start from the two *guarded* skin chords. Move them together,
    // spending only the space left by every incident separating plane.
    for (let v = n, p = 0; v < m; v++, p += 2) {
      const i = parents[p], j = parents[p + 1], a = 3*i, c = 3*j, o = 3*v;
      const dx = points[c] - points[a], dy = points[c + 1] - points[a + 1], dz = points[c + 2] - points[a + 2];
      const da = dx*normals[a] + dy*normals[a+1] + dz*normals[a+2];
      const dc = dx*normals[c] + dy*normals[c+1] + dz*normals[c+2];
      const room = Math.min(freeArc[i], freeArc[j]);
      const nx = normals[a] + normals[c], ny = normals[a+1] + normals[c+1], nz = normals[a+2] + normals[c+2];
      const length = length3(nx, ny, nz) || 1;
      const sag = Math.max(-room, Math.min(room, CURVE * (dc - da) * length / 8));
      freeArc[v] = room - Math.abs(sag);
      for (let k = 0; k < 3; k++) {
        const nv = (normals[a+k] + normals[c+k]) / length, shift = nv * sag;
        points[o+k] = (points[a+k] + points[c+k]) / 2 + shift;
        normals[o+k] = normal[o+k] = nv;
        normal[3*m+o+k] = -nv;
        position[o+k] = (position[a+k] + position[c+k]) / 2 + shift;
        position[3*m+o+k] = (position[3*m+a+k] + position[3*m+c+k]) / 2 + shift;
      }
    }
    // The edge faces away from the piece: along the outline's tangent crossed with the surface normal.
    out.fill(0);
    for (let e = 0; e < this.rimEdges.length; e += 2) {
      const s = this.rimEdges[e], t = this.rimEdges[e + 1], a = this.rimVertex[s] * 3, c = this.rimVertex[t] * 3;
      const dx = points[c] - points[a], dy = points[c + 1] - points[a + 1], dz = points[c + 2] - points[a + 2];
      const nx = normals[a] + normals[c], ny = normals[a + 1] + normals[c + 1], nz = normals[a + 2] + normals[c + 2];
      const x = dy * nz - dz * ny, y = dz * nx - dx * nz, z = dx * ny - dy * nx;
      out[s * 3] += x; out[s * 3 + 1] += y; out[s * 3 + 2] += z;
      out[t * 3] += x; out[t * 3 + 1] += y; out[t * 3 + 2] += z;
    }
    for (let s = 0; s < b; s++) {
      const v = this.rimVertex[s] * 3, r = s * 3, f = (2 * m + s) * 3, k = (2 * m + b + s) * 3;
      const length = length3(out[r], out[r + 1], out[r + 2]) || 1;
      for (let j = 0; j < 3; j++) {
        // Blend a little of the surface normal in, which rounds the edge the way a turned hem is round.
        const o = out[r + j] / length;
        position[f + j] = position[v + j]; position[k + j] = position[m * 3 + v + j];
        normal[f + j] = o * 0.8 + normals[v + j] * 0.6; normal[k + j] = o * 0.8 - normals[v + j] * 0.6;
      }
    }
    this.position.needsUpdate = this.normal.needsUpdate = true;
    this.geometry.computeBoundingSphere();
  }

  // The two skins and every point of a cut rim lie in the hull of the
  // six offset corners of their triangle. One separating axis for these
  // hulls suffices. Shrinking any corner afterwards preserves separation.
  private limitLayers(half: number, form?: FormSurface) {
    const { localHalf, room, seamParent: root, clearance, minDot, offsetDir, points, faceNormals } = this;
    room.fill(1);
    this.searchLayers(half, form);
    // At an almost closed crease the outward projection can be smaller
    // than one float ulp. Keep the entire weld on the mid-surface if the
    // actual stored displacement would point through an incident face.
    for (let i = 0; i < this.n; i++) {
      const r = root[i];
      if (minDot[i] >= 0.6 || !localHalf[i] || !room[r]) continue;
      const h = Math.fround(localHalf[i] * room[r]), k = 3*i;
      for (let sign = -1; sign <= 1; sign += 2) {
        const s = sign * h;
        const x = Math.fround(points[k] + s*offsetDir[3*r]) - points[k];
        const y = Math.fround(points[k+1] + s*offsetDir[3*r+1]) - points[k+1];
        const z = Math.fround(points[k+2] + s*offsetDir[3*r+2]) - points[k+2];
        for (let a = this.firstCorner[r]; a >= 0; a = this.nextCorner[a]) {
          const t = a - a%3;
          if (s * (x*faceNormals[t] + y*faceNormals[t+1] + z*faceNormals[t+2]) <= 0) {
            room[r] = 0;
            break;
          }
        }
      }
    }
    for (let i = 0; i < this.n; i++) {
      if (room[root[i]] < 1 && localHalf[i] > 0) {
        localHalf[i] *= room[root[i]];
        clearance.reducedVertices++;
      }
    }
  }

  private limitPair(a: number, b: number, band: number) {
    const { coarse: tri, room, seamParent: root, clearance } = this;
    const scale = this.separation(a, b, band);
    if (scale >= 1) return;
    if (scale === 0) {
      clearance.firstUnresolved ??= [b / 3, a / 3];
      clearance.unresolvedPairs++;
    }
    for (let c = 0; c < 3; c++) {
      const u = root[tri[a+c]], v = root[tri[b+c]];
      room[u] = Math.min(room[u], scale);
      room[v] = Math.min(room[v], scale);
    }
  }

  private searchLayers(half: number, form?: FormSurface) {
    const { points: p, coarse: tri, buckets, nextFace, boxes, room, seamParent: root, clearance, seen, faceNormals: f } = this;
    const planes = form ? (this.planes ??= new Float64Array(tri.length)) : undefined;
    if (this.freeArc.length) half += MAX_SAG;
    const band = 2 * half;
    let x0 = Infinity, y0 = Infinity, z0 = Infinity, x1 = -Infinity, y1 = -Infinity, z1 = -Infinity, span = 0;
    for (let t = 0; t < tri.length; t += 3) {
      const a = 3 * tri[t], b = 3 * tri[t + 1], c = 3 * tri[t + 2];
      for (let k = 0; k < 3; k++) {
        const lo = Math.min(p[a+k], p[b+k], p[c+k]), hi = Math.max(p[a+k], p[b+k], p[c+k]);
        boxes[2*t+k] = lo;
        boxes[2*t+3+k] = hi;
        span = Math.max(span, hi - lo);
      }
      x0 = Math.min(x0, boxes[2*t]); x1 = Math.max(x1, boxes[2*t+3]);
      y0 = Math.min(y0, boxes[2*t+1]); y1 = Math.max(y1, boxes[2*t+4]);
      z0 = Math.min(z0, boxes[2*t+2]); z1 = Math.max(z1, boxes[2*t+5]);
      if (planes) {
        // A cloth triangle often faces many much smaller form triangles.
        // Cache its side of the first separating-axis test once. Keep both
        // extrema because the stored Float32 normal is only approximately perpendicular.
        const x = f[t], y = f[t+1], z = f[t+2];
        const u = x*p[a] + y*p[a+1] + z*p[a+2], v = x*p[b] + y*p[b+1] + z*p[b+2];
        const w = x*p[c] + y*p[c+1] + z*p[c+2];
        planes[t] = Math.min(u,v,w);
        planes[t+1] = Math.max(u,v,w);
        planes[t+2] = half*half*(x*x + y*y + z*z);
      }
    }
    // Insert the padded box in every cell it covers. A cell is wider
    // than any box, so each face needs at most eight links. Shift the
    // grid origin by half the search band to keep lower corners exact.
    const size = Math.max(span + band, (Math.max(x1-x0, y1-y0, z1-z0) + band) / 31) * 1.000001;
    buckets.fill(-1);
    seen.fill(-1);
    for (let a = 0; a < tri.length; a += 3) {
      const l = 2 * a;
      const x = Math.floor((boxes[l]-x0)/size), xEnd = Math.floor((boxes[l+3]-x0+band)/size);
      const y = Math.floor((boxes[l+1]-y0)/size), yEnd = Math.floor((boxes[l+4]-y0+band)/size);
      const z = Math.floor((boxes[l+2]-z0)/size), zEnd = Math.floor((boxes[l+5]-z0+band)/size);
      const a0 = root[tri[a]], a1 = root[tri[a+1]], a2 = root[tri[a+2]];
      let link = 8 * (a / 3);
      for (let k = z; k <= zEnd; k++) for (let j = y; j <= yEnd; j++) for (let i = x; i <= xEnd; i++) {
        const cell = i + 32*j + 1024*k, head = buckets[cell];
        nextFace[link] = head;
        buckets[cell] = link++;
        pairs: for (let h = head; h >= 0; h = nextFace[h]) {
          const face = h >>> 3;
          if (seen[face] === a) continue;
          seen[face] = a;
          const b = 3 * face, r = 2 * b;
          if (boxes[r] > boxes[l+3]+band || boxes[l] > boxes[r+3]+band ||
              boxes[r+1] > boxes[l+4]+band || boxes[l+1] > boxes[r+4]+band ||
              boxes[r+2] > boxes[l+5]+band || boxes[l+2] > boxes[r+5]+band) continue;
          for (let c = b; c < b+3; c++) {
            const v = root[tri[c]];
            if (v === a0 || v === a1 || v === a2) continue pairs;
          }
          this.limitPair(a, b, band);
        }
      }
    }
    if (form && planes) {
      // Query the cloth grid with the displayed form. Its faces need not
      // fit in a cell, and only the cloth may yield to a narrow gap.
      clearance.formChecked = true;
      seen.fill(-1);
      const { points: q, triangles: faces } = form;
      for (let t = 0; t < faces.length; t += 3) {
        const a = 3*faces[t], b = 3*faces[t+1], c = 3*faces[t+2];
        const xl = Math.min(q[a], q[b], q[c]) - half, xh = Math.max(q[a], q[b], q[c]) + half;
        const yl = Math.min(q[a+1], q[b+1], q[c+1]) - half, yh = Math.max(q[a+1], q[b+1], q[c+1]) + half;
        const zl = Math.min(q[a+2], q[b+2], q[c+2]) - half, zh = Math.max(q[a+2], q[b+2], q[c+2]) + half;
        if (xh < x0 || xl > x1 || yh < y0 || yl > y1 || zh < z0 || zl > z1) continue;
        // The grid origin is half a band below the cloth minimum. Cloth
        // entries already include this margin, so query the bare form box.
        const x = Math.max(0, Math.floor((xl-x0+band)/size)), xEnd = Math.min(31, Math.floor((xh-x0)/size));
        const y = Math.max(0, Math.floor((yl-y0+band)/size)), yEnd = Math.min(31, Math.floor((yh-y0)/size));
        const z = Math.max(0, Math.floor((zl-z0+band)/size)), zEnd = Math.min(31, Math.floor((zh-z0)/size));
        for (let k = z; k <= zEnd; k++) for (let j = y; j <= yEnd; j++) for (let i = x; i <= xEnd; i++) {
          for (let h = buckets[i + 32*j + 1024*k]; h >= 0; h = nextFace[h]) {
            const face = h >>> 3, r = 6 * face;
            if (seen[face] === t) continue;
            seen[face] = t;
            if (boxes[r] > xh || boxes[r+3] < xl || boxes[r+1] > yh || boxes[r+4] < yl ||
                boxes[r+2] > zh || boxes[r+5] < zl) continue;
            const l = 3 * face, nx = f[l], ny = f[l+1], nz = f[l+2];
            const u = nx*q[a] + ny*q[a+1] + nz*q[a+2], v = nx*q[b] + ny*q[b+1] + nz*q[b+2];
            const w = nx*q[c] + ny*q[c+1] + nz*q[c+2];
            const gap = Math.max(planes[l]-Math.max(u,v,w), Math.min(u,v,w)-planes[l+1]);
            if (gap > 0 && gap*gap > planes[l+2]) continue;
            const scale = this.separation(l, t, half, form);
            if (scale >= 1) continue;
            if (scale === 0) {
              clearance.firstFormPair ??= [face, t / 3];
              clearance.unresolvedFormPairs++;
            }
            for (let j = 3 * face; j < 3 * face + 3; j++) {
              const u = root[tri[j]];
              room[u] = Math.min(room[u], scale);
            }
          }
        }
      }
    }
  }

  private separation(a: number, b: number, band: number, form?: FormSurface) {
    const { points: p, coarse: tri, faceNormals: f, normals, offsetDir, minDot, seamParent, localHalf } = this;
    const other = form?.points ?? p, faces = form?.triangles ?? tri;
    const radius = (i: number, x: number, y: number, z: number) => {
      const v = tri[i], adjusted = minDot[v] < 0.6;
      const d = adjusted ? offsetDir : normals, k = 3 * (adjusted ? seamParent[v] : v);
      return localHalf[v] * Math.abs(x*d[k] + y*d[k+1] + z*d[k+2]);
    };
    const ax = 3*tri[a], ay = 3*tri[a+1], az = 3*tri[a+2];
    const bx = 3*faces[b], by = 3*faces[b+1], bz = 3*faces[b+2];
    let best = 0, spare = 0;
    const axis = (x: number, y: number, z: number) => {
      const u = x*p[ax] + y*p[ax+1] + z*p[ax+2], v = x*p[ay] + y*p[ay+1] + z*p[ay+2], w = x*p[az] + y*p[az+1] + z*p[az+2];
      const q = x*other[bx] + y*other[bx+1] + z*other[bx+2];
      const r = x*other[by] + y*other[by+1] + z*other[by+2];
      const s = x*other[bz] + y*other[bz+1] + z*other[bz+2];
      const gap = Math.max(Math.min(u,v,w)-Math.max(q,r,s), Math.min(q,r,s)-Math.max(u,v,w));
      if (gap <= 0) return false;
      if (gap*gap > band*band*(x*x+y*y+z*z)) return true;
      const width = (t: number) => Math.max(radius(t,x,y,z), radius(t+1,x,y,z), radius(t+2,x,y,z));
      const reach = width(a) + (form ? 0 : width(b));
      if (gap > reach) {
        if (!this.freeArc.length) return true;
        // The straight, offset triangles already clear. Split the remaining
        // projected gap between movable surfaces with a rounding margin.
        best = 1;
        spare = Math.max(spare, (form ? 0.98 : 0.49) * (gap - reach) / length3(x, y, z));
        return spare >= MAX_SAG;
      }
      best = Math.max(best, 0.98 * gap / reach);
      return false;
    };
    if (axis(f[a], f[a+1], f[a+2])) return 1;
    let nx = f[b], ny = f[b+1], nz = f[b+2];
    if (form) {
      const u = other[by]-other[bx], v = other[by+1]-other[bx+1], w = other[by+2]-other[bx+2];
      const l = other[bz]-other[bx], m = other[bz+1]-other[bx+1], n = other[bz+2]-other[bx+2];
      nx = v*n-w*m; ny = w*l-u*n; nz = u*m-v*l;
    }
    if (axis(nx, ny, nz)) return 1;
    // In-plane edge normals also separate coplanar, disjoint triangles.
    for (let i = 0; i < 6; i++) {
      const t = i < 3 ? a : b, indices = i < 3 ? tri : faces, points = i < 3 ? p : other;
      const u = 3*indices[t+i%3], v = 3*indices[t+(i+1)%3];
      const x = points[v]-points[u], y = points[v+1]-points[u+1], z = points[v+2]-points[u+2];
      if (i >= 3) {
        if (axis(y*nz-z*ny, z*nx-x*nz, x*ny-y*nx)) return 1;
        continue;
      }
      if (axis(y*f[a+2]-z*f[a+1], z*f[a]-x*f[a+2], x*f[a+1]-y*f[a])) return 1;
      for (let j = 0; j < 3; j++) {
        const c = 3*faces[b+j], d = 3*faces[b+(j+1)%3];
        const l = other[d]-other[c], m = other[d+1]-other[c+1], n = other[d+2]-other[c+2];
        if (axis(y*n-z*m, z*l-x*n, x*m-y*l)) return 1;
      }
    }
    if (this.freeArc.length) {
      for (let j = 0; j < (form ? 3 : 6); j++) {
        const r = seamParent[tri[j < 3 ? a+j : b+j-3]];
        this.freeArc[r] = Math.min(this.freeArc[r], spare);
      }
    }
    return best;
  }

  // Positive face projections alone allow an open fan to wind more than
  // once. Project along the proposed offset. If another sector contains the
  // outgoing ray, include the missing sector as a constraint on the axis.
  private openFold(i: number, incoming: number, outgoing: number, alignment: number) {
    const { points: p, coarse, seamParent, firstCorner, nextCorner, faceNormals, minDot } = this;
    const d = minDot[i] < 0.6 ? this.offsetDir : this.normals;
    const a = 3*i, b = 3*outgoing;
    const x = p[b]-p[a], y = p[b+1]-p[a+1], z = p[b+2]-p[a+2];
    const nx = y*d[a+2]-z*d[a+1], ny = z*d[a]-x*d[a+2], nz = x*d[a+1]-y*d[a];
    const side = (v: number) => nx*(p[3*v]-p[a]) + ny*(p[3*v+1]-p[a+1]) + nz*(p[3*v+2]-p[a+2]);
    for (let k = firstCorner[i]; k >= 0; k = nextCorner[k]) {
      const t = k - k%3, u = seamParent[coarse[t+(k+1)%3]], v = seamParent[coarse[t+(k+2)%3]];
      if (u === outgoing || side(u) < 0 || side(v) > 0) continue;
      const c = 3*incoming, s = p[c]-p[a], r = p[c+1]-p[a+1], w = p[c+2]-p[a+2];
      const fx = r*z-w*y, fy = w*x-s*z, fz = s*y-r*x, len = Math.hypot(fx, fy, fz);
      if (len <= 1e-12) return 0;
      const extra = coarse.length;
      faceNormals[extra] = fx/len; faceNormals[extra+1] = fy/len; faceNormals[extra+2] = fz/len;
      nextCorner[extra] = firstCorner[i];
      // Blending back toward the lighting normal could close the cut again.
      minDot[i] = -1;
      return this.foldDirection(i, extra);
    }
    return alignment;
  }

  // At a crease a large triangle can pull the shading normal behind a smaller
  // neighbour. Search for a common outward direction across the welded fan.
  // Minimize |d| subject to dot(d, face) >= 1. After normalization this
  // maximizes the least outward projection. A violated plane is active at
  // the new minimum. Recheck preceding constraints on that plane, then on
  // the line where two planes meet. Three active planes determine a point.
  private foldDirection(i: number, head = this.firstCorner[i]) {
    const { normals, faceNormals: f, nextCorner, offsetDir, minDot } = this;
    const o = 3 * i, original = minDot[i];
    let x = 0, y = 0, z = 0;
    const projection = (p: number) => x * f[p] + y * f[p + 1] + z * f[p + 2];
    fan: for (let a = head; a >= 0; a = nextCorner[a]) {
      const p = a - a % 3;
      if (projection(p) >= 1 - 1e-7) continue;
      x = f[p]; y = f[p + 1]; z = f[p + 2];
      for (let b = head; b !== a; b = nextCorner[b]) {
        const q = b - b % 3;
        if (projection(q) >= 1 - 1e-7) continue;
        x = f[p] + f[q]; y = f[p + 1] + f[q + 1]; z = f[p + 2] + f[q + 2];
        const scale = (x * x + y * y + z * z) / 2;
        if (scale < 1e-12) break fan;
        x /= scale; y /= scale; z /= scale;
        for (let c = head; c !== b; c = nextCorner[c]) {
          const r = c - c % 3;
          if (projection(r) >= 1 - 1e-7) continue;
          const ux = f[q] - f[p], uy = f[q + 1] - f[p + 1], uz = f[q + 2] - f[p + 2];
          const vx = f[r] - f[p], vy = f[r + 1] - f[p + 1], vz = f[r + 2] - f[p + 2];
          x = uy * vz - uz * vy; y = uz * vx - ux * vz; z = ux * vy - uy * vx;
          const d = projection(p);
          if (Math.abs(d) < 1e-12) break fan;
          x /= d; y /= d; z /= d;
        }
      }
    }
    const len = Math.hypot(x, y, z) || 1;
    x /= len; y /= len; z /= len;
    // Recheck the whole fan even on singular or infeasible input.
    let best = 1;
    for (let k = head; k >= 0; k = nextCorner[k]) best = Math.min(best, projection(k - k % 3));
    const w = best > original ? Math.min(1, (0.6 - original) / 0.45) : 0;
    offsetDir[o] = normals[o] + w * (x - normals[o]);
    offsetDir[o + 1] = normals[o + 1] + w * (y - normals[o + 1]);
    offsetDir[o + 2] = normals[o + 2] + w * (z - normals[o + 2]);
    return original + w * (best - original);
  }

  dispose() { this.geometry.dispose(); }
}
