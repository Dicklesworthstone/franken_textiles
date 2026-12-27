// Drives web/ in headless Chromium: a round per program (chart body), the tape form, a refusal, and with
// --model a fold-up per garment, compared byte for byte with `ftx drape` on the same round's documents.
//
//   tools/build_web.sh && cargo build --release -p ftx-cli
//   NODE_PATH=$(npm root -g) node tools/check_web.cjs [--model PATH.ftxbody] [--ftx target/release/ftx]
//   node tools/check_web.cjs --viewer /path/to/fold_viewer.html   # offline file:// rendering and controls
//   node tools/check_web.cjs --model PATH.ftxbody --timings 20   # browser timing lane; no native comparison
//   node tools/check_web.cjs --calibration-sheets NATIVE_DIR  # six local downloads, without page JavaScript
//   node tools/check_web.cjs --generated-calibration-sheets NATIVE_DIR  # actual WASM generation/replay
//   node tools/check_web.cjs --web-dir STAGED_WEB   # retained build with the same page/worker assets
//   node tools/check_web.cjs --alterations --ftx /path/to/ftx   # add --model PATH.ftxbody to fold both saved cuts
//
// Needs Playwright with its Chromium (npm i -g playwright && npx playwright install chromium).
const { chromium } = require(process.env.FTX_PLAYWRIGHT_MODULE || "playwright");
const { spawn, spawnSync, execFileSync } = require("child_process");
const crypto = require("crypto");
const fs = require("fs");
const os = require("os");
const path = require("path");
const { pathToFileURL } = require("url");
const { performance } = require("perf_hooks");

const arg = (name) => { const i = process.argv.indexOf(name); return i > 0 ? process.argv[i + 1] : null; };
const root = path.resolve(__dirname, "..");
const webDir = path.resolve(arg("--web-dir") || path.join(root, "web"));
const model = arg("--model");
const acceptedFit = arg("--accepted-fit"), acceptedMeasurements = arg("--accepted-measurements");
const standalone = arg("--viewer");
const calibrationSheets = arg("--calibration-sheets");
const generatedSheets = arg("--generated-calibration-sheets");
const evidenceReplay = arg("--measurement-evidence");
const bodyCheckReplay = arg("--body-check");
const traceEdits = process.argv.includes("--trace-edits");
const alterations = process.argv.includes("--alterations");
const timingArg = arg("--timings");
const timingRuns = Number(timingArg || 0);
if (process.argv.includes("--body-check") && (!bodyCheckReplay || model || evidenceReplay || standalone || timingArg)) {
  throw Error("--body-check needs a native capture directory and runs separately from drape/evidence/timing checks");
}
if ((acceptedFit || acceptedMeasurements) && (!model || !acceptedFit || !acceptedMeasurements || standalone || timingArg)) {
  throw Error("accepted-fit checks need --model, --accepted-fit and --accepted-measurements; run separately from timing/viewer checks");
}
if (process.argv.includes("--timings") && (!model || standalone || !/^[1-9][0-9]*$/.test(timingArg || "") || timingRuns > 100)) {
  throw Error("--timings needs --model and an integer run count from 1 to 100; it is separate from --viewer");
}
if (process.argv.includes("--calibration-sheets") && (!calibrationSheets || model || standalone || timingArg)) {
  throw Error("--calibration-sheets needs a native capture directory and runs separately from model/viewer/timing checks");
}
if (process.argv.includes("--generated-calibration-sheets") && (!generatedSheets || calibrationSheets || model || standalone || timingArg)) {
  throw Error("--generated-calibration-sheets needs its native capture directory and runs separately");
}
const userAgent = "OpenAI File Downloader, XaiImageApiFetch/1.0";
const ftx = arg("--ftx") || path.join(root, "target/release/ftx");
const sha = (b) => crypto.createHash("sha256").update(b).digest("hex");
let failed = 0;
const check = (ok, what) => { console.log(`${ok ? "ok  " : "FAIL"} ${what}`); if (!ok) failed++; };

