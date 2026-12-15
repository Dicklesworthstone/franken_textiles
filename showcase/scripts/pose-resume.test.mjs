import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import { test } from "node:test";
import { fileURLToPath, pathToFileURL } from "node:url";
import { gunzipSync, gzipSync } from "node:zlib";
import { chromium } from "playwright-core";

const root = new URL("../public/", import.meta.url);
const pkg = process.env.FTX_WASM_PKG ? pathToFileURL(resolve(process.env.FTX_WASM_PKG) + "/") : new URL("workbench/pkg/", root);
const workbench = new URL("../", pkg);
const { default: init, WebDrapeSession } = await import(new URL("ftx_wasm.js", pkg));
const sha = bytes => createHash("sha256").update(bytes).digest("hex");

test("reopening the sewn bolero reproduces the arm lift and its final cloth", { timeout: 60_000 }, async () => {
  const garment = new URL("live/bolero/", root);
  const read = (path, encoding) => readFileSync(path.startsWith("/")
    ? new URL(path.slice(1), root) : new URL(path, garment), encoding);
  await init({ module_or_path: readFileSync(new URL("ftx_wasm_bg.wasm", pkg)) });
  const { source } = JSON.parse(read("garment.json", "utf8"));
  const s = source.session;
  const bytes = gunzipSync(read(s.state));
  assert.equal(bytes.byteLength, 8 * s.state_count);
  const state = new Float64Array(bytes.buffer, bytes.byteOffset, s.state_count);
  const header = read(s.form_header, "utf8");
  const form = gunzipSync(read(s.form_data));
  const pattern = read(s.pattern, "utf8");

  function lift(checkpoint) {
    const session = WebDrapeSession.resume(header, form, pattern, JSON.stringify(s.settings), s.left, s.right, checkpoint);
    try {
      const saved = session.checkpoint();
      assert.deepEqual(saved, checkpoint, "restored the full solver state");
      const start = session.cloth();
      const triangles = session.cloth_triangles();
      assert.ok(triangles.length && triangles.every(i => 3 * i < start.length));
      const contact = session.ensure_motion_self_contact?.(1);
      const samples = session.advance_pose(s.left + 2.5, s.right, Float64Array.from(s.extra), 0.05);
      const { substeps, line_search_failures, self_contact_mm } = JSON.parse(session.last_move());
      if (contact !== undefined) {
        assert.equal(contact, 1);
        assert.equal(self_contact_mm, contact);
      }
      assert.ok(substeps > 0 && line_search_failures.every(n => n === 0));
      const stride = start.length + 1;
      assert.equal(samples.length, stride * substeps);
      assert.ok(samples.every(Number.isFinite), "finite times and cloth coordinates");
      for (let i = 0; i < samples.length; i += stride) {
        assert.ok(samples[i] > (i ? samples[i - stride] : 0), "substep time must advance");
      }
      assert.equal(samples[samples.length - stride], Math.fround(0.05));
      const end = session.cloth();
      assert.deepEqual(samples.slice(-start.length), end, "viewer receives the accepted state");
      assert.ok(end.some((v, i) => Math.abs(v - start[i]) > 0.001), "arm lift moves cloth by at least 1 mm");
      assert.deepEqual(session.cloth_triangles(), triangles);
      assert.throws(() => session.checkpoint(), contact === undefined ? /pose the garment was sewn in/ : /before enabling motion self-contact/);
      return { saved, samples };
    } finally {
      session.free();
    }
  }

  const first = lift(state);
  assert.deepEqual(lift(first.saved).samples, first.samples, "same checkpoint and move must replay exactly");
});

