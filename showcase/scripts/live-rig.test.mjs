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
import { parseRig, forwardKinematics, skin, fromRows, rayCrossing } from "../public/live/engine/rig.mjs";
import { Poser } from "../public/live/engine/ik.mjs";
import { vertexNormals } from "../public/live/engine/body-gpu.mjs";
import { garmentModel, handCrossing, reconstructDiscreteShells, sleeveCollider } from "../public/live/engine/live-engine.mjs";
import { LivePlayback, playbackRate } from "../components/live/playback.ts";
import { fullFigure, recordedSundress, toThree } from "../components/doll/form.ts";
import { insetDisplayForm } from "../components/atelier3d/cloth.ts";
import { BufferAttribute, BufferGeometry } from "three";

const FORM = new URL("../public/live/bolero/form.json", import.meta.url);
const skip = !existsSync(FORM) && "rigged form not baked (scripts/bake-live-garment.mjs)";
const load = () => parseRig(JSON.parse(readFileSync(FORM, "utf8")),
  new Uint8Array(gunzipSync(readFileSync(new URL("../public/live/bolero/form.bin.gz", import.meta.url)))));

test("rig, cloth and bend readers stay within the supplied bolero bytes", { skip }, () => {
  const form = JSON.parse(readFileSync(FORM, "utf8"));
  const body = gunzipSync(readFileSync(new URL("form.bin.gz", FORM)));
  const garment = JSON.parse(readFileSync(new URL("garment@linen.json", FORM), "utf8"));
  const cloth = readFileSync(new URL("garment@linen.bin", FORM));
  const model = garmentModel(garment, cloth);
  assert.equal(model.x.buffer, cloth.buffer);
  for (const [bytes, read] of [
    [body, b => parseRig(form, b).surfaces.collision.rest],
    [cloth, b => garmentModel(garment, b).x],
    [cloth, b => reconstructDiscreteShells(garment, b, model).hingeDihedralWeight],
  ]) {
    const packed = Buffer.concat([Buffer.alloc(4), bytes]);
    const odd = Buffer.concat([Buffer.alloc(1), bytes]).subarray(1);
    assert.deepEqual(read(odd), read(bytes));
    assert.deepEqual(read(packed.subarray(4)), read(bytes));
    assert.throws(() => read(packed.subarray(4, 8)), /Invalid live array range/);
  }
});

test("the same half-second arm lift advances the same pose on high refresh displays", { skip }, () => {
  const rig = load(), dt = 5 / 300;
  const lift = hz => {
    const poser = new Poser(rig, { maxSpeed: 1 }), goal = poser.preset("arms up");
    const clock = new LivePlayback();
    let submitted = 0;
    for (let i = 0; i < hz / 2; i++) {
      if (!clock.take(Math.round(i * 10000 / hz) / 10, dt)) continue;
      poser.approach(goal, dt);
      submitted++;
    }
    assert.equal(submitted, 30, `${hz} Hz`);
    return poser.dofs.map(d => d.value);
  };
  const arm = lift(60);
  assert.ok(arm.some(angle => Math.abs(angle) > 0.4));
  for (const hz of [90, 120, 144, 240]) assert.deepEqual(lift(hz), arm);
});

test("a delayed GPU never builds a backlog and camera-only draws do not add cloth fps", () => {
  const clock = new LivePlayback();
  assert.ok(clock.take(0, 0.02));
  assert.ok(!clock.take(17, 0.02));
  assert.ok(clock.take(155, 0.02));
  assert.ok(!clock.take(161, 0.02));
  assert.ok(clock.take(175, 0.02));
  assert.equal(clock.present(0, 4), undefined);
  clock.present(250, 4.25);
  clock.present(500, 4.25);
  assert.deepEqual(clock.present(1000, 4.5), { fps: 2, speed: 0.5 });
  assert.deepEqual(clock.present(2000, 4.5), { fps: 0, speed: 0 });
  clock.reset();
  assert.equal(clock.present(20000, 4.5), undefined);
  assert.deepEqual(clock.present(21000, 5.5), { fps: 1, speed: 1 });
});

