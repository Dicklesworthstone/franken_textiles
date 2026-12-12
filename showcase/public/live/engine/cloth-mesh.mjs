// Cloth model helpers for the live engine: build the production solver's discretisation (constant-strain
// membrane triangles with shape-function gradients, cotangent bending hinges, lumped masses) from flat rest
// coordinates, in the layout that `WebDrapeSession.live_export` writes for real garments. Ports of
// crates/ftx-drape/src/elements.rs `MembraneElement::new`, `Hinge::from_rest_triangles` (isometric case) and
// `Membrane::orthotropic`. Garments come from the exported production model.

/** Preview compression ratios are model assumptions. Use the same rule in the
 * worker and GPU preview, leaving mixed materials and baked softening alone. */
export function legacyCompression(header) {
  if ((header.compression_model ?? "axis_aligned") !== "axis_aligned" ||
      !header.materials?.every(m => (m.compression?.[0] ?? 1) >= .99 && (m.compression?.[1] ?? 1) >= .99)) return null;
  const grams = header.source?.fabric?.areal_g_m2;
  const b = header.bending ?? 1e-5;
  if (grams == null) return b >= 2e-4 ? .16 : b >= 7e-5 ? .06 : b < 2e-5 ? .04 : .05;
  return grams >= 650 && b >= 2e-4 ? .16 : grams >= 300 && b >= 7e-5 ? .06 : grams < 160 ? .04 : .05;
}

/** Never change checkpoint contact settings on resume. The posed copy can
 * request a new offset after the original state has been restored. */
export function upgradedSessionSettings(header, base) {
  const s = { ...base };
  const comp = legacyCompression(header);
  if (!s.compression_model && comp !== null) {
    s.compression_model = "principal";
    s.compression = comp;
  }
  if (!s.bending_model && (header.bending_model ?? "quadratic") !== "discrete_shells") {
    s.bending_model = "discrete_shells";
  }
  return s;
}

/** Plane-stress stiffness (Voigt e11, e22, g12) from warp/weft moduli (N/m), Poisson ratio and shear (N/m). */
export function orthotropic(e1, e2, nu12, g12, compression = 1, transition = 1e-3) {
  const nu21 = (nu12 * e2) / e1;
  const d = 1 - nu12 * nu21;
  return {
    q: [[e1 / d, (nu12 * e2) / d, 0], [(nu12 * e2) / d, e2 / d, 0], [0, 0, g12]],
    compression: [compression, compression],
    transition,
  };
}

function cot(ax, ay, bx, by) {
  return (ax * bx + ay * by) / Math.abs(ax * by - ay * bx);
}

/**
 * Build a model from rest coordinates (uv, metres, material frame) and positions.
 * @param {Float64Array|number[]} uv 2n rest coordinates
 * @param {Float64Array|number[]} x 3n positions
 * @param {Uint32Array|number[]} tris 3T vertex indices
 * @param {{density:number, material:object, bending:number}} fabric density kg/m², bending N·m
 */