// With a staged workbench, drive the actual module worker and its nested pool on a loopback origin.
// Give the serial loader a missing gzip so this also tests its raw-byte fingerprint.
for (const isolated of [false, true]) test(`posing worker resumes and reverses every cloth (${isolated ? "threads" : "serial"})`, {
  skip: !process.env.CHROMIUM_EXECUTABLE && "set CHROMIUM_EXECUTABLE to run browser checks", timeout: 420_000,
}, async t => {
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE });
  t.after(() => browser.close());
  const page = await browser.newPage({ userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
  await page.context().route("**/*", async route => {
    const { pathname } = new URL(route.request().url());
    if (pathname === "/") return route.fulfill({ contentType: "text/html", body: "<title>Pose</title>",
      headers: isolated ? { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp" } : {} });
    if (!isolated && pathname.endsWith(".wasm.gz")) return route.fulfill({ status: 404 });
    const path = pathname.startsWith("/workbench/") ? new URL(pathname.slice(11), workbench) : new URL(pathname.slice(1), root);
    return route.fulfill({ path: fileURLToPath(path), headers: isolated ? { "Cross-Origin-Embedder-Policy": "require-corp" } : {},
      contentType: /\.m?js$/.test(pathname) ? "text/javascript" :
      pathname.endsWith(".wasm") ? "application/wasm" : "application/octet-stream" });
  });
  await page.goto("http://127.0.0.1/");
  assert.equal(await page.evaluate(() => crossOriginIsolated), isolated);
  const engine = sha(readFileSync(new URL((isolated ? "pkg-threads" : "pkg") + "/ftx_wasm_bg.wasm", workbench)));
  const cloths = ["wool-lined", "silk", "shirting", "satin", "linen", "denim", "drill", "leather"];
  const controls = ["different engine", "settings", "wrong cloth", "missing", "truncated", "flipped face", "crossed cloth"];
  for (const name of [...cloths, ...controls]) {
    await t.test(name, async cell => {
      const control = controls.includes(name);
      const cloth = control ? "wool-lined" : name;
      const stem = "pose-opening-35-35" + (cloth === "wool-lined" ? "" : "@" + cloth);
      const h = JSON.parse(readFileSync(new URL(stem + ".json", workbench)));
      assert.equal(h.cloth ?? "wool-lined", cloth);
      assert.ok(h.checkpoint.engine_sha256.includes(engine));
      const request = { type: "sew", state: "/workbench/" + stem, body: "/exhibits/pose/child-520",
        pattern: "/exhibits/poses/bolero-start.json", fit: "/exhibits/poses/fit-spec.json",
        left: 35, right: 35, settings: { ...h.settings }, fabric: h.fabric };
      if (control) {
        request.state = "/test/held";
        const state = gunzipSync(readFileSync(new URL(stem + ".state.bin.gz", workbench)));
        if (name === "settings") request.settings.max_settle_steps++;
        if (name === "wrong cloth") request.fabric = JSON.parse(readFileSync(new URL(stem + "@denim.json", workbench))).fabric;
        if (name === "different engine") h.checkpoint.engine_sha256 = ["0".repeat(64)];
        if (name === "flipped face" || name === "crossed cloth") {
          // Perturb an in-memory copy only. In state_to_flat the xyz triples follow 11 header doubles.
          const values = new Float64Array(state.buffer, state.byteOffset, h.checkpoint.count);
          if (name === "crossed cloth") values.copyWithin(11 + 3 * 3, 11, 14);
          const header = readFileSync(new URL("exhibits/pose/child-520.json", root), "utf8");
          const data = gunzipSync(readFileSync(new URL("exhibits/pose/child-520.bin.gz", root)));
          const pattern = readFileSync(new URL("exhibits/poses/bolero-start.json", root), "utf8");
          await init({ module_or_path: readFileSync(new URL("ftx_wasm_bg.wasm", pkg)) });
          const session = WebDrapeSession.resume(header, data, pattern, JSON.stringify(h.settings), 35, 35, values);
          try {
            const faces = session.cloth_triangles();
            if (name === "flipped face") [faces[0], faces[1]] = [faces[1], faces[0]];
            h.checkpoint.triangles_sha256 = sha(faces);
            h.cloth_sha256 = sha(session.cloth());
            h.checkpoint.sha256 = sha(state);
          } finally { session.free(); }
        }
        const { metadata_sha256, ...header } = h;
        h.metadata_sha256 = sha(JSON.stringify(header));
        await page.route("**/test/held.json", route => route.fulfill({ json: h }), { times: 1 });
        await page.route("**/test/held.state.bin.gz", route => route.fulfill(name === "missing" ? { status: 404 } :
          { body: gzipSync(name === "truncated" ? state.subarray(8) : state) }), { times: 1 });
      }
      const result = await page.evaluate(request => new Promise(resolve => {
        const worker = new Worker("/labs/pose-worker.mjs", { type: "module" });
        const log = { steps: [] };
        const finish = error => { clearTimeout(timer); worker.terminate(); resolve({ ...log, error }); };
        const timer = setTimeout(() => finish("no reply"), 45_000);
        worker.onerror = e => finish(e.message || "worker error");
        worker.onmessage = ({ data: d }) => {
          if (d.type === "progress") {
            if (d.line.startsWith("placing the pieces")) finish("fell back to a fresh sew");
          } else if (d.type === "sewn") {
            log.threads = d.threads;
            log.resumed = d.resumed;
            log.pose = [d.left, d.right];
            log.buffers = [d.cloth, d.flat, d.triangles];
            worker.postMessage({ type: "live", id: 1, left: 37.5, right: 35 });
          } else if (d.type === "state") {
            log.steps.push([d.id, d.left, d.right, d.selfContactMm, d.speed, d.substeps]);
            if (!d.samples.every(Number.isFinite) || !d.cloth.every(Number.isFinite) ||
                d.cloth.length !== log.buffers[0].length || !Number.isFinite(d.speed) || d.substeps < 1 ||
                d.samples.length !== d.substeps * (1 + d.cloth.length)) return finish("invalid motion");
            if (log.steps.length === 1) worker.postMessage({ type: "live", id: 2, left: 35, right: 35 });
            if (d.id === 2) finish();
          } else finish(d.message ?? d.type);
        };
        worker.postMessage(request);
      }), request);
      const { buffers, ...log } = result;
      cell.diagnostic(JSON.stringify({ browser: browser.version(), engine, cloth, name, ...log }));
      if (control && name !== "crossed cloth") {
        assert.equal(result.error, "fell back to a fresh sew");
        assert.equal(result.resumed, undefined);
        return;
      }
      if (name === "crossed cloth") {
        assert.equal(result.resumed, true);
        assert.match(result.error, /intersecting_start.*cloth triangles/);
        assert.deepEqual(result.steps, []);
        return;
      }
      assert.equal(result.error, undefined);
      assert.equal(result.resumed, true);
      assert.ok(isolated ? result.threads > 1 : result.threads === 0);
      assert.deepEqual(result.pose, [35, 35]);
      assert.deepEqual(buffers.map(sha), [h.cloth_sha256, h.checkpoint.flat_sha256, h.checkpoint.triangles_sha256]);
      assert.deepEqual(result.steps[0].slice(0, 3), [1, 37.5, 35]);
      assert.deepEqual(result.steps.at(-1).slice(0, 3), [2, 35, 35]);
      assert.ok(result.steps.every(step => step[3] === 1));
    });
  }
});