async function directAlterations(browser, origin) {
  const assert = require("node:assert/strict");
  const context = await browser.newContext({ userAgent, acceptDownloads: true });
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "ftx-browser-alterations-"));
  const errors = [], requests = [];
  context.on("request", r => requests.push({url:r.url(),method:r.method()}));
  await context.route("**/worker.js", async route => {
    const response = await route.fetch();
    await route.fulfill({response,body:"const NativeDate=Date;globalThis.Date=class extends NativeDate {constructor(...a){super(...(a.length?a:[2026,9,13,12,0]));}};\n"+await response.text()});
  });
  if (process.env.FTX_WASM_PKG) await context.route("**/pkg/*", async route => {
    const name = path.basename(new URL(route.request().url()).pathname);
    assert.ok(["ftx_wasm.js","ftx_wasm_bg.wasm"].includes(name));
    await route.fulfill({path:path.join(process.env.FTX_WASM_PKG,name),contentType:name.endsWith(".wasm")?"application/wasm":"text/javascript"});
  });
  await context.addInitScript(() => {
    const Original = Worker;
    window.Worker = class extends Original {
      constructor(...args) {super(...args);this.addEventListener("message", e => {
        if (e.data.res && (e.data.type === "result" || e.data.type === "alterTrial")) {
          const {basis,validation,exports}=e.data.res;
          if(e.data.type==="result") {
            window.__lastAlterationSource = e.data.alterationSources?.pattern;
            window.__checkedCut={basis,validation,exports};
          } else if(window.__holdPreview) {
            e.stopImmediatePropagation();window.__holdPreview=false;window.__heldPreview={worker:this,data:e.data};
          } else window.__previewCut={basis,validation,exports};
        }
        if (e.data.type === "fields") window.__lastFields = e.data;
        if (window.__holdRound && e.data.type === "roundInputs") {
          e.stopImmediatePropagation();window.__heldRound={worker:this,data:e.data};
        }
        if (window.__holdAlter && e.data.type === "altered") {
          e.stopImmediatePropagation();window.__holdAlter=false;window.__heldAlter={worker:this,data:e.data};
        }
        if (window.__holdTrial && e.data.type === "seamTrials") {
          e.stopImmediatePropagation();window.__holdTrial=false;window.__heldTrial={worker:this,data:e.data};
        }
      });}
      postMessage(message,...rest) {
        if (message.type === "run") window.__lastRoundRequest = typeof message.req === "string" ? JSON.parse(message.req) : message.req;
        return super.postMessage(message,...rest);
      }
    };
  });
  const fixture = JSON.parse(fs.readFileSync(path.join(root,"tests/fixtures/oracle/web/webapp.json"),"utf8"));
  const input = fixture.cases.find(c => c.id === "file-pattern-spec").input;
  const pattern = JSON.stringify(input.pattern).replace('"meta":{','"meta":{"source_sequence":18446744073709551615,"signed_probe":-0.0,"float_probe":1.0,');
  const fit = JSON.stringify(input.fit_spec), measurements = JSON.stringify(input.body.measurements);
  fs.writeFileSync(path.join(work,"source.json"),pattern,{flag:"wx"});
  const upload = (tab,id,text) => tab.setInputFiles("#"+id,{name:id+".json",mimeType:"application/json",buffer:Buffer.from(text)});
  const bytes = async (tab,selector) => Buffer.from(await tab.$eval(selector,async a => {
    const data = new Uint8Array(await (await fetch(a.href)).arrayBuffer());
    let text = "";for(let i=0;i<data.length;i+=0x8000)text+=String.fromCharCode.apply(null,data.subarray(i,i+0x8000));
    return btoa(text);
  }),"base64");
  const settled = async tab => {
    await tab.waitForFunction(() => !document.getElementById("results").classList.contains("hidden") || !document.getElementById("errorBox").classList.contains("hidden"),null,{timeout:180000});
    assert.equal(await tab.isVisible("#errorBox"),false,await tab.textContent("#errorText"));
  };
  const round = async (tab,source) => {await upload(tab,"patternFile",source);await tab.click("#go");await settled(tab);};
  const savedZip = tab => bytes(tab,'#resFiles a[download$=".zip"]');
  const archive = buffer => ({name:"round.zip",mimeType:"application/zip",buffer});
  async function reopen(tab,files) {
    const runs=await tab.evaluate(()=>Number(document.body.dataset.runs || 0));
    await tab.setInputFiles("#openRound",files);
    await tab.waitForFunction(n=>Number(document.body.dataset.runs)>n ||
      document.getElementById("openRoundStatus").textContent.startsWith("Could not"),runs,{timeout:90000});
    assert.equal(await tab.textContent("#openRoundStatus"),"");
    await settled(tab);
  }
  // Each workbench loads a full Wasm engine. Open it only when needed.
  async function auditTab() {
    const tab=await context.newPage();tab.on("pageerror", e => errors.push(String(e)));
    await tab.goto(origin+"/?blank=1");await tab.waitForFunction(() => !document.getElementById("go").disabled);
    await tab.check('input[name="program"][value="audit"]');
    await tab.check('input[name="bodyMode"][value="file"]');
    await upload(tab,"measFile",measurements);await upload(tab,"fitFile",fit);
    return tab;
  }
  try {
    const drafted = await context.newPage();drafted.on("pageerror", e => errors.push(String(e)));
    await drafted.addInitScript(() => localStorage.setItem("fab-wb-nappies","true"));
    await drafted.goto(origin+"/?blank=1");await drafted.waitForFunction(() => !document.getElementById("go").disabled);
    await drafted.check('input[name="program"][value="zouave_bolero"]');
    await drafted.check('input[name="bodyMode"][value="chart"]');
    await drafted.setViewportSize({width:390,height:844});
    await drafted.click("#go");await settled(drafted);
    const patternHash=async tab=>sha(Buffer.from(await tab.evaluate(()=>window.__lastAlterationSource)));
    const baseline=await patternHash(drafted),shortZip=await savedZip(drafted);
    // Read the actual PDF page dictionaries, independently of the manifest used by the picker.
    async function printTiles(paper, keep) {
      await drafted.selectOption("#printPaper",paper);
      const pdf=await bytes(drafted,'#resFiles a[download$="_'+paper+'.pdf"]');
      assert.ok(pdf.equals(await bytes(drafted,"#printDownload")));
      const records=Array.from(pdf.toString("latin1").matchAll(/\/FPTile << \/Name \(([A-Z]+\d+)\).*?\/Blank (true|false) >>/g));
      assert.ok(records.length>0);
      assert.equal(records.some(r=>r[2]==="true"),keep);
      const labels=await drafted.locator("#printMap text").allTextContents();
      assert.deepEqual(labels.filter(t=>!t.endsWith("blank")),records.map(([,name,blank],i)=>
        name+" · "+(blank==="true"?"skip ":"p")+(i+2)));
      assert.ok(await drafted.$eval("#homePrint",el=>el.scrollWidth<=el.clientWidth+1));
    }
    await drafted.click("#homePrint summary");
    await drafted.waitForSelector("#printPages");
    const range=()=>drafted.textContent("#printPages");
    await printTiles("A4",false);
    assert.equal(await range(),"2-7");
    const sleeveTile='#printPieces input[value="sleeve.R"]';
    assert.match(await drafted.locator("#printPieces label").filter({hasText:"sleeve.R"}).textContent(),/cut 2 mirrored/);
    await drafted.check(sleeveTile);
    // The sleeve covers A1/B1 and A2/B2. The back covers A2/A3, sharing A2 with it.
    assert.equal(await range(),"2-3, 5-6");
    await drafted.locator("#homePrint").screenshot({path:path.join(work,"sleeve-pages.png")});
    await drafted.check('#printPieces input[value="back"]');
    assert.equal(await range(),"2-3, 5-7");
    await drafted.uncheck(sleeveTile);
    assert.equal(await range(),"5, 7");
    await printTiles("LETTER",false);
    assert.equal(await range(),"5, 8");
    await drafted.click("#printMap path.active");
    assert.equal(await range(),"2-8");
    await drafted.click("#exportSection summary");
    await drafted.check("#exKeepBlank");
    assert.equal(await drafted.locator("#printDownload[href], #printPages, #printMap path").count(),0);
    await drafted.click("#go");await settled(drafted);
    await printTiles("A4",true);
    assert.equal(await range(),"2-6, 8");
    await printTiles("LETTER",true);
    await drafted.uncheck("#exKeepBlank");
    await drafted.click("#go");await settled(drafted);
    await printTiles("A4",false);
    assert.ok(shortZip.equals(await savedZip(drafted)));
    console.log("PASS home-print piece ranges match both PDFs with omitted and retained blanks on a phone");
    await drafted.click("#rollLayout summary");
    assert.equal(await drafted.inputValue("#rollWidth"),"");
    await drafted.fill("#rollWidth","1500");
    await drafted.click("#planRoll");
    await drafted.waitForSelector("#rollPreview[src]");
    assert.ok(await drafted.$eval("#rollPreview",async img=>{await img.decode();return img.naturalWidth>0;}));
    const rollFile=name=>bytes(drafted,'#rollFiles a[download="'+name+'"]');
    const replay=[path.join(work,"roll-pattern.json"),path.join(work,"roll-options.json")];
    for(const file of replay) fs.writeFileSync(file,await rollFile(path.basename(file)),{flag:"wx"});
    const layout=JSON.parse(fs.readFileSync(replay[0]));
    assert.equal(layout.fabric.material.record.properties.width.evidence,"estimate");
    assert.deepEqual(layout.pieces,JSON.parse(await drafted.evaluate(()=>window.__lastAlterationSource)).pieces);
    const plan=JSON.parse(await rollFile("cut-plan.json"));
    assert.equal(plan.rolls[0].placements.length,5); // unfolded back and two pairs
    assert.equal(plan.options.seam_allowance_mm,null);
    assert.deepEqual(plan,JSON.parse(execFileSync(ftx,["materials","cut-plan",...replay,"--json"])).result);
    const pickPlacement=async(marker,instance,copy=0)=>{
      const index=marker.placements.findIndex(p=>p.instance===instance && p.copy===copy);
      assert.ok(index>=0);
      const p=marker.placements[index];
      await drafted.selectOption("#placement",String(index));
      const marks=await drafted.textContent("#placementMarks");
      assert.ok(marks.startsWith(instance+" / copy "+copy));
      for(const mm of [...p.bounds_mm,...p.grain_mm.flat()]) assert.ok(marks.includes(mm.toFixed(1)),marks);
      assert.equal(marks.includes("Turned 180°"),!!p.grain_reversed);
      assert.equal(await drafted.$eval("#rollPreview",async img=>{
        await img.decode();
        return new URL(img.src).hash;
      }),"#piece-"+index);
    };
    const matchSeam=async id=>{
      const option=drafted.locator("#joinSeam option").filter({hasText:id+" · "});
      await drafted.selectOption("#joinSeam",await option.getAttribute("value"));
      return drafted.textContent("#joinWalk");
    };
    await drafted.click("#homePrint summary");
    await pickPlacement(plan.rolls[0],"sleeve.L");
    assert.match(await matchSeam("underarm_L"),/Both edges are on sleeve.L \/ copy 0.*under_f.*under_b/);
    assert.deepEqual(await drafted.locator("#joinWalk figure b").allTextContents(),["A · sleeve.L/under_f","B · sleeve.L/under_b"]);
    const under=await drafted.locator("#joinWalk svg").evaluateAll(s=>s.map(v=>
      [v.querySelector("path").getAttribute("d"),v.querySelector("g path").getAttribute("d")]));
    assert.equal(under[0][0],under[1][0]);
    assert.notEqual(under[0][1],under[1][1]);
    assert.equal(await drafted.isVisible("#joinOther"),false);
    await drafted.click("#findPaper");
    assert.match(await drafted.textContent("#placementPaper"),/sleeve.L .*paper sleeve.R.*Flip the paper/);
    assert.equal(await drafted.locator("#printPieces input:checked").count(),1);
    await drafted.selectOption("#printPaper","A4");
    assert.equal(await range(),"2-3, 5-6");
    assert.match(await matchSeam("armhole_b_L"),/Blue · back \/ copy 0.*sleeve.L\/cap_b.*back\/armhole.L \(reverse\)/);
    await drafted.click("#findPaper");
    assert.equal(await range(),"2-3, 5-7");
    assert.match(await drafted.textContent("#placementPaper"),/Flip the paper.*Trace both halves/);
    await pickPlacement(plan.rolls[0],"back");
    await drafted.click("#findPaper");
    assert.match(await drafted.textContent("#placementPaper"),/Trace both halves/);
    await drafted.uncheck('#printPieces input[value="back"]');
    assert.equal(await drafted.isVisible("#placementPaper"),false);
    const svg=path.join(work,"marker.svg");
    execFileSync(ftx,["materials","cut-svg",...replay,"0",svg]);
    assert.ok((await rollFile("roll.svg")).equals(fs.readFileSync(svg)));
    await drafted.check("#useRemnant");
    assert.equal(await drafted.locator("#placement option").count(),0);
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    await drafted.fill("#remnantId","Blue & 1");
    await drafted.fill("#remnantLength","1000");
    await drafted.click("#addDefect");
    const defect=drafted.locator("#defects input");
    for(const [i,n] of [40,30,45,60].entries()) await defect.nth(i).fill(String(n));
    await drafted.click("#planRoll");
    await drafted.waitForSelector("#planRoll:enabled");
    assert.match(await drafted.textContent("#rollStatus"),/Layout found on Blue & 1 · 5 cut pieces/);
    assert.ok(await drafted.$eval("#rollPreview",async img=>{await img.decode();return img.naturalWidth>0;}));
    await drafted.selectOption("#rollZoom","4");
    assert.ok(await drafted.$eval("#rollViewport",el=>el.scrollWidth>3.9*el.clientWidth &&
      el.scrollHeight>el.clientHeight && Math.abs(el.scrollHeight-el.clientHeight-el.scrollTop)<=1));
    await drafted.locator("#rollViewport").press("ArrowRight");
    await drafted.waitForFunction(()=>document.getElementById("rollViewport").scrollLeft>0);
    assert.ok(await drafted.$eval("#rollLayout",el=>el.scrollWidth<=el.clientWidth+1),"remnant layout fits a phone");
    const [cut,stock,remaining]=["remnant-pattern.json","stock-request.json","residual-stock-request.json"].map(n=>path.join(work,n));
    for(const file of [cut,stock,remaining]) fs.writeFileSync(file,await rollFile(path.basename(file)),{flag:"wx"});
    assert.deepEqual(JSON.parse(fs.readFileSync(cut)).pieces,layout.pieces);
    const inventory=JSON.parse(fs.readFileSync(stock)),residual=JSON.parse(fs.readFileSync(remaining));
    assert.deepEqual(inventory.stocks[0].defects_mm,[[[40,30],[85,30],[85,90],[40,90]]]);
    assert.deepEqual(inventory.stocks[0].grain_mm,[[0,0],[0,1000]]);
    assert.equal(inventory.options.seam_allowance_mm,null);
    assert.equal(inventory.options.boundary_margin_mm,5);
    const nativeStock=(command,input,pattern=cut)=>JSON.parse(execFileSync(ftx,["materials",command,pattern,input,"--json"],{maxBuffer:64*1024*1024})).result;
    assert.deepEqual(JSON.parse(await rollFile("finite-stock-plan.json")),nativeStock("stock-plan",stock));
    assert.deepEqual(residual,nativeStock("stock-residual",stock));
    assert.deepEqual(residual.stocks[0].defects_mm,inventory.stocks[0].defects_mm);
    assert.equal(residual.stocks[0].occupied_mm.length,5);
    const next=nativeStock("stock-plan",remaining).markers[0];
    assert.equal(next.placements.length,5);
    assert.equal(next.occupied_mm.length,5);
    const remnantSvg=path.join(work,"remnant.svg");
    execFileSync(ftx,["materials","stock-svg",cut,stock,"0",remnantSvg]);
    assert.ok((await rollFile("remnant.svg")).equals(fs.readFileSync(remnantSvg)));
    await defect.first().fill("1490");
    assert.equal(await drafted.inputValue("#rollZoom"),"1");
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    assert.equal(await drafted.isVisible("#remnantNote"),false);
    await drafted.click("#planRoll");
    await drafted.locator("#rollStatus").filter({hasText:"Defect 1"}).waitFor();
    await drafted.click("#defects button");
    await drafted.fill("#remnantLength","150");
    await drafted.click("#planRoll");
    await drafted.locator("#rollStatus").filter({hasText:"no checked finite-stock placement"}).waitFor();
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    // On this sheet the same five pieces fit once the search moves earlier placements.
    await drafted.fill("#rollWidth","590");
    await drafted.fill("#remnantLength","705");
    await drafted.fill("#remnantStep","50");
    const tryLayout=async()=>{
      await drafted.click("#planRoll");
      await drafted.waitForSelector("#planRoll:enabled");
      return drafted.textContent("#rollStatus");
    };
    assert.match(await tryLayout(),/no checked finite-stock placement/);
    await drafted.fill("#remnantRetries","1");
    assert.match(await tryLayout(),/backtrack limit/);
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    await drafted.fill("#remnantRetries","100");
    assert.match(await tryLayout(),/placements undone · 59\./);
    const oneWay=JSON.parse(await rollFile("finite-stock-plan.json"));
    assert.equal(oneWay.request.options.backtrack_limit,100);
    assert.equal(oneWay.request.options.grain_reversal_materials,undefined);
    assert.equal(oneWay.markers[0].placements.length,5);
    assert.ok(oneWay.markers[0].placements.every(p=>!p.grain_reversed));
    await drafted.check("#remnantTurn");
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    assert.match(await tryLayout(),/placements undone · 9\. Pieces turned 180° · 1 \(front.R\)/);
    const tight=path.join(work,"tight-pattern.json"),request=path.join(work,"tight-request.json"),turnedSvg=path.join(work,"turned.svg");
    fs.writeFileSync(tight,await rollFile("remnant-pattern.json"),{flag:"wx"});
    fs.writeFileSync(request,await rollFile("stock-request.json"),{flag:"wx"});
    const turned=JSON.parse(await rollFile("finite-stock-plan.json"));
    assert.deepEqual(turned,nativeStock("stock-plan",request,tight));
    assert.deepEqual(turned.request.options.grain_reversal_materials,[turned.markers[0].material.sha256]);
    assert.deepEqual(turned.markers[0].placements.filter(p=>p.grain_reversed).map(p=>p.instance),["front.R"]);
    await pickPlacement(turned.markers[0],"front.R");
    assert.deepEqual(await drafted.locator("#placementMarks td").allTextContents(),
      ["295.0","604.8","295.0","454.8","255.0–420.5","355.0–624.8"]);
    await drafted.locator("#rollSheet").screenshot({path:path.join(work,"turned-piece.png")});
    const highlight=()=>drafted.$eval("#rollPreview",async img=>{
      await img.decode();
      const c=document.createElement("canvas");
      c.width=590; c.height=705;
      const ctx=c.getContext("2d");
      ctx.drawImage(img,0,0,590,705);
      // Inside front.R, clear of the dashed grain arrow at x = 295 mm.
      const [r,g,b]=ctx.getImageData(330,150,1,1).data;
      return r>230 && g>160 && b<110;
    });
    assert.ok(await highlight(),"the chosen front is highlighted in the preview");
    await drafted.selectOption("#placement","");
    assert.equal(await highlight(),false);
    await drafted.selectOption("#rollZoom","4");
    await pickPlacement(turned.markers[0],"front.R");
    assert.ok(await drafted.$eval("#rollViewport",v=>v.scrollLeft>0 && v.scrollTop<v.scrollHeight/2));
    await drafted.click("#findPaper");
    assert.match(await drafted.textContent("#placementPaper"),/Rotate the template 180°/);
    const joinWalk=await matchSeam("armhole_f_R");
    assert.match(joinWalk,/Gold · front.R \/ copy 0.*Blue · sleeve.R \/ copy 0/);
    assert.match(joinWalk,/sleeve.R\/cap_f.*front.R\/armhole \(reverse\).*start → notch 1.*notch 1 → end/);
    assert.match(joinWalk,/Match the start of A to the end of B\. Side A is about 5\.7 mm longer/);
    // The 92 cm chart's sleeve cap starts at the underarm and ends at the shoulder.
    // The front armhole is walked backwards, including its cubic controls.
    const guide=drafted.locator("#joinWalk .sewing");
    const rings=()=>guide.locator("circle:last-child").evaluateAll(cs=>cs.map(c=>
      [Number(c.getAttribute("cx")),Number(c.getAttribute("cy"))].map(n=>+n.toFixed(4))));
    assert.deepEqual(await rings(),[[10.34,9.1777],[0,-9.34]]);
    assert.equal(await guide.locator("g path").count(),4);
    assert.match(await guide.locator("g path").nth(2).getAttribute("d"),/^M0,-9\.34C1\.12679/);
    await guide.locator("input[type=range]").fill("318");
    for (const [i,[x,y]] of (await rings()).entries()) {
      const [u,v]=[[7.3745,6.3177],[2.3317,-12.4092]][i];
      assert.ok(Math.hypot(x-u,y-v)<0.02,"interpolation stays on paired sections");
    }
    await guide.locator("input[type=range]").press("End");
    assert.deepEqual(await rings(),[[1.2832,0],[2.4228,-20.9638]]);
    const pinTitles = box => box.locator("ol li b").allTextContents();
    const pinButton = box => box.getByRole("button",{name:"Mark pin pair"});
    assert.ok(await pinButton(guide).isDisabled());
    await guide.locator(".quarters").click();
    assert.equal((await pinTitles(guide)).length,4);
    assert.equal(await guide.locator("circle.pin").count(),6);
    const armWalk=drafted.locator("#resSeams article").filter({hasText:"armhole_f_R"}).first();
    await drafted.locator("#walkDetails").evaluate(el=>el.open=true);
    await armWalk.locator("summary").click();
    await armWalk.locator(".sewing").waitFor();
    assert.deepEqual(await pinTitles(armWalk),await pinTitles(guide));
    await armWalk.getByRole("button",{name:"Remove pin 2"}).click();
    assert.equal((await pinTitles(guide)).length,3);
    await armWalk.locator("summary").click();
    // The mirrored cap and the left half of the unfolded back both reverse.
    const leftBack=drafted.locator("#resSeams article").filter({hasText:"armhole_b_L"}).first();
    await leftBack.locator("summary").click();
    await leftBack.getByRole("button",{name:"Mark paired notches"}).click();
    assert.equal((await pinTitles(leftBack))[0],"Pin 1 · notch 1 · A 68.8 · B 65.8 mm");
    await leftBack.getByRole("button",{name:"Remove pin 1"}).click();
    await leftBack.locator("summary").click();
    assert.ok(await highlight());
    const sleevePlacement=turned.markers[0].placements.find(p=>p.instance==="sleeve.R");
    assert.ok(await drafted.$eval("#rollPreview",async(img,grain)=>{
      await img.decode();
      const c=document.createElement("canvas");
      c.width=590; c.height=705;
      const ctx=c.getContext("2d");
      ctx.drawImage(img,0,0,590,705);
      const [r,g,b]=ctx.getImageData(grain[0][0]+10,705-(grain[0][1]+grain[1][1])/2,1,1).data;
      return b>235 && g>175 && r<155;
    },sleevePlacement.grain_mm),"matching sleeve is blue");
    await drafted.click("#findPaper");
    assert.equal(await drafted.locator("#printPieces input:checked").count(),2);
    assert.match(await drafted.textContent("#placementPaper"),/front.R.*Rotate the template 180°.*sleeve.R/);
    await drafted.click("#joinOther");
    assert.match(await drafted.textContent("#placementMarks"),/^sleeve.R \/ copy 0/);
    assert.match(await drafted.textContent("#joinWalk"),/Blue · front.R \/ copy 0 · turned 180°/);
    assert.deepEqual(await pinTitles(guide),await pinTitles(armWalk));
    assert.equal(await drafted.isVisible("#placementPaper"),false);
    assert.deepEqual(JSON.parse(await rollFile("residual-stock-request.json")),nativeStock("stock-residual",request,tight));
    execFileSync(ftx,["materials","stock-svg",tight,request,"0",turnedSvg]);
    assert.ok((await rollFile("remnant.svg")).equals(fs.readFileSync(turnedSvg)));
    assert.ok(await drafted.$eval("#rollLayout",el=>el.scrollWidth<=el.clientWidth+1));
    await drafted.fill("#remnantId","Another remnant");
    assert.equal(await drafted.locator("#joinSeam option, #joinWalk article").count(),0);
    assert.equal(await drafted.isVisible("#placementPaper"),false);
    assert.equal(await drafted.isChecked("#remnantTurn"),false);
    await drafted.check('input[name="layoutStock"][value="roll"]');
    assert.equal(await drafted.isVisible("#remnantSearch"),false);
    await drafted.fill("#rollWidth","1500");
    await drafted.fill("#rollCopies","2");
    await tryLayout();
    const pairPlan=JSON.parse(await rollFile("cut-plan.json"));
    await pickPlacement(pairPlan.rolls[0],"front.R",1);
    assert.equal(await drafted.locator("#placement option").count(),11);
    assert.match(await matchSeam("side_R"),/Blue · back \/ copy 1/);
    await drafted.click("#joinOther");
    assert.match(await drafted.textContent("#placementMarks"),/^back \/ copy 1/);
    console.log("PASS same-copy seam partners, single-piece seams, both paper templates and directional walk");
    await drafted.fill("#rollCopies","1");
    await drafted.fill("#rollWidth","100");
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    await drafted.click("#planRoll");
    await drafted.locator("#rollStatus").filter({hasText:"crossgrain"}).waitFor();
    assert.ok(shortZip.equals(await savedZip(drafted)));
    assert.equal(await patternHash(drafted),baseline);
    await drafted.click("#keepFlat");
    assert.equal(await drafted.isVisible("#foldReference"),false,"one cut cannot be its own drape reference");
    await drafted.click("#styleSection summary");
    const style=JSON.parse(await drafted.inputValue("#style"));
    await drafted.fill("#style",JSON.stringify({...style,sleeve_extra:65}));
    assert.equal(await drafted.isVisible("#rollLayout"),false);
    assert.equal(await drafted.locator("#printDownload[href], #printPieces input").count(),0);
    assert.equal(await drafted.textContent("#rollStatus"),"");
    assert.equal(await drafted.isVisible("#flatReference"),true);
    assert.equal(await drafted.locator("#flatComparison tr").count(),0);
    await drafted.click("#go");await settled(drafted);
    const flatRows=tab=>tab.locator("#flatComparison tr").evaluateAll(rows=>rows.map(row=>Array.from(row.cells,c=>c.textContent)));
    const rows=await flatRows(drafted),longZip=await savedZip(drafted);
    assert.ok(await drafted.isVisible("#foldReference") && await drafted.isDisabled("#foldReference"),
      "the kept short sleeve is available for folding once a model is loaded");
    await printTiles("A4",false);
    assert.equal(await drafted.locator("#printPieces input:checked").count(),0);
    const figure=tab=>tab.locator(".paperFigure");
    const pinSleeve=async()=>{
      assert.match(await drafted.textContent("#paperCompare summary"),/1 of 3/);
      assert.equal(await drafted.textContent("#paperPiece option:checked"),"sleeve.R · changed");
      assert.ok(await drafted.$eval("#paperCompare",el=>el.scrollWidth<=el.clientWidth+1));
      await drafted.selectOption("#paperLine","sew");
      await drafted.selectOption("#paperPin","hem_b");
      // Relative to the hem, the solved underarm also moves from -91.777 to -91.727 mm.
      assert.match(await figure(drafted).innerText(),/ua_[bf] \(square\).*y \+50\.05 mm/);
      await drafted.selectOption("#paperPin","top");
      assert.match(await figure(drafted).innerText(),/height \+50 mm/);
      assert.match(await figure(drafted).innerText(),/hem_[bf] \(square\).*y -50 mm/);
      await drafted.check("#paperInclude");
    };
    await pinSleeve();
    // A trial has its own paper controls. Keep the selected comparison, its
    // printable view, pin list and downloads on the checked cut.
    const keptFigure=await drafted.innerHTML("#paperView");
    await drafted.check("#keepChecked");
    await drafted.selectOption("#alterOperation","move");
    await drafted.selectOption("#alterPiece","front");
    await drafted.selectOption("#alterVertex","side_hem");
    await drafted.fill("#alterDy","-12");
    await drafted.locator("#walkDetails").evaluate(e=>e.open=true);
    await armWalk.locator("summary").click();
    await armWalk.locator(".quarters").click();
    const keptPins=await pinTitles(armWalk);
    await drafted.click("#alterPreview");
    await drafted.locator("#trialPaperView svg").waitFor();
    assert.equal(await drafted.textContent("#trialPaperPiece option:checked"),"front.R · changed");
    assert.match(await drafted.innerText("#alterTrial ul"),/side_R · FAIL[\s\S]*side_L · FAIL/);
    assert.match(await drafted.innerText("#alterTrial b.PASS"),/183\/183/);
    await drafted.selectOption("#trialPaperLine","sew");
    await drafted.selectOption("#trialPaperPin","side_hem");
    assert.match(await drafted.innerText("#trialPaperView"),/Sewing line[\s\S]*Trial minus checked/);
    assert.ok(await drafted.$eval("#alterTrial",el=>el.scrollWidth<=el.clientWidth+1));
    assert.match(await drafted.innerText("#alterTrial"),/NOT_CONVERGED/);
    assert.equal(await drafted.innerHTML("#paperView"),keptFigure);
    assert.ok(await drafted.isChecked("#paperInclude"));
    assert.deepEqual(await pinTitles(armWalk),keptPins);
    assert.ok(longZip.equals(await savedZip(drafted)));
    for (let n=3;n>0;n--) await armWalk.getByRole("button",{name:"Remove pin "+n}).click();
    await armWalk.locator("summary").click();
    await drafted.fill("#alterDy","-8");
    assert.equal(await drafted.locator("#alterTrial tr").count(),0);
    await drafted.uncheck("#keepChecked");
    console.log("PASS trial paper, pin and measurement changes stay separate from kept cut, worksheet and ZIP");
    await drafted.click("#paperPages");
    for (const stock of ["LETTER","A4"]) {
      await printTiles(stock,false);
      assert.equal(await drafted.locator("#printPieces input:checked").count(),1);
      assert.ok(await drafted.isChecked(sleeveTile));
      const selected=await range();
      await drafted.uncheck(sleeveTile);
      assert.notEqual(await range(),selected);
      await drafted.check(sleeveTile);
      assert.equal(await range(),selected);
    }
    if (!await drafted.isVisible("#useRemaining")) await drafted.click("#rollLayout summary");
    await drafted.check("#useRemaining");
    assert.ok(await drafted.isDisabled("#planRoll"));
    await drafted.setInputFiles("#remainingFile",remaining);
    await drafted.waitForSelector("#planRoll:enabled");
    assert.match(await drafted.textContent("#remainingInfo"),/Blue & 1 · 1500 × 1000 mm · 5 earlier cuts/);
    await drafted.click("#planRoll");
    await drafted.waitForSelector("#planRoll:enabled");
    assert.match(await drafted.textContent("#rollStatus"),/5 new pieces · 5 earlier cuts excluded/);
    assert.ok((await rollFile("stock-request.json")).equals(fs.readFileSync(remaining)));
    const cut2=path.join(work,"long-cut.json"),svg2=path.join(work,"second.svg");
    fs.writeFileSync(cut2,await rollFile("remnant-pattern.json"),{flag:"wx"});
    const second=JSON.parse(fs.readFileSync(cut2)),remaining2=JSON.parse(await rollFile("residual-stock-request.json"));
    assert.deepEqual(second.pieces,JSON.parse(await drafted.evaluate(()=>window.__lastAlterationSource)).pieces);
    assert.notDeepEqual(second.pieces,layout.pieces);
    assert.deepEqual(remaining2,nativeStock("stock-residual",remaining,cut2));
    assert.equal(remaining2.stocks[0].occupied_mm.length,10);
    assert.deepEqual(remaining2.stocks[0].occupied_mm.slice(0,5),residual.stocks[0].occupied_mm);
    await pickPlacement(JSON.parse(await rollFile("finite-stock-plan.json")).markers[0],"sleeve.R");
    assert.ok(remaining2.stocks[0].occupied_basis.startsWith(residual.stocks[0].occupied_basis+" -> "));
    execFileSync(ftx,["materials","stock-svg",cut2,remaining,"0",svg2]);
    assert.ok((await rollFile("remnant.svg")).equals(fs.readFileSync(svg2)));
    assert.ok(await drafted.$eval("#rollLayout",el=>el.scrollWidth<=el.clientWidth+1));
    const savedText=fs.readFileSync(remaining,"utf8");
    // The old job's quantities and seam override must never silently change this new cut.
    const priorOptions=savedText.replace('"copies":1','"copies":2').replace('"seam_allowance_mm":null','"seam_allowance_mm":8.0');
    assert.equal(JSON.parse(priorOptions).options.seam_allowance_mm,8);
    await upload(drafted,"remainingFile",priorOptions);
    await drafted.click("#planRoll");
    await drafted.waitForSelector("#rollPreview[src]");
    const updated=(await rollFile("stock-request.json")).toString();
    assert.equal(updated.split(',"options":')[0],savedText.split(',"options":')[0]);
    assert.deepEqual(JSON.parse(updated).options,residual.options);
    assert.deepEqual(JSON.parse(await rollFile("residual-stock-request.json")),remaining2);
    // Earlier cut paths stay occupied. Choosing a two-way layout for one cut cannot authorize the next.
    await drafted.fill("#remnantRetries","100");
    await drafted.check("#remnantTurn");
    assert.match(await tryLayout(),/placements undone · 0\. Pieces turned 180° · 0/);
    const savedOptions=(await rollFile("stock-request.json")).toString();
    assert.equal(savedOptions.split(',"options":')[0],savedText.split(',"options":')[0]);
    const reusable=(await rollFile("residual-stock-request.json")).toString();
    const prior=JSON.parse(reusable);
    assert.deepEqual(prior.options.grain_reversal_materials,[residual.stocks[0].material.expected_sha256]);
    assert.equal(prior.options.backtrack_limit,100);
    assert.deepEqual(prior.stocks[0].occupied_mm,remaining2.stocks[0].occupied_mm);
    await upload(drafted,"remainingFile",reusable);
    await drafted.waitForSelector("#planRoll:enabled");
    assert.equal(await drafted.isChecked("#remnantTurn"),false);
    assert.equal(await drafted.inputValue("#remnantRetries"),"");
    assert.match(await drafted.textContent("#remainingInfo"),/10 earlier cuts/);
    await upload(drafted,"remainingFile",savedOptions);
    await drafted.waitForSelector("#planRoll:enabled");
    assert.match(await tryLayout(),/5 earlier cuts excluded/);
    assert.deepEqual(JSON.parse(await rollFile("stock-request.json")).options,residual.options);
    assert.deepEqual(JSON.parse(await rollFile("residual-stock-request.json")),remaining2);
    console.log("PASS bounded remnant search, material-specific half-turns and one-way reuse of saved stock");
    for(const wrong of [savedText.replace('workbench-remnant','workbench-roll'),
        reusable.replace('"backtrack_limit":100','"backtrack_limit":0'),
        reusable.replace(/"grain_reversal_materials":\["[0-9a-f]{64}"\]/,'"grain_reversal_materials":["wrong"]'),
        savedText.replace('"stocks":[','"stocks":[{},'),savedText.replace('"occupied_mm":','"old_mm":')]) {
      await upload(drafted,"remainingFile",wrong);
      await drafted.locator("#remainingInfo").filter({hasText:"Choose the original"}).waitFor();
      assert.ok(await drafted.isDisabled("#planRoll"));
    }
    await upload(drafted,"remainingFile",savedText.replace(residual.stocks[0].material.expected_sha256,"0".repeat(64)));
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    await drafted.click("#planRoll");
    await drafted.waitForSelector("#planRoll:enabled");
    assert.match(await drafted.textContent("#rollStatus"),/digest|sha256|hash|lock/i);
    await drafted.setInputFiles("#remainingFile",stock);
    await drafted.locator("#remainingInfo").filter({hasText:"Choose the original"}).waitFor();
    assert.ok(await drafted.isDisabled("#planRoll"));
    assert.equal(await drafted.locator("#rollFiles a, #rollPreview[src]").count(),0);
    assert.ok(longZip.equals(await savedZip(drafted)));
    assert.deepEqual(rows.find(r=>r[0].startsWith("Finished · Sleeve length"))?.slice(1),
      ["335 IN_BAND","385 HIGH (30 mm above limit)","+50"]);
    assert.deepEqual(rows.find(r=>r[0].startsWith("Flat ease · Sleeve length"))?.slice(1),["15","65","+50"]);
    assert.equal(rows.find(r=>r[0]==="Flat check")[2],"NOT_CONVERGED");
    assert.ok(await drafted.locator("#flatComparison .scroll").first().evaluate(t => t.scrollWidth <= t.clientWidth + 1),
      "the current cut and its failure must be visible on a phone without horizontal scrolling");
    assert.equal(await drafted.isDisabled("#foldGo"),true);
    const worksheet=async (tab,name)=>{
      const waiting=tab.waitForEvent("download");await tab.click("#saveMuslin");
      const file=path.join(work,name+".html");await (await waiting).saveAs(file);
      const sheet=await context.newPage();sheet.on("pageerror",e=>errors.push(String(e)));
      await sheet.setViewportSize({width:390,height:844});
      await sheet.goto(pathToFileURL(file).href);
      assert.ok(await sheet.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      return sheet;
    };
    const sheet=await worksheet(drafted,"two-cuts");
    const diagram=tab=>figure(tab).locator("svg").evaluate(s=>s.outerHTML);
    assert.equal(await diagram(sheet),await diagram(drafted));
    assert.match(await figure(sheet).innerText(),/Both pinned at top/);
    const sleeve=sheet.locator("section").filter({hasText:"Sleeve length"}), readings=sleeve.locator("textarea");
    const copy=await sheet.textContent("body");
    assert.ok(copy.includes(baseline)&&copy.includes(await patternHash(drafted)));
    assert.match(copy,/Vertical distance on sleeve.R from top to hem_f/);
    assert.match(copy,/Ease 0 to 35 mm \(target 15 mm\)/);
    assert.match(copy,/Finished range ≈ 320–355 mm · nominal 335 mm/);
    assert.match(copy,/385 mm · ease 65 mm · 30 mm above limit/);
    assert.doesNotMatch(copy,/fabric-measurements\/1|bootstrap.seed/);
    await readings.first().fill("334,5\n333.5");
    assert.match(await sleeve.textContent(),/n = 2 · range 333.5–334.5 mm · mean 334.0 mm · observed minus predicted -1 mm/);
    assert.match(await sleeve.textContent(),/Observed change unavailable/);
    await readings.last().fill("388\n386");
    assert.match(await sleeve.textContent(),/observed minus predicted \+2 mm/);
    assert.equal(await sleeve.locator(".change").textContent(),"Observed change +53 mm");
    assert.match(await sleeve.innerText(),/Mean ease ≈ \+14 mm · inside range/);
    assert.match(await sleeve.innerText(),/Mean ease ≈ \+67 mm · 32.0 mm above range/);
    assert.match(await sleeve.innerText(),/change minus prediction \+3 mm/);
    const armTape='textarea[aria-label="arm_length body readings in mm"]';
    assert.equal(await sheet.inputValue(armTape),"");
    assert.match(await sheet.innerText("#bodyRecheck"),/shoulder tip over the elbow/);
    assert.match(await sheet.innerText("#bodyRecheck"),/Round basis · CHART_PRIOR/);
    await sheet.fill(armTape,"331,5\n333.5\n335.5");
    assert.match(await sleeve.innerText(),/body term 333.5 mm \(≈ \+13.5 mm from round\) · finished range 333.5–368.5 mm/);
    assert.match(await sleeve.innerText(),/Mean sewn ease \+0.5 mm · inside range. Repeat extremes -2 mm to \+3 mm · readings cross a limit/);
    assert.match(await sleeve.innerText(),/Mean sewn ease \+53.5 mm · 18.5 mm above range/);
    assert.match(await sleeve.innerText(),/Mean ease ≈ \+67 mm · 32.0 mm above range/);
    assert.match(await sleeve.innerText(),/change minus prediction \+3 mm/);
    for (const invalid of ["","0","330\nbad","-1","1e2"]) {
      await sheet.fill(armTape,invalid);
      assert.equal(await sheet.getAttribute(armTape,"aria-invalid"),String(!!invalid));
      assert.doesNotMatch(await sleeve.innerText(),/With new tape/);
      assert.equal(await sleeve.locator(".change").textContent(),"Observed change +53 mm");
    }
    await sheet.fill(armTape,"330\n334");
    const saveSheet=async (tab,name)=>{
      const waiting=tab.waitForEvent("download");await tab.click("#saveCopy");
      const download=await waiting;
      assert.match(download.suggestedFilename(),/^muslin-readings-[a-f0-9]{12}(-[a-f0-9]{12})?\.html$/);
      const file=path.join(work,name+".html");await download.saveAs(file);
      const saved=await context.newPage();saved.on("pageerror",e=>errors.push(String(e)));
      await saved.setViewportSize({width:390,height:844});await saved.goto(pathToFileURL(file).href);
      assert.ok(await saved.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
      return saved;
    };
    const hostile="\n</textarea><img src=x onerror=alert(1)> & <script>throw Error(1)</script>";
    await sheet.fill("#notes",hostile);
    const resumed=await saveSheet(sheet,"resumed");
    assert.equal(await diagram(resumed),await diagram(sheet));
    const edited=resumed.locator("section").filter({hasText:"Sleeve length"});
    assert.equal(await resumed.locator("img").count(),0);
    assert.equal(await resumed.locator("script").count(),1);
    assert.equal(await resumed.inputValue("#notes"),hostile);
    assert.equal(await resumed.inputValue(armTape),"330\n334");
    assert.match(await edited.innerText(),/Mean sewn ease \+55 mm/);
    assert.equal(await edited.locator("textarea").first().inputValue(),"334,5\n333.5");
    assert.match(await edited.innerText(),/change minus prediction \+3 mm/);
    await edited.locator("textarea").last().fill("319\n355.05\n356\n334");
    assert.match(await edited.innerText(),/1 below, 1 inside, 1 above, 1 near a limit/);
    assert.match(await edited.innerText(),/Current · HIGH/);
    await edited.locator("textarea").last().fill("355");
    assert.match(await edited.innerText(),/near a limit, check rounding/);
    await edited.locator("textarea").last().fill("317");
    assert.match(await edited.innerText(),/Mean ease ≈ -3 mm · 3.0 mm below range/);
    await edited.locator("textarea").last().fill("317\nbad");
    assert.equal(await edited.locator(".response").textContent(),"");
    assert.doesNotMatch(await edited.locator(".tape-result").last().textContent(),/Mean sewn ease/);
    const draft=await saveSheet(resumed,"partial");
    const row=draft.locator("section").filter({hasText:"Sleeve length"});
    assert.equal(await row.locator("textarea").last().inputValue(),"317\nbad");
    assert.match(await row.innerText(),/Invalid reading/);
    assert.match(await row.innerText(),/Observed change unavailable/);
    assert.equal(await draft.inputValue("#notes"),hostile);
    await draft.close();await resumed.close();
    await sheet.fill("#notes","Synthetic <test> & instrument note");
    await sheet.emulateMedia({media:"print"});
    assert.ok(await figure(sheet).isVisible());
    assert.equal(await sheet.isVisible("#saveCopy"),false);
    assert.equal(await sheet.isVisible("#written"),true);
    assert.equal(await sheet.textContent("#written"),"Synthetic <test> & instrument note");
    assert.equal(await readings.first().isVisible(),false);
    assert.equal(await sheet.isVisible(armTape),false);
    assert.match(await sheet.innerText("#bodyRecheck"),/330 \/ 334/);
    assert.match(await sleeve.innerText(),/Mean sewn ease \+55 mm/);
    assert.match(await sleeve.innerText(),/334,5 \/ 333.5/);
    await sheet.emulateMedia({media:"screen"});
    for(const invalid of ["0","-1","390\nwrong","Infinity"]){
      await readings.last().fill(invalid);
      assert.equal(await readings.last().getAttribute("aria-invalid"),"true");
      assert.equal(await sleeve.locator(".change").textContent(),"Observed change unavailable");
    }
    await sheet.reload();assert.equal(await readings.last().inputValue(),"");await sheet.close();
    const tapeDraft=await context.newPage();
    await tapeDraft.goto(origin+"/?blank=1");await tapeDraft.waitForFunction(()=>!document.getElementById("go").disabled);
    await tapeDraft.check('input[name="bodyMode"][value="chart"]');
    for(const program of ["fez","zouave_trousers"]){
      await tapeDraft.check('input[name="program"][value="'+program+'"]');
      await tapeDraft.click("#go");await settled(tapeDraft);
      assert.match(await tapeDraft.textContent("#resBasis"),
        program==="fez" ? /sim: not applicable/ : /sim: not run yet \(“Fold it up on the selected body”, below\)/);
      const one=await worksheet(tapeDraft,program);
      if(program==="fez"){
        await one.fill('textarea[aria-label="head body readings in mm"]',"490\n510");
        const results=await one.locator(".tape-result").allTextContents();
        assert.equal(results.length,2);
        assert.match(results[0],/body term 500.0 mm/);
        assert.match(results[1],/body term 159.2 mm/);
      }else{
        await one.fill('textarea[aria-label="waist_height body readings in mm"]',"560");
        const leg=one.locator("section").filter({hasText:"leg_blouse"});
        const offset=Number(await leg.getAttribute("data-offset"));
        assert.ok(offset<0);
        assert.ok((await leg.innerText()).includes("body term "+(560+offset).toFixed(1)+" mm"));
      }
      await one.close();
    }
    await tapeDraft.close();
    // An adult is off the children's chart: every reading is asked for, no box shows a chart value, and the refusal
    // names what the adult survey does not cover and says what to do.
    const adults=await browser.newContext({userAgent});
    const adult=await adults.newPage();adult.on("pageerror", e => errors.push(String(e)));
    await adult.goto(origin+"/?blank=1");await adult.waitForFunction(()=>!document.getElementById("go").disabled);
    await adult.check('input[name="program"][value="zouave_bolero"]');
    await adult.check('input[name="bodyMode"][value="tape"]');
    await adult.locator('#tapeRows input[data-name="chest"]:not([placeholder=""])').waitFor();
    assert.ok(await adult.isVisible("#onChart") && !await adult.isVisible("#offChart"));
    await adult.fill("#age","360");await adult.fill("#stature","165");await adult.locator("#stature").blur();
    await adult.locator("#offChart").waitFor();assert.ok(!await adult.isVisible("#onChart"));
    for (const name of ["chest","hand_pass","neck_base"]) {
      assert.equal(await adult.getAttribute('#tapeRows input[data-name="'+name+'"]',"placeholder"),"");
    }
    await adult.fill('#tapeRows input[data-name="chest"]',"90");await adult.click("#go");
    await adult.locator("#errorBox:not(.hidden)").waitFor();
    assert.match(await adult.textContent("#errorText"),/^missing measurements 'shoulder_slope_deg', .*Use a fitted body/s);
    assert.ok(!await adult.isVisible("#draftFromBody"));await adult.click("#toFittedBody");
    assert.ok(await adult.isVisible("#draftFromBody"));
    // The default elastic slid on two of three taller test bodies, so tall trousers say so before a drape of many minutes.
    const tall={waist:74,hip:97,outseam:103,body_rise:26.5,total_crotch_length:69,calf:36,foot_pass:32,thigh:56,inseam:76,
      belly_depth:21.5,head:55.5,neck_base:37,shoulder_length:12.2,shoulder_slope_deg:21,back_neck_to_waist:40.5,
      armscye_depth:20.5,arm_length:58.5,waist_height:103,crotch_height:76,knee_height:45,hip_width:34.5,chest:90,
      chest_width:28.5,chest_depth:22.5,waist_width:26.5,upper_arm:28};
    await adult.check('input[name="program"][value="zouave_trousers"]');
    await adult.locator('#tapeRows input[data-name="outseam"]').waitFor();
    for (const [name,value] of Object.entries(tall)) await adult.fill('#tapeRows input[data-name="'+name+'"]',String(value));
    await adult.click("#go");await adult.locator("#foldBox:not(.hidden)").waitFor();
    assert.ok(await adult.isVisible("#elasticHint"));await adult.click("#elasticFirm");
    assert.equal(await adult.inputValue("#drapeElasticEa"),"45");assert.ok(!await adult.isVisible("#elasticHint"));
    await adult.fill("#drapeElasticEa","15");assert.ok(await adult.isVisible("#elasticHint"));
    assert.ok(await adult.isVisible("#meshHint"));await adult.click("#meshCoarse");
    assert.equal(await adult.inputValue("#drapeSpacing"),"18");assert.ok(!await adult.isVisible("#meshHint"));
    await adult.fill("#drapeSpacing","12");assert.ok(await adult.isVisible("#meshHint"));
    await adult.check('input[name="bodyMode"][value="chart"]');await adult.fill("#stature","110");
    await adult.locator("#stature").blur();await adult.click("#go");await adult.locator("#foldBox:not(.hidden)").waitFor();
    assert.ok(!await adult.isVisible("#elasticHint") && !await adult.isVisible("#meshHint"));
    console.log("PASS tall trousers offer the firm elastic and the coarser mesh before the drape; a child's offer neither");
    await adults.close();
    console.log("PASS an adult's tape form lists every reading without a chart value and names the fitted-body way out");
    console.log("PASS private printable muslin worksheet matches both source patterns and independently recomputes signed changes");
    // Packing the same pieces on different shelves only changes their translations.
    await drafted.fill("#style",JSON.stringify(style));
    assert.equal(await drafted.locator("#paperCompare").count(),0);
    await drafted.fill("#exLayout","900");
    await drafted.click("#go");await settled(drafted);
    assert.match(await drafted.textContent("#paperCompare summary"),/0 of 3/);
    assert.equal(await drafted.isVisible("#foldReference"),false,"a different page layout keeps the same pattern");
    await drafted.fill("#exSa","15");
    await drafted.click("#go");await settled(drafted);
    assert.match(await drafted.textContent("#paperCompare summary"),/3 of 3/);
    assert.match(await figure(drafted).innerText(),/Changed paths · cut, notches/);
    await drafted.selectOption("#paperLine","sew");
    assert.match(await figure(drafted).innerText(),/width 0 mm · height 0 mm/);
    assert.equal(await drafted.isChecked("#paperInclude"),false);
    await drafted.check("#exUnfold");await drafted.click("#go");await settled(drafted);
    assert.equal(await drafted.locator("#paperPages, .paperFigure").count(),0);
    assert.match(await drafted.textContent("#paperCompare"),/fold settings/);
    await drafted.uncheck("#exUnfold");await drafted.fill("#exSa","");await drafted.fill("#exLayout","");
    await drafted.fill("#style",JSON.stringify({...style,sleeve_extra:65}));
    console.log("PASS sleeve registration, current PDF selection, packing changes, allowances and mismatched folds");
    await drafted.fill("#stature","96");await drafted.click("#go");await settled(drafted);
    const changedMeasurements=await savedZip(drafted);
    assert.match(await drafted.textContent("#flatComparison"),/measurements/);
    assert.equal(await drafted.isVisible("#foldReference"),false);
    assert.equal(await drafted.locator("#paperCompare").count(),0);
    assert.deepEqual(await flatRows(drafted),[]);
    assert.equal(await drafted.isVisible("#saveMuslin"),false);
    await drafted.fill("#stature","92");await drafted.click("#go");await settled(drafted);
    assert.ok(await drafted.isVisible("#foldReference"),"restoring the original wearer reconnects the kept cut");
    await drafted.click("#forgetFlat");
    assert.equal(await drafted.isVisible("#foldReference"),false);
    await drafted.fill("#style",JSON.stringify(style));
    await drafted.check('input[name="bodyMode"][value="tape"]');
    await drafted.waitForFunction(() => window.__lastFields?.program === "zouave_bolero");
    await drafted.fill('#tapeRows input[data-name="chest"]',"53");
    await drafted.click("#go");await settled(drafted);
    const bodyBefore = await drafted.evaluate(() => window.__lastRoundRequest.body);
    assert.equal(bodyBefore.nappies,false);assert.equal(await drafted.isChecked("#nappies"),true);
    const fieldsBefore = await drafted.$$eval("#tapeRows input", nodes => nodes.map(n=>n.dataset.name));
    await drafted.click("#keepFlat");
    await drafted.selectOption("#alterOperation","move");await drafted.selectOption("#alterPiece","front");
    await drafted.selectOption("#alterVertex","side_hem");await drafted.fill("#alterDy","-1");
    await drafted.click("#alterApply");await settled(drafted);
    const walked=(await flatRows(drafted)).find(r=>r[0].includes("side_R · A"));
    assert.ok(walked && Number(walked[3])>0,"moving the side hem lengthens its walked seam");
    assert.ok(await drafted.isVisible("#foldReference"));
    await drafted.click("#undoAlter");await settled(drafted);
    assert.equal(await drafted.isVisible("#foldReference"),false);
    assert.equal((await flatRows(drafted)).find(r=>r[0].includes("side_R · A"))[3],"0");
    assert.match(await drafted.textContent("#paperCompare summary"),/0 of 3/);
    await drafted.click("#forgetFlat");
    assert.equal(await drafted.isVisible("#flatReference"),false);
    assert.deepEqual(await flatRows(drafted),[]);
    console.log("PASS flat cut comparison, failed sleeve, measurement mismatch, tape seam walk and undo without a model");
    assert.deepEqual(await drafted.evaluate(() => window.__lastRoundRequest.body),bodyBefore,"Adopting a draft preserves the complete live tape-body request");
    assert.deepEqual(await drafted.$$eval("#tapeRows input",nodes=>nodes.map(n=>n.dataset.name)),fieldsBefore);
    assert.equal(await drafted.isVisible("#nappyBox"),false);
    await drafted.reload();
    await drafted.waitForSelector("#openRound:enabled");
    await reopen(drafted,archive(longZip));
    const currentHash=await patternHash(drafted);
    assert.ok(await drafted.locator("#resPoints .HIGH").first().evaluate(cell => {
      const box=cell.getBoundingClientRect(),scroll=cell.closest(".scroll");
      return box.width>0 && box.right<=innerWidth && scroll.scrollWidth<=scroll.clientWidth+1;
    }),"the failed measurement must be readable on a phone");
    await drafted.setInputFiles("#compareSaved",archive(changedMeasurements));
    await drafted.waitForFunction(()=>document.getElementById("compareSavedStatus").textContent.includes("measurements"));
    assert.equal(await drafted.isVisible("#flatReference"),false);
    assert.equal(await drafted.isVisible("#foldReference"),false);
    assert.ok(longZip.equals(await savedZip(drafted)));
    await drafted.setInputFiles("#compareSaved",archive(shortZip));
    await drafted.waitForSelector("#flatComparison tr:nth-child(2)");
    assert.deepEqual(await flatRows(drafted),rows);
    assert.ok(await drafted.isVisible("#foldReference") && await drafted.isDisabled("#foldReference"));
    assert.equal(await drafted.isVisible("#sundressFold"),false);
    assert.equal(await patternHash(drafted),currentHash);
    await pinSleeve();
    const again=await worksheet(drafted,"reopened");
    assert.ok(fs.readFileSync(path.join(work,"reopened.html")).equals(fs.readFileSync(path.join(work,"two-cuts.html"))));
    await again.close();
    const defaults={self_contact_mm:2,two_start:false,arm_abduction_deg:35,legs:"standing",
      leg_fraction:1,max_settle_steps:0};
    const customSettings={...defaults,step_s:1/24,sew_steps:12,drape_steps:12,newton_tol_m_s:0.001};
    const restore=async (settings,expected)=>{
      await drafted.setInputFiles("#foldSettingsFile",{name:"fold-settings.json",mimeType:"application/json",
        buffer:Buffer.from(JSON.stringify(settings))});
      await drafted.locator("#foldSettingsStatus").filter({hasText:expected}).waitFor();
    };
    await restore({...defaults,arm_pose:{left_abduction_deg:33,right_abduction_deg:40},
      skinning:"dqs",legs:"seated",leg_fraction:0.4,hip_abduction_deg:6,elastic_ea_n:45,spacing_mm:18,time_subdivision:{max_halvings:2,max_trials:64}},/Loaded/);
    assert.equal(await drafted.inputValue("#drapeArmRight"),"40");
    assert.equal(await drafted.inputValue("#drapeElasticEa"),"45");
    assert.equal(await drafted.inputValue("#drapeSpacing"),"18");
    await restore({...defaults,elastic_ea_n:-1},/Elastic stiffness/);
    await restore({...defaults,spacing_mm:6},/Mesh spacing/);
    assert.equal(await drafted.inputValue("#drapeElasticEa"),"45");
    assert.equal(await drafted.inputValue("#drapeSpacing"),"18");
    assert.ok(await drafted.isDisabled("#bodyArmDeg"));
    assert.equal(await drafted.inputValue("#drapeSkinning"),"dqs");
    await restore({...defaults,mesh:{cvt_iterations:100}},/cvt_iterations/);
    assert.equal(await drafted.inputValue("#drapeLegFraction"),"0.4");
    await restore({...defaults,hip_abduction_deg:"6"},/incomplete/);
    assert.equal(await drafted.inputValue("#drapeHipDeg"),"6");
    await restore({...defaults,bodyFitConsent:true},/Unsupported fold setting/);
    assert.equal(await drafted.isChecked("#bodyFitConsent"),false);
    const {max_settle_steps:fixed,...asNeeded}=defaults;
    await restore(asNeeded,/Loaded/);
    assert.equal(await drafted.inputValue("#maxSettleSteps"),"");
    await restore(customSettings,/Loaded/);
    assert.equal(await drafted.inputValue("#maxSettleSteps"),String(fixed));
    assert.equal(await drafted.inputValue("#drapeDrapeSteps"),"12");
    assert.ok(await drafted.isEnabled("#bodyArmDeg") && await drafted.isDisabled("#timeMaxTrials"));
    assert.equal(await drafted.inputValue("#drapeSkinning"),"lbs");
    assert.equal(await drafted.inputValue("#drapeLegs"),"standing");
    assert.equal(await drafted.inputValue("#drapeHipDeg"),"0");
    assert.equal(await drafted.inputValue("#drapeElasticEa"),"15");
    assert.equal(await drafted.inputValue("#drapeSpacing"),"12");
    assert.ok(await drafted.isDisabled("#foldReference") && longZip.equals(await savedZip(drafted)));
    console.log("PASS fold settings restore editable controls before body selection and refuse partial or unrelated changes");
    if (model) {
      await drafted.setInputFiles("#bodyFile",model);
      for (const button of ["#foldGo","#foldReference"]) {
        await drafted.locator(button+":enabled").waitFor({timeout:120000});
        await drafted.click(button);
        await drafted.locator('#foldSummary a[download$="sim_report.json"], #errorBox:not(.hidden)').first().waitFor({timeout:900000});
        assert.ok(!await drafted.isVisible("#errorBox"),await drafted.textContent("#errorText"));
      }
      await drafted.locator("#compareDrapes:enabled").waitFor();
      const settings=prefix=>bytes(drafted,'a[download="'+prefix+'fold-settings.json"]');
      assert.deepEqual(await settings("reference-"),await settings(""));
      assert.deepEqual(JSON.parse(await settings("")),customSettings);
      const comparison=drafted.locator("#cutComparison tr");
      assert.deepEqual(await comparison.filter({hasText:"Flat check"}).locator("td").allTextContents(),
        ["CONVERGED","NOT_CONVERGED",""]);
      assert.equal(await comparison.filter({hasText:"Finished · Sleeve length"}).locator("td").last().textContent(),"+50");
      await drafted.click("#compareDrapes");
      const viewer=drafted.frameLocator("#foldView");
      await viewer.locator("#comparison").waitFor();
      assert.match(await drafted.textContent("#pairViewHint"),/No shared waist reading/);
      const changes=await viewer.locator("#comparison td").allTextContents();
      assert.equal(changes.at(-2),"—","the open front has no centreline reading");
      assert.ok(Number.isFinite(Number(changes.at(-1))),"the back has a comparable gap inside the jacket");
      await viewer.locator("#showReference").check();
      const both=await worksheet(drafted,"both-folds");
      assert.equal(await both.locator("#predictedFold").count(),1);
      assert.doesNotMatch(await both.textContent("#predictedFold"),/No matching fold/);
      const poses=both.locator("#predictedFold article p").filter({hasText:"Simulated pose"});
      const angle=customSettings.arm_abduction_deg+"°";
      const pose="Simulated pose · Straight arms · abduction left "+angle+", right "+angle+
        " · hands open · legs standing · pose fraction 1 · hip abduction per leg 0°";
      assert.deepEqual(await poses.allTextContents(),[pose,pose]);
      await both.emulateMedia({media:"print"});
      assert.ok(await poses.first().isVisible() && await poses.last().isVisible());
      await both.close();
      assert.ok(longZip.equals(await savedZip(drafted)));
      const held=await drafted.getAttribute("#foldView","src");
      await restore({...defaults,drape_steps:512},/512-step/);
      assert.equal(await drafted.getAttribute("#foldView","src"),held);
      await restore(JSON.parse(await settings("reference-")),/Loaded/);
      assert.equal(await drafted.getAttribute("#foldView","src"),null);
      assert.equal(await drafted.locator("#foldSummary a, #heldDownloads a").count(),0);
      assert.ok(await drafted.isEnabled("#foldReference") && longZip.equals(await savedZip(drafted)));
      await drafted.click("#forgetFlat");
      assert.equal(await drafted.isVisible("#foldReference"),false);
      assert.equal(await drafted.locator("#heldDownloads a").count(),0);
      console.log("PASS two saved boleros run the same custom fold with separate predictions, downloads and shared camera");
    }
    const stillKept=await drafted.isVisible("#flatReference");
    await drafted.selectOption("#alterOperation","move");await drafted.selectOption("#alterPiece","front");
    await drafted.selectOption("#alterVertex","side_hem");await drafted.fill("#alterDy","-1");
    await drafted.click("#alterApply");await settled(drafted);
    assert.notEqual(await patternHash(drafted),currentHash);
    assert.equal(await drafted.isVisible("#foldReference"),stillKept,"only an unforgotten saved cut follows an edit");
    await drafted.click("#undoAlter");await settled(drafted);
    assert.ok(longZip.equals(await savedZip(drafted)),"a reference read never replaces the worker's editable cut");
    console.log("PASS saved references recheck both cuts, reject a different wearer, reproduce the worksheet and preserve edit and undo");
    await drafted.close();
    console.log("PASS drafted garment alteration preserves tape fields and a previously hidden nappy preference");
    let manual=await auditTab();
    const oldCache=JSON.parse(measurements);
    await round(manual,fs.readFileSync(replay[0],"utf8"));
    assert.ok(await manual.isVisible("#rollNeedsMaterials"));
    assert.equal(await manual.isVisible("#rollLayout"),false);
    oldCache.fused.arm_length.value_mm=999;
    const sourceFiles=[["measurements.json",JSON.stringify(oldCache)],["pattern.json",pattern],["fit_spec.json",fit]]
      .map(([name,raw])=>({name,mimeType:"application/json",buffer:Buffer.from(raw)}));
    await reopen(manual,sourceFiles);
    assert.match(await manual.locator("#resPoints tr").filter({hasText:"Sleeve length"}).textContent(),/320/);
    const saved=await savedZip(manual), original=await patternHash(manual);
    await manual.reload();await manual.waitForSelector("#openRound:enabled");
    await manual.setInputFiles("#supplementalFiles",sourceFiles[0]);
    await manual.evaluate(()=>document.getElementById("supplementalConsent").checked=true);
    await reopen(manual,archive(saved));
    assert.equal(await manual.isChecked('input[name=bodyMode][value=file]'),true);
    assert.equal(await manual.isChecked("#supplementalConsent"),false);
    assert.equal(await manual.$eval("#supplementalFiles",el=>el.files.length),0);
    assert.equal(await patternHash(manual),original);
    assert.ok(saved.equals(await savedZip(manual)),"source trio and reopened ZIP yield identical fresh exports at a fixed time");
    assert.match(await manual.$eval("#patternFile",el=>el.files[0].text()),/18446744073709551615/);
    const corrupt=Buffer.from(saved);
    const directory=corrupt.readUInt32LE(corrupt.length-6);
    const entry=corrupt.indexOf("pattern.json",directory)-46;
    const local=corrupt.readUInt32LE(entry+42);
    corrupt[entry+16]^=1;corrupt[local+14]^=1;
    for (const [bad,reason] of [[archive(corrupt),/Damaged round input pattern.json/],
      [[...sourceFiles.slice(0,2),{...sourceFiles[2],buffer:Buffer.from([255])}],/fit_spec.json as UTF-8/],
      [archive(saved.subarray(0,-6)),/original Pattern Workbench ZIP/],[sourceFiles.slice(1),/together/]]) {
      await manual.setInputFiles("#openRound",bad);
      await manual.waitForFunction(()=>document.getElementById("openRoundStatus").textContent.startsWith("Could not"));
      assert.match(await manual.textContent("#openRoundStatus"),reason);
      assert.ok(saved.equals(await savedZip(manual)),"refused read keeps the checked cut");
    }
    await manual.evaluate(()=>window.__holdRound=true);
    await manual.setInputFiles("#openRound",archive(saved));
    await manual.waitForFunction(()=>!!window.__heldRound);
    await upload(manual,"fitFile",fit);
    await manual.evaluate(()=>{window.__holdRound=false;const h=window.__heldRound;h.worker.dispatchEvent(new MessageEvent("message",{data:h.data}));});
    assert.equal(await manual.$eval("#fitFile",el=>el.files[0].name),"fitFile.json");
    assert.equal(await manual.isVisible("#results"),false);
    console.log("PASS saved ZIP and source trio reopen exactly, refuse damaged or incomplete inputs, and yield to newer edits");
    await manual.close();
    const materials=await context.newPage();
    materials.on("pageerror",e=>errors.push(String(e)));
    await materials.goto(origin+"/materials.html?blank=1");
    await materials.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Ready"));
    const readRound=async (files,expected)=>{
      await materials.setInputFiles("#savedRound",files);
      await materials.waitForFunction(()=>/^(Opened|Could not)/.test(document.getElementById("roundImportText").textContent));
      assert.match(await materials.textContent("#roundImportText"),expected);
      assert.equal(await materials.locator('#outputs a[download$=".zip"],#bindFiles a[download]').count(),0);
    };
    const received=name=>bytes(materials,'#savedRoundFiles a[download="'+name+'"]');
    for(const id of ["measurements","fit","body","bodyFitFile","supplementalFiles","scenarioBody"])await upload(materials,id,"{}");
    await readRound(sourceFiles,/^Opened/);
    for(const f of sourceFiles)assert.ok(f.buffer.equals(await received(f.name)),f.name+" retains its original bytes");
    for(const id of ["measurements","fit","body","bodyFitFile","supplementalFiles","scenarioBody"])
      assert.equal(await materials.$eval("#"+id,e=>e.files.length),0);
    await readRound(archive(longZip),/^Opened/);
    const sourceZip=path.join(work,"long.zip");
    fs.writeFileSync(sourceZip,longZip,{flag:"wx"});
    const originalFile=name=>execFileSync("unzip",["-p",sourceZip,name]);
    for(const f of sourceFiles)assert.ok(originalFile(f.name).equals(await received(f.name)));
    assert.equal(await materials.isDisabled("#exports"),true);
    const folded=materials.locator('details.wb-fold:not([open]) > summary,details:not([open]) > summary:has-text("Edit or import the source selection")');
    while(await folded.count())await folded.first().click();
    await materials.fill("#selection",JSON.stringify({id:"fs/il019-dusty-lotus-softened",allow_estimates:false}));
    for(const op of ["inspect","bind","exports"]){
      if(op==="bind")await materials.click("#assign");
      await materials.click("#"+op);
      await materials.waitForFunction(op=>document.getElementById("status").textContent.startsWith(op+" complete") ||
        !document.getElementById("error").hidden,op,{timeout:90000});
      assert.equal(await materials.isVisible("#error"),false,await materials.textContent("#error"));
    }
    const rebound=path.join(work,"linen.zip");
    fs.writeFileSync(rebound,await bytes(materials,'#outputs a[download$=".zip"]'),{flag:"wx"});
    for(const name of ["measurements.json","fit_spec.json","validation.json"])
      assert.ok(originalFile(name).equals(execFileSync("unzip",["-p",rebound,name])),name+" after material binding");
    await readRound(archive(corrupt),/Damaged round input pattern.json/);
    assert.equal(await materials.isDisabled("#bind"),true);
    assert.equal(await materials.locator("#savedRoundFiles a").count(),0);
    await materials.evaluate(()=>window.__holdRound=true);
    await materials.setInputFiles("#savedRound",archive(longZip));
    await materials.waitForFunction(()=>!!window.__heldRound);
    await upload(materials,"fit",fit);
    await materials.evaluate(()=>{const h=window.__heldRound;h.worker.dispatchEvent(new MessageEvent("message",{data:h.data}));});
    assert.equal(await materials.isDisabled("#bind"),true);
    assert.equal(await materials.$eval("#fit",e=>e.files[0].name),"fit.json");
    await materials.close();
    console.log("PASS Materials opens original saved sources, rechecks the failed sleeve after binding linen and withdraws stale sources");
    manual=await auditTab();
    const alteredFit=JSON.parse(fit);
    alteredFit.points[0].body_scale=0.5;alteredFit.points[0].body_offset_mm=12;
    alteredFit.points[0].label="</section><img src=x onerror=alert(1)>";
    alteredFit.points.push({id:"missing",label:"No matching path",kind:"path",body:"chest",target_mm:"unknown"});
    await upload(manual,"fitFile",JSON.stringify(alteredFit));await round(manual,pattern);
    assert.match(await manual.textContent("#resPoints"),/UNMEASURABLE/);
    const single=await worksheet(manual,"one-cut");
    const scaled=single.locator("section").first();
    assert.equal(await scaled.locator("textarea").getAttribute("data-body"),"282"); // 540 × 0.5 + 12
    await scaled.locator("textarea").fill("382");
    assert.match(await scaled.innerText(),/Mean ease ≈ \+100 mm · inside range/);
    await single.fill('textarea[aria-label="chest body readings in mm"]',"548\n552");
    assert.match(await scaled.innerText(),/body term 287.0 mm \(≈ \+5 mm from round\)/);
    assert.match(await scaled.innerText(),/Mean sewn ease \+95 mm/);
    assert.equal(await single.locator("img").count(),0);
    assert.match(await scaled.textContent(),/<img src=x/);
    assert.match(await single.locator("section").last().textContent(),/UNMEASURABLE/);
    assert.equal(await single.locator("section").last().locator("textarea").count(),0);
    assert.equal(await single.locator("section").last().locator(".tape-result").count(),0);
    await single.close();
    await manual.click("#keepFlat");
    await upload(manual,"fitFile",fit);await round(manual,pattern);
    assert.match(await manual.textContent("#flatComparison"),/fit targets/);
    assert.equal(await manual.isVisible("#saveMuslin"),false);
    await manual.click("#forgetFlat");
    await manual.click("#keepFlat");
    // An unchanged total can conceal opposite errors on either side of a notch (spec 01 §9.1).
    const cap=JSON.parse(pattern).pieces.find(p=>p.id==="sleeve").notches[0];
    await manual.setViewportSize({width:390,height:844});
    await round(manual,pattern.replace(JSON.stringify(cap),JSON.stringify({...cap,s:0.25})));
    assert.match(await figure(manual).innerText(),/Changed paths · notches/);
    assert.match(await figure(manual).innerText(),/width 0 mm · height 0 mm/);
    const walk=tab=>tab.locator("article").filter({hasText:"armhole_f_R"}).first();
    assert.equal(await manual.isVisible("#resSeams"),true);
    assert.match(await walk(manual).textContent(),/A sleeve\.R\/cap_f ↔ B front\.R\/armhole \(reverse\)/);
    assert.match(await walk(manual).textContent(),/FAIL .*residual 0 mm.*ease is not where the notches say it is/);
    assert.equal(await walk(manual).locator(".trySeam").count(),0,"truing cannot correct misplaced notches");
    const intervals=["start → notch 1 -26.6 mm","notch 1 → end +26.6 mm"];
    assert.deepEqual(await walk(manual).locator(".intervals span").allTextContents(),intervals);
    await walk(manual).locator("summary").click();
    // The edited cap notch at 25% matches the reversed front notch at 45%.
    // Walk from either side. A whole-length percentage on B would give 31.9 mm.
    const capFields=walk(manual).locator("input[type=number]");
    const addPin=pinButton(walk(manual));
    const paired = box => box.getByRole("button",{name:"Mark paired notches"});
    await paired(walk(manual)).click();
    assert.equal((await pinTitles(walk(manual)))[0],"Pin 1 · notch 1 · A 33.3 · B 57.4 mm");
    await walk(manual).getByRole("button",{name:"Remove pin 1"}).click();
    await capFields.first().fill("33.3");
    assert.ok(Math.abs(Number(await capFields.last().inputValue())-127.5*0.45)<0.1);
    await addPin.click();assert.ok(await addPin.isDisabled());
    // A changes by a tenth, but B would still print as the same mark.
    await capFields.first().fill("33.36");
    assert.ok(await addPin.isDisabled());
    await capFields.last().fill("28.6875");
    assert.ok(Math.abs(Number(await capFields.first().inputValue())-133.2*0.125)<0.1);
    await addPin.click();
    const marks=await pinTitles(walk(manual));
    assert.match(marks[0],/^Pin 1 · A 16\.[67] · B 28\.7 mm$/);
    assert.equal(marks[1],"Pin 2 · notch 1 · A 33.3 · B 57.4 mm");
    assert.ok(await paired(walk(manual)).isDisabled());
    assert.equal(marks[2],"Finish · A 133.2 · B 127.5 mm");
    assert.match(await walk(manual).locator("ol").innerText(),/B extra .*A extra /s);
    for (const value of ["128","-1",""]) {
      await capFields.last().fill(value);
      assert.ok(await addPin.isDisabled());assert.equal(await capFields.last().getAttribute("aria-invalid"),"true");
      assert.deepEqual(await pinTitles(walk(manual)),marks);
    }
    await walk(manual).locator("input[type=range]").fill("500");
    assert.ok(await addPin.isEnabled());
    assert.ok(Math.abs(Number(await capFields.last().inputValue())-127.5*(0.45+0.55/3))<0.1);
    assert.deepEqual(await walk(manual).locator(".intervals span").allTextContents(),intervals);
    const side=manual.locator("#resSeams article").first();
    await side.locator("summary").click();
    const finishB=await side.locator("svg rect").last().evaluate(r=>
      [r.x.baseVal.value+r.width.baseVal.value/2,r.y.baseVal.value+r.height.baseVal.value/2]);
    await side.locator("summary").click();
    assert.ok(await manual.$eval("#resSeams",el=>el.scrollWidth<=el.clientWidth+1));
    const changes=(await flatRows(manual)).filter(r=>r[0].includes("armhole_f_R")&&r[0].includes("→"));
    assert.deepEqual(changes.map(r=>r.slice(1)),[["0","-26.6","-26.6"],["0","26.6","+26.6"]]);
    const walkedSheet=await worksheet(manual,"notches");
    assert.deepEqual(await pinTitles(walk(walkedSheet)),marks);
    assert.equal(await figure(walkedSheet).count(),0,"the paper comparison is opt-in");
    assert.equal(await walkedSheet.locator(".sewing").count(),1,"only the open guide is carried");
    assert.match(await walk(walkedSheet).textContent(),/Current cut · [a-f0-9]{12}/);
    const fabric=walkedSheet.locator(".cutPairs"), differences=walkedSheet.locator(".cutDifferences");
    const answerLine=()=>walk(walkedSheet).locator("ol li").first().evaluate(li=>getComputedStyle(li,"::after").content);
    await walkedSheet.emulateMedia({media:"print"});
    assert.match(await answerLine(),/Measured A/);
    await walkedSheet.emulateMedia({media:"screen"});
    const firstA=marks[0].match(/A ([\d.]+)/)[1];
    const cutReadings=firstA+" 28,7\n36.3 57.4\n133.2 127.5";
    await fabric.fill(cutReadings);
    assert.match(await differences.innerText(),/Pin 1 → pin 2 · A \+3.0 · B 0.0 · A − B \+3.0 mm/);
    assert.match(await differences.innerText(),/Pin 2 → finish · A -3.0 · B 0.0 · A − B -3.0 mm/);
    assert.match(await differences.innerText(),/Total change · A 0.0 · B 0.0 mm/);
    for (const bad of ["133.2 127.5","1 1\n2 2\n3","0 0\n2 2\n3 3","1 1\n2 1\n3 3","1 1\n2 NaN\n3 3"]){
      await fabric.fill(bad);
      assert.equal(await fabric.getAttribute("aria-invalid"),"true");
      assert.doesNotMatch(await differences.innerText(),/Total change/);
    }
    await fabric.fill(cutReadings);
    const markers=tab=>walk(tab).locator("circle:last-child").evaluateAll(cs=>
      cs.map(c=>[c.getAttribute("cx"),c.getAttribute("cy")]));
    const halfWay=await markers(manual);
    assert.equal(halfWay.length,2);
    assert.deepEqual(await markers(walkedSheet),halfWay);
    await walk(walkedSheet).locator("input[type=range]").fill("750");
    await pinButton(walk(walkedSheet)).click();
    assert.match(await differences.innerText(),/Pin chart changed/);
    const moved=await markers(walkedSheet);
    assert.notDeepEqual(moved,halfWay);
    const savedWalk=await saveSheet(walkedSheet,"sewing-lines");
    assert.equal(await savedWalk.locator(".cutPairs").inputValue(),cutReadings);
    assert.match(await savedWalk.locator(".cutDifferences").innerText(),/Pin chart changed/);
    assert.equal(await walk(savedWalk).locator("input[type=range]").inputValue(),"750");
    assert.deepEqual(await markers(savedWalk),moved);
    assert.equal((await pinTitles(walk(savedWalk))).length,4);
    assert.equal(await walk(savedWalk).locator("circle.pin").count(),6);
    await walk(savedWalk).getByRole("button",{name:"Remove pin 3"}).click();
    assert.match(await savedWalk.locator(".cutDifferences").innerText(),/A − B -3.0 mm/);
    assert.deepEqual(await pinTitles(walk(savedWalk)),marks);
    await walk(savedWalk).getByRole("button",{name:"Remove pin 2"}).click();
    await paired(walk(savedWalk)).click();
    assert.deepEqual(await pinTitles(walk(savedWalk)),marks);
    await savedWalk.locator(".cutPairs").fill("");
    for (const i of [2,1]) await walk(savedWalk).getByRole("button",{name:"Remove pin "+i}).click();
    await savedWalk.locator(".cutPairs").fill("133.2 129.5");
    assert.match(await savedWalk.locator(".cutDifferences").innerText(),/Start → finish .* A − B -2.0 mm/);
    await savedWalk.close();
    await walk(walkedSheet).getByRole("button",{name:"Remove pin 3"}).click();
    await walkedSheet.emulateMedia({media:"print"});
    assert.equal(await fabric.isVisible(),false);
    assert.equal(await answerLine(),"none");
    assert.ok(await differences.isVisible());
    assert.match(await differences.innerText(),/Measured pairs .*36.3 57.4/s);
    assert.equal(await walk(walkedSheet).locator("input[type=range]").isVisible(),false);
    assert.ok(await walk(walkedSheet).locator("ol").isVisible());
    assert.equal(await walk(walkedSheet).locator("button:visible, input:visible").count(),0);
    assert.ok(await walk(walkedSheet).locator("svg").first().isVisible());
    assert.match(await walk(walkedSheet).innerText(),/Reference · PASS[\s\S]*Current · FAIL/);
    assert.deepEqual(await walk(walkedSheet).locator(".intervals").last().locator("span").allTextContents(),intervals);
    await walkedSheet.close();
    await round(manual,pattern.replace(JSON.stringify(cap),
      JSON.stringify(cap)+","+JSON.stringify({...cap,id:"extra",s:0.8})));
    assert.match(await walk(manual).innerText(),/WARN[\s\S]*count-mismatch 2:1[\s\S]*unchecked/);
    assert.equal(await walk(manual).locator(".intervals").count(),0);
    await walk(manual).locator("summary").click();
    await walk(manual).locator(".sewing").waitFor();
    assert.equal(await walk(manual).locator("input[type=number], ol").count(),0);
    assert.deepEqual((await flatRows(manual)).filter(r=>r[0].includes("armhole_f_R")&&r[0].includes("→"))
      .map(r=>r.slice(1)),[["0","—","—"],["0","—","—"]]);
    console.log("PASS paired seam walk exposes misplaced ease with zero total and leaves unmatched intervals unchecked");
    // Preserve the u64 and signed-zero probes in the source when changing just one seam.
    const seam=JSON.stringify(input.pattern.seams[0]);
    const changed=pattern.replace(seam,JSON.stringify({...input.pattern.seams[0],reverse:false}));
    await round(manual,changed);
    assert.match(await manual.textContent("#resSeams"),/B back\/side\.R \(forward\)/);
    await manual.locator("#walkDetails").evaluate(d=>d.open=true);
    await side.locator("summary").click();
    const startB=await side.locator("svg circle").last().evaluate(c=>[c.cx.baseVal.value,c.cy.baseVal.value]);
    assert.ok(Math.hypot(startB[0]-finishB[0],startB[1]-finishB[1])<1e-4);
    assert.deepEqual(await pinTitles(side),[]);
    await side.locator("input[type=number]").last().fill("10");
    assert.equal(await side.locator("input[type=number]").first().inputValue(),"10.0");
    assert.match(await manual.textContent("#flatComparison"),/pieces or seams/);
    assert.equal(await manual.isVisible("#saveMuslin"),false);
    await manual.click("#forgetFlat");
    // Wrap around the front loop and cross a split in a different place on the back.
    const wrapped={...input.pattern.seams[0],a:"front.R/side+hem",b:"back/hem.R+side.R"};
    await round(manual,pattern.replace(seam,JSON.stringify(wrapped)));
    assert.match(await side.textContent(),/FAIL.*residual/);
    await side.locator("summary").click();
    await side.locator("input[type=range]").fill("600");
    assert.deepEqual(await side.locator("svg").evaluateAll(s=>s.map(v=>v.querySelectorAll("g path").length)),[3,3]);
    assert.equal(await paired(side).count(),0,"extra edge splits are not notches");
    // Two forward pairs in source order. The close variant merges in the
    // export, so a single split cannot stand in for both validated notches.
    const twoPairs = async (a,b) => {
      const seam=input.pattern.seams.find(s=>s.id==="armhole_f_R");
      let source=pattern.replace(JSON.stringify(seam),JSON.stringify({...seam,reverse:false}));
      for(const [id,s] of [["sleeve",a],["front",b]]) {
        const original=input.pattern.pieces.find(p=>p.id===id).notches[0];
        const extra={...original,id:"second_"+id,s};
        source=source.replace(JSON.stringify(original),JSON.stringify(original)+","+JSON.stringify(extra));
      }
      await round(manual,source);
      await walk(manual).locator("summary").click();
      await walk(manual).locator(".sewing svg").first().waitFor();
      assert.equal(await walk(manual).locator(".intervals span").count(),3);
    };
    await twoPairs(0.75,0.85);
    await paired(walk(manual)).click();
    assert.deepEqual((await pinTitles(walk(manual))).slice(0,2),[
      "Pin 1 · notch 1 · A 59.9 · B 70.1 mm","Pin 2 · notch 2 · A 99.9 · B 108.4 mm"]);
    await twoPairs(0.4501,0.5501);
    assert.equal(await paired(walk(manual)).count(),0);
    console.log("PASS paired notch pins follow folded and mirrored edges, forward pairs and export merging");
    const simulatedSleeve=JSON.stringify(input.pattern.pieces.find(p=>p.id==="sleeve"));
    await round(manual,pattern.replace(simulatedSleeve,'{"sim":false,'+simulatedSleeve.slice(1)));
    await manual.locator("#walkDetails").evaluate(d=>d.open=true);
    await walk(manual).locator("summary").click();
    await walk(manual).getByText(/No complete stitch pair/).waitFor();
    assert.equal(await walk(manual).locator("svg").count(),0);
    await side.locator("summary").click();
    await side.locator("input[type=range]").waitFor();
    await round(manual,pattern.replace('"meta":{','"meta":{"scale_status":"UNSCALED",'));
    assert.equal(await manual.locator("#resSeams details, .sewing").count(),0);
    console.log("PASS checked sewing lines follow matched curves, reverse, same-piece, forward and excluded panels");
    assert.equal(await manual.isVisible("#homePrint"),false);
    assert.equal(await manual.isVisible("#keepFlat"),false);
    assert.equal(await manual.isVisible("#saveMuslin"),false);
    console.log("PASS worksheet escapes labels, preserves unmeasurable points and refuses changed fit, seam and unscaled sources");
    await manual.close();
    const rechecks=[];
    const page=await auditTab();
    const cases = [
      ["slash-spread",["--piece","front","--axis","x","--at","50","--add","2"],{alterPiece:"front",alterAxis:"x"},{alterAt:"50",alterAdd:"2"}],
      ["move",["--piece","front","--vertex","side_hem","--dx","0","--dy","-2"],{alterPiece:"front",alterVertex:"side_hem"},{alterDx:"0",alterDy:"-2"}],
      ["move-control",["--piece","sleeve","--edge","cap_f","--control","1","--dx","2","--dy","0"],
        {alterPiece:"sleeve",alterControl:JSON.stringify(["cap_f",1])},{alterControlDx:"2",alterControlDy:"0"}],
      ["true-seam",["--seam","side_R","--end","start"],{alterSeam:"side_R",alterEnd:"start"},{}],
      ["cap-ease",["--piece","sleeve","--seams","armhole_f_R,armhole_b_R","--target","1.06"],{alterPiece:"sleeve",alterCapSeams:["armhole_f_R","armhole_b_R"]},{alterRatio:"1.06"}],
      ["transfer-curve",["--from",path.join(work,"source.json")+":sleeve.R/cap_f","--to","front/armhole"],{alterPiece:"front",alterTargetEdge:"armhole",alterSourceInstance:"sleeve.R",alterSourceEdge:"cap_f"},{}],
    ];
    let lastPattern, originalPattern;
    for (const [op,args,choices,values] of cases) {
      await round(page,pattern);assert.equal(await page.isVisible("#alterSection"),true);
      originalPattern = Buffer.from(await page.evaluate(() => window.__lastAlterationSource));
      await page.selectOption("#alterOperation",op);
      if (op === "transfer-curve") {
        await upload(page,"alterSourceFile",pattern);await page.waitForFunction(() => !document.getElementById("alterApply").disabled);
      }
      for (const [id,value] of Object.entries(choices)) await page.selectOption("#"+id,value);
      for (const [id,value] of Object.entries(values)) await page.fill("#"+id,value);
      assert.equal(await page.isVisible("#results"),false,"Editing withdraws prior round outputs");
      await page.click("#alterPreview");
      await page.locator("#alterTrial tr").first().waitFor();
      assert.equal(await page.isVisible("#results"),false);
      assert.equal(await page.locator("#resFiles a").count(),0);
      assert.ok(Buffer.from(await page.evaluate(()=>window.__lastAlterationSource)).equals(originalPattern));
      const trial=await page.evaluate(()=>window.__previewCut);
      const nativePath = path.join(work,op+".json");
      execFileSync(ftx,["alter",op,path.join(work,"source.json"),...args,"--out",nativePath,"--json"]);
      const native = fs.readFileSync(nativePath);
      await page.click("#alterApply");await settled(page);
      assert.deepEqual(await page.evaluate(()=>window.__checkedCut),trial,op+": preview agrees with the applied round");
      assert.equal(await page.locator("#alterTrial tr").count(),0);
      assert.ok((await bytes(page,"#alterDownload")).equals(native),op+": exact native altered pattern");
      assert.match(native.toString(),/18446744073709551615/);assert.match(native.toString(),/"signed_probe": -0\.0/);
      assert.match(native.toString(),/"float_probe": 1\.0/);
      rechecks.push({op,source:native.toString(),zip:await savedZip(page)});
      lastPattern = native;
    }
    await page.bringToFront();
    await page.locator("#alterSection").screenshot({path:path.join(work,"alteration-controls.png")});
    const originalDownload = await bytes(page,"#alterDownload");
    const retainedZip=await savedZip(page);
    await page.check("#keepChecked");
    await page.selectOption("#alterOperation","cap-ease");await page.selectOption("#alterPiece","sleeve");
    await page.selectOption("#alterCapSeams",["armhole_f_R","armhole_b_R"]);await page.fill("#alterRatio","1000000");
    await page.click("#alterPreview");
    await page.locator("#alterStatus").filter({hasText:"Preview refused"}).waitFor();
    assert.ok(retainedZip.equals(await savedZip(page)));
    assert.ok((await bytes(page,"#alterDownload")).equals(originalDownload));
    await page.uncheck("#keepChecked");
    await page.click("#alterApply");await page.waitForFunction(() => !document.getElementById("errorBox").classList.contains("hidden"));
    assert.match(await page.textContent("#alterStatus"),/working pattern is unchanged/);
    assert.ok((await bytes(page,"#alterDownload")).equals(originalDownload));
    assert.equal(await page.locator("#resFiles a").count(),0);
    await page.click("#go");await settled(page);
    await page.selectOption("#alterOperation","move");await page.selectOption("#alterPiece","front");await page.selectOption("#alterVertex","side_hem");
    await page.fill("#alterDx","0");await page.fill("#alterDy","-1");
    await page.evaluate(()=>{window.__holdPreview=true;});await page.click("#alterPreview");
    await page.waitForFunction(()=>!!window.__heldPreview);await page.fill("#alterDy","-2");
    await page.evaluate(()=>{const h=window.__heldPreview;window.__heldPreview=null;h.worker.dispatchEvent(new MessageEvent("message",{data:h.data}));});
    assert.equal(await page.locator("#alterTrial tr").count(),0);
    await page.evaluate(() => {window.__holdAlter=true;});await page.click("#alterApply");
    await page.waitForFunction(() => !!window.__heldAlter);await page.fill("#alterDy","-3");
    await page.evaluate(() => {const h=window.__heldAlter;window.__heldAlter=null;h.worker.dispatchEvent(new MessageEvent("message",{data:h.data}));});
    assert.ok((await bytes(page,"#alterDownload")).equals(lastPattern),"Superseded native result cannot replace working source");
    assert.equal(await page.isVisible("#results"),false);
    await page.click("#undoAlter");await settled(page);
    rechecks.push({op:"undo",source:pattern,zip:await savedZip(page)});
    const downloadEvent = page.waitForEvent("download");await page.click("#alterDownload");const download = await downloadEvent;
    assert.equal(await download.failure(),null);assert.ok(fs.readFileSync(await download.path()).equals(originalPattern));
    assert.equal(await page.evaluate(() => Object.values(localStorage).some(text=>text.includes("source_sequence"))),false);
    await page.close();
    manual=await auditTab();
    // Spec 01 M1. Both endpoints close the side seam. Only the hem preserves the armholes.
    await manual.setViewportSize({width:390,height:844});
    const longer=pattern.replace('"side_hem":[5,-10]','"side_hem":[5,-20]');
    assert.notEqual(longer,pattern);
    await round(manual,longer);
    const unaltered=await savedZip(manual);
    const trial=id=>manual.locator("#resSeams article").filter({has:manual.getByRole("button",{name:"Compare repairs for "+id,exact:true})});
    const right=trial("side_R"),left=trial("side_L");
    await left.locator(".trySeam").click();
    await left.locator(".seamTrials").waitFor();
    assert.match(await left.innerText(),/mirrored copy follows/);
    assert.equal(await left.locator(".seamTrials button").count(),0);
    await right.locator(".trySeam").click();
    const proposed=right.locator(".seamTrials > div");
    await proposed.first().waitFor();
    assert.match(await proposed.first().innerText(),/walk ends here[\s\S]*back:side_hem \+10\.0 mm[\s\S]*Flat CONVERGED/);
    assert.match(await proposed.last().innerText(),/walk starts here[\s\S]*Flat NOT_CONVERGED/);
    assert.equal(await proposed.last().locator("li.FAIL").filter({hasText:/armhole_b_[RL] FAIL · 7\.2 mm/}).count(),2);
    assert.ok(await manual.$eval("#resSeams",el=>el.scrollWidth<=el.clientWidth+1));
    assert.ok(unaltered.equals(await savedZip(manual)));
    assert.equal(await manual.isVisible("#alterDownload"),false);
    await proposed.first().locator("button").click();await settled(manual);
    const m1=path.join(work,"m1.json"),repaired=path.join(work,"m1-repaired.json");
    fs.writeFileSync(m1,longer,{flag:"wx"});
    execFileSync(ftx,["alter","true-seam",m1,"--seam","side_R","--end","start","--out",repaired,"--json"]);
    assert.ok((await bytes(manual,"#alterDownload")).equals(fs.readFileSync(repaired)));
    assert.equal(await manual.locator(".trySeam").count(),0);
    rechecks.push({op:"seam repair",source:fs.readFileSync(repaired,"utf8"),zip:await savedZip(manual)});
    await manual.click("#undoAlter");await settled(manual);
    assert.ok(unaltered.equals(await savedZip(manual)));
    await manual.evaluate(()=>{window.__holdTrial=true;});
    await right.locator(".trySeam").click();
    await manual.waitForFunction(()=>!!window.__heldTrial);
    await round(manual,pattern);
    await manual.evaluate(()=>{const h=window.__heldTrial;h.worker.dispatchEvent(new MessageEvent("message",{data:h.data}));});
    assert.equal(await manual.locator(".seamTrials, .trySeam").count(),0);
    console.log("PASS endpoint previews preserve the cut, report neighboring failures, refuse mirrors and ignore superseded results");
    for(const {op,source,zip} of rechecks){
      await round(manual,source);
      assert.ok(zip.equals(await savedZip(manual)),op+": complete rechecked ZIP equals ordinary manual upload");
      console.log("PASS browser alteration "+op+": complete ordinary-round ZIP agrees");
    }
    assert.deepEqual(errors,[]);
    assert.ok(requests.filter(r=>/^https?:/.test(r.url)).every(r=>r.url.startsWith(origin+"/")&&r.method==="GET"));
    console.log("PASS browser alteration refusal, stale-worker cancellation, undo, download and local-only inputs; evidence "+work);
  } finally {await context.close();}
}

async function tracingEdits(browser, origin) {
  const assert=require("node:assert/strict"),context=await browser.newContext({userAgent});
  const errors=[],requests=[],work=fs.mkdtempSync(path.join(os.tmpdir(),"ftx-trace-drafts-"));
  context.on("request",r=>requests.push({url:r.url(),method:r.method()}));
  await context.addInitScript(()=>{
    const NativeDate=Date;
    window.Date=class extends NativeDate {constructor(...a){super(...(a.length?a:[2026,9,29,12,0]));}};
    const Original=window.Worker;
    window.Worker=class extends Original {
      constructor(...args){super(...args);this.addEventListener("message",e=>{
        if(e.data.type==="result")window.__materialAlterationSource=e.data.alterationSources?.pattern;
      });}
      postMessage(message,...rest){if(message.type==="run")window.__materialRoundRequest=message.req;return super.postMessage(message,...rest);}
    };
  });
  await context.route("**/worker.js",async route=>{
    const response=await route.fetch();
    // Both ordinary Workbench paths receive the same explicit export clock, not altered numerics.
    await route.fulfill({response,body:"const NativeDate=Date;globalThis.Date=class extends NativeDate {constructor(...a){super(...(a.length?a:[2026,9,29,12,0]));}};\n"+await response.text()});
  });
  if(process.env.FTX_WASM_PKG) await context.route("**/pkg/*",async route=>{
    const name=path.basename(new URL(route.request().url()).pathname);
    assert.ok(["ftx_wasm.js","ftx_wasm_bg.wasm"].includes(name));
    await route.fulfill({path:path.join(process.env.FTX_WASM_PKG,name),contentType:name.endsWith(".wasm")?"application/wasm":"text/javascript"});
  });
  const page=await context.newPage();page.on("pageerror",e=>errors.push(String(e)));
  const cases=JSON.parse(fs.readFileSync(path.join(root,"tests/fixtures/oracle/trace/raster_trace.json"))).cases;
  const image=Buffer.from(cases[0].input.png,"base64"),other=Buffer.from(cases.find(c=>c.input.png!==cases[0].input.png).input.png,"base64");
  const download=async(name,tab=page)=>{
    const link=tab.locator(`a[download="${name}"]`);
    if(await link.count() && !(await link.first().isVisible())) {
      const closed=tab.locator("details:not([open]) > summary:visible");
      while(await closed.count()) await closed.first().click();
    }
    const event=tab.waitForEvent("download");await tab.click(`a[download="${name}"]`);const d=await event;assert.equal(await d.failure(),null);return fs.readFileSync(await d.path());
  };
  const action=async id=>{await page.click("#"+id);await page.waitForFunction(()=>/^(Review ready|No current review)/.test(document.getElementById("status").textContent));};
  const trace=async bytes=>{
    await page.setInputFiles("#image",{name:"oracle.png",mimeType:"image/png",buffer:bytes});
    await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Ready."));
    await action("trace");assert.equal(await page.isVisible("#error"),false);
  };
  const load=async bytes=>{
    await page.setInputFiles("#draftFile",{name:"trace-edits.json",mimeType:"application/json",buffer:bytes});
    await page.waitForFunction(()=>/^(Edits draft loaded|Draft not loaded)/.test(document.getElementById("status").textContent));
  };
  const openFolds=async tab=>{
    const closed=tab.locator("details.wb-fold:not([open]) > summary");
    while(await closed.count()) await closed.first().click();
    const prep=tab.locator("details:not([open]) > summary",{hasText:"Image preparation and tracing settings"});
    if(await prep.count()) await prep.first().click();
  };
  const openMaterialFolds=async tab=>{
    const sel=tab.locator("details:not([open]) > summary",{hasText:"Edit or import the source selection"});
    if(await sel.count()) await sel.first().click();
    await openFolds(tab);
  };
  try {
    await page.goto(origin+"/trace.html?blank=1");await openFolds(page);await trace(image);
    assert.equal(await page.isDisabled("#openMaterials"),true,"Unscaled trace cannot bypass scale review through materials");
    assert.equal(await page.locator("#saveDraft").count(),1,"Reopen saved tracing edits");
    assert.equal(await page.locator("#openPattern").count(),1,"Check traced pattern without download/reupload");
    assert.equal(JSON.parse(await page.textContent("#details")).source_sha256,sha(image));
    await page.fill("#names",'{"pieces":{"p1":{"id":"front","name":"Front"}}}');
    await page.fill("#targets",'[{"reference":"front/e1","target_mm":200}]');await action("apply");
    assert.equal(await page.isVisible("#error"),false);
    assert.equal(JSON.parse(await page.textContent("#details")).scale_status,"FITTED");
    const pattern=await download("pattern.json");
    await page.click("#saveDraft");const draft=JSON.parse(await download("trace-edits.json"));
    assert.equal(draft.source_sha256,sha(image));draft.names=' \r\n'+draft.names+'\r\n';const bytes=Buffer.from(JSON.stringify(draft));
    await page.reload();await openFolds(page);await trace(image);await load(bytes);
    assert.match(await page.textContent("#status"),/^Edits draft loaded/);assert.equal(await page.isVisible("#results"),false);
    assert.equal(await page.inputValue("#names"),draft.names.replace(/\r\n/g,"\n"));
    await action("apply");assert.equal(await page.isVisible("#error"),false);
    assert.ok((await download("pattern.json")).equals(pattern),"Fresh-page restore reproduces complete scaled pattern bytes");
    await page.click("#saveDraft");assert.equal(JSON.parse(await download("trace-edits.json")).names,draft.names);
    await page.screenshot({path:path.join(work,"trace-draft.png"),fullPage:true});
    await trace(other);await load(bytes);assert.match(await page.textContent("#status"),/^Draft not loaded/);
    assert.equal(await page.inputValue("#names"),"{}");assert.equal(await page.inputValue("#targets"),"[]");
    await trace(image);await page.uncheck("#dashes");
    await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Ready."));await action("trace");await load(bytes);
    assert.match(await page.textContent("#status"),/^Draft not loaded/);assert.equal(await page.inputValue("#names"),"{}");
    await page.check("#dashes");await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Ready."));await action("trace");
    await page.fill("#names","{");await action("apply");assert.equal(await page.isVisible("#error"),true);
    await page.click("#saveDraft");assert.equal(JSON.parse(await download("trace-edits.json")).names,"{");
    await page.evaluate(()=>{const original=File.prototype.arrayBuffer;window.originalTraceRead=original;File.prototype.arrayBuffer=function(){return original.call(this).then(bytes=>new Promise(resolve=>{window.releaseDraft=()=>resolve(bytes);}));};});
    await page.setInputFiles("#draftFile",{name:"delayed.json",mimeType:"application/json",buffer:bytes});
    await page.waitForFunction(()=>typeof window.releaseDraft==="function");await page.click("#cancel");
    await page.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Ready."));
    await page.evaluate(async()=>{window.releaseDraft();await new Promise(resolve=>setTimeout(resolve,0));});
    assert.equal(await page.inputValue("#names"),"{");assert.equal(await page.isVisible("#results"),false);
    assert.equal(await page.isDisabled("#apply"),true);assert.deepEqual(errors,[]);
    assert.ok(requests.every(r=>r.url.startsWith(origin+"/")&&r.method==="GET"));
    assert.equal(await page.evaluate(()=>localStorage.length),0);
    await page.evaluate(()=>{
      File.prototype.arrayBuffer=window.originalTraceRead;window.traceStored=false;
      const set=Storage.prototype.setItem;Storage.prototype.setItem=function(...a){window.traceStored=true;return set.apply(this,a);};
    });
    await trace(image);await load(bytes);await action("apply");
    const directOpened=page.waitForEvent("popup");await page.click("#openMaterials");const directMaterial=await directOpened;
    directMaterial.on("pageerror",e=>errors.push(String(e)));
    await directMaterial.waitForFunction(()=>document.getElementById("roundImportText").textContent.startsWith("Received traced pattern.json")&&!document.getElementById("bind").disabled);
    await openMaterialFolds(directMaterial);
    assert.equal(await directMaterial.evaluate(()=>window.opener===null),true);
    assert.ok((await directMaterial.textContent("#roundImportText")).includes(sha(image)));
    assert.equal(await directMaterial.isDisabled("#exports"),true,"No automatic binding or export");
    assert.equal(await directMaterial.isDisabled("#fold"),true,"Trace review provides no body");
    const materialRun=async id=>{
      await directMaterial.click("#"+id);
      await directMaterial.waitForFunction(op=>new RegExp(`^${op} (complete|refused)`).test(document.getElementById("status").textContent),id);
      assert.equal(await directMaterial.isVisible("#error"),false,await directMaterial.textContent("#error"));
    };
    await directMaterial.fill("#selection",JSON.stringify({id:"blackbird/FL9910",allow_estimates:true}));
    await materialRun("inspect");await directMaterial.click("#assign");await materialRun("bind");
    assert.ok((await download("original-pattern.json",directMaterial)).equals(pattern),"Direct material binding retains exact reviewed trace bytes");
    const boundTrace=await download("pattern.json",directMaterial);
    assert.deepEqual(JSON.parse(boundTrace).pieces,JSON.parse(pattern).pieces,"Material binding preserves traced geometry");
    const cutOptions=Buffer.from(JSON.stringify({copies:1,gap_mm:2,edge_margin_mm:0,end_margin_mm:0}));
    await directMaterial.setInputFiles("#cutOptions",{name:"cut.json",mimeType:"application/json",buffer:cutOptions});
    await materialRun("cut");const tracePlan=await download("cut-plan.json",directMaterial);
    assert.ok(JSON.parse(tracePlan).rolls.length>0,"A real cutting consumer plans the traced pieces");
    const boundPath=path.join(work,"trace-material-bound.json"),cutPath=path.join(work,"trace-cut-options.json");
    fs.writeFileSync(boundPath,boundTrace);fs.writeFileSync(cutPath,cutOptions);fs.writeFileSync(path.join(work,"trace-cut-plan.json"),tracePlan);
    const materialNative=path.join(path.dirname(ftx),"ftx-materials");
    if(fs.existsSync(materialNative)) {
      const nativePlan=execFileSync(materialNative,["cut-plan",boundPath,cutPath],{maxBuffer:64*1024*1024});
      fs.writeFileSync(path.join(work,"native-trace-cut-plan.json"),nativePlan);
      assert.deepEqual(JSON.parse(tracePlan),JSON.parse(nativePlan),"Complete native/WASM cutting equality for the transferred pattern");
    } else console.log("SKIP native traced cutting replay: supply --ftx beside an ftx-materials binary.");
    const returning=directMaterial.waitForEvent("popup");await directMaterial.click("#openPatternWorkbench");const returned=await returning;
    returned.on("pageerror",e=>errors.push(String(e)));
    await returned.waitForFunction(()=>!document.getElementById("go").disabled&&document.getElementById("traceImportText").textContent.startsWith("Loaded the local material-bound pattern"));
    assert.equal(await returned.isVisible("#results"),false,"Bound-pattern handoff never starts a round");
    assert.equal(await returned.evaluate(()=>window.opener===null),true);
    await returned.click("#go");await returned.waitForFunction(()=>!document.getElementById("results").classList.contains("hidden")||!document.getElementById("errorBox").classList.contains("hidden"));
    assert.equal(await returned.isVisible("#errorBox"),false,await returned.textContent("#errorText"));
    assert.ok((await returned.evaluate(()=>window.__materialRoundRequest)).includes('"pattern":'+boundTrace.toString()),"The ordinary round receives the exact bound JSON text");
    const alterationSource=await returned.evaluate(()=>window.__materialAlterationSource),piece=JSON.parse(alterationSource).pieces[0];
    assert.deepEqual(JSON.parse(alterationSource).fabric,JSON.parse(boundTrace).fabric,"The alteration retains the bound material selections");
    const vertex=Object.keys(piece.vertices)[0],alterSource=path.join(work,"material-alter-source.json"),alterNative=path.join(work,"native-material-altered.json");
    fs.writeFileSync(alterSource,alterationSource);
    execFileSync(ftx,["alter","move",alterSource,"--piece",piece.id,"--vertex",vertex,"--dx","0","--dy","-1","--out",alterNative,"--json"]);
    await returned.selectOption("#alterOperation","move");await returned.selectOption("#alterPiece",piece.id);
    await returned.selectOption("#alterVertex",vertex);await returned.fill("#alterDx","0");await returned.fill("#alterDy","-1");
    await returned.click("#alterApply");await returned.waitForFunction(()=>!document.getElementById("results").classList.contains("hidden")||!document.getElementById("errorBox").classList.contains("hidden"));
    assert.equal(await returned.isVisible("#errorBox"),false,await returned.textContent("#errorText"));
    const altered=await returned.locator("#alterDownload").evaluate(async a=>new Uint8Array(await(await fetch(a.href)).arrayBuffer()).reduce((out,v)=>(out.push(v),out),[]));
    assert.ok(Buffer.from(altered).equals(fs.readFileSync(alterNative)),"Returned material pattern uses the existing native alteration exactly");
    assert.equal(await returned.isVisible("#traceImportNote"),false,"Adopting an alteration replaces the imported source");
    await returned.setInputFiles("#patternFile",{name:"manual-bound.json",mimeType:"application/json",buffer:boundTrace});
    assert.equal(await returned.locator("#resFiles a").count(),0);await returned.close();
    let releaseReturn,arrivedReturn;const returnParked=new Promise(resolve=>{arrivedReturn=resolve;}),returnFilter=/\/index\.html\?materialImport=/;
    const holdReturn=route=>{releaseReturn=route;arrivedReturn();};await context.route(returnFilter,holdReturn);
    const returnWaiting=directMaterial.waitForEvent("popup");await directMaterial.click("#openPatternWorkbench");await returnParked;
    await directMaterial.click("#assign");await releaseReturn.continue();await context.unroute(returnFilter,holdReturn);const staleReturn=await returnWaiting;
    await staleReturn.waitForFunction(()=>document.getElementById("traceImportText").textContent.startsWith("The source changed before transfer")&&!document.getElementById("go").disabled);
    assert.equal(await staleReturn.isVisible("#results"),false);await staleReturn.close();
    await directMaterial.click("#clearRoundImport");assert.equal(await directMaterial.isDisabled("#bind"),true);
    assert.equal(await directMaterial.locator('a[download="cut-plan.json"]').count(),0);await directMaterial.close();
    console.log("PASS trace-to-materials: exact reviewed source, explicit material assignment/binding, compiled-WASM cutting and cleared dependent outputs.");
    console.log("PASS material-to-Pattern-Workbench: exact bound source, explicit round, existing native-equal alteration, clear and source-edit cancellation.");
    const opened=page.waitForEvent("popup");await page.click("#openPattern");const bench=await opened;
    await bench.waitForFunction(()=>!document.getElementById("go").disabled && document.getElementById("traceImportText").textContent.startsWith("Loaded the local tracing"));
    assert.equal(await bench.isChecked('input[name="program"][value="audit"]'),true);
    assert.equal(await bench.isVisible("#results"),false,"Handoff never automatically runs");
    assert.equal(await bench.evaluate(()=>window.opener===null),true,"Opener released after handoff");
    await bench.screenshot({path:path.join(work,"trace-workbench.png"),fullPage:true});
    const round=async tab=>{await tab.click("#go");await tab.waitForFunction(()=>!document.getElementById("results").classList.contains("hidden") || !document.getElementById("errorBox").classList.contains("hidden"));assert.equal(await tab.isVisible("#errorBox"),false,await tab.textContent("#errorText"));return download(await tab.locator('#resFiles a[download$=".zip"]').getAttribute("download"),tab);};
    const handed=await round(bench);
    // The complete native round is the source of both handoff and ordinary-upload inputs.
    const roundPath=path.join(work,'source-round.zip');fs.writeFileSync(roundPath,handed);
    const entries=execFileSync('unzip',['-Z1',roundPath],{encoding:'utf8'}).trim().split('\n');
    const sources=Object.fromEntries(['pattern.json','measurements.json','fit_spec.json'].map(name=>{
      const matches=entries.filter(entry=>entry===name||entry.endsWith('/'+name));assert.equal(matches.length,1,name);
      return [name,execFileSync('unzip',['-p',roundPath,matches[0]])];
    }));
    const materialOpened=bench.waitForEvent('popup');await bench.click('#chooseMaterials');const material=await materialOpened;
    material.on('pageerror',e=>errors.push(String(e)));
    await material.waitForFunction(()=>document.getElementById('roundImportText').textContent.startsWith('Received pattern.json')&&!document.getElementById('bind').disabled);
    await openMaterialFolds(material);
    assert.equal(await material.evaluate(()=>window.opener===null),true);
    assert.equal(await material.isDisabled('#exports'),true,'No automatic material binding');
    assert.equal(await material.isDisabled('#fold'),true,'No body is transferred');
    const bind=async tab=>{
      await tab.fill('#selection',JSON.stringify({id:'blackbird/FL9910',allow_estimates:true}));await tab.click('#inspect');
      await tab.waitForFunction(()=>/^inspect (complete|refused)/.test(document.getElementById('status').textContent));
      assert.equal(await tab.isVisible('#error'),false,await tab.textContent('#error'));await tab.click('#assign');
      await tab.click('#bind');await tab.waitForFunction(()=>!document.getElementById('exports').disabled||!document.getElementById('error').hidden);
      assert.equal(await tab.isVisible('#error'),false,await tab.textContent('#error'));};
    await bind(material);
    assert.ok((await download('original-pattern.json',material)).equals(sources['pattern.json']),'Original pattern bytes come from the native round');
    const exportRound=async tab=>{await tab.click('#exports');
      await tab.waitForFunction(()=>/^exports (complete|refused)/.test(document.getElementById('status').textContent)||!document.getElementById('error').hidden);
      assert.equal(await tab.isVisible('#error'),false,await tab.textContent('#error'));
      const archives=tab.locator('a[download$=".zip"]');assert.equal(await archives.count(),1);
      return download(await archives.getAttribute('download'),tab);};
    const materialZip=await exportRound(material),boundPattern=await download('pattern.json',material);
    const materialManual=await context.newPage();await materialManual.goto(origin+'/materials.html?blank=1');
    await materialManual.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'));
    await openMaterialFolds(materialManual);
    for(const [id,name] of [['patternFile','pattern.json'],['measurements','measurements.json'],['fit','fit_spec.json']])
      await materialManual.setInputFiles('#'+id,{name,mimeType:'application/json',buffer:sources[name]});
    await bind(materialManual);
    assert.ok((await download('pattern.json',materialManual)).equals(boundPattern),'Same native material binding');
    assert.ok((await exportRound(materialManual)).equals(materialZip),'Handed round and manual three-file upload produce identical complete material export archives');
    await material.click('#clearRoundImport');assert.equal(await material.locator('a[download$=".zip"]').count(),0);
    assert.equal(await material.isDisabled('#bind'),true);assert.equal(await material.isDisabled('#exports'),true);
    await material.close();await materialManual.close();
    console.log('PASS round-to-material: exact native saved files, explicit binding/exports, complete manual-upload archive equality, no body transfer and clear withdraws outputs.');
    const manual=await context.newPage();await manual.goto(origin+"/index.html?blank=1");
    await manual.waitForFunction(()=>!document.getElementById("go").disabled);await manual.check('input[name="program"][value="audit"]');
    await manual.setInputFiles("#patternFile",{name:"pattern.json",mimeType:"application/json",buffer:pattern});
    assert.ok((await round(manual)).equals(handed),"Handoff and ordinary file upload produce identical complete export archives");
    const probe='"transport_numeric_probe":{"integer":9007199254740993,"unsigned":18446744073709551615,"signed_zero":-0.0,"float_tag":1.0},';
    const numericPattern=pattern.toString('utf8').replace('"meta": {','"meta": {'+probe);
    assert.notEqual(numericPattern,pattern.toString('utf8'),'Actual source pattern receives synthetic metadata probe');
    let primary=null,fit=null;
    for(const mode of ['chart','file']) {
      await manual.setInputFiles("#patternFile",{name:"pattern.json",mimeType:"application/json",buffer:Buffer.from(numericPattern)});
      if(mode==='file') {
        await manual.check('input[name="bodyMode"][value="file"]');
        await manual.setInputFiles("#measFile",{name:"measurements.json",mimeType:"application/json",buffer:Buffer.from(primary)});
        await manual.setInputFiles("#fitFile",{name:"fit_spec.json",mimeType:"application/json",buffer:Buffer.from(fit)});
      }
      const body=mode==='chart'?'{"mode":"chart","stature_cm":92,"age_months":30}':'{"mode":"file","measurements":'+primary+'}';
      const request='{"body":'+body+',"pattern":'+numericPattern+(fit?',"fit_spec":'+fit:'')+'}';
      const expected=await manual.evaluate(async request=>{
        const ftx=await import('/pkg/ftx_wasm.js');await ftx.default({module_or_path:'/pkg/ftx_wasm_bg.wasm'});
        const result=ftx.run(request,'2026-10-29','2026-10-29T12:00');
        try {return {zip:Array.from(result.zip()),pattern:new TextDecoder().decode(result.file('pattern.json')),
          primary:new TextDecoder().decode(result.file('measurements.json')),fit:new TextDecoder().decode(result.file('fit_spec.json'))};}
        finally {result.free();}
      },request);
      assert.match(expected.pattern,/"integer": 9007199254740993/);assert.match(expected.pattern,/"signed_zero": -0\.0/);assert.match(expected.pattern,/"float_tag": 1\.0/);
      assert.match(expected.pattern,/"unsigned": 18446744073709551615/);
      assert.ok((await round(manual)).equals(Buffer.from(expected.zip)),mode+': browser complete archive equals direct raw-text Rust run');
      primary=expected.primary.replace('"wearer": {','"wearer": {'+probe);fit=expected.fit.replace('{','{'+probe);
    }
    for(const [buffer,error] of [[Buffer.from([0xc3,0x28]),/not valid UTF-8 JSON/],[Buffer.from('\ufeff{}'),/not valid UTF-8 JSON/],[Buffer.from('{'),/not valid UTF-8 JSON/],
      [Buffer.from(numericPattern.replace('18446744073709551615','18446744073709551616')),/64-bit range/],
      [Buffer.from(numericPattern.replace('18446744073709551615','-9223372036854775809')),/64-bit range/]]) {
      await manual.setInputFiles("#patternFile",{name:"invalid.json",mimeType:"application/json",buffer});
      assert.equal(await manual.locator("#resFiles a").count(),0,'Invalid replacement withdraws prior downloads');
      await manual.click("#go");await manual.waitForFunction(()=>!document.getElementById("errorBox").classList.contains("hidden"));
      assert.match(await manual.textContent("#errorText"),error);assert.equal(await manual.isVisible("#results"),false);
    }
    await manual.check('input[name="bodyMode"][value="chart"]');
    console.log("PASS JSON fidelity: uploaded pattern, primary measurement and fit files retain native-supported i64, signed zero and float semantics; complete archives equal direct raw-text WASM execution.");
    await bench.click("#clearTraceImport");assert.equal(await bench.locator("#resFiles a").count(),0);
    await bench.click("#go");await bench.waitForFunction(()=>!document.getElementById("errorBox").classList.contains("hidden"));
    assert.match(await bench.textContent("#errorText"),/choose a pattern.json file/);
    await bench.close();await manual.close();
    let release,arrived;const parked=new Promise(resolve=>{arrived=resolve;});
    const hold=route=>{release=route;arrived();},filter=/\/index\.html\?traceImport=/;
    await context.route(filter,hold);const waiting=page.waitForEvent("popup");await page.click("#openPattern");await parked;
    await page.fill("#names","{}");await release.continue();await context.unroute(filter,hold);const stale=await waiting;
    await stale.waitForFunction(()=>document.getElementById("traceImportText").textContent.startsWith("Tracing review changed"));
    assert.equal(await stale.isVisible("#results"),false);
    await stale.waitForFunction(()=>!document.getElementById("go").disabled);await stale.close();
    await load(bytes);await action("apply");
    const materialFilter=/\/materials\.html\?traceImport=/;let releaseMaterial,arrivedMaterial;
    const materialParked=new Promise(resolve=>{arrivedMaterial=resolve;});
    const holdMaterial=route=>{releaseMaterial=route;arrivedMaterial();};
    await context.route(materialFilter,holdMaterial);const materialWaiting=page.waitForEvent("popup");await page.click("#openMaterials");await materialParked;
    await page.fill("#names","{}");await releaseMaterial.continue();await context.unroute(materialFilter,holdMaterial);const staleMaterial=await materialWaiting;
    await staleMaterial.waitForFunction(()=>document.getElementById("roundImportText").textContent.startsWith("Tracing handoff refused"));
    assert.equal(await staleMaterial.isDisabled("#bind"),true);assert.equal(await staleMaterial.isDisabled("#cut"),true);
    assert.equal(await staleMaterial.evaluate(()=>window.opener===null),true);
    await staleMaterial.waitForFunction(()=>document.getElementById("status").textContent.startsWith("Ready"));await staleMaterial.close();
    assert.equal(await page.evaluate(()=>window.traceStored),false,"Tracing handoff performs no storage writes");
    assert.deepEqual(await page.evaluate(()=>Object.fromEntries(Object.keys(localStorage).map(k=>[k,localStorage.getItem(k)]))),{"fab-wb-bodyMode":'"chart"',"fab-wb-program":'"audit"'},"Only existing Workbench preferences persist, never a pattern");
    assert.deepEqual(errors,[]);assert.ok(requests.every(r=>r.url.startsWith(origin+"/")&&r.method==="GET"));
    console.log("PASS trace-to-Workbench: explicit same-origin handoff, ordinary-upload archive equality, no automatic run, cleared/stale transfer controls and no pattern persistence.");
    console.log("PASS tracing drafts: actual compiled-WASM scaled-pattern replay, exact editor source, wrong image/settings, native JSON refusal, save-after-refusal, cancellation and local-only controls. Artifacts:",work);
  } finally {await context.close();}
}

async function measurementEvidence(page, settle, work, nativeDir) {
  const assert = require("node:assert/strict");
  const request = JSON.parse(fs.readFileSync(path.join(nativeDir, "request.json")));
  const source = fs.readFileSync(path.join(nativeDir, "photo-measurements.json"));
  await page.check('input[name=program][value=zouave_bolero]');
  await page.check('input[name=bodyMode][value=tape]');
  await page.fill("#stature", String(request.body.stature_cm));
  await page.fill("#age", String(request.body.age_months));
  await page.locator('#tapeRows input[data-name="chest"]').waitFor();
  for (const input of await page.locator("#tapeRows input").all()) await input.fill("");
  for (const [name, value] of Object.entries(request.body.tape)) {
    await page.fill(`#tapeRows input[data-name="${name}"]`, String(value));
  }
  await page.locator("summary").filter({hasText:"Add photo or other measurement evidence"}).click();
  const upload = async (name, buffer) => page.setInputFiles("#supplementalFiles", {name, mimeType:"application/json", buffer});
  const absent = async () => assert.equal(await page.locator("#results").evaluate(e=>e.classList.contains("hidden")), true);
  await upload("photo-measurements.json", source);
  assert.match(await settle("#go",120000), /same wearer/);await absent();
  await page.check("#supplementalConsent");assert.equal(await settle("#go",120000), "");
  const saveRound=async dir=>{
    fs.mkdirSync(dir);
    // JSON round documents are in the actual ZIP download, not individual export links.
    const waiting=page.waitForEvent("download");await page.click("#resFiles a[download$='.zip']");
    const download=await waiting;assert.equal(await download.failure(),null);
    fs.copyFileSync(await download.path(),path.join(dir,"round.zip"));
    execFileSync("unzip",["-q","round.zip"],{cwd:dir});
  };
  const dir=path.join(work,"measurement-evidence");await saveRound(dir);
  for(const name of ["measurements.json","pattern.json","readiness.json","fit_spec.json"]) {
    assert.deepEqual(JSON.parse(fs.readFileSync(path.join(dir,name))),JSON.parse(fs.readFileSync(path.join(nativeDir,name))),name);
  }
  const measured=JSON.parse(fs.readFileSync(path.join(dir,"measurements.json")));
  assert.equal(measured.measurement_imports[0],source.toString("utf8"));
  assert.equal(measured.fused.arm_length.primary_provenance,"PHOTO_ESTIMATED");assert.equal(measured.taken_on,null);
  assert.ok(measured.records.some(r=>r.provenance==="MEASURED_TAPE"));
  await page.click("#clearSupplemental");assert.equal(await settle("#go",120000),"");
  const baselineDir=path.join(work,"measurement-baseline");await saveRound(baselineDir);
  const baseline=JSON.parse(fs.readFileSync(path.join(baselineDir,"pattern.json")));
  const withPhoto=JSON.parse(fs.readFileSync(path.join(dir,"pattern.json")));
  assert.notDeepEqual(baseline.pieces.find(p=>p.id==="sleeve").vertices,
    withPhoto.pieces.find(p=>p.id==="sleeve").vertices,"photo arm length must change the actual sleeve vertices");
  await upload("photo-measurements.json",source);await page.check("#supplementalConsent");
  assert.equal(await settle("#go",120000),"");
  await page.evaluate(()=>{window.__holdEvidence=true;});await page.click("#go");
  await page.waitForFunction(()=>!!window.__heldEvidence,null,{timeout:120000});
  await upload("same-bytes-new-source.json",source);await absent();
  await page.evaluate(()=>{const h=window.__heldEvidence;delete window.__heldEvidence;
    h.worker.dispatchEvent(new MessageEvent("message",{data:h.data}));});
  await absent();assert.equal(await page.isChecked("#supplementalConsent"),false);
  await page.check("#supplementalConsent");assert.equal(await settle("#go",120000),"");
  await page.fill('#tapeRows input[data-name="chest"]',"55");await absent();
  assert.equal(await page.isChecked("#supplementalConsent"),false);
  assert.match(await settle("#go",120000),/same wearer/);
  await page.fill('#tapeRows input[data-name="chest"]',String(request.body.tape.chest));
  const invalid=JSON.parse(source);invalid.records[0].sigma_mm=-1;
  for(const [name,buffer,pattern] of [["invalid.json",Buffer.from(JSON.stringify(invalid)),/sigma/],
    ["invalid-utf8.json",Buffer.from([0xc3,0x28]),/encoded data|encoding/i]]) {
    await upload(name,buffer);await page.check("#supplementalConsent");
    assert.match(await settle("#go",120000),pattern);await absent();
  }
  await upload("photo-replacement.json",source);await page.check("#supplementalConsent");
  assert.equal(await settle("#go",120000),"");
  // A saved combined file retains source text but must not append those same records again.
  await page.click("#clearSupplemental");await absent();
  await page.check('input[name=bodyMode][value=file]');
  await page.setInputFiles("#measFile",path.join(dir,"measurements.json"));
  assert.equal(await settle("#go",120000),"");
  const replayDir=path.join(work,"measurement-replay");await saveRound(replayDir);
  const replay=JSON.parse(fs.readFileSync(path.join(replayDir,"measurements.json")));
  assert.deepEqual(replay,measured);
  const imageHash=JSON.parse(source).photo.image_input.sha256;
  assert.equal(await page.evaluate(hash=>Object.values(localStorage).some(s=>s.includes(hash)),imageHash),false);
  await page.check('input[name=bodyMode][value=tape]');
  for (const input of await page.locator("#tapeRows input").all()) await input.fill("");
  await page.check('input[name=bodyMode][value=file]');
  console.log("PASS measurement evidence: actual EXIF-photo records plus tape, full native measurements/pattern/readiness/fit equality, exact imported text, real ZIP download, source edit/refusal controls and saved-file replay. Artifacts:",dir);
}

async function standaloneBodyCheck(page, settle, work, nativeDir) {
  const assert=require("node:assert/strict");
  const request=JSON.parse(fs.readFileSync(path.join(nativeDir,"request.json")));
  const sourcePath=path.join(nativeDir,"accepted_fit.json");
  const source=fs.existsSync(sourcePath)?fs.readFileSync(sourcePath):null;
  const modelPath=path.join(nativeDir,"model.ftxbody"), modelHash=sha(fs.readFileSync(modelPath));
  await page.check(`input[name=program][value=${request.program}]`);
  await page.check(`input[name=bodyMode][value=${request.body.mode}]`);
  if(request.body.mode==="file") {
    await page.setInputFiles("#measFile",{name:"measurements.json",mimeType:"application/json",
      buffer:Buffer.from(JSON.stringify(request.body.measurements))});
  } else {
    await page.fill("#stature",String(request.body.stature_cm));
    await page.fill("#age",String(request.body.age_months));
    await page.selectOption("#sex",request.body.sex||"");
    await page.locator('#tapeRows input[data-name="head"]').waitFor();
    if(request.body.bmi != null)await page.fill("#bmi",String(request.body.bmi));
    if(request.body.weight_kg != null)await page.fill("#weightKg",String(request.body.weight_kg));
    for(const el of await page.locator("#tapeRows input").all())await el.fill("");
    for(const [name,value] of Object.entries(request.body.tape))await page.fill(`#tapeRows input[data-name="${name}"]`,String(value));
  }
  assert.equal(await settle("#go",120000),"");
  assert.equal(await page.locator("#foldBox").evaluate(e=>e.classList.contains("hidden")),true);
  await page.setInputFiles("#bodyFile",modelPath);
  await page.waitForFunction(()=>!document.getElementById("bodyCheckGo").disabled,null,{timeout:120000});
  if(source) {
    await page.locator("#bodyFitFile").evaluate(e => { for (let p=e.parentElement; p; p=p.parentElement) if (p.tagName==="DETAILS") p.open=true; });
    await page.setInputFiles("#bodyFitFile",sourcePath);
    await page.waitForFunction(()=>/Fit report read/.test(document.getElementById("status").textContent));
    assert.equal(await page.isEnabled("#bodyCheckGo"),false);
    await page.check("#bodyFitConsent");
  }
  const gate=await page.locator("#resGate").innerHTML();
  assert.equal(await settle("#bodyCheckGo",120000),"");
  const dir=path.join(work,"standalone-body-check");fs.mkdirSync(dir);
  const download=async(selector,name)=>{
    const pending=page.waitForEvent("download");await page.click(selector);const file=await pending;
    assert.equal(await file.failure(),null);const bytes=fs.readFileSync(await file.path());
    fs.writeFileSync(path.join(dir,name),bytes,{flag:"wx"});return bytes;
  };
  const raw=await download('#bodyCheckFiles a[download="body_check.json"]',"body_check.json");
  const report=JSON.parse(raw), expected=JSON.parse(fs.readFileSync(path.join(nativeDir,"body_check.json")));
  await download("#resFiles a[download$='.zip']","round.zip");
  execFileSync("unzip",["-q","round.zip"],{cwd:dir});
  const measured=fs.readFileSync(path.join(dir,"measurements.json"));
  const nativeMeasurements=fs.readFileSync(path.join(nativeDir,"measurements.json"));
  // File uploads pass through JSON.parse/stringify: e.g. 1.0 becomes 1. Each digest must bind
  // its actual saved bytes, while every measurement and numerical body field must agree.
  assert.deepEqual(JSON.parse(measured),JSON.parse(nativeMeasurements));
  assert.equal(expected.measurements_sha256,sha(nativeMeasurements));
  assert.equal(report.measurements_sha256,sha(measured));
  expected.measurements_sha256=sha(measured);
  if(expected.model_fit_measurements) {
    assert.equal(expected.model_fit_measurements.source_measurements_sha256,sha(nativeMeasurements));
    expected.model_fit_measurements.source_measurements_sha256=sha(measured);
  }
  assert.deepEqual(report,expected);assert.equal(report.cloth_simulated,false);
  assert.equal(report.body.model_sha256,modelHash);assert.equal(report.body.provenance,"MODEL_FIT");
  assert.equal(await page.locator("#resGate").innerHTML(),gate);
  assert.equal(await page.locator("#bodyCheckReadings tr").count(),Object.keys(report.body.readings_mm).length+1);
  if(report.body.fit?.weight_kg?.target_source === "wearer.bmi")
    assert.match(await page.locator("#bodyCheckSummary").textContent(),/Weight from BMI and stature/);
  const estimatesLink='#bodyCheckFiles a[download="model_fit_measurements.json"]';
  if(report.model_fit_measurements) {
    const supplement=JSON.parse(await download(estimatesLink,"model_fit_measurements.json"));
    assert.deepEqual(supplement,report.model_fit_measurements);
    assert.ok(supplement.records.length && supplement.records.every(r=>r.provenance==="MODEL_FIT" && r.sigma_mm>0));
    assert.match(await page.locator("#bodyCheckReadings").textContent(),/Basis for σ/);
  } else assert.equal(await page.locator(estimatesLink).count(),0);
  if(source)assert.ok((await download('#bodyCheckFiles a[download="body_fit.json"]',"body_fit.json")).equals(source));
  await page.evaluate(()=>{window.__holdBodyCheck=true;});await page.click("#bodyCheckGo");
  await page.waitForFunction(()=>!!window.__heldEvidence,null,{timeout:120000});
  const editField=request.body.bmi != null ? "#bmi" : '#tapeRows input[data-name="head"]';
  const originalValue=request.body.bmi ?? request.body.tape?.head;
  if(source)await page.setInputFiles("#bodyFitFile",{name:"same-fit-new-source.json",mimeType:"application/json",buffer:source});
  else await page.fill(editField,String(originalValue+1));
  await page.evaluate(()=>{const h=window.__heldEvidence;delete window.__heldEvidence;
    h.worker.dispatchEvent(new MessageEvent("message",{data:h.data}));});
  assert.equal(await page.locator("#bodyCheckFiles a").count(),0);
  assert.equal(await page.isEnabled("#bodyCheckGo"),false);
  if(source) {
    const rejected=JSON.parse(source);rejected.status="REJECTED";
    await page.setInputFiles("#bodyFitFile",{name:"rejected-fit.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(rejected))});
    await page.waitForFunction(()=>/Fit report read/.test(document.getElementById("status").textContent));
    await page.check("#bodyFitConsent");assert.match(await settle("#bodyCheckGo",120000),/ACCEPTED|accepted/i);
    assert.equal(await page.locator("#bodyCheckFiles a").count(),0);
  } else {
    await page.fill(editField,String(originalValue));
    assert.equal(await settle("#go",120000),"");assert.equal(await settle("#bodyCheckGo",120000),"");
    assert.deepEqual(JSON.parse(await download('#bodyCheckFiles a[download="body_check.json"]',"body_check-replayed.json")),report);
  }
  await page.setInputFiles("#bodyFitFile",[]);await page.setInputFiles("#bodyFile",[]);
  assert.equal(await page.locator("#bodyCheckFiles a").count(),0);
  console.log("PASS standalone body check: native-equal body/measurement values, exact per-file hashes, actual download, flat-only garment, unchanged readiness and source/stale/refusal controls; source:",source?"accepted shape":"production tape fit","artifacts:",dir);
}

async function printableReferences(browser, origin, expectedDir) {
  const assert = require("node:assert/strict");
  const context = await browser.newContext({ javaScriptEnabled: false, acceptDownloads: true, userAgent });
  const page = await context.newPage(), errors = [], requests = [];
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "ftx-calibration-downloads-"));
  page.on("pageerror", e => errors.push(String(e)));
  page.on("request", r => requests.push({ url: r.url(), method: r.method() }));
  try {
    await page.goto(origin);
    await page.locator("#calibrationSheets summary").click();
    const panel = page.locator("#calibrationSheets");
    assert.match(await panel.textContent(), /100% \/ Actual size/);
    assert.match(await panel.textContent(), /both axes with a ruler/);
    assert.equal(await panel.locator("a[download]").count(), 6);
    for (const [paper, size, rows, originPx] of [["letter", [2550, 3300], 6, [135, 94]], ["a4", [2480, 3508], 7, [100, 94]]]) {
      for (const ext of ["pdf", "png", "json"]) {
        const name = `calib-sheet-${paper}.${ext}`, link = panel.locator(`a[download="${name}"]`);
        assert.equal(await link.getAttribute("href"), `calibration/${name}`);
        const pending = page.waitForEvent("download");
        await link.click();
        const download = await pending;
        assert.equal(download.suggestedFilename(), name);
        assert.equal(await download.failure(), null);
        const actual = fs.readFileSync(await download.path());
        assert.ok(actual.equals(fs.readFileSync(path.join(expectedDir, name))), `${name} differs from native output`);
        if (ext === "png") {
          assert.equal(actual.subarray(0, 8).toString("hex"), "89504e470d0a1a0a");
          assert.deepEqual([actual.readUInt32BE(16), actual.readUInt32BE(20)], size);
          assert.equal(actual.toString("ascii", 37, 41), "pHYs");
          assert.deepEqual([actual.readUInt32BE(41), actual.readUInt32BE(45), actual[49]], [11811, 11811, 1]);
        } else if (ext === "pdf") {
          assert.equal(actual.subarray(0, 8).toString(), "%PDF-1.4");
          assert.ok(actual.includes(Buffer.from("/BitsPerComponent 1 /Interpolate false")));
          assert.ok(actual.includes(Buffer.from(`/MediaBox [0 0 ${(size[0] * 0.24).toFixed(6)} ${(size[1] * 0.24).toFixed(6)}]`)));
        } else {
          const sidecar = JSON.parse(actual);
          assert.equal(sidecar.schema, "fabric-calib-sheet/1"); assert.equal(sidecar.paper, paper);
          assert.equal(sidecar.dpi, 300); assert.deepEqual(sidecar.image_px, size);
          assert.deepEqual([sidecar.board.squares_x, sidecar.board.squares_y, sidecar.board.square_mm, sidecar.board.marker_mm], [8, rows, 22, 16]);
          assert.equal(sidecar.board.dictionary, "DICT_4X4_50"); assert.equal(sidecar.board.legacy_pattern, false);
          assert.deepEqual(sidecar.board.origin_px, originPx); assert.equal(sidecar.pdf_lossless, true);
          assert.deepEqual(sidecar.bars.map(b => b.nominal_mm), [100, 101.6, 100, 101.6]);
          assert.deepEqual(sidecar.test_squares.map(s => s.nominal_mm), [100, 25.4]);
          assert.deepEqual(sidecar.files, { png: `calib-sheet-${paper}.png`, pdf: `calib-sheet-${paper}.pdf` });
          assert.equal(Object.hasOwn(sidecar, "paths"), false);
        }
        fs.writeFileSync(path.join(work, name), actual, { flag: "wx" });
        console.log(`PASS ${name}: actual no-JavaScript browser download equals native bytes (${sha(actual)})`);
      }
    }
    assert.deepEqual(errors, []);
    assert.ok(requests.every(r => r.url.startsWith(origin + "/") && r.method === "GET"));
    await panel.screenshot({ path: path.join(work, "references.png") });
    console.log(`PASS: all six printable references work without page JavaScript; local GET only, no page errors. Digital interoperability only; physical print/measurement accuracy unproven. Artifacts: ${work}`);
  } finally { await context.close(); }
}

async function generatedReferences(browser, origin, expectedDir) {
  const assert = require("node:assert/strict");
  const cases = [
    ["default-letter", "letter", 22, 16, "DICT_4X4_50"],
    ["default-a4", "a4", 22, 16, "DICT_4X4_50"],
    ["aruco4-large", "letter", 23, 15, "DICT_4X4_1000"],
    ["aruco5", "letter", 23, 15, "DICT_5X5_50"],
    ["aruco6", "a4", 18, 11, "DICT_6X6_250"],
    ["aruco7", "letter", 23, 15, "DICT_7X7_1000"],
    ["original", "a4", 18, 11, "DICT_ARUCO_ORIGINAL"],
    ["tag16", "letter", 22, 16, "DICT_APRILTAG_16H5"],
    ["tag25", "a4", 18, 11, "DICT_APRILTAG_25h9"],
    ["tag36-10", "letter", 23, 15, "DICT_APRILTAG_36H10"],
    ["tag36-11", "a4", 18, 11, "DICT_APRILTAG_36h11"],
    ["mip36", "letter", 22, 16, "DICT_ARUCO_MIP_36h12"],
  ].map(([id, paper, square, marker, dictionary]) => ({ id, paper, square, marker, dictionary }));
  const context = await browser.newContext({ userAgent, acceptDownloads: true });
  // Hold an actual computed worker result, then deliver it after cancellation/source edits.
  // Numeric data still comes from the unmodified production WASM, never from a test double.
  await context.addInitScript(() => {
    const Original = window.Worker;
    window.Worker = class extends Original {
      constructor(...args) {
        super(...args);
        this.addEventListener("message", e => {
          if (window.__holdSheet && e.data.type === "result") {
            e.stopImmediatePropagation(); window.__holdSheet = false;
            window.__heldSheet = { worker: this, data: e.data };
          }
        });
      }
    };
  });
  const page = await context.newPage(), errors = [], requests = [];
  context.on("request", r => requests.push({ url: r.url(), method: r.method() }));
  page.on("pageerror", e => errors.push(String(e)));
  const panel = page.locator("#sheetDownloads");
  const absent = async () => assert.equal(await panel.locator("a").count(), 0);
  const configure = async c => {
    await page.selectOption("#sheetPaper", c.paper);
    await page.fill("#sheetSquare", String(c.square)); await page.fill("#sheetMarker", String(c.marker));
    await page.fill("#sheetDictionary", c.dictionary); await absent();
  };
  const complete = async () => {
    await page.click("#sheetGenerate");
    await page.waitForFunction(() => !document.getElementById("sheetGenerate").disabled, null, { timeout: 60000 });
  };
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "ftx-generated-references-"));
  try {
    await page.goto(origin + "/?blank=1"); await page.waitForFunction(() => document.querySelectorAll("#sheetDictionaries option").length === 27);
    await page.locator("#calibrationSheets summary").click();
    for (const c of cases) {
      await configure(c); await complete(); assert.equal(await panel.locator("a").count(), 3, await page.textContent("#sheetStatus"));
      for (const ext of ["pdf", "png", "json"]) {
        const name = `calib-sheet-${c.paper}.${ext}`, event = page.waitForEvent("download");
        await panel.locator(`a[download="${name}"]`).click(); const d = await event;
        assert.equal(await d.failure(), null); const bytes = fs.readFileSync(await d.path());
        assert.ok(bytes.equals(fs.readFileSync(path.join(expectedDir, c.id, name))), `${c.id}/${name}: WASM/native bytes differ`);
        fs.writeFileSync(path.join(work, `${c.id}-${name}`), bytes, { flag: "wx" });
        // Chromium throttles more than ten rapid downloads from one page. Pace clicks;
        // keep each real download and byte comparison rather than bypassing the UI.
        await page.waitForTimeout(150);
      }
      console.log(`PASS generated ${c.id}: matching native PNG/PDF/sidecar bytes`);
    }
    for (const negative of [{ dictionary: "DICT_5X5_51" }, { marker: 22 }, { square: 22.5 }, { square: 24 }, { marker: 0 }]) {
      await configure({ paper: "letter", square: 22, marker: 16, dictionary: "DICT_4X4_50", ...negative });
      await complete(); await absent(); assert.match(await page.textContent("#sheetStatus"), /refused/);
      console.log(`PASS generated refusal ${JSON.stringify(negative)}: no stale/partial downloads`);
    }
    for (const change of ["cancel", "sheetPaper", "sheetSquare", "sheetMarker", "sheetDictionary"]) {
      await configure({ paper: "letter", square: 22, marker: 16, dictionary: "DICT_4X4_50" });
      await page.evaluate(() => { window.__heldSheet = null; window.__holdSheet = true; });
      await page.click("#sheetGenerate"); await page.waitForFunction(() => window.__heldSheet !== null, null, { timeout: 60000 });
      if (change === "cancel") await page.click("#sheetCancel");
      else if (change === "sheetPaper") await page.selectOption("#sheetPaper", "a4");
      else await page.fill("#" + change, change === "sheetDictionary" ? "DICT_5X5_50" : "18");
      await absent();
      await page.evaluate(() => { const h = window.__heldSheet; h.worker.dispatchEvent(new MessageEvent("message", { data: h.data })); window.__heldSheet = null; });
      await absent(); assert.equal(await page.isDisabled("#sheetCancel"), true);
      console.log(`PASS generated ${change}: late actual-WASM result cannot publish`);
    }
    assert.deepEqual(errors, []); assert.ok(requests.every(r => r.method === "GET" && r.url.startsWith(origin + "/")));
    console.log(`PASS:12 positive/5 refusal/5 late-result controls, no page errors or uploads/external requests. Digital software checks only; physical print accuracy unproven. Downloads: ${work}`);
  } finally { await context.close(); }
}