export function buildModel(uv, x, tris, fabric) {
  const n = x.length / 3;
  const T = tris.length / 3;
  const triArea = new Float32Array(T);
  const triG = new Float32Array(6 * T);
  const mass = new Float32Array(n);
  for (let t = 0; t < T; t++) {
    const [a, b, c] = [tris[3 * t], tris[3 * t + 1], tris[3 * t + 2]];
    const d1x = uv[2 * b] - uv[2 * a], d1y = uv[2 * b + 1] - uv[2 * a + 1];
    const d2x = uv[2 * c] - uv[2 * a], d2y = uv[2 * c + 1] - uv[2 * a + 1];
    const det = d1x * d2y - d2x * d1y;
    if (!Number.isFinite(det) || det === 0) throw new Error(`degenerate rest triangle ${t}`);
    const g1 = [d2y / det, -d2x / det];
    const g2 = [-d1y / det, d1x / det];
    const g0 = [-g1[0] - g2[0], -g1[1] - g2[1]];
    triG.set([g0[0], g0[1], g1[0], g1[1], g2[0], g2[1]], 6 * t);
    triArea[t] = 0.5 * Math.abs(det);
    for (const v of [a, b, c]) mass[v] += (fabric.density * triArea[t]) / 3;
  }
  // Interior edges -> hinges [e0, e1, opposite in first, opposite in second].
  const edgeMap = new Map();
  for (let t = 0; t < T; t++) {
    for (let e = 0; e < 3; e++) {
      const i = tris[3 * t + e], j = tris[3 * t + ((e + 1) % 3)], o = tris[3 * t + ((e + 2) % 3)];
      const key = i < j ? `${i},${j}` : `${j},${i}`;
      const list = edgeMap.get(key) ?? [];
      list.push({ i, j, o });
      edgeMap.set(key, list);
    }
  }
  const hinges = [], hingeK = [], hingeWeight = [];
  const p = v => [uv[2 * v], uv[2 * v + 1]];
  for (const list of edgeMap.values()) {
    if (list.length !== 2) continue;
    const [f, s] = list;
    const a = f.i, b = f.j;
    const [ax, ay] = p(a), [bx, by] = p(b), [ox, oy] = p(f.o), [qx, qy] = p(s.o);
    const ex = bx - ax, ey = by - ay;
    const geom = (oX, oY) => [cot(ex, ey, oX - ax, oY - ay), cot(-ex, -ey, oX - bx, oY - by),
      0.5 * Math.abs(ex * (oY - ay) - ey * (oX - ax))];
    const [start0, end0, a0] = geom(ox, oy);
    const [start1, end1, a1] = geom(qx, qy);
    if (!(a0 > 0 && a1 > 0)) continue;
    hinges.push(a, b, f.o, s.o);
    hingeK.push(end0 + end1, start0 + start1, -start0 - end0, -start1 - end1);
    hingeWeight.push(1 / (a0 + a1));
  }
  return {
    n, x: Float32Array.from(x), v: new Float32Array(3 * n), mass,
    tris: Uint32Array.from(tris), triArea, triG, triMat: new Uint32Array(T),
    materials: [fabric.material],
    hinges: Uint32Array.from(hinges), hingeK: Float32Array.from(hingeK), hingeWeight: Float32Array.from(hingeWeight),
    bending: fabric.bending,
  };
}

/** A regular sheet nx × ny with spacing h (m), lying flat at height z0, centred on (cx, cy). */
export function sheet(nx, ny, h, { cx = 0, cy = 0, z0 = 0 } = {}) {
  const uv = [], x = [], tris = [];
  for (let j = 0; j < ny; j++) {
    for (let i = 0; i < nx; i++) {
      const u = (i - (nx - 1) / 2) * h, w = (j - (ny - 1) / 2) * h;
      uv.push(u, w);
      x.push(cx + u, cy + w, z0);
    }
  }
  for (let j = 0; j + 1 < ny; j++) {
    for (let i = 0; i + 1 < nx; i++) {
      const a = j * nx + i, b = a + 1, c = a + nx, d = c + 1;
      if ((i + j) % 2 === 0) tris.push(a, b, d, a, d, c); else tris.push(a, b, c, b, d, c);
    }
  }
  return { uv, x, tris };
}

/** Mesh edges (unique, i<j) from triangles, for the NeDO graph. */
export function meshEdges(tris) {
  const seen = new Set();
  const edges = [];
  for (let t = 0; t < tris.length; t += 3) {
    for (let e = 0; e < 3; e++) {
      const i = tris[t + e], j = tris[t + ((e + 1) % 3)];
      const key = i < j ? i * 4294967296 + j : j * 4294967296 + i;
      if (!seen.has(key)) { seen.add(key); edges.push(i < j ? [i, j] : [j, i]); }
    }
  }
  return edges;
}
