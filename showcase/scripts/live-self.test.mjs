// Cloth-cloth contact on the GPU (public/live/engine/self-gpu.mjs) in headless Chromium on SwiftShader: a vertical
// sheet dropped on the floor buckles and piles onto itself. Without cloth-cloth contact its layers pass through each
// other; with it (the live page's pair penalty, 3 mm and 20,000 N/m), solved by block descent and by guarded NeDO with
// its block-descent polish, an exact audit of each frame (every cloth edge against every cloth triangle that
// shares no vertex with it) finds no crossing, and the runs stay finite. Logs the counts and the wall times.
//   node --test scripts/live-self.test.mjs        (LIVE_SELF_FRAMES=n frames of 5 substeps, default 45)
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { after, before, test } from "node:test";
import { launchWebGpu, startServer, webGpuPage } from "./live/webgpu-harness.mjs";
import { STAGED } from "./stage-nedo-weights.mjs";
import { selfContactOptions } from "../public/live/engine/self-gpu.mjs";

const FRAMES = Number(process.env.LIVE_SELF_FRAMES ?? 45);
test("self-contact rejects unsupported layer offsets and invalid GPU parameters", () => {
  for (const options of [
    { thickness: 0 }, { thickness: 1e-60 }, { thickness: NaN }, { thickness: .003 },
    { penaltyRadius: .006 }, { query: Infinity }, { penaltyStiffness: -1 }, { penaltyStiffness: 1e40 },
    { gamma: 0 }, { gamma: 1.01 }, { gamma: NaN }, { bodyBand: -1 }, { bodyBand: Infinity },
  ]) assert.throws(() => selfContactOptions(options), RangeError);
  assert.equal(selfContactOptions({ thickness: .002, query: .002 }).penaltyRadius, .002);
});
let server, base, browser;
before(async () => {
  ({ server, base } = await startServer());
  browser = await launchWebGpu();
});
after(async () => {
  await browser?.close();
  server?.close();
});

/** Cloth edges through cloth triangles (no shared vertex): the count, by exact segment-triangle tests. */
function crossings(x, tris, edges, exhaustive = false) {
  const T = tris.length / 3;
  const P = i => [x[3 * i], x[3 * i + 1], x[3 * i + 2]];
  const sub = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const boxes = [];
  for (let t = 0; t < T; t++) {
    const v = [tris[3 * t], tris[3 * t + 1], tris[3 * t + 2]].map(P);
    boxes.push([0, 1, 2].map(a => Math.min(v[0][a], v[1][a], v[2][a])), [0, 1, 2].map(a => Math.max(v[0][a], v[1][a], v[2][a])));
  }
  let count = 0, first = null;
  for (let e = 0; e < edges.length; e += 2) {
    const a = edges[e], b = edges[e + 1], p = P(a), q = P(b);
    const lo = [0, 1, 2].map(k => Math.min(p[k], q[k])), hi = [0, 1, 2].map(k => Math.max(p[k], q[k]));
    for (let t = 0; t < T; t++) {
      const [tl, th] = [boxes[2 * t], boxes[2 * t + 1]];
      if (!exhaustive && (hi[0] < tl[0] || lo[0] > th[0] || hi[1] < tl[1] || lo[1] > th[1] || hi[2] < tl[2] || lo[2] > th[2])) continue;
      const tv = [tris[3 * t], tris[3 * t + 1], tris[3 * t + 2]];
      if (tv.includes(a) || tv.includes(b)) continue;
      const [A, B, C] = tv.map(P);
      // Möller–Trumbore on the segment p→q
      const d = sub(q, p), e1 = sub(B, A), e2 = sub(C, A), h = cross(d, e2), det = dot(e1, h);
      if (Math.abs(det) < 1e-18) continue;
      const s = sub(p, A), u = dot(s, h) / det;
      if (u < 0 || u > 1) continue;
      const qv = cross(s, e1), v = dot(d, qv) / det;
      if (v < 0 || u + v > 1) continue;
      const r = dot(e2, qv) / det;
      if (r > 0 && r < 1) {
        first ??= { edge: [a, b], triangle: t, fraction: r };
        count++;
      }
    }
  }
  return { count, first };
}

