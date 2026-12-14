// The form's skeleton in the browser: parse the rig that showcase/scripts/bake-posable-body.rs writes with `rig`
// (header `rig`, schema ftx-live-rig/1), forward kinematics exactly as ftx-body (kinematics.rs:
// forward_kinematics), and linear blend skinning with the bake's derived-vertex pass.
//
// Affine transforms are {m: Float64Array(9) row-major, t: [x, y, z]}. For bone j: M_j = rest_j · delta_j;
// pose_j = rest_0⁻¹ · M_j for the root, else T_parent · M_j; T_j = pose_j · rest_j⁻¹ (rigid inverse). A surface row
// r is Σ_s w[r·k+s] · T_{bone[r·k+s]} applied to rest_xyz[r]; then each derived vertex is replaced by its
// coefficient combination of rows (cap centres and points the bake's cut made).

export const identity = () => ({ m: new Float64Array([1, 0, 0, 0, 1, 0, 0, 0, 1]), t: [0, 0, 0] });

export function fromRows(rows) {
  return { m: new Float64Array([rows[0][0], rows[0][1], rows[0][2], rows[1][0], rows[1][1], rows[1][2], rows[2][0], rows[2][1], rows[2][2]]),
    t: [rows[0][3], rows[1][3], rows[2][3]] };
}

export function mul3(a, b) {
  const o = new Float64Array(9);
  for (let r = 0; r < 3; r++) for (let c = 0; c < 3; c++) o[3 * r + c] = a[3 * r] * b[c] + a[3 * r + 1] * b[3 + c] + a[3 * r + 2] * b[6 + c];
  return o;
}
export function mulv(m, v) {
  return [m[0] * v[0] + m[1] * v[1] + m[2] * v[2], m[3] * v[0] + m[4] * v[1] + m[5] * v[2], m[6] * v[0] + m[7] * v[1] + m[8] * v[2]];
}
export function transpose3(m) { return new Float64Array([m[0], m[3], m[6], m[1], m[4], m[7], m[2], m[5], m[8]]); }
/** a · b (apply b first). */
export function compose(a, b) {
  const t = mulv(a.m, b.t);
  return { m: mul3(a.m, b.m), t: [t[0] + a.t[0], t[1] + a.t[1], t[2] + a.t[2]] };
}
export function rigidInverse(a) {
  const mt = transpose3(a.m);
  const t = mulv(mt, a.t);
  return { m: mt, t: [-t[0], -t[1], -t[2]] };
}
export function apply(a, p) { const q = mulv(a.m, p); return [q[0] + a.t[0], q[1] + a.t[1], q[2] + a.t[2]]; }

/** Rotation matrix about a unit axis by angle (rad). */
export function axisAngle(axis, angle) {
  const [x, y, z] = axis, c = Math.cos(angle), s = Math.sin(angle), k = 1 - c;
  return new Float64Array([c + x * x * k, x * y * k - z * s, x * z * k + y * s,
    y * x * k + z * s, c + y * y * k, y * z * k - x * s,
    z * x * k - y * s, z * y * k + x * s, c + z * z * k]);
}

// Live exports store 32-bit words relative to the supplied byte range.
// Buffer.slice() aliases the original storage, even at an unaligned offset.
export function liveArrayReader(bin, arrays) {
  const bytes = bin.byteOffset % 4 === 0 ? bin : new Uint8Array(bin);
  return (name, Type) => {
    const a = arrays[name];
    if (!a) return null;
    const { offset, count } = a;
    if (!Number.isSafeInteger(offset) || offset < 0 || offset % Type.BYTES_PER_ELEMENT !== 0 ||
        !Number.isSafeInteger(count) || count < 0 || count > (bytes.byteLength - offset) / Type.BYTES_PER_ELEMENT) {
      throw new RangeError(`Invalid live array range for ${name}`);
    }
    return new Type(bytes.buffer, bytes.byteOffset + offset, count);
  };
}

/** Parse a rigged posable body (header object, binary Uint8Array). */
export function parseRig(header, bin) {
  const rig = header.rig;
  if (!rig || rig.schema !== "ftx-live-rig/1") throw new Error("body has no ftx-live-rig/1 rig");
  const view = liveArrayReader(bin, header.arrays);
  const bones = rig.bones.map(b => ({ name: b.name, parent: b.parent, rest: fromRows(b.rest) }));
  const surfaces = {};
  for (const name of Object.keys(rig.surfaces)) {
    surfaces[name] = {
      base: view(`${name}_vertices`, Float32Array),
      tris: view(`${name}_triangles`, Uint32Array),
      rest: view(`rig_${name}_rest_xyz`, Float32Array),
      bones: view(`rig_${name}_bones`, Uint32Array),
      weights: view(`rig_${name}_weights`, Float32Array),
      derived: view(`rig_${name}_derived`, Uint32Array),
      derivedPtr: view(`rig_${name}_derived_ptr`, Uint32Array),
      derivedSrc: view(`rig_${name}_derived_src`, Uint32Array),
      derivedCoef: view(`rig_${name}_derived_coef`, Float32Array),
      vertices: rig.surfaces[name].vertices,
      rows: rig.surfaces[name].rows,
      k: rig.k,
    };
  }
  return {
    bones,
    parents: bones.map(b => b.parent),
    byName: Object.fromEntries(bones.map((b, i) => [b.name, i])),
    baseDeltas: rig.base_deltas.map(fromRows),
    sampleDeltas: rig.sample_deltas,
    surfaces,
    k: rig.k,
  };
}

