// Posing the form by dragging: joints with anatomical degrees of freedom and limits, solved by damped least squares.
//
// Every degree of freedom is a rotation, relative to the baked base pose, about an axis fixed in the parent bone's
// frame: for bone j with base world rotation Q_j = rest_j·Dbase_j and parent world rotation P, the posed bone is
// P · A_j · Q_j with A_j = Π R(axis_k, θ_k) (axes in the parent's frame, taken from the base pose: "forward" raises a
// limb towards the wearer's front, "outward" away from the body's midline, "twist" turns a bone about itself). So
// delta_j = rest_jᵀ · A_j · rest_j · Dbase_j, and forward kinematics is ftx-body's.
// A spine or neck degree of freedom is spread evenly over its bones (as ftx-body TorsoPose spreads trunk channels).
// The grabbed point (on any bone) follows the pointer: the solver moves the joints between that bone and its chain
// root (clavicle for an arm, pelvis for a leg, the root for trunk and head), each frame, within limits, at most
// `maxSpeed` rad/s per degree of freedom, so the body never outruns the cloth. Measured against the production solver
// (docs/live-cloth-plan.md, "Checked against production"): the bolero's arms swung to 130° at 3.2 rad/s tangled the
// jacket in both solvers (77 cloth edges through the cloth in production, which has no cloth-cloth contact for it; 562
// live). At 1 rad/s to 90° and back, near the posing room's own 50°/s, production kept 2 and the live figure none, and
// above about 95° production itself threw the cloth about at 8-11 m/s. Shoulders therefore stop at 60° outward of the
// base pose (95° on the child form), and the presets stay inside it.

import { apply, axisAngle, compose, forwardKinematics, mul3, mulv, rigidInverse as rigidInv, transpose3 } from "./rig.mjs";

const DEG = Math.PI / 180;

// Degrees of freedom per joint group: [name, bones, kind, min°, max°]. kind: forward | outward | twist | up.
// Ranges are relative to the baked base pose (the child form is baked with the arms 35° from vertical).
export const JOINTS = {
  shoulderL: { bones: ["upperarm01.L"], chain: "armL", dofs: [["outward", -25, 60], ["forward", -40, 110], ["twist", -50, 50]] },
  shoulderR: { bones: ["upperarm01.R"], chain: "armR", dofs: [["outward", -25, 60], ["forward", -40, 110], ["twist", -50, 50]] },
  elbowL: { bones: ["lowerarm01.L"], chain: "armL", dofs: [["forward", 0, 140]] },
  elbowR: { bones: ["lowerarm01.R"], chain: "armR", dofs: [["forward", 0, 140]] },
  wristL: { bones: ["wrist.L"], chain: "armL", dofs: [["forward", -50, 50]] },
  wristR: { bones: ["wrist.R"], chain: "armR", dofs: [["forward", -50, 50]] },
  hipL: { bones: ["upperleg01.L"], chain: "legL", dofs: [["forward", -20, 110], ["outward", -15, 40], ["twist", -30, 30]] },
  hipR: { bones: ["upperleg01.R"], chain: "legR", dofs: [["forward", -20, 110], ["outward", -15, 40], ["twist", -30, 30]] },
  kneeL: { bones: ["lowerleg01.L"], chain: "legL", dofs: [["backward", 0, 135]] },
  kneeR: { bones: ["lowerleg01.R"], chain: "legR", dofs: [["backward", 0, 135]] },
  spine: { bones: ["spine05", "spine04", "spine03", "spine02", "spine01"], chain: "trunk", dofs: [["forward", -15, 60], ["side", -30, 30], ["twist", -22, 22]] },
  neck: { bones: ["neck01", "neck02", "neck03"], chain: "trunk", dofs: [["forward", -35, 45], ["side", -30, 30], ["twist", -55, 55]] },
};
const CHAIN_OF = [[/\.L$/, /upperarm|lowerarm|wrist|metacarpal|finger|thumb|hand/, "armL"], [/\.R$/, /upperarm|lowerarm|wrist|metacarpal|finger|thumb|hand/, "armR"],
  [/\.L$/, /upperleg|lowerleg|foot|toe/, "legL"], [/\.R$/, /upperleg|lowerleg|foot|toe/, "legR"]];

