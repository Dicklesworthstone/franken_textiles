// The live engine end to end on the baked bolero (public/live/bolero/), in headless Chromium on SwiftShader:
// the form posed through a scripted sequence (rest, arms up, wave, back), the garment solved by NeDO every frame,
// then an independent CPU audit of the final state: every cloth vertex against the CPU-skinned collision surface
// (closest point over all triangles, sign from the smooth normal), and of the cloth against itself (every cloth edge
// through every cloth triangle that shares no vertex with it). Logs per-second telemetry.
//   node --test scripts/live-engine.test.mjs        (LIVE_SECONDS=n sets the simulated time, default 2;
//                                                    LIVE_GARMENT=sundress|trousers|dolman another baked garment,
//                                                    LIVE_SELF=1 with cloth-cloth contact, which is opt-in)
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { after, before, test } from "node:test";
import { launchWebGpu, startServer, webGpuPage } from "./live/webgpu-harness.mjs";
import { STAGED } from "./stage-nedo-weights.mjs";

const GARMENT = process.env.LIVE_GARMENT ?? "bolero";
const MANIFEST = new URL(`../public/live/${GARMENT}/manifest.json`, import.meta.url);
const skip = (!existsSync(STAGED) && "weights not staged") || (!existsSync(MANIFEST) && `${GARMENT} not baked`);
const SECONDS = Number(process.env.LIVE_SECONDS ?? 2);
const CLOTH = process.env.LIVE_CLOTH ?? "default";
// The stiffness experiment's knobs (docs/live-cloth-plan.md): body contact stiffness (N/m) and NeDO iterations per substep.
const OPTIONS = { contactStiffness: process.env.LIVE_K ? Number(process.env.LIVE_K) : undefined, iterations: Number(process.env.LIVE_ITERS ?? 5),
  selfContact: process.env.LIVE_SELF === "1" ? {} : undefined };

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
  const result = await page.evaluate(async ({ seconds, clothId, options, garment }) => {
    const { LiveEngine, webGpuAdapter } = await import("/live/engine/live-engine.mjs");
    const { skin, forwardKinematics } = await import("/live/engine/rig.mjs");
    const gunzip = async r => new Uint8Array(await new Response(r.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
    const dir = `/live/${garment}/`;
    const manifest = await (await fetch(dir + "manifest.json")).json();
    const cloth = manifest.cloths.find(c => c.id === clothId) ?? manifest.cloths[0];
    const [weights, formHeader, formBin, garmentHeader, garmentBin] = await Promise.all([
      fetch("/live/nedo-2026-12-05.ftxnedo").then(r => r.arrayBuffer()),
      fetch(dir + manifest.form.header).then(r => r.json()),
      fetch(dir + manifest.form.data).then(gunzip),
      fetch(dir + cloth.header).then(r => r.json()),
      fetch(dir + cloth.data).then(async r => new Uint8Array(await r.arrayBuffer())),
    ]);
    const adapter = await webGpuAdapter();
    if (!adapter) return { error: "no adapter" };
    const engine = await LiveEngine.create(adapter, { ...options, weights, body: { header: formHeader, bin: formBin }, garment: { header: garmentHeader, bin: garmentBin } });
    const frames = Math.round(seconds / (engine.substeps * engine.dt));
    const poses = [[0.15, "rest"], [0.5, "arms up"], [0.8, "wave"], [1.01, "rest"]];
    const log = [];
    const t0 = performance.now();
    for (let f = 0; f < frames; f++) {
      const phase = f / frames;
      const name = poses.find(([until]) => phase < until)[1];
      // as the page does: the pose advances only with a submitted frame (at most two frames on the GPU)
      while (!engine.canStep()) await engine.device.queue.onSubmittedWorkDone();
      engine.poser.approach(engine.poser.preset(name), engine.substeps * engine.dt);
      engine.step();
      if ((f + 1) % Math.round(0.25 / (engine.substeps * engine.dt)) === 0 || f === frames - 1) {
        await engine.device.queue.onSubmittedWorkDone();
        const d = await engine.diagnostics();
        const row = { t: +d.time.toFixed(3), pose: name, clearanceMm: +(1000 * d.minDistance).toFixed(2), maxSpeed: +d.maxSpeed.toFixed(3),
          nonFinite: d.nonFinite, logScale: d.logScale.map(v => +v.toFixed(2)), wall: +((performance.now() - t0) / 1000).toFixed(1) };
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
      self: !!engine.sim.self };
  }, { seconds: SECONDS, clothId: CLOTH, options: OPTIONS, garment: GARMENT });
  assert.ok(!result.error, result.error);
  const worst = Math.min(...result.log.map(r => r.clearanceMm));
  console.log(`cloth ${CLOTH}, k ${OPTIONS.contactStiffness ?? "default"} N/m, ${OPTIONS.iterations} iterations: worst clearance during the run ${worst} mm`);
  console.log(`${result.frames} frames, ${result.vertices} cloth vertices, ${result.wall.toFixed(1)} s wall on SwiftShader; ` +
    `CPU audit: min signed distance ${result.minSignedMm.toFixed(2)} mm, ${result.inside} vertices more than 0.5 mm inside the form; ` +
    `cloth-cloth contact ${result.self ? "on" : "off"}: ${result.selfCrossings} cloth edges through the cloth, grid overflow ${result.overflow}`);
  const last = result.log.at(-1);
  assert.equal(last.nonFinite, 0, "non-finite cloth");
  assert.equal(result.inside, 0, "cloth inside the form");
  if (result.self) {
    assert.equal(result.overflow, 0, "cloth-cloth grid entries dropped");
    assert.equal(result.selfCrossings, 0, "cloth passing through itself");
  }
  assert.deepEqual(errors, []);
  await page.close();
});