async function checkPanelMovement(page,record,reference) {
  const {vertices,frames,contact_replay:replay,panels} = record;
  const n = frames-replay.first_physical;
  if (!panels || n < 2) {
    check(!await page.isVisible("#shiftControls"), "unmapped or final-only cloth has no vertex pairing");
    return;
  }
  check(await page.isVisible("#shiftControls") && /coincide/.test(await page.textContent("#shiftPoint")),
    "identical cloth has zero displacement");
  const full = frames === record.source_frames;
  const current = Buffer.from(replay.positions_f32,"base64");
  const panel = panels.at(-1), j = panel.start;
  const load = async (name,xyz,fields={}) => {
    const other = {...record,...fields, contact_replay:{...replay,positions_f32:xyz.toString("base64")}};
    await reference.setInputFiles({name,mimeType:"text/html",
      buffer:Buffer.from("\nconst D = "+JSON.stringify(other)+";\nconst $ = ")});
    await page.waitForFunction(f=>document.querySelector("#referenceStatus").textContent.endsWith(f),name);
  };
  // Move just one vertex toward the middle of the admitted x range.
  const moved = Buffer.from(current), offset = (vertices*(n-1)+j)*12;
  const x = moved.readFloatLE(offset), middle = (record.lo[0]+record.hi[0])/2;
  moved.writeFloatLE(x+(x>middle ? -1 : 1)*Math.min(.003,(record.hi[0]-record.lo[0])/4),offset);
  const mm = Math.abs(moved.readFloatLE(offset)-x)*1000;
  await load("one-vertex.html",moved);
  await page.selectOption("#shiftPanel",{label:panel.instance});
  await page.check("#shadeShift");
  check(mm>0 && (await page.textContent("#shiftPoint"))===panel.instance+" · vertex "+j &&
    (await page.textContent("#shiftValue")).includes("Peak "+mm.toFixed(3)+" mm · RMS "+(mm/Math.sqrt(panel.end-panel.start)).toFixed(3)+" mm"),
    "a known single-vertex change locates the right physical panel and uses its own RMS denominator");
  const download = page.waitForEvent("download");
  await page.click("#saveShifts");
  const lines = fs.readFileSync(await (await download).path(),"utf8").trimEnd().split("\r\n");
  check(lines.length===1+(full?n:1)*(panels.length+1) && Math.abs(Number(lines.at(-1).split(",").at(-3))-mm)<1e-10,
    "movement download retains all panels and the unrounded peak");
  if (full) {
    await page.locator("#frame").press("Home");
    check(!await page.isVisible("#shiftScale") && !await page.textContent("#shiftPoint"),
      "presentation frames have no movement measurement");
    await page.click("#shiftPeak");
    check(await page.isVisible("#shiftScale") && (await page.textContent("#phase")).startsWith("Draped"),
      "peak navigation restores the changed frame and scale");
    if (n>2) {
      const corrupt = Buffer.from(current);
      corrupt.writeFloatLE(NaN,vertices*12);
      await load("bad-interior.html",corrupt);
      check(!await page.isVisible("#shiftControls") && await page.isVisible("#pair") && !await page.isChecked("#shadeShift"),
        "invalid intermediate coordinates retire the movement overlay and leave the verified section");
    }
    await load("thinned.html",moved,{source_frames:frames+1});
    check(await page.isVisible("#shiftControls") && !await page.isVisible("#shiftPlot") &&
      !await page.isVisible("#shiftPeak"),"a thinned recording only compares endpoints");
  }
  const different = Buffer.from(current);
  different[0] ^= 1;
  await load("different-start.html",different);
  check(!await page.isVisible("#saveShifts") && await page.isVisible("#pair") && !await page.textContent("#shiftPoint"),
    "changing one sewn coordinate withdraws the previous comparison without losing the height check");
}

