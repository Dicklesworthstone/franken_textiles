import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { gunzipSync } from "node:zlib";
import init, { WebDrapeSession } from "../public/workbench/pkg/ftx_wasm.js";

test("reopening the sewn bolero reproduces the arm lift and its final cloth", { timeout: 60_000 }, async () => {
  const root = new URL("../public/", import.meta.url);
  const garment = new URL("live/bolero/", root);
  const read = (path, encoding) => readFileSync(path.startsWith("/")
    ? new URL(path.slice(1), root) : new URL(path, garment), encoding);
  await init({ module_or_path: read("/workbench/pkg/ftx_wasm_bg.wasm") });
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
      const samples = session.advance_pose(s.left + 2.5, s.right, Float64Array.from(s.extra), 0.05);
      const { substeps, line_search_failures } = JSON.parse(session.last_move());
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
      assert.throws(() => session.checkpoint(), /pose the garment was sewn in/);
      return { saved, samples };
    } finally {
      session.free();
    }
  }

  const first = lift(state);
  assert.deepEqual(lift(first.saved).samples, first.samples, "same checkpoint and move must replay exactly");
});
