// The live figure's skeleton and posing (public/live/engine/rig.mjs, ik.mjs) on the baked rigged form
// (public/live/bolero/form.json + form.bin.gz, from bake-posable-body ... rig):
//  - forward kinematics + linear blend skinning (+ derived vertices) reproduce the baked surfaces;
//  - a dragged hand reaches its target, joints never leave their limits, never move faster than the speed cap,
//    and nothing goes non-finite over random drags of every chain.
//   node --test scripts/live-rig.test.mjs
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";
import { test } from "node:test";
import { parseRig, forwardKinematics, skin, fromRows } from "../public/live/engine/rig.mjs";
import { Poser } from "../public/live/engine/ik.mjs";

const FORM = new URL("../public/live/bolero/form.json", import.meta.url);
const skip = !existsSync(FORM) && "rigged form not baked (scripts/bake-live-garment.mjs)";
const load = () => parseRig(JSON.parse(readFileSync(FORM, "utf8")),
  new Uint8Array(gunzipSync(readFileSync(new URL("../public/live/bolero/form.bin.gz", import.meta.url)))));

test("FK + LBS reproduce the baked base surfaces and an arm sample", { skip }, () => {
  const rig = load();
  const { transforms } = forwardKinematics(rig, rig.baseDeltas);
  for (const name of ["collision", "display"]) {
    const s = rig.surfaces[name];
    const p = skin(s, transforms);
    let worst = 0;
    for (let i = 0; i < p.length; i++) worst = Math.max(worst, Math.abs(p[i] - s.base[i]));
    console.log(`${name}: ${s.vertices} vertices, max |FK+LBS − baked| ${(worst * 1000).toFixed(4)} mm`);
    assert.ok(worst < 5e-5, `${name} base error ${worst} m`);
  }
  // the right arm's 135° sample: base surface + that sample's baked offsets
  const sample = rig.sampleDeltas.right.at(-1);
  const d = rig.baseDeltas.slice();
  sample.bones.forEach((b, i) => { d[b] = fromRows(sample.deltas[i]); });
  const posed = skin(rig.surfaces.collision, forwardKinematics(rig, d).transforms);
  let moved = 0;
  for (let i = 0; i < posed.length; i++) moved = Math.max(moved, Math.abs(posed[i] - rig.surfaces.collision.base[i]));
  assert.ok(moved > 0.1, `the 135° right-arm sample moves the arm (${moved} m)`);
});

test("a dragged hand follows its target within limits and the speed cap", { skip }, () => {
  const rig = load();
  const poser = new Poser(rig);
  const wrist = rig.byName["wrist.L"];
  const p0 = forwardKinematics(rig, poser.deltas()).poses[wrist].t;
  const dofs = poser.grab(wrist, p0);
  assert.ok(dofs.includes("elbowL.forward") && dofs.includes("shoulderL.outward"), dofs.join(","));
  let maxStep = 0, remaining = Infinity;
  for (let f = 0; f < 180; f++) {  // 3 s: the poser moves each joint at most 1 rad/s
    const a = Math.min(1, f / 60);
    const before = poser.values();
    remaining = poser.solve([p0[0], p0[1] - 0.15 * a, p0[2] + 0.10 * a], 1 / 60);
    poser.values().forEach((v, k) => { maxStep = Math.max(maxStep, Math.abs(v - before[k])); });
  }
  console.log(`hand: ${(remaining * 1000).toFixed(2)} mm from its target; largest joint step ${(maxStep * 180 / Math.PI).toFixed(2)}°/frame`);
  assert.ok(remaining < 1e-3, `hand ends ${remaining} m from the target`);
  assert.ok(maxStep <= poser.maxSpeed / 60 + 1e-9, "speed cap");
});