test("a transient piercing between clean poses is counted and an incident edge is excluded", () => {
  const through = (x, z = -1) => {
    const args = [[0,0,0, 1,0,0, 0,1,0, x,.25,z, x,.25,1], [0,1,2], [3,4, 0,4]];
    const hit = crossings(...args);
    assert.deepEqual(hit, crossings(...args, true));
    return hit;
  };
  assert.deepEqual([-.01, .25, .75001].map(x => through(x).count), [0, 1, 0]);
  assert.deepEqual(through(.25).first, { edge: [3, 4], triangle: 0, fraction: .5 });
  assert.equal(through(.25, 0).count, 0, "an endpoint touching the face did not pass through it");
});

test("contact buckets and fold reactions recover mesh order after reversed atomic arrivals", async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const sizes = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { SELF_LIST_CAP } = await import("/live/engine/self-gpu.mjs");
    const { buildModel, orthotropic, sheet } = await import("/live/engine/cloth-mesh.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const panel = sheet(5, 5, .008);
    const uv = [...panel.uv, ...panel.uv], x = [...panel.x, ...panel.x.map((v, i) => i % 3 === 2 ? .002 : v + .001)];
    const model = buildModel(uv, x, [...panel.tris, ...panel.tris.map(i => i + 25)],
      { density: .2, material: orthotropic(300, 300, .3, 40), bending: 2e-5 });
    const sim = new ClothSim(device, model, { selfContact: { penaltyRadius: .003 } });
    await sim.ready;
    const { H, grid, gridPasses } = sim.self;
    const submit = passes => {
      const enc = device.createCommandEncoder(), pass = enc.beginComputePass();
      sim.encodePasses(pass, passes);
      pass.end();
      device.queue.submit([enc.finish()]);
    };
    submit([...sim.passes.begin, ...gridPasses]);
    // Preserve every real candidate, including any repeated hash entries.
    // A naturally ordered CPU adapter would otherwise never exercise the sort.
    const check = async (buf, offset, size, ranges, label) => {
      const read = async () => new Uint32Array(await readBuffer(device, buf, offset + size), offset);
      const reversed = await read();
      const active = ranges(reversed).filter(([a, b]) => b - a > 1);
      for (const [a, b] of active) reversed.subarray(a, b).sort().reverse();
      device.queue.writeBuffer(buf, offset, reversed);
      submit(gridPasses.filter(p => p.p.label === label));
      const ordered = await read();
      for (const [a, b] of active) {
        for (let i = a; i < b; i++) if (ordered[i] !== reversed[b - 1 - i + a]) {
          throw Error(`${label} [${a},${b}) received ${reversed.slice(a, b)}, returned ${ordered.slice(a, b)}`);
        }
      }
      return Math.max(0, ...active.map(([a, b]) => b - a));
    };
    // Grid ordering also clears the reaction counts for the next search.
    const { offset, size } = sim.selfLists;
    const reactions = await check(sim.contactBuf, offset, size, ids => Array.from({ length: sim.n }, (_, i) => {
      const at = i * (SELF_LIST_CAP + 1);
      return [at + 1, at + 1 + ids[at]];
    }), "self-order-reactions");
    const cells = await check(grid, 0, grid.size, ids => Array.from({ length: H }, (_, i) =>
      [H + 1 + ids[i], H + 1 + ids[i + 1]]), "self-order-grid");
    const overflow = await sim.self.overflowCount();
    sim.destroy();
    device.destroy();
    return { cells, reactions, overflow };
  });
  assert.ok(sizes.cells > 4 && sizes.reactions > 1, JSON.stringify(sizes));
  assert.equal(sizes.overflow, 0);
  assert.deepEqual(errors, []);
  await page.close();
});

