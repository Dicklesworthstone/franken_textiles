// The live engine end to end on the baked bolero (public/live/bolero/), in headless Chromium on SwiftShader: the
// drape settled on the live contact model as the page does, held still (it must stay put: a drape that creeps or
// wobbles on a still form is the "jello" this guards against), then the form posed through a scripted sequence (arms up,
// wave, back), the garment solved every frame, then an independent CPU audit of the final state: every cloth vertex
// against the CPU-skinned collision surface (closest point over all triangles, sign from closed-surface winding), and of the
// cloth against itself (every cloth edge through every cloth triangle that shares no vertex with it). Logs telemetry
// with the cloth's principal stretch.
//   node --test scripts/live-engine.test.mjs        (LIVE_SECONDS=n sets the simulated time, default 2;
//                                                    LIVE_AUDIT_EVERY_FRAME=1 checks every submitted pose on the CPU.
//                                                    LIVE_IPC_START=1 starts motion from the page's checked opening
//                                                    with zero velocity (same initial state for both GPU solvers).
//                                                    LIVE_IPC_FRAME=62 also settles this zero-based sample at fixed
//                                                    pose in the production worker (requires the staged wasm).
//                                                    This serializes readbacks and cannot measure real-time performance.
//                                                    LIVE_SHORT_START=1 uses 3+3 settling frames for a cold-start check,
//                                                    LIVE_GARMENT=sundress|trousers|dolman another baked garment,
//                                                    LIVE_MOTION=arms|legs (legs, with a bend and turn, for the trousers),
//                                                    LIVE_SOLVER=nedo the learned optimizer (guarded, polished by
//                                                    block descent), LIVE_ITERS=n its passes or block-descent sweeps
//                                                    per substep; cloth-cloth contact is on for both solvers;
//                                                    LIVE_DUMP=path saves the final cloth, f32 xyz;
//                                                    LIVE_MOTION_DUMP=path audits and saves every frame, f32 xyz in frame order;
//                                                    LIVE_OPTIONS='{...}' engine options as JSON)
import assert from "node:assert/strict";
import { existsSync, writeFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { launchWebGpu, startServer, webGpuPage } from "./live/webgpu-harness.mjs";
import { STAGED } from "./stage-nedo-weights.mjs";
import { materialStrain } from "../public/live/engine/live-engine.mjs";

const GARMENT = process.env.LIVE_GARMENT ?? "bolero";
const MANIFEST = new URL(`../public/live/${GARMENT}/manifest.json`, import.meta.url);
const SOLVER = process.env.LIVE_SOLVER ?? "vbd";
const skip = (SOLVER === "nedo" && !existsSync(STAGED) && "weights not staged") || (!existsSync(MANIFEST) && `${GARMENT} not baked`);
const SECONDS = Number(process.env.LIVE_SECONDS ?? 2);
const CLOTH = process.env.LIVE_CLOTH;
// Raising the arms does not move trousers: they are tried on moving legs and a bending trunk.
const MOTION = process.env.LIVE_MOTION ?? (GARMENT === "trousers" ? "legs" : "arms");
// The experiments' knobs (docs/live-cloth-plan.md): body contact stiffness (N/m), solver and its iterations per substep.
const OPTIONS = { solver: SOLVER, contactStiffness: process.env.LIVE_K ? Number(process.env.LIVE_K) : undefined,
  iterations: process.env.LIVE_ITERS ? Number(process.env.LIVE_ITERS) : undefined,
  ...JSON.parse(process.env.LIVE_OPTIONS ?? "{}") };  // LIVE_OPTIONS: engine options as JSON, for A/B runs
// a settled drape on a still form may drift this much over the held phase (mm, RMS over the cloth's vertices)
const HOLD_DRIFT_MM = 3;

let server, base, browser;
before(async () => {
  if (skip) return;
  ({ server, base } = await startServer());
  browser = await launchWebGpu();
});
after(async () => {
  await browser?.close();
  server?.close();
});

test("a browser-decoded solver and garment session warm up without a second Wasm download", {
  skip: skip || (!existsSync(new URL("../public/live/engine/wasm/ftx_wasm_bg.wasm.gz", import.meta.url)) && "Wasm not staged"),
  timeout: 60_000,
}, async t => {
  const { page, errors } = await webGpuPage(browser, base);
  t.after(() => page.close());
  const requests = [];
  const compressed = (req, res) => {
    requests.push(req.url);
    if (req.url.endsWith(".gz")) res.setHeader("Content-Encoding", "gzip");
  };
  server.prependListener("request", compressed);
  t.after(() => server.off("request", compressed));
  const reply = await page.evaluate(async garment => {
    const dir = "/live/" + garment + "/";
    const { cloths } = await (await fetch(dir + "manifest.json")).json();
    const worker = new Worker("/live/engine/check-worker.mjs", { type: "module" });
    try {
      return await new Promise((resolve, reject) => {
        worker.onerror = e => reject(Error(e.message));
        worker.onmessage = e => resolve(e.data.type);
        worker.postMessage({ type: "warmup", header: dir + cloths[0].header });
      });
    } finally { worker.terminate(); }
  }, GARMENT);
  assert.equal(reply, "warmed");
  assert.deepEqual(requests.filter(url => url.includes(".wasm")), ["/live/engine/wasm/ftx_wasm_bg.wasm.gz"]);
  assert.deepEqual(errors, []);
});

test("a failed contact search or invalid readback preserves the last usable cloth", { skip, timeout: 300_000 }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const cases = await page.evaluate(async garment => {
    const { LiveEngine, webGpuAdapter } = await import("/live/engine/live-engine.mjs");
    const get = f => fetch(`/live/${garment}/${f}`);
    const { form, cloths: [cloth] } = await (await get("manifest.json")).json();
    const body = { header: await (await get(form.header)).json(),
      bin: new Uint8Array(await new Response((await get(form.data)).body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer()) };
    const source = { header: await (await get(cloth.header)).json(), bin: new Uint8Array(await (await get(cloth.data)).arrayBuffer()) };
    const rows = [];
    for (const fault of ["body", "self", "vertex", "healthy"]) {
      const adapter = await webGpuAdapter();
      const engine = await LiveEngine.create(adapter, { body, garment: source, substeps: 1, iterations: 1, selfContact: fault !== "healthy" });
      const { device, sim, ring } = engine;
      // Seed a valid reusable display array. A late vertex failure must not change its prefix.
      engine.syncPositions(engine.latest.positions);
      const before = engine.latest.positions.slice();
      // Hold an earlier, valid GPU result until the failing readback resolves.
      const early = device.createCommandEncoder();
      engine.stageFrame(early, ring[2]);
      device.queue.submit([early.finish()]);
      if (fault === "body") {
        device.queue.writeBuffer(engine.collider.gridU, 28, new Uint32Array([1])); // Grid.dims.w
        await engine.settle(1, 0).then(() => { throw Error("accepted a truncated body grid"); },
          error => { if (error.message !== engine.failure) throw error; });
      } else if (fault === "vertex") {
        device.queue.writeBuffer(sim.x, 0, new Float32Array([99]));
        device.queue.writeBuffer(sim.x, (engine.model.n - 1) * 16 + 8, new Float32Array([NaN]));
        const enc = device.createCommandEncoder();
        engine.stageFrame(enc, ring[0]);
        device.queue.submit([enc.finish()]);
        await engine.readFrame(ring[0], 1, 0);
      } else {
        if (fault === "healthy") {
          // The queue can finish before JS gets the mapped coordinates. While
          // every slot is pending, even a direct step must leave time alone.
          const enc = device.createCommandEncoder();
          for (const slot of ring) engine.stageFrame(enc, slot);
          device.queue.submit([enc.finish()]);
          await device.queue.onSubmittedWorkDone();
          const mappings = ring.map(slot => engine.readFrame(slot, 0, 0));
          const ready = engine.canStep(), submitted = engine.step();
          await Promise.all(mappings);
          if (ready || submitted || engine.frame !== 1 || engine.clothTime !== 0 || engine.collider.frames !== 0) {
            throw Error("advanced without a free readback slot");
          }
          if (!engine.readbacksComplete() || !engine.canStep()) throw Error("readback slots did not recover");
        }
        if (fault === "self") device.queue.writeBuffer(sim.self.uniform, 16, new Uint32Array([1])); // SelfParams.capacity
        if (!engine.step()) throw Error("frame was never submitted");
        if (fault === "self") {
          await engine.finishFrames().then(() => { throw Error("accepted a truncated final self-contact list"); },
            error => { if (error.message !== engine.failure) throw error; });
        } else {
          await engine.finishFrames();
          if (!engine.readbacksComplete() || engine.latest.frame !== engine.frame - 1) throw Error("stale final frame");
        }
      }
      if (engine.failure) {
        await engine.readFrame(ring[2], 1, 0);
        engine.syncPositions(new Float32Array(before.length));
        if (engine.step() || !engine.latest.positions.every((v, i) => v === before[i])) throw Error("failed frame changed the display");
      }
      rows.push({ fault, adapter: adapter.info?.description || "SwiftShader", submitted: engine.frame,
        frame: engine.latest.frame, failure: engine.failure });
      if (fault === "healthy") {
        // Two frames that finish between two refreshes are both drawn, the older first; then the newest stays.
        engine.nextFrame();
        const first = engine.frame;
        if (!engine.step() || !engine.step()) throw Error("two frames were not submitted");
        await engine.finishFrames();
        const drawn = [0, 1, 2].map(() => { const f = engine.nextFrame(); return { frame: f.frame, x: f.positions.slice() }; });
        if (drawn.some((f, i) => f.frame !== first + Math.min(i, 1))) throw Error(`drew frames ${drawn.map(f => f.frame)} from ${first}`);
        if (drawn[0].x.every((v, i) => v === drawn[1].x[i])) throw Error("the older frame was overwritten");
        // A pose put in from outside replaces whatever still waited.
        if (!engine.step() || !engine.step()) throw Error("two more frames were not submitted");
        await engine.finishFrames();
        engine.syncPositions(before);
        const synced = engine.nextFrame();
        if (synced !== engine.latest || !synced.positions.every((v, i) => v === before[i])) throw Error("an old frame outlived a new pose");
      }
      engine.destroy();
    }
    return rows;
  }, GARMENT);
  console.log(cases);
  assert.match(cases[0].failure, /Body contact grid overflow/);
  assert.match(cases[1].failure, /Cloth contact overflow/);
  assert.match(cases[2].failure, /not finite/);
  assert.equal(cases[3].failure, null);
  assert.deepEqual(cases.map(c => c.frame), [0, 0, 0, 1]);
  assert.deepEqual(errors, []);
  await page.close();
});

test("body diagnostics include edge midpoints, ignore self planes and clear on position sync", { skip }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const result = await page.evaluate(async () => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { buildModel, orthotropic } = await import("/live/engine/cloth-mesh.mjs");
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const model = buildModel([0,0, .01,0, 0,.02], [0,0,0, .01,0,.004, 0,.02,.008], [0,1,2], {
      density: .2, material: orthotropic(300, 300, .3, 40, .1), bending: 2e-5 });
    const sim = new ClothSim(device, model, { selfContact: {} });
    await sim.ready;
    // Vertex 0 clears its plane by 1 mm. The last edge straddles its
    // horizontal plane, with the midpoint exactly 0.75 mm underneath.
    const plane = (i, z) => device.queue.writeBuffer(sim.contactBuf, 48 * i,
      new Float32Array([0,0,z,1, 0,0,1,0, 0,0,0,0]));
    const [a, b] = sim.edges.slice(-2);
    const end = sim.n + sim.E;
    plane(0, -.001);
    plane(end, .1);
    const vertex = sim.diagnostics();
    plane(end - 1, .5 * (model.x[3 * a + 2] + model.x[3 * b + 2]) + .00075);
    const edge = sim.diagnostics();
    sim.setPositions(model.x);
    const empty = sim.diagnostics();
    const gaps = (await Promise.all([vertex, edge, empty])).map(d => d.minDistance);
    sim.destroy();
    device.destroy();
    return gaps;
  });
  assert.ok(Math.abs(result[0] - .001) < 1e-8);
  assert.ok(Math.abs(result[1] + .00075) < 1e-8);
  assert.equal(result[2], Infinity);
  assert.deepEqual(errors, []);
  await page.close();
});

