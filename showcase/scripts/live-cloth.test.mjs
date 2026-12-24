// The WebGPU cloth step (public/live/engine/cloth-gpu.mjs) in headless Chromium on SwiftShader:
//  1. the GPU elastic gradient equals an f64 reference of the production element formulas
//     (crates/ftx-drape/src/elements.rs MembraneElement::local and Hinge::local gradients);
//  2. a sheet dropped on a sphere, solved by vertex block descent (the live figure's solver) and by NeDO with the
//     pinned checkpoint, stays finite, stays outside the sphere and drapes over it.
//   node --test scripts/live-cloth.test.mjs
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { colourVertices } from "../public/live/engine/cloth-gpu.mjs";
import { garmentModel } from "../public/live/engine/live-engine.mjs";
import { launchWebGpu, startServer, webGpuPage } from "./live/webgpu-harness.mjs";
import { STAGED } from "./stage-nedo-weights.mjs";

let server, base, browser;
before(async () => {
  ({ server, base } = await startServer());
  browser = await launchWebGpu();
});
after(async () => {
  await browser?.close();
  server?.close();
});

test("every live garment solves in six vertex colours, and no element joins two vertices of one colour", () => {
  for (const garment of ["bolero", "sundress", "trousers", "dolman"]) {
    const read = f => readFileSync(new URL(`../public/live/${garment}/${f}`, import.meta.url));
    const [cloth] = JSON.parse(read("manifest.json")).cloths; // a garment's cloths share one mesh
    const { n, tris, hinges, elastics } = garmentModel(JSON.parse(read(cloth.header)), new Uint8Array(read(cloth.data)));
    const { order, ranges, colour } = colourVertices(n, tris, hinges, elastics);
    assert.equal(ranges.length, 6, garment);
    assert.deepEqual(Array.from(order).sort((a, b) => a - b), Array.from({ length: n }, (_, i) => i));
    ranges.forEach(([start, count], c) => assert.ok(order.subarray(start, start + count).every(v => colour[v] === c)));
    for (const [list, size] of [[tris, 3], [hinges, 4], [elastics ?? [], 2]]) {
      for (let i = 0; i < list.length; i += size) {
        const vertices = [...new Set(list.subarray(i, i + size))];
        assert.equal(new Set(vertices.map(v => colour[v])).size, vertices.length, `${garment}: element at ${i}`);
      }
    }
  }
});