test("thin folds keep the closest point's reaction weights, including a collapsed edge", async t => {
  const { page, errors } = await webGpuPage(browser, base);
  t.after(() => page.close());
  const rows = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const metres = mm => mm.map(x => x / 1000);
    const uv = metres([0,0, 10,0, 0,10, 0,0, 10,0, 0,10]);
    const rest = metres([7.5,0,3, 7.5,-10,3, 17.5,0,3, 0,0,0, 10,0,0, 0,10,0]);
    const model = buildModel(uv, rest, [0,1,2,3,4,5], {
      density: .2, material: orthotropic(300, 300, .3, 40, .1), bending: 2e-5 });
    const sim = new ClothSim(device, model, { selfContact: { penaltyRadius: .003 } });
    await sim.ready;
    const rows = [];
    for (const h of [.1, .002, .001, 0]) {
      // The contact is 75% along x and halfway up the 10 mm face's short side.
      sim.setPositions(metres([7.5,h/2,1, 7.5,-10,1, 17.5,0,1, 0,0,0, 10,0,0, 10,h,0]));
      const enc = device.createCommandEncoder(), pass = enc.beginComputePass();
      sim.encodePasses(pass, sim.passes.begin);
      sim.self.encodeGrid(pass);
      pass.end();
      device.queue.submit([enc.finish()]);
      const at = 12 * (sim.n + sim.E);
      const planes = new Float32Array(await readBuffer(device, sim.contactBuf, sim.selfLists.offset));
      rows.push({ h, weights: Array.from(planes.slice(at, at + 3)), load: planes[at + 11] });
    }
    sim.destroy();
    device.destroy();
    return rows;
  });
  for (const { h, weights: [a, b, c], load } of rows) {
    assert.ok(Math.abs(a - .25) < 1e-6 && Math.abs(b + c - .75) < 1e-6);
    if (h) assert.ok(Math.abs(c - .5) < 1e-6);
    assert.ok(Math.abs(load - 2) < 1e-5);
  }
  assert.deepEqual(errors, []);
});

test("DAT finds opposing edges and faces between the first and last cells of a fast step", async t => {
  const { page, errors } = await webGpuPage(browser, base);
  t.after(() => page.close());
  const rows = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const uv = [], x = [], tris = [];
    // Two perpendicular edges 16 mm apart. Distant faces give enough
    // buckets to avoid accidentally finding the target by a hash collision.
    for (let i = 0; i < 10; i++) {
      const u = i < 2 ? 5 : 5 + 100 * i;
      uv.push(-1,0, 1,0, 0,1);
      if (i === 0) x.push(4,5,16, 6,5,16, 5,5,17);
      else if (i === 2) x.push(u-1,4,0, u+1,4,0, u,6,0);
      else x.push(u,4,0, u,6,0, u,5,-1);
      tris.push(3*i, 3*i+1, 3*i+2);
    }
    // A free probe above face 2 has no incident triangle to trigger
    // a reverse query. Only its own vertex search can arrest it.
    const probe = x.length / 3;
    x.push(205,5,16);
    uv.push(0,0);
    const model = buildModel(uv.map(v => v/1000), x.map(v => v/1000), tris, {
      density: .2, material: orthotropic(300, 300, .3, 40, .1), bending: 2e-5 });
    const sim = new ClothSim(device, model, { dt: 1/60, iterations: 0, gravity: [0,0,0], selfContact: { truncate: true } });
    await sim.ready;
    const velocity = new Float32Array(4 * model.n);
    for (let j = 0; j < 3; j++) velocity[4*j + 2] = -.032 / sim.dt;
    velocity[4*probe + 2] = -.032 / sim.dt;
    const rows = [];
    // A reverse vertex query can mask a missed edge. Exercise each
    // narrow phase alone and the full solver with both enabled.
    for (const omit of ["self-vt", "self-ee", null]) {
      sim.setPositions(model.x);
      device.queue.writeBuffer(sim.v, 0, velocity);
      if (omit) {
        const enc = device.createCommandEncoder(), pass = enc.beginComputePass();
        sim.encodePasses(pass, sim.passes.begin);
        sim.self.encodeGrid(pass);
        sim.encodePasses(pass, sim.self.solvedPasses.filter(({ p }) => p.label !== omit));
        pass.end();
        device.queue.submit([enc.finish()]);
      } else sim.step();
      const y = await sim.readPositions();
      rows.push({ omit, gap: (y[2] + y[5] - y[11] - y[14]) / 2, height: y[3*probe + 2],
        overflow: await sim.self.overflowCount() });
    }
    sim.destroy();
    device.destroy();
    return rows;
  });
  for (const { omit, gap, height, overflow } of rows) {
    assert.ok(gap >= .001 && gap < .005, `expected forward travel with separation, got ${gap}`);
    if (omit === "self-vt") assert.ok(Math.abs(height + .016) < 1e-6);
    else assert.ok(height >= .001 && height < .005, `vertex missed the face at ${height}`);
    assert.equal(overflow, 0);
  }
  assert.deepEqual(errors, []);
});

