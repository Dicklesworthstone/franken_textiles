// Test the served static export, including real media and native specimen reports.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { gunzipSync, gzipSync } from "node:zlib";
import { after, before, test } from "node:test";
import { runInNewContext } from "node:vm";
import { createHash, webcrypto } from "node:crypto";
import ts from "typescript";
import { chromium } from "playwright-core";
import sharp from "sharp";

const site = process.env.FTX_STUDIO_URL || "http://127.0.0.1:3000";
let browser;
before(async () => {
  browser = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
    args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--disable-dev-shm-usage"] });
});
after(async () => { await browser?.close(); });
const opts = { userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0", viewport: { width: 1120, height: 820 } };

async function checkSewingFrame(page, garment) {
  const source = new URL(`../public/exhibits/${garment}.json`, import.meta.url);
  const { frames, phases } = JSON.parse(await readFile(source, "utf8"));
  const index = Number(await page.locator("#gv-frame").inputValue());
  assert.equal(frames[index], phases.fold + phases.zip, garment);
}

test("geometry lab refuses substituted garment bytes and recovers on reselection", async () => {
  const page = await browser.newPage(opts);
  try {
    const bytes = await readFile(new URL("../public/exhibits/trousers.bin", import.meta.url));
    bytes[0] ^= 1; // Same dimensions and plausible coordinates, different recording.
    await page.route("**/exhibits/trousers.bin*", route =>
      route.fulfill({ body: bytes, contentType: "application/octet-stream" }));
    await page.goto(site + "/experiments/geometry-video/");
    const metric = page.locator(".gv-metric strong").first();
    await metric.filter({ hasText: /mm/ }).waitFor();
    await page.getByRole("button", { name: /Toddler trousers/ }).click();
    await page.getByText(/Failed to load exhibit/).waitFor();
    assert.equal(await metric.innerText(), "—");
    assert.equal(await page.locator(".gv-viewport-3d canvas").count(), 0);
    await page.getByRole("button", { name: /Zouave bolero/ }).click();
    await metric.filter({ hasText: /mm/ }).waitFor();
    assert.equal(await page.getByText(/Failed to load exhibit/).count(), 0);
  } finally { await page.close(); }
});

test("wrinkle diagnostics distinguish the decoded cuffs from the unchanged input", async () => {
  const page = await browser.newPage(opts);
  try {
    await page.goto(site + "/experiments/geometry-video/");
    await page.getByText("No ripples from compression", { exact: true }).waitFor();
    await page.getByText("Add a ripple on purpose", { exact: true }).click();
    for (const side of [96, 128, 64, 96]) {
      await page.getByRole("button", { name: `${side}×${side}`, exact: true }).click();
      await page.getByText("Possible ripples from compression", { exact: true }).waitFor();
    }
    await page.getByText("Add a ripple on purpose", { exact: true }).click();
    await page.getByText("No ripples from compression", { exact: true }).waitFor();
    await page.getByRole("button", { name: /Toddler trousers/ }).click();
    const panel = page.getByRole("table", { name: /Per-panel frequency/ });
    const cuff = panel.getByRole("row").filter({ hasText: "cuff.L" });
    const input = await cuff.innerText();
    await page.getByRole("button", { name: "Decoded cloth", exact: true }).click();
    const decoded = await cuff.innerText();
    await page.locator("#gv-cutoff").press("Home");
    assert.notEqual(await cuff.innerText(), decoded);
    await page.getByRole("button", { name: "Preview input", exact: true }).click();
    assert.equal(await cuff.innerText(), input);
    await page.getByRole("button", { name: "Flat", exact: true }).click();
    assert.equal(await cuff.locator("td").nth(3).innerText(), "–");
    await page.getByRole("button", { name: "Sewing", exact: true }).click();
    await checkSewingFrame(page, "trousers");
  } finally { await page.close(); }
});

test("paused decoded cloth idles until the timeline, view or overlay changes", async () => {
  const page = await browser.newPage(opts);
  try {
    await page.addInitScript(() => {
      window.clothDraws = 0;
      window.clothCounts = [];
      const draw = WebGL2RenderingContext.prototype.drawElements;
      WebGL2RenderingContext.prototype.drawElements = function (...args) {
        if (this.canvas.closest?.(".gv-viewport-3d")) {
          window.clothDraws++;
          window.clothCounts.push(args[1]);
        }
        return draw.apply(this, args);
      };
    });
    await page.goto(site + "/experiments/geometry-video/");
    const nextDraw = async action => {
      const before = await page.evaluate(() => window.clothDraws);
      await action();
      await page.waitForFunction(n => window.clothDraws > n, before);
    };
    const button = name => page.getByRole("button", { name, exact: true }).click();
    await page.waitForFunction(() => window.clothDraws > 0);
    await nextDraw(() => button("Sewing"));
    await checkSewingFrame(page, "bolero");
    const atlas = page.locator('canvas[aria-label="Normalized Geometry Video position atlas"]');
    const frame = await page.locator("#gv-frame").inputValue();
    const originalCanvas = await page.locator(".gv-viewport-3d canvas").elementHandle();
    // The face, lining and cut-edge strip should be real draws on the
    // existing canvas. Returning to the received triangles keeps the data.
    const finish = page.getByRole("button", { name: "Fabric finish", exact: true });
    const metrics = page.locator(".gv-metrics");
    const expected = await metrics.innerText();
    const face = await page.evaluate(() => window.clothCounts.slice(-3));
    assert.equal(face.length, 3);
    assert.equal(face[0], face[1]);
    assert.ok(face[2] > 0 && face[2] < face[0]);
    await nextDraw(() => finish.click());
    assert.equal(await finish.getAttribute("aria-pressed"), "false");
    assert.equal(await page.evaluate(() => window.clothCounts.at(-1)), face[0]);
    await nextDraw(() => finish.click());
    assert.deepEqual(await page.evaluate(() => window.clothCounts.slice(-3)), face);
    assert.equal(await metrics.innerText(), expected);
    assert.equal(await page.locator("#gv-frame").inputValue(), frame);
    assert.equal(await atlas.getAttribute("width"), "384");
    await button("Try it here");
    const measured = page.locator(".gv-bench-box").getByText(/zeroed temporal/);
    await measured.waitFor();
    for (const side of [128, 64]) {
      await nextDraw(() => button(`${side}×${side}`));
      assert.equal(await measured.count(), 0);
      assert.equal(await atlas.getAttribute("width"), String(4 * side));
      assert.equal(await page.locator("#gv-frame").inputValue(), frame);
      assert.ok(await originalCanvas.evaluate(c => c.isConnected));
    }
    await nextDraw(() => button("Show the error"));
    assert.equal(await finish.getAttribute("aria-pressed"), "false");
    await nextDraw(() => button("Show the original"));
    await nextDraw(() => page.setViewportSize({ width: 800, height: 740 }));
    const canvas = page.locator(".gv-viewport-3d canvas");
    await canvas.hover();
    await nextDraw(() => page.mouse.wheel(0, -100));
    // Allow layout and OrbitControls damping to finish before sampling.
    await page.waitForTimeout(500);
    const extra = await page.evaluate(async () => {
      const start = window.clothDraws;
      for (let i = 0; i < 8; i++) await new Promise(requestAnimationFrame);
      return window.clothDraws - start;
    });
    assert.equal(extra, 0, "unchanged cloth drew again");
    await nextDraw(() => button("Play"));
    await button("Pause");
  } finally { await page.close(); }
});

test("the costume viewer opens dressed at either size and can replay the cut", async () => {
  const page = await browser.newPage({ ...opts, reducedMotion: "no-preference" });
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  page.on("console", m => {
    if (m.type() === "error" && /webgl|shader|framebuffer/i.test(m.text())) errors.push(m.text());
  });
  page.setDefaultTimeout(90000);
  try {
    await page.goto(site + "/wardrobe/outfits/dress-tunic/");
    const stage = page.locator(".ow-drape");
    const bar = stage.getByRole("slider", { name: "Sewing replay frame" });
    for (const age of ["Age 5", "Age 2"]) {
      await stage.getByRole("button", { name: age }).click();
      await stage.locator("canvas[data-frame]").waitFor();
      assert.ok((await stage.locator(".ow-drape-tag").innerText()).includes("Whole outfit · " + age));
      assert.equal(await bar.inputValue(), await bar.getAttribute("max"));
      for (const name of ["Detail", "Side", "Back", "Front"]) {
        const button = stage.getByRole("group", { name: "View", exact: true }).getByRole("button", { name });
        await button.click();
        assert.equal(await button.getAttribute("aria-pressed"), "true");
      }
      await stage.locator(".mk-steps button").first().click();
      assert.equal(await bar.inputValue(), "0");
      const feet = stage.getByRole("button", { name: "Footwear", exact: true });
      await feet.click();
      await page.waitForFunction(() => {
        const slider = document.querySelector(".ow-drape input[type=range]");
        return slider.value === slider.max;
      });
      assert.equal(await feet.getAttribute("aria-pressed"), "true");
      // A compiled stage with an empty postprocessing pass can still report
      // a frame number. Check both dark leather uppers against the lit floor.
      const { data, info } = await sharp(await stage.locator(".mk-canvas canvas").screenshot())
        .greyscale().raw().toBuffer({ resolveWithObject: true });
      for (const half of [0, 1]) {
        let dark = 0, lit = 0;
        for (let y = Math.floor(info.height / 2); y < info.height; ++y)
          for (let x = Math.floor(info.width * half / 2); x < Math.floor(info.width * (half + 1) / 2); ++x) {
            const level = data[y * info.width + x];
            if (level < 40) ++dark;
            if (level > 60) ++lit;
          }
        assert.ok(dark > info.width * info.height * .01, "no dark shoe on side " + half);
        assert.ok(lit > info.width * info.height * .01, "no lit surface on side " + half);
      }
      assert.deepEqual(errors, []);
      await stage.locator(".mk-steps button").first().click();
      assert.equal(await bar.inputValue(), "0");
      await feet.click();
      await page.waitForFunction(() => {
        const slider = document.querySelector(".ow-drape input[type=range]");
        return slider.value === slider.max;
      });
      await stage.locator(".mk-steps button").first().click();
      await stage.locator(".mk-steps button").last().click();
      assert.equal(await bar.inputValue(), await bar.getAttribute("max"));
      if (age === "Age 5") {
        // Looking at one garment must not hide the next size's complete look.
        await stage.getByRole("button", { name: "Parade tunic", exact: true }).click();
        assert.equal(await feet.count(), 0);
        assert.ok((await stage.locator(".ow-drape-tag").innerText()).includes("Parade tunic · Age 5"));
      }
    }
  } finally { await page.close(); }
});

test("an interrupted costume download releases the renderer before another size opens", async () => {
  const page = await browser.newPage(opts);
  try {
    const stage = page.locator(".ow-drape");
    let context;
    await page.route("**/exhibits/outfits/dress-tunic/child-5y/outfit/*.gz*", async route => {
      context = await stage.locator("canvas").evaluateHandle(canvas => canvas.getContext("webgl2"));
      await route.abort();
    });
    await page.goto(site + "/wardrobe/outfits/dress-tunic/");
    await stage.locator(".mk-failed").waitFor();
    await page.waitForFunction(gl => gl.isContextLost(), context, { timeout: 5000 });
    await stage.getByRole("button", { name: "Age 2" }).click();
    await stage.locator("canvas[data-frame]").waitFor();
    assert.match(await stage.locator(".ow-drape-tag").innerText(), /Age 2/);
  } finally { await page.close(); }
});

test("the lapped cut keeps its own simulation through pose changes and rewind", async () => {
  const page = await browser.newPage({ ...opts, reducedMotion: "reduce" });
  page.setDefaultTimeout(90000);
  try {
    await page.goto(site + "/wardrobe/outfits/prussian-tunic/");
    const stage = page.locator(".ow-drape");
    const choose = name => stage.getByRole("button", { name, exact: true }).click();
    const tag = stage.locator(".ow-drape-tag");
    const pattern = stage.getByRole("link", { name: "Study pattern (JSON)" });
    await stage.locator('canvas[data-pose="portrait"]').waitFor();
    assert.match(await tag.innerText(), /Whole outfit/);
    assert.equal(await pattern.count(), 0);
    for (const [age, size] of [["Age 5", "child-5y"], ["Age 2", "toddler-2y"]]) {
      await choose(age);
      await choose("Lapped cut");
      await stage.locator('canvas[data-pose="portrait"]').waitFor();
      assert.ok((await tag.innerText()).includes("Lapped cut · " + age));
      const path = await pattern.getAttribute("href");
      assert.ok(path.startsWith("/exhibits/outfits/prussian-tunic/" + size + "/lap-"));
      const report = stage.getByRole("link", { name: "Drape report (JSON)" });
      assert.equal(await report.getAttribute("href"), path.replace("-pattern.json", "-summary.json"));
      const frame = stage.locator("canvas[data-frame]");
      const last = await frame.getAttribute("data-frame");
      const crop = stage.getByRole("button", { name: "Photo crop", exact: true });
      await crop.click();
      assert.equal(await crop.getAttribute("aria-pressed"), "true");
      await choose("Recorded pose");
      await stage.locator('canvas[data-pose="recorded"]').waitFor();
      assert.equal(await crop.count(), 0);
      assert.equal(await frame.getAttribute("data-frame"), last);
      await choose("Portrait");
      await stage.locator('canvas[data-pose="portrait"]').waitFor();
      assert.equal(await stage.getByRole("button", { name: "Front", exact: true }).getAttribute("aria-pressed"), "true");
      await stage.locator(".mk-steps button").first().click();
      await stage.locator('canvas[data-pose="recorded"]').waitFor();
      assert.notEqual(await frame.getAttribute("data-frame"), last);
      assert.equal(await pattern.getAttribute("href"), path);
      await choose("Whole outfit");
      assert.equal(await pattern.count(), 0);
      await choose("Portrait");
    }
  } finally { await page.close(); }
});

test("the younger Viking opens with both layers and reports the rise for the selected recording", async () => {
  const page = await browser.newPage({ ...opts, viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(90000);
  try {
    await page.goto(site + "/wardrobe/outfits/viking/");
    const stage = page.locator(".ow-drape");
    await stage.getByRole("button", { name: "Age 2" }).click();
    await stage.locator("canvas[data-frame]").waitFor();
    assert.match(await stage.locator(".ow-drape-tag").innerText(), /Whole outfit · Age 2/);
    // The pose explanation shares this style. Only the simulation warning
    // reports the rise and changes when a different garment is selected.
    const note = stage.locator('.ow-rise[role="status"]');
    assert.match(await note.innerText(), /29 mm with arms at 35°/);
    const summary = await page.request.get(new URL(await note.locator("a").getAttribute("href"), site).href);
    const report = await summary.json();
    assert.deepEqual(report.gating, []);
    assert.equal(report.settled, true);
    assert.ok(report.flags.some(flag => flag.includes("29 mm with arms at 35°")));
    assert.deepEqual([...new Set(report.scope.simulated_instances.map(id => id.split("::")[0]))], ["undertunic", "tunic"]);
    const hat = stage.getByRole("button", { name: "Headwear", exact: true });
    await stage.locator(".mk-steps button").first().click();
    const slider = stage.getByRole("slider", { name: "Sewing replay frame" });
    assert.equal(await slider.inputValue(), "0");
    await hat.click();
    await page.waitForFunction(() => { const bar = document.querySelector(".ow-drape input[type=range]"); return bar.value === bar.max; });
    assert.equal(await hat.getAttribute("aria-pressed"), "true");
    const views = stage.locator(".ow-drape-controls").getByRole("group", { name: "View", exact: true });
    assert.ok(await views.evaluate(el => el.scrollWidth <= el.clientWidth));
    await stage.getByRole("button", { name: "Under-tunic", exact: true }).click();
    assert.equal(await hat.count(), 0);
    assert.equal(await views.getByRole("button", { name: "Front", exact: true }).getAttribute("aria-pressed"), "true");
    assert.match(await note.innerText(), /27 mm with arms at 35°/);
    await stage.getByRole("button", { name: "Tunic", exact: true }).click();
    assert.equal(await note.count(), 0);
  } finally { await page.close(); }
});

test("the turban Zouave keeps the hem warning and report with the jacket", async () => {
  const page = await browser.newPage({ ...opts, viewport: { width: 390, height: 844 } });
  try {
    await page.goto(site + "/wardrobe/outfits/zouave-turban/");
    const stage = page.locator(".ow-drape");
    const select = name => stage.getByRole("button", { name, exact: true }).click();
    await stage.locator("canvas[data-frame]").waitFor();
    assert.match(await stage.locator(".ow-drape-tag").innerText(), /shirt front, cuffs and accessories added at rest/);
    await select("Jacket");
    const note = stage.locator('.ow-rise[role="status"]');
    const message = "front hangs 16 mm higher than the back";
    assert.ok((await note.innerText()).includes(message));
    const url = new URL(await note.locator("a").getAttribute("href"), site);
    assert.match(url.pathname, /\/jacket\/drape-.*-summary\.json$/);
    const summary = await (await page.request.get(url.href)).json();
    assert.ok(summary.flags.some(flag => flag.includes(message)));
    await select("Undershirt");
    await stage.locator("canvas[data-frame]").waitFor();
    assert.match(await note.innerText(), /28 mm with arms at 35°/);
    assert.doesNotMatch(await note.innerText(), /front hangs/);
    assert.match(await note.locator("a").getAttribute("href"), /\/shirt\/drape-.*-summary\.json$/);
    await select("Back");
    assert.match(await stage.locator(".ow-drape-tag").innerText(), /Undershirt .*trim modelled/);
    await stage.locator(".mk-steps button").first().click();
    const replay = stage.getByRole("slider", { name: "Sewing replay frame" });
    assert.equal(await replay.inputValue(), "0");
    await select("Cuff");
    await page.waitForFunction(() => {
      const slider = document.querySelector(".ow-drape input[type=range]");
      return slider.value === slider.max;
    });
    await select("Trousers");
    assert.equal(await stage.getByRole("button", { name: "Cuff", exact: true }).count(), 0);
    assert.equal(await note.count(), 0);
    await select("Whole outfit");
    assert.ok(!(await stage.innerText()).includes(message));
  } finally { await page.close(); }
});

test("every construction study pairs a full-size cut with its three film chapters",async()=>{
  const page=await browser.newPage({...opts,reducedMotion:"reduce",viewport:{width:390,height:844}});
  try{
    await page.goto(site);
    // The opening offers five garments by name; the others are on the wardrobe and drape-room pages.
    const stage=page.locator("#construction"),picker=stage.getByRole("group",{name:"Choose a garment"});
    const names=await picker.getByRole("button").allTextContents();
    assert.deepEqual(names,["Sundress","Hussar jacket","Flared skirt","Bolero & trousers","Zouave bolero"]);
    assert.equal(await picker.getByRole("button",{name:"Sundress"}).getAttribute("aria-pressed"),"true");
    assert.equal(await stage.getByRole("button",{name:"Sewn article",exact:true}).getAttribute("aria-pressed"),"true");
    assert.equal(await stage.getByRole("link",{name:"Open this garment"}).getAttribute("href"),"/wardrobe/sundress/#sewn");
    await picker.getByRole("button",{name:"Zouave bolero"}).click();
    assert.equal(await stage.getByRole("link",{name:"Turn it in 3D"}).getAttribute("href"),"/fittings/bolero-full-hand-replay");
    assert.equal(await stage.getByRole("link",{name:"Edit the draft"}).getAttribute("href"),"/workbench/?sample=full-hand-bolero");
    assert.equal(await stage.getByRole("link",{name:"Pattern (PDF)"}).getAttribute("href"),"/fittings/bolero-full-hand-A4.pdf");
    const choices=[["Sundress","sundress"],["Hussar jacket","blue"],["Flared skirt","flare"],["Bolero & trousers","ensemble"],["Zouave bolero","bolero-full-hand"]];
    for(const [name,garment] of choices){
      await picker.getByRole("button",{name,exact:true}).click();
      const motion=stage.locator(`[data-garment="${garment}"]`);
      for(const chapter of ["Flat pattern","Match the edges","Sewn article"]){
        await motion.getByRole("button",{name:chapter,exact:true}).click();
        await motion.locator(".construction-still").evaluate(img=>img.decode());
        assert.equal(await motion.locator("video").evaluate(v=>v.paused),true);
      }
      await motion.getByRole("button",{name:"Play construction film"}).click();
      await page.waitForFunction(()=>document.querySelector("#construction video")?.currentTime>0.05);
      assert.equal(await motion.locator("video").evaluate(v=>Math.round(v.duration*16)),96);
      for(const url of await stage.locator("a[download]").evaluateAll(links=>links.map(l=>l.href))){
        const pdf=await page.request.get(url);
        assert.equal((await pdf.body()).subarray(0,5).toString(),"%PDF-");
      }
    }
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  }finally{await page.close();}
});

test("the skirt atelier displays the selected native trajectory and its matching cut", async () => {
  const page=await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    await page.goto(new URL("/studies/skirt/?cut=column&waist=800",site).href,{waitUntil:"domcontentloaded"});
    await page.locator('canvas[data-run="column-800"]').waitFor();
    assert.ok(await page.getByRole("button",{name:"Flared",exact:true}).isEnabled());
    const data=await (await page.request.get(new URL("/atelier/study.json",site).href)).json();
    for(const cut of ["column","flare"]){
      await page.getByRole("button",{name:"68 centimetre form waist"}).click();
      await page.getByRole("button",{name:cut==="column"?"Column":"Flared",exact:true}).click();
      for(const [key,run] of Object.entries(data.runs).filter(([k])=>k.startsWith(cut+"-"))){
        await page.getByRole("button",{name:run.waist/10+" centimetre form waist"}).click();
        await page.locator('canvas[data-run="'+key+'"]').waitFor();
        await page.locator(".sa-intro").getByRole("button",{name:"Flat pattern"}).click();
        await page.locator('canvas[data-run="'+key+'"][data-native-frame="0"]').waitFor();
        await page.getByRole("button",{name:"Join gores"}).click();
        await page.locator('canvas[data-run="'+key+'"][data-native-frame="87"]').waitFor();
        await page.getByRole("button",{name:"Sewn skirt"}).click();
        const mm=Object.values(run.hemHeights);
        assert.equal(await page.locator(".sa-reading strong").nth(1).innerText(),(Math.max(...mm)-Math.min(...mm)).toFixed(1)+" mm");
        const pattern=await page.locator(".sa-pdf").getAttribute("href");
        assert.equal(pattern,"/atelier/"+run.patternStem+".pdf");
        const pdf=await page.request.get(new URL(pattern,site).href);
        assert.equal(pdf.status(),200);
        assert.equal((await pdf.body()).subarray(0,5).toString(),"%PDF-");
        assert.match(await page.locator(".sa-section").innerText(),/Centre-front gap/);
      }
    }
    await page.getByRole("button",{name:"Compare hems"}).click();
    await page.locator('canvas[data-surface="Hems"]').waitFor();
    await page.getByRole("button",{name:"Strain",exact:true}).click();
    await page.locator('canvas[data-surface="Strain"][data-step="100"]').waitFor();
    await page.getByRole("button",{name:"Replay drape"}).click();
    await page.waitForFunction(()=>Number(document.querySelector(".sa-canvas canvas").dataset.step)<95);
    await page.setViewportSize({width:375,height:812});
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  } finally {await page.close();}
});

test("the drape room pairs each body and pose with its native cloth and endpoint loads", async () => {
  const page=await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    await page.goto(new URL("/sections/studies/",site).href);
    const reports=await (await page.request.get(new URL("/exhibits/poses/runs.json",site).href)).json();
    for(const chest of [48,52,54])for(const angle of [35,75,90]){
      const id=chest*10+"-"+angle,run=reports.cases[id];
      await page.getByRole("button",{name:chest+" centimetre chest"}).click();
      await page.getByRole("button",{name:angle+" degree arm pose"}).click();
      await page.locator('canvas[data-run="'+id+'"]').waitFor({timeout:30000});
      assert.equal(await page.locator(".dr-readings strong").nth(1).textContent(),run.chestClearance.toFixed(1)+" mm");
      assert.equal(await page.locator(".dr-method summary span").textContent(),
        !run.settled?"Cloth still moving":run.flags.length?"Review solver flags":"Settled");
      const method=page.locator(".dr-method");
      const tapes=await method.locator('a[download][href*="/chest-"]').getAttribute("href");
      assert.equal(tapes,`/exhibits/poses/chest-${chest*10}.json`);
      if(angle===35){
        const input=await (await page.request.get(new URL(tapes,site).href)).json();
        assert.equal(input.records.find(r=>r.name==="chest").value_mm,chest*10);
        assert.equal(input.records.find(r=>r.name==="hand_pass").value_mm,145);
      }
      const command=await method.locator("pre").textContent();
      assert.ok(command.includes(`--measurements chest-${chest*10}.json --fit fit-spec.json`));
      assert.ok(command.includes(`--arm-deg ${angle} `) && command.includes(`ftx viewer bolero-${id} --check-contact`));
      assert.ok((await method.textContent()).includes(run.sourcePc2Sha256));
      await page.getByRole("button",{name:"Contact",exact:true}).click();
      await page.locator(`canvas[data-mode="contact"][data-frame="${run.sourceFrames-1}"]`).waitFor();
      assert.equal(await page.locator(".dr-readings strong").last().textContent(),run.peakBodyForceN.toFixed(2)+" N");
    }
    await page.getByRole("button",{name:"52 centimetre chest"}).click();
    await page.getByRole("button",{name:"35 degree arm pose"}).click();
    await page.locator('canvas[data-run="520-35"]').waitFor();
    await page.getByRole("button",{name:"Lay the five cut pieces flat"}).click();
    await page.locator('canvas[data-mode="construction"][data-frame="0"]').waitFor();
    const timeline=page.getByRole("slider",{name:"Sewing replay frame"});
    // The wrapped panels are a two-row cutting table. The view must hold
    // with the recording until the first welded sample, even on a wide stage.
    const framing = await page.addStyleTag({content: `
      .dr-stage { width: 540px; height: 360px; min-height: 0; flex: none; background: white; border-radius: 0 }
      .dr-stage-head, .dr-stage-foot, .dr-flat, .dr-canvas > :not(canvas) { visibility: hidden }
    `});
    const canvas = page.locator(".dr-stage canvas");
    await timeline.fill("69");
    await page.locator('canvas[data-frame="69"][data-native-frame="69"]').waitFor();
    const wrapped = await canvas.screenshot();
    await timeline.fill("86");
    await page.locator('canvas[data-frame="86"][data-native-frame="69"]').waitFor();
    const held = await canvas.screenshot();
    const {data,info} = await sharp(held).greyscale().raw().toBuffer({resolveWithObject:true});
    // Inset past the rounded stage corners and fractional CSS pixel border.
    const row = y => data.subarray(y*info.width + 12, (y+1)*info.width - 12);
    assert.ok(row(Math.floor(info.height/2)).some(v => v < 180), "missing wrapped panels");
    for (const y of [10,info.height-11]) {
      assert.ok(row(y).every(v => v > 245), "cutting table clipped at the top or bottom");
    }
    // Chromium can dither an unchanged backdrop by one 8-bit level.
    const reference = await sharp(wrapped).greyscale().raw().toBuffer();
    assert.equal(data.length,reference.length);
    assert.ok(data.every((v,i) => Math.abs(v-reference[i]) <= 1), "camera moved while the panels were held");
    await framing.evaluate(node => node.remove());
    await timeline.fill("87");
    await page.locator('canvas[data-frame="87"][data-native-frame="87"]').waitFor();
    await timeline.fill("88");
    await page.locator('canvas[data-frame="88"][data-native-frame="88"]').waitFor();
    await timeline.press("Home");
    await page.getByRole("button",{name:"Play sewing replay"}).click();
    await page.waitForFunction(()=>Number(document.querySelector(".dr-stage canvas")?.dataset.frame)>2);
    await page.getByRole("button",{name:"Pause sewing replay"}).click();
    await page.setViewportSize({width:390,height:844});
    await page.getByRole("button",{name:"52 centimetre chest"}).click();
    await page.getByRole("button",{name:"35 degree arm pose"}).click();
    await page.getByRole("button",{name:"Coupled outfit"}).click();
    await page.locator('canvas[data-run="520-35"][data-coupled="true"][data-native-frame="135"]').waitFor();
    assert.equal(await page.locator(".dr-readings strong").nth(1).textContent(),"-2.2 mm");
    await page.getByRole("slider",{name:"Sewing replay frame"}).press("Home");
    await page.locator('canvas[data-coupled="true"][data-native-frame="0"]').waitFor();
    assert.ok(await page.locator(".dr-settings a[download]").count()===2);
    assert.equal(await page.locator('.dr-method a[href*="/chest-"]').count(),0);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
  } finally {await page.close();}
});

test("the photo workbench detects the demo sheet, measures the marks and clears the demo on upload", async () => {
  const page=await browser.newPage({...opts,viewport:{width:390,height:844}});
  try {
    await page.goto(new URL("/workbench/photo.html",site).href);
    await page.locator("#values tr").first().waitFor({timeout:60000});
    const cells=await page.locator("#values tr").first().locator("td").allTextContents();
    assert.equal(cells[0],"chalk_span");
    assert.ok(Math.abs(Number(cells[1])-200)<.5);
    assert.ok(Number(cells[2])>0);
    assert.equal(await page.locator("#image").evaluate(canvas=>canvas.width),1200);
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),true);
    const source=await page.request.get(new URL("/workbench/atelier-assets/photo-example-sleeve.jpg",site).href);
    await page.locator("#photo").setInputFiles({name:"own-sleeve.jpg",mimeType:"image/jpeg",buffer:await source.body()});
    assert.ok(await page.locator("#result").isHidden());
    assert.equal(await page.locator("#points").inputValue(),"{}");
    await page.locator("#analyze").click();
    await page.locator("#preview").waitFor();
    assert.equal(await page.locator("#points").inputValue(),"{}");
  } finally { await page.close(); }
});