test("lagged friction and deep contacts follow the moving form, including outside the rest grid", async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const { samples, recovery, cells } = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { BodyCollider } = await import("/live/engine/body-gpu.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const s = sheet(3, 3, 0.005);
    const model = buildModel(s.uv, s.x, s.tris, { density: 0.2, material: orthotropic(300, 300, 0.3, 40), bending: 1e-5 });
    const sim = new ClothSim(device, model, { contact: { radius: 0.002, stiffness: 20000, friction: 0.4 } });
    const plane = sheet(2, 2, 0.03);
    const body = new BodyCollider(device, {
      rest: Float32Array.from(plane.x), tris: Uint32Array.from(plane.tris), k: 1, boneCount: 1,
      bones: new Uint32Array(4), weights: new Float32Array(4).fill(1),
    }, { bounds: { lo: [-0.02, -0.02, -0.01], hi: [0.02, 0.02, 0.01] } });
    body.attach(sim);
    await Promise.all([sim.ready, body.ready]);
    const result = [];
    let start = 0;
    for (const [dz, gap] of [[0, 0.0019], [0.0005, 0.0019], [-0.0005, 0.0019], [0.0005, 0.0022]]) {
      const end = start + dz;
      sim.setPositions(s.x.map((x, i) => i % 3 === 2 ? start + gap : x));
      sim.setColliders({ spheres: [{ c0: [0, 0, start - 0.01], c1: [0, 0, end - 0.01], r: 0.01 }] });
      body.setPose(new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, end]), 1);
      for (const mesh of [false, true]) {
        const enc = device.createCommandEncoder();
        if (mesh) body.encodeFrame(enc);
        const pass = enc.beginComputePass();
        sim.encodePasses(pass, mesh ? sim.colliderPassFor(0) : sim.passes.collide);
        pass.end();
        device.queue.submit([enc.finish()]);
        const rows = new Float32Array(await readBuffer(device, sim.contactBuf, (sim.n + sim.E) * 48));
        const load = i => rows[i * 12 + 7];
        const loads = mesh ? Array.from({ length: sim.n + sim.E }, (_, i) => load(i)) : [load(4)];
        result.push({ mesh, dz, gap, end, plane: rows[4 * 12 + 2], travel: rows[4 * 12 + 10],
          min: Math.min(...loads), max: Math.max(...loads) });
      }
      start = end;
    }
    // The square's two triangles have the same swept box. Every occupied
    // cell must contain both face IDs, even at the first and last offsets.
    const grid = new Uint32Array(await readBuffer(device, body.grid, body.grid.size));
    const entries = grid.subarray(body.nCells + 1);
    const cells = [];
    for (let j = 0; j < body.nCells; j++) {
      if (grid[j] !== grid[j + 1]) cells.push([...entries.subarray(grid[j], grid[j + 1])].sort());
    }
    // Move the cloth without clearing the last contact, as a solver step would.
    // The body stops, then reverses while the sample is deep below the search band.
    const recovery = [];
    for (const [height, z, dx] of [[0.0005, -0.05, 0], [0, -0.05, 0], [0, -0.05, 0.2],
      [0.15, 0.151, 0], [0.15, 0.4, 0], [-0.15, -0.149, 0]]) {
      const x = new Float32Array(4 * sim.n);
      for (let i = 0; i < sim.n; i++) x.set([s.x[3 * i] + dx, s.x[3 * i + 1], z, 1], 4 * i);
      device.queue.writeBuffer(sim.xPrev, 0, x);
      body.setPose(new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, height]), 1);
      const enc = device.createCommandEncoder();
      body.encodeFrame(enc);
      const pass = enc.beginComputePass();
      sim.encodePasses(pass, sim.colliderPassFor(0));
      pass.end();
      device.queue.submit([enc.finish()]);
      const rows = new Float32Array(await readBuffer(device, sim.contactBuf, (sim.n + sim.E) * 48));
      recovery.push([4, sim.n].map(i => ({ active: rows[i * 12 + 3], plane: rows[i * 12 + 2],
        travel: rows[i * 12 + 10], load: rows[i * 12 + 7] })));
    }
    body.destroy(); sim.destroy(); device.destroy();
    return { samples: result, recovery, cells };
  });
  assert.ok(cells.length > 1);
  for (const cell of cells) assert.deepEqual(cell, [0, 1]);
  console.log(samples);
  assert.equal(samples.length, 8);
  for (const s of samples) {
    const expected = 20000 * Math.max(0, 0.002 - s.gap);
    assert.ok(Math.abs(s.plane - s.end) < 1e-7 && Math.abs(s.travel - s.dz) < 1e-7);
    assert.ok(Math.abs(s.min - expected) < 1e-4 && Math.abs(s.max - expected) < 1e-4, JSON.stringify(s));
  }
  console.log(recovery);
  for (const [step, [height, dz]] of [[0.0005, 0], [0, -0.0005], [null], [0.15, 0.15], [null], [-0.15, -0.3]].entries()) {
    for (const row of recovery[step]) {
      assert.equal(row.active, height === null ? 0 : 1, JSON.stringify(row));
      assert.ok(Math.abs(row.plane - (height ?? 0)) < 1e-7 && Math.abs(row.travel - (dz ?? 0)) < 1e-7, JSON.stringify(row));
      if (step <= 1) assert.ok(Math.abs(row.load - 1050) < 1e-3);
    }
  }
  assert.deepEqual(errors, []);
  await page.close();
});

