// Verify sundress ease redrafting, pinned silhouette comparison, native CLI parity, and stale-download locking (ftx-ahm).
// Run with: FTX_STUDIO_URL=http://127.0.0.1:3000 node --test scripts/sundress-redraft.test.mjs
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";
import * as ftx from "../public/workbench/pkg/ftx_wasm.js";
import { runSundressRedraft } from "../public/labs/sundress-redraft.mjs";

const site = process.env.FTX_STUDIO_URL || "http://127.0.0.1:3000";
const REPO_ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const NATIVE_FTX = path.join(REPO_ROOT, "target/release/ftx");

let browser;
before(async () => {
  ftx.initSync({ module: readFileSync(new URL("../public/workbench/pkg/ftx_wasm_bg.wasm", import.meta.url)) });
  browser = await chromium.launch({
    executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
    args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--disable-dev-shm-usage"],
  });
});

after(async () => {
  await browser?.close();
});

function checkWaistPrint(round, note) {
  const pattern = JSON.parse(round.patternJson);
  for (const side of ["front", "back"]) {
    const seam = round.seams.find(s => s.seam === `gather_${side}`);
    assert.equal(pattern.pieces.find(p => p.id === `skirt_${side}`).note, note);
    assert.ok(note.includes(`${seam.len_a_mm} mm evenly`) && note.endsWith(`the ${seam.len_b_mm} mm bodice waist.`));
  }
  const svg = new TextDecoder().decode(round.files.svg.bytes);
  assert.equal(svg.split(note).length - 1, 2);
}

test("Sundress redraft matches unchanged outlines, recalculates seams on bust-ease increase, and matches native ftx validate", () => {
  const basePatternJson = readFileSync(new URL("../public/exhibits/sundress/dress-pattern.json", import.meta.url), "utf8");

  // 1. Unchanged request on Reference (90/72, +40/+60 mm ease) yields matching outlines and 0.0 mm seam deltas.
  const unchanged = runSundressRedraft(ftx, {
    basePatternJson,
    cut: "dress",
    chestCm: 90.0,
    waistCm: 72.0,
    reqBustEaseMm: 40,
    reqWaistEaseMm: 60,
  });
  assert.equal(unchanged.unchanged, true);
  assert.equal(unchanged.outlinesIdentical, true);
  assert.equal(unchanged.maxPanelShiftMm, 0);
  assert.equal(unchanged.maxSeamDeltaMm, 0);
  assert.equal(unchanged.first.status, "CONVERGED");
  assert.equal(unchanged.second.status, "CONVERGED");
  assert.equal(unchanged.first.files.pdf.name, "GARDEN_SUNDRESS_A4.pdf");
  assert.equal(unchanged.second.files.pdf.name, "SUNDRESS_REDRAFT_A4.pdf");

  // 2. Increasing required bust ease on Reference (40 -> 70 mm) triggers LOW on first draft, alters bodice, recalculates seams & changes exports.
  const bustBoost = runSundressRedraft(ftx, {
    basePatternJson,
    cut: "dress",
    chestCm: 90.0,
    waistCm: 72.0,
    reqBustEaseMm: 70,
    reqWaistEaseMm: 60,
  });
  assert.equal(bustBoost.unchanged, false);
  assert.equal(bustBoost.outlinesIdentical, false);
  assert.equal(bustBoost.first.status, "NOT_CONVERGED");
  assert.equal(bustBoost.second.status, "CONVERGED");
  assert.equal(bustBoost.second.passedSeams, 8);
  assert.equal(bustBoost.deltaBustMm, 30);
  assert.equal(bustBoost.deltaWaistMm, 0);
  checkWaistPrint(bustBoost.second, "Gather 507 mm evenly to the 390 mm bodice waist.");
  const sideR = bustBoost.seamDeltas.find(s => s.seam === "bodice_side_R");
  assert.ok(sideR && Math.abs(sideR.deltaAMm) >= 1.0, `expected bodice_side_R length to change, got ${sideR?.deltaAMm}`);
  assert.notEqual(
    bustBoost.second.files.pdf.fingerprint,
    unchanged.second.files.pdf.fingerprint,
    "increasing bust ease must change exported PDF bytes",
  );
  assert.notEqual(
    bustBoost.second.files.svg.fingerprint,
    unchanged.second.files.svg.fingerprint,
    "increasing bust ease must change exported SVG bytes",
  );

  // 3. Default Close wearer (93.5 / 77.0 cm): NOT_CONVERGED -> CONVERGED, all 8 seams pass, native CLI agrees.
  const closeRun = runSundressRedraft(ftx, {
    basePatternJson,
    cut: "dress",
    chestCm: 93.5,
    waistCm: 77.0,
    reqBustEaseMm: 40,
    reqWaistEaseMm: 60,
  });
  assert.equal(closeRun.first.status, "NOT_CONVERGED");
  assert.equal(closeRun.second.status, "CONVERGED");
  assert.equal(closeRun.second.passedSeams, 8);
  checkWaistPrint(closeRun.second, "Gather 539.5 mm evenly to the 415 mm bodice waist.");
  assert.equal(closeRun.first.files.pdf.name, "GARDEN_SUNDRESS_A4.pdf");
  assert.equal(closeRun.second.files.pdf.name, "SUNDRESS_REDRAFT_A4.pdf");
  assert.equal(closeRun.first.files.pdf.fingerprint, unchanged.first.files.pdf.fingerprint, "first draft PDF must remain preserved");

  // 4. Lightly eased cut (1.05x) also preserves exact gather ratio and converges for Beyond garment (96.5 / 80.5 cm).
  const lightPatternJson = readFileSync(new URL("../public/exhibits/sundress/light-pattern.json", import.meta.url), "utf8");
  const lightRun = runSundressRedraft(ftx, {
    basePatternJson: lightPatternJson,
    cut: "light",
    chestCm: 96.5,
    waistCm: 80.5,
    reqBustEaseMm: 40,
    reqWaistEaseMm: 60,
  });
  assert.equal(lightRun.gatherRatio, 1.05);
  assert.equal(lightRun.first.status, "NOT_CONVERGED");
  assert.equal(lightRun.second.status, "CONVERGED");
  assert.equal(lightRun.second.passedSeams, 8);
  checkWaistPrint(lightRun.first, "Ease 409.5 mm evenly onto the 390 mm bodice waist.");
  checkWaistPrint(lightRun.second, "Ease 454.1 mm evenly onto the 432.5 mm bodice waist.");

  if (existsSync(NATIVE_FTX)) {
    const dir = mkdtempSync(path.join(tmpdir(), "ftx-sundress-redraft-"));
    const patPath = path.join(dir, "redrafted.json");
    const fitPath = path.join(dir, "fit.json");
    const measPath = path.join(dir, "meas.json");
    writeFileSync(patPath, closeRun.second.patternJson);
    writeFileSync(fitPath, JSON.stringify(closeRun.fitSpec));
    const baseMeas = JSON.parse(readFileSync(new URL("../public/exhibits/sundress/dress-measures.json", import.meta.url), "utf8"));
    baseMeas.fused.chest.value_mm = 935;
    baseMeas.fused.waist.value_mm = 770;
    writeFileSync(measPath, JSON.stringify(baseMeas));
    const env = JSON.parse(
      execFileSync(NATIVE_FTX, ["validate", patPath, "--measurements", measPath, "--fit", fitPath, "--json"], {
        encoding: "utf8",
      }),
    );
    assert.equal(env.ok, true);
    assert.equal(env.result.status, "CONVERGED");
    const cliBust = env.result.points.find(p => p.id === "bust");
    const cliWaist = env.result.points.find(p => p.id === "waist");
    assert.equal(cliBust.finished_mm, 975);
    assert.equal(cliWaist.finished_mm, 830);
    for (const s of closeRun.seamDeltas) {
      const cliSeam = env.result.seams.find(x => x.seam === s.seam);
      assert.ok(cliSeam, `missing native seam ${s.seam}`);
      assert.ok(Math.abs(cliSeam.len_a_mm - s.secondLenAMm) < 0.05, `${s.seam} native=${cliSeam.len_a_mm} wasm=${s.secondLenAMm}`);
    }
  }
});