test("each gallery garment has a downloadable full-size sewing PDF", async () => {
  const page=await browser.newPage(opts);
  try {
    for (const [route,expected] of [
      ["/sections/wardrobe/",["/sundress/pattern-A4.pdf","/patterns/hussar-blue.pdf","/patterns/hussar-yellow.pdf"]],
      ["/sections/studies/",["/patterns/bolero.pdf","/patterns/trousers.pdf"]],
      ["/sections/tracing/",["/patterns/bolero.pdf"]],
    ]) {
      await page.goto(new URL(route,site).href);
      for(const path of expected) {
        assert.ok(await page.locator('a[download][href="'+path+'"]').first().isVisible());
        const pdf=await page.request.get(new URL(path,site).href);
        assert.equal(pdf.status(),200);
        assert.equal((await pdf.body()).subarray(0,5).toString(),"%PDF-");
      }
    }
    await page.goto(new URL("/sections/films/",site).href);
    // The room opens on the garden sundress.
    assert.ok(await page.locator('.screening a[href="/sundress/pattern-A4.pdf"]').isVisible());
    await page.getByRole("button",{name:/cuffs clear of the hand/}).click();
    assert.ok(await page.locator('.screening a[href="/fittings/bolero-full-hand-A4.pdf"]').isVisible());
    await page.getByRole("button",{name:/Lightly eased sundress/}).click();
    assert.ok(await page.locator('.screening a[href="/exhibits/sundress/light-A4.pdf"]').isVisible());
    await page.getByRole("button",{name:/The hussar’s cabinet/}).click();
    assert.ok(await page.locator('.screening a[href="/patterns/hussar-yellow.pdf"]').isVisible());
    await page.getByRole("button",{name:/Anatomy of a seam/}).click();
    assert.ok(await page.locator('.screening a[href="/patterns/bolero.pdf"]').isVisible());
  } finally {await page.close();}
});