async function offlineViewer(browser, file) {
  const html = fs.readFileSync(file, "utf8");
  const imports = JSON.parse(html.split('<script type="importmap">')[1].split('</script>')[0]).imports;
  for (const [name, digest] of [
    ["three", "3e690ac7d180b0aadf0891bea39eec643e29e2d3e75c99b18689518665f69ba6"],
    ["three/addons/controls/OrbitControls.js", "5a44a9e86a2a0fb11933eed69bc2cd33c76a496854c1aed6ed776efa87d7b064"],
  ]) {
    const prefix = "data:text/javascript;base64,";
    if (!imports[name].startsWith(prefix)) throw Error(`${name} is not embedded in the viewer`);
    check(sha(Buffer.from(imports[name].slice(prefix.length), "base64")) === digest, `${name} matches its pinned upstream bytes`);
  }
  check(html.includes(fs.readFileSync(path.join(root, "assets/three-r160/LICENSE"), "utf8")), "the complete renderer license is distributed with the viewer");
  const context = await browser.newContext({ offline: true, userAgent, reducedMotion: "reduce" });
  const page = await context.newPage(), errors = [], external = [];
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "ftx-offline-viewer-"));
  page.on("pageerror", e => errors.push(String(e)));
  page.on("request", r => { if (/^https?:/.test(r.url())) external.push(r.url()); });
  try {
    await page.goto(pathToFileURL(path.resolve(file)).href);
    await page.waitForFunction(() => document.body.dataset.ready, null, { timeout: 20000 });
    check(await page.getAttribute("body", "data-ready") === "1", "offline viewer initializes from file://");
    if (await page.getAttribute("body", "data-ready") !== "1") throw Error(await page.textContent("#error"));
    check(await page.locator("#stage canvas").count() === 1, "the production renderer creates its canvas");
    const frames = await page.evaluate(() => window.__fold.frames);
    check(frames > 1, "the viewer contains multiple retained frames");
    const slider = page.locator("#frame"), canvas = page.locator("#stage canvas");
    await slider.focus(); await slider.press("Home");
    check(/Flat pattern|Shape the panels separately/.test(await page.textContent("#phase"))
      && (await page.textContent("#count")) === `1 / ${frames}`, "Home selects the board frame");
    const board = await canvas.screenshot({ path: path.join(work, "board.png") });
    const data = text => text.split("\nconst D = ")[1].split(";\nconst $ = ")[0];
    // On macOS a closed drop-down ignores End, so choose its last option through the menu there.
    const mac = process.platform === "darwin", by = mac ? "menu" : "keyboard";
    const chooseLast = async list => mac
      ? list.selectOption({ index: await list.locator("option").count() - 1 }) : list.press("End");
    const record = JSON.parse(data(html)), edges = page.locator("#edgeChoice");
    if (record.panels) {
      const panel = record.panels.at(-1), edge = panel.edges.at(-1);
      await chooseLast(edges);
      check((await edges.locator("option:checked").textContent()) === panel.instance+" / "+edge.id &&
        (await page.textContent("#edgeName")).includes(panel.piece+" / "+edge.source+" · "+edge.from+" → "+edge.to) &&
        await page.isVisible("#flatPanel") && (await page.getAttribute("#boundary","d")).startsWith("M"),
        `${by} selection highlights the physical edge and identifies its original drafting endpoints`);
    }
    await slider.press("End");
    if (record.panels) check(!await page.isVisible("#flatPanel") && !await edges.inputValue(),
      "changing frames clears the previous panel and edge");
    check(/Draped/.test(await page.textContent("#phase")), "End selects the draped frame");
    check(await page.textContent("#count") === `${frames} / ${frames}`, "the frame counter reaches the final retained frame");
    const draped = await canvas.screenshot({ path: path.join(work, "draped.png") });
    check(sha(board) !== sha(draped), "different retained geometry changes the rendered pixels");
    if (await page.isVisible("#section")) {
      const distances = await page.evaluate(() => {
        const box = (x, y, w, h) => {
          const p = [[x-w,y-h],[x+w,y-h],[x+w,y+h],[x-w,y+h]];
          return p.map((a,i) => [a,p[(i+1)%4]]);
        };
        const torso = box(0,0,100,105), arm = box(220,0,20,40), cloth = box(0,-20,110,115);
        const gaps = (skin, dress) => window.__fold.sectionRulers(skin,dress).map(r => r?.mm ?? null);
        return [
          gaps([...arm,...torso],cloth), gaps(torso,[...cloth,...box(0,0,200,120)]),
          gaps(torso,cloth.slice(1)), gaps(torso,torso), gaps(torso,[]),
          gaps([...torso,...box(800,0,100.001,105)],cloth), gaps([...torso.slice(1),...arm],cloth)
        ];
      });
      require("node:assert/strict").deepEqual(distances,
        [[30,-10],[15,-10],[null,-10],[0,0],[null,null],[],[]]);
      const sampled = await page.evaluate(() => window.__fold.heightReadings(12,13,h =>
        h === 1.2 ? [[{mm:0},{mm:-2}],[null,{mm:1}]] : [[],[{mm:5},null]]));
      require("node:assert/strict").deepEqual(JSON.parse(JSON.stringify(sampled)),[
        {height:1.2,sides:[{current:0},{current:-2,reference:1,change:-3}]},
        {height:1.3,sides:[{reference:5},{}]}
      ]);
      if (!await page.locator("#section").evaluate(el => el.open)) await page.click("#section summary");
      if (await page.isVisible("#forget")) await page.click("#forget");
      const verdict = page.locator("#verdict"), findings = page.locator("#activeFlags div");
      await verdict.press("Enter");
      const currentFlags = await findings.textContent();
      check(await findings.isVisible() && currentFlags && (await verdict.textContent()).startsWith("Current"),
        "the active drape's findings open from the keyboard without hover");
      await verdict.press("Enter");
      await page.locator("#rulers strong").first().waitFor();
      const level = page.locator("#level"), outline = page.locator("#profile path");
      const initial = await level.inputValue();
      check(await outline.count() > 0, "the final section draws the recorded surfaces");
      await level.fill("-1");
      check(await outline.count() === 0 && !await page.locator("#rulers strong").count(),
        "an invalid level clears both the section and its measurements");
      await page.click("#resetLevel");
      check(await level.inputValue() === initial && await outline.count() > 0,
        "reset restores the original plane and cuts through the geometry again");
      const reference = page.locator("#referenceFile"), pair = page.locator("#comparison");
      await reference.setInputFiles(file);
      await pair.waitFor({timeout:10000});
      const values = await pair.locator("td").allTextContents();
      check(values.slice(0,2).every((v,i) => v === values[i+2] && values[i+4] === (v === "—" ? "—" : "0.0")),
        "the same recording gives zero change wherever both surfaces cross the plane");
      if (await page.locator("#shifts").count()) await checkPanelMovement(page,record,reference);
      const scan = page.locator("#scan"), choice = page.locator("#heightChoice");
      if (await scan.getAttribute("aria-expanded") !== "true") await scan.click();
      async function gapRows() {
        const pending = page.waitForEvent("download");
        await page.click("#saveHeights");
        const csv = fs.readFileSync(await (await pending).path(),"utf8").trimEnd();
        return csv.split("\r\n").map(line => line.split(","));
      }
      const [header,...rows] = await gapRows();
      check(header.length === 7 && rows.length === 41 && rows.every(([h,f,b,rf,rb,df,db],i) =>
        (!i || Number(rows[i-1][0])<Number(h)) && f===rf && b===rb && df===(f ? "0" : "") && db===(b ? "0" : "")),
        "the common survey exports increasing planes and keeps unavailable pairs distinct from zero change");
      const prediction = await page.evaluate(() => window.__fold.initialSection);
      await slider.press("Home");
      await choice.focus();
      await chooseLast(choice);
      check(await level.inputValue() === rows[0][0] && /Draped/.test(await page.textContent("#phase")),
        `${by} survey navigation returns to the final physical frame at the chosen height`);
      const plot = page.locator("#heightPlot"), bounds = await plot.boundingBox();
      await plot.click({position:{x:bounds.width/2,y:bounds.height*134/264}});
      check(await level.inputValue() === rows[20][0] && await choice.inputValue() === rows[20][0],
        "picking a height synchronizes the survey and the original ruler");
      require("node:assert/strict").deepEqual(await page.evaluate(() => window.__fold.initialSection),prediction);
      await page.click("#resetLevel");
      // A reference is data even after a round trip through a new HTML file.
      const note = "</script><script>window.openedOther = true</script>";
      if (record.panels) record.panels[0].piece = note;
      record.report.arm_deg = 35;
      record.report.arm_pose = {left_abduction_deg:20,right_abduction_deg:80};
      record.report.gating.push("test gate");
      record.report.advisory.push(note);
      await reference.setInputFiles({name:"private-filename.html", mimeType:"text/html",
        buffer:Buffer.from("\nconst D = " + JSON.stringify(record) + ";\nconst $ = ")});
      await pair.waitFor({timeout:10000});
      if (record.panels) check(!await page.isVisible("#shiftControls"),"a different panel map prevents vertex comparison");
      await page.check("#showReference");
      check(/Reference/.test(await page.textContent("#phase")), "the reference can be inspected in 3D");
      const armLabels = "left arm 20°, right arm 80°";
      check((await verdict.textContent()).includes(armLabels), "both recorded arm angles take precedence over the shared angle");
      await verdict.click();
      check((await verdict.textContent()).startsWith("Reference") && await findings.isVisible() &&
        (await findings.textContent()).includes("Gating · test gate") &&
        (await findings.textContent()).endsWith("Advisory · "+note) && !await findings.locator("script").count(),
        "the displayed reference exposes its own gating and advisory text in order");
      const save = page.locator("#savePair");
      await page.check("#plain");
      await page.selectOption("#finish", {label:"Deep"});
      await page.uncheck("#showPlane");
      const pending = page.waitForEvent("download");
      await save.click();
      const copy = path.join(work, "fold-comparison.html");
      await (await pending).saveAs(copy);
      const saved = fs.readFileSync(copy,"utf8");
      check(data(saved) === data(html), "the comparison preserves every byte of the current recording");
      const selected = JSON.parse(saved.split('id="savedPair">')[1].split("</script>")[0]);
      check(selected.cut.frames === 1 && selected.cut.contact_replay.positions_f32.length === selected.cut.vertices*16,
        "saving retains only the final physical frame of the reference");
      if (record.panels) check(selected.cut.positions === record.positions.slice(0,record.vertices*8),
        "the flat diagram retains only the other garment's initial board");
      await page.goto(pathToFileURL(copy).href);
      await pair.waitFor({timeout:15000});
      check(!await page.isVisible("#shiftControls"),"a saved final reference cannot masquerade as a complete replay");
      check(await choice.isVisible(), "the saved comparison recomputes the open height profile from its two final meshes");
      require("node:assert/strict").deepEqual(await gapRows(),[header,...rows]);
      check(!saved.includes("private-filename.html") && !await page.evaluate(() => window.openedOther) &&
        (await page.textContent("#referenceFlags div")).includes(note),
        "saved warnings remain inert text and the local filename stays private");
      // A saved numeric height can round-trip as "519" after starting as "519.0".
      check(await page.isChecked("#plain") && await page.isChecked("#showReference") &&
        !await page.isChecked("#showPlane") && await page.inputValue("#finish") === "#704434" &&
        await level.evaluate(el => el.valueAsNumber) === Number(initial) && await page.textContent("#play") === "Play",
        "the private copy opens paused on the selected garment, height and finishes");
      require("node:assert/strict").deepEqual(await pair.locator("td").allTextContents(), values);
      check((await verdict.textContent()).includes(armLabels), "the paired viewer restores both displayed arm angles");
      if (record.panels) {
        await edges.selectOption("0");
        check((await page.textContent("#edgeName")).includes(note) && !await page.locator("#edgeName script").count(),
          "the restored reference uses its own inert source names");
      }
      await slider.press("Home");
      if (record.panels) check(!await page.textContent("#edgeName") && !await edges.inputValue(),
        "returning to this cut withdraws the other garment's edge");
      check(!await page.isChecked("#showReference") && await pair.isVisible() && await save.isDisabled(),
        "scrubbing restores the current recording and keeps the final comparison");
      check((await verdict.textContent()).startsWith("Current") && await findings.textContent() === currentFlags,
        "returning to the current cut withdraws the other garment's findings");
      await slider.press("End");
      await level.fill("-1");
      check(!await pair.isVisible() && !await outline.count(), "invalid levels also clear the comparison");
      await page.click("#resetLevel");
      await page.check("#showReference");
      await page.click("#forget");
      const [single,...current] = await gapRows();
      check(single.length === 3 && current.every((row,i) => row.length === 3 && row.join() === rows[i].slice(0,3).join()),
        "removing a reference clears both reference and difference columns");
      check(!await pair.isVisible() && await page.isVisible("#rulers strong:first-child"),
        "removing the local reference restores the single recording");
      check(!await page.isChecked("#showReference") && /Draped/.test(await page.textContent("#phase")),
        "the reference mesh is detached on removal");
      check(!await save.isVisible(), "removing the reference retires the paired download");
      if (record.panels) {
        record.panels[0].edges[0].samples[0] = record.vertices;
        await reference.setInputFiles({name:"bad-map.html",mimeType:"text/html",
          buffer:Buffer.from("\nconst D = " + JSON.stringify(record) + ";\nconst $ = ")});
        await page.check("#showReference");
        check(!await edges.isVisible() && await pair.isVisible(),
          "an invalid reference edge disables picking without borrowing the current panel map");
        await page.click("#forget");
      }
      await reference.setInputFiles({name:"other.html", mimeType:"text/html",
        buffer:Buffer.from('<script>window.openedOther = true</script>\nconst D = {"schema":"fabric-fold-viewer/1","body":{}};\nconst $ = ')});
      await page.locator("#referenceStatus.bad").waitFor();
      check(/form or pose differs/.test(await page.textContent("#referenceStatus")) &&
        !await page.evaluate(() => window.openedOther) && !await pair.isVisible(),
        "a different form is refused without executing the selected document");
      await page.click("#section summary");
    }
    await page.check("input[name=colour][value=strain_rgb]");
    await page.uncheck("#showBody");
    await page.click("#play");
    check(await page.textContent("#play") === "Pause", "playback resumes through the normal control");
    const blob = await page.evaluate(html => URL.createObjectURL(new Blob([html], { type: "text/html" })), html);
    await page.goto(blob);
    await page.waitForFunction(() => document.body.dataset.ready, null, { timeout: 20000 });
    check(await page.getAttribute("body", "data-ready") === "1" && await page.locator("#stage canvas").count() === 1,
      "the same HTML also renders as an offline blob preview");
    check(external.length === 0, `no HTTP(S) requests (${external.length})`);
    check(errors.length === 0, `no page errors${errors.length ? ": " + errors.join(" | ") : ""}`);
    console.log(`viewer sha256 ${sha(fs.readFileSync(file))}; screenshots in ${work}`);
  } finally { await context.close(); }
}