test("the VBD start keeps rigid motion and the inertial target when a fast fold would crush a panel", async t => {
  const { page, errors } = await webGpuPage(browser, base);
  t.after(() => page.close());
  const [plain, guarded] = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { materialStrain } = await import("/live/engine/live-engine.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const s = sheet(5, 5, .012);
    // Synthetic impact using the bolero shirting export and preview compression assumption.
    const model = buildModel(s.uv, s.x, s.tris, {
      density: .12, material: orthotropic(8542, 8542, 0, 1708.4, .04), bending: 4.42e-6,
    });
    model.compressionModel = "principal";
    const runs = [];
    for (const limitPrediction of [false, true]) {
      const sim = new ClothSim(device, model, {
        limitPrediction, iterations: 14, dt: 1 / 300, gravity: [0, 0, 0], rayleighMem: .0018,
      });
      await sim.ready;
      const sample = async (spin, impact, drift) => {
        sim.setPositions(s.x);
        const v = new Float32Array(sim.n * 4);
        for (let i = 0; i < sim.n; i++) {
          v[4*i] = -spin * s.x[3*i+1] + (i === 12 ? impact : 0);
          v[4*i+1] = spin * s.x[3*i];
          v[4*i+2] = drift;
        }
        device.queue.writeBuffer(sim.v, 0, v);
        sim.step();
        const x = await sim.readPositions();
        const target = new Float32Array(await readBuffer(device, sim.xt, sim.n * 16));
        for (let i = 0; i < sim.n; i++) for (let k = 0; k < 3; k++) {
          const expected = s.x[3*i+k] + sim.dt * v[4*i+k];
          if (!(Math.abs(target[4*i+k] - expected) < 1e-8)) throw Error("changed inertial target");
        }
        return { x: Array.from(x), change: materialStrain(x, model).minimum.change };
      };
      // The rigid motion alone exceeds 5 mm per step. The impact sends
      // the central vertex 30 mm across two 12 mm edges in free flight.
      runs.push({ spin: await sample(120, 0, 3), hit: await sample(0, 9, 0), moving: await sample(0, 9, 3) });
      sim.destroy();
    }
    device.destroy();
    return runs;
  });
  assert.deepEqual(guarded.spin.x, plain.spin.x);
  assert.ok(guarded.hit.change > -10 && guarded.hit.change > plain.hit.change, "local shortening in the impact");
  guarded.hit.x.forEach((v, i) => assert.ok(Math.abs(guarded.moving.x[i] - v - (i % 3 === 2 ? .01 : 0)) < 1e-6));
  assert.deepEqual(errors, []);
});

test("the VBD start limits closing edges at both coarse and fine spacing", async t => {
  const { page, errors } = await webGpuPage(browser, base);
  t.after(() => page.close());
  const results = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { materialStrain } = await import("/live/engine/live-engine.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const rows = [];
    for (const spacing of [.003, .012]) {
      const s = sheet(5, 5, spacing);
      const model = buildModel(s.uv, s.x, s.tris, {
        density: .12, material: orthotropic(8542, 8542, 0, 1708.4, .04), bending: 4.42e-6,
      });
      model.compressionModel = "principal";
      for (const bad of [Number.MIN_VALUE, Number.MAX_VALUE]) {
        const mass = Float64Array.from(model.mass);
        mass[12] = bad;
        try {
          new ClothSim(device, { ...model, mass }, { limitPrediction: true });
          throw Error("accepted a mass that vanishes or overflows on upload");
        } catch (error) {
          if (!(error instanceof RangeError) || !error.message.includes("mass at 12")) throw error;
        }
      }
      const sim = new ClothSim(device, model, {
        gravity: [0, 0, 0], rayleighMem: .0018, limitPrediction: true, iterations: 0,
      });
      await sim.ready;
      // The centre would pass its neighbour. Inspect the starting guess
      // with no sweeps, then replay the same impact through the full solve.
      const v = new Float32Array(4 * model.n);
      v[4 * 12] = 1.1 * spacing / sim.dt;
      const impact = async () => {
        sim.setPositions(s.x);
        device.queue.writeBuffer(sim.v, 0, v);
        sim.step();
        return sim.readPositions();
      };
      const start = await impact();
      // An equally fast transverse step on the fine patch leaves all edge
      // projections unchanged and fits inside the original global radius.
      if (spacing === .003) {
        v[4 * 12 + 2] = v[4 * 12];
        v[4 * 12] = 0;
        const lifted = await impact();
        if (Math.abs(lifted[3 * 12 + 2] - s.x[3 * 12 + 2] - 1.1 * spacing) > 1e-7) throw Error("limited transverse motion");
        v[4 * 12] = v[4 * 12 + 2];
        v[4 * 12 + 2] = 0;
      }
      sim.iterations = 14;
      const solved = materialStrain(await impact(), model);
      rows.push({ edge: (start[3 * 13] - start[3 * 12]) / spacing, min: solved.minimum.change });
      sim.destroy();
    }
    device.destroy();
    return rows;
  });
  for (const row of results) {
    assert.ok(Math.abs(row.edge - 2 / 3) < 1e-6, "limit free closure to a third of the edge");
    assert.ok(row.min > -2, "the solved patch recovers its lengths");
  }
  assert.ok(Math.abs(results[0].edge - results[1].edge) < 1e-6, "same initial edge ratio at both scales");
  assert.deepEqual(errors, []);
});