test("skew cloth edges receive contact at the quarter point even when their midpoints miss", async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const results = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const { SELF_SLOTS } = await import("/live/engine/self-gpu.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const rows = [];
    // An edge 24 mm long above a perpendicular edge at x=6 or 18 mm.
    // All old samples are at least 6 mm away, outside the 5 mm query.
    for (const [u, shift, restGap = 11, thickness = 1] of [
      [6, 0], [18, 0], [6, -11.8], [18, -12.2],
      // A gathered waistband can start inside the requested 2 mm offset
      // or between that offset and the 3 mm penalty radius. Units are mm.
      [6, 0, 1.25, 2], [18, 0, 2.5, 2],
    ]) {
      const uv = [0,0, 24,0, 12,10, 0,0, 12,0, 6,10].map(x => x / 1000);
      // Translate through a cell boundary without changing the contact.
      const points = [0,0,0, 24,0,0, 12,0,-10, u,-6,1, u,6,1, u,0,11]
        .map((x, i) => (x + (i % 3 === 0 ? shift : 0)) / 1000);
      // Translate the opposing triangle without changing its edge lengths.
      const rest = points.map((x, k) => k >= 9 && k % 3 === 2 ? x + (restGap - 1) / 1000 : x);
      const model = buildModel(uv, rest, [0,1,2, 3,4,5], {
        density: .2, material: orthotropic(300, 300, .3, 40, .1), bending: 2e-5 });
      const sim = new ClothSim(device, model, { solver: "vbd", gravity: [0,0,0],
        selfContact: { penaltyRadius: .003, thickness: thickness / 1000 } });
      await sim.ready;
      sim.setPositions(Float32Array.from(points));
      const enc = device.createCommandEncoder(), pass = enc.beginComputePass();
      sim.encodePasses(pass, sim.passes.begin);
      sim.self.encodeGrid(pass);
      sim.encodePasses(pass, sim.passes.gradient);
      pass.end();
      device.queue.submit([enc.finish()]);
      const planes = new Float32Array(await readBuffer(device, sim.contactBuf, sim.selfLists.offset));
      const e = sim.edges.findIndex((v, i) => i % 2 === 0 && v === 0 && sim.edges[i + 1] === 1) / 2;
      if (e < 0) throw Error("Missing test edge");
      const k = 12 * (model.n + sim.E + SELF_SLOTS * (model.n + e));
      const grad = await sim.readGradient();
      const z = Array.from({ length: 6 }, (_, i) => grad[i * 3 + 2]);
      rows.push({ u, shift, restGap, thickness, alpha: planes[k + 3], normalZ: planes[k + 6],
        radius: planes[k + 7], force: planes[k + 11], z,
        bary: Array.from(planes.slice(k, k + 3)), overflow: await sim.self.overflowCount() });
      sim.destroy();
    }
    device.destroy();
    return rows;
  });
  console.log(results);
  for (const row of results) {
    assert.ok(Math.abs(row.alpha - row.u / 24) < 1e-5);
    assert.ok(row.normalZ < -.999);
    const targetMm = Math.min(3, Math.max(row.restGap, row.thickness));
    assert.ok(Math.abs(row.radius * 1000 - targetMm) < 1e-4, `pair radius ${row.radius * 1000} vs ${targetMm} mm`);
    assert.ok(Math.abs(row.force - (targetMm - 1)) < 1e-4, "lagged load at 1 mm with a 1000 N/m penalty");
    assert.ok(row.bary.every((b, i) => Math.abs(b - [.5, .5, 0][i]) < 1e-5));
    const [a, b] = row.z;
    assert.ok(a + b > 0 && Math.abs(b / (a + b) - row.alpha) < 1e-4);
    assert.ok(Math.abs(row.z.reduce((sum, g) => sum + g, 0)) < 1e-4, "internal normal force must sum to zero");
    assert.equal(row.overflow, 0);
  }
  assert.deepEqual(errors, []);
  await page.close();
});