(async () => {
  const launchOpts = { executablePath: process.env.CHROMIUM_EXECUTABLE || process.env.FTX_CHROMIUM_EXECUTABLE || undefined };
  if (standalone) {
    const browser = await chromium.launch(launchOpts);
    try { await offlineViewer(browser, standalone); } finally { await browser.close(); }
    process.exit(failed ? 1 : 0);
  }
  const port = 20000 + Math.floor(Math.random() * 20000);
  const srv = spawn("python3", ["-m", "http.server", String(port), "--bind", "127.0.0.1", "-d", webDir], { stdio: ["ignore", "ignore", "inherit"] });
  await new Promise((r) => setTimeout(r, 1200));
  const browser = await chromium.launch(launchOpts);
  if (alterations) {
    try {await directAlterations(browser,`http://localhost:${port}`);}
    finally {await browser.close();srv.kill();}
    return;
  }
  if(traceEdits) {
    try {await tracingEdits(browser,`http://localhost:${port}`);}
    finally {await browser.close();srv.kill();}
    return;
  }
  if (calibrationSheets || generatedSheets) {
    try {
      if (generatedSheets) await generatedReferences(browser, `http://localhost:${port}`, path.resolve(generatedSheets));
      else await printableReferences(browser, `http://localhost:${port}`, path.resolve(calibrationSheets));
    }
    finally { await browser.close(); srv.kill(); }
    return;
  }
  // The saved worksheet and material handoff open a second tab in the same context.
  const context = await browser.newContext({ userAgent });
  const page = await context.newPage();
  if (evidenceReplay || bodyCheckReplay) await page.route("**/worker.js",async route=>{
    const response=await route.fetch();
    // Freeze the caller's date, not numerical results, to the native page fixture's clock.
    await route.fulfill({response,body:"const NativeDate=Date; globalThis.Date=class extends NativeDate { constructor(...a) { super(...(a.length?a:[2026,9,13,12,0])); } };\n"+await response.text()});
  });
  if (evidenceReplay || bodyCheckReplay) await page.addInitScript(()=>{
    const Original=window.Worker;
    window.Worker=class extends Original {
      constructor(...args) {super(...args);this.addEventListener("message",e=>{
        if((window.__holdEvidence && e.data.type==="result") || (window.__holdBodyCheck && e.data.type==="bodyChecked")) {
          e.stopImmediatePropagation();window.__holdEvidence=false;window.__holdBodyCheck=false;window.__heldEvidence={worker:this,data:e.data};
        }
      });}
    };
  });
  const errors = [], requests = [];
  page.context().on("request", r => { if (/^https?:/.test(r.url())) requests.push({ url: r.url(), method: r.method() }); });
  page.on("console", (m) => { if (m.type() === "error") errors.push(m.text()); });
  page.on("pageerror", (e) => errors.push(String(e)));
  const runs = async () => +(await page.evaluate(() => document.body.dataset.runs || 0));
  const settle = async (click, timeout) => {
    const n = await runs();
    await page.click(click);
    await page.waitForFunction((n) => +(document.body.dataset.runs || 0) > n, n, { timeout });
    return page.$eval("#errorBox", (e) => (e.classList.contains("hidden") ? "" : e.textContent.trim()));
  };
  const bytes = async (sel) => Buffer.from(await page.$eval(sel, async (a) => {
    const b = new Uint8Array(await (await fetch(a.href)).arrayBuffer());
    let s = "";
    for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode.apply(null, b.subarray(i, i + 0x8000));
    return btoa(s);
  }), "base64");
  const work = fs.mkdtempSync(path.join(os.tmpdir(), "ftx-check-web-"));
  const writeTimingFingerprint = () => {
    if (!timingRuns) return;
    const fingerprint = {
      lane: "browser_timing_only", requested_runs_per_garment: timingRuns, warmups_per_garment: 3,
      garments: ["zouave_bolero", "zouave_trousers"],
      duration_clock: "Node performance.now (monotonic milliseconds)",
      host: { cpu: os.cpus()[0].model, logical_cpus: os.cpus().length, ram_bytes: os.totalmem(),
        platform: os.platform(), arch: os.arch(), kernel: os.release(), node: process.version },
      browser: browser.version(), repository_head: process.env.FTX_REPOSITORY_HEAD || (() => {
        const rev = spawnSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" });
        return rev.status === 0 ? rev.stdout.trim() : "git-archive (detached source export; bind via FTX_REPOSITORY_HEAD)";
      })(),
      declared_build_profile: process.env.FTX_WASM_PROFILE || "unspecified; bind the artifact hash to its build receipt",
      wasm_sha256: sha(fs.readFileSync(path.join(root, "web/pkg/ftx_wasm_bg.wasm"))),
      glue_sha256: sha(fs.readFileSync(path.join(root, "web/pkg/ftx_wasm.js"))),
      model_sha256: sha(fs.readFileSync(model)),
      sources: Object.fromEntries(["web/index.html", "web/worker.js", "tools/check_web.cjs"].map(n => [n, sha(fs.readFileSync(path.join(root, n)))])),
      conditions: "Headless Chromium on a shared host; no affinity, clock/governor changes or cache flush. Model retained in worker; each garment drafted once. Fold click to completed result, including tape fit and UI delivery; viewer checks outside timing. Sequential bolero then trousers.",
      started_utc: new Date().toISOString(), system_load: os.loadavg(),
    };
    fs.writeFileSync(path.join(work, "fingerprint.json"), JSON.stringify(fingerprint, null, 2), { flag: "wx" });
  };
  const timedFolds = async (dir, program) => {
    const rows = [];
    const inputs = Object.fromEntries(["pattern.json", "measurements.json", "fit_spec.json"].map(n => [n, sha(fs.readFileSync(path.join(dir, n)))]));
    let reference = null, viewerFile = null, verifiedOffline = false;
    try {
      await page.check("#selfContact");
      for (let i = 0; i < timingRuns + 3; i++) {
        const warmup = i < 3, name = `${warmup ? "warmup" : "sample"}-${warmup ? i + 1 : i - 2}`;
        const row = { name, warmup, started_utc: new Date().toISOString(), system_load_start: os.loadavg() };
        const t0 = performance.now();
        try {
          const err = await settle("#foldGo", 900000);
          row.elapsed_ms = performance.now() - t0;
          if (err) throw Error(err);
          const raw = await bytes("a[download='sim_report.json']"), report = JSON.parse(raw);
          fs.writeFileSync(path.join(dir, `${name}.report.json`), raw, { flag: "wx" });
          row.report_sha256 = sha(raw);
          row.numerical_settled = report.numerical?.settled === true;
          row.all_steps_converged = report.numerical?.sew?.unconverged === 0 && report.numerical?.drape?.unconverged === 0;
          row.gating = report.gating;
          row.self_contact = report.self_contact;
          row.vertices = report.vertices; row.faces = report.faces;
          reference ||= row.report_sha256;
          row.valid = row.numerical_settled && row.all_steps_converged && Array.isArray(row.gating) && row.gating.length === 0
            && row.self_contact?.enabled === true && row.self_contact.thickness_mm === 2
            && row.report_sha256 === reference && row.elapsed_ms < 300000;
          if (!row.valid) throw Error("numerical, contact, digest or declared 300-second browser budget failed");
          if (i === 3) {
            viewerFile = path.join(dir, "browser_fold_viewer.html");
            fs.writeFileSync(viewerFile, await bytes("a[download='fold_viewer.html']"), { flag: "wx" });
          }
        } catch (e) {
          row.elapsed_ms ??= performance.now() - t0;
          row.valid = false; row.error = String(e);
          throw e;
        } finally {
          row.system_load_end = os.loadavg(); rows.push(row);
          fs.appendFileSync(path.join(dir, "timings.jsonl"), JSON.stringify(row) + "\n");
          console.log(`${program} ${name}: ${row.elapsed_ms} ms, ${row.valid ? "valid" : row.error}`);
        }
      }
      const failuresBefore = failed;
      await offlineViewer(browser, viewerFile);
      verifiedOffline = failed === failuresBefore;
    } finally {
      const samples = rows.filter(r => !r.warmup), complete = verifiedOffline && rows.length === timingRuns + 3 && rows.every(r => r.valid);
      const times = samples.map(r => r.elapsed_ms).sort((a, b) => a - b);
      const quantile = q => times[Math.ceil(q * times.length) - 1];
      const result = { program, inputs, warmups_requested: 3, runs_requested: timingRuns,
        attempts: rows.length, retained_runs: samples.length, complete, offline_viewer_passed: verifiedOffline, report_sha256: reference,
        latency_ms: complete ? { min: times[0], p50: quantile(0.5), p95: quantile(0.95), max: times.at(-1) } : null,
        statistics: "Empirical nearest-rank quantiles; no tail confidence or hardware extrapolation. Failed/incomplete runs have no latency summary." };
      fs.writeFileSync(path.join(dir, "timing-summary.json"), JSON.stringify(result, null, 2), { flag: "wx" });
      console.log(JSON.stringify(result));
    }
  };
  try {
    writeTimingFingerprint();
    await page.goto(`http://localhost:${port}/`);
    // The page drafts its example as soon as the module is ready. A fast host finishes that before "Ready" is seen.
    await page.waitForFunction(() => /Done|Could not/.test(document.getElementById("status").textContent), null, { timeout: 60000 });
    check(/Done/.test(await page.textContent("#status")), "the module loads and drafts its example");
    for (const [program, status] of [["zouave_bolero", "CONVERGED"], ["zouave_trousers", "CONVERGED"], ["fez", "CONVERGED"]]) {
      await page.check(`input[name=program][value=${program}]`);
      const err = await settle("#go", 120000);
      check(!err && (await page.textContent("#resStatus")) === status, `${program} round ${status}`);
      await page.locator("#homePrint").evaluate(panel=>panel.open=true);
      await page.waitForSelector("#printPages");
      check(await page.locator("#printMap path.active").count()>0 && await page.locator("#printPieces input:checked").count()===0,
        program+" has a fresh full-sheet print map");
    }
    // Actual file uploads through the page/worker/WASM; saved fold inputs must follow records.
    const oracle = JSON.parse(fs.readFileSync(path.join(root, "tests/fixtures/oracle/web/webapp.json")));
    const source = oracle.cases.find(c => c.id === "file-pattern-spec").input.body.measurements;
    const stale = structuredClone(source);
    stale.fused.chest.value_mm = 1111; stale.fused.waist.value_mm = 1234;
    const measured = structuredClone(source); measured.wearer.reference = false;
    for (const r of measured.records) {
      r.provenance = "MEASURED_TAPE"; r.method = "test: synthetic independent tape control";
      r[Object.hasOwn(r, "sigma_deg") ? "sigma_deg" : "sigma_mm"] = 1;
    }
    await page.check("input[name=program][value=zouave_bolero]");
    await page.check("input[name=bodyMode][value=file]");
    let original, ready;
    for (const name of ["fresh", "stale", "measured", "modeled"]) {
      const input = name === "fresh" ? source : name === "stale" ? stale : name === "measured" ? measured : structuredClone(ready);
      if (name === "modeled") for (const r of input.records) {
        r.provenance = "MODEL_FIT"; r.method = "test: model estimate, not an independent measurement";
      }
      const upload = path.join(work, `upload-${name}.json`), raw = Buffer.from(JSON.stringify(input));
      fs.writeFileSync(upload, raw, { flag: "wx" });
      await page.setInputFiles("#measFile", upload);
      check(await page.locator("#results").evaluate(e => e.classList.contains("hidden")), `${name} upload withdraws the previous round`);
      check(!(await settle("#go", 120000)), `${name} file round executes`);
      const dir = path.join(work, `upload-${name}`); fs.mkdirSync(dir);
      fs.writeFileSync(path.join(dir, "round.zip"), await bytes("a[download$='.zip']"), { flag: "wx" });
      execFileSync("unzip", ["-q", "round.zip"], { cwd: dir });
      const measurements = fs.readFileSync(path.join(dir, "measurements.json"));
      const pattern = fs.readFileSync(path.join(dir, "pattern.json"));
      const readiness = JSON.parse(fs.readFileSync(path.join(dir, "readiness.json")));
      if (name === "fresh") original = { measurements, pattern };
      if (name === "stale") check(measurements.equals(original.measurements) && pattern.equals(original.pattern), "poisoned cache leaves actual saved measurements/pattern bytes unchanged");
      if (name === "measured") {
        ready = JSON.parse(measurements);
        check(readiness.status === "READY" && (await page.textContent("#resStatus")) === "CONVERGED", "synthetic independent tape control has a READY cache and converged flat round");
      }
      if (name === "modeled") {
        check(JSON.parse(measurements).fused.chest.primary_provenance === "MODEL_FIT", "model records remain MODEL_FIT in actual saved fold input");
        check(readiness.status === "NOT_READY" && (await page.textContent("#resStatus")) === "MEASUREMENTS_NOT_READY", "formerly READY cache cannot promote model records through the browser measurement gate");
      }
      const pending=page.waitForEvent("download");
      await page.click("#saveMuslin");
      const file=path.join(dir,"worksheet.html");
      await (await pending).saveAs(file);
      const sheet=await page.context().newPage();
      try {
        await sheet.goto(pathToFileURL(file).href);
        const basis=await sheet.locator('#bodyRecheck article').filter({has:sheet.locator('[aria-label="chest body readings in mm"]')}).innerText();
        const expected=name==="modeled"?"MODEL_FIT":name==="measured"?"MEASURED_TAPE":"CHART_PRIOR";
        check(basis.includes("Round basis · "+expected) && !basis.includes("test:") && !basis.includes("1111"),
          name+" worksheet names the original source without raw records or cached values");
      } finally {await sheet.close();}
      check(fs.readFileSync(upload).equals(raw), `${name} source upload remains unchanged`);
    }
    const invalid = structuredClone(source); invalid.records[0].sigma_mm = -1;
    await page.setInputFiles("#measFile", { name: "invalid.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(invalid)) });
    check(/sigma/.test(await settle("#go", 120000)), "valid cache cannot hide an invalid uploaded record");
    check(await page.locator("#results").evaluate(e => e.classList.contains("hidden")), "refused upload exposes no prior round downloads");
    if (evidenceReplay) await measurementEvidence(page, settle, work, path.resolve(evidenceReplay));
    if (bodyCheckReplay) await standaloneBodyCheck(page, settle, work, path.resolve(bodyCheckReplay));
    await page.check("input[name=program][value=zouave_trousers]");
    await page.check("input[name=bodyMode][value=tape]");
    await page.waitForFunction(() => document.querySelectorAll("#tapeRows input").length > 0, null, { timeout: 30000 });
    await settle("#go", 120000);
    check((await page.textContent("#resStatus")) === "MEASUREMENTS_NOT_READY", "an empty tape form is NOT_READY");
    await page.check("input[name=bodyMode][value=chart]");
    await page.fill("#stature", "9");
    check(/enter centimetres/.test(await settle("#go", 120000)), "a 9 cm stature is refused");
    await page.fill("#stature", "92");
    if (model) {
      await page.setInputFiles("#bodyFile", model);
      await page.waitForFunction(() => /Body model loaded/.test(document.getElementById("status").textContent), null, { timeout: 120000 });
      for (const program of ["zouave_bolero", "zouave_trousers"]) {
        await page.check(`input[name=program][value=${program}]`);
        await settle("#go", 120000);
        const dir = path.join(work, program);
        fs.mkdirSync(dir);
        fs.writeFileSync(path.join(dir, "round.zip"), await bytes("a[download$='.zip']"));
        execFileSync("unzip", ["-q", "round.zip"], { cwd: dir });
        if (timingRuns) { await timedFolds(dir, program); continue; }
        const t0 = Date.now();
        const err = await settle("#foldGo", 900000);
        const s = ((Date.now() - t0) / 1000).toFixed(1);
        check(!err && /no gating flag/.test(await page.textContent("#foldSummary")), `${program} folds up in the page (${s} s), settled, no gating flag`);
        if (err) continue;
        const viewer = await bytes("a[download='fold_viewer.html']");
        const viewerFile = path.join(dir, "browser_fold_viewer.html");
        fs.writeFileSync(viewerFile, viewer, { flag: "wx" });
        const report = JSON.parse(await bytes("a[download='sim_report.json']"));
        const defaults = JSON.parse(await bytes("a[download='fold-settings.json']"));
        check(defaults.self_contact_mm === 2 && defaults.two_start === false && defaults.arm_abduction_deg === 35
          && defaults.legs === "standing" && defaults.leg_fraction === 1 && !("max_settle_steps" in defaults)
          && report.numerical.settling?.max_steps === 256 && report.numerical.settling.stop_reason === "quiet_window"
          && report.numerical.settling.steps >= 3 && report.numerical.settling.friction_smoothing_speed_m_s === 1e-3 / 8,
          `${program} default fold includes its settings and rests at the finer friction setting (${report.numerical.settling?.steps} more steps)`);
        const summary = await page.textContent("#foldSummary");
        check(report.numerical.settled === true && summary.includes(`settled (${report.numerical.consecutive_quiet_steps} quiet steps`)
          && summary.includes("1.500 / 1.5 mm") && summary.includes("2 mm offset, audit passed")
          && summary.includes("legacy_uncertain") && summary.includes("tightness warnings are advisory"),
          `${program} shows the numerical window, contact result and unqualified material and tightness limits`);
        check(report.body?.provenance === "MODEL_FIT" && Object.keys(report.body.readings_mm).length === 21,
          `${program} retains all body predictions as MODEL_FIT`);
        check(report.body.model_sha256 === sha(fs.readFileSync(model))
          && report.measurements_sha256 === sha(fs.readFileSync(path.join(dir, "measurements.json"))),
          `${program} diagnostics identify the exact model and saved measurements`);
        const tape = Object.entries(report.body.fit.tape);
        check(tape.length > 0 && tape.every(([name, r]) => r.residual_mm === r.body_mm - r.target_mm
          && r.body_mm === report.body.readings_mm[name]),
          `${program} retains every signed unrounded body-target residual`);
        check((await page.locator("#foldSummary table tr").count()) === tape.length + 1
          && /MODEL_FIT/.test(await page.textContent("#foldSummary")), `${program} shows the actual body residual rows`);
        check((await page.textContent("#resStatus")) === "CONVERGED", `${program} fold diagnostics preserve the separate round verdict`);
        await offlineViewer(browser, viewerFile);
        const nativeRun = spawnSync(ftx, ["drape", "pattern.json", "--measurements", "measurements.json", "--fit", "fit_spec.json",
          "--self-contact-mm", "2", "--model", model, "--out", "native"], { cwd: dir, stdio: ["ignore", "pipe", "inherit"] });
        if (nativeRun.error) throw nativeRun.error;
        if (![0, 2].includes(nativeRun.status)) throw Error(`native drape exited ${nativeRun.status}: ${nativeRun.stdout}`);
        // Exit 2 still publishes a report. Preserve the zero-gating expectation while comparing it.
        check(nativeRun.status === 0, `${program} native drape has no gating flags`);
        const native = fs.readFileSync(path.join(dir, "native/fold_viewer.html"));
        const nativeReport = JSON.parse(fs.readFileSync(path.join(dir, "native/sim_report.json")));
        const nativeBody = nativeReport.body;
        // The OBJ is in the pose frame, not grounded. The displayed surface stores f32 metres.
        let floor = Infinity;
        for (const line of fs.readFileSync(path.join(dir,"native/body.obj"),"utf8").split("\n")) {
          if (line.startsWith("v ")) floor = Math.min(floor, Math.fround(Number(line.split(/\s+/)[3])) * 1000);
        }
        const heights = Object.entries(nativeReport.hem_heights_mm);
        check(heights.length > 0 && heights.every(([id,z]) => report.hem_heights_mm[id] === z &&
          summary.includes("Mean hem height above standing base · "+id+" · "+(z-floor).toFixed(1)+" mm")),
          program+" standing hem heights agree with the independent native mesh and report");
        check(Array.isArray(report.gating) && JSON.stringify(report.gating) === JSON.stringify(nativeReport.gating)
          && JSON.stringify(report.flags) === JSON.stringify(nativeReport.flags), `${program} browser/native gating and advisory flags agree`);
        check(tape.every(([name, r]) => r.target_mm === nativeBody.fit.tape[name].target_mm
          && Math.round(r.body_mm * 10) / 10 === nativeBody.fit.tape[name].body_mm),
          `${program} fitted targets/readings agree with native at its documented 0.1mm report rounding`);
        check(sha(viewer) === sha(native), `${program} fold-up equals ftx drape's, byte for byte (${sha(native).slice(0, 12)})`);
        const originalStyle = await page.inputValue("#style");
        if (program === "zouave_bolero") {
          const firstReport = await bytes("a[download='sim_report.json']");
          const firstSrc = await page.getAttribute("#foldView", "src");
          const fold = page.frameLocator("#foldView");
          await fold.locator("#frame").press("End");
          await fold.locator("#edgeChoice").selectOption({label:"sleeve.L / hem"});
          await fold.locator("#moveTo").click();
          check(await page.inputValue("#alterOperation") === "move" &&
            await page.inputValue("#alterPiece") === "sleeve" && await page.inputValue("#alterVertex") === "hem_f" &&
            await page.inputValue("#alterDx") === "0" && await page.inputValue("#alterDy") === "0" &&
            await page.getAttribute("#foldView","src") === firstSrc,
            "left cuff hands its source vertex to the editor without changing the checked cut");
          await page.click("#quietCheck summary");
          await page.waitForSelector("#tightenFold:enabled", { timeout: 120000 });
          check(!await settle("#tightenFold", 900000), "tighter fold completes");
          const tighter = JSON.parse(await bytes("a[download='tighter-sim_report.json']"));
          const settings = JSON.parse(await bytes("a[download='tighter-fold-settings.json']"));
          const tolerance = report.numerical.newton_correction_speed_tolerance_m_s / 10;
          check(settings.newton_tol_m_s === tolerance && tighter.numerical.newton_correction_speed_tolerance_m_s === tolerance
            && tighter.measurements_sha256 === report.measurements_sha256 && tighter.body.model_sha256 === report.body.model_sha256,
            "tighter rerun preserves the wearer and records the requested tolerance");
          execFileSync(ftx, ["drape", "pattern.json", "--measurements", "measurements.json", "--fit", "fit_spec.json",
            "--self-contact-mm", "2", "--model", model, "--newton-tol-m-s", String(tolerance), "--out", "tighter"], { cwd: dir });
          check((await bytes("a[download='tighter-fold_viewer.html']")).equals(fs.readFileSync(path.join(dir,"tighter/fold_viewer.html")))
            && firstReport.equals(await bytes("a[download='sim_report.json']")) && viewer.equals(await bytes("a[download='fold_viewer.html']"))
            && firstSrc === await page.getAttribute("#foldView", "src"), "tighter viewer matches native and retains the original fold");
          // Independent native OBJ vertices, rounded to the replay's single-precision metres.
          const points = name => fs.readFileSync(path.join(dir, name, "garment.obj"), "utf8").split("\n")
            .filter(s => s.startsWith("v ")).map(s => s.split(/\s+/).slice(1, 4).map(Math.fround));
          const a = points("native"), b = points("tighter");
          const mm = a.map((v, i) => Math.hypot(...v.map((x, j) => 1000 * (x - b[i][j]))));
          const rms = Math.sqrt(mm.reduce((sum, x) => sum + x*x, 0) / mm.length);
          const result = await page.textContent("#quietStatus");
          check(a.length === b.length && result.includes(`maximum ${Math.max(...mm).toPrecision(4)} mm · RMS ${rms.toPrecision(4)} mm`),
            "final cloth comparison agrees with both independent native meshes");
          const level = (1000 * b[mm.indexOf(Math.max(...mm))][2] - floor).toFixed(1);
          const slice = page.frameLocator("#quietView");
          check(await page.getAttribute("#quietView", "src") === null, "the second 3D view loads only on demand");
          await page.click("#quietPair summary");
          await slice.locator("#comparison").waitFor({timeout:60000});
          check(await slice.locator("#level").inputValue() === level && await slice.locator("#savePair").isEnabled(),
            "the paired section opens at the height of the most displaced vertex in the tighter native mesh");
          await slice.locator("#showReference").check();
          check(/Reference/.test(await slice.locator("#phase").textContent()), "the original can be inspected at the same plane");
          await page.click("#quietPair summary");
          await page.waitForFunction(() => !document.getElementById("quietView").hasAttribute("src"));
          check(await page.getAttribute("#foldView","src") === firstSrc, "closing the section keeps the original viewer");
          const quietRows = await page.locator("#quietNumbers tr").evaluateAll(rows =>
            Object.fromEntries(rows.map(row => [row.cells[0].textContent, [...row.cells].slice(1).map(c => c.textContent)])));
          const fmt = x => String(Number(x.toPrecision(5)));
          check([report, tighter].every((r, i) => {
            const n = r.numerical, samples = n.drape.samples, final = samples.at(-1).solve;
            return quietRows["Force residual (N)"][i] === fmt(final.residual)
              && quietRows["Last correction / time (mm/s)"][i] === fmt(1000 * final.last_step / n.time_step_s)
              && quietRows["Peak speeds, oldest first (mm/s)"][i] === samples.slice(-n.required_quiet_steps).map(s => fmt(s.max_speed_m_s * 1000)).join(" → ")
              && Object.entries(r.hem_rise_mm).every(([id, rise]) => quietRows["Hem rise from wrap (mm) · " + id][i] === String(rise));
          }), "both gravity windows, force residuals, corrections and hem rises match the reports");
          await page.click("#quietCheck summary");
          const foldSheet=async (label,second)=>{
            const waiting=page.waitForEvent("download");
            await page.click("#saveMuslin");
            const file=path.join(dir,label+".html");
            await (await waiting).saveAs(file);
            const sheet=await page.context().newPage();
            try {
              await sheet.setViewportSize({width:390,height:844});
              await sheet.goto(pathToFileURL(file).href);
              check(await sheet.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),
                label+" fits a phone without horizontal scrolling");
              const summary=await sheet.locator("#predictedFold").innerText();
              check(summary.includes("MODEL_FIT minus supplied target (mm)") && tape.every(([name,r])=>{
                const measure=name.replace(/_/g," ").replace(/^./,c=>c.toUpperCase());
                return summary.includes(measure+" "+(r.residual_mm>0?"+":"")+r.residual_mm.toFixed(1));
              }), label+" retains model residuals against the supplied targets");
              const fields=sheet.locator("#hemReadings textarea");
              check(await fields.count()===heights.length*(second?2:1), label+" retains only matching hem targets");
              if(second){
                const edge=sheet.locator("#hemReadings section").first();
                const id=(await edge.locator("h2").innerText()).split(" · ")[1];
                const a=fields.nth(0),b=fields.nth(1),change=edge.locator(".change");
                check(Number(await a.getAttribute("data-mm"))===report.hem_heights_mm[id]-floor &&
                  Number(await b.getAttribute("data-mm"))===second.hem_heights_mm[id]-floor,
                  "both predictions use the same standing reference");
                await a.fill("100\n104");await b.fill("111");
                check((await change.innerText()).includes("+9 mm") && (await edge.locator(".response").innerText()).includes(
                  String(Number((9-(second.hem_heights_mm[id]-report.hem_heights_mm[id])).toFixed(1)))+" mm"),
                  "repeated observed hem change is compared with the prediction");
                await b.fill("-1");
                check(await b.getAttribute("aria-invalid")==="true" && (await change.innerText()).includes("unavailable"),
                  "invalid height withdraws the comparison");
                await b.fill("0");
                const saving=sheet.waitForEvent("download");await sheet.click("#saveCopy");
                const copy=path.join(dir,"hem-copy.html");await (await saving).saveAs(copy);
                await sheet.goto(pathToFileURL(copy).href);
                check(await a.inputValue()==="100\n104" && await b.inputValue()==="0" &&
                  (await change.innerText()).includes("-102 mm"), "saved worksheet retains a zero reading at the base");
              }
              return await sheet.locator("#predictedFold article").allTextContents();
            } finally {await sheet.close();}
          };
          await page.click("#keepFlat");
          await page.click("#keepCut");
          check(await page.isVisible("#cutReference"), "the reference stays local while the cut is edited");
          await page.locator("#twoStart").check();
          check(await page.isHidden("#quietCheck") && await page.locator("#quietFiles a").count() === 0
            && await page.getAttribute("#quietView","src") === null,
            "editing the sewing policy withdraws the tighter comparison and files");
          check((await page.textContent("#foldSummary")) === "" && (await page.locator("#foldSummary a").count()) === 0,
            "two-path policy edits withdraw the prior single-path evidence");
          const pairErr = await settle("#foldGo", 900000);
          check(!pairErr, "browser two-path sensitivity completes");
          if (!pairErr) {
            const pairedReportBytes = await bytes("a[download='sim_report.json']");
            const pairedReport = JSON.parse(pairedReportBytes);
            check(pairedReport.two_start?.schema === "ftx-two-start/1"
              && pairedReport.two_start.sampled_paths === 2
              && pairedReport.two_start.primary.sew_steps === 12
              && pairedReport.two_start.alternate.sew_steps === 18,
              "browser two-path report retains the shared 12-vs-18 policy");
            const pairedViewer = await bytes("a[download='fold_viewer.html']");
            fs.writeFileSync(path.join(dir, "browser_paired_sim_report.json"), pairedReportBytes, {flag:"wx"});
            fs.writeFileSync(path.join(dir, "browser_paired_fold_viewer.html"), pairedViewer, {flag:"wx"});
            const pairedNative = spawnSync(ftx, ["drape", "pattern.json", "--measurements", "measurements.json", "--fit", "fit_spec.json",
              "--self-contact-mm", "2", "--two-start-sew", "18", "--model", model, "--out", "native-paired"],
              { cwd: dir, stdio: ["ignore", "pipe", "inherit"] });
            if (pairedNative.error) throw pairedNative.error;
            if (![0, 2].includes(pairedNative.status)) throw Error(`native paired drape exited ${pairedNative.status}: ${pairedNative.stdout}`);
            check(pairedNative.status === 0, "native two-path drape has no gating flags");
            const nativePairedReport = JSON.parse(fs.readFileSync(path.join(dir, "native-paired/sim_report.json")));
            check(Array.isArray(pairedReport.gating) && JSON.stringify(pairedReport.gating) === JSON.stringify(nativePairedReport.gating)
              && JSON.stringify(pairedReport.flags) === JSON.stringify(nativePairedReport.flags), "browser/native two-path gating and advisory flags agree");
            check(sha(pairedViewer) === sha(fs.readFileSync(path.join(dir, "native-paired/fold_viewer.html"))),
              "browser two-path fold equals native paired drape byte for byte");
            check(/Two sewing paths:/.test(await page.textContent("#foldSummary")),
              "browser reports paired-path status beside ordinary drape gates");
            check((await page.textContent("#cutComparison")).includes("fold settings")
              && !await page.locator("#cutComparison table").count(), "a different sewing policy blocks cut comparison");
          }
          await page.locator("#twoStart").uncheck();
          await page.click("#styleSection summary");
          await page.fill("#style", JSON.stringify({ ...JSON.parse(originalStyle), sleeve_extra: 65 }));
          check(!await settle("#go", 120000) && !await settle("#foldGo", 900000), "longer sleeve produces a second real drape");
          check(await page.isVisible("#foldReference"),"a matching numeric reference can be folded again for 3D comparison");
          const longer = JSON.parse(await bytes("a[download='sim_report.json']"));
          await page.locator("#cutComparison").screenshot({ path: path.join(dir, "cut-comparison.png") });
          const rows = await page.locator("#cutComparison tr").evaluateAll(trs => trs.map(tr => Array.from(tr.cells, c => c.textContent)));
          const row = label => rows.find(cells => cells[0].startsWith(label)) || [];
          check(row("Finished · Sleeve length").join("|").endsWith("|335 IN_BAND|385 HIGH (30 mm above limit)|+50")
            && row("Flat check")[2] === "NOT_CONVERGED" && row("Measurements")[2] === "READY_REFERENCE",
            "flat sleeve failure stays separate from reference measurement status");
          // This sleeve's skin gap stopped at 0.84 mm, a gating flag, until the settling tail freed it (ftx-jn89).
          const balance = Number((longer.hem_balance_mm - report.hem_balance_mm).toFixed(3));
          check(longer.numerical.settled && row("Drape gates")[2] === (longer.gating.join(" · ") || "none")
            && longer.numerical.drape.thickness === 0.0015 && row("Body offset")[2] === "1.500 / 1.5 mm"
            && row("Front − back")[3] === (balance > 0 ? "+" : "") + balance, "longer sleeve shows its own gates, a complete offset and the signed hem change");
          const predictions=await foldSheet("muslin-pair",longer);
          check(predictions.length===2 && [report,longer].every((run,i)=>
            predictions[i].includes("Drape gates · "+(run.gating.join(" · ")||"none")) &&
            predictions[i].includes("Material basis · "+run.material.basis) &&
            predictions[i].includes("Sewing paths · one · sensitivity unchecked") &&
            Object.entries(run.hem_rise_mm).every(([name,mm])=>predictions[i].includes("Hem rise · "+name+" · "+mm+" mm"))),
            "the printed cuts retain their own simulation gates and individual hem predictions");
          await page.locator("#selfContact").uncheck();
          const retired=await foldSheet("muslin-after-edit");
          check(retired[0]===predictions[0] && retired[1]?.includes("No matching fold held.") && !retired[1].includes("Hem rise"),
            "a policy edit withdraws the current fold from the worksheet while preserving its reference");
          await page.click("#forgetFlat");
          check(!await page.textContent("#cutComparison") && !await page.isVisible("#keepCut"),
            "edits withdraw the cut comparison immediately");
          await page.click("#forgetCut");
          check(!await page.isVisible("#cutReference"), "reference can be forgotten without rerunning a fold");
        } else await page.locator("#selfContact").uncheck();
        check((await page.textContent("#foldSummary")) === "" && (await page.locator("#foldSummary a").count()) === 0,
          `${program} edits withdraw residuals and downloads`);
        await page.locator("#selfContact").check();
        if (program === "zouave_bolero") {
          await page.fill("#style", originalStyle);
        }
      }
    }
    if (acceptedFit) {
      const assert = require("node:assert/strict"), raw = fs.readFileSync(acceptedFit);
      const input = fs.readFileSync(acceptedMeasurements), saved = JSON.parse(raw);
      await page.check("input[name=program][value=zouave_bolero]");
      await page.check("input[name=bodyMode][value=file]");
      await page.setInputFiles("#measFile", acceptedMeasurements);
      assert.equal(await settle("#go", 120000), "");
      const status = await page.textContent("#resStatus"), dir = path.join(work, "accepted-fit");
      fs.mkdirSync(dir);
      fs.writeFileSync(path.join(dir, "round.zip"), await bytes("a[download$='.zip']"), {flag:"wx"});
      execFileSync("unzip", ["-q", "round.zip"], {cwd:dir});
      await page.locator("#bodyFitFile").evaluate(e => { for (let p=e.parentElement; p; p=p.parentElement) if (p.tagName==="DETAILS") p.open=true; });
      await page.setInputFiles("#bodyFitFile", acceptedFit);
      await page.waitForFunction(() => /Fit report read/.test(document.getElementById("status").textContent));
      assert.equal(await page.locator("#foldGo").isDisabled(),true);
      await page.check("#bodyFitConsent");await page.fill("#bodyArmDeg","50");
      assert.equal(await settle("#foldGo",900000),"");
      const report = JSON.parse(await bytes("a[download='sim_report.json']"));
      assert.deepEqual(report.body.source_fit,saved);
      assert.deepEqual(report.body.phenotype,saved.solution.anny_parameters.phenotype);
      assert.equal(report.body.shape_source.refitted,false);
      assert.equal(report.body.shape_source.image_poses_reused,false);
      assert.equal(report.body.shape_source.report_sha256,sha(raw));
      assert.ok((await bytes("a[download='body_fit.json']")).equals(raw));
      assert.equal(await page.textContent("#resStatus"),status);
      assert.match(await page.textContent("#foldSummary"),/without refitting/);
      const viewer = await bytes("a[download='fold_viewer.html']");
      fs.writeFileSync(path.join(dir,"body_fit.json"),raw,{flag:"wx"});
      const nativeRun = spawnSync(ftx,["drape","pattern.json","--measurements","measurements.json","--fit","fit_spec.json",
        "--body-fit","body_fit.json","--arm-deg","50","--self-contact-mm","2","--model",model,"--out","native"],
        {cwd:dir,stdio:["ignore","pipe","inherit"]});
      assert.ok([0,2].includes(nativeRun.status),String(nativeRun.stdout)); // retain any ordinary drape gating flags
      const native = JSON.parse(fs.readFileSync(path.join(dir,"native/sim_report.json")));
      delete native.pattern;delete native.wall_s;
      assert.equal(report.tightness_qualified,false);
      assert.equal(report.collider_tightness_qualified,false);
      assert.deepEqual(report.qualification_basis,native.qualification_basis);
      const nativeTight = new Set(native.tightness_gating || []);
      const expectedNative = {...native,gating:(native.gating || []).filter(g => !nativeTight.has(g))};
      const comparableReport = {...report}; delete comparableReport.tightness_qualified; delete comparableReport.collider_tightness_qualified;
      assert.deepEqual(comparableReport,expectedNative);
      if (nativeTight.size === 0) assert.ok(viewer.equals(fs.readFileSync(path.join(dir,"native/fold_viewer.html"))));
      check(true,"accepted fit: complete native/browser report and viewer equality, exact original report bytes, no refit or readiness promotion");
      const material = await page.context().newPage(); material.on("pageerror", e => errors.push(String(e)));
      const materialBytes = async name => {
        const event = material.waitForEvent("download"); await material.click(`#outputs a[download='${name}']`);
        const file = await event; assert.equal(await file.failure(), null); return fs.readFileSync(await file.path());
      };
      await material.goto(`http://localhost:${port}/materials.html?blank=1`);
      await material.waitForFunction(() => document.getElementById("status").textContent.startsWith("Ready."));
      const matFolds = material.locator("details.wb-fold:not([open]) > summary");
      while (await matFolds.count()) await matFolds.first().click();
      await material.setInputFiles("#patternFile",path.join(dir,"pattern.json"));
      await material.waitForFunction(() => !document.getElementById("bind").disabled);
      await material.click("#bind"); await material.waitForFunction(() => document.getElementById("status").textContent.startsWith("bind complete"));
      const boundPattern = await materialBytes("pattern.json");
      fs.writeFileSync(path.join(dir,"bound-pattern.json"),boundPattern,{flag:"wx"});
      await material.setInputFiles("#measurements",path.join(dir,"measurements.json"));
      await material.setInputFiles("#fit",path.join(dir,"fit_spec.json"));
      await material.setInputFiles("#body",model);
      await material.locator("details:has(> label > #bodyFitFile) > summary").click();
      await material.setInputFiles("#bodyFitFile",acceptedFit);
      assert.equal(await material.isEnabled("#fold"),false);
      await material.check("#bodyFitConsent"); await material.fill("#bodyArmDeg","50");
      await material.click("#fold"); await material.waitForFunction(() => /^fold (complete|refused)/.test(document.getElementById("status").textContent),null,{timeout:900000});
      assert.equal(await material.isVisible("#error"),false,await material.textContent("#error"));
      const materialReport = JSON.parse(await materialBytes("sim_report.json"));
      assert.deepEqual(materialReport.body,report.body);
      const embedded = material.frameLocator("#viewer");
      await embedded.locator('body[data-ready="1"]').waitFor();
      assert.equal(await material.locator("#viewer").evaluate(el => el.contentDocument),null);
      await embedded.locator("#section summary").click();
      await embedded.locator("#scan").click();
      const gapFile = material.waitForEvent("download");
      await embedded.locator("#saveHeights").click();
      const gaps = await gapFile;
      assert.equal(gaps.suggestedFilename(),"simulated-centreline-gaps.csv");
      assert.equal(await gaps.failure(),null);
      check(true,"material viewer exports local gaps while isolated from the parent document");
      assert.ok((await materialBytes("body_fit.json")).equals(raw));
      const materialNative = spawnSync(ftx,["drape","bound-pattern.json","--measurements","measurements.json","--fit","fit_spec.json",
        "--body-fit","body_fit.json","--arm-deg","50","--self-contact-mm","2","--model",model,"--out","material-native"],
        {cwd:dir,stdio:["ignore","pipe","inherit"]});
      assert.ok([0,2].includes(materialNative.status),String(materialNative.stdout));
      const expectedMaterial = JSON.parse(fs.readFileSync(path.join(dir,"material-native/sim_report.json")));
      delete expectedMaterial.pattern; delete expectedMaterial.wall_s;
      assert.equal(materialReport.tightness_qualified,false);
      assert.equal(materialReport.collider_tightness_qualified,false);
      assert.deepEqual(materialReport.qualification_basis,expectedMaterial.qualification_basis);
      const matTight = new Set(expectedMaterial.tightness_gating || []);
      const expectedMatReport = {...expectedMaterial,gating:(expectedMaterial.gating || []).filter(g => !matTight.has(g))};
      const comparableMat = {...materialReport}; delete comparableMat.tightness_qualified; delete comparableMat.collider_tightness_qualified;
      assert.deepEqual(comparableMat,expectedMatReport);
      if (matTight.size === 0) assert.ok((await materialBytes("fold_viewer.html")).equals(fs.readFileSync(path.join(dir,"material-native/fold_viewer.html"))));
      await material.setInputFiles("#bodyFitFile",{name:"rejected.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify({...saved,status:"REJECTED"}))});
      assert.equal(await material.locator("#outputs a[download='sim_report.json']").count(),0);
      assert.equal(await material.isEnabled("#fold"),false); await material.check("#bodyFitConsent");
      await material.click("#fold"); await material.waitForFunction(() => document.getElementById("status").textContent.startsWith("fold refused"),null,{timeout:120000});
      assert.match(await material.textContent("#error"),/accepted Anny shape/);
      assert.equal(await material.locator("#outputs a[download='sim_report.json']").count(),0);
      await material.close();
      check(true,"material preview: exact accepted shape and complete native report/viewer equality; refused replacement cannot tape-refit");
      const popup = page.waitForEvent("popup"); await page.click("#chooseMaterials");
      const received = await popup; received.on("pageerror",e=>errors.push(String(e)));
      await received.waitForFunction(() => document.getElementById("roundImportText").textContent.startsWith("Received pattern.json") &&
        !document.getElementById("bind").disabled,null,{timeout:120000});
      const receivedBytes = async (name,selector="#outputs") => {
        const event=received.waitForEvent("download");await received.click(`${selector} a[download='${name}']`);
        const file=await event;assert.equal(await file.failure(),null);return fs.readFileSync(await file.path());
      };
      await received.click('#roundImportNote a[href="#bodySources"]');
      assert.ok((await receivedBytes("body_fit.json","#receivedBodyFiles")).equals(raw));
      assert.equal(await received.inputValue("#bodyArmDeg"),"50");
      assert.equal(await received.isChecked("#bodyFitConsent"),false);
      assert.equal(await received.locator("#outputs a").count(),0,'No consumer ran on arrival');
      await received.click("#bind");await received.waitForFunction(() => document.getElementById("status").textContent.startsWith("bind complete"));
      assert.ok((await receivedBytes("pattern.json")).equals(boundPattern));
      assert.equal(await received.isEnabled("#fold"),false);
      await received.locator("details:has(> label > #bodyFitFile) > summary").click();
      await received.check("#bodyFitConsent");await received.click("#fold");
      await received.waitForFunction(() => /^fold (complete|refused)/.test(document.getElementById("status").textContent),null,{timeout:900000});
      assert.equal(await received.isVisible("#error"),false,await received.textContent("#error"));
      assert.deepEqual(JSON.parse(await receivedBytes("sim_report.json")),materialReport);
      assert.ok((await receivedBytes("body_fit.json")).equals(raw));
      // Exercise the selected report/pose through the existing native study authorities.
      const original=JSON.parse(fs.readFileSync(path.join(dir,"pattern.json"))),piece=original.pieces[0];
      const unchanged={key:"same-geometry",operations:[{op:"move",piece:piece.id,vertex:Object.keys(piece.vertices)[0],dx_mm:0,dy_mm:0}]};
      const fitText=fs.readFileSync(path.join(dir,"fit_spec.json"),"utf8");
      const studyText='{"schema":"ftx-design-study/1","designs":['+JSON.stringify(unchanged)+
        '],"variants":[{"key":"original","changes":{"schema":"ftx-material-bindings/1"}}],"design_fit":{"fit_spec":'+fitText+'}}';
      const bodyText='{"schema":"ftx-scenario-body/1","measurements":'+fs.readFileSync(path.join(dir,"measurements.json"),"utf8")+
        ',"accepted_body_fit":'+raw.toString("utf8")+',"arm_abduction_deg":50}';
      fs.writeFileSync(path.join(dir,"selected-study.json"),studyText,{flag:"wx"});
      fs.writeFileSync(path.join(dir,"selected-body.json"),bodyText,{flag:"wx"});
      await received.setInputFiles("#studyRequest",path.join(dir,"selected-study.json"));
      await received.selectOption("#studyBodySource","accepted");await received.check("#studyOnBody");
      const scenario={schema:"ftx-drape-scenario/1",options:{spacing:100,sew_steps:3,drape_steps:3,step:0.001},
        fit_spec:{},max_mesh_points:4096,max_vertex_frames:1000000};
      for(const mode of ["manufacturing","single","matrix"]) {
        const op=mode==="manufacturing"?"study":"scenario",args=["--json","materials",
          mode==="manufacturing"?"study-on-body":"scenario-study","pattern.json","selected-study.json"];
        if(op==="scenario") {
          const request=mode==="single"?scenario:{schema:"ftx-drape-scenario-matrix/1",max_evaluations:4,
            cases:[{key:"first",scenario},{key:"second",scenario}]};
          const name=`selected-${mode}.json`;fs.writeFileSync(path.join(dir,name),JSON.stringify(request),{flag:"wx"});
          await received.setInputFiles("#scenarioRequest",path.join(dir,name));args.push(name);
        }
        args.push("selected-body.json",model);
        await received.click(`#${op}`);await received.waitForFunction(op=>new RegExp(`^${op} (complete|refused)`).test(
          document.getElementById("status").textContent),op,{timeout:900000});
        assert.equal(await received.isVisible("#error"),false,await received.textContent("#error"));
        // Manufacturing and scenario sections each retain their own exact body-input download.
        const bodyLinks=received.locator("#outputs a[download='body-input.json']");
        const event=received.waitForEvent("download");await bodyLinks.last().click();const downloaded=await event;
        assert.equal(await downloaded.failure(),null);assert.equal(fs.readFileSync(await downloaded.path(),"utf8"),bodyText);
        const reportName=mode==="manufacturing"?"design-study.json":mode==="single"?"design-scenario-study.json":"design-scenario-matrix-study.json";
        const actual=JSON.parse(await receivedBytes(reportName));
        const replay=spawnSync(ftx,args,{cwd:dir,encoding:"utf8",stdio:["ignore","pipe","inherit"]});
        assert.equal(replay.status,0,replay.stdout);const expected=JSON.parse(replay.stdout);
        assert.deepEqual(actual,expected.result||expected);
        if(op==="scenario") for(const row of actual.cases||[{scenario:actual.scenario}]) {
          assert.equal(row.scenario.body_fit.shape_source.refitted,false);
          assert.equal(row.scenario.body_fit.shape_source.image_poses_reused,false);
          assert.deepEqual(row.scenario.body_fit.source_fit,saved);
        }
      }
      check(true,"accepted study source: exact imported report, measurements and ordinary pose replay identically through native manufacturing, single and named scenarios");
      await received.click("#clearRoundImport");
      assert.equal(await received.locator("#receivedBodyFiles a").count(),0);
      assert.equal(await received.locator("#outputs a").count(),0);assert.equal(await received.isEnabled("#fold"),false);
      await received.close();
      check(true,"pattern-to-material body handoff: exact accepted source, same bound pattern and full manual/native drape result after explicit association");
      const rejected = {...saved,status:"REJECTED"};
      await page.setInputFiles("#bodyFitFile",{name:"rejected.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(rejected))});
      await page.waitForFunction(() => /Fit report read/.test(document.getElementById("status").textContent));
      assert.equal(await page.locator("#foldSummary a").count(),0);
      assert.equal(await page.locator("#foldGo").isDisabled(),true);await page.check("#bodyFitConsent");
      assert.match(await settle("#foldGo",120000),/accepted Anny shape/);
      assert.equal(await page.locator("#foldSummary a").count(),0);
      assert.ok(fs.readFileSync(acceptedFit).equals(raw));assert.ok(fs.readFileSync(acceptedMeasurements).equals(input));
      check(true,"rejected replacement refuses without stale downloads or tape fallback; source inputs unchanged");
    }
    check(errors.length === 0, `no console errors${errors.length ? ": " + errors.slice(0, 3).join(" | ") : ""}`);
    check(requests.every(r => r.method === "GET" && r.url.startsWith(`http://localhost:${port}/`)), "actual browser rounds make only local GET requests, with no upload or external request");
  } finally {
    await browser.close();
    srv.kill();
    console.log(`work files in ${work}`);
  }
  process.exit(failed ? 1 : 0);
})().catch((e) => { console.error("FAILED", e); process.exit(1); });
