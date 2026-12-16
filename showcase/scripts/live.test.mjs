// End to end: /live/ and the home page's live figure, on a built site, in headless Chromium.
//  - with WebGPU (SwiftShader): the figure goes live, a mouse drag on the left wrist moves the arm's joints, "Check this
//    pose" returns the production solver's verdict, and the dolman and the sundress open from ?garment=;
//  - without WebGPU: /live/ says so and points to the posing room; the home page keeps its two stills.
// Every step is logged with its time. SwiftShader is slow: this checks behaviour, never speed.
//   LIVE_SITE=http://localhost:PORT node --test scripts/live.test.mjs      (a server over showcase/out or a release)
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import sharp from "sharp";

const SITE = process.env.LIVE_SITE;
const userAgent = "OpenAI File Downloader, XaiImageApiFetch/1.0";
const skip = !SITE && "set LIVE_SITE to a served build (showcase/out or a release directory)";
const GPU = ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface"];
const BASE_ARGS = ["--no-sandbox", "--disable-dev-shm-usage", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"];
let gpu, plain;
const t0 = Date.now();
const log = (...a) => console.log(`[${((Date.now() - t0) / 1000).toFixed(1)} s]`, ...a);

before(async () => {
  if (skip) return;
  gpu = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(), args: [...BASE_ARGS, ...GPU] });
});
after(async () => { await gpu?.close(); await plain?.close(); });

async function open(browser, path, width = 1440, init) {
  const page = await browser.newPage({ userAgent, viewport: { width, height: width < 600 ? 844 : 900 } });
  if (init) await page.addInitScript(init);
  const errors = [];
  page.on("pageerror", e => errors.push(String(e).slice(0, 300)));
  page.on("console", m => { if (m.type() === "error") errors.push(m.text().slice(0, 300)); });
  await page.goto(SITE + path, { waitUntil: "load" });
  return { page, errors };
}

test("a different fabric with the same mesh cannot start the live solver", { skip, timeout: 90_000 }, async t => {
  const page = await gpu.newPage({ userAgent });
  t.after(() => page.close());
  const bake = name => readFileSync(new URL("../public/live/bolero/" + name, import.meta.url));
  const silk = bake("garment@silk.bin");
  assert.equal(silk.length, bake("garment.bin").length);
  await page.route("**/live/bolero/garment.bin*", route =>
    route.fulfill({ contentType: "application/octet-stream", body: silk }));
  await page.goto(SITE + "/live/?debug");
  await page.locator(".live-fallback").waitFor({ timeout: 60_000 });
  assert.match(await page.textContent(".live-fallback"), /verify .*bolero\/garment\.bin/);
  assert.equal(await page.evaluate(() => !!window.__ftxLive), false);
});

test("the production check also refuses a swapped pattern", { skip, timeout: 180_000 }, async t => {
  const page = await gpu.newPage({ userAgent });
  t.after(() => page.close());
  await page.route("**/exhibits/poses/bolero-start.json*", route => route.fulfill({
    contentType: "application/json", body: readFileSync(new URL("../public/live/bolero/pattern@silk.json", import.meta.url)),
  }));
  await page.goto(SITE + "/live/");
  await page.getByText(/Could not load and verify .*bolero-start\.json/).waitFor({ timeout: 150_000 });
  assert.equal(await page.locator(".live-figure").getAttribute("data-refine"), "skipped");
});