/** World pose and skinning transform of every bone (ftx_body::kinematics::forward_kinematics). */
export function forwardKinematics(rig, deltas) {
  const n = rig.bones.length;
  const poses = new Array(n), transforms = new Array(n);
  const inv0 = rigidInverse(rig.bones[0].rest);
  for (let j = 0; j < n; j++) {
    const m = compose(rig.bones[j].rest, deltas[j]);
    const p = rig.parents[j];
    const pose = p < 0 ? compose(inv0, m) : compose(transforms[p], m);
    poses[j] = pose;
    transforms[j] = compose(pose, rigidInverse(rig.bones[j].rest));
  }
  return { poses, transforms };
}

/** Bone transforms packed as 3 vec4 rows per bone (f32) for the GPU skinning kernel. */
export function packTransforms(transforms) {
  const out = new Float32Array(12 * transforms.length);
  transforms.forEach((a, j) => {
    out.set([a.m[0], a.m[1], a.m[2], a.t[0], a.m[3], a.m[4], a.m[5], a.t[1], a.m[6], a.m[7], a.m[8], a.t[2]], 12 * j);
  });
  return out;
}

/** Directed crossing of the +X ray from p with one posed triangle. Sum over a
 * closed, oriented collision surface to get its winding at p. Half-open projected
 * edges count a shared diagonal once and cancel paired hits at a silhouette. */
export function rayCrossing(body, tris, t, p) {
  const a = 3 * tris[3 * t], b = 3 * tris[3 * t + 1], c = 3 * tris[3 * t + 2];
  const ay = body[a + 1] - p[1], az = body[a + 2] - p[2];
  const by = body[b + 1] - p[1], bz = body[b + 2] - p[2];
  const cy = body[c + 1] - p[1], cz = body[c + 2] - p[2];
  const u = by * cz - bz * cy, v = cy * az - cz * ay, w = ay * bz - az * by;
  const sign = Math.sign(u + v + w);
  const owns = (d, y, z) => d !== 0 ? sign * d > 0 : sign * (z || y) > 0;
  if (!sign || !owns(u, cy - by, cz - bz) || !owns(v, ay - cy, az - cz) || !owns(w, by - ay, bz - az)) return 0;
  const x = u * (body[a] - p[0]) + v * (body[b] - p[0]) + w * (body[c] - p[0]);
  return sign * x > 0 ? sign : 0;
}

/** CPU skinning of a surface (positions of its `vertices`, f32 xyz). */
export function skin(surface, transforms) {
  const { rows, k, rest, bones, weights } = surface;
  const pos = new Float64Array(3 * rows);
  for (let r = 0; r < rows; r++) {
    const px = rest[3 * r], py = rest[3 * r + 1], pz = rest[3 * r + 2];
    let x = 0, y = 0, z = 0;
    for (let s = 0; s < k; s++) {
      const w = weights[r * k + s];
      if (w === 0) continue;
      const a = transforms[bones[r * k + s]];
      const m = a.m;
      x += w * (m[0] * px + m[1] * py + m[2] * pz + a.t[0]);
      y += w * (m[3] * px + m[4] * py + m[5] * pz + a.t[1]);
      z += w * (m[6] * px + m[7] * py + m[8] * pz + a.t[2]);
    }
    pos[3 * r] = x; pos[3 * r + 1] = y; pos[3 * r + 2] = z;
  }
  applyDerived(surface, pos);
  return Float32Array.from(pos.subarray(0, 3 * surface.vertices));
}

/** Replace each derived vertex by its combination of rows (in place, xyz rows). */
export function applyDerived(surface, pos) {
  const { derived, derivedPtr, derivedSrc, derivedCoef } = surface;
  if (!derived) return;
  const out = new Float64Array(3 * derived.length);
  for (let i = 0; i < derived.length; i++) {
    let x = 0, y = 0, z = 0;
    for (let j = derivedPtr[i]; j < derivedPtr[i + 1]; j++) {
      const c = derivedCoef[j], s = derivedSrc[j];
      x += c * pos[3 * s]; y += c * pos[3 * s + 1]; z += c * pos[3 * s + 2];
    }
    out[3 * i] = x; out[3 * i + 1] = y; out[3 * i + 2] = z;
  }
  for (let i = 0; i < derived.length; i++) {
    const d = derived[i];
    pos[3 * d] = out[3 * i]; pos[3 * d + 1] = out[3 * i + 1]; pos[3 * d + 2] = out[3 * i + 2];
  }
}
