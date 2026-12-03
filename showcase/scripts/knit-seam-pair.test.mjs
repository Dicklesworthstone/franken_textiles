// Browser E2E verification for ftx-70ta.16 item (4): two drawn pieces seamed with length agreement.
// Set FTX_SCREENSHOTS to capture desktop & mobile PNGs for visual inspection.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

const site = process.env.FTX_STUDIO_URL || "http://127.0.0.1:4173";
const screenshots = process.env.FTX_SCREENSHOTS;
let browser;

before(async () => {
  if (screenshots) await mkdir(screenshots, { recursive: true });
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
    args: ["--disable-dev-shm-usage"],
  });
});

after(async () => {
  await browser?.close();
});

test("Chapter 05 seams two studio-drawn pieces, reports disagreement/agreement, and stays responsive on mobile", async () => {
  const page = await browser.newPage({ viewport: { width: 1440, height: 960 }, reducedMotion: "reduce" });
  const errors = [];
  page.on("pageerror", err => errors.push(`pageerror: ${err.message}`));
  page.on("console", msg => {
    if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
  });
  try {
    await page.goto(new URL("/knitting/#kn-seam-pair", site).href, { waitUntil: "networkidle" });

    const block = page.locator("#kn-seam-pair");
    await block.waitFor();
    await page.waitForFunction(
      () => document.querySelector("#kn-seam-pair")?.getAttribute("data-seam-agreement") === "agrees",
      { timeout: 15_000 },
    );
    const initA = Number(await block.getAttribute("data-a-mm"));
    const initB = Number(await block.getAttribute("data-b-mm"));
    const initDiff = Number(await block.getAttribute("data-diff-mm"));
    assert.ok(initA > 200 && initB > 200, `expected real pullover edges >200 mm, got ${initA} vs ${initB}`);
    assert.ok(initDiff <= 6.0, `initial front/back side edges should agree within 6 mm, got ${initDiff}`);
    console.log(`opening seam pair [Front ↔ Back]: A=${initA}mm, B=${initB}mm, diff=${initDiff}mm`);
    if (screenshots) await block.screenshot({ path: join(screenshots, "knit-seam-pair-opening.png") });

    // Pick Sleeve in Chapter 02 Shape Studio, wait for it to knit live, then capture as Piece B.
    const studioEl = page.locator(".ks-studio");
    await studioEl.scrollIntoViewIfNeeded();
    await studioEl.getByRole("button", { name: "Sleeve" }).click();
    await page.waitForFunction(
      () => document.querySelector(".ks-studio")?.getAttribute("data-preset") === "sleeve" &&
        document.querySelector(".ks-studio")?.getAttribute("data-outcome") === "knitted",
      { timeout: 30_000 },
    );

    await block.scrollIntoViewIfNeeded();
    await block.getByRole("button", { name: /Use Sleeve.*as Piece B/ }).click();
    await page.waitForFunction(
      () => document.querySelector("#kn-seam-pair")?.getAttribute("data-piece-b") === "Sleeve",
      { timeout: 10_000 },
    );
    const diffSleeve = Number(await block.getAttribute("data-diff-mm"));
    const stateSleeve = await block.getAttribute("data-seam-agreement");
    console.log(`studio seam pair [Front ↔ Sleeve]: state=${stateSleeve}, diff=${diffSleeve}mm`);

    // Pick Heart in Shape Studio, knit live, and capture as Piece B -> full side edge disagrees with Sweater front.
    await studioEl.scrollIntoViewIfNeeded();
    await studioEl.getByRole("button", { name: "Heart" }).click();
    await page.waitForFunction(
      () => document.querySelector(".ks-studio")?.getAttribute("data-preset") === "heart" &&
        document.querySelector(".ks-studio")?.getAttribute("data-outcome") === "knitted",
      { timeout: 30_000 },
    );

    await block.scrollIntoViewIfNeeded();
    await block.getByRole("button", { name: /Use Heart.*as Piece B/ }).click();
    await page.waitForFunction(
      () =>
        document.querySelector("#kn-seam-pair")?.getAttribute("data-piece-b") === "Heart" &&
        document.querySelector("#kn-seam-pair")?.getAttribute("data-seam-agreement") === "disagrees",
      { timeout: 10_000 },
    );
    const heartDisagreeDiff = Number(await block.getAttribute("data-diff-mm"));
    assert.ok(heartDisagreeDiff > 6.0, `expected Heart vs Front side disagreement >6 mm, got ${heartDisagreeDiff}`);
    assert.match(await block.getByRole("alert").innerText(), /longer than/);
    console.log(`studio seam disagreement [Front ↔ Heart]: diff=${heartDisagreeDiff}mm`);
    if (screenshots) await block.screenshot({ path: join(screenshots, "knit-seam-pair-disagree.png") });

    // Capture Heart as Piece A too -> two drawn Heart pieces seamed along matching left/right edges agree (0.0 mm!).
    await block.getByRole("button", { name: /Use Heart.*as Piece A/ }).click();
    await page.waitForFunction(
      () =>
        document.querySelector("#kn-seam-pair")?.getAttribute("data-piece-a") === "Heart" &&
        document.querySelector("#kn-seam-pair")?.getAttribute("data-seam-agreement") === "agrees",
      { timeout: 10_000 },
    );
    const heartAgreeDiff = Number(await block.getAttribute("data-diff-mm"));
    assert.ok(heartAgreeDiff <= 6.0, `expected two matching Hearts to agree, got ${heartAgreeDiff}`);
    console.log(`studio seam agreement [Heart ↔ Heart]: diff=${heartAgreeDiff}mm`);
    if (screenshots) await block.screenshot({ path: join(screenshots, "knit-seam-pair-agree-hearts.png") });

    // Mobile 390px viewport: no horizontal overflow.
    await page.setViewportSize({ width: 390, height: 844 });
    await block.scrollIntoViewIfNeeded();
    await page.waitForTimeout(150);
    assert.ok(await block.evaluate(el => el.scrollWidth <= el.clientWidth + 1), "mobile seam workbench overflows");
    if (screenshots) await block.screenshot({ path: join(screenshots, "knit-seam-pair-mobile.png") });

    assert.deepEqual(errors, [], `unexpected browser errors:\n${errors.join("\n")}`);
  } finally {
    await page.close();
  }
});