function normalize(v) { const l = Math.hypot(v[0], v[1], v[2]) || 1; return [v[0] / l, v[1] / l, v[2] / l]; }
function cross(a, b) { return [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]; }
function sub(a, b) { return [a[0] - b[0], a[1] - b[1], a[2] - b[2]]; }

export class Poser {
  /** @param {object} rig parseRig() output */
  constructor(rig, { maxSpeed = 1 } = {}) {
    this.rig = rig;
    this.maxSpeed = maxSpeed; // rad/s per degree of freedom (≈ 57°/s)
    const base = forwardKinematics(rig, rig.baseDeltas);
    this.basePoses = base.poses;
    const head = j => base.poses[j].t;
    const sideOf = name => (/\.L$/.test(name) ? "L" : /\.R$/.test(name) ? "R" : "");
    // Where a group's last bone leads: the mean head of its children on the same side (spine01 -> neck01, not the
    // first-listed clavicle.L; a wrist -> the middle of its metacarpals and thumb), or its own head at a chain's end.
    const tipOf = j => {
      const kids = rig.parents.flatMap((p, k) => (p === j ? [k] : []));
      const same = kids.filter(k => sideOf(rig.bones[k].name) === sideOf(rig.bones[j].name));
      const use = same.length ? same : kids;
      if (!use.length) return head(j);
      const s = [0, 0, 0];
      for (const k of use) for (let a = 0; a < 3; a++) s[a] += head(k)[a] / use.length;
      return s;
    };
    // The wearer faces −y with z up; .L is on +x.
    const forward = [0, -1, 0], up = [0, 0, 1];
    this.dofs = [];
    this.groups = {};
    for (const [group, spec] of Object.entries(JOINTS)) {
      const bones = spec.bones.map(n => rig.byName[n]).filter(j => j !== undefined);
      if (bones.length !== spec.bones.length) continue; // a form without legs has no hip or knee
      const j0 = bones[0];
      // tip of the group: where its last bone leads (tipOf)
      const tip = tipOf(bones[bones.length - 1]);
      const lever = normalize(sub(tip, head(j0)));
      const side = group.endsWith("L") ? 1 : group.endsWith("R") ? -1 : 0;
      const entries = [];
      for (const [kind, lo, hi] of spec.dofs) {
        let axis;
        if (kind === "forward") axis = cross(lever, forward);
        else if (kind === "backward") axis = cross(lever, [0, 1, 0]);
        else if (kind === "outward") axis = cross(lever, [side || 1, 0, 0]);
        else if (kind === "side") axis = cross(lever, [1, 0, 0]);
        else if (kind === "twist") axis = lever;
        else if (kind === "up") axis = cross(lever, up);
        axis = normalize(axis);
        const dof = { group, kind, bones, axisWorld: axis, lo: lo * DEG, hi: hi * DEG, value: 0, index: this.dofs.length,
          weight: kind === "twist" ? 0.35 : 1 };
        this.dofs.push(dof);
        entries.push(dof);
      }
      this.groups[group] = { ...spec, bones, dofs: entries };
    }
    // Each DOF's axis in the frame A acts in, per bone of the group: pose_j = T_parent · rest_j · delta_j, so with
    // delta_j = rest_jᵀ·A·rest_j·Dbase_j the rotation A acts in the parent's skinning transform T_parent (base pose).
    this.boneDofs = new Map();
    for (const dof of this.dofs) {
      dof.axisParent = dof.bones.map(j => {
        const p = rig.parents[j];
        const P = p < 0 ? transpose3(rig.bones[0].rest.m) : base.transforms[p].m;
        return normalize(mulv(transpose3(P), dof.axisWorld));
      });
      dof.bones.forEach((j, b) => {
        if (!this.boneDofs.has(j)) this.boneDofs.set(j, []);
        this.boneDofs.get(j).push({ dof, axis: dof.axisParent[b], share: 1 / dof.bones.length });
      });
    }
    this.restM = rig.bones.map(b => b.rest.m);
    this.inv0 = { m: transpose3(rig.bones[0].rest.m), t: mulv(transpose3(rig.bones[0].rest.m), rig.bones[0].rest.t).map(x => -x) };
    this.drag = null;
    // The trunk as a capsule from the lowest spine bone's head to the neck: its radius is the 75th percentile of the
    // collision surface's trunk vertices' distance from that axis (a limb inside it is inside the form's trunk).
    const spine0 = rig.byName.spine05, neck = rig.byName.neck01;
    this.trunk = null;
    if (spine0 !== undefined && neck !== undefined && rig.surfaces.collision) {
      const a = base.poses[spine0].t, b = base.poses[neck].t;
      const col = rig.surfaces.collision, k = col.k, d = [];
      for (let i = 0; i < col.vertices; i++) {
        let best = 0;
        for (let s2 = 1; s2 < k; s2++) if (col.weights[i * k + s2] > col.weights[i * k + best]) best = s2;
        if (!/^spine/.test(rig.bones[col.bones[i * k + best]].name)) continue;
        d.push(segmentDistance([col.base[3 * i], col.base[3 * i + 1], col.base[3 * i + 2]], a, b));
      }
      d.sort((x, y) => x - y);
      if (d.length) this.trunk = { radius: d[Math.floor(0.75 * (d.length - 1))], bones: [spine0, neck] };
    }
  }