test("the clock preserves fractional refresh intervals and never doubles up on slow displays", () => {
  for (const hz of [30, 50, 60, 75, 144, 165]) {
    const clock = new LivePlayback();
    let frames = 0;
    for (let i = 0; i < 10 * hz; i++) {
      const now = 731.2 + Math.round(i * 10000 / hz) / 10;
      if (clock.take(now, 5 / 300)) frames++;
      assert.ok(!clock.take(now, 5 / 300));
    }
    assert.equal(frames, 10 * Math.min(hz, 60), `${hz} Hz`);
  }
});

test("a single late cloth readback is distinguishable from a stalled solver", () => {
  const clock = new LivePlayback();
  clock.present(100, 0);
  const { fps, speed } = clock.present(4100, 1 / 60);
  assert.equal(fps, 0.25);
  assert.equal(playbackRate(fps, 0), "0.25");
  assert.equal(playbackRate(speed, 2), "0.0042");
  assert.equal(playbackRate(0, 0), "0");
  assert.equal(playbackRate(59.94, 0), "60");
  assert.equal(playbackRate(0.812, 2), "0.81");
});

function winding(body, tris, p) {
  let sum = 0;
  for (let t = 0; t < tris.length / 3; t++) sum += rayCrossing(body, tris, t, p);
  return sum;
}

test("a ray through a shared diagonal counts each surface once in either orientation", () => {
  const cube = [0,0,0, 1,0,0, 1,1,0, 0,1,0, 0,0,1, 1,0,1, 1,1,1, 0,1,1];
  const tris = [0,2,1, 0,3,2, 4,5,6, 4,6,7, 0,1,5, 0,5,4, 3,7,6, 3,6,2, 0,4,7, 0,7,3, 1,2,6, 1,6,5];
  for (const [x, expected] of [[-.1, 0], [.7, 1], [2, 0]]) {
    for (const z of [.1, .5, .9]) {
      assert.equal(winding(cube, tris, [x, .5, z]), expected);
      assert.equal(winding(cube, tris.toReversed(), [x, .5, z]), expected ? -1 : 0);
    }
  }
});

test("the posed hand closes the cuff gap at the right wrist without changing the IPC mesh", { skip }, () => {
  const rig = load(), poser = new Poser(rig, { maxSpeed: 1 });
  const { collision, display } = rig.surfaces;
  const original = collision.tris.slice(), full = sleeveCollider(rig);
  assert.deepEqual(collision.tris, original);
  assert.equal(full.tris.length / 3, 19604);
  const flipped = display.tris.slice();
  flipped.subarray(7237 * 3, 7238 * 3).reverse();
  assert.throws(() => sleeveCollider({ ...rig, surfaces: { collision, display: { ...display, tris: flipped } } }),
    /Inconsistent wrist edge/);
  // Every undirected edge occurs twice, with opposite directions.
  const edges = new Set();
  for (let t = 0; t < full.tris.length; t += 3) {
    for (let j = 0; j < 3; j++) {
      const a = full.tris[t+j], b = full.tris[t+(j+1)%3], key = a * full.vertices + b;
      assert.ok(a !== b && a < full.vertices && !edges.has(key));
      edges.add(key);
    }
  }
  for (const key of edges) assert.ok(edges.has((key % full.vertices) * full.vertices + Math.floor(key / full.vertices)));
  // +/- 0.25 mm about the centre of display face 7237 in the 120-frame
  // cotton sequence. Negative is inside the wrist, beyond the old cap.
  const probes = new Map([
    [35, [[-.305627924, -.049251714, .081573610], [-.305842179, -.049664446, .081757313]]],
    [39, [[-.316188774, -.050589116, .096359643], [-.316387890, -.051003090, .096557073]]],
  ]);
  for (let frame = 0; frame <= 39; frame++) {
    poser.approach(poser.preset(frame < 18 ? "rest" : "arms up"), 5 / 300);
    if (!probes.has(frame)) continue;
    const { transforms } = forwardKinematics(rig, poser.deltas());
    const sides = s => {
      const body = skin(s, transforms);
      return probes.get(frame).map(p => winding(body, s.tris, p));
    };
    assert.deepEqual(sides(collision), [0, 0]);
    assert.deepEqual(sides(display), [1, 0]);
    assert.deepEqual(sides(full), [1, 0]);
    const [inside, outside] = probes.get(frame);
    const corner = [outside[0] + .0001, outside[1], outside[2]];
    const clear = [outside[0], outside[1], outside[2] + .0001];
    for (const face of [[0, 1, 2], [2, 1, 0]]) {
      assert.equal(handCrossing(full, transforms, Float32Array.of(...inside, ...outside, ...corner), face), true);
      assert.equal(handCrossing(full, transforms, Float32Array.of(...clear, ...outside, ...corner), face), false);
    }
  }
});