// Delay delivery, never execution. The replies, including the refusal, come
// from the real worker. Release via the original handler even after terminate.
function holdChecks() {
  const sample = window.sample = () => {
    const { frame, cloth, clothId, alive } = window.__ftxLive.display();
    let hash = 0;
    for (const bits of new Uint32Array(cloth?.buffer)) hash = Math.imul(hash ^ bits, 16777619);
    return { frame, hash, clothId, alive, state: document.querySelector(".live-figure").dataset.refine };
  };
  window.requests = [];
  window.Worker = class extends Worker {
    constructor(...args) {
      super(...args);
      this.addEventListener("message", e => {
        const { type, report, id, message } = e.data;
        if (!["refined", "certified", "error", "refine_error"].includes(type)) return;
        if (this.opening) return;
        e.stopImmediatePropagation();
        const deliver = this.onmessage.bind(this, e);
        window.held = { type, id, message, flags: report?.flags, residual: report?.residual_n,
          refusal: report?.refusal, settled: report?.settled, sample: sample() };
        window.release = damage => {
          if (damage === "length") report.cloth.pop();
          if (damage === "overflow") report.cloth[0] = Number.MAX_VALUE;
          window.held = null;
          deliver();
        };
      });
    }
    postMessage(job, ...args) {
      if (job.type === "certify" || job.type === "refine") {
        this.opening = !window.__ftxLive?.display().alive;
        if (this.opening) return super.postMessage(job, ...args);
        window.requests.push({ id: job.id, type: job.type, ...sample() });
        // Leave a physically moving endpoint after one step. The solver
        // requires quiet_steps <= max_steps even in this negative control.
        if (window.oneStep) job = { ...job, settings: { ...job.settings, max_steps: 1, quiet_steps: 1, settle_speed_m_s: 1e-9 } };
        if (window.badFace) job = { ...job, tris: job.tris.slice().reverse() };
        if (window.collapse) job = { ...job, cloth: new Float32Array(job.cloth.length), settings: {} };
      }
      super.postMessage(job, ...args);
    }
  };
}