test("material strain distinguishes tension, shear, rigid rotation and collapse", () => {
  // Rotate a translated unit material triangle into the yz plane. With
  // unit yarn lengths and a 60° angle, the principal stretch is √1.5.
  const tri = { tris: [0,1,2], triArea: [0.5], triG: Float64Array.of(-1,-1, 1,0, 0,1) };
  const measure = (u, v, w) => materialStrain([2,3,4, 2,3 + u,4, 2,3 + v,4 + w], tri);
  const check = (u, v, w, warp, weft, shear, max) => {
    const row = measure(u, v, w);
    assert.deepEqual([row.max, row.areaP95, row.peak.warp, row.peak.weft, row.peak.shearCos], [max, max, warp, weft, shear]);
    return row.peak;
  };
  assert.equal(check(1, 0, 1, 0, 0, 0, 0).angleFromWarpDeg, null);
  assert.deepEqual(measure(1, 0, 1).minimum, { change: 0, triangle: 0, areaRatio: 1 });
  assert.equal(check(1.1, 0, 1, 10, 0, 0, 10).angleFromWarpDeg, 0);
  check(1.2, 0, 1.2, 20, 20, 0, 20);
  assert.equal(measure(1.2, 0, 1.2).minimum.change, 20);
  assert.equal(measure(1, 0.5, Math.sqrt(0.75)).minimum.change, -29.29);
  const bias = check(1, 0.5, Math.sqrt(0.75), 0, 0, 0.5, 22.47);
  assert.ok(Math.abs(bias.angleFromWarpDeg - 45) < 1e-12);
  for (const [i, value] of [1.5, .5].entries()) assert.ok(Math.abs(bias.logPrincipal[i] - .5 * Math.log(value)) < 1e-12);
  assert.throws(() => measure(1, 1, 0), /Degenerate material triangle 0/);
  assert.throws(() => measure(1, 1, NaN), /Degenerate material triangle 0/);
  const narrow = measure(1, 1, 2 ** -30);
  assert.equal(narrow.minimum.areaRatio, 2 ** -30);
  assert.ok(Math.abs(narrow.peak.logPrincipal[1] - Math.log(2 ** -30 / Math.SQRT2)) < 1e-12);
  assert.equal(measure(2, 0, -.5).minimum.areaRatio, 1);
  const split = materialStrain([0,0,0, 1,0,0, 0,1,0, .125,0,0, 0,.0625,0],
    { tris: [0,1,2, 0,3,4], triArea: [.5, .5 / 256], triG: [...tri.triG, -16,-16, 16,0, 0,16] });
  assert.deepEqual([split.areaP95, split.p95, split.max, split.peak.triangle], [0, 100, 100, 1]);
  const folded = materialStrain([0,0,0, 1,0,0, 0,.4,0, 1.1,0,0, 0,1,0],
    { tris: [0,1,2, 0,3,4], triArea: [.5, .5], triG: [...tri.triG, ...tri.triG] });
  assert.deepEqual([folded.max, folded.peak.triangle, folded.minimum], [10, 1, { change: -60, triangle: 0, areaRatio: .4 }]);
});