test("the full-hand bolero links to the matching editable draft and keeps strain at the endpoint", async () => {
  const page = await browser.newPage({ ...opts, reducedMotion: "reduce" });
  const walkthrough = new URL("/how-it-works/#full-hand-bolero", site).href;
  try {
    await page.goto(walkthrough);
    await page.getByRole("link", { name: "Replay the cut in 3D" }).click();
    await page.locator("#stage canvas").waitFor();
    assert.match(await page.locator("#phase").innerText(), /Flat pattern/);
    const strain = page.getByRole("radio", { name: "strain at the end" });
    const seams = page.getByRole("radio", { name: "seam colours" });
    const frame = page.getByRole("slider", { name: "frame" });
    await strain.check();
    assert.match(await page.locator("#phase").innerText(), /Draped/);
    assert.equal(await frame.inputValue(), await frame.getAttribute("max"));
    assert.equal(await page.locator("#play").innerText(), "Play");
    await frame.press("Home");
    assert.ok(await seams.isChecked());
    await strain.check();
    await page.locator("#play").click();
    assert.ok(await seams.isChecked());

    await page.goto(walkthrough);
    await page.evaluate(() => {
      localStorage.setItem("fab-wb-program", JSON.stringify("fez"));
      localStorage.setItem("fab-wb-stature", JSON.stringify("116"));
      localStorage.setItem("fab-wb-bodyMode", JSON.stringify("tape"));
    });
    await page.getByRole("link", { name: "Open this draft in Pattern Workbench" }).click();
    await page.locator("#draftOverview").waitFor({ timeout: 60000 });
    assert.equal(await page.locator("#resStatus").innerText(), "CONVERGED");
    assert.equal(await page.locator("#stature").inputValue(), "92");
    assert.equal(await page.locator("#drapeHands").inputValue(), "full");
    assert.ok(await page.locator("#splitTimeSteps").isChecked());
    assert.deepEqual(JSON.parse(await page.locator("#drapeThumbPose").inputValue()), {
      left_rotation_vector_rad: [0.11641167, -0.010614, -0.12960467],
      right_rotation_vector_rad: [0.11641167, 0.010614, 0.12960467],
    });
    const sleeve = page.getByRole("row", { name: /Sleeve length over arm length/ });
    const cuff = page.getByRole("row", { name: /Sleeve hem passes the hand/ });
    assert.equal(await sleeve.locator('td[data-column="Finished"]').innerText(), "355");
    assert.equal(await cuff.locator('td[data-column="Finished"]').innerText(), "201.7");
    assert.ok(await page.locator("#draftPdf").isVisible());
    assert.deepEqual(await page.evaluate(() => ["program", "stature", "bodyMode"]
      .map(key => JSON.parse(localStorage.getItem("fab-wb-" + key)))), ["fez", "116", "tape"]);
  } finally { await page.close(); }
});

const annyModel = process.env.FTX_TEST_ANNY_MODEL;
test("the full-hand preset sews and drapes on the pinned Anny model", {
  skip: annyModel ? false : "requires FTX_TEST_ANNY_MODEL",
  timeout: 480000,
}, async () => {
  const page = await browser.newPage({ ...opts, reducedMotion: "reduce" });
  try {
    await page.goto(new URL("/workbench/?sample=full-hand-bolero", site).href);
    await page.locator("#draftOverview").waitFor({ timeout: 60000 });
    await page.getByText("Use a fitted body (optional)", { exact: true }).click();
    await page.locator("#bodyFile").setInputFiles(annyModel);
    await page.locator("#foldGo:enabled").waitFor({ timeout: 120000 });
    await page.locator("#foldGo").click();
    await page.locator('a[download="sim_report.json"], #errorBox:not(.hidden)').first().waitFor({ timeout: 360000 });
    assert.ok(await page.locator("#errorBox").isHidden(), await page.locator("#errorText").innerText());
    const report = await page.locator('a[download="sim_report.json"]').evaluate(async link => (await fetch(link.href)).json());
    assert.equal(report.hand_collider, "full");
    assert.deepEqual(report.body.thumb_pose, JSON.parse(await page.locator("#drapeThumbPose").inputValue()));
    assert.ok(report.body.authored_hand_surface_pairs_tested > 0);
    assert.equal(report.self_contact.audit, "passed");
    assert.equal(report.settled, true);
    assert.deepEqual(report.gating, []);
    // The 36 scheduled gravity steps, then the solver's settling tail of three quiet ones.
    assert.deepEqual(report.frames, { sew: 12, drape: 39 });
    assert.equal(report.animation.frames - report.animation.first_physical_frame, 52);
    const fold = page.frameLocator("#foldView");
    await fold.getByRole("radio", { name: "strain at the end" }).check();
    assert.match(await fold.locator("#phase").innerText(), /Draped/);
  } finally { await page.close(); }
});

test("visible preview plays, preserves a deliberate pause, and leaves the screen quiet", async () => {
  const p = await browser.newPage({ ...opts, reducedMotion:"no-preference" });
  try {
    // The materials page shows two preview films side by side, above a long run of cards.
    await p.goto(new URL("/sections/materials/",site).href);
    await p.locator(".material-cover").first().scrollIntoViewIfNeeded();
    await p.waitForFunction(()=>document.querySelector(".material-cover video")?.currentTime>.1);
    await p.getByRole("button",{name:"Pause The torsion rig preview"}).click();
    await p.locator(".ft-foot").scrollIntoViewIfNeeded();
    await p.locator(".material-cover").first().scrollIntoViewIfNeeded();
    assert.equal(await p.evaluate(()=>document.querySelector(".material-cover video").paused),true);
    await p.getByRole("button",{name:"Play The torsion rig preview"}).click();
    await p.waitForFunction(()=>document.querySelector(".material-cover video")?.paused===false);
    // the film beside it plays on its own while it is on screen
    await p.waitForFunction(()=>Array.from(document.querySelectorAll(".material-cover video")).slice(1).some(v=>v.currentTime>.1));
    await p.locator(".ft-foot").scrollIntoViewIfNeeded();
    await p.waitForFunction(()=>Array.from(document.querySelectorAll(".material-cover video")).every(v=>v.paused));
  } finally { await p.close(); }
});

test("reduced motion leaves the film paused until requested", async () => {
  const p=await browser.newPage({...opts,reducedMotion:"reduce",viewport:{width:390,height:844}});
  try {
    await p.goto(new URL("/sections/materials/",site).href);await p.getByRole("button",{name:"Play The torsion rig preview"}).waitFor();
    const film=p.locator(".material-cover video").first();
    assert.equal(await film.evaluate(v=>v.paused && v.getAttribute("src")===null),true);
    await p.getByRole("button",{name:"Play The torsion rig preview"}).click();
    await p.waitForFunction(()=>document.querySelector(".material-cover video")?.currentTime>.1);
    assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth),390);
  } finally {await p.close();}
});

test("native Play on the skirt film survives scrolling away under reduced motion", async () => {
  const page=await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    await page.goto(new URL("/studies/skirt/#skirt-film",site).href,{waitUntil:"domcontentloaded"});
    const film=page.locator("#skirt-film video");
    await film.scrollIntoViewIfNeeded();
    await page.locator("#skirt-film video[src]").waitFor();
    assert.ok(await film.evaluate(video=>video.controls && video.paused));
    // The play event comes from the video element, as it does with the browser's controls.
    await film.evaluate(video=>video.play());
    await page.evaluate(()=>window.scrollTo({top:0,behavior:"instant"}));
    await page.waitForFunction(()=>document.querySelector("#skirt-film video")?.paused);
    const at=await film.evaluate(video=>video.currentTime);
    await film.scrollIntoViewIfNeeded();
    await page.waitForFunction(time=>{
      const video=document.querySelector("#skirt-film video");
      return video && !video.paused && video.currentTime>time+.1;
    },at,{timeout:5000});
    await film.evaluate(video=>new Promise(resolve=>{
      video.addEventListener("pause",resolve,{once:true});
      video.pause();
    }));
    await page.evaluate(()=>window.scrollTo({top:0,behavior:"instant"}));
    await film.scrollIntoViewIfNeeded();
    await page.waitForTimeout(250);
    assert.ok(await film.evaluate(video=>video.paused));
  } finally {await page.close();}
});

test("a failed 4K film request resumes in 1080p", async () => {
  const page=await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    await page.addInitScript(() => {
      navigator.mediaCapabilities.decodingInfo=async()=>({supported:true,smooth:true,powerEfficient:true});
    });
    let attempted=false;
    await page.route(url=>url.pathname==="/media/bolero.mp4", route=>{
      attempted=true;
      return route.abort();
    });
    await page.goto(new URL("/?film=bolero",site).href,{waitUntil:"domcontentloaded"});
    await page.waitForFunction(()=>{
      const video=document.querySelector("dialog[open] video");
      return video?.videoWidth===1920 && video.currentTime>.1 && !video.paused;
    },null,{timeout:30000});
    assert.ok(attempted);
    const source=await page.locator("dialog[open] video").evaluate(video=>video.currentSrc);
    assert.equal(new URL(source).pathname,"/media/bolero-1080.mp4");
  } finally {await page.close();}
});

test("a stuttering 4K film keeps its playhead in 1080p", async () => {
  const page=await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    await page.addInitScript(() => {
      navigator.mediaCapabilities.decodingInfo=async()=>({supported:true,smooth:true,powerEfficient:true});
      HTMLVideoElement.prototype.getVideoPlaybackQuality=()=>({totalVideoFrames:0,droppedVideoFrames:0});
    });
    await page.goto(new URL("/?film=bolero",site).href,{waitUntil:"domcontentloaded"});
    await page.waitForFunction(()=>{
      const video=document.querySelector("dialog[open] video");
      return video?.videoWidth===3840 && video.currentTime>1;
    });
    const film=page.locator("dialog[open] video");
    // One window with 70 of 180 frames dropped: a busy page can do that to a device that plays 4K60 well.
    await film.evaluate(video=>{
      video.addEventListener("playing",()=>{
        if (video.videoWidth===1920 && video.dataset.resumedAt===undefined) video.dataset.resumedAt=String(video.currentTime);
      });
      window.__filmQuality={totalVideoFrames:180,droppedVideoFrames:70};
      video.getVideoPlaybackQuality=()=>window.__filmQuality;
      video.dispatchEvent(new Event("timeupdate"));
    });
    await page.waitForTimeout(600);
    assert.deepEqual(await film.evaluate(video=>[video.videoWidth,new URL(video.currentSrc).pathname]),[3840,"/media/bolero.mp4"]);
    // A second such window in a row is a device that cannot keep up.
    const at=await film.evaluate(video=>{
      window.__filmQuality={totalVideoFrames:360,droppedVideoFrames:140};
      video.dispatchEvent(new Event("timeupdate"));
      return video.currentTime;
    });
    await page.waitForFunction(time=>{
      const video=document.querySelector("dialog[open] video");
      return video?.videoWidth===1920 && !video.paused && video.dataset.resumedAt && video.currentTime>time+.1;
    },at,{timeout:10000});
    const resumedAt=Number(await film.getAttribute("data-resumed-at"));
    assert.ok(Math.abs(resumedAt-at)<.3, `Expected to resume near ${at}s, began at ${resumedAt}s`);
  } finally {await page.close();}
});

test("strip controls and readouts agree with the exported Rust states", async () => {
  const p=await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    await p.goto(new URL("/experiments/strip/",site).href);
    await p.getByRole("button",{name:"4% pull"}).click();
    const rows=await p.locator("tbody tr td:first-of-type").allTextContents();
    const expected=await p.evaluate(async()=>{
      const samples=await (await fetch("/materials/strip.json")).json();
      return samples.map(({report})=>report.states.find(s=>s.extension_fraction===.04).force_n.toFixed(3)+" N");
    });
    assert.deepEqual(rows,expected);
    await p.locator(".rig-scene canvas[data-step='4']").waitFor();
    assert.deepEqual(await p.locator(".rig-measured strong").allTextContents(),["0.12 N","-0.01 N","0.04 N"]);
    await p.getByRole("button",{name:"Weft",exact:true}).click();
    await p.locator('canvas[data-specimen="Weft"]').waitFor();
    await p.goto(new URL("/experiments/cylinder/",site).href);
    await p.getByRole("button",{name:"Compressed",exact:true}).click();
    assert.deepEqual(await p.locator(".rig-refinement b").allTextContents(),["-0.63 N","-0.97 N"]);
    await p.getByText("Solver notes and residuals",{exact:true}).click();
    assert.ok(await p.getByText("48 × 12 mesh: the solve did not converge.",{exact:true}).isVisible());
    await p.getByRole("button",{name:"Mid-section",exact:true}).click();
    assert.equal(await p.getByRole("button",{name:"Mid-section",exact:true}).getAttribute("aria-pressed"),"true");
  } finally {await p.close();}
});