test("large-strain energy, gradient and first VBD block agree on a cut triangle", async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const results = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const l = 1 / 64, area = l * l / 2;
    const pose = (a, b, c) => [0, 0, 0, a * l, 0, 0, b * l, c * l, 0];
    const model = buildModel([0, 0, l, 0, 0, l], pose(1, 0, 1), [0, 1, 2],
      { density: 0.2, material: orthotropic(400, 225, 0, 60), bending: 0 });
    model.compressionModel = "principal";
    const results = [];
    for (const scale of [0, 400]) {
      const sim = new ClothSim(device, model, {
        iterations: 1, coarse: false, gravity: [0, 0, 0], strainRegularization: scale,
      });
      await sim.ready;
      const k = scale * 300;
      const energy = x => {
        const f = i => [0, 1, 2].map(j => (x[i + j] - x[j]) / l);
        const dot = (a, b) => a.reduce((v, s, i) => v + s * b[i], 0);
        const u = (dot(f(3), f(3)) - 1) / 2, v = (dot(f(6), f(6)) - 1) / 2;
        const shear = dot(f(3), f(6));
        return area * ((400 * u ** 2 + 225 * v ** 2 + 60 * shear ** 2) / 2
          + k / 6 * (u ** 2 + v ** 2 + shear ** 2 / 2) ** 3);
      };
      for (const [a, b, c] of [[1, 0, 1], [0.75, 0.125, 1.125], [0.875, 0, 1], [1.125, 0, 1]]) {
        const x = pose(a, b, c);
        sim.setPositions(x);
        const enc = device.createCommandEncoder(), pass = enc.beginComputePass();
        sim.encodePasses(pass, sim.passes.gradient);
        pass.end();
        device.queue.submit([enc.finish()]);
        const g = new Float32Array(await readBuffer(device, sim.grad, sim.grad.size));
        const d = 1e-8;
        const diff = x.map((_, i) => {
          const shifted = h => energy(x.map((v, j) => i === j ? v + h : v));
          return (shifted(d) - shifted(-d)) / (2 * d) - g[i + Math.floor(i / 3)];
        });
        let blockError = 0;
        if (b === 0) {
          // The right-angle vertex moves first. Invert its in-plane 2×2 block independently.
          const u = (a * a - 1) / 2, extra = k * u ** 4, s = area * u * (400 + extra);
          const inertia = model.mass[0] / sim.dt ** 2 + Math.max(0, s) / l ** 2;
          const shear = 60 + extra / 2;
          const xx = inertia + (400 + 5 * extra + shear) * a ** 2 / 2;
          const yy = inertia + (225 + extra + shear) / 2;
          const xy = shear * a / 2, factor = (a * s / l) / (xx * yy - xy * xy);
          sim.step();
          const y = await sim.readPositions();
          blockError = Math.hypot(y[0] - yy * factor, y[1] + xy * factor, y[2]);
        }
        results.push({ scale, a, b, energyError: Math.abs(g[3] + g[7] + g[11] - energy(x)),
          gradientError: Math.max(...diff.map(Math.abs)), blockError });
      }
      sim.destroy();
    }
    device.destroy();
    return results;
  });
  assert.deepEqual(errors, []);
  for (const r of results) {
    assert.ok(r.energyError < 1e-8 && r.gradientError < 2e-6 && r.blockError < 1e-8, JSON.stringify(r));
  }
});

test("Rayleigh references follow the starting stretch and signed fold, including after a pose reset", async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const samples = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const l = 0.02;
    // Stretch the shared x edge. Fold the lower triangle about it, preserving both y lengths.
    const pose = (a, t) => [0, 0, 0, a * l, 0, 0, 0, l, 0, 0, -l * Math.cos(t), l * Math.sin(t)];
    const model = buildModel([0, 0, l, 0, 0, l, 0, -l], pose(1, 0), [0, 1, 2, 1, 0, 3],
      { density: 0.2, material: orthotropic(300, 300, 0.3, 40), bending: 1e-5 });
    const result = [];
    for (const shells of [false, true]) {
      if (shells) Object.assign(model, { bendingModel: "discrete_shells", compressionModel: "principal",
        hingeDihedralWeight: [1], hingeOrient: [-1], hingeRest: [0] });
      const sim = new ClothSim(device, model, { iterations: 3, rayleighMem: 0.0018, rayleighBend: 0.002 });
      await sim.ready;
      for (const [a, t] of [[1.08, 0.65], [1.02, -0.3], [1, 0]]) {
        sim.setPositions(pose(a, t));
        sim.step();
        const rows = new Float32Array(await readBuffer(device, sim.xSnap, sim.xSnap.size));
        const strain = (a * a - 1) / 2;
        const bend = shells ? [-t, 1, 0] : [0, l * (Math.cos(t) - 1), -l * Math.sin(t)];
        const expected = [strain, 0, 0, 0, strain, 0, 0, 0, ...bend];
        result.push({ shells, a, t, error: Math.max(...expected.map((v, i) => Math.abs(v - rows[4 * sim.n + i]))) });
      }
      sim.destroy();
    }
    device.destroy();
    return result;
  });
  assert.equal(samples.length, 6);
  for (const s of samples) assert.ok(s.error < 2e-5, JSON.stringify(s));
  assert.deepEqual(errors, []);
  await page.close();
});

