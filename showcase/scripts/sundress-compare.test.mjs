// Verify side-by-side native drape comparison of one fixed sundress (ftx-9zm):
// identical fixed pattern & solver configuration across two independently accepted synthetic adult forms,
// visible hem-elevation and waist-clearance differences, swap-sides preserving each report & common world scale,
// same-state exact match (0.0 deltas), refusal never appearing as a completed garment, and phone layout.
// Run with: FTX_STUDIO_URL=http://127.0.0.1:3000 node --test scripts/sundress-compare.test.mjs
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { after, before, test } from "node:test";
import { gunzipSync } from "node:zlib";
import { chromium } from "playwright-core";
import { COMMON_WORLD_SCALE_M_PER_UNIT, buildCompareMetrics, parsePackedDrapeBuffer } from "../public/labs/sundress-compare.mjs";

const site = process.env.FTX_STUDIO_URL || "http://127.0.0.1:3000";

let browser;
before(async () => {
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
    args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--disable-dev-shm-usage"],
  });
});

after(async () => {
  await browser?.close();
});

test("the WebGL sundress keeps the chosen figure through replay, a cut change and a fitting", async t => {
  const page = await browser.newPage({ reducedMotion: "reduce", viewport: { width: 390, height: 844 },
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
  t.after(() => page.close());
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", msg => {
    if (msg.type() === "error" || msg.text().includes("plain sundress figure")) errors.push(msg.text());
  });
  await page.addInitScript(() => Object.defineProperty(navigator, "gpu", { value: undefined }));
  await page.goto(new URL("/live/?garment=sundress", site).href);
  await page.locator('.live-fallback a[href$="#try-on"]').click();
  const board = page.locator("#try-on"), stage = page.locator(".sd-board"), sit = page.locator("#sitting");
  const finish = (root, name) => root.getByRole("group", { name: "Figure finish" }).getByRole("button", { name, exact: true });
  const shown = name => board.locator(`canvas[data-ready][data-finish="${name}"]`).waitFor();
  await shown("Warm");
  const canvas = await board.locator("canvas").elementHandle();
  const replay = board.getByRole("slider", { name: "Sewing replay frame" });
  assert.equal(await replay.inputValue(), await replay.getAttribute("max"));
  await replay.press("Home");
  await shown("Linen");
  await finish(board, "Warm").click();
  await shown("Warm");
  await finish(board, "Deep").click();
  await shown("Deep");
  assert.equal(await canvas.evaluate(el => el.isConnected), true);
  assert.equal(await replay.inputValue(), await replay.getAttribute("max"));
  await page.getByRole("group", { name: "Skirt waist cut" }).getByRole("button", { name: /Lightly eased/ }).click();
  await board.getByRole("group", { name: "Cloth the dress was sewn in" }).getByRole("button", { name: "Silk" }).click();
  await board.locator('canvas[data-ready="silk"][data-finish="Deep"]').waitFor();
  await stage.locator('canvas[data-finish="Deep"]').waitFor();
  await sit.locator('canvas[data-ready="light-silk"][data-finish="Deep"]').waitFor();
  const step = sit.getByRole("slider", { name: "Recorded step" });
  const seated = await step.inputValue();
  assert.ok(Number(seated) > 0);
  const readings = page.locator(".sd-table");
  const before = await readings.innerText();
  await finish(stage, "Light").click();
  await stage.locator('canvas[data-finish="Light"]').waitFor();
  await shown("Light");
  await sit.locator('canvas[data-finish="Light"]').waitFor();
  assert.equal(await step.inputValue(), seated);
  await step.press("End");
  await sit.locator(`canvas[data-finish="Light"][data-frame="${await step.getAttribute("max")}"]`).waitFor();
  assert.equal(await readings.innerText(), before);
  await page.getByRole("button", { name: "Raised", exact: true }).click();
  await finish(stage, "Linen").click();
  await stage.locator('canvas[data-finish="Linen"]').waitFor();
  await sit.getByRole("group", { name: "Cloth the sitting dress is sewn in" }).getByRole("button", { name: "Denim" }).click();
  await board.locator('canvas[data-ready="denim"]').waitFor();
  await board.getByRole("button", { name: "Solver default" }).click();
  await sit.locator('canvas[data-ready="light-shirting"]').waitFor();
  assert.match(await sit.innerText(), /no sitting recording/);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  assert.deepEqual(errors, []);
});