test("sundress ease uses the fitted Anny tapes and preserves the fixed cut", async () => {
  const p=await browser.newPage({...opts,reducedMotion:"reduce",viewport:{width:390,height:844}});
  try {
    await p.goto(new URL("/wardrobe/sundress/",site).href);
    await p.locator(".sd-scene canvas[data-ready]").waitFor();
    const [cases,body]=await p.evaluate(()=>Promise.all(["/sundress/fit-comparison.json","/fitted-bodies/sundress.json"].map(async url=>(await fetch(url)).json())));
    const reference=body.samples.find(sample=>sample.name==="reference");
    for(const item of cases.runs) {
      await p.getByRole("button",{name:item.form,exact:true}).click();
      for(const point of item.points){
        let tape=reference.outcomes[point.id];
        for(const target of item.points){
          const sample=body.samples.find(s=>s.name===target.id+"High");
          const t=(target.body_mm/10-reference.targets[target.id])/(sample.targets[target.id]-reference.targets[target.id]);
          tape+=t*(sample.outcomes[point.id]-reference.outcomes[point.id]);
        }
        const row=p.locator(".sd-table>div").filter({hasText:point.id});
        await p.waitForFunction(({id,v})=>document.querySelector('[data-fitted="'+id+'"]').textContent===v,{id:point.id,v:tape.toFixed(1)});
        assert.equal(Number(await row.locator("span").first().textContent()),point.finished_mm/10);
        assert.equal(Number(await row.locator("b").textContent()),Number((point.finished_mm/10-tape).toFixed(1)));
      }
    }
    await p.getByRole("button",{name:"Reset",exact:true}).click();
    await p.getByRole("slider",{name:"Body mass target"}).press("End");
    const fittedWeight=body.samples.find(s=>s.name==="weightHigh").outcomes.weight.toFixed(1);
    await p.locator('[data-model-mass="'+fittedWeight+'"]').waitFor();
    assert.notEqual(Number(fittedWeight),body.domains.weight[1]);
    const stage=p.locator(".sd-scene canvas"),before=await stage.screenshot();
    await p.getByRole("button",{name:"Raised",exact:true}).click();
    assert.equal(await p.getByRole("button",{name:"Raised",exact:true}).getAttribute("aria-pressed"),"true");
    assert.notDeepEqual(await stage.screenshot(),before);
    assert.equal(await p.getByRole("link",{name:"Three native flat checks"}).getAttribute("href"),"/sundress/fit-comparison.json");
    // The solver's drape of the same pattern replays the packaged frames: the settled endpoint first, the flat cut at frame zero.
    // The stage opens on the measured cotton shirting.
    const sewn=p.locator(".sd-making canvas[data-ready]"),summary=await (await p.request.get(new URL("/exhibits/sundress/dress-shirting-summary.json",site).href)).json();
    await sewn.waitFor();
    // The band can shorten while each skirt stays held at the waist.
    assert.equal(summary.settled,true);
    assert.deepEqual(summary.gating,[]);
    for(const side of ["skirt_front","skirt_back"])assert.ok(summary.flags.some(flag=>flag.startsWith(side)&&flag.includes("did not slide")));
    const endpoint=await sewn.getAttribute("data-frame");
    assert.equal(Number(endpoint),Object.values(summary.phases).reduce((a,b)=>a+b)-1);
    await p.getByRole("slider",{name:"Sewing replay frame"}).fill("0");
    await p.waitForFunction(()=>document.querySelector(".sd-making canvas").dataset.frame==="0");
    // The flat pattern is shown under the stage, one outline per cut piece, and the four stages are named.
    assert.equal(await p.locator(".sd-making .mk-pattern path").count(),summary.instances.length);
    assert.deepEqual(await p.locator(".sd-making .mk-steps button").allTextContents(),["1Cut flat","2Shape the panels","3Seams sewn","4Hung under gravity"]);
    assert.equal(await p.locator(".sd-making .mk-steps .is-now").textContent(),"1Cut flat");
    const cutSelector=p.getByRole("group",{name:"Skirt waist cut"});
    const sections=[];
    for(const [id,title] of [["light","Lightly eased waist"],["dress","Gathered waist"]]){
      await cutSelector.getByRole("button",{name:new RegExp(title)}).click();
      const base=new URL("/exhibits/sundress/"+id+"-shirting",site).href;
      const native=await (await p.request.get(base+"-summary.json")).json();
      await sewn.waitFor(); await p.locator(".sd-making .mk-steps button").nth(3).click();
      await p.waitForFunction(frame=>document.querySelector(".sd-making canvas")?.dataset.frame===String(frame),
        Object.values(native.phases).reduce((a,b)=>a+b)-1);
      assert.equal(await p.locator("#sewn h3").textContent(),title+" · cotton shirting");
      const section=await (await p.request.get(base+"-section.json")).json();
      assert.equal(native.settled,true);
      assert.deepEqual(native.gating,[]);
      for(const flag of native.flags){
        const reading=flag.startsWith("the body rides up ")
          ? `The front hem settled ${section.hemRiseMm.front} mm above its starting height, and the back hem settled ${section.hemRiseMm.back} mm above its starting height.`
          : flag;
        await p.locator(".sd-sewn .sd-flag",{hasText:reading}).waitFor();
      }
      sections.push(section); assert.ok((await p.locator(".sd-slice").textContent()).includes(section.frontGapMm+" mm"));
      const href=await p.getByRole("link",{name:"Full-size A4 pattern for this cut"}).getAttribute("href");
      const pdf=await p.request.get(new URL(href,site).href);
      assert.equal((await pdf.body()).subarray(0,5).toString(),"%PDF-");
    }
    assert.equal(sections[0].heightMm,sections[1].heightMm);
    assert.deepEqual(sections[0].body,sections[1].body);
    assert.ok(sections[0].frontGapMm<sections[1].frontGapMm);
    assert.notDeepEqual(sections[0].cloth,sections[1].cloth);
    // In each cut every other cloth replays its own drape, drawn in its own look, and opens settled once a cloth has
    // been picked; the first published drape of each cut stays as the solver default.
    const materialIds={"Lined wool":"wool-lined",Silk:"silk","Cotton shirting":"shirting","Polyester satin":"satin",Linen:"linen",Denim:"denim","Heavy cotton twill":"drill",Leather:"leather"};
    const cloths=p.getByRole("group",{name:"Cloth the dress was sewn in"});
    for(const [id,title] of [["dress","Gathered waist"],["light","Lightly eased waist"]]){
      await cutSelector.getByRole("button",{name:new RegExp(title)}).click();
      for(const button of await cloths.getByRole("button").all()){
        if(await button.isDisabled())continue;
        const name=await button.textContent();
        await button.click();
        const stem=name==="Solver default"?id:id+"-"+materialIds[name];
        const native=await (await p.request.get(new URL(`/exhibits/sundress/${stem}-summary.json`,site).href)).json();
        assert.equal(native.settled,true); assert.deepEqual(native.gating,[]);
        await p.waitForFunction(frame=>document.querySelector(".sd-making canvas[data-ready]")?.dataset.frame===String(frame),
          Object.values(native.phases).reduce((a,b)=>a+b)-1);
        assert.equal(await sewn.getAttribute("data-ready"),["Solver default","Cotton shirting"].includes(name)?"cotton":materialIds[name]);
        assert.equal(await p.locator("#sewn h3").textContent(),title+" · "+(name==="Solver default"?"solver default cloth":name.toLowerCase()));
        assert.ok((await p.locator(".sd-sewn-method").first().innerText()).includes((native.fabric.areal_kg_m2*1000).toLocaleString("en",{maximumSignificantDigits:4})+" g/m²"));
      }
    }
    assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth),390);
  } finally {await p.close();}
});

test("the sundress sits down and stands up in each recorded cloth, replayed from the solver's own steps",async()=>{
  const p=await browser.newPage({...opts,reducedMotion:"reduce",viewport:{width:390,height:844}});
  try{
    await p.goto(new URL("/wardrobe/sundress/#sitting",site).href);
    const at=(stem,frame)=>p.waitForFunction(([s,f])=>{const c=document.querySelector("#sitting canvas[data-ready]");return c?.dataset.ready===s&&c.dataset.frame===String(f);},[stem,frame],{timeout:120000});
    const names={Silk:"silk","Cotton shirting":"shirting","Polyester satin":"satin",Linen:"linen",Denim:"denim","Heavy cotton twill":"drill",Leather:"leather"};
    const cutButtons=p.getByRole("group",{name:"Skirt cut of the sitting dress"});
    const cloths=p.getByRole("group",{name:"Cloth the sitting dress is sewn in"});
    const cutIds={"Gathered waist":"dress","Lightly eased waist":"light"};
    let title;
    for(const cutButton of await cutButtons.getByRole("button").all()){
      title=await cutButton.textContent();
      const cut=cutIds[title];
      assert.ok(cut,title);
      await cutButton.click();
      const buttons=await cloths.getByRole("button").all();
      assert.ok(buttons.length>=1,cut);
      for(const button of buttons){
        const name=await button.textContent(), id=names[name], stem=`${cut}-${id}`;
        assert.ok(id,name);
        await button.click();
        const get=async path=>(await p.request.get(new URL(path,site).href)).json();
        const r=await get(`/exhibits/sundress/sit/${stem}.json`), drape=await get(`/exhibits/sundress/${stem}-summary.json`);
        // It starts from the published drape of this cut and cloth (its own solver output), carries that drape's
        // flags, and every later frame is a recorded step: the sit ends at 45° and the stand at 0°.
        assert.equal(r.schema,"ftx-sit-recording/1"); assert.equal(r.start.kind,"resumed"); assert.equal(r.start.drape,stem);
        assert.equal(r.start.pc2Sha256,drape.sourcePc2Sha256); assert.deepEqual(r.gating,drape.gating); assert.deepEqual(r.gating,[]);
        assert.equal(r.frames.length,r.counts.frames); assert.equal(r.fabric.id,id);
        const seated=r.walks[0].steps;
        assert.equal(r.frames[seated].sit,45); assert.equal(r.frames.at(-1).sit,0);
        // A visitor who prefers no motion, and every cloth or cut change, opens on the seated cloth.
        await at(stem,seated);
        assert.equal(await p.locator("#sit-title").textContent(),`Sitting down · ${title.toLowerCase()} · ${name.toLowerCase()}`);
        assert.ok((await p.locator("#sitting").innerText()).includes(`${r.walks[0].steps}`));
      }
    }
    // The cut picked here is the page's cut: the sewn stage above follows it.
    assert.equal(await p.getByRole("group",{name:"Skirt waist cut"}).getByRole("button",{name:new RegExp(title)}).getAttribute("aria-pressed"),"true");
    const last=Number(await p.getByRole("slider",{name:"Recorded step"}).getAttribute("max"));
    await p.getByRole("button",{name:"Stand up"}).click();
    await at(await p.locator("#sitting canvas[data-ready]").getAttribute("data-ready"),last);
    assert.match(await p.locator(".sd-sit-readout").textContent(),/^Standing again/);
    assert.equal(await p.evaluate(()=>document.documentElement.scrollWidth),390);
  } finally {await p.close();}
});

test("a sewist can compare two muslins privately and retrieve the instructions for the selected cut", async () => {
  const page = await browser.newPage({...opts, reducedMotion:"reduce", viewport:{width:390,height:844}});
  try {
    await page.goto(new URL("/wardrobe/sundress/?garment=eased#muslin", site).href);
    const trial = page.locator("#muslin"), notes = page.getByLabel("Form, cloth, measuring uncertainty and discrepancies");
    const slice = trial.getByRole("img", {name:/Both waist cuts/});
    assert.equal(await slice.locator("path").count(), 3);
    const position=trial.getByRole("combobox",{name:"Measure on the section"});
    for (const cut of ["dress","light"]) {
      const section=await (await page.request.get(new URL(`/exhibits/sundress/${cut}-section.json`,site).href)).json();
      for(const side of ["front","back"]){
        await position.selectOption(cut+"-"+side);
        const span=await slice.locator("[data-ruler]").evaluate(line=>[line.x1.baseVal.value,line.y1.baseVal.value,line.y2.baseVal.value]);
        assert.ok(Math.abs(span[0]-section.rulerMm.x)<0.001);
        assert.ok(Math.abs(span[1]-section.rulerMm[side].bodyY)<0.001);
        assert.ok(Math.abs(span[2]-section.rulerMm[side].clothY)<0.001);
        const gap=(span[2]-span[1])*(side==="front"?-1:1);
        assert.ok(Math.abs(gap-section[side+"GapMm"])<0.051);
      }
    }
    const save = trial.getByRole("button", {name:"Save worksheet"});
    const download = async () => {
      const pending = page.waitForEvent("download");
      await save.click();
      return readFile(await (await pending).path(), "utf8");
    };
    assert.match(await download(), /observed ____ mm/);
    const front = trial.getByRole("group", {name:"Centre front"});
    const [gathered, eased] = await front.getByRole("textbox").all();
    await gathered.fill("0"); await eased.fill("7,5");
    assert.equal(await position.inputValue(),"light-front");
    assert.match(await front.locator("output").innerText(), /predicted -31.9 mm · observed \+7.5 mm · residual \+39.4 mm/);
    await notes.fill("Synthetic browser check only.");
    const sheet = await download();
    assert.match(sheet, /predicted 83.9 mm, observed 0 mm, residual -83.9 mm/);
    assert.match(sheet, /predicted -31.9 mm, observed \+7.5 mm, residual \+39.4 mm/);
    assert.match(sheet, /Synthetic browser check only/);
    assert.match(sheet, /The front hem settled .* and the back hem settled/);
    assert.doesNotMatch(sheet, /set-in sleeve/);
    assert.match(sheet, /Native trajectory SHA-256 [a-f0-9]{64}/);
    const cloth = trial.getByRole("combobox", {name:"Worksheet cloth"});
    assert.deepEqual((await cloth.locator("option").evaluateAll(opts=>opts.map(o=>o.value))).sort(),["denim","shirting","unsourced"]);
    const back = trial.getByRole("group", {name:"Centre back"});
    for (const [id, change] of [["denim","+7.7"],["shirting","-33.2"]]) {
      await cloth.selectOption(id);
      assert.equal(await gathered.inputValue(),"");
      assert.equal(await notes.inputValue(),"");
      assert.ok((await back.locator("output").innerText()).includes(`predicted ${change} mm`));
      const [first,second] = await back.getByRole("textbox").all();
      await first.fill("6"); await second.fill("14");
      const record = await download();
      assert.ok(record.includes(`predicted ${change} mm, observed +8.0 mm, residual ${id==="denim"?"+0.3":"+41.2"} mm`));
      assert.doesNotMatch(record,/Synthetic browser check/);
      for(const cut of ["dress","light"]) {
        const summary = await (await page.request.get(new URL(`/exhibits/sundress/${cut}-${id}-summary.json`,site).href)).json();
        assert.ok(record.includes(summary.sourcePc2Sha256) && record.includes(String(summary.finalResidualN)));
        await position.selectOption(cut+"-back");
        const span=await slice.locator("[data-ruler]").evaluate(line=>line.y2.baseVal.value-line.y1.baseVal.value);
        const section=await (await page.request.get(new URL(`/exhibits/sundress/${cut}-${id}-section.json`,site).href)).json();
        assert.ok(Math.abs(span-section.backGapMm)<0.051);
      }
    }
    await cloth.selectOption("unsourced");
    assert.equal(await notes.inputValue(),"Synthetic browser check only.");
    assert.equal(await eased.inputValue(),"7,5");
    assert.equal(await back.getByRole("textbox").first().inputValue(),"");
    await gathered.fill("0\n12\n6");
    await eased.fill("7,5\n8,5");
    assert.match(await front.innerText(), /3 readings · 0–12 mm · mean 6.0 mm/);
    assert.match(await front.locator("output").innerText(), /observed \+2.0 mm · residual \+33.9 mm/);
    const repeats = await download();
    assert.match(repeats, /Readings \(mm\): 7,5 \/ 8,5\. Count 2\. Range 7.5–8.5 mm/);
    assert.match(repeats, /predicted 83.9 mm, observed 6 mm, residual -77.9 mm/);
    assert.match(repeats, /Centre back\n[^\n]*observed ____ mm/);
    await eased.fill("7,5\n-1"); assert.equal(await save.isDisabled(), true);
    assert.equal(await eased.getAttribute("aria-invalid"), "true");
    assert.doesNotMatch(await front.locator("output").innerText(), /observed/);
    await eased.fill(""); assert.equal(await save.isEnabled(), true);
    assert.doesNotMatch(await front.locator("output").innerText(), /observed/);
    const instructions = page.locator("details").filter({has:page.getByText("Cut and sew the dress", {exact:true})});
    await instructions.locator("summary").click();
    const replay = page.locator("#sundress-replay");
    await replay.locator("summary").click();
    for (const [id, name, tiles, edge, svg] of [["light","Lightly eased waist",36,"409.5","/exhibits/sundress/light-master.svg"],["dress","Gathered waist",37,"507","/sundress/master.svg"]]) {
      await page.getByRole("group",{name:"Skirt waist cut"}).getByRole("button",{name:new RegExp(name)}).click();
      const body = await instructions.innerText();
      assert.ok(body.includes(`${tiles} tiles`) && body.includes(`${edge} mm skirt waist`));
      assert.equal(await page.getByRole("link", {name:"Download FrankenTextiles pattern"}).getAttribute("href"), `/exhibits/sundress/${id}-pattern.json`);
      assert.equal(await page.getByRole("link", {name:"Download full-scale pattern SVG"}).getAttribute("href"), svg);
      const drawing = await page.request.get(new URL(svg,site).href);
      assert.match(await drawing.text(), /fp:schema="fabric-pattern\/1"/);
      // The replay is for the drape on the stage, which opens in the cotton shirting.
      const stem = id + "-shirting";
      const summary = await (await page.request.get(new URL(`/exhibits/sundress/${stem}-summary.json`,site).href)).json();
      const recipe = await replay.innerText();
      const revision = replay.getByRole("link", {name:"native solver at " + summary.solverRevision.slice(0,8)});
      assert.ok((await revision.getAttribute("href")).endsWith("/tree/"+summary.solverRevision));
      assert.ok((await page.locator("details").filter({has:page.getByText("What the solver did, and what is drawn",{exact:true})}).innerText())
        .includes(summary.finalResidualN.toLocaleString("en", {maximumSignificantDigits:3})+" N"));
      assert.ok(recipe.includes(`ftx drape ${stem}-pattern.json --measurements ${stem}-measures.json --fit ${stem}-fit.json ${summary.solverArguments.join(" ")} --out ${stem}-drape`));
      assert.ok(recipe.includes(`ftx viewer ${stem}-drape --check-contact`) && recipe.includes(summary.sourcePc2Sha256));
      for (const [label, suffix] of [["starting pattern","pattern"],["synthetic body measurements","measures"],["fit targets","fit"]]) {
        const href = await replay.getByRole("link", {name:label, exact:true}).getAttribute("href");
        assert.equal(href, `/exhibits/sundress/${stem}-${suffix}.json`);
        const download = await page.request.get(new URL(href,site).href);
        assert.equal(download.status(),200);
        assert.deepEqual(await download.body(), await readFile(new URL("../public"+href,import.meta.url)));
      }
    }
    await page.reload();
    assert.equal(await notes.inputValue(), ""); assert.equal(await gathered.inputValue(), "");
  } finally { await page.close(); }
});