test("a light, stiff strip left to itself loses its motion in far fewer sweeps than convergence needs", async t => {
  // Satin's stiffness and weight, no gravity: nothing drives the strip, so its speed may only fall (ftx-1dou). Two ways
  // of ordering the sweeps failed that, each on one kind of strip. Turning round after every sweep, 89 of 96 free strips
  // kept moving; always sweeping the same way, 43 of 96 strips with one end a million times too heavy (M4 Pro). With that
  // end rounding matters and the outcome changes from start to start, on any engine, so a real GPU counts over twelve.
  // SwiftShader takes about a minute a start: there one free strip, and the two held ones that always ran away before.
  const real = process.env.LIVE_GPU === "1";
  const { page, errors } = await webGpuPage(browser, base);
  const run = (weight, starts) => page.evaluate(async ({ weight, starts }) => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { readBuffer } = await import("/live/engine/nedo-net.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const s = sheet(4, 30, 0.01), edge = Math.min(...s.uv.filter((_, k) => k % 2 === 1));
    const model = buildModel(s.uv, s.x, s.tris, { density: 0.125, material: orthotropic(40191, 40191, 0.3, 8038), bending: 1e-5 });
    const held = i => s.uv[2 * i + 1] - edge < 1e-9;
    for (let i = 0; i < model.n; i++) if (held(i)) model.mass[i] *= weight;
    const sim = new ClothSim(device, model, { damping: 4.55, rayleighMem: 0.0012, rayleighBend: 0.0012, limitPrediction: true,
      iterations: 18, gravity: [0, 0, 0] });
    await sim.ready;
    const result = [];
    for (const start of starts) {
      sim.setPositions(s.x);
      const v = new Float32Array(4 * sim.n);
      for (let i = 0; i < sim.n; i++) if (!held(i)) { v[4 * i + 1] = 0.5; v[4 * i + 2] = 0.05 * Math.sin((14 + start) * s.uv[2 * i + 1] + start); }
      device.queue.writeBuffer(sim.v, 0, v);
      let most = 0;
      for (let done = 0; done < 420;) {
        sim.step(30); done += 30;
        if (done < 240) continue;
        const w = new Float32Array(await readBuffer(device, sim.v, 16 * sim.n));
        let q = 0, m = 0;
        for (let i = 0; i < sim.n; i++) if (!held(i)) { q += w[4 * i] ** 2 + w[4 * i + 1] ** 2 + w[4 * i + 2] ** 2; m++; }
        most = Math.max(most, Math.sqrt(q / m));
      }
      result.push(most);
    }
    sim.destroy(); device.destroy();
    return result;
  }, { weight, starts });
  const text = speeds => speeds.map(v => v.toFixed(3)).join(" ");
  const free = await run(1, real ? [0, 1, 2, 3] : [0]);
  const held = await run(1e6, real ? Array.from({ length: 12 }, (_, i) => i) : [5, 10]);
  t.diagnostic(`top RMS speed between 0.8 and 1.4 s, m/s: free ${text(free)}, held ${text(held)}`);
  assert.equal(free.length, real ? 4 : 1);
  assert.equal(held.length, real ? 12 : 2);
  for (const v of free) assert.ok(v < 0.1, `${v} m/s RMS: the free strip gained energy`);
  assert.ok(held.filter(v => !(v < 0.1)).length < held.length / 4, `held strips gained energy: ${text(held)}`);
  assert.deepEqual(errors, []);
  await page.close();
});