test("only the current settled pose can replace the live cloth", { skip, timeout: 1_800_000 }, async t => {
  const { page, errors } = await open(gpu, "/live/?debug", 1440, holdChecks);
  t.after(() => page.close());
  const held = async type => {
    await page.waitForFunction(() => window.held, null, { timeout: 600_000 });
    const { request, reply } = await page.evaluate(() => ({ request: window.requests.at(-1), reply: window.held }));
    log("pose", request, reply);
    assert.equal(reply.type, type, reply.message);
    assert.equal(reply.id, request.id);
    return reply;
  };
  const discard = async why => {
    const [before, after] = await page.evaluate(() => {
      const previous = window.sample();
      window.release();
      return [previous, window.sample()];
    });
    log("discarded", why, before, after);
    assert.deepEqual(after, before);
    assert.notEqual(after.state, "done");
  };
  const button = name => page.getByRole("button", { name, exact: true }).click({ timeout: 300_000 });
  const opening = async cloth => {
    await page.waitForFunction(id => {
      const pose = window.__ftxLive?.display();
      return pose?.alive && pose.clothId === id && pose.cloth && window.sample().state === "done";
    }, cloth, { timeout: 500_000 });
    const result = await page.evaluate(() => window.sample());
    const detail = await page.textContent("details.live-note");
    log("opening", result, detail);
    assert.equal(detail.match(/largest local shortening was [\d.]+% on the /g)?.length, 2, "both endpoints name the compressed panel");
    assert.equal(detail.match(/That triangle covers [\d.]+% of its flat area/g)?.length, 2, "both endpoints report the same face's area");
    return result;
  };
  await opening("default");
  await button("GPU only");
  await button("Refine (IPC)");
  const first = await held("refined");
  assert.ok(first.settled && !first.flags.length);
  const hand = await page.evaluate(() => window.__ftxLive.screenOf("wrist.L"));
  await page.mouse.move(hand.x, hand.y);
  await page.mouse.down();
  await page.mouse.move(hand.x + 15, hand.y - 35);
  await page.waitForFunction(frame => window.sample().frame > frame, first.sample.frame, { timeout: 60_000 });
  await discard("drag");
  await page.mouse.up();
  await button("Stand");
  await held("refined");
  await button("Stand");
  await discard("reset");
  const idle = await held("refined");
  assert.ok(idle.settled && !idle.flags.length);
  await page.evaluate(() => { const deliver = window.release; deliver(); deliver(); });
  await page.waitForFunction(frame => window.sample().state === "done" && window.sample().frame > frame,
    idle.sample.frame, { timeout: 15_000 });
  const synced = await page.evaluate(() => window.sample());
  assert.equal(synced.frame, idle.sample.frame + 1, "one GPU sync for a settled sample");
  const draws = await page.evaluate(async () => {
    const counts = [window.__ftxLive.display().draws];
    for (let i = 0; i < 5; i++) {
      await new Promise(resolve => requestAnimationFrame(resolve));
      counts.push(window.__ftxLive.display().draws);
    }
    return counts;
  });
  log("idle render counts", draws);
  assert.equal(new Set(draws).size, 1);
  await button("Check this pose");
  const manual = await held("certified");
  assert.ok(manual.settled && !manual.flags.length);
  await page.evaluate(() => window.release());
  await button("Live");
  await button("Checked");
  assert.equal(await page.getByRole("button", { name: "Checked", exact: true }).getAttribute("aria-pressed"), "true");
  await button("Back to posing");
  await page.waitForFunction(() => window.sample().state === "done", null, { timeout: 10_000 });
  const resumed = await page.evaluate(async () => {
    for (let i = 0; i < 5; i++) await new Promise(resolve => requestAnimationFrame(resolve));
    return window.sample();
  });
  assert.deepEqual(resumed, synced, "inspecting a settled pose must not restart the simulation");
  await button("GPU only");
  await page.waitForFunction(frame => window.sample().frame > frame, synced.frame, { timeout: 60_000 });
  await page.evaluate(() => { window.oneStep = true; });
  await button("Check this pose");
  assert.ok((await held("certified")).flags.includes("step_limit"));
  await page.evaluate(() => window.release());
  assert.match(await page.textContent(".live-verdict"), /Not yet settled/);
  assert.equal(await page.locator('[aria-label="Cloth on show"]').count(), 0);
  await button("Back to posing");
  for (const damage of ["length", "overflow"]) {
    await button("Check this pose");
    await held("certified");
    await page.evaluate(mode => window.release(mode), damage);
    assert.match(await page.textContent(".live-verdict"), /invalid pose/);
    await button("Back to posing");
  }
  await page.evaluate(() => { window.oneStep = false; });
  await page.evaluate(() => { window.badFace = true; });
  await button("Check this pose");
  await held("error");
  await page.evaluate(() => window.release());
  assert.match(await page.textContent(".live-verdict"), /different garment data/);
  await button("Back to posing");
  await page.evaluate(() => { window.badFace = false; window.collapse = true; });
  await button("Check this pose");
  assert.ok((await held("certified")).refusal);
  await page.evaluate(() => window.release());
  assert.match(await page.textContent(".live-verdict"), /Not admitted/);
  assert.equal(await page.locator('[aria-label="Cloth on show"]').count(), 0);
  await page.evaluate(() => { window.collapse = false; });
  await button("Refine (IPC)");
  await button("Silk");
  await opening("silk");
  await button("GPU only");
  await button("Refine (IPC)");
  assert.equal((await held("refined")).sample.clothId, "silk");
  await button("Linen");
  const linen = await opening("linen");
  await page.evaluate(() => window.release());
  assert.deepEqual(await page.evaluate(() => window.sample()), linen, "old silk reply left linen unchanged");
  await button("GPU only");
  await button("Refine (IPC)");
  await held("refined");
  await button("Garden sundress");
  await page.waitForFunction(() => !window.sample().alive);
  await discard("unmount");
  assert.deepEqual(errors, []);
});