function packedFixture(source) {
  const prefix = new URL(`../public/exhibits/${source}`, import.meta.url);
  const meta = JSON.parse(readFileSync(new URL(`${prefix.href}.json`), "utf8"));
  const buffer = Uint8Array.from(gunzipSync(readFileSync(new URL(`${prefix.href}.gz`)))).buffer;
  return { meta, buffer };
}

test("Packed drapes match the archived meshes and reject corrupt layout and geometry", () => {
  for (const source of ["sundress/dress", "sundress-compare/slender"]) {
    const { meta, buffer } = packedFixture(source);
    const mesh = parsePackedDrapeBuffer(meta, buffer);
    assert.equal(mesh.nFrames, meta.frames.length);
    assert.equal(mesh.clothPos.length, meta.vertices * 3);
    assert.equal(mesh.bodyIndices.length, meta.body.indices);

    assert.throws(() => parsePackedDrapeBuffer(meta, buffer.slice(0, -4)), /frame counts/);
    assert.throws(() => parsePackedDrapeBuffer({ ...meta, frames: meta.frames.slice(1) }, buffer), /mesh metadata/);
    assert.throws(() => parsePackedDrapeBuffer({ ...meta, triangles: [0, 1, meta.vertices] }, buffer), /triangle indices/);
    new DataView(buffer).setFloat32(buffer.byteLength - 4, NaN, true);
    assert.throws(() => parsePackedDrapeBuffer(meta, buffer), /non-finite/);
    new DataView(buffer).setUint32(12, 0, true);
    assert.throws(() => parsePackedDrapeBuffer(meta, buffer), /frame counts/);
  }
});

test("Compare manifest proves identical fixed pattern & solver config, swap symmetry, same-state match, and refusal blocking", () => {
  const manifest = JSON.parse(readFileSync(new URL("../public/exhibits/sundress-compare/compare.json", import.meta.url), "utf8"));
  assert.equal(manifest.schema, "ftx-sundress-compare/1");
  assert.equal(manifest.fixedPattern.spacingMm, 20);
  assert.equal(manifest.fixedPattern.vertices, 3458);
  const pattern = readFileSync(new URL("../public/exhibits/sundress/dress-pattern.json", import.meta.url));
  assert.equal(createHash("sha256").update(pattern).digest("hex"), manifest.fixedPattern.patternSha256);
  assert.deepEqual(pattern, readFileSync(new URL("../public/exhibits/sundress-compare/slender-pattern.json", import.meta.url)));
  for (const file of ["sundress/dress-summary.json", "sundress-compare/slender-summary.json"]) {
    const summary = JSON.parse(readFileSync(new URL(`../public/exhibits/${file}`, import.meta.url), "utf8"));
    assert.deepEqual(summary.solverArguments, manifest.fixedPattern.solverArguments);
  }

  const ref = manifest.states.find(s => s.id === "reference");
  const slender = manifest.states.find(s => s.id === "slender");
  const tight = manifest.states.find(s => s.id === "tight_refused");
  assert.ok(ref?.accepted && slender?.accepted);
  assert.equal(tight?.accepted, false);
  assert.equal(tight?.sourceBase, null);
  assert.equal(tight?.refusal.code, "intersecting_start");

  // Two distinct forms produce clearly visible hem & clearance shifts
  const lr = buildCompareMetrics(ref, slender);
  assert.equal(lr.worldScale, COMMON_WORLD_SCALE_M_PER_UNIT);
  assert.ok(Math.abs(lr.deltas.hemMeanMm) > 40, `expected >40 mm hem shift, got ${lr.deltas.hemMeanMm}`);
  assert.ok(Math.abs(lr.deltas.backGapMm) > 10, `expected >10 mm back-gap shift, got ${lr.deltas.backGapMm}`);

  // Swapping sides preserves common world scale and negates signed deltas exactly
  const rl = buildCompareMetrics(slender, ref);
  assert.equal(rl.worldScale, lr.worldScale);
  assert.equal(rl.deltas.hemFrontMm, -lr.deltas.hemFrontMm);
  assert.equal(rl.deltas.hemBackMm, -lr.deltas.hemBackMm);
  assert.equal(rl.deltas.frontGapMm, -lr.deltas.frontGapMm);
  assert.equal(rl.deltas.backGapMm, -lr.deltas.backGapMm);

  // Same state on both sides matches with exact zero deltas
  const same = buildCompareMetrics(ref, ref);
  assert.equal(same.sameState, true);
  assert.equal(same.deltas.hemFrontMm, 0);
  assert.equal(same.deltas.hemBackMm, 0);
  assert.equal(same.deltas.frontGapMm, 0);
  assert.equal(same.deltas.backGapMm, 0);
  assert.equal(same.deltas.strainP95Pct, 0);

  // Refused solve cannot render as a completed garment
  const withRefusal = buildCompareMetrics(ref, tight);
  assert.equal(withRefusal.canRenderLeftGarment, true);
  assert.equal(withRefusal.canRenderRightGarment, false);
  assert.equal(withRefusal.deltas, null);
});

