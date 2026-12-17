import * as THREE from "three";

// A baked posable form (ftx-posable-body/1) as the pages draw it: the displayed surface, each arm's samples and
// each pose channel's samples, posed exactly as the browser's posing session interpolates them. Shared by the
// posing room (PoseScene) and the sundress page's recorded sit (SitStage).

export type Arm = { indices: Uint32Array; offsets: Float32Array[] };
/** A pose channel of the baked form (a trunk bend, turn or side bend; a sit): its sampled values and displacements. */
export type Channel = Arm & { name: string; values: number[]; base: number };
export type Form = {
  base: Float32Array; triangles: Uint32Array; angles: number[]; arms: [Arm, Arm];
  /** Pose channels beyond the arms, in the header's order (empty for a form baked without them). */
  channels: Channel[];
  /** Native-order pose accumulation, reused before one final conversion to displayed f32 coordinates. */
  poseScratch: Float64Array;
  shoulders: [THREE.Vector3, THREE.Vector3]; floorMm: number; cutMm: number | null; baseDeg: number;
  /** Side-neck point above the floor (mm): the form ends a little above it, under a cap, like the films' forms. */
  neckMm: number;
};

/** Solver frame (z up, the wearer facing -y) to three.js (y up, the wearer facing +z). */
export function toThree(source: ArrayLike<number>, target: Float32Array = new Float32Array(source.length)) {
  for (let i = 0; i < source.length; i += 3) {
    target[i] = source[i]; target[i + 1] = source[i + 2]; target[i + 2] = -source[i + 1];
  }
  return target;
}

/** A full display surface on the same rig as the dress form. The dress shell keeps
 * its inset torso. Restore the head and fingers where that inset erases detail.
 * Bind the blend in the rest pose so lifting an arm never changes it. */
export function fullFigure(display: { base: Float32Array; tris: Uint32Array; k: number; bones: Uint32Array; weights: Float32Array },
  bones: readonly { name: string }[], neckCut: number) {
  return figureSurface(display.base, display.tris, neckCut, v => {
    let hand = 0, tip = 0;
    for (let j = v * display.k; j < (v + 1) * display.k; j++) {
      if (!display.weights[j]) continue;
      const name = bones[display.bones[j]].name;
      if (/^(wrist|finger|metacarpal)/.test(name)) hand += display.weights[j];
      if (/^finger\d-3/.test(name)) tip += display.weights[j];
    }
    return { hand, tip };
  });
}

/** The standing and seated sundress recordings share one adult rest mesh. There are
 * no bone weights in a replay. In this pose the hands hang outside the hips,
 * so blend from the wrist to the palm without downloading the live rig. */
export function recordedSundress(base: Float32Array, tris: Uint32Array) {
  // The reference form's side neck point plus 30 mm, in solver coordinates.
  return figureSurface(base, tris, .579, v => {
    const out = THREE.MathUtils.smoothstep(Math.abs(base[3*v]), .30, .35);
    const down = -base[3*v+2];
    return { hand: out * THREE.MathUtils.smoothstep(down, -.025, .055),
      tip: out * THREE.MathUtils.smoothstep(down, .13, .21) };
  });
}

export function skinMaterial() {
  return new THREE.MeshPhysicalMaterial({ vertexColors: true, roughness: .56, specularIntensity: .38 });
}

function figureSurface(base: Float32Array, tris: Uint32Array, neckCut: number,
  weights: (v: number) => { hand: number; tip: number }) {
  const geometry = new THREE.BufferGeometry();
  const xyz = new Float32Array(base.length);
  const points = new THREE.BufferAttribute(xyz, 3);
  const colour = new Float32Array(xyz.length), detail = new Float32Array(points.count);
  for (let v = 0; v < points.count; v++) {
    const { hand, tip } = weights(v);
    const head = THREE.MathUtils.smoothstep(base[3*v+2], neckCut - .035, neckCut);
    detail[v] = Math.max(head, Math.min(1, hand));
    colour.set([1, 1 - .06 * hand - .1 * tip, 1 - .08 * hand - .1 * tip], v * 3);
  }
  geometry.setAttribute("position", points);
  geometry.setAttribute("color", new THREE.BufferAttribute(colour, 3));
  geometry.setIndex(new THREE.BufferAttribute(tris, 1));
  function pose(skin: Float32Array, inset: Float32Array) {
    // Raw skinned rows are z-up. The inset form is y-up and may include an appended neck ring.
    toThree(skin, xyz);
    for (let v = 0; v < detail.length; v++) {
      for (let i = 3*v; i < 3*v+3; i++) xyz[i] = THREE.MathUtils.lerp(inset[i], xyz[i], detail[v]);
    }
    points.needsUpdate = true;
    geometry.computeVertexNormals();
    geometry.computeBoundingSphere();
  }
  return { geometry, pose };
}