  /** Clearance (m) of the dragged arm's forearm and hand from the trunk capsule at angles v; Infinity if no arm drag. */
  armClearance(v) {
    if (!this.trunk || !this.drag?.arm) return Infinity;
    const { elbow, wrist, hand } = this.drag.arm;
    const at = j => this.chainPose(this.chains.get(j), v).t;
    const a = at(this.trunk.bones[0]), b = at(this.trunk.bones[1]);
    const pts = [at(elbow), at(wrist), at(hand)];
    let worst = Infinity;
    for (let i = 0; i + 1 < pts.length; i++) for (let s2 = 0; s2 <= 4; s2++) {
      const t = s2 / 4, q = [0, 1, 2].map(c => pts[i][c] + t * (pts[i + 1][c] - pts[i][c]));
      worst = Math.min(worst, segmentDistance(q, a, b) - this.trunk.radius);
    }
    return worst;
  }

  /** Delta of bone j at angles v. */
  deltaFor(j, v) {
    const list = this.boneDofs.get(j);
    if (!list) return this.rig.baseDeltas[j];
    let A = null;
    for (const { dof, axis, share } of list) {
      const angle = v[dof.index];
      if (angle === 0) continue;
      const R = axisAngle(axis, angle * share);
      A = A ? mul3(A, R) : R;
    }
    if (!A) return this.rig.baseDeltas[j];
    const rest = this.restM[j];
    return compose({ m: mul3(transpose3(rest), mul3(A, rest)), t: [0, 0, 0] }, this.rig.baseDeltas[j]);
  }

  /** World pose of the last bone of `chain` (ancestors root-first) at angles v: forward kinematics on the chain only. */
  chainPose(chain, v) {
    let T = null, pose = null;
    for (const j of chain) {
      const m = compose(this.rig.bones[j].rest, this.deltaFor(j, v));
      pose = this.rig.parents[j] < 0 ? compose(this.inv0, m) : compose(T, m);
      T = compose(pose, rigidInv(this.rig.bones[j].rest));
    }
    return pose;
  }

  /** Current angles (rad) by DOF index. */
  values() { return this.dofs.map(d => d.value); }
  setValues(v) { this.dofs.forEach((d, k) => { d.value = Math.min(d.hi, Math.max(d.lo, v[k])); }); }