test("Comparison refuses swapped replay files, recovers on retry, and downloads the fixed cut at full scale", async () => {
  const page = await browser.newPage({
    reducedMotion: "reduce",
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0",
  });
  try {
    const manifestPath = "/exhibits/sundress-compare/compare.json";
    const reference = "/exhibits/sundress/dress";
    const petite = "/exhibits/sundress-compare/slender";
    const assets = [manifestPath, `${reference}.json`, `${reference}.gz`, `${petite}.json`, `${petite}.gz`];
    const bytes = path => readFileSync(new URL(`../public${path}`, import.meta.url));
    const requested = new Map();
    await page.addInitScript(path => {
      const fetch = window.fetch;
      window.replayCacheModes = [];
      window.fetch = function (input, init) {
        if (typeof input === "string" && input.split("?")[0] === path) {
          window.replayCacheModes.push(init?.cache ?? "default");
        }
        return fetch.call(this, input, init);
      };
    }, `${petite}.gz`);
    page.on("request", request => {
      const url = new URL(request.url());
      if (assets.includes(url.pathname)) requested.set(url.pathname, url.searchParams.get("v"));
    });
    let replayResponse = "unavailable";
    const swapped = [];
    await page.route(url => url.pathname === `${petite}.gz`, route => {
      if (replayResponse === "unavailable") return route.fulfill({ status: 503 });
      if (replayResponse === "wrong replay") {
        swapped.push("geometry");
        return route.fulfill({ status: 200, body: bytes(`${reference}.gz`) });
      }
      return route.continue();
    });
    await page.route(url => url.pathname === `${petite}.json`, route => {
      if (replayResponse === "wrong layout") {
        swapped.push("layout");
        return route.fulfill({ status: 200, body: bytes(`${reference}.json`) });
      }
      return route.continue();
    });
    await page.goto(new URL("/wardrobe/sundress/compare/", site).href, { waitUntil: "domcontentloaded" });
    const right = page.locator('[data-side="right"]');
    const loaded = right.locator('[data-drape-loaded="true"]');
    const error = right.getByRole("alert").filter({ hasText: /could not fetch native drape/i });
    const retry = right.getByRole("button", { name: "Retry 3D view" });
    await error.waitFor();
    assert.equal(await right.locator("canvas").isVisible(), false);

    await page.locator('button[data-action="match-same"]').click();
    await loaded.waitFor();
    assert.equal(await right.getByRole("alert").count(), 0);

    replayResponse = "wrong replay";
    await page.locator('button[data-pick-right="slender"]').click();
    await error.waitFor();
    assert.equal(await right.locator("canvas").isVisible(), false);
    replayResponse = "wrong layout";
    await retry.click();
    await error.waitFor();
    assert.equal(await right.locator("canvas").isVisible(), false);
    replayResponse = "correct";
    await retry.click();
    await loaded.waitFor();
    assert.equal(await right.locator("canvas").count(), 1);
    assert.equal(await right.getByRole("alert").count(), 0);
    assert.deepEqual(swapped, ["geometry", "layout"]);
    assert.deepEqual(await page.evaluate(() => window.replayCacheModes), ["default", "default", "reload", "reload"]);
    for (const path of assets) {
      assert.equal(requested.get(path), `sha256-${createHash("sha256").update(bytes(path)).digest("base64")}`, path);
    }

    const download = page.getByRole("link", { name: /full-size sewing pattern PDF/i });
    const response = await page.request.get(new URL(await download.getAttribute("href"), site).href);
    assert.equal(response.status(), 200);
    assert.deepEqual(
      await response.body(),
      readFileSync(new URL("../public/sundress/pattern-A4.pdf", import.meta.url)),
    );
  } finally {
    await page.close();
  }
});

