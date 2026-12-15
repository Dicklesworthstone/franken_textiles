// The GPU cloth gradient against the production solver's, on a real live garment (the bolero by default): the browser
// engine (wasm, in Node) resumes the garment's recorded session and computes WebDrapeSession.live_elastic_gradient (membrane + hinges by the
// production element functions) at the exported state and at a deterministically perturbed one; the WebGPU kernels
// (cloth-gpu.mjs) compute the same terms on the exported model in headless Chromium (SwiftShader).
// The sundress exercises the principal-strain compression softening and the Discrete Shells hinges.
//   [LIVE_PKG=/path/to/wasm-bindgen-web-pkg] [LIVE_GARMENT=sundress] [LIVE_CLOTH=denim] node --test scripts/live-gradient-parity.test.mjs
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import path from "node:path";
import { gunzipSync } from "node:zlib";
import { after, before, test } from "node:test";
import { launchWebGpu, startServer, webGpuPage, SHOWCASE } from "./live/webgpu-harness.mjs";
import { STAGED } from "./stage-nedo-weights.mjs";
import { upgradedSessionSettings } from "../public/live/engine/cloth-mesh.mjs";

const PKG = path.resolve(process.env.LIVE_PKG ?? path.join(SHOWCASE, "public/workbench/pkg"));
const GARMENT = process.env.LIVE_GARMENT ?? "bolero";
const DIR = path.join(SHOWCASE, "public/live", GARMENT);
const { cloths } = JSON.parse(readFileSync(path.join(DIR, "manifest.json"), "utf8"));
const requested = process.env.LIVE_CLOTH ?? cloths[0]?.id;
const CLOTH = cloths.find(c => c.id === requested);
assert.ok(CLOTH, `Unknown cloth "${requested}" for ${GARMENT}. Available fabrics include ${cloths.map(c => c.id).join(", ")}`);

let server, base, browser;
before(async () => {
  assert.ok(existsSync(STAGED), "Stage the NeDO weights with bun run live-weights");
  ({ server, base } = await startServer());
  browser = await launchWebGpu();
});
after(async () => {
  await browser?.close();
  server?.close();
});

for (const live of [false, true]) test(`GPU membrane + hinge gradient equals production on the ${live ? "live" : "baked"} ${GARMENT}`, { timeout: 600_000 }, async () => {
  // Reference: the production gradient, from the same session the live garment was exported from.
  const wasm = await import(path.join(PKG, "ftx_wasm.js"));
  globalThis.ftxProgress = () => {};
  await wasm.default({ module_or_path: readFileSync(path.join(PKG, "ftx_wasm_bg.wasm")) });
  const header = JSON.parse(readFileSync(path.join(DIR, CLOTH.header), "utf8"));
  const s = header.source.session;
  const settings = live ? upgradedSessionSettings(header, s.settings) : s.settings;
  console.log(GARMENT, CLOTH.id, settings.compression_model ?? header.compression_model, settings.bending_model ?? header.bending_model);
  const at = p => (p.startsWith("/") ? path.join(SHOWCASE, "public", p) : path.join(DIR, p));
  const state = gunzipSync(readFileSync(at(s.state)));
  const session = wasm.WebDrapeSession.resume(readFileSync(at(s.form_header), "utf8"), gunzipSync(readFileSync(at(s.form_data))),
    readFileSync(at(s.pattern), "utf8"), JSON.stringify(settings), s.left, s.right,
    new Float64Array(state.buffer, state.byteOffset, s.state_count));
  const blob = readFileSync(path.join(DIR, CLOTH.data));
  const xa = header.arrays.x;
  const x0 = new Float32Array(blob.buffer.slice(blob.byteOffset + xa.offset, blob.byteOffset + xa.offset + 4 * xa.count));
  // a perturbed state: stretches some edges and compresses others (exercises the softening branch)
  let seed = 11;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648) - 0.5;
  const x1 = Float32Array.from(x0, v => v + 0.0015 * rnd());
  const states = [x0, x1].map(x => ({ x: Array.from(x), reference: Array.from(session.live_elastic_gradient(x)) }));
  session.free();

  const { page, errors } = await webGpuPage(browser, base);
  const rows = await page.evaluate(async ({ states, url, live }) => {
    const { ClothSim } = await import("/live/engine/cloth-gpu.mjs");
    const { garmentModel, upgradeLegacyClothModel } = await import("/live/engine/live-engine.mjs");
    const { parseFtxnedo } = await import("/live/engine/nedo-weights.mjs");
    const w = await parseFtxnedo(await (await fetch("/live/nedo-2026-12-05.ftxnedo")).arrayBuffer());
    const header = await (await fetch(url.header)).json();
    const bin = new Uint8Array(await (await fetch(url.data)).arrayBuffer());
    const device = await (await navigator.gpu.requestAdapter()).requestDevice();
    const out = [];
    const raw = garmentModel(header, bin);
    const baseModel = live ? upgradeLegacyClothModel(header, bin, raw) : raw;
    for (const { x, reference } of states) {
      const model = { ...baseModel, x: Float32Array.from(x), v: null };
      const sim = new ClothSim(device, model, { nedo: { W: w.W, D: w.D, params: w.params } });
      await sim.ready;
      sim.writePhys([0, 0, 0]);   // no gravity; x̃ = x so inertia is zero; contact planes are inactive (never computed)
      const enc = device.createCommandEncoder();
      const pass = enc.beginComputePass();
      sim.encodePasses(pass, sim.passes.gradient);
      pass.end();
      device.queue.submit([enc.finish()]);
      const g = await sim.readGradient();
      if (!x.length || g.length !== x.length || reference.length !== x.length) {
        throw Error(`Expected ${x.length} gradient components, got ${g.length} GPU and ${reference.length} production`);
      }
      let worst = 0, scale = 0, at = -1;
      for (let k = 0; k < reference.length; k++) {
        scale = Math.max(scale, Math.abs(reference[k]));
        const e = Math.abs(g[k] - reference[k]);
        if (!Number.isFinite(e)) throw Error(`Invalid gradient component ${k} (GPU ${g[k]}, production ${reference[k]})`);
        if (e > worst) { worst = e; at = k; }
      }
      out.push({ worst, scale, at, got: g[at], want: reference[at] });
      sim.destroy();
    }
    device.destroy();
    return out;
  }, { live, states, url: { header: `/live/${GARMENT}/${CLOTH.header}`, data: `/live/${GARMENT}/${CLOTH.data}` } });
  for (const [k, r] of rows.entries()) {
    console.log(`${k ? "perturbed" : "exported"} state: max |GPU − production| ${r.worst.toExponential(2)} N of ${r.scale.toExponential(2)} N ` +
      `(rel ${(r.worst / r.scale).toExponential(2)}; worst component ${r.at}: ${r.got} vs ${r.want})`);
  }
  for (const r of rows) assert.ok(r.worst <= 2e-4 * r.scale, `gradient error ${r.worst} vs ${r.scale}`);
  assert.deepEqual(errors, []);
  await page.close();
});
