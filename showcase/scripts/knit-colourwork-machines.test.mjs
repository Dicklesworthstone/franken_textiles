// Browser E2E verification for ftx-70ta.16 items (2) & (3):
//   (2) Colourwork painted onto the sweater-front preset, untrapped float warning & refusal,
//       automatic float trapping, and explicit Brother KH-930 AYAB single-bed Feeder A/B redraft.
//   (3) The same shape inspected across all six target machines with each honest refusal/blocker.
// Set FTX_SCREENSHOTS to capture desktop (1440px) & mobile (390px) PNGs for visual inspection.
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

test("Shape Studio paints Fair Isle colourwork, refuses untrapped floats, compares all six machines, and redrafts for Brother KH-930 AYAB", async () => {
  const page = await browser.newPage({ viewport: { width: 1440, height: 960 }, reducedMotion: "reduce" });
  const errors = [];
  page.on("pageerror", err => errors.push(`pageerror: ${err.message}`));
  page.on("console", msg => {
    if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
  });

  try {
    await page.goto(new URL("/knitting/#kn-shape", site).href, { waitUntil: "networkidle" });
    const studio = page.locator(".ks-studio");
    await studio.waitFor();

    // 1. Select "Paint two-colour Fair Isle" on the opening Sweater front preset.
    await studio.getByLabel("Shape stitch texture").selectOption("stranded_fair_isle");
    await studio.locator(".ks-texture-report").waitFor({ timeout: 30_000 });
    await page.waitForFunction(
      () => document.querySelector(".ks-studio")?.getAttribute("data-outcome") === "knitted" &&
        document.querySelector(".ks-texture-report")?.textContent?.includes("stranded fair isle"),
      { timeout: 30_000 },
    );

    // 2. Paint an untrapped wide float in Row 1 (default row 0 is ".#...#.."; toggle stitch 6 off -> 7-stitch float).
    const row1Stitch6 = studio.getByRole("button", { name: "Motif row 1, stitch 6" });
    if ((await row1Stitch6.getAttribute("aria-pressed")) === "true") {
      await row1Stitch6.click();
    }
    await page.waitForFunction(
      () => /float warnings/.test(document.querySelector(".ks-texture-report")?.textContent ?? ""),
      { timeout: 30_000 },
    );
    assert.equal(await studio.locator('.ks-key[data-k="contrast"]').count(), 1, "expected contrast yarn legend");
    assert.equal(await studio.locator('.ks-key[data-k="float"]').count(), 1, "expected float warning legend");

    // Untrapped wide floats must refuse export on Hand knitting with MaterialProcessHazard.
    await studio.locator(".ks-export-refused").waitFor({ timeout: 30_000 });
    const untrappedRefusal = await studio.locator(".ks-export-refused").innerText();
    assert.match(untrappedRefusal, /float/i, `expected float refusal, got: ${untrappedRefusal}`);
    assert.match(untrappedRefusal, /material_process_hazard/i, `expected material_process_hazard code, got: ${untrappedRefusal}`);
    console.log("untrapped Fair Isle float refusal verified:", untrappedRefusal.replace(/\s+/g, " ").slice(0, 140));

    if (screenshots) {
      await studio.locator(".ks-texture-controls").scrollIntoViewIfNeeded();
      await studio.screenshot({ path: join(screenshots, "knit-colourwork-untrapped-desktop.png") });
    }

    // 3. Turn on automatic float trapping -> float warnings clear and Hand knitting ZIP export succeeds.
    await studio.getByLabel("Trap long motif floats").check();
    await page.waitForFunction(
      () => {
        const rep = document.querySelector(".ks-texture-report")?.textContent ?? "";
        return rep.includes("motif cells to trap floats") && !/float warnings/.test(rep);
      },
      { timeout: 30_000 },
    );
    await studio.getByRole("button", { name: /Download Hand knitting chart, instructions and program \(ZIP\)/ }).waitFor({ timeout: 30_000 });
    assert.equal(await studio.locator('.ks-key[data-k="float"]').count(), 0, "float warning legend should clear after trapping");
    console.log("trapped Fair Isle Hand knitting export verified");

    // 4. Inspect "The same shape across machines" — all 6 machines with honest compatibility and concrete blockers.
    const comparison = studio.locator(".ks-machine-comparison");
    await comparison.waitFor({ timeout: 30_000 });
    const machineRows = comparison.locator("details[data-machine]");
    assert.equal(await machineRows.count(), 6, "expected all 6 target machines in comparison panel");

    const handRow = comparison.locator('details[data-machine^="hand-knit"]');
    assert.equal(await handRow.getAttribute("data-compatible"), "true", "hand knitting must pass software checks");
    assert.match(await handRow.locator("summary strong").innerText(), /Software checks passed/);

    for (const id of ["kniterate-7e", "brother-kh930-ayab", "brother-kh270-ayab", "generic-vbed-12e", "generic-slider-12e"]) {
      const row = comparison.locator(`details[data-machine="${id}"]`);
      assert.equal(await row.getAttribute("data-compatible"), "false", `expected ${id} blocked on 7E draft without swatch qual`);
      await row.locator("summary").click();
      const blockers = await row.locator("ul li").allInnerTexts();
      assert.ok(blockers.length > 0, `expected concrete blocker list for ${id}`);
      console.log(`machine [${id}] blockers (${blockers.length}): ${blockers[0].slice(0, 100)}`);
    }
    const kh930Before = await comparison.locator('details[data-machine="brother-kh930-ayab"] ul').innerText();
    assert.match(kh930Before, /needle pitch|cam family|carrier/i, "expected 7E-vs-KH930 hardware blockers before redraft");

    if (screenshots) {
      await comparison.scrollIntoViewIfNeeded();
      await comparison.screenshot({ path: join(screenshots, "knit-machines-comparison-desktop.png") });
    }

    // 5. Switch Export target to Brother KH930 (AYAB) -> must NOT auto-redraft; show honest refusal + redraft button.
    await studio.getByLabel("Export target").selectOption("brother-kh930-ayab");
    await studio.locator(".ks-export-refused").waitFor({ timeout: 30_000 });
    const kh930Refusal = await studio.locator(".ks-export-refused").innerText();
    assert.match(kh930Refusal, /Brother KH930 \(AYAB\): export refused/);
    assert.equal(await studio.locator(".ks-draft-profile").count(), 0, "selecting export target must not auto-redraft");
    const redraftBtn = studio.locator(".ks-redraft-target");
    await redraftBtn.waitFor();
    assert.match(await redraftBtn.innerText(), /Redraft outline for Brother KH930 \(AYAB\) \(single bed, Feeder A\/B\)/);

    // Click explicit Brother KH-930 AYAB redraft -> single-bed 0 rib, 4.5 mm pitch, Feeders A & B, manual yarn change note.
    await redraftBtn.click();
    await studio.locator(".ks-draft-profile").waitFor({ timeout: 30_000 });
    await page.waitForFunction(
      () =>
        document.querySelector(".ks-studio")?.getAttribute("data-outcome") === "knitted" &&
        document.querySelector(".ks-texture-report")?.textContent?.includes("Manual 2-feeder yarn change") &&
        document.querySelector('.ks-machine-comparison details[data-machine="brother-kh930-ayab"]') !== null,
      { timeout: 30_000 },
    );

    const draftNote = await studio.locator(".ks-draft-profile").innerText();
    assert.match(draftNote, /4\.5 mm needle pitch, Feeders A and B/);
    assert.equal(await studio.getByRole("button", { name: "Download stitch graph (JSON)" }).count(), 1);

    // After Brother KH-930 redraft, KH-930 blockers must have ZERO pitch/cam/carrier/rib incompatibilities,
    // leaving only the honest washed-swatch qualification requirement.
    const kh930RowAfter = comparison.locator('details[data-machine="brother-kh930-ayab"]');
    if ((await kh930RowAfter.getAttribute("open")) === null) {
      await kh930RowAfter.locator("summary").click();
    }
    const kh930BlockersAfter = await kh930RowAfter.locator("ul li").allInnerTexts();
    assert.ok(kh930BlockersAfter.length > 0, "production KH-930 still honestly requires washed swatch qualification");
    for (const blocker of kh930BlockersAfter) {
      assert.doesNotMatch(blocker, /needle pitch|cam family|carrier IDs|single-bed/i, `unexpected geometry/hardware blocker after KH-930 redraft: ${blocker}`);
    }
    assert.ok(
      kh930BlockersAfter.some(b => /unqualified_process|swatch/i.test(b)),
      `expected honest unqualified_process swatch blocker, got: ${kh930BlockersAfter.join(" | ")}`,
    );
    console.log("KH-930 after redraft blockers:", kh930BlockersAfter);

    if (screenshots) {
      await studio.locator(".ks-draft-profile").scrollIntoViewIfNeeded();
      await studio.screenshot({ path: join(screenshots, "knit-ayab-redraft-desktop.png") });
    }

    // 6. Mobile 390px viewport: no horizontal overflow anywhere in Shape Studio.
    await page.setViewportSize({ width: 390, height: 844 });
    await studio.locator(".ks-draft-profile").scrollIntoViewIfNeeded();
    await page.waitForTimeout(150);
    const overflow = await studio.evaluate(el => ({
      studio: el.scrollWidth - el.clientWidth,
      doc: document.documentElement.scrollWidth - document.documentElement.clientWidth,
    }));
    assert.ok(overflow.studio <= 1, `mobile Shape Studio overflows by ${overflow.studio}px`);
    assert.ok(overflow.doc <= 1, `mobile page overflows by ${overflow.doc}px`);
    if (screenshots) {
      await studio.locator(".ks-texture-controls").scrollIntoViewIfNeeded();
      await page.screenshot({ path: join(screenshots, "knit-colourwork-machines-mobile.png"), fullPage: false });
      await studio.locator(".ks-draft-profile").scrollIntoViewIfNeeded();
      await page.screenshot({ path: join(screenshots, "knit-ayab-redraft-mobile.png"), fullPage: false });
    }

    assert.deepEqual(errors, [], `unexpected browser errors:\n${errors.join("\n")}`);
  } finally {
    await page.close();
  }
});