test("random drags of every chain stay finite and within joint limits", { skip }, () => {
  const rig = load();
  const poser = new Poser(rig);
  let seed = 3;
  const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
  let trials = 0;
  for (const name of ["wrist.L", "lowerarm02.R", "upperarm02.L", "head", "neck02", "spine01"]) {
    const j = rig.byName[name];
    for (let trial = 0; trial < 300; trial++) {
      const p = forwardKinematics(rig, poser.deltas()).poses[j].t;
      poser.grab(j, p);
      const target = [p[0] + (rnd() - 0.5) * 0.8, p[1] + (rnd() - 0.5) * 0.8, p[2] + (rnd() - 0.5) * 0.8];
      for (let f = 0; f < 4; f++) poser.solve(target, 1 / 60);
      trials++;
      for (const d of poser.dofs) {
        assert.ok(Number.isFinite(d.value), `${d.group}.${d.kind} non-finite after ${name}`);
        assert.ok(d.value >= d.lo - 1e-9 && d.value <= d.hi + 1e-9, `${d.group}.${d.kind}=${d.value} outside [${d.lo}, ${d.hi}]`);
      }
    }
  }
  console.log(`${trials} random drags, every joint within its limits`);
});

test("a hand dragged into the chest stops at the trunk instead of passing through it", { skip }, () => {
  const rig = load();
  const poser = new Poser(rig);
  assert.ok(poser.trunk && poser.trunk.radius > 0.03 && poser.trunk.radius < 0.2, `trunk radius ${poser.trunk?.radius}`);
  const wrist = rig.byName["wrist.L"];
  const { poses } = forwardKinematics(rig, poser.deltas());
  const p0 = poses[wrist].t;
  const chest = poses[rig.byName.spine01].t;
  poser.grab(wrist, p0);
  const start = poser.armClearance(poser.values());
  let lowest = Infinity;
  for (let f = 0; f < 240; f++) {
    poser.solve(chest, 1 / 60);
    lowest = Math.min(lowest, poser.armClearance(poser.values()));
  }
  console.log(`trunk radius ${(poser.trunk.radius * 1000).toFixed(1)} mm; arm clearance ${(start * 1000).toFixed(1)} mm at the start, ` +
    `lowest ${(lowest * 1000).toFixed(1)} mm while pulled at the chest`);
  assert.ok(lowest >= Math.min(start, 0.01) - 0.002, `the forearm or hand entered the trunk (clearance ${lowest} m)`);
});

// The sundress's whole woman's form is the first live form whose legs are on show and can be dragged: the hip and
// knee degrees of freedom must bend the way a body does (the wearer faces −y, z up, .L on +x).
test("the legs bend the way a body does on every baked whole form", () => {
  const forms = ["sundress", "dolman", "trousers"].filter(g => existsSync(new URL(`../public/live/${g}/form.json`, import.meta.url)));
  assert.ok(forms.length > 0, "no whole form baked");
  for (const g of forms) {
    const dir = new URL(`../public/live/${g}/`, import.meta.url);
    const rig = parseRig(JSON.parse(readFileSync(new URL("form.json", dir), "utf8")),
      new Uint8Array(gunzipSync(readFileSync(new URL("form.bin.gz", dir)))));
    const poser = new Poser(rig);
    const at = (v, bone) => forwardKinematics(rig, poser.deltas(v)).poses[rig.byName[bone]].t;
    const zero = poser.dofs.map(() => 0);
    const only = (name, deg) => {
      const v = zero.slice();
      v[poser.dofs.findIndex(d => `${d.group}.${d.kind}` === name)] = deg * Math.PI / 180;
      return v;
    };
    for (const [s, out] of [["L", 1], ["R", -1]]) {
      const knee = at(zero, `lowerleg01.${s}`), ankle = at(zero, `foot.${s}`);
      const lift = at(only(`hip${s}.forward`, 60), `lowerleg01.${s}`).map((c, a) => c - knee[a]);
      const fold = at(only(`knee${s}.backward`, 90), `foot.${s}`).map((c, a) => c - ankle[a]);
      const open = at(only(`hip${s}.outward`, 30), `lowerleg01.${s}`).map((c, a) => c - knee[a]);
      const mm = p => p.map(c => (1000 * c).toFixed(0)).join(", ");
      console.log(`${g} ${s}: hip forward moves the knee (${mm(lift)}) mm, knee backward the ankle (${mm(fold)}) mm, ` +
        `hip outward the knee (${mm(open)}) mm`);
      assert.ok(lift[1] < -0.1 && lift[2] > 0.05, `${g} ${s}: hip forward lifts the knee forward`);
      assert.ok(fold[1] > 0.1 && fold[2] > 0.05, `${g} ${s}: knee backward folds the ankle behind`);
      assert.ok(out * open[0] > 0.1, `${g} ${s}: hip outward opens the leg to its own side`);
    }
  }
});