test("the whole-cloth step shifts and turns a sheet as a direct solve of the six unknowns does", async t => {
  // Without the turn, live trousers trailed a lifted knee by 24 mm (ftx-x0vx).
  const { page, errors } = await webGpuPage(browser, base);
  const { before, after, target, mass, planes, h, r, k } = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const s = sheet(6, 9, 0.02), r = 0.002, k = 1000;
    const model = buildModel(s.uv, s.x, s.tris, { density: 0.2, material: orthotropic(300, 300, 0.3, 40), bending: 1e-5 });
    const sim = new ClothSim(device, model, { iterations: 2, turn: true, gravity: [0, 0, 0], contact: { radius: r, stiffness: k, friction: 0 } });
    await sim.ready;
    // every third vertex rests on its own tilted plane, pressed in by up to 0.02 mm; the inertial target is a little off too
    const n = sim.n, before = Array.from(s.x), target = before.map((v, i) => v + 5e-6 * Math.sin(1.7 * i)), planes = [];
    const rows = (x, w) => Float32Array.from({ length: 4 * n }, (_, i) => i % 4 === 3 ? w[i >> 2] : x[3 * (i >> 2) + i % 4]);
    for (let i = 0; i < n; i += 3) {
      const a = [Math.sin(i), Math.cos(2 * i), 1.5], len = Math.hypot(...a), normal = a.map(v => v / len);
      const depth = 2e-5 * (0.5 + 0.5 * Math.sin(3 * i)), point = normal.map((v, c) => before[3 * i + c] - v * (r - depth));
      planes.push({ i, normal, depth });
      device.queue.writeBuffer(sim.contactBuf, 48 * i, new Float32Array([...point, 1, ...normal, 0, 0, 0, 0, 0]));
    }
    device.queue.writeBuffer(sim.x, 0, rows(before, new Float32Array(n)));
    device.queue.writeBuffer(sim.xPrev, 0, rows(before, new Float32Array(n)));
    device.queue.writeBuffer(sim.xt, 0, rows(target, model.mass));
    const enc = device.createCommandEncoder(), pass = enc.beginComputePass();
    sim.encodePasses(pass, [sim.sweepParts.blocks, sim.sweepParts.turn]);
    pass.end();
    device.queue.submit([enc.finish()]);
    const after = Array.from(await sim.readPositions()), mass = Array.from(model.mass);
    sim.destroy(); device.destroy();
    return { before, after, target, mass, planes, h: sim.dt, r, k };
  });
  // Σ JᵀHJ q = Σ Jᵀf over dx = shift + spin × x, about the origin this time: the motion may not depend on the centre
  const A = Array.from({ length: 6 }, () => new Float64Array(7)), n = mass.length;
  const add = (i, normal, weight, force) => {
    const [x, y, z] = before.slice(3 * i, 3 * i + 3), [a, b, c] = normal;
    const row = [a, b, c, y * c - z * b, z * a - x * c, x * b - y * a];
    for (let p = 0; p < 6; p++) { for (let q = 0; q < 6; q++) A[p][q] += weight * row[p] * row[q]; A[p][6] += force * row[p]; }
  };
  for (let i = 0; i < n; i++) for (let c = 0; c < 3; c++) {
    const w = mass[i] / (h * h);
    add(i, [0, 1, 2].map(q => (q === c ? 1 : 0)), w, w * (target[3 * i + c] - before[3 * i + c]));
  }
  for (const { i, normal, depth } of planes) add(i, normal, k, k * depth);
  for (let p = 0; p < 6; p++) for (let q = 0; q < 6; q++) if (q !== p) { const f = A[q][p] / A[p][p]; for (let c = p; c < 7; c++) A[q][c] -= f * A[p][c]; }
  const [sx, sy, sz, wx, wy, wz] = A.map((row, p) => row[6] / row[p]);
  let worst = 0, most = 0, turned = 0;
  for (let i = 0; i < n; i++) {
    const [x, y, z] = before.slice(3 * i, 3 * i + 3), spin = [wy * z - wz * y, wz * x - wx * z, wx * y - wy * x];
    const move = [sx + spin[0], sy + spin[1], sz + spin[2]];
    worst = Math.max(worst, Math.hypot(...move.map((v, c) => v - (after[3 * i + c] - before[3 * i + c]))));
    most = Math.max(most, Math.hypot(...move));
    turned = Math.max(turned, Math.hypot(...spin));
  }
  t.diagnostic(`moves up to ${(1e6 * most).toFixed(1)} µm, ${(1e6 * turned).toFixed(1)} µm of it by turning; differs from the direct solve by ${(1e6 * worst).toFixed(3)} µm`);
  assert.ok(turned > 0.3 * most && Math.hypot(sx, sy, sz) + Math.hypot(wx, wy, wz) < 4.5e-4, "the case must turn the sheet, inside the step's cap");
  assert.ok(worst < 0.01 * most, `${worst} m off the direct solve`);
  assert.deepEqual(errors, []);
  await page.close();
});

