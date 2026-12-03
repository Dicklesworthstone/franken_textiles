// Run against a served showcase with its matching staged engine. Set FTX_SCREENSHOTS to keep both layouts.
import assert from "node:assert/strict";
import { mkdir } from "node:fs/promises";
import { join } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

const site = process.env.FTX_STUDIO_URL || "http://127.0.0.1:3000";
const screenshots = process.env.FTX_SCREENSHOTS;
let browser;
before(async () => {
  if (screenshots) await mkdir(screenshots, { recursive: true });
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
    args: ["--disable-dev-shm-usage"],
  });
});
after(async () => { await browser?.close(); });

for (const width of [1440, 390]) {
  test(`outline presets, fidelity, editing and refusal at ${width}px`, async () => {
    const page = await browser.newPage({ viewport: { width, height: 900 }, reducedMotion: "reduce" });
    try {
      await page.goto(new URL("/knitting/#kn-shape", site).href);
      const disclosure = page.locator("details.kn-measured-panel");
      if ((await disclosure.count()) > 0 && (await disclosure.getAttribute("open")) === null) {
        await disclosure.locator("summary").click();
      }
      const studio = page.locator(".kn-outline-studio");
      const picker = studio.getByLabel("Starting shape");
      const options = await picker.locator("option").allTextContents();
      assert.equal(options.length, 8);
      assert.ok(options.includes("Five-point star"));
      for (const [index, label] of options.entries()) {
        await picker.selectOption({ label });
        const graph = studio.locator(".kn-outline-stitches");
        const checked = studio.getByText(/Hand-knit VM checked [\d,]+ operations/);
        await checked.waitFor();
        assert.ok(Number((await checked.innerText()).match(/[\d,]+/)[0].replaceAll(",", "")) > 0);
        assert.ok((await graph.getAttribute("d")).length > 100);
        const number = async label => Number.parseFloat(await studio.locator("dt", { hasText: label }).locator("+ dd").innerText());
        assert.ok(await number("Worst edge error") <= await number("Edge tolerance"));
        assert.ok(await number("Area overlap") >= 95);
        assert.ok(await studio.locator(".kn-worst-course line").count() > 0);
        if (label === "Three-prong crown") assert.ok(await number("Loops to finish by hand") > 0);
        if (label === "Five-point star") {
          assert.equal(await studio.locator(".kn-outline-handle").count(), 10);
          assert.equal(await number("Loops to finish by hand"), 0);
        }
        assert.ok(await studio.evaluate(el => el.scrollWidth <= el.clientWidth + 1));
        if (screenshots) await studio.screenshot({ path: join(screenshots, `outline-${index}-${width}.png`) });
      }
      await picker.selectOption({ label: "A-line panel" });
      const coordinate = studio.getByRole("slider", { name: "Horizontal coordinate" });
      const before = await coordinate.inputValue();
      const original = await studio.locator("polygon").getAttribute("points");
      await coordinate.press("ArrowLeft");
      assert.equal(Number(await coordinate.inputValue()), Number(before) - 1);
      assert.notEqual(await studio.locator("polygon").getAttribute("points"), original);
      await studio.getByText(/Hand-knit VM checked/).waitFor();
      // Cross the A-line's side edges by moving its bottom-right point past the bottom-left point.
      await coordinate.press("Home");
      await studio.getByText("Outline refused.", { exact: true }).waitFor();
      assert.match(await studio.getByRole("status").innerText(), /cross|intersect/i);
      assert.equal(await studio.locator(".kn-outline-stitches").count(), 0, "a refused outline must clear the last stitch graph");
      assert.equal(await studio.locator(".kn-outline-metrics").count(), 0);
      assert.equal(await studio.locator("polygon.kn-picked-outline").count(), 1);
      await studio.getByRole("button", { name: "Reset shape" }).click();
      assert.equal(await studio.locator("polygon").getAttribute("points"), original);
      const handle = studio.locator(".kn-visible-handle").first();
      await handle.scrollIntoViewIfNeeded();
      const box = await handle.boundingBox();
      assert.ok(box);
      const cx = box.x + box.width / 2, cy = box.y + box.height / 2;
      await page.mouse.move(cx, cy);
      await page.mouse.down();
      await page.mouse.move(cx - 8, cy, { steps: 3 });
      await page.mouse.up();
      assert.notEqual(await studio.locator("polygon").getAttribute("points"), original);
      await studio.getByText(/Hand-knit VM checked/).waitFor();
    } finally {
      await page.close();
    }
  });
}