/** The baked form at `stem` (`.json` header, `.bin.gz` arrays) as the page needs it. */
export async function readForm(stem: string): Promise<Form> {
  const [header, packed] = await Promise.all([
    fetch(stem + ".json").then(r => { if (!r.ok) throw Error("Could not load the form"); return r.json(); }),
    fetch(stem + ".bin.gz").then(r => { if (!r.ok || !r.body) throw Error("Could not load the form"); return r.body; }),
  ]);
  const bytes = await new Response(packed.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
  const array = (name: string) => {
    const entry = header.arrays[name];
    return entry.dtype === "u32" ? new Uint32Array(bytes, entry.offset, entry.count) : new Float32Array(bytes, entry.offset, entry.count);
  };
  const angles: number[] = header.arm_angles_deg;
  const base = array("display_vertices") as Float32Array;
  const arm = (side: string): Arm => {
    const indices = array(`${side}_display_indices`) as Uint32Array, all = array(`${side}_display_offsets`) as Float32Array;
    const stride = indices.length * 3;
    return { indices, offsets: angles.map((_, s) => all.subarray(s * stride, (s + 1) * stride)) };
  };
  const shoulder = (part: string) => { const o = header.frames[part].origin; return new THREE.Vector3(o[0] / 1000, o[2] / 1000, -o[1] / 1000); };
  const channels: Channel[] = (header.channels ?? []).map((c: { name: string; values: number[]; base: number }) => {
    const indices = array(`channel_${c.name}_display_indices`) as Uint32Array, all = array(`channel_${c.name}_display_offsets`) as Float32Array;
    const stride = indices.length * 3;
    return { name: c.name, values: c.values, base: c.base, indices, offsets: c.values.map((_, s) => all.subarray(s * stride, (s + 1) * stride)) };
  });
  return {
    base, poseScratch: new Float64Array(base.length), triangles: array("display_triangles") as Uint32Array, angles,
    arms: [arm("left"), arm("right")], shoulders: [shoulder("arm_L"), shoulder("arm_R")], channels,
    floorMm: header.floor_mm, cutMm: header.trunk_cut_above_floor_mm ?? null, baseDeg: header.base_arm_deg,
    neckMm: header.landmarks.torso.snp,
  };
}

/** The form's displayed surface with the arms at these angles and each pose channel at its value (`extra`, the
 *  form's channel order; a missing value is the channel's base), as the session interpolates its samples. */
export function posed(form: Form, left: number, right: number, extra: number[] = [], out = new Float32Array(form.base.length)) {
  const { angles, poseScratch } = form;
  poseScratch.set(form.base);
  const parts: [Arm, number, number[]][] = [[form.arms[0], left, angles], [form.arms[1], right, angles],
    ...form.channels.map((c, k) => [c, extra[k] ?? c.base, c.values] as [Arm, number, number[]])];
  for (const [arm, value, samples] of parts) {
    const a = THREE.MathUtils.clamp(value, samples[0], samples[samples.length - 1]);
    let upper = samples.findIndex(x => x >= a);
    upper = Math.max(1, upper < 0 ? samples.length - 1 : upper);
    const t = (a - samples[upper - 1]) / (samples[upper] - samples[upper - 1]);
    const from = arm.offsets[upper - 1], to = arm.offsets[upper];
    for (let k = 0; k < arm.indices.length; k++) {
      const v = arm.indices[k] * 3;
      for (let c = 0; c < 3; c++) poseScratch[v + c] = poseScratch[v + c] + from[k * 3 + c] * (1 - t) + to[k * 3 + c] * t;
    }
  }
  out.set(poseScratch);
  return out;
}