test("GPU membrane + hinge gradient equals the f64 reference of the production element formulas",{ skip: !existsSync(STAGED) && "weights not staged" }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const result = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { parseFtxnedo } = await import("/live/engine/nedo-weights.mjs");
    const w = await parseFtxnedo(await (await fetch("/live/nedo-2026-12-05.ftxnedo")).arrayBuffer());
    const s = sheet(9, 7, 0.02);
    // deform: stretch, shear, out-of-plane wave, some compression (exercises the softening branch)
    let seed = 7;
    const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648) - 0.5;
    const x = s.x.map((v, k) => {
      const a = k % 3, i = Math.floor(k / 3);
      const u = s.uv[2 * i], vv = s.uv[2 * i + 1];
      if (a === 0) return u * (u > 0 ? 1.04 : 0.97) + 0.01 * vv + 0.0005 * rnd();
      if (a === 1) return vv * 0.99 + 0.0005 * rnd();
      return 0.01 * Math.sin(20 * u) * Math.cos(15 * vv) + 0.0005 * rnd();
    });
    const material = orthotropic(320, 210, 0.28, 35, 0.05, 1e-3);
    const model = buildModel(s.uv, x, s.tris, { density: 0.2, material, bending: 2e-5 });
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice();
    const sim = new ClothSim(device, model, { nedo: { W: w.W, D: w.D, params: w.params } });
    await sim.ready;
    sim.writePhys([0, 0, 0]);
    const enc = device.createCommandEncoder();
    const pass = enc.beginComputePass();
    sim.encodePasses(pass, sim.passes.gradient);
    pass.end();
    device.queue.submit([enc.finish()]);
    const gpu = await sim.readGradient();
    // f64 reference
    const n = model.n, ref = new Float64Array(3 * n);
    const T = model.tris.length / 3;
    const q = material.q, comp = material.compression, delta = material.transition;
    for (let t = 0; t < T; t++) {
      const v = [model.tris[3 * t], model.tris[3 * t + 1], model.tris[3 * t + 2]];
      const g = [0, 1, 2].map(a => [model.triG[6 * t + 2 * a], model.triG[6 * t + 2 * a + 1]]);
      const f1 = [0, 0, 0], f2 = [0, 0, 0];
      for (let a = 0; a < 3; a++) for (let k = 0; k < 3; k++) { f1[k] += x[3 * v[a] + k] * g[a][0]; f2[k] += x[3 * v[a] + k] * g[a][1]; }
      const dot = (p, r) => p[0] * r[0] + p[1] * r[1] + p[2] * r[2];
      const e = [0.5 * (dot(f1, f1) - 1), 0.5 * (dot(f2, f2) - 1), dot(f1, f2)];
      const eff = e.slice(), dphi = [1, 1];
      for (let i = 0; i < 2; i++) {
        const r = Math.sqrt(comp[i]);
        if (e[i] < 0 && r < 1) { const th = Math.tanh(e[i] / delta); eff[i] = r * e[i] + (1 - r) * delta * th; dphi[i] = r + (1 - r) * (1 - th * th); }
      }
      const sig = [0, 1, 2].map(r => q[r][0] * eff[0] + q[r][1] * eff[1] + q[r][2] * eff[2]);
      const A = model.triArea[t];
      for (let a = 0; a < 3; a++) for (let k = 0; k < 3; k++) {
        ref[3 * v[a] + k] += A * (sig[0] * dphi[0] * g[a][0] * f1[k] + sig[1] * dphi[1] * g[a][1] * f2[k] + sig[2] * (g[a][0] * f2[k] + g[a][1] * f1[k]));
      }
    }
    const H = model.hinges.length / 4;
    for (let h = 0; h < H; h++) {
      const v = model.hinges.subarray(4 * h, 4 * h + 4), kk = model.hingeK.subarray(4 * h, 4 * h + 4);
      const s3 = [0, 0, 0];
      for (let j = 0; j < 4; j++) for (let k = 0; k < 3; k++) s3[k] += kk[j] * x[3 * v[j] + k];
      const c = model.bending * model.hingeWeight[h];
      for (let j = 0; j < 4; j++) for (let k = 0; k < 3; k++) ref[3 * v[j] + k] += c * kk[j] * s3[k];
    }
    let worst = 0, scale = 0;
    for (let k = 0; k < 3 * n; k++) { scale = Math.max(scale, Math.abs(ref[k])); worst = Math.max(worst, Math.abs(gpu[k] - ref[k])); }
    sim.destroy(); device.destroy();
    return { worst, scale, n, T, H };
  });
  console.log(`gradient: ${result.n} vertices, ${result.T} triangles, ${result.H} hinges; max |GPU − f64| ${result.worst.toExponential(2)} of ${result.scale.toExponential(2)}`);
  assert.ok(result.worst <= 1e-4 * result.scale, `gradient error ${result.worst} vs scale ${result.scale}`);
  assert.deepEqual(errors, []);
  await page.close();
});