test("Shape Studio re-knits proportionally on gauge change, updates yarn BOM from knit_inspect_json, and refuses invalid gauge (ftx-70ta.13)", async () => {
  const page = await browser.newPage({ viewport: { width: 1440, height: 960 }, reducedMotion: "reduce" });
  const errors = [];
  page.on("pageerror", err => errors.push(`pageerror: ${err.message}`));
  page.on("console", msg => {
    if (msg.type() === "error") errors.push(`console.error: ${msg.text()}`);
  });

  const parseMetric = async (root, label) => {
    const raw = await root.locator("dt", { hasText: label }).locator("+ dd").innerText();
    const match = raw.replaceAll(",", "").match(/[\d.]+/);
    assert.ok(match, `expected numeric metric for '${label}', got '${raw}'`);
    return Number.parseFloat(match[0]);
  };

  try {
    await page.goto(new URL("/knitting/#kn-shape", site).href, { waitUntil: "networkidle" });
    const studio = page.locator(".ks-studio");
    await studio.waitFor();

    // 1. Trigger live knit + inspection at default gauge (22 st / 30 rows per 10 cm, 250 m / 50 g).
    await studio.getByRole("button", { name: "Knit with this gauge" }).click();
    const yarnBox = studio.locator(".ks-yarn-estimate");
    await yarnBox.waitFor({ timeout: 30_000 });
    const basePatternSha = await yarnBox.getAttribute("data-pattern");
    assert.ok(basePatternSha && basePatternSha.length > 10, "expected canonical pattern SHA on yarn estimate");

    const baseStitches = await parseMetric(studio.locator(".ks-verdict").first(), "Stitches");
    const baseWorstEdge = await parseMetric(studio.locator(".ks-verdict").first(), "Worst edge");
    const baseYarnM = await parseMetric(yarnBox, "Yarn in stitches");
    const baseWeightG = await parseMetric(yarnBox, "Weight with allowance");
    assert.ok(baseStitches > 4000, `expected sweater front >4000 stitches, got ${baseStitches}`);
    assert.ok(baseWorstEdge <= 4.6, `expected baseline edge error within tolerance, got ${baseWorstEdge} mm`);
    assert.ok(baseYarnM > 10 && baseWeightG > 1, `expected positive yarn BOM, got ${baseYarnM} m / ${baseWeightG} g`);
    const baseText = await yarnBox.innerText();
    assert.match(baseText, /Length basis:/);
    assert.match(baseText, /Hand knitting time[\s\S]*Unavailable/i);
    console.log(`gauge baseline [22 st/10cm]: stitches=${baseStitches}, edge=${baseWorstEdge}mm, yarn=${baseYarnM}m, weight=${baseWeightG}g`);

    // 2. Scale stitch & row gauge (22->26 st/10cm, 30->36 rows/10cm => ~1.42x area density):
    //    stitch count scales proportionally while the curved-armhole sweater stays within tolerance.
    const stitchInput = studio.getByLabel("Stitches per 10 cm");
    const rowInput = studio.getByLabel("Rows per 10 cm");
    await stitchInput.fill("26");
    await rowInput.fill("36");
    await page.waitForFunction(
      prevSha => {
        const el = document.querySelector(".ks-yarn-estimate");
        const stitchesText = [...document.querySelectorAll(".ks-verdict dt")]
          .find(dt => dt.textContent?.includes("Stitches"))
          ?.nextElementSibling?.textContent ?? "";
        return el && el.getAttribute("data-pattern") !== prevSha &&
          document.querySelector(".ks-studio")?.getAttribute("data-outcome") === "knitted" &&
          stitchesText.includes("120 courses");
      },
      basePatternSha,
      { timeout: 30_000 },
    );

    const scaledStitches = await parseMetric(studio.locator(".ks-verdict").first(), "Stitches");
    const scaledWorstEdge = await parseMetric(studio.locator(".ks-verdict").first(), "Worst edge");
    const scaledWeightG = await parseMetric(yarnBox, "Weight with allowance");
    const ratio = scaledStitches / baseStitches;
    const expectedRatio = (26 / 22) * (36 / 30); // 1.418x
    assert.ok(
      ratio >= expectedRatio * 0.92 && ratio <= expectedRatio * 1.08,
      `expected ~${expectedRatio.toFixed(2)}x stitch count ratio at 26x36 vs 22x30, got ${ratio.toFixed(3)} (${scaledStitches}/${baseStitches})`,
    );
    assert.ok(scaledWorstEdge <= 3.9, `expected finer gauge edge error within tolerance, got ${scaledWorstEdge} mm`);
    console.log(`gauge scaled [26x36 / 10cm]: stitches=${scaledStitches} (${ratio.toFixed(2)}x vs expected ${expectedRatio.toFixed(2)}x), edge=${scaledWorstEdge}mm, weight=${scaledWeightG}g`);

    // 3. Double skein weight (50 g -> 100 g at 250 m/skein => 2x yarn_tex) -> weight roughly doubles via knit_inspect_json.
    const gramsInput = studio.getByLabel("Grams per skein");
    await gramsInput.fill("100");
    await page.waitForFunction(
      prevG => {
        const dts = [...document.querySelectorAll(".ks-yarn-estimate dt")];
        const dt = dts.find(el => el.textContent?.includes("Weight with allowance"));
        const val = Number.parseFloat((dt?.nextElementSibling?.textContent ?? "").replaceAll(",", ""));
        return Number.isFinite(val) && val > prevG * 1.7;
      },
      scaledWeightG,
      { timeout: 30_000 },
    );
    const heavierWeightG = await parseMetric(yarnBox, "Weight with allowance");
    const weightRatio = heavierWeightG / scaledWeightG;
    assert.ok(weightRatio >= 1.8 && weightRatio <= 2.2, `expected ~2x yarn weight when doubling g/skein, got ${weightRatio.toFixed(2)}x (${heavierWeightG}g vs ${scaledWeightG}g)`);
    console.log(`yarn label doubled [100g/250m]: weight=${heavierWeightG}g (${weightRatio.toFixed(2)}x)`);

    if (screenshots) {
      await studio.locator(".ks-yarn-controls").scrollIntoViewIfNeeded();
      await studio.screenshot({ path: join(screenshots, "knit-gauge-yarn-desktop.png") });
    }

    // 4. Invalid gauge (0 stitches/10cm) must refuse immediately and clear stale yarn estimates.
    await stitchInput.fill("0");
    await studio.locator(".ks-refused").waitFor({ timeout: 10_000 });
    assert.match(await studio.locator(".ks-refused").innerText(), /Check the gauge and yarn/);
    assert.equal(await studio.locator(".ks-yarn-estimate").count(), 0, "stale yarn estimate must clear on invalid gauge");
    assert.equal(await studio.getByRole("button", { name: "Knit with this gauge" }).isDisabled(), true);

    assert.deepEqual(errors, [], `unexpected browser errors:\n${errors.join("\n")}`);
  } finally {
    await page.close();
  }
});