test("Comparison retries its manifest and hands off the exact report and native rerun inputs", async () => {
  const page = await browser.newPage({
    acceptDownloads: true,
    reducedMotion: "reduce",
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0",
  });
  try {
    const manifestPath = "sundress-compare/compare.json";
    const exhibitBytes = file => readFileSync(new URL(`../public/exhibits/${file}`, import.meta.url));
    const manifest = JSON.parse(exhibitBytes(manifestPath));
    let requests = 0;
    await page.route(url => url.pathname === `/exhibits/${manifestPath}`, route => {
      if (++requests === 1) return route.fulfill({ status: 503 });
      return route.continue();
    });
    await page.goto(new URL("/wardrobe/sundress/compare/", site).href, { waitUntil: "domcontentloaded" });
    await page.getByRole("alert").filter({ hasText: "Could not load the published comparison data." }).waitFor();
    assert.equal(await page.locator("[data-side]").count(), 0);
    await page.getByRole("button", { name: "Retry comparison" }).click();
    const report = page.getByRole("link", { name: /download the comparison data/i });
    await report.waitFor();
    assert.match(await report.getAttribute("href"), /^blob:/);
    await page.getByText("Run both simulations yourself", { exact: true }).click();

    const inputs = [
      [/download the comparison data/i, manifestPath],
      [/sundress pattern file/i, "sundress/dress-pattern.json"],
      [/shared fit specification/i, "sundress/dress-fit.json"],
      [/reference adult measurements/i, "sundress/dress-measures.json"],
      [/petite adult measurements/i, "sundress-compare/slender-slender-measures.json"],
    ];
    for (const [name, file] of inputs) {
      const [download] = await Promise.all([page.waitForEvent("download"), page.getByRole("link", { name }).click()]);
      assert.equal(download.suggestedFilename(), file.split("/").at(-1));
      assert.deepEqual(readFileSync(await download.path()), exhibitBytes(file));
    }
    assert.equal(requests, 2);
    for (const [id, file, out] of [
      ["reference", "dress-measures.json", "reference-drape"],
      ["slender", "slender-slender-measures.json", "petite-drape"],
    ]) {
      const command = await page.locator(`[data-native-replay="${id}"] pre`).innerText();
      assert.equal(command, `ftx drape dress-pattern.json --measurements ${file} --fit dress-fit.json` +
        ` --model "$FTX_ANNY_MODEL" --out ${out} ${manifest.fixedPattern.solverArguments.join(" ")} --json`);
    }
    assert.equal(await page.locator("[data-native-replay]").count(), 2);
  } finally {
    await page.close();
  }
});