for (const solver of ["vbd", "nedo"]) test(`a sheet dropped on a sphere drapes over it, finite and outside, solved by ${solver}`, { skip: solver === "nedo" && !existsSync(STAGED) && "weights not staged", timeout: 600000 }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const log = await page.evaluate(async solver => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, sheet, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const { parseFtxnedo } = await import("/live/engine/nedo-weights.mjs");
    const w = solver === "nedo" ? await parseFtxnedo(await (await fetch("/live/nedo-2026-12-05.ftxnedo")).arrayBuffer()) : null;
    const s = sheet(24, 24, 0.02, { z0: 0.33 });
    const model = buildModel(s.uv, s.x, s.tris, { density: 0.2, material: orthotropic(300, 300, 0.3, 40, 0.1), bending: 1e-5 });
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice();
    const sim = new ClothSim(device, model, { solver, dt: 1 / 300, iterations: solver === "nedo" ? 5 : undefined,
      contact: { radius: 2e-3, stiffness: 1000, friction: 0.4 }, nedo: w ? { W: w.W, D: w.D, params: w.params } : undefined });
    sim.setColliders({ floorZ: 0, spheres: [{ c0: [0, 0, 0.15], c1: [0, 0, 0.15], r: 0.15 }] });
    const out = [];
    const t0 = performance.now();
    for (let chunk = 0; chunk < 20; chunk++) {
      sim.step(30);
      const d = await sim.diagnostics();
      out.push({ t: +d.time.toFixed(3), minDistanceMm: +(1000 * d.minDistance).toFixed(3), maxSpeed: +d.maxSpeed.toFixed(3),
        nonFinite: d.nonFinite, logScale: d.logScale?.map(v => +v.toFixed(2)), wall: +((performance.now() - t0) / 1000).toFixed(1) });
      if (d.nonFinite) break;
    }
    const x = await sim.readPositions();
    const centre = 12 * 24 + 12;
    let minZ = Infinity, inside = 0;
    for (let i = 0; i < model.n; i++) {
      minZ = Math.min(minZ, x[3 * i + 2]);
      const dx = x[3 * i], dy = x[3 * i + 1], dz = x[3 * i + 2] - 0.15;
      if (Math.hypot(dx, dy, dz) < 0.15 - 5e-4) inside++;
    }
    sim.destroy(); device.destroy();
    return { out, centreZ: x[3 * centre + 2], cornerZ: x[2], minZ, inside };
  }, solver);
  for (const row of log.out) console.log(JSON.stringify(row));
  console.log(`centre z ${log.centreZ.toFixed(4)} m, corner z ${log.cornerZ.toFixed(4)} m, min z ${log.minZ.toFixed(4)}, vertices inside the sphere ${log.inside}`);
  const last = log.out.at(-1);
  assert.equal(last.nonFinite, 0);
  assert.ok(log.out.every(r => r.minDistanceMm >= -0.5), "a vertex went more than 0.5 mm into a collider");
  assert.equal(log.inside, 0);
  assert.ok(log.centreZ > 0.29 && log.centreZ < 0.31, `centre rests on the sphere top (z ${log.centreZ})`);
  assert.ok(log.cornerZ < 0.25, `corners hang below the top (z ${log.cornerZ})`);
  assert.deepEqual(errors, []);
  await page.close();
});