test(`the ${GARMENT} follows a scripted pose for ${SECONDS} s with no body crossing`, { skip, timeout: 3600_000 }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  page.on("console", m => { if (m.type() === "log") console.log("  page:", m.text()); });
  const motionPath = process.env.LIVE_MOTION_DUMP;
  const everyFrame = !!motionPath || process.env.LIVE_AUDIT_EVERY_FRAME === "1";
  const result = await page.evaluate(async ({ seconds, clothId, options, garment, motionName, dump, motionDump, shortStart, everyFrame, ipcFrame, ipcStart }) => {
    const { LiveEngine, webGpuAdapter } = await import("/live/engine/live-engine.mjs");
    const { skin, forwardKinematics, packTransforms, rayCrossing } = await import("/live/engine/rig.mjs");
    const gunzip = async r => new Uint8Array(await new Response(r.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
    const dir = `/live/${garment}/`;
    const manifest = await (await fetch(dir + "manifest.json")).json();
    const cloth = clothId === undefined ? manifest.cloths[0] : manifest.cloths.find(c => c.id === clothId);
    if (!cloth) throw Error(`No ${clothId} cloth in ${garment}`);
    const [weights, formHeader, formBin, garmentHeader, garmentBin] = await Promise.all([
      options.solver === "nedo" ? fetch("/live/nedo-2026-12-05.ftxnedo").then(r => r.arrayBuffer()) : null,
      fetch(dir + manifest.form.header).then(r => r.json()),
      fetch(dir + manifest.form.data).then(gunzip),
      fetch(dir + cloth.header).then(r => r.json()),
      fetch(dir + cloth.data).then(async r => new Uint8Array(await r.arrayBuffer())),
    ]);
    const adapter = await webGpuAdapter();
    if (!adapter) return { error: "no adapter" };
    const engine = await LiveEngine.create(adapter, { ...options, weights: weights ?? undefined, body: { header: formHeader, bin: formBin }, garment: { header: garmentHeader, bin: garmentBin } });
    const { model } = engine;
    const stretch = x => engine.strain(x);
    async function checkedAt(x, frame) {
      const opening = frame === null;
      const worker = new Worker("/live/engine/check-worker.mjs", { type: "module" });
      try {
        const { report, seconds } = await new Promise((resolve, reject) => {
          worker.onerror = e => reject(Error(e.message));
          worker.onmessage = ({ data }) => {
            if (data.id !== frame) return;
            if (data.type === (opening ? "refined" : "certified")) resolve(data);
            if (data.type === "error" || data.type === "refine_error") reject(Error(data.message));
          };
          worker.postMessage({ type: opening ? "refine" : "certify", id: frame, header: dir + cloth.header, cloth: x,
            tris: model.tris, stateHash: garmentHeader.source.session.state_sha256,
            collision: skin(engine.rig.surfaces.collision, engine.transforms()),
            settings: opening ? { max_steps: 24, settle_speed_m_s: 0.004, quiet_steps: 2, repair: { max_displacement_m: 0.015 } }
              : { repair: { max_displacement_m: 0.01 } } });
        });
        const { cloth: output, ...summary } = report;
        console.log(JSON.stringify({ fixedPose: frame, seconds, ...summary }));
        if (report.refusal || !report.admitted || !report.settled || !report.converged || report.flags.length ||
            !(report.self_contact_mm > 0) || output?.length !== x.length || !output.every(Number.isFinite)) {
          throw Error(`No confirmed IPC endpoint for ${frame ?? "opening"}`);
        }
        const checked = Float32Array.from(output);
        if (!checked.every(Number.isFinite)) throw Error("IPC endpoint overflowed f32");
        const audit = auditFrame(checked);
        console.log(JSON.stringify({ fixedPose: frame, audit, stretchPct: stretch(checked) }));
        if (audit.selfCrossings || audit.inside) throw Error(`IPC endpoint crossed at ${frame ?? "opening"}`);
        return checked;
      } finally { worker.terminate(); }
    }
    if (shortStart && ipcStart) throw Error("Choose a cold start or a checked start");
    if (shortStart) console.log("Cold-start check with 3 damped and 3 free frames");
    let settled;
    if (ipcStart) {
      // The opening is taken from the saved mesh. Complete the first batch
      // and read its contact flags before accepting the production state.
      [settled] = await Promise.all([checkedAt(Float32Array.from(model.x), null), engine.settle(5, 0)]);
      engine.syncPositions(settled);
      const initial = await engine.sim.readPositions();
      if (initial.some((v, i) => v !== settled[i])) throw Error("GPU did not start at the checked pose");
      const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", initial));
      console.log("IPC opening sha256", Array.from(digest, b => b.toString(16).padStart(2, "0")).join(""));
    } else {
      settled = shortStart ? await engine.settle(3, 3) : await engine.settle();
    }
    if (engine.collider.frames !== 1) throw Error("Repeated skinning or grid rebuild on a stationary form");
    const frames = Math.round(seconds / (engine.substeps * engine.dt));
    if (!Number.isSafeInteger(frames) || frames < 1) throw Error("No motion frames requested");
    if (ipcFrame !== null && (!Number.isInteger(ipcFrame) || ipcFrame < 0 || ipcFrame >= frames)) throw Error("Invalid IPC frame");
    // Leg poses a visitor reaches by dragging (degrees from the base pose); every other name is one of the page's presets.
    const legs = { "left knee up": { "hipL.forward": 60, "kneeL.backward": 70 },
      "right knee out": { "hipR.forward": 45, "hipR.outward": 25, "kneeR.backward": 60 } };
    const goal = name => legs[name] ? engine.poser.dofs.map(d => (legs[name][`${d.group}.${d.kind}`] ?? 0) * Math.PI / 180) : engine.poser.preset(name);
    if (motionName === "legs" && !engine.poser.groups.hipL) throw Error(`${garment} is on a form without legs`);
    const poses = motionName === "legs"
      ? [[0.15, "rest"], [0.4, "left knee up"], [0.65, "right knee out"], [0.85, "bend and turn"], [1.01, "rest"]]
      : [[0.15, "rest"], [0.5, "arms up"], [0.8, "wave"], [1.01, "rest"]];
    const holdFrames = Math.ceil(0.15 * frames);
    const log = [];
    const motion = motionDump ? [] : null;
    let finalAudit;
    let holdDriftMm = null;
    const t0 = performance.now();
    let lastPose = packTransforms(engine.transforms()), lastMoved = false;
    for (let f = 0; f < frames; f++) {
      const phase = f / frames;
      const name = poses.find(([until]) => phase < until)[1];
      // as the page does: the pose advances only with a submitted frame (at most two frames on the GPU)
      if (!engine.canStep()) await engine.finishFrames();
      const builds = engine.collider.frames;
      engine.poser.approach(goal(name), engine.substeps * engine.dt);
      const pose = engine.transforms();
      if (!engine.step(pose)) throw Error(`Missed motion frame ${f}`);
      const current = packTransforms(pose);
      if (current.some((x, i) => x !== engine.lastBodyPose[i])) throw Error("Collision pose differs from display");
      const moved = lastPose.some((x, i) => x !== current[i]);
      if (engine.collider.frames - builds !== Number(moved || lastMoved)) throw Error("Stale or redundant body sweep");
      lastPose = current;
      lastMoved = moved;
      const held = f === holdFrames - 1;
      if (everyFrame || f === ipcFrame || held || (f + 1) % Math.round(0.25 / (engine.substeps * engine.dt)) === 0 || f === frames - 1) {
        await engine.finishFrames();
        const d = await engine.diagnostics();
        const x = await engine.sim.readPositions();
        if (held) {
          let d2 = 0;
          for (let k = 0; k < x.length; k++) d2 += (x[k] - settled[k]) ** 2;
          holdDriftMm = 1000 * Math.sqrt(d2 / model.n);
        }
        if (engine.failure || engine.lost) throw Error(engine.failure ?? engine.lost.message);
        if (d.nonFinite || !x.every(Number.isFinite)) throw Error(`Nonfinite cloth at frame ${f}`);
        if (motion) motion.push(Array.from(x));
        const audit = everyFrame || f === frames - 1 || f === ipcFrame ? auditFrame(x) : undefined;
        if (f === frames - 1) finalAudit = audit;
        const row = { frame: f, t: +engine.clothTime.toFixed(6), pose: name,
          clearanceMm: Number.isFinite(d.minDistance) ? +(1000 * d.minDistance).toFixed(2) : null, maxSpeed: +d.maxSpeed.toFixed(3),
          audit,
          stretchPct: stretch(x), nonFinite: d.nonFinite, ...(d.logScale ? { logScale: d.logScale.map(v => +v.toFixed(2)) } : {}),
          // NeDO's guard since the start: substeps, those where a proposal beat the start, its last proposal refused
          ...(d.guard ? { guard: { substeps: d.guard.substeps, improved: d.guard.improved, rolledBack: d.guard.rolledBack,
            nedoDropJ: +d.guard.drop.toPrecision(3), ...(d.guard.measured ? { polishDropJ: +d.guard.polishDrop.toPrecision(3) } : {}) } } : {}),
          ...(held ? { holdDriftMm: +holdDriftMm.toFixed(2) } : {}), wall: +((performance.now() - t0) / 1000).toFixed(1) };
        log.push(row);
        console.log(JSON.stringify(row));
        if (audit && (audit.inside || (engine.sim.self && audit.selfCrossings))) {
          throw Error(`${garment}/${cloth.id}/${engine.sim.solver} first failed sampled pose: ${JSON.stringify(row)}`);
        }
        // The manual check must leave the live trajectory untouched.
        if (f === ipcFrame) await checkedAt(x, f);
      }
    }
    const overflow = engine.sim.self ? await engine.sim.self.overflowCount() : 0;
    const wall = (performance.now() - t0) / 1000;
    const saved = dump ? Array.from(await engine.sim.readPositions()) : null;
    const layerOffsetMm = engine.layerOffsetMm;
    engine.destroy();
    return { log, ...finalAudit, frames, wall, vertices: model.n, overflow, x: saved, motion, cloth: cloth.id,
      layerOffsetMm, self: !!engine.sim.self, holdDriftMm, solver: engine.sim.solver, iterations: engine.sim.iterations, polish: engine.sim.polish };

    // Use the exact submitted pose while the poser is still at this frame.
    function auditFrame(x) {
      const col = engine.rig.surfaces.collision;
      const { transforms } = forwardKinematics(engine.rig, engine.poser.deltas());
      if (engine.crossesHand(x, transforms)) throw Error(`Cloth crossed the hand at frame ${engine.latest.frame}`);
      const body = skin(col, transforms);
      const T = col.tris.length / 3;
      // Each posed triangle has the same bounds for every query vertex.
      const boxes = new Float64Array(6 * T);
      for (let t = 0; t < T; t++) {
        const [a, b, c] = [col.tris[3 * t], col.tris[3 * t + 1], col.tris[3 * t + 2]];
        for (let k = 0; k < 3; k++) {
          boxes[6 * t + k] = Math.min(body[3 * a + k], body[3 * b + k], body[3 * c + k]);
          boxes[6 * t + 3 + k] = Math.max(body[3 * a + k], body[3 * b + k], body[3 * c + k]);
        }
      }
      const closest = (p, A, B, C) => {
        const ab = B.map((v, k) => v - A[k]), ac = C.map((v, k) => v - A[k]), ap = p.map((v, k) => v - A[k]);
        const dot = (q, r) => q[0] * r[0] + q[1] * r[1] + q[2] * r[2];
        const d1 = dot(ab, ap), d2 = dot(ac, ap);
        if (d1 <= 0 && d2 <= 0) return [1, 0, 0];
        const bp = p.map((v, k) => v - B[k]), d3 = dot(ab, bp), d4 = dot(ac, bp);
        if (d3 >= 0 && d4 <= d3) return [0, 1, 0];
        const vc = d1 * d4 - d3 * d2;
        if (vc <= 0 && d1 >= 0 && d3 <= 0) { const w = d1 / (d1 - d3); return [1 - w, w, 0]; }
        const cp = p.map((v, k) => v - C[k]), d5 = dot(ab, cp), d6 = dot(ac, cp);
        if (d6 >= 0 && d5 <= d6) return [0, 0, 1];
        const vb = d5 * d2 - d1 * d6;
        if (vb <= 0 && d2 >= 0 && d6 <= 0) { const w = d2 / (d2 - d6); return [1 - w, 0, w]; }
        const va = d3 * d6 - d5 * d4;
        if (va <= 0 && d4 - d3 >= 0 && d5 - d6 >= 0) { const w = (d4 - d3) / ((d4 - d3) + (d5 - d6)); return [0, 1 - w, w]; }
        const den = 1 / (va + vb + vc);
        return [1 - (vb + vc) * den, vb * den, vc * den];
      };
      let inside = 0, minSigned = Infinity, closestPair = null, firstInside;
      for (let i = 0; i < engine.model.n; i++) {
        const p = [x[3 * i], x[3 * i + 1], x[3 * i + 2]];
        let best = Infinity, bestT = -1, bestW = null, winding = 0;
        for (let t = 0; t < T; t++) {
          const j = 6 * t;
          const dx = Math.max(boxes[j] - p[0], 0, p[0] - boxes[j + 3]);
          const dy = Math.max(boxes[j + 1] - p[1], 0, p[1] - boxes[j + 4]);
          const dz = Math.max(boxes[j + 2] - p[2], 0, p[2] - boxes[j + 5]);
          // Even a distant triangle may cross the ray. Count before distance pruning.
          if (dy === 0 && dz === 0 && boxes[j + 3] > p[0]) winding += rayCrossing(body, col.tris, t, p);
          if (dx * dx + dy * dy + dz * dz >= best) continue;
          const [a, b, c] = [col.tris[3 * t], col.tris[3 * t + 1], col.tris[3 * t + 2]];
          const A = [body[3 * a], body[3 * a + 1], body[3 * a + 2]], B = [body[3 * b], body[3 * b + 1], body[3 * b + 2]], C = [body[3 * c], body[3 * c + 1], body[3 * c + 2]];
          const w = closest(p, A, B, C);
          const q = [0, 1, 2].map(k => w[0] * A[k] + w[1] * B[k] + w[2] * C[k]);
          const d2 = (p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2 + (p[2] - q[2]) ** 2;
          if (d2 < best) { best = d2; bestT = t; bestW = { w, q }; }
        }
        if (bestT < 0) throw Error(`No body reference for cloth vertex ${i}`);
        const signed = (winding === 0 ? 1 : -1) * Math.sqrt(best);
        if (signed < minSigned) { minSigned = signed; closestPair = [i, bestT]; }
        if (signed < -5e-4) {
          firstInside ??= { vertex: i, point: p, triangle: bestT, nearest: bestW.q, barycentric: bestW.w };
          inside++;
        }
      }
      // Edges through nonincident triangles (Möller–Trumbore).
      const tris = engine.model.tris, edges = engine.sim.edges, Tc = tris.length / 3;
      const P = i => [x[3 * i], x[3 * i + 1], x[3 * i + 2]];
      const sub3 = (a, b) => [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
      const cross3 = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
      const dot3 = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
      const tbox = [];
      for (let t = 0; t < Tc; t++) {
        const v = [tris[3 * t], tris[3 * t + 1], tris[3 * t + 2]].map(P);
        tbox.push([0, 1, 2].map(a => Math.min(v[0][a], v[1][a], v[2][a])), [0, 1, 2].map(a => Math.max(v[0][a], v[1][a], v[2][a])));
      }
      let selfCrossings = 0, firstCrossing = null;
      for (let e = 0; e < edges.length; e += 2) {
        const a = edges[e], b = edges[e + 1], p = P(a), q = P(b);
        const lo = [0, 1, 2].map(k => Math.min(p[k], q[k])), hi = [0, 1, 2].map(k => Math.max(p[k], q[k]));
        for (let t = 0; t < Tc; t++) {
          const tl = tbox[2 * t], th = tbox[2 * t + 1];
          if (hi[0] < tl[0] || lo[0] > th[0] || hi[1] < tl[1] || lo[1] > th[1] || hi[2] < tl[2] || lo[2] > th[2]) continue;
          const tv = [tris[3 * t], tris[3 * t + 1], tris[3 * t + 2]];
          if (tv.includes(a) || tv.includes(b)) continue;
          const [A, B, C] = tv.map(P);
          const d = sub3(q, p), e1 = sub3(B, A), e2 = sub3(C, A), h = cross3(d, e2), det = dot3(e1, h);
          if (Math.abs(det) < 1e-18) continue;
          const s = sub3(p, A), u = dot3(s, h) / det;
          if (u < 0 || u > 1) continue;
          const qv = cross3(s, e1), v = dot3(d, qv) / det;
          if (v < 0 || u + v > 1) continue;
          const r = dot3(e2, qv) / det;
          if (r > 0 && r < 1) { selfCrossings++; firstCrossing ??= [a, b, t]; }
        }
      }
      return { inside, minSignedMm: minSigned * 1000, closestPair, firstInside, selfCrossings, firstCrossing };
    }
  }, { seconds: SECONDS, clothId: CLOTH, options: OPTIONS, garment: GARMENT, motionName: MOTION, dump: !!process.env.LIVE_DUMP,
    ipcStart: process.env.LIVE_IPC_START === "1",
    ipcFrame: process.env.LIVE_IPC_FRAME === undefined ? null : Number(process.env.LIVE_IPC_FRAME),
    everyFrame, motionDump: !!motionPath,
    shortStart: process.env.LIVE_SHORT_START === "1" });
  assert.ok(!result.error, result.error);
  if (everyFrame) {
    assert.equal(result.log.length, result.frames);
    assert.ok(result.log.every((r, i) => r.frame === i && Number.isFinite(r.audit?.minSignedMm)));
  }
  // LIVE_DUMP=path keeps the final cloth (solver vertices, f32 xyz) for a closer look at a failure
  if (process.env.LIVE_DUMP) writeFileSync(process.env.LIVE_DUMP, Buffer.from(Float32Array.from(result.x).buffer));
  if (motionPath) writeFileSync(motionPath, Buffer.from(Float32Array.from(result.motion.flat()).buffer), { flag: "wx" });
  const gaps = result.log.map(r => r.clearanceMm).filter(Number.isFinite);
  const audited = result.log.filter(r => r.audit);
  console.log(`cloth ${result.cloth}, k ${OPTIONS.contactStiffness ?? "default"} N/m, ${result.solver} with ${result.iterations} iterations${result.polish ? ` + ${result.polish} polish sweeps` : ""}: minimum sampled body plane gap ${gaps.length ? Math.min(...gaps) + " mm" : "unavailable"}; ` +
    `held still after settling: ${result.holdDriftMm.toFixed(2)} mm RMS drift; worst p95 stretch ${Math.max(...result.log.map(r => r.stretchPct.p95))}%`);
  console.log(`${result.frames} frames, ${result.vertices} cloth vertices, ${result.wall.toFixed(1)} s wall on SwiftShader; ` +
    `CPU audit of ${audited.length} frames: min signed vertex distance ${Math.min(...audited.map(r => r.audit.minSignedMm)).toFixed(2)} mm, final frame ${result.inside} vertices more than 0.5 mm inside the form; ` +
    `cloth-cloth contact ${result.self ? "on (" + result.layerOffsetMm + " mm target floor)" : "off"}: ${result.selfCrossings} cloth edges through the final cloth, grid overflow ${result.overflow}`);
  const last = result.log.at(-1);
  assert.equal(last.nonFinite, 0, "non-finite cloth");
  assert.equal(result.inside, 0, "cloth inside the form");
  assert.ok(result.holdDriftMm <= HOLD_DRIFT_MM, `the settled drape crept ${result.holdDriftMm.toFixed(2)} mm on a still form`);
  if (result.self) {
    assert.equal(result.overflow, 0, "cloth-cloth grid entries dropped");
    assert.equal(result.selfCrossings, 0, "cloth passing through itself");
  }
  assert.deepEqual(errors, []);
  await page.close();
});