test("a swapped bolero body is refused and a matching pose can still be opened", async () => {
  const page = await browser.newPage({...opts, reducedMotion:"reduce"});
  try {
    const other = await readFile(new URL("../public/exhibits/poses/480-35.bin.gz", import.meta.url));
    await page.route("**/520-35.bin.gz*", route => route.fulfill({body:other, contentType:"application/octet-stream"}));
    await page.goto(new URL("/sections/studies/#drape-room",site).href);
    const room = page.locator("#drape-room");
    await room.getByRole("status").filter({hasText:"3D unavailable"}).waitFor();
    assert.equal(await room.locator("canvas[data-run]").count(),0);
    await room.getByRole("button",{name:"48 centimetre chest"}).click();
    await room.locator('canvas[data-run="480-35"]').waitFor();
  } finally { await page.close(); }
});

test("the skirt and trouser geometry must match the cut and pose selected in the study", async () => {
  const page = await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    const bust = JSON.parse(gunzipSync(await readFile(new URL("../public/atelier/bust-680.json.gz",import.meta.url))));
    // Preserve every index and array length, but move the form 2 cm.
    for (let i=0;i<bust.xyz.length;i+=3) bust.xyz[i]+=200;
    await page.route("**/atelier/bust-680.json.gz*", route=>route.fulfill({body:gzipSync(JSON.stringify(bust)),contentType:"application/gzip"}));
    await page.goto(new URL("/studies/skirt/?cut=column&waist=680",site).href);
    await page.getByRole("link",{name:"Watch the 68 cm study film"}).waitFor();
    assert.equal(await page.locator('canvas[data-run="column-680"]').count(),0);
    await page.getByRole("button",{name:"80 centimetre form waist"}).click();
    await page.locator('canvas[data-run="column-800"]').waitFor();
    const seated = await readFile(new URL("../public/exhibits/trouser-study/sit-12.gz",import.meta.url));
    await page.route("**/trouser-study/standing.gz*",route=>route.fulfill({body:seated,contentType:"application/gzip"}));
    await page.goto(new URL("/studies/trousers/",site).href);
    await page.getByRole("status").filter({hasText:"surface could not be loaded"}).waitFor();
    assert.equal(await page.locator('canvas[data-run="standing"]').count(),0);
    await page.getByRole("button",{name:"Shallow seat",exact:true}).click();
    await page.locator('canvas[data-run="sit-12"][data-cloth="true"]').waitFor();
  } finally { await page.close(); }
});

test("a failed 3D package plays the selected cut's chapters and can retry the live replay", async () => {
  const page = await browser.newPage({...opts,reducedMotion:"reduce",viewport:{width:390,height:844}});
  try {
    // Keep the recording ID and dimensions, but change a triangle in the eased cut's drape on the stage (cotton shirting).
    const meta = JSON.parse(await readFile(new URL("../public/exhibits/sundress/light-shirting.json",import.meta.url),"utf8"));
    [meta.triangles[0], meta.triangles[1]] = [meta.triangles[1], meta.triangles[0]];
    await page.route("**/sundress/light-shirting.json*", route => route.fulfill({json:meta}));
    await page.goto(new URL("/wardrobe/sundress/?garment=eased#sewn",site).href);
    // The sewn section's board (the sitting section below reuses the board's layout class for its own stage).
    const dress = page.locator("#sewn .sd-sewn-board"), eased = dress.locator('[data-garment="eased"]');
    await eased.getByRole("button",{name:"Match the edges"}).click();
    assert.match(await eased.locator(".construction-still").getAttribute("src"),/construction-eased-join\.jpg/);
    await eased.getByRole("button",{name:"Play construction film"}).click();
    await page.waitForFunction(()=>document.querySelector(".sd-sewn-board video")?.currentTime>0.1);
    // In a box this size the 1080p copy plays; a box wider than 1920 device pixels gets the 4K film.
    assert.match(await eased.locator("video").getAttribute("src"),/construction-eased(-1080)?\.mp4/);
    assert.equal(await dress.getByRole("button",{name:"Waist profile"}).count(),0);
    await page.unroute("**/sundress/light-shirting.json*");
    await dress.getByRole("button",{name:"Retry 3D"}).click();
    await dress.locator("canvas[data-ready]").waitFor();
    await page.route("**/hussar/dolman.gz*", route=>route.abort());
    await page.goto(new URL("/wardrobe/hussar/#native-dolman",site).href);
    const jacket=page.locator("#native-dolman");
    await jacket.locator('[data-garment="blue"]').waitFor();
    await jacket.getByRole("button",{name:"Yellow",exact:true}).click();
    const yellow=jacket.locator('[data-garment="yellow"]');
    await yellow.getByRole("button",{name:"Sewn article"}).click();
    assert.match(await yellow.locator(".construction-still").getAttribute("src"),/construction-yellow\.jpg/);
    assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
    await page.unroute("**/hussar/dolman.gz*");
    await jacket.getByRole("button",{name:"Retry 3D"}).click();
    await jacket.locator('canvas[data-ready="Yellow"]').waitFor();
  } finally { await page.close(); }
});

test("the dolman waits for most of the stage before playing its sewing sequence", async () => {
  const page = await browser.newPage({ ...opts, reducedMotion: "no-preference" });
  try {
    await page.goto(site + "/wardrobe/hussar/");
    const stage = page.locator("#native-dolman .mk-canvas");
    const play = page.locator("#native-dolman .mk-play:enabled");
    await play.waitFor();
    await stage.evaluate(async el => {
      const rect = el.getBoundingClientRect();
      window.scrollBy({ top: rect.top - innerHeight + rect.height / 5, behavior: "instant" });
      for (let i = 0; i < 4; i++) await new Promise(requestAnimationFrame);
    });
    assert.match(await play.getAttribute("aria-label"), /^Play/);
    await stage.evaluate(el => el.scrollIntoView({ block: "center", behavior: "instant" }));
    await page.locator('#native-dolman .mk-play[aria-label^="Pause"]').waitFor({ timeout: 5000 });
  } finally { await page.close(); }
});

test("the hussar wardrobe connects the dressed figure, pattern front and native sewing replay", async () => {
  const p=await browser.newPage({...opts,reducedMotion:"reduce"});
  try {
    await p.goto(new URL("/wardrobe/hussar/",site).href);
    const recipe = p.locator("details.hu-flags").filter({ has: p.getByText("Replay this jacket with FrankenTextiles", { exact: true }) });
    await recipe.locator("summary").click();
    const summary = await (await p.request.get(new URL("/exhibits/hussar/dolman-summary.json", site).href)).json();
    const measurements = recipe.getByRole("link", { name: "synthetic body measurements" });
    const tapes = await (await p.request.get(new URL(await measurements.getAttribute("href"), site).href)).json();
    assert.equal(tapes.fused.chest.value_mm, 1000);
    const command = await recipe.textContent();
    assert.ok(command.includes(summary.solverArguments.join(" ")) && command.includes(summary.sourcePc2Sha256));
    assert.ok(command.includes("ftx viewer dolman --check-contact"));
    assert.ok((await p.locator(".hu-readings").textContent()).includes(`${summary.bodyOffsetMm.achieved.toFixed(3)} / ${summary.bodyOffsetMm.target} mm`));
    const book=p.locator(".regimental-cuts");
    await book.scrollIntoViewIfNeeded();
    for(const regiment of ["blue","yellow"]){
      await book.getByRole("combobox",{name:"Regiment",exact:true}).selectOption(regiment);
      await book.getByRole("button",{name:"Cap",exact:true}).click();
      await book.locator('option[value="'+(regiment==="blue"?"mirliton_wall":"busby_wall")+'"]').waitFor({state:"attached"});
      const seen=new Set();
      for(const article of await book.locator(".regimental-items button").all()){
        await article.click();
        for(const id of await book.getByLabel("Flat piece").locator("option").evaluateAll(o=>o.map(x=>x.value)))seen.add(id);
        assert.ok(await book.locator(".regimental-cut svg path.dl-cut").count()>0);
      }
      assert.equal(seen.size,49);
    }
    const cabinet=p.locator("#dress-study");
    await cabinet.scrollIntoViewIfNeeded();
    await cabinet.locator("canvas[data-ready='Compare-Dressed']").waitFor({timeout:90000});
    await cabinet.getByRole("radio",{name:"Yellow",exact:true}).check();
    await cabinet.getByRole("radio",{name:"Side",exact:true}).check();
    await cabinet.getByRole("radio",{name:"Pelisse",exact:true}).check();
    await cabinet.getByRole("radio",{name:"Flat",exact:true}).check();
    await cabinet.locator("canvas[data-ready='Yellow-Pelisse'][data-piece='pelisse_front']").waitFor();
    const pattern=await (await p.request.get(new URL("/patterns/hussar-yellow.json",site).href)).json();
    const front=pattern.pieces.find(piece=>piece.id==="pelisse_front");
    assert.equal(await cabinet.locator("dt",{hasText:"Cord paths per cut"}).locator("..").locator("dd").textContent(),
      String(front.decor.filter(row=>row.kind==="soutache").length));
    await cabinet.getByRole("link",{name:"Watch the dolman sew together"}).click();
    const replay=p.locator("#native-dolman");
    await replay.getByRole("button",{name:"Yellow",exact:true}).click();
    await replay.getByRole("slider",{name:"Sewing replay frame"}).press("Home");
    await replay.locator("canvas[data-ready='Yellow'][data-frame='0']").waitFor();
    const loaded = await p.evaluate(() => performance.getEntriesByType("resource").map(entry => entry.name));
    for (const [ext, integrity] of [["json", summary.layoutIntegrity], ["gz", summary.geometryIntegrity]]) {
      assert.ok(loaded.includes(new URL(`/exhibits/hussar/dolman.${ext}?v=${encodeURIComponent(integrity)}`, site).href));
    }
    for (const width of [1120,375]) {
      await p.setViewportSize({width,height:820});
      const stage=replay.locator(".mk-stage");
      const [controls, canvas, caption]=await Promise.all([".mk-steps","canvas",".hu-tag"].map(selector=>stage.locator(selector).boundingBox()));
      assert.ok(controls.y+controls.height<=canvas.y+1 && canvas.y+canvas.height<=caption.y+1,
        "The entire cut has its own viewport between the controls and the caption");
    }
    // Cuff shows the finished jacket, also when it is pressed while the replay is playing.
    const frame = replay.getByRole("slider",{name:"Sewing replay frame"}), play = replay.locator(".mk-play");
    await play.click();
    await p.waitForFunction(slider => Number(slider.value) > 0, await frame.elementHandle());
    await replay.getByRole("button",{name:"Cuff",exact:true}).click();
    await replay.locator(".mk-play[aria-label^='Play']").waitFor();
    assert.equal(await frame.inputValue(), await frame.getAttribute("max"));
    const file=p.getByRole("link",{name:"Download DST"});
    const dst=await file.evaluate(async a=>new Uint8Array(await (await fetch(a.href)).arrayBuffer()).slice(0,3).join(","));
    assert.equal(dst,"76,65,58"); // Tajima header begins with "LA:".
  } finally {await p.close();}
});

test("the menu lands the keyboard on a section of the home page, and the atelier's form spans a phone", async () => {
  const phone = await browser.newPage({ ...opts, viewport: { width: 390, height: 844 }, reducedMotion: "reduce" });
  try {
    await phone.goto(site);
    const sheet = phone.locator("dialog.ft-sheet");
    const settled = id => phone.waitForFunction(target =>
      !document.querySelector("dialog.ft-sheet[open]") && document.activeElement?.id === target, id);
    await phone.getByRole("button", { name: "Menu" }).click();
    await sheet.getByRole("navigation", { name: "On this page" }).getByRole("link", { name: "Sewn in simulation" }).press("Enter");
    await settled("garments");
    await phone.keyboard.press("Tab");
    assert.equal(await phone.evaluate(() => !!document.activeElement?.closest("#garments")), true,
      "After an entry that points into this page, the next Tab continues inside that section");
    // The click usually lands on a child of the link, which once left the sheet open over the scrolled page.
    await phone.getByRole("button", { name: "Menu" }).click();
    await sheet.getByRole("navigation", { name: "On this page" }).getByRole("link", { name: "Tape measure to cut cloth" }).click();
    await settled("pipeline");
    // The home page is a short introduction: every part of the catalogue is reached from it by a link.
    const sections = await phone.locator("main > section").count();
    assert.ok(sections <= 7, `${sections} sections on the home page`);
    for (const route of ["/sections/wardrobe/", "/sections/studies/", "/sections/studio/", "/sections/materials/",
      "/sections/tracing/", "/sections/films/", "/how-it-works/", "/get-started/"])
      assert.ok(await phone.locator(`main a[href="${route}"]`).count() >= 1, `the home page links to ${route}`);
    // The form once shared a grid row with three control groups and was squeezed to 135 px.
    await phone.goto(new URL("/studies/skirt/", site).href);
    await phone.locator(".sa-display").waitFor();
    const form = await phone.locator(".sa-display").boundingBox();
    assert.ok(form.width >= 380, `The fitted form spans the phone (${form.width} px)`);
  } finally { await phone.close(); }
});