  /** Bone deltas for forward kinematics at angles `v` (defaults to the current ones). */
  deltas(v = this.values()) {
    const out = this.rig.baseDeltas.slice();
    for (const j of this.boneDofs.keys()) out[j] = this.deltaFor(j, v);
    return out;
  }

  /** The chain (and its DOFs) that moves a point on bone `j`. */
  chainFor(j) {
    const name = this.rig.bones[j].name;
    let chain = "trunk";
    for (const [sideRe, partRe, c] of CHAIN_OF) if (sideRe.test(name) && partRe.test(name)) chain = c;
    // ancestors of j (inclusive)
    const anc = new Set();
    for (let k = j; k >= 0; k = this.rig.parents[k]) anc.add(k);
    return this.dofs.filter(d => this.groups[d.group].chain === chain && d.bones.some(b => anc.has(b) || chain === "trunk" && d.group === "spine"));
  }

  /** Start dragging the world point `p` (m) attached to bone `j`. */
  grab(j, p) {
    const { poses } = forwardKinematics(this.rig, this.deltas());
    const inv = { m: transpose3(poses[j].m), t: [0, 0, 0] };
    const local = mulv(inv.m, sub(p, poses[j].t));
    const chain = [];
    for (let k = j; k >= 0; k = this.rig.parents[k]) chain.unshift(k);
    this.drag = { bone: j, local, chain, dofs: this.chainFor(j), target: p.slice() };
    // an arm drag: the joints whose positions the trunk guard watches
    const side = /\.L$/.test(this.rig.bones[j].name) ? "L" : /\.R$/.test(this.rig.bones[j].name) ? "R" : null;
    const B = this.rig.byName;
    if (side && this.drag.dofs.some(d => d.group === `shoulder${side}`) && B[`wrist.${side}`] !== undefined) {
      this.drag.arm = { elbow: B[`lowerarm01.${side}`], wrist: B[`wrist.${side}`], hand: B[`metacarpal3.${side}`] ?? B[`wrist.${side}`] };
      this.chains = new Map();
      for (const q of [this.drag.arm.elbow, this.drag.arm.wrist, this.drag.arm.hand, ...(this.trunk?.bones ?? [])]) {
        const c = [];
        for (let k2 = q; k2 >= 0; k2 = this.rig.parents[k2]) c.unshift(k2);
        this.chains.set(q, c);
      }
    }
    return this.drag.dofs.map(d => `${d.group}.${d.kind}`);
  }

  release() { this.drag = null; }

  /** World position of the grabbed point at angles v. */
  effector(v) {
    return apply(this.chainPose(this.drag.chain, v), this.drag.local);
  }

  /**
   * Move the grabbed point towards `target` (m) for one frame of `dt` seconds. Returns the remaining distance (m).
   * Damped least squares on the chain's DOFs, clamped to limits and to maxSpeed·dt per DOF.
   */
  solve(target, dt = 1 / 60, iterations = 6) {
    if (!this.drag) return 0;
    this.drag.target = target.slice();
    const dofs = this.drag.dofs;
    const v0 = this.values();
    let v = v0.slice();
    let prev = v0.slice();
    const cap = this.maxSpeed * dt;
    const lambda = 0.02; // m
    let e = this.effector(v);
    for (let it = 0; it < iterations; it++) {
      const r = sub(target, e);
      const rn = Math.hypot(r[0], r[1], r[2]);
      if (rn < 2e-4) break;
      // numeric Jacobian (3 × m), columns scaled by the DOF weight
      const J = dofs.map(d => {
        const h = 1e-4;
        const w = v.slice(); w[d.index] += h;
        const e2 = this.effector(w);
        return [(e2[0] - e[0]) / h * d.weight, (e2[1] - e[1]) / h * d.weight, (e2[2] - e[2]) / h * d.weight];
      });
      // Δ = Jᵀ (J Jᵀ + λ² I)⁻¹ r
      const M = [[lambda * lambda, 0, 0], [0, lambda * lambda, 0], [0, 0, lambda * lambda]];
      for (const c of J) for (let a = 0; a < 3; a++) for (let b = 0; b < 3; b++) M[a][b] += c[a] * c[b];
      const y = solve3(M, r);
      if (!y) break;
      dofs.forEach((d, k) => {
        const step = (J[k][0] * y[0] + J[k][1] * y[1] + J[k][2] * y[2]) * d.weight;
        let next = v[d.index] + step;
        next = Math.min(v0[d.index] + cap, Math.max(v0[d.index] - cap, next));
        v[d.index] = Math.min(d.hi, Math.max(d.lo, next));
      });
      // trunk guard: never move a forearm or hand into the trunk, or deeper once there
      if (this.drag.arm) {
        const before = this.armClearance(prev);
        const now = this.armClearance(v);
        if (now < 0.01 && now < before) { v = prev; break; }
      }
      prev = v.slice();
      e = this.effector(v);
    }
    this.setValues(v);
    const r = sub(target, e);
    return Math.hypot(r[0], r[1], r[2]);
  }

