// End to end: /live/ and the home page's live figure, on a built site, in headless Chromium.
//  - with WebGPU (SwiftShader): the figure goes live, a mouse drag on the left wrist moves the arm's joints, "Check this
//    pose" returns the production solver's verdict, and the dolman and the sundress open from ?garment=;
//  - without WebGPU: /live/ says so and points to the posing room; the home page keeps its two stills.
// Every step is logged with its time. SwiftShader is slow: this checks behaviour, never speed.
//   LIVE_SITE=http://localhost:PORT node --test scripts/live.test.mjs      (a server over showcase/out or a release)
import assert from "node:assert/strict";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

const SITE = process.env.LIVE_SITE;
const skip = !SITE && "set LIVE_SITE to a served build (showcase/out or a release directory)";
const GPU = ["--enable-unsafe-webgpu", "--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-vulkan-surface"];
const BASE_ARGS = ["--no-sandbox", "--disable-dev-shm-usage", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"];
let gpu, plain;
const t0 = Date.now();
const log = (...a) => console.log(`[${((Date.now() - t0) / 1000).toFixed(1)} s]`, ...a);

before(async () => {
  if (skip) return;
  gpu = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(), args: [...BASE_ARGS, ...GPU] });
  plain = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(), args: BASE_ARGS });
});
after(async () => { await gpu?.close(); await plain?.close(); });

async function open(browser, path, width = 1440) {
  const page = await browser.newPage({ viewport: { width, height: width < 600 ? 844 : 900 } });
  const errors = [];
  page.on("pageerror", e => errors.push(String(e).slice(0, 300)));
  page.on("console", m => { if (m.type() === "error") errors.push(m.text().slice(0, 300)); });
  await page.goto(SITE + path, { waitUntil: "load" });
  return { page, errors };
}

test("/live/ goes live on WebGPU, follows a drag and checks the pose", { skip, timeout: 1_800_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?debug");
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 300_000 });
  log("live:", await page.textContent(".live-state"));
  const before = await page.evaluate(() => window.__ftxLive.values());
  const hand = await page.evaluate(() => window.__ftxLive.screenOf("wrist.L"));
  assert.ok(hand, "the left wrist is on screen");
  await page.mouse.move(hand.x, hand.y);
  await page.mouse.down();
  for (let k = 1; k <= 30; k++) { await page.mouse.move(hand.x + 2 * k, hand.y - 6 * k); await page.waitForTimeout(150); }
  await page.waitForTimeout(5000);
  const help = await page.textContent(".live-help");
  log("while dragging:", help);
  await page.mouse.up();
  assert.match(help, /^Moving the left (hand|wrist|forearm)$/);
  const afterDrag = await page.evaluate(() => window.__ftxLive.values());
  const moved = afterDrag.filter(([name, v], k) => Math.abs(v - before[k][1]) > 0.05).map(([name]) => name);
  log("joints moved:", moved.join(", "));
  assert.ok(moved.some(n => n.startsWith("shoulderL")) && moved.every(n => /L\./.test(n)), `left arm joints moved: ${moved}`);
  await page.click(".live-check");
  await page.waitForFunction(() => document.querySelector(".live-verdict"), null, { timeout: 900_000 });
  const verdict = (await page.textContent(".live-verdict")).replace(/\s+/g, " ");
  log("check:", verdict);
  assert.match(verdict, /Settled|Not yet settled|Not admitted/);
  await page.click(".live-check-back");
  await page.waitForTimeout(1500);
  assert.deepEqual(errors, []);
  await page.close();
});

test("/live/?garment=dolman puts the hussar dolman on the adult form", { skip, timeout: 900_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?garment=dolman");
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 300_000 });
  const readout = (await page.textContent(".live-readout")).replace(/\s+/g, " ");
  log("dolman:", readout);
  assert.match(readout, /2,284/);
  assert.match(await page.textContent(".live-panel [aria-label=Garment] button[aria-pressed=true]"), /dolman/);
  assert.deepEqual(errors, []);
  await page.close();
});

test("/live/?garment=sundress puts the sundress on the woman's form", { skip, timeout: 900_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?garment=sundress");
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 600_000 });  // SwiftShader settles 3,300+ vertices in 4-5 min
  const readout = (await page.textContent(".live-readout")).replace(/\s+/g, " ");
  log("sundress:", readout);
  assert.match(readout, /3,306/);
  assert.match(await page.textContent(".live-panel [aria-label=Garment] button[aria-pressed=true]"), /sundress/i);
  assert.equal(await page.locator(".live-panel [aria-label=Cloth] button").count(), 3);
  assert.deepEqual(errors, []);
  await page.close();
});

test("/live/?garment=trousers puts the gathered trousers on the child form", { skip, timeout: 900_000 }, async () => {
  const { page, errors } = await open(gpu, "/live/?garment=trousers");
  await page.waitForFunction(() => /Live on/.test(document.querySelector(".live-state")?.textContent ?? ""), null, { timeout: 600_000 });  // SwiftShader settles 3,300+ vertices in 4-5 min
  const readout = (await page.textContent(".live-readout")).replace(/\s+/g, " ");
  log("trousers:", readout);
  assert.match(readout, /3,528/);
  assert.match(await page.textContent(".live-panel [aria-label=Garment] button[aria-pressed=true]"), /trousers/i);
  assert.deepEqual(errors, []);
  await page.close();
});

test("without WebGPU, /live/ says so and the home page keeps its stills", { skip, timeout: 300_000 }, async () => {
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