test("the checked endpoint rejects a hand edge through the interior of a cloth face", () => {
  const triangle = new Uint32Array([0, 1, 2]);
  const hand = { handStart: 0, tris: triangle, k: 1, vertices: 3, rows: 3, bones: new Uint32Array(3),
    weights: Float32Array.of(1,1,1), rest: Float32Array.of(0,0,-1, 0,0,1, .1,0,1) };
  const cloth = Float32Array.of(-1,-1,0, 1,-1,0, 0,1,0);
  const pose = x => [fromRows([[1,0,0,x], [0,1,0,0], [0,0,1,0]])];
  assert.equal(handCrossing(hand, pose(0), cloth, triangle), true);
  // Still inside the bounding box, clear of the triangle.
  assert.equal(handCrossing(hand, pose(.75), cloth, triangle), false);
});

test("the cotton wave stays on the outside of the sharp wrist corner", { skip }, () => {
  const rig = load(), poser = new Poser(rig, { maxSpeed: 1 });
  // Frame 20 of 30. Cloth sample 642 is closest to the shared corner of
  // three faces. Solid-angle winding there is zero, despite the old negative gap.
  for (let f = 0; f <= 20; f++) {
    const name = f < 5 ? "rest" : f < 15 ? "arms up" : "wave";
    poser.approach(poser.preset(name), 5 * (1 / 300));
  }
  const col = rig.surfaces.collision;
  const { transforms } = forwardKinematics(rig, poser.deltas());
  const body = skin(col, transforms);
  const sample = [-.282005250453949, -.06088859215378761, .04630620777606964];
  // Match the shader's transport of rest normals without translating them.
  const normal = skin({ ...col, rest: vertexNormals(col.rest, col.tris) },
    transforms.map(({ m }) => ({ m, t: [0, 0, 0] })));
  const offset = sample.map((x, k) => x - body[3 * 2416 + k]);
  assert.ok(Math.abs(Math.hypot(...offset) - .01525936) < 1e-7);
  assert.ok(offset.reduce((s, x, k) => s + x * normal[3 * 2416 + k], 0) > .007);
  assert.equal(winding(body, col.tris, sample), 0);
  const near = d => sample.map((_, k) => body[3 * 2416 + k] + d * normal[3 * 2416 + k]);
  assert.equal(winding(body, col.tris, near(-.0001)), 1);
  assert.equal(winding(body, col.tris, near(.0001)), 0);
});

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