  /** Ease every DOF towards `goal` angles (rad, by index) at most maxSpeed·dt. Returns true when arrived. */
  approach(goal, dt = 1 / 60) {
    const cap = this.maxSpeed * dt;
    let done = true;
    for (const d of this.dofs) {
      const g = Math.min(d.hi, Math.max(d.lo, goal[d.index] ?? 0));
      const step = Math.max(-cap, Math.min(cap, g - d.value));
      d.value += step;
      if (Math.abs(g - d.value) > 1e-6) done = false;
    }
    return done;
  }

  /** Named poses as goal vectors (degrees per group/kind, relative to the base pose). */
  preset(name) {
    const P = {
      rest: {},
      "arms up": { "shoulderL.outward": 55, "shoulderR.outward": 55 },
      "reach forward": { "shoulderL.forward": 75, "shoulderR.forward": 75, "elbowL.forward": 10, "elbowR.forward": 10 },
      wave: { "shoulderR.outward": 55, "elbowR.forward": 95, "shoulderR.twist": -30, "neck.side": 8 },
      "hands on hips": { "shoulderL.outward": 20, "shoulderR.outward": 20, "elbowL.forward": 100, "elbowR.forward": 100, "shoulderL.twist": 40, "shoulderR.twist": 40 },
      "bend and turn": { "spine.forward": 30, "spine.twist": 15, "neck.forward": 10 },
    }[name] ?? {};
    return this.dofs.map(d => (P[`${d.group}.${d.kind}`] ?? 0) * DEG);
  }
}

/** Distance from point p to segment ab. */
function segmentDistance(p, a, b) {
  const ab = sub(b, a), ap = sub(p, a);
  const t = Math.max(0, Math.min(1, (ap[0] * ab[0] + ap[1] * ab[1] + ap[2] * ab[2]) / ((ab[0] * ab[0] + ab[1] * ab[1] + ab[2] * ab[2]) || 1)));
  return Math.hypot(ap[0] - t * ab[0], ap[1] - t * ab[1], ap[2] - t * ab[2]);
}

function solve3(M, r) {
  const [a, b, c] = M;
  const det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
  if (!Number.isFinite(det) || Math.abs(det) < 1e-18) return null;
  const inv = [
    [(b[1] * c[2] - b[2] * c[1]) / det, (a[2] * c[1] - a[1] * c[2]) / det, (a[1] * b[2] - a[2] * b[1]) / det],
    [(b[2] * c[0] - b[0] * c[2]) / det, (a[0] * c[2] - a[2] * c[0]) / det, (a[2] * b[0] - a[0] * b[2]) / det],
    [(b[0] * c[1] - b[1] * c[0]) / det, (a[1] * c[0] - a[0] * c[1]) / det, (a[0] * b[1] - a[1] * b[0]) / det],
  ];
  return [0, 1, 2].map(k => inv[k][0] * r[0] + inv[k][1] * r[1] + inv[k][2] * r[2]);
}

