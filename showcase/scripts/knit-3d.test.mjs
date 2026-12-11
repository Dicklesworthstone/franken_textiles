// Browser verification for Chapter 07 (ftx-70ta.8): live 3D stitch-centre surface from
// ftx-drape::knit::mesh_knit_doc + native solver knit drapes on the 92 cm reference child.
// Set FTX_SCREENSHOTS to save desktop & mobile PNGs for visual inspection.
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
    args: ["--disable-dev-shm-usage", "--use-angle=swiftshader", "--enable-unsafe-swiftshader"],
  });
});

after(async () => {
  await browser?.close();
});

test("Chapter 07 renders baked 3D surface, live Shape Studio surfaces/refusals, and 92 cm child solver drapes", async () => {
  const page = await browser.newPage({ viewport: { width: 1440, height: 960 }, reducedMotion: "reduce" });
  const errors = [];
  page.on("pageerror", err => errors.push(`pageerror: ${err.message}`));
  page.on("console", msg => {
    if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
  });
  try {
    await page.goto(new URL("/knitting/#kn-3d", site).href, { waitUntil: "networkidle" });

    // 1. Precomputed stitch-centre 3D piece (opening sweater front).
    const pieceBlock = page.locator(".kn-3d-block").first();
    await pieceBlock.waitFor({ timeout: 45_000 });
    await page.waitForFunction(
      () => {
        const el = document.querySelector(".kn-3d-block");
        return el?.getAttribute("data-surface-outcome") === "precomputed" && !!el.querySelector("canvas");
      },
      { timeout: 20_000 },
    );
    const bakedVerts = Number(await pieceBlock.getAttribute("data-vertices"));
    const bakedTris = Number(await pieceBlock.getAttribute("data-triangles"));
    const bakedLoops = Number(await pieceBlock.getAttribute("data-boundary-loops"));
    assert.ok(bakedVerts > 1000, `expected >1000 stitch vertices, got ${bakedVerts}`);
    assert.ok(bakedTris > 2000, `expected >2000 triangles, got ${bakedTris}`);
    assert.equal(bakedLoops, 1);
    assert.ok(await pieceBlock.evaluate(el => el.scrollWidth <= el.clientWidth + 1));

    // Toggle wireframe triangles on briefly, then capture opening 3D piece screenshot.
    const triToggle = pieceBlock.getByRole("checkbox", { name: "Triangles" });
    await triToggle.check();
    await page.waitForTimeout(150);
    if (screenshots) await pieceBlock.screenshot({ path: join(screenshots, "knit-3d-piece-opening.png") });
    await triToggle.uncheck();

    // 2. Native solver drapes on the 92 cm reference child.
    const drapeBlock = page.locator(".kn-3d-drape");
    await drapeBlock.waitFor();
    await page.waitForFunction(
      () => {
        const el = document.querySelector(".kn-3d-drape");
        return el?.getAttribute("data-drape-load-ms") !== null && !!el.querySelector("canvas");
      },
      { timeout: 30_000 },
    );
    const loadMs1 = Number(await drapeBlock.getAttribute("data-drape-load-ms"));
    const flags1 = await drapeBlock.getAttribute("data-drape-flags");
    const drapeText1 = await drapeBlock.innerText();
    assert.ok(Number.isFinite(loadMs1) && loadMs1 >= 0, `expected finite browser upload time, got ${loadMs1}`);
    assert.ok(flags1 !== null, "drape gating flags attribute must be present");
    assert.match(drapeText1, /synthetic-coupled-knit \(estimate\)/, "material id and estimate evidence must render");
    console.log(`child drape [sweater-front]: upload=${loadMs1}ms, flags=${flags1 || "none"}`);
    if (screenshots) await drapeBlock.screenshot({ path: join(screenshots, "knit-3d-drape-sweater-front.png") });

    // Switch to the second solver drape (Striped heart panel) and scrub frame slider.
    await drapeBlock.getByRole("button", { name: "Striped heart panel" }).click();
    await page.waitForFunction(
      () => {
        const el = document.querySelector(".kn-3d-drape");
        return el?.getAttribute("data-drape-case") === "striped-heart" && el.getAttribute("data-drape-load-ms") !== null;
      },
      { timeout: 20_000 },
    );
    await page.waitForTimeout(250);
    const loadMs2 = Number(await drapeBlock.getAttribute("data-drape-load-ms"));
    const flags2 = await drapeBlock.getAttribute("data-drape-flags");
    console.log(`child drape [striped-heart]: upload=${loadMs2}ms, flags=${flags2 || "none"}`);
    if (screenshots) await drapeBlock.screenshot({ path: join(screenshots, "knit-3d-drape-striped-heart.png") });

    // 3. Live Shape Studio -> live 3D stitch-centre surface via ftx.knit_surface_json.
    const studioEl = page.locator(".ks-studio");
    await studioEl.scrollIntoViewIfNeeded();
    await studioEl.getByRole("button", { name: "Heart" }).click();
    await page.waitForFunction(
      () => {
        const el = document.querySelector(".kn-3d-block");
        return el?.getAttribute("data-surface-outcome") === "live" && el.getAttribute("data-surface-ms") !== null;
      },
      { timeout: 30_000 },
    );
    const heartMs = Number(await pieceBlock.getAttribute("data-surface-ms"));
    const heartVerts = Number(await pieceBlock.getAttribute("data-vertices"));
    const heartLoops = Number(await pieceBlock.getAttribute("data-boundary-loops"));
    assert.ok(Number.isFinite(heartMs) && heartMs >= 0, `expected live surface ms, got ${heartMs}`);
    assert.ok(heartVerts > 500 && heartVerts !== bakedVerts, `expected distinct live heart mesh, got ${heartVerts}`);
    assert.equal(heartLoops, 1);
    console.log(`live 3D surface [Heart]: meshed=${heartMs}ms, verts=${heartVerts}, loops=${heartLoops}`);
    await pieceBlock.scrollIntoViewIfNeeded();
    await page.waitForTimeout(200);
    if (screenshots) await pieceBlock.screenshot({ path: join(screenshots, "knit-3d-piece-heart-live.png") });

    // 4. Switch to Sleeve (cuff + widening underarm + curved cap) -> live 3D stitch-centre mesh.
    await studioEl.scrollIntoViewIfNeeded();
    await studioEl.getByRole("button", { name: "Sleeve" }).click();
    await page.waitForFunction(
      prevVerts => {
        const el = document.querySelector(".kn-3d-block");
        return (
          el?.getAttribute("data-surface-outcome") === "live" &&
          Number(el.getAttribute("data-vertices")) !== prevVerts
        );
      },
      heartVerts,
      { timeout: 30_000 },
    );
    const sleeveMs = Number(await pieceBlock.getAttribute("data-surface-ms"));
    const sleeveVerts = Number(await pieceBlock.getAttribute("data-vertices"));
    console.log(`live 3D surface [Sleeve]: meshed=${sleeveMs}ms, verts=${sleeveVerts}`);
    await pieceBlock.scrollIntoViewIfNeeded();
    await page.waitForTimeout(200);
    if (screenshots) await pieceBlock.screenshot({ path: join(screenshots, "knit-3d-piece-sleeve-live.png") });

    // 5. Switch to Five-point star (1-stitch sharp lower tips) -> honest refusal, never a fake rectangle.
    await studioEl.scrollIntoViewIfNeeded();
    await studioEl.getByRole("button", { name: "Five-point star" }).click();
    await page.waitForFunction(
      () => document.querySelector(".kn-3d-block")?.getAttribute("data-surface-outcome") === "refused",
      { timeout: 30_000 },
    );
    const refusalText = await pieceBlock.getByRole("alert").innerText();
    assert.match(refusalText, /one-stitch-wide/i, `expected honest 1D tip refusal, got: ${refusalText}`);
    assert.equal(await pieceBlock.locator("canvas").count(), 0, "refused surface must clear stale 3D canvas");
    await pieceBlock.scrollIntoViewIfNeeded();
    await page.waitForTimeout(150);
    if (screenshots) await pieceBlock.screenshot({ path: join(screenshots, "knit-3d-piece-star-refused.png") });

    // 6. Mobile viewport check (390px): no horizontal overflow.
    await page.setViewportSize({ width: 390, height: 844 });
    await drapeBlock.scrollIntoViewIfNeeded();
    await page.waitForTimeout(150);
    assert.ok(await drapeBlock.evaluate(el => el.scrollWidth <= el.clientWidth + 1), "mobile 3D drape overflows");
    if (screenshots) await drapeBlock.screenshot({ path: join(screenshots, "knit-3d-drape-mobile.png") });

    assert.deepEqual(errors, [], `unexpected browser errors:\n${errors.join("\n")}`);
  } finally {
    await page.close();
  }
});