for (const solver of ["vbd", "nedo"]) test(`fast opposing edges slide and pinch outside the initial query with ${solver}`, {
  skip: solver === "nedo" && !existsSync(STAGED) && "weights not staged",
}, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const rows = await page.evaluate(async solver => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    let nedo;
    if (solver === "nedo") {
      const { parseFtxnedo } = await import("/live/engine/nedo-weights.mjs");
      nedo = await parseFtxnedo(await (await fetch("/live/nedo-2026-12-05.ftxnedo")).arrayBuffer());
    }
    // Edge 0–1 and edge 3–4 meet at 1/4 and 1/2. From a 6 mm
    // separation they would cross at 2/3 of this 1/300 s step. Sliding
    // moves the meeting point along edge 0–1 or off its end entirely.
    const rows = [];
    for (const pinch of [false, true]) {
      const uv = [0,0, 24,0, 12,10, 0,0, 12,0, 6,10];
      const x = [0,0,0, 24,0,0, 12,0,-10, 6,-6,6, 6,6,6, 6,0,16], tris = [0,1,2, 3,4,5];
      if (pinch) {
        // Turn the middle sheet flat and bring two outer walls in symmetrically.
        x[7] = 10; x[8] = 0;
        x.push(6,-6,-6, 6,6,-6, 6,0,-16);
        uv.push(0,0, 12,0, 6,10);
        tris.push(6,7,8);
      }
      const start = x.map(v => v / 1000);
      const model = buildModel(uv.map(v => v / 1000), start, tris, {
        density: .2, material: orthotropic(300, 300, .3, 40, .1), bending: 2e-5 });
      const sim = new ClothSim(device, model, { solver, nedo, measure: true, gravity: [0,0,0], dt: 1/300, damping: 0,
        selfContact: { penaltyRadius: .003, penaltyStiffness: 20000 } });
      await sim.ready;
      // At 9 m/s the upper triangle would pass entirely through the
      // lower one. The two free endpoints alone each have zero hits.
      const speeds = [[0,-2.7], [1.35,-1.35], [0,-.6], [2.7,2.7], [0,2.7],
        // Free flight ends 2 mm away. Repeat in translated frames and
        // with tangential motion, without ever changing sides.
        [0,-1.2], [.6,-.6], [.8,-.4], [0,-1.2,.9],
        // Start inside the 5 mm query. Slide 30 mm sideways while closing
        // 6 mm. The closest pass is (4.8*30 - 6*6) / hypot(30,6) > 3 mm.
        [0,-1.8,-9,4.8],
        [0,-2.7,2.7], [0,-2.7,4.5], [0,-2.7,-6.3], [0,-9], [4.5,-4.5]];
      for (const [a, b, slide = 0, gap = 6] of pinch ? speeds.slice(0, 1) : speeds) {
        sim.setPositions(start.map((v, k) => k >= 9 && k % 3 === 2 ? v + (gap - 6) / 1000 : v));
        device.queue.writeBuffer(sim.v, 0, Float32Array.from({ length: 4 * model.n }, (_, k) => {
          if (k % 4 === 0 && k >= 12) return slide;
          return k % 4 === 2 ? (k < 12 ? a : k < 24 ? b : -b) : 0;
        }));
        sim.step(1);
        // measure refreshes the gradient after NeDO's final polish.
        const residual = solver === "nedo" ? Math.hypot(...await sim.readGradient()) : null;
        rows.push({ a, b, slide, gap, tris, edges: Array.from(sim.edges),
          x: Array.from(await sim.readPositions()), overflow: await sim.self.overflowCount(), residual });
      }
      sim.destroy();
      if (!pinch) {
        // Opt-in displacement truncation must work through VBD-only
        // startup and the selected solver. A small rigid translation
        // lies inside the motion budget and must pass through intact.
        const dat = new ClothSim(device, model, { solver, nedo, gravity: [0,0,0], dt: 1/300,
          selfContact: { truncate: true, penaltyRadius: .003, penaltyStiffness: 20000 } });
        await dat.ready;
        device.queue.writeBuffer(dat.v, 0, Float32Array.from({ length: 4 * model.n }, (_, k) => k % 4 === 2 ? .15 : 0));
        const encoder = device.createCommandEncoder(), pass = encoder.beginComputePass();
        dat.encodeSubstep(pass, 0, true);
        dat.encodeSubstep(pass);
        pass.end();
        device.queue.submit([encoder.finish()]);
        const p = await dat.readPositions();
        for (let k = 0; k < p.length; k++) {
          const expected = start[k] + (k % 3 === 2 ? .001 : 0);
          if (!(Math.abs(p[k] - expected) < 1e-6)) throw Error(`DAT rigid motion at ${k}: ${p[k]} vs ${expected}`);
        }
        dat.destroy();
        // Free fall of a coplanar patch. A 1/60 s step asks for 2.725 mm
        // beyond the inertial segment. DAT must limit the final sweep too,
        // without pinning a corner on a spurious tangential plane.
        const { sheet } = await import("/live/engine/cloth-mesh.mjs");
        const { readBuffer } = await import("/live/engine/nedo-net.mjs");
        const s = sheet(3, 3, .01);
        const flat = buildModel(s.uv, s.x, s.tris, {
          density: .2, material: orthotropic(300, 300, .3, 40, .1), bending: 2e-5 });
        const fall = new ClothSim(device, flat, { solver, nedo, dt: 1/60, polish: 10, measure: true,
          selfContact: { truncate: true } });
        await fall.ready;
        fall.step();
        const y = await fall.readPositions();
        const v = new Float32Array(await readBuffer(device, fall.v, 16 * flat.n));
        for (let j = 0; j < flat.n; j++) {
          const dz = y[3*j + 2];
          if (!(Math.abs(dz + fall.self.params.budget) < 1e-6 &&
                Math.abs(v[4*j + 2] * fall.dt - dz) < 1e-8)) throw Error(`DAT fall at ${j}: ${dz}`);
        }
        fall.destroy();
      }
    }
    device.destroy();
    return rows;
  }, solver);
  for (const { a, b, slide, gap, tris, edges, x, overflow, residual } of rows) {
    const freeMm = gap + (b - a) * 1000 / 300;
    const alpha = slide === 0 ? .25 : (6 + slide * Math.min(gap / (a-b), 1000 / 300)) / 24;
    if (freeMm < -20) {
      const free = t => [0,0,0, 24,0,0, 12,0,-10, 6,-6,6, 6,6,6, 6,0,16]
        .map((v,k) => v / 1000 + (k%3 === 2 ? t * (k < 9 ? a : b) / 300 : 0));
      const hits = t => crossings(free(t), tris, edges, true).count;
      assert.equal(hits(0), 0);
      assert.ok(hits(.3) > 0);
      assert.equal(hits(1), 0);
    }
    // A missed edge has no impact point. Check its actual ends instead
    // of extrapolating the cloth to a fictitious negative barycentric.
    if (alpha < 0) {
      for (let i = 0; i < 6; i++) {
        const initial = [0, 0, -10, gap, gap, gap + 10][i];
        const expected = initial + (i < 3 ? a : b) * 1000 / 300;
        assert.ok(Math.abs(x[3*i+2] * 1000 - expected) < .001,
          JSON.stringify({ a, b, slide, gap, i, expected, actual: x[3*i+2] * 1000 }));
      }
    }
    const middle = alpha < 0 ? x[2] : (1 - alpha)*x[2] + alpha*x[5];
    const gapMm = 1000 * ((x[11] + x[14]) / 2 - middle);
    assert.ok(x.every(Number.isFinite));
    assert.equal(overflow, 0);
    if (freeMm >= 3 || alpha < 0) assert.ok(Math.abs(gapMm - freeMm) < .001, JSON.stringify({ a, b, slide, gapMm, freeMm }));
    else if (freeMm > 0) {
      // A 3 mm gap alone can hide strain or a large unbalanced impulse.
      assert.ok(Math.abs(gapMm - 3) < .05, JSON.stringify({ a, b, slide, gapMm, freeMm }));
      if (solver === "nedo") assert.ok(residual < .0005, JSON.stringify({ a, b, slide, residual }));
    } else {
      assert.ok(gapMm > Math.max(1, freeMm + .1), JSON.stringify({ a, b, slide, gapMm, freeMm }));
      // At 9 m/s a nearly correct separation previously hid a 0.21 N
      // residual on the stationary lower sheet and its moving neighbour.
      if (solver === "nedo" && a === 0 && b === -9) {
        assert.ok(Math.abs(gapMm - 3) < .05 && residual < .05, JSON.stringify({ gapMm, residual }));
      }
    }
    if (tris.length === 9) assert.ok(1000 * (middle - (x[20] + x[23]) / 2) > 1, "lower wall passed through");
    assert.equal(crossings(x, tris, edges, true).count, 0);
  }
  assert.deepEqual(errors, []);
  await page.close();
});