test("/live/ goes live on WebGPU, follows a drag and checks the pose", { skip, timeout: 1_800_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?debug", 1440, () => {
    document.addEventListener("pointerdown", e => { window.grabId = e.pointerId; }, true);
    const send = Worker.prototype.postMessage;
    Worker.prototype.postMessage = function(job, ...args) {
      if (job.type === "certify") {
        const { frame, cloth } = window.__ftxLive.display();
        window.checkedFrame = frame;
        window.checkedVisible = cloth.length === job.cloth.length && cloth.every((x, i) => x === job.cloth[i]);
      }
      return send.call(this, job, ...args);
    };
  });
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 300_000 });
  log("live:", await page.textContent(".live-state"));
  const before = await page.evaluate(() => window.__ftxLive.values());
  await page.waitForFunction(() => window.__ftxLive?.display().draws > 0);
  const wrist = () => page.evaluate(() => window.__ftxLive.screenOf("wrist.L"));
  const first = await wrist();
  await page.mouse.move(first.x, first.y);
  await page.mouse.down();
  // Keep all three events in one task. No animation frame can rescue a
  // target discarded at release, or a grab ended by a second pointer.
  await page.evaluate(p => {
    const canvas = document.querySelector(".live-stage canvas");
    const send = (type, pointerId) => canvas.dispatchEvent(new PointerEvent(type,
      { clientX: p.x + 35, clientY: p.y - 95, pointerId, bubbles: true }));
    send("pointerup", window.grabId + 1);
    send("pointermove", window.grabId);
    send("pointerup", window.grabId);
  }, first);
  await page.mouse.up();
  await page.waitForFunction(() => window.__ftxLive.values().some(([n, v]) => n.startsWith("shoulderL") && Math.abs(v) > 0),
    null, { timeout: 90_000 });
  const quick = await page.evaluate(() => window.__ftxLive.values());
  assert.ok(quick.every(([, v], i) => Math.abs(v - before[i][1]) <= 5 / 300 + 1e-9), "one speed-limited step");
  assert.equal(await page.locator('[aria-label="Poses"] [aria-pressed=true]').count(), 0);
  const hand = await wrist();
  assert.ok(hand, "the left wrist is on screen");
  await page.mouse.move(hand.x, hand.y);
  await page.mouse.down();
  for (let k = 1; k <= 30; k++) { await page.mouse.move(hand.x + 2 * k, hand.y - 6 * k); await page.waitForTimeout(150); }
  // The poser advances in submitted cloth steps. Under software WebGPU a
  // fixed delay can expire while both outstanding readbacks still show rest.
  await page.waitForFunction(start => window.__ftxLive.values().some(([name, v], i) =>
    name.startsWith("shoulderL") && Math.abs(v - start[i][1]) > .05), before, { timeout: 300_000 });
  const frame = await page.evaluate(() => window.__ftxLive.display().frame);
  await page.waitForFunction(f => window.__ftxLive.display().frame > f, frame, { timeout: 180_000 });
  const help = await page.textContent(".live-help");
  log("while dragging:", help);
  assert.equal(await page.evaluate(() => window.__ftxLive.display().formChecked), true, "moving shell checks the posed form");
  await page.mouse.up();
  assert.match(help, /^Moving the left (hand|wrist|forearm)$/);
  const afterDrag = await page.evaluate(() => window.__ftxLive.values());
  const moved = afterDrag.filter(([name, v], k) => Math.abs(v - before[k][1]) > 0.05).map(([name]) => name);
  log("joints moved:", moved.join(", "));
  assert.ok(moved.some(n => n.startsWith("shoulderL")) && moved.every(n => /L\./.test(n)), `left arm joints moved: ${moved}`);
  await page.click(".live-check");
  await page.waitForFunction(() => document.querySelector(".live-verdict"), null, { timeout: 900_000 });
  assert.ok(await page.evaluate(() => window.checkedVisible && window.__ftxLive.display().frame === window.checkedFrame),
    "the check and the frozen display preserve the last drawn frame");
  assert.match(await page.textContent(".live-readout"), /Body plane gap\s*–/);
  const verdict = (await page.textContent(".live-verdict")).replace(/\s+/g, " ");
  log("check:", verdict);
  assert.match(verdict, /Settled|Not yet settled|Not admitted/);
  await page.click(".live-check-back");
  await page.waitForTimeout(1500);
  assert.deepEqual(errors, []);
  await page.close();
});

test("/live/?garment=dolman puts the hussar dolman on the adult form", { skip, timeout: 900_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?garment=dolman", 1440, () => {
    const fetchAsset = window.fetch.bind(window);
    const hold = new Promise(resolve => { window.releaseTrim = resolve; });
    window.fetch = async (...args) => {
      const response = await fetchAsset(...args);
      if (response.url.includes("/exhibits/hussar/dolman.json")) await hold;
      return response;
    };
  });
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 300_000 });
  const readout = (await page.textContent(".live-readout")).replace(/\s+/g, " ");
  log("dolman:", readout);
  assert.match(readout, /2,284/);
  assert.match(readout, /GPU layer target\s*≥ 1\.00 mm/);
  assert.match(await page.textContent(".live-panel"), /cuffs and pale lining as surface finishes/);
  assert.doesNotMatch(await page.textContent(".live-panel"), /rows of braid/);
  await page.evaluate(() => window.releaseTrim());
  await page.getByText(/24 rows of braid and 24 buttons/).waitFor();
  assert.match(await page.textContent(".live-panel"), /pointed cuffs and facing/);
  assert.match(await page.textContent(".live-panel [aria-label=Garment] button[aria-pressed=true]"), /dolman/);
  assert.deepEqual(errors, []);
  await page.close();
});