test("Compare page loads both native drapes under common world scale, swaps cleanly, matches same state, blocks refused garment, and fits phone", async () => {
  const page = await browser.newPage({
    viewport: { width: 1200, height: 860 },
    reducedMotion: "reduce",
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0",
  });
  try {
    await page.goto(new URL("/wardrobe/sundress/compare/", site).href, { waitUntil: "domcontentloaded" });
    await page.locator('[data-side="left"] [data-drape-loaded="true"]').waitFor({ timeout: 25000 });
    await page.locator('[data-side="right"] [data-drape-loaded="true"]').waitFor({ timeout: 25000 });

    const leftShaBefore = await page.locator('[data-metric="sha-left"]').innerText();
    const rightShaBefore = await page.locator('[data-metric="sha-right"]').innerText();
    const leftHemBefore = await page.locator('[data-metric="hem-left"]').innerText();
    const rightHemBefore = await page.locator('[data-metric="hem-right"]').innerText();
    assert.notEqual(leftShaBefore, rightShaBefore);
    assert.equal(await page.locator('[data-side="left"]').getAttribute("data-world-scale"), "1");
    assert.equal(await page.locator('[data-side="right"]').getAttribute("data-world-scale"), "1");

    // Swap sides -> preserves each side's report SHA-256, hem metrics, and common world scale
    await page.locator('button[data-action="swap"]').click();
    assert.equal(await page.locator('[data-metric="sha-left"]').innerText(), rightShaBefore);
    assert.equal(await page.locator('[data-metric="sha-right"]').innerText(), leftShaBefore);
    assert.equal(await page.locator('[data-metric="hem-left"]').innerText(), rightHemBefore);
    assert.equal(await page.locator('[data-metric="hem-right"]').innerText(), leftHemBefore);
    assert.equal(await page.locator('[data-side="left"]').getAttribute("data-world-scale"), "1");
    assert.equal(await page.locator('[data-side="right"]').getAttribute("data-world-scale"), "1");

    // Match same state on both sides -> exact 0.0 mm & 0.00% deltas
    await page.locator('button[data-action="match-same"]').click();
    assert.equal(await page.locator(".sc-viewports").getAttribute("data-same-state"), "true");
    assert.equal(await page.locator('[data-metric="delta-hem-front"]').innerText(), "0.0 mm");
    assert.equal(await page.locator('[data-metric="delta-back-gap"]').innerText(), "0.0 mm");
    assert.equal(await page.locator('[data-metric="delta-strain"]').innerText(), "0.00%");
    const leftCanvas = page.locator('[data-side="left"] canvas');
    await page.locator('[data-side="left"] [data-drape-loaded="true"]').waitFor();
    const existingCanvas = await leftCanvas.elementHandle();

    // Selecting refused form on right side displays native refusal card and ZERO garment canvas
    await page.locator('button[data-pick-right="tight_refused"]').click();
    await page.locator('[data-side="right"] [data-refused-garment="true"]').waitFor({ timeout: 10000 });
    assert.equal(await page.locator('[data-side="right"] canvas').count(), 0, "Refused solve must never render a garment canvas");
    const refused = page.locator('[data-side="right"]');
    assert.match(await refused.innerText(), /Bust: the finished dress measures 94\.0 cm and the figure 99\.0 cm, so it is 5\.0 cm too small/);
    await refused.getByText("What the simulation said").click();
    assert.match(await refused.innerText(), /intersecting_start/);
    assert.equal(await leftCanvas.count(), 1, "Accepted left side remains rendered");
    assert.ok(await existingCanvas.evaluate(canvas => canvas.isConnected), "Changing the other form retains the accepted canvas");

    // Restore accepted pair and check desktop + 390px phone overflow & single aria-current
    await page.locator('button[data-pick-left="reference"]').click();
    await page.locator('button[data-pick-right="slender"]').click();
    await page.locator('[data-side="right"] [data-drape-loaded="true"]').waitFor({ timeout: 20000 });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.equal(await page.locator('header [aria-current="page"]').count(), 1);
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  } finally {
    await page.close();
  }
});