test("a sheet piling onto itself on the floor: no cloth-cloth crossing with cloth-cloth contact", { skip: !existsSync(STAGED) && "weights not staged", timeout: 3600_000 }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  page.on("console", m => { if (m.type() === "log") console.log("  page:", m.text()); });
  const runs = await page.evaluate(async ({ frames }) => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { parseFtxnedo } = await import("/live/engine/nedo-weights.mjs");
    const w = await parseFtxnedo(await (await fetch("/live/nedo-2026-12-05.ftxnedo")).arrayBuffer());
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const out = [];
    // as LiveEngine sets them for the page
    const pageSelf = { thickness: 1e-3, penaltyRadius: 3e-3, penaltyStiffness: 20000 };
    for (const [solver, self] of [["vbd", null], ["vbd", pageSelf], ["vbd", pageSelf], ["nedo", pageSelf]]) {
      // a 24 × 24 sheet of 12.5 mm cells standing on its edge 1 cm above the floor, with a small sideways wave so it
      // buckles one way
      const s = sheet(24, 24, 0.0125);
      const x = new Float64Array(s.x.length);
      const vMin = Math.min(...s.uv.filter((_, k) => k % 2 === 1));
      for (let i = 0; i < s.x.length / 3; i++) {
        const u = s.uv[2 * i], v = s.uv[2 * i + 1];
        x[3 * i] = u; x[3 * i + 1] = 0.004 * Math.sin(9 * v + 2 * u); x[3 * i + 2] = 0.01 + v - vMin;
      }
      const model = buildModel(s.uv, x, s.tris, { density: 0.2, material: orthotropic(300, 300, 0.3, 40, 0.1), bending: 2e-5 });
      const sim = new ClothSim(device, model, { solver, iterations: solver === "nedo" ? 5 : undefined, damping: 10,
        contact: { radius: 2e-3, stiffness: 1000, friction: 0.4 }, nedo: { W: w.W, D: w.D, params: w.params }, selfContact: self });
      await sim.ready;
      sim.setColliders({ floorZ: 0 });
      const t0 = performance.now();
      const samples = [];
      for (let f = 0; f < frames; f++) {
        sim.step(5);
        samples.push(Array.from(await sim.readPositions()));
      }
      const d = await sim.diagnostics();
      const overflow = sim.self ? await sim.self.overflowCount() : 0;
      out.push({ solver, self: !!self, samples, tris: Array.from(model.tris), edges: Array.from(sim.edges), nonFinite: d.nonFinite,
        dt: sim.dt, iterations: sim.iterations, polish: sim.polish,
        minFloorMm: 1000 * d.minDistance, wall: (performance.now() - t0) / 1000, overflow, params: sim.self?.params ?? null });
      sim.destroy();
    }
    device.destroy();
    return out;
  }, { frames: FRAMES });
  const [plain, ...withSelf] = runs.map(r => {
    assert.equal(r.samples.length, FRAMES);
    let minZ = Infinity;
    const hits = r.samples.map((x, frame) => {
      assert.ok(x.length && x.every(Number.isFinite), `bad sample ${frame}`);
      for (let k = 2; k < x.length; k += 3) minZ = Math.min(minZ, x[k]);
      return { frame, ...crossings(x, r.tris, r.edges) };
    });
    const firstHit = hits.find(h => h.count);
    console.log(JSON.stringify({ solver: r.solver, self: r.self, dt: r.dt, iterations: r.iterations, polish: r.polish,
      samples: hits.length, minSignedFloorMm: minZ * 1000, firstHit: firstHit ?? null, peak: Math.max(...hits.map(h => h.count)) }));
    return { ...r, crossings: hits.at(-1).count, firstHit };
  });
  for (const r of [plain, ...withSelf]) {
    console.log(`${r.solver}, ${r.self ? "with" : "without"} cloth-cloth contact: ${r.crossings} edge-triangle crossings after ${FRAMES} frames ` +
      `(${(FRAMES * 5 / 300).toFixed(2)} s of cloth, ${r.wall.toFixed(1)} s wall on SwiftShader), non-finite ${r.nonFinite}, ` +
      `floor clearance ${r.minFloorMm.toFixed(2)} mm${r.self ? `, grid overflow ${r.overflow}` : ""}`);
  }
  console.log("self-contact parameters:", JSON.stringify(withSelf[0].params));
  assert.ok(plain.crossings > 0, "the scene must make an unprotected sheet cross itself, or it tests nothing");
  // Listing the contact pairs in arrival order once put the cloth millimetres off here, differently in every run.
  assert.ok(withSelf[0].samples.every((x, f) => x.every((v, k) => v === withSelf[1].samples[f][k])), "the same pile twice must end in the same place");
  for (const r of withSelf) {
    assert.equal(r.nonFinite, 0, `${r.solver}: non-finite`);
    assert.equal(r.overflow, 0, `${r.solver}: grid entries dropped`);
    assert.equal(r.firstHit, undefined, `${r.solver}: transient piercing ${JSON.stringify(r.firstHit)}`);
    assert.equal(r.crossings, 0, `${r.solver}: cloth-cloth crossings with contact`);
  }
  assert.deepEqual(errors, []);
  await page.close();
});