test("all nine sundress replays share the fitted skin, rigid head anchors and standing display rows", () => {
  const read = path => readFileSync(new URL("../public/" + path, import.meta.url));
  const header = JSON.parse(read("live/sundress/form.json"));
  const rig = parseRig(header, gunzipSync(read("live/sundress/form.bin.gz")));
  const d = rig.surfaces.display;
  for (const vertex of [11995, 5408, 1054]) {
    const j = vertex * d.k;
    assert.equal(rig.bones[d.bones[j]].name, "head");
    assert.equal(d.weights[j], 1);
  }
  const info = JSON.parse(read("fitted-bodies/sundress.json"));
  const fitted = gunzipSync(read("fitted-bodies/sundress.bin.gz"));
  assert.equal(info.skinIndices, d.tris.length);
  assert.ok(info.indices > info.skinIndices);
  assert.ok(d.tris.every((v, i) => v === fitted.readUInt16LE(2*i)));
  const sit = JSON.parse(read("exhibits/sundress/sit/woman.json")).arrays;
  const bytes = gunzipSync(read("exhibits/sundress/sit/woman.bin.gz"));
  assert.ok(d.base.every((x, i) => x === bytes.readFloatLE(sit.display_vertices.offset + 4*i)));
  assert.ok(d.tris.every((x, i) => x === bytes.readUInt32LE(sit.display_triangles.offset + 4*i)));
  for (const stem of ["dress", "dress-shirting", "dress-denim", "dress-leather",
    "light", "light-shirting", "light-denim", "light-linen", "light-silk"]) {
    const data = gunzipSync(read("exhibits/sundress/" + stem + ".gz"));
    assert.equal(data.readUInt32LE(0), d.vertices);
    assert.equal(data.readUInt32LE(4), d.tris.length);
    assert.ok(d.base.every((x, i) => x === data.readFloatLE(16 + 4*i)), stem);
    assert.ok(d.tris.every((x, i) => x === data.readUInt32LE(16 + d.base.byteLength + 4*i)), stem);
  }
});

test("the full sundress figure preserves the posed fingers and head and the dress form under the bodice", () => {
  const dir = new URL("../public/live/sundress/", import.meta.url);
  const header = JSON.parse(readFileSync(new URL("form.json", dir)));
  const rig = parseRig(header, gunzipSync(readFileSync(new URL("form.bin.gz", dir))));
  const d = rig.surfaces.display, neck = (header.floor_mm + header.landmarks.torso.snp + 30) / 1000;
  const { geometry, pose } = fullFigure(d, rig.bones, neck);
  const poser = new Poser(rig);
  const tip = d.bones.findIndex((b, i) => rig.bones[b].name === "finger3-3.R" && d.weights[i] > .9999);
  assert.ok(tip >= 0);
  const finger = Math.floor(tip / d.k);
  const xyz = (p, v) => p.slice(3*v, 3*v+3);
  const standing = toThree(d.base);
  for (const name of ["rest", "arms up"]) {
    const transforms = forwardKinematics(rig, poser.deltas(poser.preset(name))).transforms;
    const raw = skin(d, transforms), original = raw.slice(), world = toThree(raw);
    const form = new BufferGeometry().setAttribute("position", new BufferAttribute(world.slice(), 3));
    form.setIndex(new BufferAttribute(d.tris, 1));
    form.computeVertexNormals();
    const { points } = insetDisplayForm(form, .0025), saved = points.slice();
    if (name === "rest") {
      const recorded = recordedSundress(d.base, d.tris);
      recorded.pose(d.base, points);
      const vertices = recorded.geometry.attributes.position.array;
      assert.deepEqual(xyz(vertices, finger), xyz(standing, finger));
      for (const v of [11995, 5408, 1054]) assert.deepEqual(xyz(vertices, v), xyz(standing, v));
      assert.ok(vertices.every((n, i) => {
        const v = Math.floor(i / 3);
        return Math.abs(standing[3*v]) > .20 || standing[3*v+1] > .52 || n === points[i];
      }), "recording preserves the torso inset");
      recorded.geometry.dispose();
    }
    pose(raw, points);
    const shown = geometry.attributes.position.array;
    assert.deepEqual(raw, original);
    assert.deepEqual(points, saved);
    assert.deepEqual(geometry.index.array, d.tris);
    assert.ok(geometry.attributes.normal.array.every(Number.isFinite));
    assert.deepEqual(xyz(shown, finger), xyz(world, finger));
    if (name === "arms up") assert.ok(world[3*finger+1] > standing[3*finger+1] + .1);
    let head = 0, torso = 0;
    for (let v = 0; v < d.vertices; v++) {
      const y = standing[3*v+1];
      if (y > neck) { assert.deepEqual(xyz(shown, v), xyz(world, v)); head++; }
      if (y < neck - .1 && y > neck - .3 && Math.abs(standing[3*v]) < .10) {
        assert.deepEqual(xyz(shown, v), xyz(points, v)); torso++;
      }
    }
    assert.ok(head > 3000 && torso > 100);
    form.dispose();
  }
  geometry.dispose();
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
