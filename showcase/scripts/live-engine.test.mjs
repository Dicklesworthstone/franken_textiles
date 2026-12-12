// The live engine end to end on the baked bolero (public/live/bolero/), in headless Chromium on SwiftShader: the
// drape settled on the live contact model as the page does, held still (it must stay put: a drape that creeps or
// wobbles on a still form is the "jello" this guards against), then the form posed through a scripted sequence (arms up,
// wave, back), the garment solved every frame, then an independent CPU audit of the final state: every cloth vertex
// against the CPU-skinned collision surface (closest point over all triangles, sign from the smooth normal), and of the
// cloth against itself (every cloth edge through every cloth triangle that shares no vertex with it). Logs telemetry
// with the cloth's principal stretch.
//   node --test scripts/live-engine.test.mjs        (LIVE_SECONDS=n sets the simulated time, default 2;
//                                                    LIVE_SHORT_START=1 uses 3+3 settling frames for a cold-start check,
//                                                    LIVE_GARMENT=sundress|trousers|dolman another baked garment,
//                                                    LIVE_SOLVER=nedo the learned optimizer (guarded, polished by
//                                                    block descent), LIVE_ITERS=n its passes or block-descent sweeps
//                                                    per substep; cloth-cloth contact is on for both solvers;
//                                                    LIVE_DUMP=path saves the final cloth, f32 xyz;
//                                                    LIVE_OPTIONS='{...}' engine options as JSON)
import assert from "node:assert/strict";
import { existsSync, writeFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { launchWebGpu, startServer, webGpuPage } from "./live/webgpu-harness.mjs";
import { STAGED } from "./stage-nedo-weights.mjs";

const GARMENT = process.env.LIVE_GARMENT ?? "bolero";
const MANIFEST = new URL(`../public/live/${GARMENT}/manifest.json`, import.meta.url);
const SOLVER = process.env.LIVE_SOLVER ?? "vbd";
const skip = (SOLVER === "nedo" && !existsSync(STAGED) && "weights not staged") || (!existsSync(MANIFEST) && `${GARMENT} not baked`);
const SECONDS = Number(process.env.LIVE_SECONDS ?? 2);
const CLOTH = process.env.LIVE_CLOTH ?? "default";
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

test(`the ${GARMENT} follows a scripted pose for ${SECONDS} s with no body crossing`, { skip, timeout: 3600_000 }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  page.on("console", m => { if (m.type() === "log") console.log("  page:", m.text()); });
  const result = await page.evaluate(async ({ seconds, clothId, options, garment, dump, shortStart }) => {
    const { LiveEngine, webGpuAdapter } = await import("/live/engine/live-engine.mjs");
    const { skin, forwardKinematics, packTransforms } = await import("/live/engine/rig.mjs");
    const gunzip = async r => new Uint8Array(await new Response(r.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
    const dir = `/live/${garment}/`;
    const manifest = await (await fetch(dir + "manifest.json")).json();
    const cloth = manifest.cloths.find(c => c.id === clothId) ?? manifest.cloths[0];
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
    // the larger principal stretch of every triangle, as a percentage: median, 95th percentile, largest
    const stretch = x => {
      const s = [];
      for (let t = 0; t < model.tris.length / 3; t++) {
        const [a, b, c] = [model.tris[3 * t], model.tris[3 * t + 1], model.tris[3 * t + 2]];
        const g = model.triG.subarray(6 * t, 6 * t + 6);
        const d1 = [0, 1, 2].map(k => x[3 * b + k] - x[3 * a + k]), d2 = [0, 1, 2].map(k => x[3 * c + k] - x[3 * a + k]);
        const f1 = [0, 1, 2].map(k => d1[k] * g[2] + d2[k] * g[4]), f2 = [0, 1, 2].map(k => d1[k] * g[3] + d2[k] * g[5]);
        const c11 = f1[0] ** 2 + f1[1] ** 2 + f1[2] ** 2, c22 = f2[0] ** 2 + f2[1] ** 2 + f2[2] ** 2, c12 = f1[0] * f2[0] + f1[1] * f2[1] + f1[2] * f2[2];
        s.push(Math.sqrt(0.5 * (c11 + c22) + Math.hypot(0.5 * (c11 - c22), c12)) - 1);
      }
      s.sort((p, q) => p - q);
      const at = q => +(100 * s[Math.min(s.length - 1, Math.floor(q * s.length))]).toFixed(2);
      return { p50: at(0.5), p95: at(0.95), max: at(1) };
    };
    // as the page does: let the exported drape come to rest on the live contact model first
    if (shortStart) console.log("Cold-start check with 3 damped and 3 free frames");
    const settled = shortStart ? await engine.settle(3, 3) : await engine.settle();
    if (engine.collider.frames !== 1) throw Error("Repeated skinning or grid rebuild on a stationary form");
    const frames = Math.round(seconds / (engine.substeps * engine.dt));
    const poses = [[0.15, "rest"], [0.5, "arms up"], [0.8, "wave"], [1.01, "rest"]];
    const holdFrames = Math.ceil(0.15 * frames);
    const log = [];
    let holdDriftMm = null;
    const t0 = performance.now();
    let lastPose = packTransforms(engine.transforms()), lastMoved = false;
    for (let f = 0; f < frames; f++) {
      const phase = f / frames;
      const name = poses.find(([until]) => phase < until)[1];
      // as the page does: the pose advances only with a submitted frame (at most two frames on the GPU)
      while (!engine.canStep()) await engine.device.queue.onSubmittedWorkDone();
      const builds = engine.collider.frames;
      engine.poser.approach(engine.poser.preset(name), engine.substeps * engine.dt);
      engine.step();
      const current = packTransforms(engine.transforms());
      const moved = lastPose.some((x, i) => x !== current[i]);
      if (engine.collider.frames - builds !== Number(moved || lastMoved)) throw Error("Stale or redundant body sweep");
      lastPose = current;
      lastMoved = moved;
      const held = f === holdFrames - 1;
      if (held || (f + 1) % Math.round(0.25 / (engine.substeps * engine.dt)) === 0 || f === frames - 1) {
        await engine.device.queue.onSubmittedWorkDone();
        const d = await engine.diagnostics();
        const x = await engine.sim.readPositions();
        if (held) {
          let d2 = 0;
          for (let k = 0; k < x.length; k++) d2 += (x[k] - settled[k]) ** 2;
          holdDriftMm = 1000 * Math.sqrt(d2 / model.n);
        }
        const row = { t: +d.time.toFixed(3), pose: name, clearanceMm: +(1000 * d.minDistance).toFixed(2), maxSpeed: +d.maxSpeed.toFixed(3),
          stretchPct: stretch(x), nonFinite: d.nonFinite, ...(d.logScale ? { logScale: d.logScale.map(v => +v.toFixed(2)) } : {}),
          // NeDO's guard since the start: substeps, those where a proposal beat the start, its last proposal refused
          ...(d.guard ? { guard: { substeps: d.guard.substeps, improved: d.guard.improved, rolledBack: d.guard.rolledBack,
            nedoDropJ: +d.guard.drop.toPrecision(3), ...(d.guard.measured ? { polishDropJ: +d.guard.polishDrop.toPrecision(3) } : {}) } } : {}),
          ...(held ? { holdDriftMm: +holdDriftMm.toFixed(2) } : {}), wall: +((performance.now() - t0) / 1000).toFixed(1) };
        log.push(row);
        console.log(JSON.stringify(row));
        if (d.nonFinite) break;
      }
    }
    await engine.device.queue.onSubmittedWorkDone();
    const x = await engine.sim.readPositions();
    // Independent audit against the CPU-skinned collision surface in the final pose.
    const col = engine.rig.surfaces.collision;
    const body = skin(col, forwardKinematics(engine.rig, engine.poser.deltas()).transforms);
    const T = col.tris.length / 3;
    const nrm = new Float32Array(body.length);
    for (let t = 0; t < T; t++) {
      const [a, b, c] = [col.tris[3 * t], col.tris[3 * t + 1], col.tris[3 * t + 2]];
      const u = [0, 1, 2].map(k => body[3 * b + k] - body[3 * a + k]), v = [0, 1, 2].map(k => body[3 * c + k] - body[3 * a + k]);
      const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
      for (const p of [a, b, c]) for (let k = 0; k < 3; k++) nrm[3 * p + k] += n[k];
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
    let inside = 0, minSigned = Infinity;
    for (let i = 0; i < engine.model.n; i++) {
      const p = [x[3 * i], x[3 * i + 1], x[3 * i + 2]];
      let best = Infinity, bestT = -1, bestW = null;
      for (let t = 0; t < T; t++) {
        const [a, b, c] = [col.tris[3 * t], col.tris[3 * t + 1], col.tris[3 * t + 2]];
        const A = [body[3 * a], body[3 * a + 1], body[3 * a + 2]], B = [body[3 * b], body[3 * b + 1], body[3 * b + 2]], C = [body[3 * c], body[3 * c + 1], body[3 * c + 2]];
        // quick reject by bounding box distance
        const lo = [0, 1, 2].map(k => Math.min(A[k], B[k], C[k])), hi = [0, 1, 2].map(k => Math.max(A[k], B[k], C[k]));
        const dx = Math.max(lo[0] - p[0], 0, p[0] - hi[0]), dy = Math.max(lo[1] - p[1], 0, p[1] - hi[1]), dz = Math.max(lo[2] - p[2], 0, p[2] - hi[2]);
        if (dx * dx + dy * dy + dz * dz >= best) continue;
        const w = closest(p, A, B, C);
        const q = [0, 1, 2].map(k => w[0] * A[k] + w[1] * B[k] + w[2] * C[k]);
        const d2 = (p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2 + (p[2] - q[2]) ** 2;
        if (d2 < best) { best = d2; bestT = t; bestW = { w, q }; }
      }
      if (bestT < 0) continue;
      const [a, b, c] = [col.tris[3 * bestT], col.tris[3 * bestT + 1], col.tris[3 * bestT + 2]];
      const n = [0, 1, 2].map(k => bestW.w[0] * nrm[3 * a + k] + bestW.w[1] * nrm[3 * b + k] + bestW.w[2] * nrm[3 * c + k]);
      const s = Math.sign((p[0] - bestW.q[0]) * n[0] + (p[1] - bestW.q[1]) * n[1] + (p[2] - bestW.q[2]) * n[2]) || 1;
      const signed = s * Math.sqrt(best);
      minSigned = Math.min(minSigned, signed);
      if (signed < -5e-4) inside++;
    }
    // the cloth against itself: edges through triangles that share no vertex with them (Möller–Trumbore)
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
    let selfCrossings = 0;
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
        if (r > 0 && r < 1) selfCrossings++;
      }
    }
    const overflow = engine.sim.self ? await engine.sim.self.overflowCount() : 0;
    const wall = (performance.now() - t0) / 1000;
    engine.destroy();
    return { log, inside, minSignedMm: minSigned * 1000, frames, wall, vertices: engine.model.n, selfCrossings, overflow,
      self: !!engine.sim.self, holdDriftMm, solver: engine.sim.solver, iterations: engine.sim.iterations, polish: engine.sim.polish,
      x: dump ? Array.from(x) : null };
  }, { seconds: SECONDS, clothId: CLOTH, options: OPTIONS, garment: GARMENT, dump: !!process.env.LIVE_DUMP,
    shortStart: process.env.LIVE_SHORT_START === "1" });
  assert.ok(!result.error, result.error);
  // LIVE_DUMP=path keeps the final cloth (solver vertices, f32 xyz) for a closer look at a failure
  if (process.env.LIVE_DUMP) writeFileSync(process.env.LIVE_DUMP, Buffer.from(Float32Array.from(result.x).buffer));
  const worst = Math.min(...result.log.map(r => r.clearanceMm));
  console.log(`cloth ${CLOTH}, k ${OPTIONS.contactStiffness ?? "default"} N/m, ${result.solver} with ${result.iterations} iterations${result.polish ? ` + ${result.polish} polish sweeps` : ""}: worst clearance during the run ${worst} mm; ` +
    `held still after settling: ${result.holdDriftMm.toFixed(2)} mm RMS drift; worst p95 stretch ${Math.max(...result.log.map(r => r.stretchPct.p95))}%`);
  console.log(`${result.frames} frames, ${result.vertices} cloth vertices, ${result.wall.toFixed(1)} s wall on SwiftShader; ` +
    `CPU audit: min signed distance ${result.minSignedMm.toFixed(2)} mm, ${result.inside} vertices more than 0.5 mm inside the form; ` +
    `cloth-cloth contact ${result.self ? "on" : "off"}: ${result.selfCrossings} cloth edges through the cloth, grid overflow ${result.overflow}`);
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