test("The recorded second cut was solved from exactly the files the page drafts", async () => {
  const read = name => readFileSync(new URL(`../public/exhibits/sundress/${name}.json`, import.meta.url), "utf8");
  const solved = JSON.parse(read("second-cut-summary"));
  const { second, refusal } = runSundressRedraft(ftx, {
    basePatternJson: read("light-pattern"), cut: "light", chestCm: 95.3, waistCm: 79.4,
    model: { weightKg: 53.6, tapesMm: { arm_length: 565, back_neck_to_waist: 429, chest: 953,
      crotch_height: 771, head: 550, hip: 963, knee_height: 473, neck_base: 370,
      shoulder_length: 110, stature: 1675, waist: 794, waist_height: 1013 } },
  });
  assert.equal(refusal, null);
  const note = "Ease 448.4 mm evenly onto the 427 mm bodice waist.";
  checkWaistPrint(second, note);
  const inputs = await second.inputs.text();
  const hash = text => createHash("sha256").update(text).digest("hex");
  assert.equal(hash(inputs), solved.inputsSha256);
  assert.equal(inputs.split(note).length - 1, 2);
});

test("A smaller waist keeps handwritten instructions and refuses mismatched ratios", () => {
  const base = JSON.parse(readFileSync(new URL("../public/exhibits/sundress/light-pattern.json", import.meta.url), "utf8"));
  base.pieces.find(p => p.id === "skirt_back").note = "Match the stripes.";
  const draft = () => runSundressRedraft(ftx, { basePatternJson: JSON.stringify(base), cut: "light", waistCm: 68 });
  const { second } = draft();
  const pieces = JSON.parse(second.patternJson).pieces;
  assert.equal(pieces.find(p => p.id === "skirt_front").note, "Ease 388.5 mm evenly onto the 370 mm bodice waist.");
  assert.equal(pieces.find(p => p.id === "skirt_back").note, "Match the stripes.");
  base.seams.find(s => s.id === "gather_back").ratio = 1.3;
  assert.throws(draft, /gather ratio/);
});