for (const touch of [false, true]) test(`posing with ${touch ? "touch" : "a mouse"} reverses a held arm during a sew and after resume`, {
  timeout: 100_000,
}, async t => {
  const page = await browser.newPage({ ...opts, hasTouch: touch, reducedMotion: "reduce" });
  t.after(() => page.close());
  // Hold the real response until the user has changed direction. No replacement worker or solver.
  let release;
  const held = new Promise(resolve => { release = resolve; });
  await page.route("**/workbench/pose-opening-35-35.state.bin.gz", async route => {
    await held;
    await route.continue();
  });
  try {
    await page.goto(site + "/studies/pose/");
    const stage = page.locator(".pose-stage");
    const canvas = stage.locator("canvas");
    await page.locator('.pose-stage[data-phase="sewing"]').waitFor();
    await canvas.evaluate(el => el.scrollIntoView({ block: "center", behavior: "instant" }));
    const point = await canvas.evaluate(el => {
      const r = el.getBoundingClientRect();
      for (const y of [.54, .48, .42, .60, .36]) for (let x = .17; x < .46; x += .025) {
        const clientX = r.left + x * r.width, clientY = r.top + y * r.height;
        el.dispatchEvent(new PointerEvent("pointermove", { clientX, clientY, pointerType: "mouse" }));
        if (Number(el.dataset.arm)) return { x: clientX, y: clientY, side: Number(el.dataset.arm) - 1,
          high: r.top + .17 * r.height, low: r.top + .79 * r.height };
      }
    });
    assert.ok(point, "locate the arm using the canvas hit test");
    const cdp = await page.context().newCDPSession(page);
    const drag = async (type, y) => {
      if (touch) return cdp.send("Input.dispatchTouchEvent", { type, touchPoints: type === "touchEnd" ? [] : [{ x: point.x, y }] });
      if (type === "touchEnd") return page.mouse.up();
      await page.mouse.move(point.x, y);
      if (type === "touchStart") await page.mouse.down();
    };
    const angle = page.locator(".pose-slider b").nth(point.side);
    await drag("touchStart", point.y);
    await drag("touchMove", point.high);
    await angle.filter({ hasNotText: /^35°$/ }).waitFor();
    const high = parseFloat(await angle.innerText());
    await drag("touchMove", (point.high + point.y) / 2);
    await angle.filter({ hasNotText: `${high}°` }).waitFor();
    const heldAngle = parseFloat(await angle.innerText());
    assert.ok(heldAngle > 35 && heldAngle < high, `reversed from ${high} to ${heldAngle}`);
    release();
    await page.getByText(/precomputed sew, picked up in this tab/).waitFor();
    await drag("touchEnd");
    await page.locator('.pose-stage[data-phase="live"]').waitFor();
    await page.getByText("1 mm contact thickness", { exact: true }).waitFor();
    await drag("touchStart", point.y);
    await drag("touchMove", point.low);
    await drag("touchEnd");
    await page.getByText("left 35° · right 35°", { exact: true }).waitFor();
    await angle.filter({ hasText: /^35°$/ }).waitFor();
    assert.equal(await page.locator(".pose-slider input").nth(point.side).inputValue(), "35");
    assert.equal(await page.locator(".pose-refused, .pose-failed").count(), 0);
    t.diagnostic(JSON.stringify({ touch, high, heldAngle, final: await angle.innerText() }));
  } finally { release(); }
});

