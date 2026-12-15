// The WebGPU NeDO forward pass against the pinned PyTorch oracles (tests/fixtures/oracle/nedo/), in headless
// Chromium on SwiftShader. Synthetic models (W=8/16, D=1/2) always; the real 2026-12-05 checkpoint when it has been
// staged (node scripts/stage-nedo-weights.mjs).
//   node --test scripts/live-nedo-parity.test.mjs
import assert from "node:assert/strict";
import { existsSync } from "node:fs";
import { after, before, test } from "node:test";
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

// Runs every step of every case in the page and returns per-step errors.
async function runCases(page, fixtureUrl, weightsUrl) {
  return page.evaluate(async ({ fixtureUrl, weightsUrl }) => {
    const { NedoNet, buildGraph } = await import("/live/engine/nedo-net.mjs");
    const { parseFtxnedo } = await import("/live/engine/nedo-weights.mjs");
    const fixture = await (await fetch(fixtureUrl)).json();
    const adapter = await navigator.gpu.requestAdapter();
    const device = await adapter.requestDevice();
    const models = [];
    if (weightsUrl) {
      const w = await parseFtxnedo(await (await fetch(weightsUrl)).arrayBuffer());
      models.push({ id: "checkpoint-2026-12-05", width: w.W, depth: w.D, params: w.params, cases: fixture.cases,
        initial_scale: w.header.initial_scale, layer_norm_eps: w.header.layer_norm_eps });
    } else {
      for (const m of fixture.models) models.push({ ...m, params: new Float32Array(m.weights_f32) });
    }
    const rows = [];
    for (const m of models) {
      for (const c of m.cases) {
        const net = new NedoNet(device, { W: m.width, D: m.depth, params: m.params, eps: m.layer_norm_eps,
          initialScale: m.initial_scale, n: c.num_verts, graph: buildGraph(c.num_verts, c.edges), frame: "identity" });
        await net.ready;
        net.writeFree(c.pinned.map(p => !p));
        for (let s = 0; s < c.steps.length; s++) {
          const step = c.steps[s];
          net.writeGradient(new Float32Array(step.gradient.flat()));
          net.writeTrunc(step.truncation_factors ?? new Array(c.num_verts).fill(1));
          net.step();
          const out = await net.read();
          const ref = step.expected_update.flat();
          if (!ref.length || ref.length !== c.num_verts * 3 || out.update.length !== ref.length ||
              out.logScale.length !== 3 || step.expected_log_scale.length !== 3) {
            throw Error(`${m.id}/${c.name} step ${s} has incomplete update or log-scale data`);
          }
          let worst = 0, worstAt = -1, scale = 0;
          for (let k = 0; k < ref.length; k++) scale = Math.max(scale, Math.abs(ref[k]));
          for (let k = 0; k < ref.length; k++) {
            const e = Math.abs(out.update[k] - ref[k]);
            if (!Number.isFinite(e)) throw Error(`${m.id}/${c.name} step ${s} has invalid update component ${k}`);
            if (e > worst) { worst = e; worstAt = k; }
          }
          const lsErr = Math.max(...out.logScale.map((v, a) => Math.abs(v - step.expected_log_scale[a])));
          rows.push({ model: m.id, name: c.name, step: s, worst, worstAt, scale, lsErr, nonFinite: out.nonFinite,
            got: out.update[worstAt], want: ref[worstAt] });
        }
        net.destroy();
      }
    }
    device.destroy();
    return rows;
  }, { fixtureUrl, weightsUrl });
}

function check(rows, label) {
  for (const r of rows) {
    console.log(`${label} ${r.model}/${r.name}[${r.step}] max|Δupdate| ${r.worst.toExponential(2)} of scale ` +
      `${r.scale.toExponential(2)} (rel ${(r.worst / Math.max(r.scale, 1e-30)).toExponential(2)}), ` +
      `|Δlog_scale| ${r.lsErr.toExponential(2)}`);
    assert.equal(r.nonFinite, 0, `${r.name}: non-finite gradient flagged`);
    // f32 GPU (fused multiply-adds, erf approximation) against f32 PyTorch: 1e-4 of the step's largest update,
    // and log_scale within 1e-5 (it is O(10) in magnitude).
    assert.ok(r.worst <= 1e-4 * r.scale + 1e-12,
      `${r.model}/${r.name}[${r.step}]: update error ${r.worst} (got ${r.got}, want ${r.want}) > 1e-4 x ${r.scale}`);
    assert.ok(r.lsErr <= 1e-5, `${r.model}/${r.name}[${r.step}]: log_scale error ${r.lsErr}`);
  }
}

test("WebGPU NeDO matches the synthetic PyTorch oracle (W=8/16, D=1/2, history, pins, zero and huge gradients)", async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const rows = await runCases(page, "/fixtures/nedo/nedo-synthetic-v1.json", null);
  assert.ok(rows.length >= 8, `ran ${rows.length} steps`);
  check(rows, "synthetic");
  assert.deepEqual(errors, []);
  await page.close();
});

test("WebGPU NeDO matches the pinned 2026-12-05 checkpoint oracle", { skip: !existsSync(STAGED) && "weights not staged" }, async () => {
  const { page, errors } = await webGpuPage(browser, base);
  const rows = await runCases(page, "/fixtures/nedo/nedo-2026-12-05-reference.json", "/live/nedo-2026-12-05.ftxnedo");
  assert.equal(rows.length, 6);
  check(rows, "checkpoint");
  assert.deepEqual(errors, []);
  await page.close();
});