test("Underarm tangents stay true across the size range and a kink still withholds a printable cut", () => {
  const basePatternJson = readFileSync(new URL("../public/exhibits/sundress/dress-pattern.json", import.meta.url), "utf8");
  for (const [chestCm, waistCm] of [[78, 58], [108, 94]]) {
    const { second, refusal } = runSundressRedraft(ftx, { basePatternJson, chestCm, waistCm });
    assert.equal(refusal, null);
    assert.equal(second.status, "CONVERGED");
    const arms = second.truing.filter(t => t.seam.startsWith("bodice_side"));
    assert.equal(arms.length, 2);
    for (const t of arms) assert.ok(Math.abs(t.deviation_deg) < 0.1);
  }
  const kink = JSON.parse(basePatternJson);
  kink.pieces.find(p => p.id === "bodice_front").edges.find(e => e.id === "arm_R").curve.c[0][1] = 0;
  const { second, refusal } = runSundressRedraft(ftx, { basePatternJson: JSON.stringify(kink) });
  assert.equal(second.passedSeams, 8);
  assert.match(second.checks, /^PASS:/);
  assert.equal(second.status, "NOT_CONVERGED");
  assert.equal(second.files.zip, undefined);
  assert.match(refusal, /arm_R/);
});

test("Private tapes drive both cuts through the workbench and a matching muslin worksheet", async t => {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, reducedMotion: "reduce",
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
  t.after(() => page.close());
  await page.goto(new URL("/wardrobe/sundress/?garment=eased#adjustable", site).href);
  const room = page.locator(".sd-desk");
  await room.locator("canvas[data-ready]").waitFor();
  const button = name => room.getByRole("button", { name, exact: true });
  const fields = room.locator(".sd-tapes input[inputmode=decimal]");
  await button("My measurements").click();
  const draft = button("Redraft from my measurements");
  for (const [i,v] of ["167.4","53.4","96,5","80.55"].entries()) await fields.nth(i).fill(v);
  assert.equal(await fields.nth(3).getAttribute("aria-invalid"), "true");
  assert.equal(await draft.count(), 0);
  await fields.nth(3).fill("80.5");
  await draft.click();
  const compare = room.getByRole("link", { name: /Compare both cuts/ });
  await compare.waitFor({timeout:35000});
  assert.match(await room.innerText(), /Ease 454\.1 mm evenly onto the 432\.5 mm bodice waist\./);
  assert.deepEqual(await room.locator(".sd-tapes small").allTextContents().then(rows => rows.map(row=>row.split("Δ ")[1])),
    ["0.0","0.0","0.0","0.0"]);
  assert.deepEqual(await room.locator(".sd-table b").allTextContents(), ["+4.0","+6.0"]);
  assert.equal(await page.locator("#solved-redraft").count(), 0);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const href = await compare.getAttribute("href");
  assert.match(href, /\?blank#saved-cut=[0-9a-f-]{36}&compare=[0-9a-f-]{36}$/);
  const opened = page.waitForEvent("popup");
  await compare.click();
  const bench = await opened;
  t.after(() => bench.close());
  const save = bench.locator("#saveMuslin").filter({hasText:"two-cut"});
  await save.waitFor({timeout:45000});
  assert.equal(new URL(bench.url()).hash, "");
  const input = id => bench.locator("#" + id).evaluate(async el => JSON.parse(await el.files[0].text()));
  const m = await input("measFile");
  assert.deepEqual(m.records.filter(r => r.provenance === "MEASURED_TAPE").map(r => [r.name, r.value_mm]),
    [["stature",1674],["chest",965],["waist",805]]);
  assert.equal(m.records.filter(r => r.provenance === "MODEL_FIT").length, 9);
  assert.equal(m.records.filter(r => r.provenance === "CHART_PRIOR").length, 3);
  assert.equal(m.wearer.weight_kg, 53.4);
  assert.equal(m.wearer.age_months, null);
  assert.equal((await input("patternFile")).style, "SUNDRESS_REDRAFT");
  assert.ok(await bench.locator("#sundressGo").isVisible());
  assert.ok(await bench.locator("#sundressGo").isDisabled());
  assert.ok(await bench.locator("#sundressReference").isVisible());
  assert.ok(await bench.locator("#sundressReference").isDisabled());
  assert.match(await bench.locator("#sundressHint").innerText(), /Include age/);
  const pending = bench.waitForEvent("download");
  await save.click();
  const sheet = readFileSync(await (await pending).path(), "utf8");
  assert.match(sheet, /Reference.*?NOT_CONVERGED/s);
  assert.match(sheet, /Current.*?Flat check CONVERGED/s);
  assert.match(sheet, /Predicted 940 mm · ease -25 mm/);
  assert.match(sheet, /Predicted 1005 mm · ease 40 mm/);
  assert.match(sheet, /Predicted 865 mm · ease 60 mm/);
  assert.match(sheet, /predicted change 85 mm/);
  // Distinct export stems are allowed only for this garment. Keep the same
  // body, targets, piece roles and seam requirements as manual comparisons.
  await bench.locator("#forgetFlat").click();
  assert.ok(await bench.locator("#sundressReference").isHidden());
  const fit = await input("fitFile");
  const saved = bench.locator("#compareSaved");
  const original = JSON.parse(readFileSync(new URL("../public/exhibits/sundress/light-pattern.json",import.meta.url)));
  const upload = (pattern, measures=m) => saved.setInputFiles([["pattern",pattern],["measurements",measures],["fit_spec",fit]]
    .map(([key,obj])=>({name:key+".json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(obj))})));
  const rejected = bench.locator("#compareSavedStatus");
  const other = structuredClone(m);
  other.records.find(r=>r.name==="waist").value_mm += 10;
  await upload(original,other);
  await rejected.filter({hasText:"Different measurements"}).waitFor();
  await upload(JSON.parse(readFileSync(new URL("../public/exhibits/sundress/dress-pattern.json",import.meta.url))));
  await rejected.filter({hasText:"Different garment, pieces or seams"}).waitFor();
  await upload({...original,style:"OTHER_DRESS"});
  await rejected.filter({hasText:"Different garment, pieces or seams"}).waitFor();
  assert.ok(await bench.locator("#sundressReference").isHidden());
  assert.equal((await input("patternFile")).style, "SUNDRESS_REDRAFT");
  await fields.nth(2).fill("108");
  assert.equal(await compare.count(), 0);
  await room.locator(".sd-tapes small").nth(2).filter({hasText:"Δ -"}).waitFor();
  await draft.click();
  await compare.waitFor({timeout:35000});
  assert.equal(await room.locator('[data-fitted="bust"]').innerText(), "108.0");
  assert.equal(await room.locator(".sd-table b").first().innerText(), "+4.0");
  await room.getByText("Optional body check in the workbench").click();
  await room.getByLabel("Age (years)").fill("250");
  assert.ok(await draft.isDisabled());
  assert.equal(await compare.count(), 0);
  await room.getByLabel("Age (years)").fill("30");
  await room.getByLabel("Sex for model").selectOption("F");
  assert.ok(await draft.isEnabled());
  await fields.nth(2).fill("");
  assert.equal(await compare.count(), 0);
  await button("Reset").click();
  await button("My measurements").click();
  assert.deepEqual(await fields.evaluateAll(els => els.map(el => el.value)), ["","","",""]);
});

test("Garden sundress drapes the checked tape redraft and attaches its own predictions", {
  skip: !process.env.FTX_TEST_ANNY_MODEL && "requires FTX_TEST_ANNY_MODEL",
  // Two independent full CPU solves. On ftx 0.1.3 the first takes about 1.5 times as long as on 0.1.2 (native, one
  // thread: 21 min against 14 min): 2,903 Newton iterations against 2,081, most of the extra in the gravity steps.
  timeout: 130 * 60_000,
}, async t => {
  const page = await browser.newPage({ reducedMotion: "reduce", userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
  t.after(() => page.close());
  await page.goto(new URL("/wardrobe/sundress/?garment=eased#adjustable", site).href);
  const room = page.locator(".sd-desk");
  await room.locator("canvas[data-ready]").waitFor();
  await room.getByRole("button", { name: "My measurements" }).click();
  const fields = room.locator(".sd-tapes input[inputmode=decimal]");
  for (const [i,v] of ["167.4","53.4","96.5","80.5"].entries()) await fields.nth(i).fill(v);
  await room.getByText("Optional body check in the workbench").click();
  await room.getByLabel("Age (years)").fill("30");
  await room.getByLabel("Sex for model").selectOption("F");
  await room.getByRole("button", { name: "Redraft from my measurements" }).click();
  const opened = page.waitForEvent("popup");
  await room.getByRole("link", { name: /Compare both cuts/ }).click();
  const bench = await opened;
  t.after(() => bench.close());
  const sheet = bench.locator("#saveMuslin").filter({hasText:"two-cut"});
  await sheet.waitFor({timeout:45000});
  // Once both ZIPs are checked, the workbench must own the inputs independently
  // of the original tab and its GPU surfaces.
  await page.goto("about:blank");
  const picker = bench.waitForEvent("filechooser");
  await bench.locator("#sundressBody").click();
  await (await picker).setFiles(process.env.FTX_TEST_ANNY_MODEL);
  await bench.locator("#sundressGo:enabled").waitFor({timeout:120000});
  // A different custom pose must neither leak into the study nor be overwritten by it.
  await bench.locator("#bodyArmDeg").fill("47");
  await bench.locator("#sundressGo").click();
  await bench.locator('a[download="sim_report.json"], #errorBox:not(.hidden)').first().waitFor({timeout:60 * 60_000});
  assert.ok(await bench.locator("#errorBox").isHidden(), await bench.locator("#errorText").innerText());
  const read = name => bench.locator('a[download="' + name + '"]').evaluate(async link => (await fetch(link.href)).json());
  const settings = await read("fold-settings.json"), r = await read("sim_report.json");
  t.diagnostic(JSON.stringify({ vertices: r.vertices, steps: r.frames, hem: r.hem_rise_mm,
    bust: r.landmarks?.bust, gating: r.gating, settled: r.numerical?.settled }));
  assert.equal(settings.spacing_mm, 24);
  assert.equal(r.vertices, 2411);
  assert.equal(r.frames.sew, 12);
  assert.equal(r.frames.drape, 154);
  assert.equal(r.compression_factor, 0.05);
  assert.equal(r.arm_deg, 35);
  assert.equal(r.self_contact.thickness_mm, 1);
  assert.equal(r.self_contact.audit, "passed");
  assert.equal(r.body.fit.tape.chest.target_mm, 965);
  assert.equal(r.body.fit.tape.waist.target_mm, 805);
  const {body_mm, target_mm, residual_mm} = r.body.fit.tape.waist;
  assert.ok(Math.abs(body_mm - target_mm - residual_mm) <= 0.05);
  assert.equal(r.style, "SUNDRESS_REDRAFT");
  assert.deepEqual(r.gating, []);
  assert.equal(r.numerical.settled, true);
  assert.ok(await bench.locator("#foldView").isVisible());
  await bench.locator("#foldSummary").getByText(/Simulated centreline waist gap/).waitFor();
  const view = bench.frameLocator("#foldView");
  await view.locator("#section summary").click();
  const height = Number(r.body.fit.tape.waist_height.body_mm.toFixed(1));
  assert.equal(Number(await view.locator("#level").inputValue()), height);
  await view.locator("#rulers strong").first().waitFor();
  const waistReadings = await view.locator("#rulers strong").allTextContents();
  // Independent horizontal sections of native drapes of these files (prepare-skirt-atelier.py, waist_section).
  assert.deepEqual(waistReadings, ["Front 51.7 mm", "Back 25.7 mm"]);
  await view.locator("#level").fill(String(height - 100));
  assert.notDeepEqual(await view.locator("#rulers strong").allTextContents(), waistReadings);
  const recording = bench.waitForEvent("download");
  await bench.locator('a[download="fold_viewer.html"]').click();
  const redraft = await (await recording).path();
  const downloaded = bench.waitForEvent("download");
  await sheet.click();
  const html = readFileSync(await (await downloaded).path(), "utf8");
  assert.match(html, /No matching fold held/);
  for (const side of ["front","back"]) {
    const key = "skirt_" + side + "/hem";
    assert.ok(Number.isFinite(r.hem_rise_mm[key]));
    assert.ok(html.includes("Hem rise · " + key + " · " + r.hem_rise_mm[key] + " mm"));
  }
  assert.ok(html.includes("90th percentile " + r.landmarks.bust.ring_strain_p90_pct + "%"));
  for (const reading of waistReadings) {
    const [side, mm] = reading.split(" ");
    assert.ok(Number.isFinite(Number(mm)));
    assert.ok(html.includes(`Waist gap · ${side.toLowerCase()} at ${height} mm · ${mm} mm`));
  }
  // Load the other pattern from the checked pair without replacing the
  // editable redraft or borrowing its (quite different) flat verdict.
  await bench.locator("#sundressReference").click();
  await bench.locator('a[download="reference-sim_report.json"], #errorBox:not(.hidden)').first().waitFor({timeout:60 * 60_000});
  assert.ok(await bench.locator("#errorBox").isHidden(), await bench.locator("#errorText").innerText());
  const original = await read("reference-sim_report.json");
  assert.equal(original.style, "GARDEN_SUNDRESS");
  assert.equal(original.vertices, 2312);
  assert.equal(original.measurements_sha256, r.measurements_sha256);
  assert.equal(original.qualification_basis.body_sha256, r.qualification_basis.body_sha256);
  assert.deepEqual(await read("reference-fold-settings.json"), settings);
  // Browser studies have no workspace qualification for tightness.
  const bust = original.tightness_gating.find(flag => flag.includes("bust"));
  assert.equal(original.tightness_qualified, false);
  assert.ok(bust && original.flags.includes(bust) && !original.gating.includes(bust));
  assert.equal(await bench.locator("#patternFile").evaluate(async el => JSON.parse(await el.files[0].text()).style), r.style);
  await bench.locator("#foldSummary").getByText(/Simulated centreline waist gap/).waitFor();
  const table = bench.locator("#cutComparison");
  assert.ok((await table.locator("tr").filter({hasText:"Advisories"}).innerText()).includes(bust));
  assert.match(await table.innerText(), /Flat check\s+NOT_CONVERGED\s+CONVERGED/);
  // The native sections put the two front surfaces at -231.892 and -259.085 mm, over a body at -207.381.
  assert.match(await table.innerText(), /Waist gap · front at 1011\.4 mm\s+24\.5\s+51\.7\s+\+27\.2\b/);
  assert.match(await table.innerText(), /Waist gap · back at 1011\.4 mm\s+8\.1\s+25\.7\s+\+17\.6\b/);
  // The original finished last. The integrated view must still agree with
  // the worksheet and retain both native sets of files.
  const held = bench.locator("#heldDownloads a");
  const heldUrls = await held.evaluateAll(links => links.map(a => a.href));
  assert.equal(heldUrls.length, 3);
  assert.deepEqual(await read("sim_report.json"), r);
  assert.deepEqual(await read("fold-settings.json"), settings);
  const compareDrapes = bench.locator("#compareDrapes");
  await compareDrapes.click();
  await view.locator("#comparison").waitFor();
  assert.deepEqual(await view.locator("#comparison td").allTextContents(),
    ["51.7","25.7","24.5","8.1","+27.2","+17.6"]);
  await view.locator("#showReference").check();
  assert.ok((await view.locator("#activeFlags div").textContent()).includes(bust));
  await compareDrapes.click();
  // Returning restores the last individual viewer. Manual import here
  // compares the original against the redraft, reversing the direction.
  await bench.waitForFunction(() => {
    const frame = document.getElementById("foldView"), doc = frame.contentDocument;
    return doc?.URL === frame.src && doc.body?.dataset.ready === "1" && !doc.getElementById("section").open;
  });
  await view.locator("#section summary").click();
  await view.locator("#referenceFile").setInputFiles(redraft);
  await view.locator("#comparison").waitFor();
  assert.deepEqual(await view.locator("#comparison td").allTextContents(),
    ["24.5","8.1","51.7","25.7","-27.2","-17.6"]);
  await view.locator("#showReference").check();
  assert.ok(!(await view.locator("#activeFlags div").textContent()).includes(bust));
  await view.locator("#forget").click();
  assert.ok((await view.locator("#activeFlags div").textContent()).includes(bust));
  const paired = bench.waitForEvent("download");
  await sheet.click();
  await page.setContent(readFileSync(await (await paired).path(), "utf8"));
  const front = page.locator("section").filter({hasText:"Waist gap · centre front"});
  const gaps = front.locator("textarea");
  assert.deepEqual(await front.locator("article p").allTextContents(), ["Predicted gap 24.5 mm","Predicted gap 51.7 mm"]);
  const [before, after] = await gaps.evaluateAll(els => els.map(el => Number(el.dataset.mm)));
  assert.ok(Math.abs(before - 24.511) < 0.001 && Math.abs(after - 51.704) < 0.001);
  assert.match(await front.innerText(), /predicted change 27\.2 mm/);
  await gaps.first().fill("0\n2");
  await gaps.last().fill("44,5");
  assert.match(await front.innerText(), /Observed change \+43\.5 mm\s+· change minus prediction \+16\.3 mm/);
  await gaps.last().fill("-2");
  assert.match(await front.innerText(), /Observed change unavailable/);
  assert.equal(await front.locator(".response").textContent(), "");
  await bench.locator("#forgetFlat").click();
  assert.ok(await bench.locator("#sundressReference").isHidden());
  assert.ok(await compareDrapes.isHidden());
  assert.equal(await held.count(), 0);
  for (const url of heldUrls) assert.equal(await bench.evaluate(
    href => fetch(href).then(() => true, () => false), url), false);
  assert.ok(await bench.locator("#foldView").isHidden());
  assert.ok(await bench.locator("#keepCut").isVisible());
  assert.equal(await bench.locator("#bodyArmDeg").inputValue(), "47");
  await bench.locator("#bodyFile").setInputFiles([]);
  assert.ok(await bench.locator("#sundressGo").isDisabled());
  assert.ok(await bench.locator("#foldView").isHidden());
  assert.equal(await bench.locator('#foldSummary a').count(), 0);
});

test("The fitting room checks the displayed Anny girths and selected skirt, then retires superseded cuts", async t => {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 }, reducedMotion: "reduce",
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
  t.after(() => page.close());
  await page.goto(new URL("/wardrobe/sundress/?garment=eased#adjustable", site).href);
  const room = page.locator(".sd-desk"), button = name => room.getByRole("button", { name, exact: true });
  const canvas = await room.locator("canvas[data-ready]").elementHandle();
  const files = room.getByRole("group", { name: "Second cut files" });
  await button("Deep").click();
  await button("Beyond garment").click();
  await room.locator('[data-fitted="bust"]').filter({ hasText: "95.3" }).waitFor();
  const tapes = await room.locator("[data-fitted]").allTextContents();
  assert.deepEqual(tapes, ["95.3", "79.4"]);
  await button("Redraft for this form").click();
  await files.waitFor({ timeout: 35000 });
  const assets = await files.locator("a:not([download$='.zip'])").evaluateAll(links => Promise.all(links.map(async link => {
    const text = await (await fetch(link.href)).text();
    return link.download.endsWith(".json") ? JSON.parse(text) : text.slice(0, 512);
  })));
  assert.match(assets[0], /^%PDF-/);
  assert.match(assets[1], /<svg/);
  const pattern = assets[2];
  assert.equal(pattern.pieces.find(p => p.id === "skirt_front").note, "Ease 448.4 mm evenly onto the 427 mm bodice waist.");
  const instruction = room.getByText(/Ease 448\.4 mm evenly onto the 427 mm bodice waist\./);
  assert.ok(await instruction.isVisible());
  const replay = page.getByRole("region", { name: "Solved second cut" });
  await replay.locator('canvas[data-ready="cotton"][data-finish="Deep"][data-frame="259"]').waitFor();
  assert.match(await replay.innerText(), /60\.5 mm in front and 80\.2 mm in back/);
  assert.match(await replay.innerText(), /The 20 mm mesh settled/);
  assert.match(await replay.innerText(), /24 mm mesh settles too, with both hems within 5 mm/);
  assert.equal(pattern.seams.find(s => s.id === "gather_front").ratio, 1.05);
  const front = pattern.pieces.find(p => p.id === "bodice_front");
  assert.equal(front.vertices.br[0] * 4, 993);
  assert.equal(front.vertices.wr[0] * 4, 854);
  const download = page.waitForEvent("download");
  await files.getByRole("link", { name: /Round ZIP/ }).click();
  const zip = await download;
  assert.equal(zip.suggestedFilename(), "SUNDRESS_REDRAFT_pattern_files.zip");
  const open = room.getByRole("link", { name: /Open in pattern workbench/ });
  const url = new URL(await open.getAttribute("href"), site).href;
  const popup = page.waitForEvent("popup");
  await open.click();
  const bench = await popup;
  t.after(() => bench.close());
  await bench.locator("#draftOverview:not([hidden])").waitFor();
  assert.match(await bench.locator("#draftSummary").innerText(), /CONVERGED.*8 seams checked/);
  const input = id => bench.locator("#" + id).evaluate(async el => JSON.parse(await el.files[0].text()));
  assert.deepEqual(await input("patternFile"), pattern);
  assert.deepEqual((await input("fitFile")).points.map(p => p.target_mm[1]), [40, 60]);
  const { records, wearer } = await input("measFile");
  assert.equal(wearer.weight_kg, 53.6);
  assert.equal(records.filter(r => r.provenance === "MODEL_FIT").length, 12);
  assert.equal(records.filter(r => r.provenance === "CHART_PRIOR").length, 3);
  assert.equal(records.length, 15);
  assert.deepEqual(["chest","waist","hip"].map(name => records.find(r => r.name === name).value_mm), [953,794,963]);
  assert.deepEqual(await room.locator(".sd-table b").allTextContents(), ["+4.0", "+6.0"]);
  // The workbench tab covers this page, and Chrome may stop drawing a covered one.
  await page.bringToFront();
  await button("Raised").click();
  const second = await canvas.screenshot();
  await button("Original").click();
  assert.deepEqual(await room.locator(".sd-table b").allTextContents(), ["-1.3", "-1.4"]);
  assert.notDeepEqual(await canvas.screenshot(), second);
  await button("Second cut").click();
  assert.equal(await canvas.getAttribute("data-finish"), "Deep");
  assert.equal(await button("Raised").getAttribute("aria-pressed"), "true");
  assert.deepEqual(await room.locator("[data-fitted]").allTextContents(), tapes);
  assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  const pdf = await files.locator("a").first().getAttribute("href");
  await button("Gathered").click();
  assert.equal(await files.count(), 0);
  assert.equal(await instruction.count(), 0);
  assert.equal(await replay.count(), 0);
  assert.equal(await page.evaluate(url => fetch(url).then(() => true, () => false), pdf), false);
  await bench.goto("about:blank");
  await bench.goto(url);
  await bench.locator("#openRoundStatus").filter({ hasText: "expired" }).waitFor();
  assert.equal(await bench.locator("#draftOverview").isVisible(), false);
  await bench.locator("#openRound").setInputFiles(await zip.path());
  await bench.locator("#draftOverview:not([hidden])").waitFor();
  assert.deepEqual(await input("patternFile"), pattern);
  await button("Redraft for this form").click();
  await button("Reference").click();
  await button("Lightly eased").click();
  await button("Redraft for this form").click();
  await files.waitFor({ timeout: 35000 });
  assert.equal(await replay.count(), 0, "a different wearer must not inherit the recording");
  await button("Beyond garment").click();
  assert.equal(await files.count(), 0);
  // The old cut expires immediately. The scene reports both new girths on redraw.
  await room.locator('[data-fitted="bust"]').filter({ hasText: tapes[0] }).waitFor();
  assert.deepEqual(await room.locator("[data-fitted]").allTextContents(), tapes);
  assert.equal(await button("Redraft for this form").isEnabled(), true);
  assert.equal(await canvas.evaluate(el => el.isConnected), true);
  await button("Reset").click();
  await button("Load solved example").click();
  await replay.locator('canvas[data-frame="259"]').waitFor({timeout:35000});
  assert.deepEqual(await room.locator("[data-fitted]").allTextContents(), tapes);
  assert.equal(await button("Lightly eased").getAttribute("aria-pressed"), "true");
});

test("Sundress redraft page preserves first draft, prevents stale downloads, updates outlines/seams, and fits phone", async () => {
  const page = await browser.newPage({
    viewport: { width: 1180, height: 860 },
    reducedMotion: "reduce",
    userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0",
  });
  try {
    await page.goto(new URL("/wardrobe/sundress/redraft/", site).href, { waitUntil: "domcontentloaded" });
    await page.locator('[data-download="second-pdf"]').waitFor({ timeout: 25000 });

    // Initial Close (93.5 / 77.0 cm): First draft NOT_CONVERGED, Second cut CONVERGED.
    assert.equal(await page.locator('[data-metric="first-status"]').getAttribute("data-status"), "NOT_CONVERGED");
    assert.equal(await page.locator('[data-metric="second-status"]').getAttribute("data-status"), "CONVERGED");
    assert.match(await page.locator('[data-metric="first-status"]').innerText(), /^not as asked$/i);
    assert.match(await page.locator('[data-metric="second-status"]').innerText(), /^room as asked$/i);
    assert.equal(await page.locator('[data-download="first-pdf"]').getAttribute("download"), "GARDEN_SUNDRESS_A4.pdf");
    assert.equal(await page.locator('[data-download="second-pdf"]').getAttribute("download"), "SUNDRESS_REDRAFT_A4.pdf");
    const initialFp = await page.locator('[data-download="second-pdf"]').getAttribute("data-fingerprint");
    assert.equal(await page.locator('[data-download="second-zip"]').count(), 1);

    // Switching to Reference immediately marks the previous second cut STALE and locks/removes stale second downloads!
    await page.locator('button[data-wearer="reference"]').click();
    await page.locator('[data-download-locked="true"]').waitFor({ timeout: 5000 });
    assert.equal(await page.locator('[data-download="second-pdf"]').count(), 0, "stale second PDF link must be unavailable");
    assert.equal(await page.locator('[data-download="second-zip"]').count(), 0);
    assert.equal(await page.locator('[data-download="first-pdf"]').count(), 1, "preserved first draft remains available");

    // Redraft on Reference (unchanged request -> 0.00 mm shift, matching outlines).
    await page.getByRole("button", { name: "Redraft the dress" }).click();
    await page.locator('[data-download="second-pdf"]').waitFor({ timeout: 25000 });
    assert.equal(await page.locator('[data-metric="max-panel-shift"]').innerText(), "0.00 mm");
    const refFp = await page.locator('[data-download="second-pdf"]').getAttribute("data-fingerprint");
    assert.notEqual(refFp, initialFp);

    // Increasing required bust ease immediately re-locks stale downloads, then redrafting changes export & seam length.
    const bustRange = page.getByRole("slider", { name: /Required bust ease/i });
    await bustRange.fill("70");
    await page.locator('[data-download-locked="true"]').waitFor({ timeout: 5000 });
    assert.equal(await page.locator('[data-download="second-pdf"]').count(), 0);
    await page.getByRole("button", { name: "Redraft the dress" }).click();
    await page.locator('[data-download="second-pdf"]').waitFor({ timeout: 25000 });
    const boostedFp = await page.locator('[data-download="second-pdf"]').getAttribute("data-fingerprint");
    assert.notEqual(boostedFp, refFp, "increasing bust ease must yield distinct second PDF");
    assert.equal(await page.locator('[data-metric="first-status"]').getAttribute("data-status"), "NOT_CONVERGED");
    assert.equal(await page.locator('[data-metric="second-status"]').getAttribute("data-status"), "CONVERGED");
    assert.match(await page.locator('tr[data-seam-row="bodice_side_R"]').innerText(), /\+1\.\d mm/);

    // Toggle pin checkbox removes/restores first-draft silhouette path.
    assert.equal(await page.locator(".sr-first-path").count(), 1);
    await page.getByLabel("Show the first cut behind it").uncheck();
    assert.equal(await page.locator(".sr-first-path").count(), 0);
    await page.getByLabel("Show the first cut behind it").check();
    assert.equal(await page.locator(".sr-first-path").count(), 1);

    // Desktop & mobile overflow + single aria-current check.
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.equal(await page.locator('header [aria-current="page"]').count(), 1);
    await page.setViewportSize({ width: 390, height: 844 });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  } finally {
    await page.close();
  }
});