async function posingRoomFunctions(names, sandbox) {
  // The page and the form module it imports its arithmetic from (posed, toThree).
  const declarations = [];
  for (const file of ["PoseScene.tsx", "form.ts"]) {
    const source = await readFile(new URL("../components/doll/" + file, import.meta.url), "utf8");
    const syntax = ts.createSourceFile(file, source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
    const visit = node => {
      if (ts.isFunctionDeclaration(node) && names.includes(node.name?.text)) {
        declarations.push(node.getText(syntax).replace(/^export /, ""));
      }
      ts.forEachChild(node, visit);
    };
    visit(syntax);
  }
  assert.equal(declarations.length, names.length, "exercise the actual posing-room functions");
  const javascript = ts.transpileModule(declarations.join("\n"), {
    compilerOptions: { target: ts.ScriptTarget.ES2022 },
  }).outputText;
  runInNewContext(javascript, sandbox);
}

test("posing the form rounds once after both arms in the native arithmetic order", async () => {
  const sandbox = { Float32Array, Float64Array, THREE: { MathUtils: { clamp: (x, low, high) => Math.min(high, Math.max(low, x)) } } };
  await posingRoomFunctions(["posed"], sandbox);
  const offset = x => new Float32Array([x, 0, 0]);
  const arm = (a, b) => ({ indices: new Uint32Array([0]), offsets: [offset(a), offset(b)] });
  const halfUlp = 2 ** -24;
  // No trunk channels: the arms alone (`extra` is the channels' values).
  const form = { base: offset(1), poseScratch: new Float64Array(3), angles: [0, 1], channels: [],
    arms: [arm(halfUlp, halfUlp), arm(halfUlp, halfUlp)] };
  const out = new Float32Array(3);
  assert.equal(sandbox.posed(form, 0.5, 0.5, [], out), out);
  assert.deepEqual(Array.from(out), [1 + 2 ** -23, 0, 0],
    "overlapping arm contributions must not each round away at a half-ULP");
  // The native law adds base + weighted-from before weighted-to. Reuse resets the scratch.
  form.arms = [arm(-2, 2 ** -100), { indices: new Uint32Array(), offsets: [offset(0), offset(0)] }];
  sandbox.posed(form, 0.5, 0, [], out);
  assert.deepEqual(Array.from(out), [2 ** -101, 0, 0]);
  sandbox.posed(form, 0, 0, [], out);
  assert.deepEqual(Array.from(out), [-1, 0, 0]);
});

test("selecting the accepted pose finishes its sew replay without losing the live session", async () => {
  // (Moves are live walks now, posted step by step: there is no move replay to finish.)
  const pose = [35, 35], final = new Float32Array([7, 8, 9]);
  const worker = {};
  const updates = [], published = [];
  const sandbox = {
    Float32Array, worker, sewing: null,
    same: (a, b) => !!a && !!b && String(a) === String(b),
    status: { phase: "replay", shown: [40, 35], sewn: pose },
    clothNow: final, replay: { began: 1 },
    garment: { mesh: { visible: false }, update: points => updates.push(Array.from(points)) },
    setBody: (left, right) => { sandbox.status.shown = [left, right]; },
    publish: () => published.push({ phase: sandbox.status.phase, shown: [...sandbox.status.shown],
      replay: sandbox.replay, cloth: updates.at(-1) }),
    Worker: class { constructor() { throw Error("the accepted session must not be replaced"); } },
  };
  await posingRoomFunctions(["sew", "toThree"], sandbox);
  sandbox.sew(pose);
  assert.equal(sandbox.worker, worker);
  assert.deepEqual(Array.from(sandbox.clothNow), Array.from(final));
  assert.equal(sandbox.garment.mesh.visible, true);
  assert.deepEqual(published, [{ phase: "ready", shown: pose, replay: null, cloth: [7, 9, -8] }]);
  assert.equal(sandbox.sewing, null);
});

test("a sew that lands while an arm is held elsewhere keeps the jacket off the form", async () => {
  for (const [shown, visible] of [[[50, 35], false], [[35, 35], true]]) {
    const garment = { mesh: { visible: true }, update: () => {} }, look = {};
    const cut = { summary: { cloth_vertices: 1, pieces: [], seams: [] }, triangles: [], flat: [0, 0] };
    const requests = [];
    const sandbox = {
      Float32Array, garment, sewn: cut, clothNow: null, replay: null, opening: null, standIn: null, refusalNote: null,
      liveReady: () => true, liveId: 0, target: null, targetExtra: null, tween: null, dragging: 1,
      orbit: {}, canvas: { style: {}, hasPointerCapture: () => false }, form: { angles: [35, 135], channels: [] },
      THREE: { MathUtils: { clamp: (x, lo, hi) => Math.min(hi, Math.max(lo, x)) } },
      worker: { postMessage: data => requests.push(data) }, showGhost() {}, toThree: x => x,
      setBody: (...pose) => { sandbox.status.shown = pose; garment.mesh.visible = true; },
      fabric: { id: "own", look }, wornLook: look,
      status: { phase: "sewing", shown, sewn: [45, 45] },
      same: (a, b) => !!a && !!b && String(a) === String(b),
      matchMedia: () => ({ matches: false }), publish: () => {}, paint: () => {},
    };
    await posingRoomFunctions(["dress", "wear", "up", "goLive"], sandbox);
    sandbox.dress({ ...cut, left: 35, right: 35, seconds: 1, cloth: new Float32Array(3), frames: new Float32Array(6) });
    assert.equal(garment.mesh.visible, visible, `arm shown at ${shown}, sewn at 35, 35`);
    assert.deepEqual(Array.from(sandbox.status.sewn), [35, 35]);
    assert.equal(sandbox.status.phase, "replay");
    sandbox.up({ pointerId: 1 });
    assert.deepEqual(Array.from(sandbox.status.shown), [35, 35]);
    assert.equal(garment.mesh.visible, true);
    assert.deepEqual(requests.map(m => [m.type, m.id, m.left, m.right]), visible ? [] : [["live", 1, 50, 35]]);
  }
});

test("the precomputed opening stands in until this tab's sew lands, and only an identical sew keeps it", async () => {
  const pkg = (cloth, triangles = [0, 1, 2]) => ({
    left: 35, right: 35, seconds: 0, cloth: new Float32Array(cloth), triangles: new Uint32Array(triangles),
    flat: new Float32Array(3), frames: new Float32Array(6), summary: { cloth_vertices: 1, seams: [], pieces: [], report: { gating: [] } },
  });
  const setup = async () => {
    const made = [], warnings = [], updates = [];
    const sandbox = {
      Float32Array, Uint32Array, garment: null, sewn: null, clothNow: null, replay: null, opening: null, standIn: null, refusalNote: null, sewing: [35, 35],
      status: { phase: "sewing", shown: [35, 35] },
      same: (a, b) => !!a && !!b && String(a) === String(b),
      matchMedia: () => ({ matches: false }), publish: () => {}, paint: () => {}, toThree: x => x,
      fabric: { id: "own", look: {} }, wornLook: null, scene: { add() {}, remove() {} },
      dressCloth: () => { const g = { mesh: { visible: false }, tintAmount: {}, dispose() {}, update: x => updates.push(Array.from(x)) }; made.push(g); return g; },
      console: { warn: message => warnings.push(message) },
    };
    await posingRoomFunctions(["dress", "wear", "dressOpening"], sandbox);
    return { sandbox, made, warnings, updates };
  };

  // Shown at once while the same pose sews; nothing can move yet (clothNow stays null), the readout says so.
  {
    const { sandbox, made } = await setup();
    sandbox.dressOpening(pkg([1, 2, 3]));
    assert.equal(made.length, 1);
    assert.equal(sandbox.garment.mesh.visible, true);
    assert.equal(sandbox.status.phase, "sewing");
    assert.equal(sandbox.status.precomputed, true);
    assert.deepEqual(Array.from(sandbox.status.sewn), [35, 35]);
    assert.equal(sandbox.clothNow, null);
    assert.ok(sandbox.replay, "the fold-up plays at once");

    // This tab's identical sew lands while that replay runs: the replay stands, no second one, posing unlocks after it.
    const running = sandbox.replay;
    sandbox.dress(pkg([1, 2, 3]));
    assert.equal(sandbox.replay, running);
    assert.equal(sandbox.status.phase, "replay");
    assert.equal(sandbox.status.precomputed, undefined);
    assert.deepEqual(Array.from(sandbox.clothNow), [1, 2, 3]);
    assert.equal(made.length, 1, "the same garment is kept");
    assert.equal(sandbox.opening, null);
  }
  // The identical sew lands after the replay ended: ready at once, on this tab's cloth.
  {
    const { sandbox, updates } = await setup();
    sandbox.dressOpening(pkg([1, 2, 3]));
    sandbox.replay = null;
    sandbox.dress(pkg([1, 2, 3]));
    assert.equal(sandbox.status.phase, "ready");
    assert.deepEqual(updates.at(-1), [1, 2, 3]);
  }
  // A sew that differs in one coordinate (or in topology) replaces it: warning, new garment, its own replay.
  for (const [cloth, triangles] of [[[1, 2, 3.5], [0, 1, 2]], [[1, 2, 3], [0, 2, 1]]]) {
    const { sandbox, made, warnings } = await setup();
    sandbox.dressOpening(pkg([1, 2, 3]));
    const running = sandbox.replay;
    sandbox.dress(pkg(cloth, triangles));
    assert.equal(warnings.length, 1);
    assert.equal(made.length, 2);
    assert.notEqual(sandbox.replay, running);
    assert.equal(sandbox.status.phase, "replay");
    assert.deepEqual(Array.from(sandbox.clothNow), cloth);
  }
  // Not used when another pose is being sewn, the arms have moved, or a sew has already landed.
  for (const change of [s => { s.sewing = [45, 35]; }, s => { s.status.shown = [45, 35]; }, s => { s.sewn = pkg([9, 9, 9]); }]) {
    const { sandbox, made } = await setup();
    change(sandbox);
    sandbox.dressOpening(pkg([1, 2, 3]));
    assert.equal(made.length, 0);
    assert.equal(sandbox.opening, null);
    assert.equal(sandbox.status.precomputed, undefined);
  }
});

test("a later pose's precomputed cloth stands in on the live garment until this tab's sew of it lands", async () => {
  const live = { left: 35, right: 35, seconds: 1, cloth: new Float32Array([0, 0, 0]), triangles: new Uint32Array([0, 1, 2]),
    flat: new Float32Array(3), frames: new Float32Array(6), summary: { cloth_vertices: 1, seams: [], pieces: [], report: { gating: [] } } };
  const sewnAt = (cloth, triangles = [0, 1, 2]) => ({ ...live, left: 45, right: 35, cloth: new Float32Array(cloth), triangles: new Uint32Array(triangles) });
  const setup = async () => {
    const made = [], warnings = [], updates = [];
    const garment = { mesh: { visible: false }, tintAmount: {}, dispose() {}, update: x => updates.push(Array.from(x)) }, look = {};
    const sandbox = {
      Float32Array, Uint32Array, garment, sewn: live, clothNow: null, replay: null, opening: null, standIn: null, refusalNote: null,
      sewing: [45, 35], status: { phase: "sewing", shown: [45, 35], sewn: [35, 35] },
      same: (a, b) => !!a && !!b && String(a) === String(b),
      matchMedia: () => ({ matches: false }), publish: () => {}, paint: () => {}, toThree: x => x,
      // The live garment on show was made in this cloth's look.
      dressCloth: () => { made.push(1); return garment; }, fabric: { id: "own", look }, wornLook: look, scene: { add() {}, remove() {} },
      console: { warn: m => warnings.push(m) },
    };
    await posingRoomFunctions(["dress", "wear", "dressStandIn", "noteRefusal"], sandbox);
    return { sandbox, garment, made, warnings, updates };
  };
  const standIn = { left: 45, right: 35, cloth: new Float32Array([4, 5, 6]), flags: ["pinched under an arm"] };

  // On at once, on the live garment; nothing movable (clothNow stays null); the readout says precomputed.
  {
    const { sandbox, garment, made, updates } = await setup();
    sandbox.dressStandIn(standIn);
    assert.deepEqual(updates.at(-1), [4, 5, 6]);
    assert.equal(garment.mesh.visible, true);
    assert.deepEqual(Array.from(sandbox.status.sewn), [45, 35]);
    assert.equal(sandbox.status.precomputed, true);
    assert.deepEqual(Array.from(sandbox.status.flags), ["pinched under an arm"]);
    assert.equal(sandbox.clothNow, null);
    assert.equal(sandbox.replay, null);
    // This tab's identical sew lands: ready at once, no replay, no new garment, the live session's cloth kept.
    sandbox.dress(sewnAt([4, 5, 6]));
    assert.equal(sandbox.status.phase, "ready");
    assert.equal(sandbox.replay, null);
    assert.equal(made.length, 0);
    assert.equal(sandbox.standIn, null);
    assert.equal(sandbox.status.precomputed, undefined);
    assert.deepEqual(Array.from(sandbox.clothNow), [4, 5, 6]);
  }
  // A sew that differs replays as before, with a warning; the garment (a live sew's) is kept.
  {
    const { sandbox, made, warnings } = await setup();
    sandbox.dressStandIn(standIn);
    sandbox.dress(sewnAt([4, 5, 6.5]));
    assert.equal(warnings.length, 1);
    assert.equal(sandbox.status.phase, "replay");
    assert.equal(made.length, 0);
  }
  for (const changed of [{ triangles: new Uint32Array([0, 2, 1]) }, { flat: new Float32Array([0, 1, 0]) }]) {
    const { sandbox, made, warnings } = await setup();
    sandbox.dressStandIn(standIn);
    sandbox.dress({ ...sewnAt([4, 5, 6]), ...changed });
    assert.equal(made.length, 1, "rebuild the garment on equal-sized changes to winding or cut");
    assert.equal(warnings.length, 1);
    assert.equal(sandbox.status.phase, "replay");
  }
  // Not used without a live garment, while a session is live, for another pose, with the arm moved, or malformed.
  for (const change of [s => { s.sewn = null; }, s => { s.clothNow = new Float32Array(3); }, s => { s.sewing = [55, 35]; },
    s => { s.status.shown = [55, 35]; }]) {
    const { sandbox, updates } = await setup();
    change(sandbox);
    sandbox.dressStandIn(standIn);
    assert.equal(updates.length, 0);
    assert.equal(sandbox.standIn, null);
  }
  {
    const { sandbox, updates } = await setup();
    sandbox.dressStandIn({ ...standIn, cloth: new Float32Array(6) });
    assert.equal(updates.length, 0);
  }
  // A pose refused when precomputed is said at once while this tab sews it, never over another message or for
  // another pose; a sew of it that lands after all takes that note (only) down.
  const refusal = { left: 45, right: 35, refused: "not_converged" };
  {
    const { sandbox, garment } = await setup();
    sandbox.noteRefusal(refusal);
    assert.match(sandbox.status.message, /refused this pose when it was precomputed \(not_converged\)/);
    assert.equal(garment.mesh.visible, false);
    sandbox.dress(sewnAt([4, 5, 6]));
    assert.equal(sandbox.status.message, undefined);
  }
  for (const change of [s => { s.sewing = [55, 35]; }, s => { s.status.message = "The solver could not carry the jacket"; }]) {
    const { sandbox } = await setup();
    change(sandbox);
    const before = sandbox.status.message;
    sandbox.noteRefusal(refusal);
    assert.equal(sandbox.status.message, before);
    sandbox.dress(sewnAt([4, 5, 6]));
    assert.equal(sandbox.status.message, before);
  }
});

test("a sew that leaves a precomputed jacket behind for another pose takes its pose and warnings off the readout", async () => {
  const run = async precomputed => {
    const posted = [], fetched = [];
    const sandbox = {
      Float32Array, performance, alive: true, BODY: "b", PATTERN: "p", FIT: "f", SEWN: "s", SETTINGS: {}, refusals: new Map(),
      same: (a, b) => !!a && !!b && String(a) === String(b),
      worker: null, sewing: [135, 120], replay: null, clothNow: null,
      target: null, targetExtra: null, tween: null, ghost: null, form: null, OPENING: "o",
      fabric: { id: "own" }, DEFAULT_MATERIAL: { id: "own" },
      sewn: { summary: { cloth_vertices: 1 } }, standIn: precomputed ? { left: 135, right: 120 } : null, standIns: new Map(),
      readStandIn: pose => { fetched.push(pose.join("-")); return Promise.resolve(null); },
      garment: { mesh: { visible: true } },
      status: { phase: "sewing", shown: [135, 135], sewn: [135, 120], precomputed, flags: ["not numerically settled"], sewSeconds: 66 },
      Worker: class { postMessage(m) { posted.push(m); } terminate() {} },
      onWorker: () => {}, publish: () => {}, noteRefusal: () => {}, dressStandIn: () => {},
    };
    await posingRoomFunctions(["sew"], sandbox);
    sandbox.sew([135, 135]);
    assert.deepEqual([posted.length, posted[0].left, posted[0].right], [1, 135, 135]);
    assert.deepEqual(fetched, ["135-135"]);
    assert.equal(sandbox.garment.mesh.visible, false);
    assert.equal(sandbox.standIn, null);
    assert.equal(sandbox.status.sewSeconds, 66);
    return sandbox.status;
  };
  // The 135°/120° stand-in is hidden once the arms are at 135°/135°: the readout no longer names it.
  const dropped = await run(true);
  assert.equal(dropped.sewn, undefined);
  assert.equal(dropped.precomputed, undefined);
  assert.equal(dropped.flags, undefined);
  // A live sew's jacket keeps its pose (dragging back to it shows it again), as before.
  const live = await run(undefined);
  assert.deepEqual(Array.from(live.sewn), [135, 120]);
  assert.deepEqual(Array.from(live.flags), ["not numerically settled"]);
});

test("the historical opening and pose stand-ins agree on settings, stamp and default cloth", async () => {
  const site = new URL("../public/", import.meta.url);
  const settings = JSON.parse(await readFile(new URL("../components/doll/pose-settings.json", import.meta.url), "utf8"));
  const form = JSON.parse(await readFile(new URL("exhibits/pose/child-520.json", site), "utf8"));
  const base = form.base_arm_deg;
  const head = JSON.parse(await readFile(new URL(`exhibits/pose/opening-${base}-${base}.json`, site), "utf8"));
  assert.deepEqual(head.settings, settings);
  assert.equal(head.left, base);
  assert.equal(head.right, base);
  const engine = (await readFile(new URL("workbench/pkg/ftx_wasm_bg.wasm", site))).toString("latin1");
  const stamps = [...new Set(engine.match(/ftx-wasm-interface\/[0-9.-]+/g))];
  assert.deepEqual(stamps, [head.wasm_interface_stamp], "re-run scripts/bake-pose-opening.mjs after a restage");
  const packed = gunzipSync(await readFile(new URL(`exhibits/pose/opening-${base}-${base}.bin.gz`, site)));
  const { cloth, flat, frames, triangles } = head.counts;
  assert.equal(packed.length, (cloth + flat + frames + triangles) * 4);
  assert.equal(cloth, head.summary.cloth_vertices * 3);
  // Every sampled pose's stand-in (scripts/bake-pose-sewn.mjs), from the same engine and settings.
  const refused = [];
  for (const left of form.arm_angles_deg) for (const right of form.arm_angles_deg) {
    const s = JSON.parse(await readFile(new URL(`exhibits/pose/sewn/${left}-${right}.json`, site), "utf8"));
    assert.equal(s.wasm_interface_stamp, head.wasm_interface_stamp, `${left}-${right}: re-run scripts/bake-pose-sewn.mjs`);
    assert.deepEqual(s.settings, settings);
    assert.deepEqual([s.left, s.right], [left, right]);
    if (s.refused) refused.push(`${left}-${right}`);
    else assert.equal(Buffer.from(s.cloth_f32_base64, "base64").length, s.cloth_vertices * 12);
  }
  // Every sampled pair of arm angles sews, PoseRoom does not claim a 135° refusal, and no preset is refused.
  assert.deepEqual(refused, [], "update the refused poses in PoseRoom's fine print and presets");
  const room = await readFile(new URL("../components/doll/PoseRoom.tsx", import.meta.url), "utf8");
  assert.doesNotMatch(room, /does not converge/);
  for (const [, l, r] of room.matchAll(/\["[^"]+", (\d+), (\d+)\]/g)) assert.ok(!refused.includes(`${l}-${r}`), `preset ${l}-${r} is refused`);
  // The stand-in for the opening pose is the opening's own cloth.
  const opening = JSON.parse(await readFile(new URL(`exhibits/pose/sewn/${base}-${base}.json`, site), "utf8"));
  assert.equal(opening.cloth_sha256, head.cloth_sha256);
});

// Exercise the actual loader and worker with synthetic bytes and a stub numerical solve. No real
// garment refusal is manufactured: these tests establish cache identity and lifecycle behavior only.
async function posingLoader(name, globals = {}) {
  const source = await readFile(new URL("../public/labs/" + name + ".mjs", import.meta.url), "utf8");
  const sandbox = { URL, Response, DecompressionStream, Uint8Array, crypto: webcrypto, ...globals };
  const code = source.replace(/^import .*;\n/gm, "").replace(/^export \{.*;\n/gm, "")
    .replace(/^export /gm, "").replaceAll("import.meta.url", JSON.stringify("https://example.test/labs/" + name + ".mjs"))
    .replace('await import("../workbench/pkg-threads/ftx_wasm.js")', "threadedModule");
  runInNewContext(code + "\nglobalThis.subject = { getStudioEngine, studioEngineSha256, fingerprintBytes };", sandbox);
  return sandbox.subject;
}

async function posingWorker(options = {}) {
  const inputs = { body_header: "header", body_data: new Uint8Array([1, 2, 3]), pattern: "pattern", fit: "fit", ...options.inputs };
  const messages = [], calls = [], moves = [], scheduled = [];
  const loader = await posingLoader("studio-engine", options.noCrypto ? { crypto: undefined } : {});
  const points = () => new Float32Array([1, 2, 3]);
  const session = { summary: () => "{}", cloth: points, cloth_triangles: () => new Uint32Array([0]),
    cloth_pattern_mm: points, replay: points, free() {}, advance: (...args) => {
      moves.push(args);
      return options.advance?.(moves.length, args) ?? new Float32Array([args[2], ...points()]);
    } };
  if (options.ensureContact) session.ensure_motion_self_contact = options.ensureContact;
  if (Object.hasOwn(options, "lastMove")) {
    session.last_move = () => typeof options.lastMove === "function" ? options.lastMove(moves.length) : options.lastMove;
  }
  const wasm = { wasm_interface_stamp: () => "same-interface-stamp", WebDrapeSession: { posed: (...args) => {
    calls.push(args);
    const failure = options.failure ?? "refused (not_converged): synthetic numerical case";
    if (failure) throw Error(failure);
    return session;
  } } };
  const sandbox = { Uint8Array, TextEncoder, Response, DecompressionStream, performance,
    setTimeout: callback => scheduled.push(callback), self: {},
    postMessage: message => messages.push(message), fingerprintBytes: loader.fingerprintBytes,
    studioEngineSha256: () => options.engine ?? "a".repeat(64), solverThreads: () => 0,
    getStudioEngine: async ({ identify }) => { assert.equal(identify, true); return wasm; },
    fetch: async url => {
      if (url === "recorded") return options.stalledRecord ? new Promise(() => {})
        : new Response(JSON.stringify(options.baked ?? null));
      if (url === "body.bin.gz") return new Response(gzipSync(inputs.body_data));
      return new Response(inputs[{ "body.json": "body_header", pattern: "pattern", fit: "fit" }[url]]);
    },
  };
  const source = await readFile(new URL("../public/labs/pose-worker.mjs", import.meta.url), "utf8");
  runInNewContext(source.replace(/^import .*;\n/m, ""), sandbox);
  // `live` walks the arms from the accepted cloth (the worker's "live" message); its first step is taken at once.
  return { calls, messages, moves, live: data => sandbox.self.onmessage({ data: { type: "live", ...data } }),
    stop: () => sandbox.self.onmessage({ data: { type: "stop" } }),
    next: async () => { assert.ok(scheduled.length, "the live loop must still be running"); scheduled.shift()(); await Promise.resolve(); },
    sew: overrides => sandbox.sew({ body: "body", pattern: "pattern", fit: "fit", settings: { spacing_mm: 16 },
      left: 135, right: 135, ...overrides }) };
}

test("posing contact admission precedes motion and a refusal never advances the held cloth", async () => {
  const worker = await posingWorker({ failure: "", ensureContact: mm => {
    assert.equal(mm, 1);
    throw Error("cloth layers crossed");
  } });
  await worker.sew({ left: 35, right: 35 });
  worker.live({ id: 7, left: 40, right: 35 });
  assert.equal(worker.moves.length, 0);
  assert.equal(worker.messages.at(-1).type, "live-failed");
  assert.equal(worker.messages.at(-1).id, 7);
  assert.match(worker.messages.at(-1).message, /cloth layers crossed/);
});

test("posing shows a reversal at the solver's time, keeping the source and final samples intact", async () => {
  const worker = await posingWorker({ failure: "", ensureContact: () => 2,
    advance: () => new Float32Array([.01, 1, 2.002, 3, .05, 1, 2, 3]) });
  await worker.sew({ left: 35, right: 35 });
  worker.live({ left: 40, right: 35 });
  const { cloth, samples, selfContactMm } = worker.messages.at(-1);
  assert.equal(selfContactMm, 2);
  assert.equal(cloth.buffer, samples.buffer);
  const message = structuredClone({ samples, cloth }, { transfer: [samples.buffer] });
  const sandbox = {};
  await posingRoomFunctions(["sampleMove"], sandbox);
  const from = new Float32Array([1, 2, 3]), out = new Float32Array(3);
  const saved = message.samples.slice();
  for (const [f, y] of [[0, 2], [.1, 2.001], [.2, 2.002], [.6, 2.001], [1, 2]]) {
    sandbox.sampleMove(from, message.cloth, message.samples, f, out);
    assert.ok(Math.abs(out[1] - y) < 3e-7, `phase ${f} gave ${out[1]}`);
  }
  assert.deepEqual(out, from);
  assert.deepEqual(message.samples, saved);
  sandbox.sampleMove(from, new Float32Array([1, 3, 3]), undefined, .5, out);
  assert.equal(out[1], 2.5);
});

test("posing a fast second reply starts at the first solver endpoint, including trunk and both arms", async () => {
  const initial = new Float32Array([0, 0, 0]), first = new Float32Array([1, 0, 0]), second = new Float32Array([2, 0, 0]);
  const sandbox = { alive: true, performance, target: [40, 36], shownExtra: [0], clothNow: initial, tween: null,
    status: { shown: [35, 35], live: { steps: 0, clothSeconds: 0, wallSeconds: 0 } }, publish() {} };
  await posingRoomFunctions(["onWorker"], sandbox);
  const send = (left, right, extra, cloth) => sandbox.onWorker({
    data: { type: "state", left, right, extra, cloth, wall: .1, speed: 1, selfContactMm: 1 },
  });
  send(37.5, 35, [1], first);
  assert.equal(sandbox.tween.from, initial);
  send(40, 36, [2], second);
  assert.equal(sandbox.tween.from, first);
  assert.equal(sandbox.tween.to, second);
  assert.deepEqual([...sandbox.tween.fromPose], [37.5, 35]);
  assert.deepEqual([...sandbox.tween.fromExtra], [1]);
  assert.equal(sandbox.status.live.steps, 2);
});

test("posing ignores an older target's stop or refusal after a reversal and holds the accepted pose on failure", async () => {
  const sandbox = { alive: true, liveId: 2, target: [35, 35], targetExtra: [0], shownExtra: [1],
    tween: { toExtra: [2] }, status: { phase: "live", shown: [36, 35], sewn: [37.5, 35], live: {} },
    showGhost() {}, publish() {} };
  await posingRoomFunctions(["onWorker"], sandbox);
  for (const type of ["rest", "live-failed"]) {
    sandbox.onWorker({ data: { type, id: 1, quiet: true } });
    assert.deepEqual(sandbox.target, [35, 35]);
    assert.equal(sandbox.status.phase, "live");
  }
  sandbox.onWorker({ data: { type: "live-failed", id: 2, message: "cloth layers crossed" } });
  assert.equal(sandbox.target, null);
  assert.equal(sandbox.status.phase, "ready");
  assert.deepEqual(sandbox.status.live.target, [37.5, 35]);
  assert.deepEqual(sandbox.status.live.targetExtra, [2]);
  assert.match(sandbox.status.message, /cloth layers crossed/);
});

test("posing quietness retains reversing substeps from older engines", async () => {
  // The middle point moves 2 mm in 10 ms, then returns. Its 50 ms endpoint displacement is zero.
  for (const report of [{}, { lastMove: JSON.stringify({ substeps: 2 }) }]) {
    const worker = await posingWorker({ failure: "", ...report,
      advance: (step, [, , seconds]) => step === 1
        ? new Float32Array([0.01, 1, 2.002, 3, seconds, 1, 2, 3]) : undefined });
    await worker.sew({ left: 35, right: 35 });
    worker.live({ left: 35, right: 35 });
    const first = worker.messages.find(message => message.type === "state");
    assert.equal(first.substeps, 2);
    assert.equal(first.selfContactMm, null);
    assert.ok(Math.abs(first.speed - 0.2) < 0.0001, "use each actual substep duration and every coordinate");
    assert.ok(!worker.messages.some(message => message.type === "rest"), "a reversing swing cannot stop settling");
    await worker.next();
    await worker.next();
    assert.ok(!worker.messages.some(message => message.type === "rest"), "two quiet moves do not complete the window");
    await worker.next();
    assert.equal(worker.moves.length, 4);
    assert.equal(worker.messages.at(-1).type, "rest");
    assert.equal(worker.messages.at(-1).quiet, true);
  }
});

test("posing quietness uses all solver velocities and restarts the quiet window after motion", async () => {
  const speeds = [[0.025, 0], [0], [0], [0.006], [0], [0], [0]];
  const worker = await posingWorker({ failure: "",
    advance: (step, [, , seconds]) => step === 1
      ? new Float32Array([0.01, 1, 2, 3, seconds, 1, 2, 3]) : undefined,
    lastMove: step => JSON.stringify({ max_speed_m_s: speeds[step - 1] }) });
  await worker.sew({ left: 35, right: 35 });
  worker.live({ left: 35, right: 35 });
  assert.equal(worker.messages.at(-1).speed, 0.025, "actual velocity takes precedence over zero replay displacement");
  for (let step = 2; step <= 6; step++) {
    await worker.next();
    assert.ok(!worker.messages.some(message => message.type === "rest"), `move ${step} lacks a complete quiet window`);
  }
  await worker.next();
  assert.equal(worker.moves.length, 7);
  assert.equal(worker.messages.at(-1).quiet, true);
});

test("posing stop limits never turn malformed or incomplete velocity evidence into quietness", async () => {
  const receipts = [
    "not JSON",
    "null",
    "[]",
    "0",
    "true",
    "\"bad\"",
    ...[null, [], [0, 0], [-1], ["0"], [null]].map(max_speed_m_s => JSON.stringify({ max_speed_m_s })),
  ];
  for (const lastMove of [...receipts, step => JSON.stringify({ max_speed_m_s: [step > 38 ? 0 : 0.02] })]) {
    const worker = await posingWorker({ failure: "", lastMove });
    await worker.sew({ left: 35, right: 35 });
    worker.live({ left: 35, right: 35 });
    for (let step = 2; step <= 40; step++) await worker.next();
    assert.equal(worker.moves.length, 40);
    assert.equal(worker.messages.at(-1).type, "rest");
    assert.equal(worker.messages.at(-1).quiet, false, "the cap cannot stand in for three qualified quiet moves");
  }
});

test("posing a new target discards the prior quiet window", async () => {
  const worker = await posingWorker({ failure: "", lastMove: JSON.stringify({ max_speed_m_s: [0] }) });
  await worker.sew({ left: 35, right: 35 });
  worker.live({ left: 35, right: 35 });
  worker.live({ left: 40, right: 35 });
  for (let step = 2; step <= 5; step++) {
    await worker.next();
    assert.ok(!worker.messages.some(message => message.type === "rest"));
  }
  await worker.next();
  assert.equal(worker.moves.length, 6, "two 2.5-degree moves must precede three quiet moves at the new pose");
  assert.equal(worker.messages.at(-1).quiet, true);
  assert.equal(worker.messages.at(-1).left, 40);
});

test("pose refusals reuse only the exact engine and input bytes, including across replaced workers", { timeout: 10000 }, async () => {
  const first = await posingWorker();
  await first.sew();
  assert.equal(first.calls.length, 1);
  const receipt = first.messages.at(-1).refusal;
  assert.ok(receipt);
  assert.equal(receipt.source_sha256.body_data, createHash("sha256").update(new Uint8Array([1, 2, 3])).digest("hex"));
  for (const baked of [false, true]) {
    const next = await posingWorker({ failure: "", baked: baked ? receipt : undefined });
    await next.sew(baked ? { recorded: "recorded" } : { previousRefusal: receipt });
    assert.equal(next.calls.length, 0, "reuse must skip the numerical solve");
    assert.equal(next.messages.at(-1).reused, true);
  }
  const stalled = await posingWorker({ failure: "", stalledRecord: true });
  await stalled.sew({ recorded: "recorded" });
  assert.equal(stalled.calls.length, 1, "optional recorded evidence cannot delay the live solve");
  const edits = [
    [{ engine: "b".repeat(64) }, {}], [{ inputs: { body_header: "changed" } }, {}],
    [{ inputs: { body_data: new Uint8Array([1, 2, 4]) } }, {}], [{ inputs: { pattern: "changed" } }, {}],
    [{ inputs: { fit: "changed" } }, {}], [{}, { settings: { spacing_mm: 17 } }],
    [{}, { left: 120 }], [{ noCrypto: true }, {}],
  ];
  for (const [options, request] of edits) {
    const next = await posingWorker({ failure: "", ...options });
    await next.sew({ previousRefusal: receipt, ...request });
    assert.equal(next.calls.length, 1, JSON.stringify([options, request]));
    assert.equal(next.messages.at(-1).type, "sewn");
  }
  for (const change of [r => { delete r.source_sha256; }, r => { r.settings = {}; },
    r => { r.settings = r; }, r => { r.refused = "RuntimeError: out of memory"; }, r => { r.schema = "unknown"; }]) {
    const stale = structuredClone(receipt);
    change(stale);
    const next = await posingWorker({ failure: "" });
    await next.sew({ previousRefusal: stale });
    assert.equal(next.calls.length, 1, "invalid or stamp-only records must run live");
  }
  for (const failure of ["RuntimeError: unreachable", "refused (budget_exceeded): worker budget", "download failed"]) {
    const next = await posingWorker({ failure });
    await next.sew();
    assert.equal(next.messages.at(-1).refusal, undefined, failure);
  }
  const movable = await posingWorker({ failure: "" });
  await movable.sew({ left: 35, right: 35 });
  await movable.sew({ previousRefusal: receipt });
  movable.live({ left: 40, right: 35 });
  movable.stop();
  assert.equal(movable.moves.length, 1, "a fresh-sew refusal must not reject a move from accepted cloth");
});

test("pose engine fingerprints follow actual initialization bytes and threaded fallback", async () => {
  const compressed = new Uint8Array([1, 2, 3]), raw = new Uint8Array([4, 5, 6]);
  const sha = bytes => createHash("sha256").update(bytes).digest("hex");
  for (const failCompressed of [false, true]) for (const noCrypto of [false, true]) {
    const initialized = [];
    const loader = await posingLoader("studio-engine", { wasm: {}, crypto: noCrypto ? undefined : webcrypto,
      fetch: async url => new Response(String(url).endsWith(".gz") ? gzipSync(compressed) : raw),
      init: async ({ module_or_path: source }) => {
        initialized.push(new Uint8Array(source instanceof Response ? await source.arrayBuffer() : source));
        if (failCompressed && initialized.length === 1) throw Error("streaming compile failed");
      },
    });
    await loader.getStudioEngine({ identify: true });
    assert.equal(loader.studioEngineSha256(), noCrypto ? null : sha(failCompressed ? raw : compressed));
    assert.deepEqual(initialized.at(-1), failCompressed ? raw : compressed);
  }
  const single = await posingLoader("studio-engine");
  const safari = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.2 Safari/605.1.15";
  for (const [poolFails, userAgent] of [[false, safari.replace("Version/26.2", "Chrome/143.0.0.0")], [true, ""], [true, safari]]) {
    const pools = [];
    const loader = await posingLoader("studio-engine-threads", {
      self: { crossOriginIsolated: true }, navigator: { hardwareConcurrency: 8, userAgent },
      fingerprintBytes: single.fingerprintBytes, singleSha256: () => "b".repeat(64),
      getSingleThreaded: async ({ identify }) => { assert.equal(identify, true); return {}; },
      fetch: async () => new Response(gzipSync(compressed)),
      threadedModule: { default: async ({ module_or_path: source, memory }) => {
        assert.equal(Object.prototype.toString.call(memory.buffer), "[object SharedArrayBuffer]");
        assert.throws(() => memory.grow(16384 - 1024 + 1), /maximum/i, "the posing room stays within 1 GiB");
        await source.arrayBuffer();
      },
        initThreadPool: async count => { pools.push(count); if (poolFails) throw Error("pool unavailable"); } },
    });
    await loader.getStudioEngine({ identify: true });
    assert.deepEqual(pools, userAgent === safari ? [] : [6], "a pool can block Safari's worker for good, so none starts there");
    assert.equal(loader.studioEngineSha256(), poolFails ? "b".repeat(64) : sha(compressed));
  }
  let attempts = 0;
  const recovering = await posingLoader("studio-engine-threads", {
    self: { crossOriginIsolated: false }, navigator: { hardwareConcurrency: 8 },
    fingerprintBytes: single.fingerprintBytes, singleSha256: () => "c".repeat(64),
    getSingleThreaded: async ({ identify }) => {
      assert.equal(identify, true);
      if (++attempts === 1) throw Error("transient download failure");
      return { recovered: true };
    },
    fetch: async () => new Response(gzipSync(compressed)),
    threadedModule: {},
  });
  await assert.rejects(() => recovering.getStudioEngine({ identify: true }), /transient download failure/);
  assert.deepEqual(await recovering.getStudioEngine({ identify: true }), { recovered: true });
  assert.equal(attempts, 2);
  assert.equal(recovering.studioEngineSha256(), "c".repeat(64));
});

test("every module the isolated posing worker loads carries its embedder policy, or Safari never starts it", async () => {
  const site = new URL("../public/", import.meta.url), headers = await readFile(new URL("_headers", site), "utf8");
  const covered = [...headers.matchAll(/^(\/\S+)\n(?: {2}.*\n)*? {2}Cross-Origin-Embedder-Policy: require-corp$/gm)].map(([, path]) => path);
  const has = path => covered.some(rule => rule.endsWith("*") ? path.startsWith(rule.slice(0, -1)) : rule === path);
  assert.ok(has("/studies/pose/"));
  const loaded = new Set(["/labs/pose-worker.mjs"]);
  for (const path of loaded) { // a Set's loop reaches what is added during it
    assert.ok(has(path), `${path} needs the embedder policy in public/_headers`);
    if (!path.startsWith("/labs/")) continue; // the engine builds are generated, and all of /workbench/ has the policy
    const source = await readFile(new URL("." + path, site), "utf8");
    for (const [, name] of source.matchAll(/^(?:import|export) .*from "(.+)";$/gm)) loaded.add(new URL(name, "https://example.test" + path).pathname);
    for (const [, name] of source.matchAll(/await import\("(.+)"\)/g)) loaded.add(new URL(name, "https://example.test" + path).pathname);
  }
  assert.deepEqual([...loaded].sort(), ["/labs/pose-worker.mjs", "/labs/studio-engine-threads.mjs", "/labs/studio-engine.mjs",
    "/workbench/pkg-threads/ftx_wasm.js", "/workbench/pkg/ftx_wasm.js"]);
});

test("pose refusal cache is bounded and a terminated worker cannot reply into a replacement pose", async () => {
  const workers = [], replies = [];
  const sandbox = {
    Float32Array, performance, alive: true, BODY: "b", PATTERN: "p", FIT: "f", SEWN: "s", SETTINGS: {}, refusals: new Map(),
    same: (a, b) => !!a && !!b && String(a) === String(b), worker: null, sewing: null, moving: null,
    carry: null, replay: null, clothNow: null, sewn: null, garment: null, opening: null, standIn: null,
    target: null, targetExtra: null, tween: null, ghost: null, form: null, OPENING: "o",
    fabric: { id: "own" }, DEFAULT_MATERIAL: { id: "own" },
    status: { phase: "ready", shown: [135, 135] }, publish() {},
    Worker: class { constructor() { workers.push(this); } postMessage() {} terminate() {} },
    onWorker: event => replies.push(event.data),
  };
  await posingRoomFunctions(["sew"], sandbox);
  sandbox.sew([135, 135]);
  sandbox.sew([35, 35]);
  sandbox.sew([135, 135]);
  workers[0].onmessage({ data: { type: "failed", left: 135, right: 135 } });
  workers[0].onerror({ message: "late old error" });
  assert.equal(replies.length, 0);
  assert.equal(sandbox.status.phase, "sewing");
  workers[2].onmessage({ data: { type: "progress" } });
  assert.equal(replies.length, 1);
  await posingRoomFunctions(["onWorker"], sandbox);
  for (let i = 0; i < 130; i++) {
    sandbox.sewing = [i, 35];
    sandbox.onWorker({ data: { type: "failed", left: i, right: 35, refusal: { id: i }, message: "synthetic" } });
  }
  assert.equal(sandbox.refusals.size, 128);
  assert.equal(sandbox.refusals.has("0-35"), false);
  assert.equal(sandbox.refusals.has("129-35"), true);
  assert.equal(sandbox.status.sewingSince, undefined);
});