test("/live/?garment=sundress puts the sundress on the woman's form", { skip, timeout: 900_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?garment=sundress&debug");
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 600_000 });  // SwiftShader settles 3,300+ vertices in 4-5 min
  const readout = (await page.textContent(".live-readout")).replace(/\s+/g, " ");
  log("sundress:", readout);
  assert.match(readout, /3,306/);
  assert.match(await page.textContent(".live-panel [aria-label=Garment] button[aria-pressed=true]"), /sundress/i);
  assert.equal(await page.locator(".live-panel [aria-label=Cloth] button").count(), 3);
  await page.waitForFunction(() => window.__ftxLive?.display().draws > 0);
  assert.equal(await page.evaluate(() => window.__ftxLive.display().clothId), "shirting");
  // The wardrobe's sprig cotton has both a teal ground and warm petals.
  // A plain twill or a lost print sampler can pass every geometry check.
  const pixels = await sharp(await page.locator(".live-stage").screenshot()).removeAlpha().raw().toBuffer();
  let teal = 0, petals = 0;
  for (let i = 0; i < pixels.length; i += 3) {
    const r = pixels[i], g = pixels[i + 1], b = pixels[i + 2];
    if (g - r > 32 && b - r > 28 && Math.abs(g - b) < 24) teal++;
    if (r > 160 && r - g > 28 && g - b > 12) petals++;
  }
  assert.ok(teal > pixels.length / 300 && petals > 10, `sprig print: ${teal} ground and ${petals} petal pixels`);
  const finish = page.getByRole("group", { name: "Figure finish" });
  const original = await page.evaluate(() => {
    window.initialFigure = window.__ftxLive;
    return window.initialFigure.display().figureTriangles;
  });
  assert.ok(original > 0 && original < 26692);
  for (const name of ["Warm", "Deep", "Light", "Linen"]) {
    const button = finish.getByRole("button", { name, exact: true });
    await button.click();
    assert.equal(await button.getAttribute("aria-pressed"), "true");
    assert.equal(await page.evaluate(() => window.initialFigure === window.__ftxLive && window.initialFigure.display().alive), true);
    assert.equal(await page.evaluate(() => window.__ftxLive.display().figureTriangles), name === "Linen" ? original : 26692);
  }
  assert.deepEqual(errors, []);
  await page.close();
});

test("/live/?garment=trousers puts the gathered trousers on the child form", { skip, timeout: 900_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?garment=trousers");
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 600_000 });  // SwiftShader settles 3,300+ vertices in 4-5 min
  const readout = (await page.textContent(".live-readout")).replace(/\s+/g, " ");
  log("trousers:", readout);
  assert.match(readout, /3,528/);
  assert.match(readout, /GPU layer target\s*≥ 2\.00 mm/);
  assert.match(await page.textContent(".live-panel [aria-label=Garment] button[aria-pressed=true]"), /trousers/i);
  assert.deepEqual(errors, []);
  await page.close();
});

test("without WebGPU, /live/ says so and the home page keeps its stills", { skip, timeout: 300_000 }, async () => {
  plain = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(), args: BASE_ARGS });
  const live = await open(plain, "/live/", 390);
  await live.page.waitForFunction(() => /no WebGPU/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 60_000 });
  const fallback = await live.page.textContent(".live-fallback");
  log("fallback:", fallback.replace(/\s+/g, " ").slice(0, 120));
  assert.match(fallback, /posing room/);
  assert.deepEqual(live.errors, []);
  await live.page.close();
  const home = await open(plain, "/", 390);
  await home.page.locator("#pose").scrollIntoViewIfNeeded();
  await home.page.waitForTimeout(1500);
  assert.equal(await home.page.locator("#pose .lb-pose-figure img").count(), 2);
  assert.equal(await home.page.locator("#pose canvas").count(), 0);
  assert.deepEqual(home.errors, []);
  await home.page.close();
});
