// Actual Chromium + compiled WASM, compared with the real native materials executable.
// No model asset is bundled: successful body fitting/drape requires the separate existing model lane.
// tools/build_web.sh && cargo build -p ftx-cli
// NODE_PATH=$(npm root -g) node tools/check_materials_web.cjs --native target/debug/ftx-materials
// Optional CHROMIUM_EXECUTABLE chooses an already installed Chromium binary.
// --strip-proof DIR runs only strip browser checks against retained native reports (manifest.json).
// --outfit-proof checks public-prior drafted garment composition with synthetic materials, without a model.
// --compression-proof checks history controls, heat/work answers and final binding. Add --native FILE
// to compare the complete stack and thermal reports for the same request bytes.
// --purchasing-proof checks bounded roll orders, exact finite-stock prices and residual adoption.
// --area-proof DIR checks six-parameter area fitting against native-input.json/native-report.json.
// --swatch-area-proof DIR checks joint swatch identification against retained native consent reports.
// --adaptive-proof DIR checks guarded Pareto studies on the real page against retained native reports.
// --sewing-selection-proof DIR checks native captured fixed-route requests through direct recipe selection.
// --mixed-cutting-proof DIR checks complete and process-refused native mixed cutting jobs on the real page.
// --guided-study-proof checks shortlist authoring, actual native/WASM studies and generated-request replay.
// --guided-manufacturing-proof DIR uses the small synthetic inputs emitted by the focused guided WASM test.
// --guided-scenario-proof DIR uses the synthetic sewing-only body inputs emitted by the guided scenario test.
// --instance-temperature-proof DIR replays authored dry initial conditions against the native runtime.
// --paired-water-proof DIR replays the existing paired-qualification native capture and guided cases.
const { chromium } = require(process.env.FTX_PLAYWRIGHT_MODULE || 'playwright');
const assert = require('node:assert/strict');
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { createHash } = require('node:crypto');
const root = path.resolve(__dirname, '..');
const webIndex = process.argv.indexOf('--web-dir');
if (webIndex >= 0 && !process.argv[webIndex + 1]) throw Error('--web-dir requires a staged site directory');
const web = webIndex < 0 ? path.join(root, 'web') : path.resolve(process.argv[webIndex + 1]);
const index = process.argv.indexOf('--native');
const native = path.resolve(index < 0 ? path.join(root, 'target/debug/ftx-materials') : process.argv[index + 1]);
const stripIndex = process.argv.indexOf('--strip-proof');
if (stripIndex >= 0 && !process.argv[stripIndex + 1]) throw Error('--strip-proof requires a native report directory');
const stripProof = stripIndex < 0 ? null : path.resolve(process.argv[stripIndex + 1]);
const outfitProof = process.argv.includes('--outfit-proof');
const compressionProof = process.argv.includes('--compression-proof');
const purchasingProof = process.argv.includes('--purchasing-proof');
const guidedStudyProof = process.argv.includes('--guided-study-proof');
const guidedManufacturingIndex = process.argv.indexOf('--guided-manufacturing-proof');
if (guidedManufacturingIndex >= 0 && !process.argv[guidedManufacturingIndex + 1]) throw Error('--guided-manufacturing-proof requires the synthetic replay input directory');
const guidedManufacturingProof = guidedManufacturingIndex < 0 ? null : path.resolve(process.argv[guidedManufacturingIndex + 1]);
const guidedScenarioIndex = process.argv.indexOf('--guided-scenario-proof');
if (guidedScenarioIndex >= 0 && !process.argv[guidedScenarioIndex + 1]) throw Error('--guided-scenario-proof requires the synthetic replay input directory');
const guidedScenarioProof = guidedScenarioIndex < 0 ? null : path.resolve(process.argv[guidedScenarioIndex + 1]);
const instanceTemperatureIndex = process.argv.indexOf('--instance-temperature-proof');
if (instanceTemperatureIndex >= 0 && !process.argv[instanceTemperatureIndex + 1]) throw Error('--instance-temperature-proof requires the synthetic replay input directory');
const instanceTemperatureProof = instanceTemperatureIndex < 0 ? null : path.resolve(process.argv[instanceTemperatureIndex + 1]);
const pairedWaterIndex = process.argv.indexOf('--paired-water-proof');
if (pairedWaterIndex >= 0 && !process.argv[pairedWaterIndex + 1]) throw Error('--paired-water-proof requires the synthetic native capture directory');
const pairedWaterProof = pairedWaterIndex < 0 ? null : path.resolve(process.argv[pairedWaterIndex + 1]);
const areaIndex = process.argv.indexOf('--area-proof');
if (areaIndex >= 0 && !process.argv[areaIndex + 1]) throw Error('--area-proof requires a native capture directory');
const areaProof = areaIndex < 0 ? null : path.resolve(process.argv[areaIndex + 1]);
const swatchAreaIndex = process.argv.indexOf('--swatch-area-proof');
if (swatchAreaIndex >= 0 && !process.argv[swatchAreaIndex + 1]) throw Error('--swatch-area-proof requires a native capture directory');
const swatchAreaProof = swatchAreaIndex < 0 ? null : path.resolve(process.argv[swatchAreaIndex + 1]);
const fitIndex = process.argv.indexOf('--fit-manufacturing-proof');
if (fitIndex >= 0 && !process.argv[fitIndex + 1]) throw Error('--fit-manufacturing-proof requires the native fit-screening replay directory');
const fitProof = fitIndex < 0 ? null : path.resolve(process.argv[fitIndex + 1]);
const adaptiveIndex = process.argv.indexOf('--adaptive-proof');
if (adaptiveIndex >= 0 && !process.argv[adaptiveIndex + 1]) throw Error('--adaptive-proof requires the native guarded capture directory');
const adaptiveProof = adaptiveIndex < 0 ? null : path.resolve(process.argv[adaptiveIndex + 1]);
const sewingSelectionIndex = process.argv.indexOf('--sewing-selection-proof');
if (sewingSelectionIndex >= 0 && !process.argv[sewingSelectionIndex + 1]) throw Error('--sewing-selection-proof requires the native route-cost capture directory');
const sewingSelectionProof = sewingSelectionIndex < 0 ? null : path.resolve(process.argv[sewingSelectionIndex + 1]);
const mixedCuttingIndex = process.argv.indexOf('--mixed-cutting-proof');
if (mixedCuttingIndex >= 0 && !process.argv[mixedCuttingIndex + 1]) throw Error('--mixed-cutting-proof requires the native finite-knife capture directory');
const mixedCuttingProof = mixedCuttingIndex < 0 ? null : path.resolve(process.argv[mixedCuttingIndex + 1]);
assert.ok([stripProof,outfitProof,compressionProof,purchasingProof,guidedStudyProof,guidedManufacturingProof,guidedScenarioProof,instanceTemperatureProof,pairedWaterProof,areaProof,swatchAreaProof,fitProof,adaptiveProof,sewingSelectionProof,mixedCuttingProof].filter(Boolean).length <= 1, 'Choose one focused browser check');
const fixture = n => path.join(root, 'tests/fixtures/materials', n);
const load = n => JSON.parse(fs.readFileSync(fixture(n), 'utf8'));
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'ftx-materials-browser-'));
const write = (name, value) => { const file = path.join(work, name); fs.writeFileSync(file, JSON.stringify(value)); return file; };
const invoke = (...args) => execFileSync(native, args, { encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
function sheet(width, thickness) {
  const s = load('synthetic-sewing-pattern.json').fabric.material;
  for (const [key, value, unit] of [
    ['width',width,'m'], ['thickness',thickness,'mm'], ['areal_density',0.2,'kg/m2'],
    ['warp_stiffness',8000,'N/m'], ['weft_stiffness',4000,'N/m'], ['poisson_warp_weft',0.2,'1'],
    ['shear_stiffness',1000,'N/m'], ['bending_rigidity',1e-4,'N*m'], ['friction_skin',0.3,'1'], ['friction_self',0.3,'1']
  ]) s.record.properties[key] = { value, unit, evidence:'estimate', source:'test', method:'Artificial browser software test, not measured data' };
  return s;
}
const server = http.createServer((req, res) => {
  if (req.url === '/favicon.ico') { res.writeHead(204); return res.end(); }
  const target = path.resolve(web, '.' + new URL(req.url, 'http://localhost').pathname);
  if (!target.startsWith(web + path.sep) && target !== web) { res.writeHead(403); return res.end(); }
  const file = target === web ? path.join(web, 'index.html') : target;
  const mime = { '.html':'text/html', '.js':'text/javascript', '.wasm':'application/wasm', '.css':'text/css', '.json':'application/json', '.webp':'image/webp', '.woff2':'font/woff2', '.png':'image/png', '.jpg':'image/jpeg', '.svg':'image/svg+xml', '.pdf':'application/pdf' }[path.extname(file)] || 'application/octet-stream';
  fs.readFile(file, (e, data) => { res.writeHead(e ? 404 : 200, { 'Content-Type':mime }); res.end(e ? 'not found' : data); });
});
(async () => {
  assert.ok(fs.existsSync(path.join(web, 'pkg/ftx_wasm_bg.wasm')), 'Build web/pkg first');
  if (!stripProof && !outfitProof && !compressionProof && !purchasingProof && !areaProof && !swatchAreaProof && !fitProof && !adaptiveProof) assert.ok(fs.existsSync(native), 'Build the native ftx-materials first');
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve));
  const origin = `http://127.0.0.1:${server.address().port}`;
  const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || process.env.FTX_CHROMIUM_EXECUTABLE || undefined, args:['--no-sandbox'] });
  const page = await browser.newPage({ viewport:{width:1280,height:900},
    userAgent:'OpenAI File Downloader, XaiImageApiFetch/1.0' }), errors = [], external = [], methods = [];
  page.on('pageerror', e => errors.push(String(e)));
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()); });
  page.on('request', r => { methods.push(r.method()); if (!r.url().startsWith(origin) && !r.url().startsWith('blob:')) external.push(r.url()); });
  const input = async (id, value) => page.setInputFiles('#'+id, { name:id+'.json', mimeType:'application/json', buffer:Buffer.from(JSON.stringify(value)) });
  const run = async id => {
    await page.click('#'+id);
    const op = id === 'search' ? 'catalog' : id;
    await page.waitForFunction(op => new RegExp(`^${op} (complete|refused)`).test(document.getElementById('status').textContent), op, { timeout:120000 });
    return await page.locator('#error').isVisible() ? page.textContent('#error') : '';
  };
  const download = name => page.locator(`a[download="${name}"]`).evaluate(async a => await (await fetch(a.href)).text());
  const assign = async selection => {
    await page.fill('#selection', JSON.stringify(selection)); assert.equal(await run('inspect'), '');
    await page.click('#assign'); assert.equal(await page.locator('a[download="cut-plan.json"]').count(), 0);
    assert.equal(await run('bind'), ''); return JSON.parse(await download('pattern.json'));
  };
  try {
    if (instanceTemperatureProof || pairedWaterProof) await page.goto(origin+'/materials.html?blank=1');
    else {
      await page.goto(origin+'/?blank=1');
      await page.click('a[href="materials.html"]');
      await page.waitForURL(url => url.pathname.endsWith('/materials.html'));
      await page.goto(origin+'/materials.html?blank=1');
    }
    await page.waitForFunction(() => document.getElementById('status').textContent.startsWith('Ready'), null, {timeout:60000});
    const selSummary = page.locator('details:not([open]) > summary', { hasText: 'Edit or import the source selection' });
    if (await selSummary.count()) await selSummary.first().click();
    const closedFolds = page.locator('details.wb-fold:not([open]) > summary');
    while (await closedFolds.count()) await closedFolds.first().click();
    if (pairedWaterProof) {
      const retained=name=>fs.readFileSync(path.join(pairedWaterProof,name),'utf8');
      const single=JSON.parse(retained('single-scenario.json')),study=JSON.parse(retained('study.json'));
      const pairs=single.motion.transient_surface.coupled_water_alternatives;
      await page.setInputFiles('#patternFile',path.join(pairedWaterProof,'pattern.json'));
      await page.selectOption('#studyBodySource','request');await page.setInputFiles('#body',path.join(pairedWaterProof,'model.ftxbody'));
      await page.setInputFiles('#scenarioBody',path.join(pairedWaterProof,'body-input.json'));
      await page.selectOption('#studyMode','file');await page.setInputFiles('#studyRequest',path.join(pairedWaterProof,'study.json'));
      const verify=async(label,matrix=false,capture=null,refusedKeys=[])=>{
        assert.equal(await run('scenario'),'');
        const report=JSON.parse(await download(matrix?'material-scenario-matrix-study.json':'material-scenario-study.json'));
        const request=await download('study-request.json'),scenario=await download('scenario-request.json');
        assert.equal(await download('original-pattern.json'),retained('pattern.json'));
        assert.equal(await download('body-input.json'),retained('body-input.json'));
        const requestFile=path.join(work,label+'-study.json'),scenarioFile=path.join(work,label+'-scenario.json');
        fs.writeFileSync(requestFile,request,{flag:'wx'});fs.writeFileSync(scenarioFile,scenario,{flag:'wx'});
        const nativeReport=execFileSync(native,['scenario-study',path.join(pairedWaterProof,'pattern.json'),requestFile,scenarioFile,
          path.join(pairedWaterProof,'body-input.json'),path.join(pairedWaterProof,'model.ftxbody')],
          {encoding:'utf8',stdio:['ignore','pipe','inherit'],maxBuffer:64*1024*1024});
        assert.deepEqual(report,JSON.parse(nativeReport),label+' complete native/browser equality');
        if(capture) {
          assert.equal(request,retained('study.json'));assert.equal(scenario,retained(capture+'-scenario.json'));
          assert.deepEqual(report,JSON.parse(retained(capture+'-report.json')));
        }
        for(const result of report.cases||[report]) {
          const motion=key=>result.simulations.find(row=>row.key===key).evaluation.result.motion;
          if(refusedKeys.length) {
            for(const key of refusedKeys) {
              assert.equal(motion(key).status,'refused');assert.ok(motion(key).result==null);
              assert.equal(result.comparison.alternatives.find(row=>row.key===key).eligible,false);
              assert.equal(result.simulations.find(row=>row.key===key).evaluation.result.surface.status,'available');
            }
            continue;
          }
          const fast=motion('qualified').result,slow=motion('slower').result;
          for(const [index,item] of [fast,slow].entries()) {
            const heat=item.transient_surface.result;assert.deepEqual(item.liquid_mechanics,heat.mechanical_coupling);
            assert.deepEqual(heat.surface_water.request,pairs[index].surface_water);
            assert.deepEqual(item.liquid_mechanics.qualification,pairs[index].mechanical_coupling);
            assert.equal(heat.coupled_water_selection.index,index);assert.ok(item.liquid_mechanics.exchange.outgoing_separation_work_j>0);
          }
          assert.ok(fast.transient_surface.result.surface_water.evaporated_liquid_kg>slow.transient_surface.result.surface_water.evaporated_liquid_kg);
          assert.ok(fast.transient_surface.result.final.temperature_c[0][0]<slow.transient_surface.result.final.temperature_c[0][0]);
          assert.notEqual(fast.final_positions_sha256,slow.final_positions_sha256);
          assert.equal(motion('stale').status,'refused');assert.ok(motion('stale').result==null);
        }
        for(const row of report.manufacturing.alternatives)assert.equal(row.cutting.status,'available');
        return {report,scenario};
      };
      for(const name of ['single','matrix']) {
        await page.selectOption('#scenarioMode','file');await page.setInputFiles('#scenarioRequest',path.join(pairedWaterProof,name+'-scenario.json'));
        const result=await verify('retained-'+name,name==='matrix',name);
        if(name==='single')for(const [index,key] of ['qualified','slower'].entries()) {
          const caption=page.getByText(key+': selected water and mechanics qualification',{exact:true});assert.equal(await caption.isVisible(),true);
          const text=await caption.locator('..').textContent();
          assert.ok(text.includes(pairs[index].surface_water.source.reference));assert.ok(text.includes(pairs[index].mechanical_coupling.source.reference));
          assert.ok(text.includes(result.report.simulations.find(row=>row.key===key).evaluation.result.motion.result.transient_surface.result.coupled_water_selection.pair_sha256));
        }
      }
      for(const variant of study.variants) {
        await page.fill('#selection',JSON.stringify(variant.changes.default));assert.equal(await run('inspect'),'');
        await page.fill('#studyCandidateName',variant.key);await page.click('#addStudyCandidate');
      }
      await page.selectOption('#scenarioMode','guided');await page.selectOption('#guidedScenarioFitSource','none');
      for(const [id,value] of Object.entries({guidedScenarioSpacing:single.options.spacing,guidedScenarioSewSteps:single.options.sew_steps,
        guidedScenarioDrapeSteps:single.options.drape_steps,guidedScenarioStep:single.options.step,guidedScenarioSettle:single.options.max_settle_steps??0,
        guidedScenarioMeshBudget:single.max_mesh_points,guidedScenarioFrameBudget:single.max_vertex_frames,
        guidedCopies:1,guidedGap:1,guidedEdge:0,guidedEnd:0}))await page.fill('#'+id,String(value));
      for(const id of ['guidedCutting','guidedRequireDrape','guidedScenarioHeat','guidedScenarioMotion','guidedRequireTransientSurface'])await page.check('#'+id);
      await page.uncheck('#guidedAreaGoal');await page.uncheck('#guidedDrapeMassGoal');
      await input('heatConditions',single.surface);await page.selectOption('#guidedMotionSource','file');
      const motionRaw=' \r\n'+JSON.stringify(single.motion)+'\r\n';
      await page.setInputFiles('#guidedMotionFile',{name:'paired-motion.json',mimeType:'application/json',buffer:Buffer.from(motionRaw)});
      await page.getByText('Choose textile-water goals and limits',{exact:true}).click();
      await page.check('#guidedTextileWaterEvaporatedGoal');await page.selectOption('#guidedTextileWaterEvaporatedDirection','maximize');
      const guided=await verify('guided-single');assert.ok(guided.scenario.includes(motionRaw));
      await page.setViewportSize({width:390,height:844});await page.selectOption('#scenarioMode','guided_matrix');
      await page.fill('#guidedScenarioCaseName','paired sources');await page.click('#addScenarioCase');
      const changed=structuredClone(single.motion);changed.transient_surface.boundaries[0].outside_c=25;
      const changedRaw=' \r\n'+JSON.stringify(changed)+'\r\n';
      await page.setInputFiles('#guidedMotionFile',{name:'warm-paired-motion.json',mimeType:'application/json',buffer:Buffer.from(changedRaw)});
      await page.fill('#guidedScenarioCaseName','warm outside');await page.click('#addScenarioCase');
      await page.setInputFiles('#guidedMotionFile',{name:'invalid-active-draft.json',mimeType:'application/json',buffer:Buffer.from('{}')});
      const named=await verify('guided-named',true);assert.ok(named.scenario.includes(motionRaw));assert.ok(named.scenario.includes(changedRaw));
      assert.deepEqual(named.report.cases[0].simulations,guided.report.simulations);
      for(const fault of ['missing-pair','loading-domain']) {
        const broken=structuredClone(single),choices=broken.motion.transient_surface.coupled_water_alternatives;
        if(fault==='missing-pair')choices.splice(0,1);
        else for(const pair of choices)pair.surface_water.maximum_liquid_loading_kg_m2=0.06;
        await page.selectOption('#scenarioMode','file');await input('scenarioRequest',broken);
        const result=await verify(fault,false,null,fault==='missing-pair'?['qualified']:['qualified','slower']);
        const refusal=result.report.simulations.find(row=>row.key==='qualified').evaluation.result.motion.refusal;
        assert.equal(await page.getByText('Refused: '+refusal.message,{exact:true}).first().isVisible(),true);
        if(fault==='missing-pair')assert.equal(result.report.simulations.find(row=>row.key==='slower').evaluation.result.motion.status,'available');
      }
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(method=>method==='GET'));
      assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0);
      console.log('PASS: six complete native/browser paired-water reports, Ret-dependent cooling and motion, exact source qualification tables/downloads, missing/stale/loading refusals and immutable mobile named cases. Synthetic numerical evidence only. Artifacts:',work);
      return;
    }
    if (instanceTemperatureProof) {
      const retained=name=>fs.readFileSync(path.join(instanceTemperatureProof,name),'utf8');
      await page.setInputFiles('#patternFile',path.join(instanceTemperatureProof,'pattern.json'));
      await page.selectOption('#studyBodySource','request');await page.setInputFiles('#body',path.join(instanceTemperatureProof,'model.ftxbody'));
      await page.setInputFiles('#scenarioBody',path.join(instanceTemperatureProof,'body-input.json'));
      await page.fill('#selection',retained('selection.json'));assert.equal(await run('inspect'),'');
      await page.fill('#studyCandidateName','same-source');await page.click('#addStudyCandidate');
      await page.uncheck('#guidedCutting');await page.uncheck('#guidedAreaGoal');
      for(const id of ['guidedMass','guidedInventoryComplete','guidedRequireMass','guidedRequireDrape'])await page.check('#'+id);
      await page.selectOption('#scenarioMode','guided');await page.selectOption('#guidedScenarioFitSource','none');
      for(const [id,value] of Object.entries({guidedScenarioSpacing:'100',guidedScenarioStep:'0.001',guidedScenarioSewSteps:'120',
        guidedScenarioDrapeSteps:'0',guidedScenarioSettle:'0',guidedScenarioMeshBudget:'4096',guidedScenarioFrameBudget:'2000000'}))await page.fill('#'+id,value);
      await page.check('#guidedScenarioMotion');await page.check('#guidedMotionHeat');
      for(const [id,value] of Object.entries({guidedMotionHeatInitial:'20',guidedMotionHeatCells:'2',guidedMotionHeatStep:'0.0005',
        guidedMotionHeatBudget:'100000',guidedMotionStep:'0.001',guidedMotionTrials:'16',guidedMotionPairs:'100000',
        guidedMotionVertices:'10000',guidedMotionTime:'0.002',guidedMotionArm:'35.1',guidedMotionHeatInside:'20',
        guidedMotionHeatOutside:'20',guidedMotionHeatInsideFilm:'1',guidedMotionHeatOutsideFilm:'1'}))await page.fill('#'+id,value);
      await page.getByText('Different initial temperatures for individual garment instances',{exact:true}).click();
      const override=async(name,temperature)=>{
        await page.fill('#guidedMotionHeatInstance',name);await page.fill('#guidedMotionHeatInstanceInitial',String(temperature));
        await page.click('#addMotionHeatInstance');
      };
      await override('band',5);await page.click('#addMotionKeyframe');
      await page.getByText('Independent sheet heat history',{exact:true}).click();
      for(const prefix of ['guidedTransientSurfaceSampleMin','guidedTransientSurfaceSampleMax']) {
        await page.check('#'+prefix+'Goal');await page.selectOption('#'+prefix+'Direction','minimize');
      }
      await page.check('#guidedRequireTransientSurface');
      const verify=async(label,matrix=false)=>{
        assert.equal(await run('scenario'),'');
        const report=JSON.parse(await download(matrix?'material-scenario-matrix-study.json':'material-scenario-study.json'));
        assert.equal(report.schema,matrix?'ftx-material-scenario-matrix-study/1':'ftx-material-scenario-study/1');
        const request=await download('study-request.json'),scenario=await download('scenario-request.json');
        assert.equal(await download('original-pattern.json'),retained('pattern.json'));
        assert.equal(await download('body-input.json'),retained('body-input.json'));
        const requestFile=path.join(work,label+'-study.json'),scenarioFile=path.join(work,label+'-scenario.json');
        fs.writeFileSync(requestFile,request,{flag:'wx'});fs.writeFileSync(scenarioFile,scenario,{flag:'wx'});
        const nativeReport=execFileSync(native,['scenario-study',path.join(instanceTemperatureProof,'pattern.json'),requestFile,
          scenarioFile,path.join(instanceTemperatureProof,'body-input.json'),path.join(instanceTemperatureProof,'model.ftxbody')],
          {encoding:'utf8',stdio:['ignore','pipe','inherit'],maxBuffer:64*1024*1024});
        assert.deepEqual(report,JSON.parse(nativeReport),label+' complete original native/browser equality');
        return {report,scenario:JSON.parse(scenario)};
      };
      const fallback=await verify('browser-fallback');
      await override('upper',30);await page.fill('#guidedMotionHeatInitial','999');
      const mapped=await verify('browser-mapped');
      for(const [result,range] of [[fallback,[5,20]],[mapped,[5,30]]])for(const row of result.report.simulations) {
        const heat=row.evaluation.result.motion.result.transient_surface;
        assert.equal(heat.status,'available');assert.deepEqual(heat.result.initial_condition.instances,['band','upper']);
        assert.deepEqual(heat.result.initial_condition.instance_temperature_c,range);assert.equal(heat.result.model.columns.length,1);
      }
      assert.equal(await page.getByText('baseline: resolved initial dry sheet temperatures',{exact:true}).isVisible(),true);
      assert.equal(Object.hasOwn(mapped.scenario.motion,'max_cloth_turn_deg'),false);
      await page.fill('#guidedMotionTurn','0.05');
      assert.equal(await page.locator('a[download="scenario-request.json"]').count(),0);
      const fine=await verify('browser-turn');
      assert.equal(fine.scenario.motion.max_cloth_turn_deg,0.05);
      for(const row of fine.report.simulations) {
        const result=row.evaluation.result.motion.result;
        const control=mapped.report.simulations.find(other=>other.key===row.key).evaluation.result.motion.result;
        assert.equal(result.max_cloth_turn_deg,0.05);
        assert.notEqual(result.path_sha256,control.path_sha256);
        assert.ok(result.samples.length>control.samples.length && result.trials>result.samples.length);
        assert.equal(result.samples.at(-1).time_s,control.samples.at(-1).time_s);
      }
      assert.ok(await page.getByText(/baseline used a cloth turn limit of 0.05°/).isVisible());
      const inspector=page.locator('details').filter({has:page.getByText('baseline: inspect retained motion samples',{exact:true})}).last();
      await inspector.locator('summary').first().click();
      await inspector.getByRole('button',{name:'Find largest cloth turn'}).click();
      assert.match(await inspector.innerText(),/largest turn between recorded states was .*°.*orange triangle/);
      assert.ok(Number(await inspector.locator('input[type=range]').inputValue())>0);
      await page.fill('#guidedMotionTurn','0.01');
      const limited=await verify('browser-turn-budget');
      for(const row of limited.report.simulations) {
        const motion=row.evaluation.result.motion;
        assert.equal(motion.status,'refused');assert.equal(motion.refusal.code,'budget_exceeded');
        assert.ok(motion.result==null);
      }
      await page.fill('#guidedMotionTurn','');
      await page.setViewportSize({width:390,height:844});await page.selectOption('#scenarioMode','guided_matrix');
      for(const [name,temperature] of [['cold shell',5],['warmer shell',10]]) {
        await page.fill('#guidedMotionTurn',temperature===5?'30':'');
        await override('band',temperature);await page.fill('#guidedScenarioCaseName',name);await page.click('#addScenarioCase');
      }
      const named=await verify('browser-named',true);
      assert.deepEqual(named.scenario.cases.map(item=>item.scenario.motion.max_cloth_turn_deg),[30,undefined]);
      assert.deepEqual(named.scenario.cases.map(item=>item.scenario.motion.transient_surface.initial_instance_temperatures_c),[{band:5,upper:30},{band:10,upper:30}]);
      for(const [index,item] of named.report.cases.entries())for(const row of item.simulations)
        assert.deepEqual(row.evaluation.result.motion.result.transient_surface.result.initial_condition.instance_temperature_c,[index===0?5:10,30]);
      await page.selectOption('#scenarioMode','guided');await override('unretained',5);
      const refused=await verify('browser-unknown');
      for(const row of refused.report.simulations) {
        assert.equal(row.evaluation.result.motion.status,'available');
        assert.equal(row.evaluation.result.motion.result.transient_surface.status,'refused');
        assert.deepEqual(row.evaluation.result.motion.result.samples,mapped.report.simulations.find(prior=>prior.key===row.key).evaluation.result.motion.result.samples);
      }
      await page.click('#clearMotionHeatInstances');await override('band',70);await override('upper',30);
      const outside=await verify('browser-outside-domain');
      for(const row of outside.report.simulations) {
        assert.equal(row.evaluation.result.motion.status,'available');assert.equal(row.evaluation.result.motion.result.transient_surface.status,'refused');
        assert.deepEqual(row.evaluation.result.motion.result.samples,mapped.report.simulations.find(prior=>prior.key===row.key).evaluation.result.motion.result.samples);
      }
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(method=>method==='GET'));
      assert.equal(await page.evaluate(()=>localStorage.length+sessionStorage.length),0);
      console.log('PASS: seven complete native/browser reports cover dry instance temperatures, cloth turn refinement, recorded turns, trial refusal and frozen mobile cases. Synthetic numerical evidence only. Artifacts:',work);
      return;
    }
    if (guidedScenarioProof) {
      const retained=name=>fs.readFileSync(path.join(guidedScenarioProof,name),'utf8');
      const originalPattern=retained('pattern.json'),originalBody=retained('body-input.json');
      const reportName='material-scenario-study.json';
      const withdrawn=async()=>assert.equal(await page.locator(`a[download="${reportName}"]`).count(),0);
      await page.setInputFiles('#patternFile',path.join(guidedScenarioProof,'pattern.json'));
      await page.selectOption('#studyBodySource','request');
      await page.setInputFiles('#body',path.join(guidedScenarioProof,'model.ftxbody'));
      await page.setInputFiles('#scenarioBody',path.join(guidedScenarioProof,'body-input.json'));
      for(const [key,file] of [['insulating','selection.json'],['missing-mechanics','missing-mechanics-selection.json']]) {
        await page.fill('#selection',retained(file));assert.equal(await run('inspect'),'');
        await page.fill('#studyCandidateName',key);await page.click('#addStudyCandidate');
      }
      assert.equal(await page.inputValue('#studyMode'),'guided');
      await page.uncheck('#guidedCutting');await page.uncheck('#guidedAreaGoal');
      for(const id of ['guidedMass','guidedInventoryComplete','guidedRequireMass','guidedRequireDrape','guidedRequireSurface','guidedHeatPowerGoal'])await page.check('#'+id);
      await page.selectOption('#scenarioMode','guided');await page.selectOption('#guidedScenarioFitSource','none');
      for(const [id,value] of Object.entries({guidedScenarioSpacing:'100',guidedScenarioStep:'0.001',guidedScenarioSewSteps:'120',
        guidedScenarioDrapeSteps:'0',guidedScenarioSettle:'0',guidedScenarioMeshBudget:'4096',guidedScenarioFrameBudget:'100000'}))await page.fill('#'+id,value);
      await page.setInputFiles('#heatConditions',path.join(guidedScenarioProof,'heat-conditions.json'));
      await page.check('#guidedScenarioHeat');
      assert.match(await run('scenario'),/direction/i,'Signed heat comparison requires the operator to choose its direction');await withdrawn();
      await page.selectOption('#guidedHeatDirection','minimize');
      const verify=async label=>{
        assert.equal(await run('scenario'),'');
        const request=await download('study-request.json'),scenario=await download('scenario-request.json');
        const body=await download('body-input.json'),report=JSON.parse(await download(reportName));
        assert.equal(await download('original-pattern.json'),originalPattern);
        const requestFile=path.join(work,label+'-study.json'),scenarioFile=path.join(work,label+'-scenario.json'),bodyFile=path.join(work,label+'-body.json');
        for(const [file,raw] of [[requestFile,request],[scenarioFile,scenario],[bodyFile,body]])fs.writeFileSync(file,raw,{flag:'wx'});
        assert.deepEqual(report,JSON.parse(invoke('scenario-study',path.join(guidedScenarioProof,'pattern.json'),requestFile,scenarioFile,
          bodyFile,path.join(guidedScenarioProof,'model.ftxbody'))),label+' complete native/browser WASM equality');
        return {request,scenario,body,report,requestFile,scenarioFile};
      };
      const evaluation=(report,key)=>report.simulations.find(row=>row.key===key).evaluation;
      const massAvailable=report=>{
        for(const alternative of report.manufacturing.alternatives)assert.equal(alternative.assembly_mass.status,'available');
      };
      const outward=await verify('guided-outward');assert.equal(outward.body,originalBody);
      assert.ok(outward.scenario.includes(retained('heat-conditions.json')));assert.equal(JSON.parse(outward.scenario).options.drape_steps,0);
      assert.deepEqual(outward.report.comparison.frontier,['insulating']);massAvailable(outward.report);
      const baseline=evaluation(outward.report,'baseline').result,insulating=evaluation(outward.report,'insulating').result;
      assert.equal(baseline.drape.settled,true);assert.equal(insulating.drape.settled,true);
      assert.equal(baseline.metrics.cloth_mass_kg,insulating.metrics.cloth_mass_kg);
      assert.ok(baseline.metrics.independent_surface_power_w>insulating.metrics.independent_surface_power_w);
      assert.equal(evaluation(outward.report,'missing-mechanics').status,'refused');
      assert.match(evaluation(outward.report,'missing-mechanics').refusal.message,/warp_stiffness/);
      await page.setInputFiles('#heatConditions',path.join(guidedScenarioProof,'inward-heat-conditions.json'));await withdrawn();
      const inward=await verify('guided-inward');assert.deepEqual(inward.report.comparison.frontier,['baseline']);
      assert.ok(inward.scenario.includes(retained('inward-heat-conditions.json')));
      for(const key of ['baseline','insulating'])assert.ok(evaluation(inward.report,key).result.metrics.independent_surface_power_w<0);
      await page.setInputFiles('#heatConditions',path.join(guidedScenarioProof,'heat-conditions.json'));await withdrawn();
      await page.fill('#guidedHeatPowerLimit','7');await page.selectOption('#guidedLimitBasis','nominal');
      const limited=await verify('guided-heat-limit');assert.deepEqual(limited.report.comparison.frontier,[]);massAvailable(limited.report);
      assert.equal(evaluation(limited.report,'insulating').status,'available');
      await page.fill('#guidedHeatPowerLimit','');await page.fill('#guidedScenarioFrameBudget','25000');await withdrawn();
      const budget=await verify('guided-budget');assert.deepEqual(budget.report.comparison.frontier,['baseline']);massAvailable(budget.report);
      assert.equal(evaluation(budget.report,'insulating').refusal.code,'budget_exceeded');
      assert.equal(JSON.parse(budget.scenario).max_vertex_frames,25000);
      await page.fill('#guidedScenarioFrameBudget','100000');
      for(const id of ['guidedScenarioHeat','guidedHeatPowerGoal','guidedRequireSurface','guidedMass','guidedRequireMass'])await page.uncheck('#'+id);
      for(const id of ['guidedDrapeMassGoal','guidedStrainGoal'])await page.check('#'+id);
      const only=await verify('guided-scenario-only');assert.deepEqual(only.report.comparison.frontier,['baseline','insulating']);
      assert.equal(JSON.parse(only.request).assembly_mass,undefined);assert.equal(JSON.parse(only.scenario).surface,undefined);
      await page.setInputFiles('#studyRequest',outward.requestFile);await page.setInputFiles('#scenarioRequest',outward.scenarioFile);
      assert.equal(await page.inputValue('#studyMode'),'file');assert.equal(await page.inputValue('#scenarioMode'),'file');
      const replay=await verify('guided-advanced-replay');assert.equal(replay.request,outward.request);assert.equal(replay.scenario,outward.scenario);
      assert.deepEqual(replay.report,outward.report);
      await page.selectOption('#studyMode','guided');await page.selectOption('#scenarioMode','guided');
      await page.evaluate(()=>{document.getElementById('scenario').click();document.getElementById('cancel').click();});
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'),null,{timeout:60000});await withdrawn();
      assert.deepEqual((await verify('guided-after-cancel')).report,only.report);
      const acceptedFit=JSON.parse(originalBody).accepted_body_fit;
      await page.selectOption('#studyBodySource','accepted');await withdrawn();assert.equal(await page.isDisabled('#scenario'),true);
      await input('bodyFitFile',acceptedFit);assert.equal(await page.isDisabled('#scenario'),true);
      await page.locator('summary').filter({hasText:'Reuse an accepted image-fit shape'}).click();
      await page.check('#bodyFitConsent');
      const accepted=await verify('guided-accepted-shape');
      assert.deepEqual(JSON.parse(accepted.body).accepted_body_fit,acceptedFit);
      assert.deepEqual(accepted.report.comparison.frontier,['baseline','insulating']);
      await page.uncheck('#bodyFitConsent');await withdrawn();assert.equal(await page.isDisabled('#scenario'),true);
      for(const [label,width,height] of [['desktop',1280,900],['mobile',390,844]]) {
        await page.setViewportSize({width,height});await page.locator('#guidedScenario').scrollIntoViewIfNeeded();
        for(const id of ['guidedScenario','guidedScenarioGoals']) {
          const overflow=await page.locator('#'+id).evaluate(element=>[...element.querySelectorAll('input,select,button')]
            .filter(e=>e.getClientRects().length).map(e=>({id:e.id,left:e.getBoundingClientRect().left,right:e.getBoundingClientRect().right}))
            .filter(e=>e.left<0||e.right>innerWidth+1));
          assert.deepEqual(overflow,[],`${label}: guided scenario controls fit the viewport`);
        }
        await page.locator('#guidedScenario').screenshot({path:path.join(work,`guided-scenario-${label}.png`)});
      }
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(method=>method==='GET'));
      console.log('PASS: actual guided body/scenario controls match eight complete native reports, conductivity-only and signed-heat rankings, explicit limits and aggregate budgets, independent manufacturing after mechanical refusal, scenario-only goals, exact advanced replay, accepted-shape association, cancellation/source withdrawal, and desktop/mobile controls. Sewing-only synthetic software evidence; no gravity-settled garment or physical fit claim. Artifacts:',work);
      return;
    }
    if (guidedManufacturingProof) {
      const retained=name=>fs.readFileSync(path.join(guidedManufacturingProof,name),'utf8');
      const pattern=retained('pattern.json');
      await page.setInputFiles('#patternFile',path.join(guidedManufacturingProof,'pattern.json'));
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      await page.fill('#selection',retained('selection.json'));assert.equal(await run('inspect'),'');
      await page.fill('#studyCandidateName','cheaper-unqualified');await page.click('#addStudyCandidate');
      for(const [id,file] of [['cutOptions','cutting.json'],['sewOptions','sewing-selection.json'],['quotes','quotes.json'],['market','market.json']]) {
        await page.setInputFiles('#'+id,path.join(guidedManufacturingProof,file));
      }
      await page.check('#sewOptimize');await page.selectOption('#guidedCuttingSource','file');
      for(const id of ['guidedSewing','guidedPurchasing','guidedCombinedCost','guidedMass','guidedInventoryComplete',
        'guidedCombinedCostGoal','guidedRequireCombined','guidedRequireMass'])await page.check('#'+id);
      await page.uncheck('#guidedAreaGoal');await page.fill('#guidedMassLimit','0.01');await page.selectOption('#guidedLimitBasis','nominal');
      const verify=async label=>{
        assert.equal(await run('study'),'');
        const request=await download('study-request.json'),raw=await download('material-study.json');
        assert.equal(await download('original-pattern.json'),pattern);
        for(const file of ['cutting.json','sewing-selection.json','quotes.json','market.json'])assert.ok(request.includes(retained(file)),file+' retains its exact original text');
        const requestFile=path.join(work,`${label}-request.json`);fs.writeFileSync(requestFile,request,{flag:'wx'});
        const report=JSON.parse(raw);assert.deepEqual(report,JSON.parse(invoke('study',path.join(guidedManufacturingProof,'pattern.json'),requestFile)));
        return {request,requestFile,report};
      };
      const combined=await verify('guided-complete-order');
      assert.deepEqual(combined.report.comparison.frontier,['baseline']);
      const baseline=combined.report.alternatives.find(row=>row.key==='baseline'),changed=combined.report.alternatives.find(row=>row.key==='cheaper-unqualified');
      assert.equal(baseline.metrics.thread_observed_order_cost,14);assert.equal(baseline.cut_and_sew_purchasing.status,'available');
      assert.equal(changed.cut_and_sew_purchasing.status,'refused');assert.equal(changed.sewing.status,'refused');
      assert.equal(changed.assembly_mass.status,'available');assert.ok(changed.metrics.assembly_mass_kg>0);
      assert.ok(changed.metrics.selected_observed_order_total<baseline.metrics.selected_observed_order_total);
      assert.equal(await page.getByRole('table',{name:'Complete fabric + thread merchandise orders',exact:true}).count(),1);
      await page.uncheck('#guidedCombinedCostGoal');await page.uncheck('#guidedRequireCombined');await page.check('#guidedOrderCostGoal');
      assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
      const fabric=await verify('guided-fabric-order');assert.deepEqual(fabric.report.comparison.frontier,['cheaper-unqualified']);
      await page.fill('#guidedOrderCostLimit','0');assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
      assert.deepEqual((await verify('guided-zero-cost-limit')).report.comparison.frontier,[]);
      await page.fill('#guidedOrderCostLimit','');
      await page.setInputFiles('#quotes',path.join(guidedManufacturingProof,'quotes.json'));
      assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
      assert.deepEqual((await verify('guided-replaced-quotes')).report,fabric.report);
      await page.setInputFiles('#studyRequest',combined.requestFile);assert.equal(await page.inputValue('#studyMode'),'file');
      assert.equal(await run('study'),'');assert.equal(await download('study-request.json'),combined.request);
      assert.deepEqual(JSON.parse(await download('material-study.json')),combined.report);
      await page.selectOption('#studyMode','guided');
      await page.evaluate(()=>{document.getElementById('study').click();document.getElementById('cancel').click();});
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'),null,{timeout:60000});
      assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
      assert.deepEqual((await verify('guided-after-cancel')).report,fabric.report);
      for(const [label,width,height] of [['desktop',1280,900],['mobile',390,844]]) {
        await page.setViewportSize({width,height});await page.locator('#guidedStudy').scrollIntoViewIfNeeded();
        const overflow=await page.locator('#guidedStudy').evaluate(element=>[...element.querySelectorAll('input,select,button')]
          .filter(e=>e.getClientRects().length).map(e=>({id:e.id,left:e.getBoundingClientRect().left,right:e.getBoundingClientRect().right}))
          .filter(e=>e.left<0||e.right>innerWidth+1));
        assert.deepEqual(overflow,[],`${label}: guided manufacturing controls fit the viewport`);
        await page.locator('#guidedStudy').screenshot({path:path.join(work,`guided-manufacturing-${label}.png`)});
      }
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(method=>method==='GET'));
      console.log('PASS: actual guided manufacturing matches complete native reports, exact process/quote/market text, combined cloth+thread orders, independent mass and cheaper-stock qualification refusal, inclusive cost guards, advanced replay, source/cancel withdrawal and desktop/mobile controls. Synthetic software evidence only. Artifacts:',work);
      return;
    }
    if (guidedStudyProof) {
      const original=fs.readFileSync(fixture('synthetic-sewing-pattern.json'),'utf8'), identities=new Map();
      await page.setInputFiles('#patternFile',fixture('synthetic-sewing-pattern.json'));
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      for(const [key,width,density] of [['wide',0.1,0.2],['narrow',0.06,0.3],['missing-width',null,0.4]]) {
        const selection=sheet(width ?? 0.1,0.4);
        selection.id=selection.record.id=`synthetic-guided-${key}`;
        selection.record.properties.areal_density.value=density;
        selection.record.properties.areal_density.bounds=[density-0.02,density+0.02];
        if(width===null)delete selection.record.properties.width;
        await page.fill('#selection',JSON.stringify(selection));assert.equal(await run('inspect'),'');
        const snapshot=JSON.parse(await page.textContent('#detail'));
        assert.match(snapshot.sha256,/^[0-9a-f]{64}$/);assert.equal(snapshot.authored.id,selection.id);
        identities.set(key,snapshot.sha256);
        await page.fill('#studyCandidateName',key);await page.click('#addStudyCandidate');
      }
      assert.equal(await page.inputValue('#studyMode'),'guided');
      assert.match(await page.textContent('#studyCandidateCount'),/3 saved alternatives plus the original baseline/);
      await page.check('#guidedMass');await page.check('#guidedInventoryComplete');await page.check('#guidedMassGoal');
      const verify=async label=>{
        assert.equal(await run('study'),'');
        const source=await download('original-pattern.json'),request=await download('study-request.json'),raw=await download('material-study.json');
        assert.equal(source,original);
        const patternFile=path.join(work,`${label}-pattern.json`),requestFile=path.join(work,`${label}-request.json`);
        fs.writeFileSync(patternFile,source,{flag:'wx'});fs.writeFileSync(requestFile,request,{flag:'wx'});
        fs.writeFileSync(path.join(work,`${label}-report.json`),raw,{flag:'wx'});
        const report=JSON.parse(raw),authored=JSON.parse(request);
        assert.deepEqual(report,JSON.parse(invoke('study',patternFile,requestFile)));
        assert.deepEqual(authored.variants[0],{key:'baseline',changes:{schema:'ftx-material-bindings/1'}});
        assert.equal(report.alternatives.length,4);
        for(const [index,row] of report.alternatives.entries())if(row.binding.status==='available') {
          assert.equal(await download(`alternative-${index+1}-pattern.json`),row.binding.result.pattern_json);
        }
        for(const variant of authored.variants.slice(1)) {
          const selections=variant.changes.default ? [variant.changes.default] : Object.values(variant.changes.pieces);
          assert.ok(selections.length>0);
          for(const selection of selections)assert.equal(selection.expected_sha256,identities.get(variant.key));
        }
        return {report,authored,request,requestFile};
      };
      const nominal=await verify('guided-default');
      assert.deepEqual(nominal.authored.comparison.objectives.map(x=>x.metric),['stock_area_m2','assembly_mass_kg']);
      for(const key of ['wide','narrow']) {
        const row=nominal.report.alternatives.find(x=>x.key===key);
        assert.equal(row.cutting.status,'available');assert.ok(row.metrics.assembly_mass_kg>0);
      }
      const missing=nominal.report.alternatives.find(x=>x.key==='missing-width');
      assert.equal(missing.cutting.status,'refused');assert.equal(missing.assembly_mass.status,'available');assert.ok(missing.metrics.assembly_mass_kg>0);
      assert.equal(nominal.report.comparison.alternatives.find(x=>x.key==='missing-width').eligible,false);
      await page.selectOption('#studyTarget','pieces');await page.selectOption('#studyPieces',['back']);
      assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
      const named=await verify('guided-named-piece');
      for(const variant of named.authored.variants.slice(1))assert.deepEqual(Object.keys(variant.changes.pieces),['back']);
      const changed=named.report.alternatives.find(x=>x.key==='wide').binding.result.pattern;
      assert.equal(changed.fabric.material.id,JSON.parse(original).fabric.material.id);
      assert.deepEqual(changed.pieces.find(p=>p.id==='front'),JSON.parse(original).pieces.find(p=>p.id==='front'));
      assert.equal(changed.pieces.find(p=>p.id==='back').fabric.material.expected_sha256,identities.get('wide'));
      await page.selectOption('#studyTarget','all');await page.uncheck('#guidedCutting');await page.selectOption('#guidedBasis','reported_bounds');
      const ranged=await verify('guided-bounded-mass');
      assert.equal(Object.hasOwn(ranged.authored,'cutting'),false);
      assert.equal(ranged.authored.comparison.basis,'reported_bounds');
      for(const key of identities.keys()) {
        const row=ranged.report.comparison.alternatives.find(x=>x.key===key);
        assert.equal(row.eligible,true);assert.equal(row.readings.assembly_mass_kg.reported_bounds.length,2);
        assert.ok(row.readings.assembly_mass_kg.reported_bounds[0]<row.readings.assembly_mass_kg.value);
      }
      for(const [label,raw] of [['wrong-inventory','{"schema":"unsupported"}'],['malformed-inventory','{']]) {
        await page.setInputFiles('#guidedInventory',{name:`${label}.json`,mimeType:'application/json',buffer:Buffer.from(raw)});
        assert.equal(await page.isDisabled('#guidedInventoryComplete'),true);
        assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
        assert.notEqual(await run('study'),'');
        await page.click('#clearGuidedInventory');
        assert.equal(await page.isDisabled('#guidedInventoryComplete'),false);
        assert.equal(await page.isDisabled('#clearGuidedInventory'),true);
        assert.match(await page.textContent('#studyCandidateCount'),/3 saved alternatives plus the original baseline/);
        await page.check('#guidedInventoryComplete');
        assert.deepEqual((await verify(`cleared-${label}`)).report,ranged.report);
      }
      await page.setViewportSize({width:390,height:844});await page.locator('#materialComparison').scrollIntoViewIfNeeded();
      assert.ok(await page.evaluate(()=>document.documentElement.scrollWidth<=window.innerWidth+1),'Mobile workbench must not overflow horizontally');
      await page.screenshot({path:path.join(work,'guided-study-mobile.png')});await page.setViewportSize({width:1280,height:900});
      await page.uncheck('#guidedInventoryComplete');
      assert.equal(await page.locator('a[download="study-request.json"]').count(),0);
      assert.match(await run('study'),/complete inventory/);assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
      await page.setInputFiles('#studyRequest',nominal.requestFile);
      assert.equal(await page.inputValue('#studyMode'),'file');assert.equal(await run('study'),'');
      assert.equal(await download('study-request.json'),nominal.request);
      assert.deepEqual(JSON.parse(await download('material-study.json')),nominal.report);
      await input('patternFile',{...JSON.parse(original),meta:{note:'Changed synthetic source'}});
      assert.equal(await page.locator('a[download="material-study.json"]').count(),0);
      assert.equal(await page.locator('a[download="alternative-1-pattern.json"]').count(),0);
      assert.match(await page.textContent('#studyCandidateCount'),/No comparison alternatives added/);
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: guided Chromium shortlist matches complete native/WASM studies for default and named-piece assignments, independent cutting refusal and bounded assembly mass; exact identities/downloads, invalid-inventory recovery, advanced replay, input withdrawal and mobile layout verified. Synthetic software evidence only. Artifacts:',work);
      return;
    }
    if (mixedCuttingProof) {
      const source=name=>fs.readFileSync(path.join(mixedCuttingProof,name),'utf8');
      const output=name=>page.locator(`#outputs a[download="${name}"]`).evaluate(async a=>await(await fetch(a.href)).text());
      await page.setInputFiles('#patternFile',path.join(mixedCuttingProof,'mixed-pattern.json'));
      assert.equal(await page.isDisabled('#cutJob'),true);
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      assert.equal(await run('bind'),'');
      const pattern=await download('pattern.json'),patternFile=path.join(work,'mixed-bound-pattern.json');
      fs.writeFileSync(patternFile,pattern,{flag:'wx'});
      for(const name of ['job','refused-job']) {
        const requestFile=path.join(mixedCuttingProof,`${name}.json`),request=source(`${name}.json`);
        await page.setInputFiles('#cutJobRequest',requestFile);assert.equal(await run('cutJob'),'');
        const report=JSON.parse(await output('cut-job.json'));
        assert.deepEqual(report,JSON.parse(invoke('cut-job',patternFile,requestFile)));
        assert.equal(report.complete_inventory,true);assert.equal(report.hardware_execution_authorized,false);
        assert.equal(new Set(report.inventory.map(i=>`${i.instance}/${i.copy}`)).size,report.inventory.length);
        assert.equal(await output('original-pattern.json'),pattern);
        assert.equal(await output('original-cut-job-request.json'),request);
        assert.equal(await output('cut-job-pattern.json'),report.pattern_json);
        assert.equal(await output('cut-job-request.json'),report.replay_request_json);
        const replayPattern=path.join(work,`${name}-pattern.json`),replayRequest=path.join(work,`${name}-request.json`);
        fs.writeFileSync(replayPattern,report.pattern_json,{flag:'wx'});fs.writeFileSync(replayRequest,report.replay_request_json,{flag:'wx'});
        assert.deepEqual(JSON.parse(invoke('cut-job',replayPattern,replayRequest)),report);
        assert.equal(await page.getByRole('table',{name:'Complete cutting jobs — rolls, hides and remnants',exact:true}).locator('tr').count(),2);
        assert.ok(report.roll.program.markers[0].selected.modeled_path_seconds>0);
        if(name==='job') {
          assert.ok(report.finite_stock.program.markers[0].selected.modeled_path_seconds>0);
          assert.equal(await page.getByRole('table',{name:'Current bound pattern: finite-stock route: physical stock and machine placement',exact:true}).count(),1);
        } else {
          assert.equal(report.finite_stock.program,undefined);assert.ok(report.finite_stock.program_refusal);
          assert.match(await page.locator('#outputs').textContent(),/knife process unavailable/);
        }
      }
      const invalid=JSON.parse(source('job.json'));invalid.routes.pop();
      await input('cutJobRequest',invalid);
      assert.equal(await page.locator('a[download="cut-job.json"]').count(),0);
      assert.notEqual(await run('cutJob'),'');
      assert.equal(await page.locator('a[download="cut-job-request.json"]').count(),0);
      await page.setInputFiles('#cutJobRequest',path.join(mixedCuttingProof,'job.json'));
      await page.evaluate(()=>{document.getElementById('cutJob').click();document.getElementById('cancel').click();});
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'));
      assert.equal(await page.locator('a[download="cut-job.json"]').count(),0);
      assert.equal(await run('cutJob'),'');
      await page.screenshot({path:path.join(work,'mixed-cutting.png'),fullPage:true});
      await input('patternFile',{schema:'fabric-pattern/1',pieces:[]});
      assert.equal(await page.locator('a[download="cut-job.json"]').count(),0);
      assert.equal(await page.locator('a[download="cut-job-pattern.json"]').count(),0);
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: direct Chromium mixed cutting matches complete native roll/finite jobs and frozen replay, retains independent knife refusals and exact downloads, and withdraws stale output on invalid requests, cancellation and source edits. Synthetic software evidence only. Artifacts:',work);
      return;
    }
    if (sewingSelectionProof) {
      const source=name=>fs.readFileSync(path.join(sewingSelectionProof,name),'utf8');
      const output=name=>page.locator(`#outputs a[download="${name}"]`).evaluate(async a=>await(await fetch(a.href)).text());
      await page.setInputFiles('#patternFile',path.join(sewingSelectionProof,'pattern.json'));
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      assert.equal(await run('bind'),'');
      const bound=await download('pattern.json'),patternFile=path.join(work,'bound-pattern.json');
      fs.writeFileSync(patternFile,bound,{flag:'wx'});
      await page.check('#sewOptimize');
      let selectedOptions,selectedProgram;
      const table=name=>page.getByRole('table',{name,exact:true});
      for (const [filename,cost] of [['unconstrained-request.json',10],['request.json',14]]) {
        const requestPath=path.join(sewingSelectionProof,filename),request=source(filename);
        await page.setInputFiles('#sewOptions',requestPath);
        assert.equal(await run('sew'),'');
        const expected=JSON.parse(invoke('sew-select',patternFile,requestPath));
        assert.deepEqual(JSON.parse(await output('sewing-selection.json')),expected);
        assert.equal(expected.report.selected_thread_order_cost,cost);
        assert.equal(await output('sewing-selection-request.json'),request);
        assert.equal(await output('original-pattern.json'),bound);
        selectedOptions=await output('selected-sewing-options.json');
        assert.equal(selectedOptions,expected.selected_options_json);
        const optionsFile=path.join(work,`selected-${cost}.json`);fs.writeFileSync(optionsFile,selectedOptions,{flag:'wx'});
        selectedProgram=JSON.parse(invoke('sew-stitches',patternFile,optionsFile));
        assert.deepEqual(JSON.parse(await output('sewing-program.json')),selectedProgram);
        const rows=await table('Complete thread order costs by recipe and route').locator('tr').allTextContents();
        assert.equal(rows.length,expected.report.trials.length+1);
        assert.match(rows[1],/10/);assert.match(rows[2],/14/);
        if(cost===14) { assert.match(rows[1],/Misses deadline \(proved\)/);assert.match(rows[2],/Meets deadline/); }
      }
      await page.uncheck('#sewOptimize');
      assert.equal(await page.locator('a[download="selected-sewing-options.json"]').count(),0);
      await input('sewOptions',JSON.parse(selectedOptions));assert.equal(await run('sew'),'');
      assert.deepEqual(JSON.parse(await download('sewing-program.json')),selectedProgram);
      await page.check('#sewOptimize');
      const impossible=JSON.parse(source('request.json'));impossible.completion_deadline_milliseconds=0;
      await input('sewOptions',impossible);assert.equal(await run('sew'),'');
      assert.equal(JSON.parse(await download('sewing-selection.json')).selected_options_json,null);
      assert.equal(await page.locator('a[download="selected-sewing-options.json"]').count(),0);
      assert.equal(await page.locator('a[download="sewing-program.json"]').count(),0);
      assert.match(await page.locator('#outputs').textContent(),/No complete sewing candidate was selected/);
      await input('sewOptions',{schema:'unsupported'});assert.notEqual(await run('sew'),'');
      assert.equal(await page.locator('a[download="sewing-selection.json"]').count(),0);
      await page.setInputFiles('#sewOptions',path.join(sewingSelectionProof,'request.json'));
      await page.evaluate(()=>{document.getElementById('sew').click();document.getElementById('cancel').click();});
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'));
      assert.equal(await page.locator('a[download="sewing-program.json"]').count(),0);
      assert.equal(await run('sew'),'');
      await input('patternFile',{schema:'fabric-pattern/1',pieces:[]});
      assert.equal(await page.locator('a[download="sewing-program.json"]').count(),0);
      assert.equal(await page.locator('a[download="selected-sewing-options.json"]').count(),0);
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: direct Chromium recipe/route choice matches native selection and actual stitches, retains cheaper deadline-excluded costs, exact source/options downloads and ordinary sewing replay; no incumbent, invalid input, cancellation and source edits withdraw stale programs. Synthetic software evidence only. Artifacts:',work);
      return;
    }
    if (adaptiveProof) {
      const source=name=>fs.readFileSync(path.join(adaptiveProof,name),'utf8');
      const reportName='design-scenario-matrix-study.json';
      const table=name=>page.getByRole('table',{name,exact:true});
      await page.setInputFiles('#patternFile',path.join(adaptiveProof,'pattern.json'));
      await page.selectOption('#studyBodySource','request');
      await page.setInputFiles('#body',path.join(adaptiveProof,'model.ftxbody'));
      await page.setInputFiles('#scenarioBody',path.join(adaptiveProof,'body-input.json'));
      for (const label of ['pareto-guarded','pareto-guarded-budget','matrix-pareto-guarded','matrix-pareto-guarded-budget']) {
        const allCases=label.startsWith('matrix-');
        await page.setInputFiles('#studyRequest',path.join(adaptiveProof,`${label}-study.json`));
        await page.setInputFiles('#scenarioRequest',path.join(adaptiveProof,`${label}-scenario.json`));
        await page.waitForFunction(()=>!document.getElementById('scenario').disabled);
        assert.equal(await run('scenario'),'');
        const actual=JSON.parse(await download(reportName));
        assert.deepEqual(actual,JSON.parse(source(`${label}-report.json`)));
        assert.equal(await download('original-pattern.json'),source('pattern.json'));
        assert.equal(await download('study-request.json'),source(`${label}-study.json`));
        assert.equal(await download('scenario-request.json'),source(`${label}-scenario.json`));
        assert.equal(await download('body-input.json'),source('body-input.json'));
        const search=actual.manufacturing.design_search,guidance=search.consumer_guidance;
        assert.equal(await table('Adaptive alteration trials').locator('tr').count(),search.rows.length+1);
        if (allCases) {
          const policies=await table('Adaptive guidance policies by operating case').locator('tr').allTextContents();
          assert.equal(policies.length,guidance.case_order.length+1);
          for (const [i,key] of guidance.case_order.entries()) assert.ok(policies[i+1].startsWith(key));
          assert.match(policies[1],/assembly_mass_kg \(minimize\)/);
          assert.match(policies[2],/independent_surface_power_w \(minimize\)/);
          const frontier=await table('Multi-case Pareto adaptive alteration search').textContent();
          for (const key of guidance.pareto_frontier.evaluated_trial_keys) assert.ok(frontier.includes(key));
          assert.equal(await table('Consumer-guided adaptive alteration search').count(),0);
        }
        for (const [i,row] of search.rows.entries()) {
          if (typeof row.design.altered_pattern_json==='string')
            assert.equal(await download(`adaptive-design-${i+1}-pattern.json`),row.design.altered_pattern_json);
          const cells=await table('Adaptive alteration trials').locator('tr').nth(i+1).locator('td').allTextContents();
          assert.ok(cells.includes(row.selected?'Selected':'Not selected'));
          if (allCases) assert.equal(cells[5],row.consumer_cases.every(c=>c.comparison?.eligible===true)?'Eligible':'Excluded');
        }
        await page.screenshot({path:path.join(work,`${label}.png`),fullPage:true});
        await input('scenarioRequest',{schema:'unsupported'});
        assert.equal(await page.locator(`a[download="${reportName}"]`).count(),0);
        assert.notEqual(await run('scenario'),'');
        assert.equal(await page.locator('a[download="adaptive-design-1-pattern.json"]').count(),0);
      }
      const label='matrix-pareto-guarded';
      await page.setInputFiles('#scenarioRequest',path.join(adaptiveProof,`${label}-scenario.json`));
      await page.setInputFiles('#studyRequest',path.join(adaptiveProof,`${label}-study.json`));
      assert.equal(await run('scenario'),'');
      const rejected=JSON.parse(source('body-input.json'));rejected.accepted_body_fit.status='REJECTED';
      await input('scenarioBody',rejected);
      assert.equal(await page.locator(`a[download="${reportName}"]`).count(),0);
      assert.match(await run('scenario'),/fitted-body measurement context/);
      await page.setInputFiles('#scenarioBody',path.join(adaptiveProof,'body-input.json'));
      await page.evaluate(()=>{document.getElementById('scenario').click();document.getElementById('cancel').click();});
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'));
      assert.equal(await page.locator(`a[download="${reportName}"]`).count(),0);
      assert.equal(await run('scenario'),'');
      assert.deepEqual(JSON.parse(await download(reportName)),JSON.parse(source(`${label}-report.json`)));
      await input('patternFile',{schema:'fabric-pattern/1',pieces:[]});
      assert.equal(await page.locator(`a[download="${reportName}"]`).count(),0);
      assert.equal(await page.locator('a[download="adaptive-design-1-pattern.json"]').count(),0);
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: actual Chromium/compiled WASM matches four complete native guarded Pareto reports, independent case policies, all trial pattern bytes and source downloads; malformed scenarios, rejected bodies, cancellation and source edits withdraw stale outputs. Synthetic software evidence only. Artifacts:',work);
      return;
    }
    if (fitProof) {
      const source=name=>fs.readFileSync(path.join(fitProof,name),'utf8');
      const expected=JSON.parse(source('manufacturing-report.json'));
      const originals=new Map(['pattern.json','study.json','body-input.json','model.ftxbody'].map(name=>[name,fs.readFileSync(path.join(fitProof,name))]));
      await page.setInputFiles('#patternFile',path.join(fitProof,'pattern.json'));
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      await page.setInputFiles('#studyRequest',path.join(fitProof,'study.json'));
      await page.check('#studyOnBody');assert.equal(await page.isDisabled('#study'),true);
      await page.setInputFiles('#body',path.join(fitProof,'model.ftxbody'));
      await page.setInputFiles('#scenarioBody',path.join(fitProof,'body-input.json'));
      assert.equal(await page.isDisabled('#scenario'),true);assert.equal(await page.isDisabled('#study'),false);
      assert.equal(await run('study'),'');
      const report=JSON.parse(await download('design-study.json'));
      assert.deepEqual(report,expected);
      const screening=report.design_search.fit_screening;
      assert.equal(screening.screened_designs,9);assert.equal(screening.rejected_designs,8);
      assert.equal(screening.selected_designs,1);assert.equal(screening.rows.find(r=>r.selected).design.key,'grid:0006');
      assert.equal(report.alternatives.find(r=>r.design.key==='grid:0006').design.variables_mm.length,30);
      assert.equal(report.simulations,undefined);assert.equal(report.scenario,undefined);
      assert.equal(await download('original-pattern.json'),source('pattern.json'));
      assert.equal(await download('study-request.json'),source('study.json'));
      assert.equal(await download('body-input.json'),source('body-input.json'));
      for (const [i,row] of report.alternatives.entries()) {
        assert.equal(await download(`alternative-${i+1}-design-pattern.json`),row.design.altered_pattern_json);
        if (row.binding.status==='available') assert.equal(await download(`alternative-${i+1}-pattern.json`),row.binding.result.pattern_json);
      }
      for (const [i,row] of screening.rows.entries())
        assert.equal(await download(`screened-design-${i+1}-pattern.json`),row.design.altered_pattern_json);
      await input('scenarioRequest',{schema:'unused'});assert.equal(await page.locator('a[download="design-study.json"]').count(),1);
      await input('measurements',{wearer:{stature_mm:999}});assert.equal(await page.locator('a[download="design-study.json"]').count(),1);
      await page.setInputFiles('#body',{name:'replacement.ftxbody',mimeType:'application/octet-stream',buffer:originals.get('model.ftxbody')});
      assert.equal(await page.locator('a[download="design-study.json"]').count(),0);
      assert.equal(await run('study'),'');assert.deepEqual(JSON.parse(await download('design-study.json')),expected);
      const rejected=JSON.parse(source('body-input.json'));rejected.accepted_body_fit.status='REJECTED';
      await input('scenarioBody',rejected);assert.equal(await page.locator('a[download="design-study.json"]').count(),0);
      assert.match(await run('study'),/accepted|ACCEPTED/);
      assert.equal(await page.locator('a[download="design-study.json"]').count(),0);
      await page.setInputFiles('#scenarioBody',path.join(fitProof,'body-input.json'));
      const noFit=JSON.parse(source('study.json'));delete noFit.design_fit;await input('studyRequest',noFit);
      assert.match(await run('study'),/design_fit/);assert.equal(await page.locator('a[download="design-study.json"]').count(),0);
      await page.setInputFiles('#studyRequest',path.join(fitProof,'study.json'));
      assert.equal(await run('study'),'');assert.deepEqual(JSON.parse(await download('design-study.json')),expected);
      await page.uncheck('#studyOnBody');assert.equal(await page.locator('a[download="design-study.json"]').count(),0);
      const legacy=load('synthetic-sewing-pattern.json');
      await page.setInputFiles('#studyRequest',{name:'legacy.json',mimeType:'application/json',buffer:fs.readFileSync(path.join(root,'examples/design-study.json'))});
      await input('patternFile',legacy);await page.waitForFunction(()=>!document.getElementById('study').disabled);
      assert.equal(await run('study'),'');assert.equal(JSON.parse(await download('design-study.json')).alternatives.length,8);
      for (const [name,raw] of originals) assert.ok(fs.readFileSync(path.join(fitProof,name)).equals(raw),name);
      assert.deepEqual(errors,[]);assert.deepEqual(external,[]);assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: actual selected-body manufacturing matches complete native report, selects +30mm after six refusals, retains exact sources, invalidates dependent edits/refusals, preserves legacy study and makes only local GET requests. Synthetic software evidence, no cloth/heat or physical fit claim. Artifacts:',work);
      return;
    }
    if (swatchAreaProof) {
      const raw=fs.readFileSync(path.join(root,'examples/area-identification/swatch.json'),'utf8');
      assert.equal(raw,fs.readFileSync(path.join(swatchAreaProof,'native-input.json'),'utf8'));
      const original=load('synthetic-sewing-pattern.json');
      await input('patternFile',original); await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      await page.selectOption('#calibrationMode','nonlinear');
      assert.match(await page.locator('#calibrationMode option[value="nonlinear"]').textContent(),/optional area response/);
      const upload=async value=>page.setInputFiles('#calibrationRequest',{name:'swatch.json',mimeType:'application/json',buffer:Buffer.from(value)});
      let accepted;
      for (const consent of [false,true]) {
        await page.setChecked('#calibrationEstimates',consent); await upload(raw);
        assert.equal(await run('calibrate'),'');
        const reportRaw=await download('material-calibration.json'), report=JSON.parse(reportRaw);
        const expected=JSON.parse(fs.readFileSync(path.join(swatchAreaProof,`native-admission-${consent}-report.json`),'utf8'));
        assert.deepEqual(report.calibration,expected.calibration);
        assert.deepEqual(report.selection,expected.selection); assert.equal(report.selection_json,expected.selection_json);
        assert.equal(report.selection.allow_estimates,consent);
        assert.equal(report.material.capabilities.mechanical_coefficients.ready,false,'Missing independent mechanics remain missing');
        assert.equal(report.fit_claim,false); assert.equal(report.calibration.parameter_count,9);
        const c=report.calibration, area=c.material.membrane_response.area_response;
        assert.deepEqual(area.area_ratio_range,c.fitted_area_ratio_range);
        const coefficients=page.locator('table').filter({has:page.locator('caption',{hasText:'Area coefficients — joint identification'})});
        assert.equal(await coefficients.count(),1);
        for(const [i,q] of [area.quadratic,area.log_squared].entries()) {
          assert.deepEqual((await coefficients.locator('tr').nth(i+1).locator('td').allTextContents()).slice(1),[q.value,q.unit,q.evidence,q.source].map(String));
          assert.ok(Math.abs(q.value-[40,15][i])<1e-7);
        }
        const domain=page.locator('table').filter({has:page.locator('caption',{hasText:'Physical area ratio J — applicability'})});
        assert.equal(await domain.count(),1);
        assert.deepEqual(await domain.locator('tr').nth(1).locator('td').allTextContents(),['Admissible input domain',...c.input.area_response.area_ratio_range.map(String)]);
        assert.deepEqual(await domain.locator('tr').nth(2).locator('td').allTextContents(),['FIT observations and undeformed reference',...c.fitted_area_ratio_range.map(String)]);
        assert.deepEqual(await domain.locator('tr').nth(3).locator('td').allTextContents(),['Published material domain',...area.area_ratio_range.map(String)]);
        assert.notDeepEqual(c.input.area_response.area_ratio_range,c.fitted_area_ratio_range);
        assert.equal(await download('calibration-input.json'),raw);
        assert.equal(await download('calibrated-selection.json'),report.selection_json);
        assert.equal(await page.inputValue('#selection'),report.selection_json);
        await page.click('#assign'); assert.equal(await run('bind'),'');
        const bound=JSON.parse(await download('pattern.json'));
        assert.deepEqual(bound.pieces,original.pieces); assert.deepEqual(bound.seams,original.seams);
        assert.equal(bound.fabric.material.expected_sha256,report.selection.expected_sha256);
        fs.writeFileSync(path.join(work,`swatch-area-${consent}-report.json`),reportRaw,{flag:'wx'});
        fs.writeFileSync(path.join(work,`swatch-area-${consent}-bound.json`),await download('pattern.json'),{flag:'wx'});
        accepted=report;
      }
      await page.setChecked('#calibrationEstimates',false);
      assert.equal(await page.isDisabled('#assign'),true); assert.equal(await page.locator('a[download="calibrated-selection.json"]').count(),0);
      await page.setChecked('#calibrationEstimates',true);
      for(const mutate of [
        v=>{delete v.area_response.model; return /missing field.*model/i;},
        v=>{v.area_response.model='unsupported'; return /area|model/i;},
        v=>{v.samples.at(-1).nominal_n_m[0][0]+=1; return /residuals|budget/i;},
        v=>{
          const a=Math.sqrt(0.72),b=0.18/a,d=Math.sqrt(0.82-b*b);
          assert.ok(a*d>v.area_response.area_ratio_range[0] && a*d<accepted.calibration.fitted_area_ratio_range[0]);
          for(const [i,e] of [-0.14,-0.09,0.18].entries()) assert.ok(e>accepted.calibration.fitted_strain_range[i][0] && e<accepted.calibration.fitted_strain_range[i][1]);
          v.samples.at(-1).deformation=[[a,b],[0,d]];
          return /area-ratio domain/i;
        },
        v=>{v.allow_estimated_observations=false; return /invalid sample identity, source, evidence, observed forces or scale/;}
      ]) {
        const invalid=JSON.parse(raw), expectedError=mutate(invalid); await upload(JSON.stringify(invalid));
        assert.match(await run('calibrate'),expectedError);
        assert.equal(await page.isDisabled('#assign'),true); assert.equal(await page.locator('a[download="calibrated-selection.json"]').count(),0);
        await upload(raw); assert.equal(await run('calibrate'),'');
        assert.equal(await download('calibrated-selection.json'),accepted.selection_json);
      }
      fs.writeFileSync(path.join(work,'swatch-area-input.json'),raw,{flag:'wx'});
      await page.locator('#outputs').screenshot({path:path.join(work,'swatch-area.png')});
      const changed=structuredClone(accepted.selection); changed.record.name+=' changed';
      await page.fill('#selection',JSON.stringify(changed)); assert.notEqual(await run('inspect'),'');
      assert.equal(await page.isDisabled('#assign'),true);
      assert.deepEqual(errors,[]); assert.deepEqual(external,[]); assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: actual Chromium matches complete native joint-swatch calibration, displays authoritative coefficients and FIT-only J support, retains exact source/selection, binds unchanged geometry and withdraws failed/changed-consent/tampered selections. Synthetic software evidence only; no confidence or empirical textile/fit claim. Artifacts:',work);
      return;
    }
    if (areaProof) {
      const raw=fs.readFileSync(path.join(areaProof,'native-input.json'),'utf8');
      const expected=JSON.parse(fs.readFileSync(path.join(areaProof,'native-report.json'),'utf8'));
      assert.equal(raw,fs.readFileSync(path.join(root,'examples/area-response/identify.json'),'utf8'));
      assert.deepEqual(JSON.parse(raw),expected.input); assert.equal(expected.accepted,true);
      const original=load('synthetic-stock-pattern.json'); await input('patternFile',original);
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      await page.locator('details').filter({has:page.locator('#stripFit')}).evaluate(e=>{e.open=true;});
      await page.setInputFiles('#stripFitRequest',{name:'joint-area.json',mimeType:'application/json',buffer:Buffer.from(raw)});
      assert.equal(await run('stripFit'),'');
      const resultRaw=await download('strip-calibration-report.json'),result=JSON.parse(resultRaw);
      assert.deepEqual(result.calibration,expected);
      assert.equal(await download('strip-calibration-input.json'),raw);
      assert.equal(await download('strip-calibrated-selection.json'),expected.selection_json);
      assert.equal(await page.inputValue('#selection'),expected.selection_json);
      const t=page.locator('table').filter({has:page.locator('caption',{hasText:'Identified directional and physical-area coefficients'})});
      assert.equal(await t.count(),1); assert.equal(await t.locator('tr').count(),7);
      for (const [i,d] of expected.parameter_descriptors.entries())
        assert.deepEqual(await t.locator('tr').nth(i+1).locator('td').allTextContents(),
          [d.label,expected.parameters[i],d.unit,...expected.parameter_bounds[i]].map(String));
      fs.writeFileSync(path.join(work,'area-input.json'),raw,{flag:'wx'});
      fs.writeFileSync(path.join(work,'area-report.json'),resultRaw,{flag:'wx'});
      await page.locator('#outputs').screenshot({path:path.join(work,'area-accepted.png')});
      const unfinished=JSON.parse(raw); unfinished.policy.max_iterations=1;
      await input('stripFitRequest',unfinished);
      assert.equal(await page.locator('a[download="strip-calibrated-selection.json"]').count(),0);
      assert.equal(await run('stripFit'),'');
      const rejected=JSON.parse(await download('strip-calibration-report.json'));
      assert.equal(rejected.calibration.accepted,false); assert.equal(rejected.selection,null);
      assert.equal(await page.isDisabled('#assign'),true);
      await page.setInputFiles('#stripFitRequest',{name:'joint-area.json',mimeType:'application/json',buffer:Buffer.from(raw)});
      assert.equal(await run('stripFit'),'');
      assert.deepEqual(JSON.parse(await download('strip-calibration-report.json')).calibration,expected);
      const bound=await assign(result.selection);
      assert.equal(bound.fabric.material.expected_sha256,result.selection.expected_sha256);
      assert.deepEqual(bound.pieces,original.pieces); assert.deepEqual(bound.seams,original.seams);
      fs.writeFileSync(path.join(work,'area-bound-pattern.json'),await download('pattern.json'),{flag:'wx'});
      assert.deepEqual(errors,[]); assert.deepEqual(external,[]); assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: actual Chromium matches the complete native joint-area report, displays all six authoritative bounds, retains exact inputs/selection, binds without geometry changes and withdraws rejected selections. Synthetic software evidence only; no empirical textile/fit claim. Artifacts:',work);
      return;
    }
    if (purchasingProof) {
      const pattern=load('synthetic-stock-pattern.json'); pattern.pieces=pattern.pieces.slice(0,1);
      pattern.pieces[0].vertices={a:[0,0],b:[40,0],c:[40,100],d:[0,100]};
      await input('patternFile',pattern); await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      const bound=await assign(sheet(0.1,1));
      const options={copies:3,gap_mm:5,edge_margin_mm:5,end_margin_mm:10,seam_allowance_mm:0,maximum_marker_length_m:0.12};
      await input('cutOptions',options); await page.fill('#rollPreview','2');
      assert.equal(await run('cut'),'');
      const planRaw=await download('cut-plan.json'), plan=JSON.parse(planRaw);
      assert.equal(plan.schema,'ftx-roll-cut-plan/2'); assert.deepEqual(plan.rolls.map(r=>r.length_m),[0.12,0.12]);
      assert.equal(plan.rolls.flatMap(r=>r.placements).length,3);
      const svg=await download('roll-1.svg'); assert.match(svg,/data-copy="2"/); assert.doesNotMatch(svg,/data-copy="0"/);
      const quote={offer_id:'synthetic-whole-order',material_id:bound.fabric.material.id,
        material_sha256:bound.fabric.material.expected_sha256,supplier:'Synthetic supplier',sku:'whole-order',
        price:10,quantity:1,unit:'linear_meter',minimum_quantity:0.3,order_increment:0.1,
        currency:'USD',region:'US',quality:'test',terms:'test',observed_on:'2026-10-21',available:true,
        available_quantity:0.4,maximum_continuous_quantity:0.15,source:'test:browser-purchasing',source_sha256:'0'.repeat(64)};
      const market={currency:'USD',region:'US',quality:'test',terms:'test',as_of:'2026-10-21',max_age_days:1,
        require_observed_quantity:true,require_observed_continuous_length:true};
      await input('market',market); await input('quotes',{schema:'ftx-textile-quotes/1',quotes:[quote]});
      assert.equal(await run('price'),'');
      const raw=await download('cut-price.json'), priced=JSON.parse(raw), order=priced.material_orders[0];
      assert.equal(priced.schema,'ftx-cut-procurement/2'); assert.equal(priced.material_orders.length,1);
      assert.deepEqual(order.roll_indices,[0,1]); assert.equal(order.required_length_m,0.24);
      assert.equal(order.required_continuous_length_m,0.12);
      assert.ok(Math.abs(order.least_observed_order.order_quantity-0.3)<1e-12);
      assert.ok(Math.abs(priced.least_observed_independent_order_total-3)<1e-12);
      const t=page.locator('table').filter({has:page.locator('caption',{hasText:'Material order 1 — latest supplier observations'})});
      assert.equal(await t.count(),1); assert.equal(await t.locator('tr').count(),2);
      assert.equal(await t.locator('td').nth(4).textContent(),`${order.least_observed_order.order_quantity} linear_meter`);
      assert.equal(await t.locator('td').nth(5).textContent(),String(order.least_observed_order.order_cost));
      assert.match(await page.textContent('#outputs'),/total 0.24 m, longest continuous segment 0.12 m/);
      assert.match(await page.textContent('#outputs'),/available stock apply once to the combined material order/);
      fs.writeFileSync(path.join(work,'bounded-plan.json'),planRaw,{flag:'wx'});
      fs.writeFileSync(path.join(work,'marker-2.svg'),svg,{flag:'wx'});
      fs.writeFileSync(path.join(work,'whole-order-price.json'),raw,{flag:'wx'});
      fs.writeFileSync(path.join(work,'bound-pattern.json'),await download('pattern.json'),{flag:'wx'});
      await page.screenshot({path:path.join(work,'bounded-purchasing.png'),fullPage:true});
      // A marker choice invalidates only its preview; the whole-order purchasing scope is unchanged.
      await page.fill('#rollPreview','1'); await page.locator('#rollPreview').dispatchEvent('change');
      assert.equal(await page.locator('a[download="roll-1.svg"]').count(),0);
      assert.equal(await download('cut-price.json'),raw);
      assert.equal(await run('cut'),''); assert.match(await download('roll-0.svg'),/data-copy="0"/);
      for (const [field,value,reason] of [['available_quantity',0.2,'insufficient_quantity'],
        ['maximum_continuous_quantity',0.1,'insufficient_continuous_length']]) {
        await input('quotes',{schema:'ftx-textile-quotes/1',quotes:[{...quote,[field]:value}]});
        assert.equal(await page.locator('a[download="cut-price.json"]').count(),0);
        assert.equal(await run('price'),'');
        const refused=JSON.parse(await download('cut-price.json'));
        assert.equal(refused.least_observed_independent_order_total,null);
        assert.equal(refused.material_orders[0].sample.excluded_offers[0].reason,reason);
        assert.equal(await t.locator('td').nth(3).textContent(),`Excluded: ${reason.replaceAll('_',' ')}`);
        assert.equal(await t.locator('td').nth(5).textContent(),'Unknown');
      }
      await input('market',{...market,as_of:'2026-10-22'});
      assert.equal(await page.locator('a[download="cut-price.json"]').count(),0);
      assert.ok(fs.existsSync(native),'Finite-stock pricing replay needs the native materials executable');
      const sourceText=' \r\n'+fs.readFileSync(fixture('synthetic-stock-pattern.json'),'utf8')
        .replace('"sa_mm": 0','"sa_mm": -0.0, "source_label":"café 🧵 literal �", "source_number":18446744073709551615')+'\r\n';
      await page.setInputFiles('#patternFile',{name:'original-pattern.json',mimeType:'application/json',buffer:Buffer.from(sourceText)});
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      assert.equal(await run('bind'),'');
      assert.equal(await download('original-pattern.json'),sourceText,'Valid original Unicode and numeric source bytes stay exact');
      const stockPattern=await download('pattern.json'),stockPatternFile=path.join(work,'finite-price-pattern.json');
      fs.writeFileSync(stockPatternFile,stockPattern,{flag:'wx'});
      const stockRequestFile=fixture('synthetic-stock-request.json'),stockRequest=fs.readFileSync(stockRequestFile,'utf8');
      await page.setInputFiles('#stockRequest',stockRequestFile);assert.equal(await run('stockIdentities'),'');
      const identities=await download('stock-identities.json');
      assert.deepEqual(JSON.parse(identities),JSON.parse(invoke('stock-identities',stockPatternFile,stockRequestFile)));
      assert.equal(await download('stock-identities-pattern.json'),stockPattern);
      assert.equal(await download('stock-identities-stock-request.json'),stockRequest);
      await page.evaluate(()=>{
        window.materialPosts=[];const original=Worker.prototype.postMessage;
        Worker.prototype.postMessage=function(message,...rest){window.materialPosts.push(message.type);return original.call(this,message,...rest);};
      });
      const badSource=Buffer.concat([Buffer.from('{"source":"'),Buffer.from([0xff]),Buffer.from('"}')]);
      for(const bytes of [badSource,Buffer.from('\ufeff'+stockRequest)]) {
        const before=await page.evaluate(()=>window.materialPosts.length);
        await page.setInputFiles('#stockRequest',{name:'invalid-stock.json',mimeType:'application/json',buffer:bytes});
        assert.match(await run('stockIdentities'),/encoded data|encoding|UTF-8|JSON|Unexpected|unexpected/i);
        assert.equal(await page.evaluate(()=>window.materialPosts.length),before,'Malformed source never reaches the worker');
        assert.equal(await page.locator('a[download="stock-identities.json"]').count(),0);
      }
      await page.setInputFiles('#stockRequest',stockRequestFile);assert.equal(await run('stockIdentities'),'');
      assert.equal(await download('stock-identities.json'),identities);
      const original=load('synthetic-stock-pricing.json'),missing={...original,bindings:[]};
      const latest=structuredClone(original);latest.market.as_of='2026-10-21';latest.market.max_age_days=1;
      latest.quotes.quotes.push({...latest.quotes.quotes[0],observed_on:'2026-10-21',available:false});
      for(const [name,pricing,total] of [['complete',original,17],['missing',missing,null],['latest',latest,null]]) {
        const raw=name==='complete'?fs.readFileSync(fixture('synthetic-stock-pricing.json'),'utf8'):JSON.stringify(pricing);
        const pricingFile=path.join(work,`finite-${name}-pricing.json`);fs.writeFileSync(pricingFile,raw,{flag:'wx'});
        await page.setInputFiles('#stockPricing',pricingFile);
        assert.equal(await page.locator('a[download="stock-price.json"]').count(),0);
        assert.equal(await download('stock-identities.json'),identities);
        assert.equal(await run('stockPrice'),'');
        const report=JSON.parse(await download('stock-price.json'));
        assert.deepEqual(report,JSON.parse(invoke('stock-price',stockPatternFile,stockRequestFile,pricingFile)));
        assert.equal(report.least_observed_independent_order_total,total);
        assert.equal(report.execution_authorized,false);
        assert.equal(await download('stock-price-pattern.json'),stockPattern);
        assert.equal(await download('stock-price-stock-request.json'),stockRequest);
        assert.equal(await download('stock-price-pricing.json'),raw);
        const totalTable=page.getByRole('table',{name:'Complete finite-stock order',exact:true});
        assert.equal(await totalTable.locator('td').nth(2).textContent(),total===null?'Unknown':String(total));
        if(name==='latest') {
          assert.equal(report.stocks[0].offers.length,0);
          assert.match(await page.getByRole('table',{name:'hide-001: dated whole-item offers',exact:true}).textContent(),/Excluded: unavailable/);
        }
      }
      await input('stockPricing',{});assert.notEqual(await run('stockPrice'),'');
      assert.equal(await page.locator('a[download="stock-price.json"]').count(),0);
      await page.setInputFiles('#stockPricing',fixture('synthetic-stock-pricing.json'));
      await page.evaluate(()=>{document.getElementById('stockPrice').click();document.getElementById('cancel').click();});
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'));
      assert.equal(await page.locator('a[download="stock-price.json"]').count(),0);
      assert.equal(await run('stockPrice'),'');await page.locator('#stockRequest').dispatchEvent('change');
      assert.equal(await page.locator('a[download="stock-price.json"]').count(),0);
      assert.equal(await page.locator('a[download="stock-identities.json"]').count(),0);
      assert.equal(await run('stockIdentities'),'');
      assert.equal(await run('stock'),'');
      const first=JSON.parse(await download('finite-stock-plan.json'));
      assert.deepEqual(first,JSON.parse(invoke('stock-plan',stockPatternFile,stockRequestFile)));
      assert.equal(await download('original-stock-pattern.json'),stockPattern);
      assert.equal(await download('original-stock-request.json'),stockRequest);
      const residual=await download('residual-stock-request.json'),residualFile=path.join(work,'adopted-stock.json');
      fs.writeFileSync(residualFile,residual,{flag:'wx'});
      assert.deepEqual(JSON.parse(residual),JSON.parse(invoke('stock-residual',stockPatternFile,stockRequestFile)));
      assert.equal(await page.locator('#selectedStockNote').isVisible(),false);
      await page.getByRole('button',{name:'Use planned remaining stock',exact:true}).click();
      assert.equal(await download('selected-stock-request.json'),residual);
      assert.equal(await page.locator('a[download="finite-stock-plan.json"]').count(),0);
      assert.equal(await page.locator('a[download="stock-identities.json"]').count(),0);
      assert.equal(await page.locator('#stockRequest').inputValue(),'');
      assert.equal(await run('stock'),'');
      const second=JSON.parse(await download('finite-stock-plan.json'));
      assert.deepEqual(second,JSON.parse(invoke('stock-plan',stockPatternFile,residualFile)));
      assert.equal(await download('original-stock-request.json'),residual);
      assert.equal(second.hardware_execution_authorized,false);
      assert.equal(first.markers[0].placements.length,2);assert.equal(second.markers[0].placements.length,2);
      for(const a of first.markers[0].placements)for(const b of second.markers[0].placements) {
        const x=a.bounds_mm,y=b.bounds_mm;
        assert.ok(x[2]<=y[0]||y[2]<=x[0]||x[3]<=y[1]||y[3]<=x[1],'Second planned job cannot reuse consumed rectangles');
      }
      assert.equal(JSON.parse(await download('residual-stock-request.json')).stocks[0].occupied_mm.length,4);
      assert.equal(await run('stockIdentities'),'');
      assert.deepEqual(JSON.parse(await download('stock-identities.json')),JSON.parse(invoke('stock-identities',stockPatternFile,residualFile)));
      assert.equal(await run('stockPrice'),'');
      const stalePrice=JSON.parse(await download('stock-price.json'));
      assert.deepEqual(stalePrice,JSON.parse(invoke('stock-price',stockPatternFile,residualFile,fixture('synthetic-stock-pricing.json'))));
      assert.equal(stalePrice.least_observed_independent_order_total,null);
      assert.match(stalePrice.stocks[0].binding_refusal.message,/stock snapshot changed/);
      assert.match(await page.textContent('#outputs'),/old offer binding cannot price/);
      await page.setInputFiles('#stockRequest',stockRequestFile);
      assert.equal(await page.locator('#selectedStockNote').isVisible(),false);
      assert.equal(await page.locator('a[download="selected-stock-request.json"]').count(),0);
      assert.equal(await page.getByRole('button',{name:'Use planned remaining stock',exact:true}).count(),0);
      assert.equal(await run('stockPrice'),'');
      assert.equal(JSON.parse(await download('stock-price.json')).least_observed_independent_order_total,17);
      await page.click('#clearStockRequest');assert.equal(await page.isDisabled('#stock'),true);
      assert.equal(await page.isDisabled('#stockPrice'),true);
      assert.equal(await page.locator('a[download="stock-price.json"]').count(),0);
      await input('patternFile',{schema:'fabric-pattern/1',pieces:[]});
      assert.equal(await page.locator('a[download="stock-identities.json"]').count(),0);
      assert.deepEqual(errors,[]); assert.deepEqual(external,[]); assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: real Chromium preserves exact Unicode/numeric sources and refuses malformed UTF-8/BOM before worker dispatch; renders native-equal orders, identities/prices and a disjoint residual-stock second job. Manual replacement, clear, stale-price/source withdrawal, cancellation and same-origin HTTP/blob GET checks pass. Synthetic software evidence only; no live purchasing, physical cuts, optimal nesting or machine claim. Artifacts:',work);
      return;
    }
    if (compressionProof) {
      const preparation=load('synthetic-compression.json'); preparation.pressure_pa=0;
      // Only this invented specimen has branch-independent reference observations. Real source
      // restrictions must never be removed to obtain acceptance.
      for (const q of Object.values(preparation.material.properties)) delete q.conditions.loading_branch;
      const stack={schema:'ftx-compression-stack/1',gap_m:0.020,reference_area_m2:0.25,
        direction:'loading',allow_estimates:true,layers:[{id:'layer',preparation}]};
      const entry=structuredClone(stack); entry.gap_m=0.010; entry.direction='unloading';
      const p=entry.layers[0].preparation; p.pressure_pa=500; p.loading_branch='unloading-after-500';
      for (const sample of p.samples) for (const q of Object.values(sample.properties)) q.conditions.loading_branch=p.loading_branch;
      for (const q of Object.values(p.invariants)) q.conditions.loading_branch=p.loading_branch;
      const change={entry,transitions:{layer:{source:'synthetic',evidence:'estimate',
        method:'Invented matched reversible branch pair after a 500 Pa peak; software verification only',
        conditions:{specimen:p.specimen,conditioning:p.conditioning,from_loading_branch:'loading',
          to_loading_branch:p.loading_branch,pressure_pa:'500'}}}};
      const hold=gap_m=>({seconds:10,gap_m,interface_resistance_m2_k_w:[],inside_c:40,outside_c:0,
        inside_resistance_m2_k_w:0,outside_resistance_m2_k_w:0});
      const setup={stack,cells_per_layer:1,initial_temperature_c:[0],
        thermal_evidence:'Synthetic constant storage and explicit reservoirs/films; no work-to-heat conversion'};
      const cycle={schema:'ftx-compressed-thermal-history/2',setup,
        legs:[{holds:[hold(0.010)]},{branch_change:change,holds:[hold(0.020)]}]};
      const pattern=load('synthetic-stock-pattern.json'); await input('patternFile',pattern);
      await page.waitForFunction(()=>!document.getElementById('bind').disabled);
      await page.setInputFiles('#compressionRequest',fixture('synthetic-compression.json'));
      await page.selectOption('#steadySource','stack');
      assert.equal(await run('pressure'),'');
      assert.match(await page.innerText('#pressureState'),/250 Pa · interpolated/);
      await page.click('#pressureHeat');assert.equal(await page.inputValue('#steadySource'),'selection');
      for(const [key,value] of Object.entries({Area:'1',Inside:'40',Outside:'20',InsideFilm:'0',OutsideFilm:'0'}))
        await page.fill('#steady'+key,value);
      await page.setViewportSize({width:390,height:844});
      for(const pressure of [0,500]){
        await page.click('#pressureReturn');
        await page.selectOption('#pressureChoice',String(pressure));
        assert.equal(await page.inputValue('#selection'),'');
        assert.ok(await page.isDisabled('#thermalSteady'));
        assert.equal(await page.locator('a[download="thermal-steady-report.json"]').count(),0);
        assert.equal(await run('pressure'),'');
        const report=JSON.parse(await download('pressure-conditioned-material.json'));
        const request=path.join(work,'pressure-'+pressure+'.json');
        fs.writeFileSync(request,await download('compression-request.json'),{flag:'wx'});
        if(index>=0)assert.deepEqual(report,JSON.parse(invoke('pressure-condition',request)));
        assert.equal(report.input.pressure_pa,pressure);assert.equal(report.interpolated,false);
        assert.equal(await page.inputValue('#selection'),report.selection_json);
        assert.ok(await page.locator('#pressureTrial').evaluate(el=>el.scrollWidth<=el.clientWidth+1));
        await page.click('#pressureHeat');assert.equal(await run('thermalSteady'),'');
        const heat=JSON.parse(await download('thermal-steady-report.json'));
        assert.equal(heat.state.flux_w_m2,pressure===0?40:80);
        assert.ok((await download('thermal-steady-request.json')).includes(report.selection_json));
        // Rust's steady replay sorts keys. The original content lock must survive.
        assert.deepEqual(JSON.parse(await download('thermal-steady-layer-1.json')),report.selection);
        if(pressure===0)await page.click('#steadyKeep');
      }
      assert.match(await page.innerText('#steadyDifference'),/0 Pa · 20 mm[\s\S]*500 Pa · 1 cm/);
      assert.match(await download('thermal-steady-changes.csv'),/Heat flux \(W\/m²\),40,80,40,/);
      await page.selectOption('#pressureChoice','custom');await page.fill('#pressureTarget','520');
      assert.match(await run('pressure'),/extrapolation/);
      assert.ok(await page.isDisabled('#assign'));assert.ok(await page.isDisabled('#thermalSteady'));
      assert.equal(await page.locator('a[download="pressure-conditioned-selection.json"]').count(),0);
      assert.match(await page.innerText('#steadyReferenceLabel'),/0 Pa · 20 mm/);
      await page.click('#steadyForget');await page.setViewportSize({width:1280,height:900});
      await page.fill('#compressionLayer','layer');
      assert.equal(await page.isVisible('#pressureTrial'),false);
      const upload=async request=>{
        const raw=' '+JSON.stringify(request).replace('"reference_area_m2":0.25','"reference_area_m2":0.2500')+'\n';
        await page.setInputFiles('#compressionRequest',{name:'history.json',mimeType:'application/json',buffer:Buffer.from(raw)});
        return raw;
      };
      const stackInput=await upload({...stack,gap_m:0.015}); assert.equal(await run('pressure'),'');
      const preparedStack=JSON.parse(await download('compression-stack-report.json'));
      if(index>=0) {
        const file=path.join(work,'stack-request.json');
        fs.writeFileSync(file,stackInput,{flag:'wx'});
        assert.deepEqual(preparedStack,JSON.parse(invoke('compression-stack',file)),'native/browser stack');
      }
      assert.equal(preparedStack.schema,'ftx-compression-stack-report/1');
      assert.ok(Math.abs(preparedStack.pressure_pa-250)<1e-9);
      assert.equal(await download('compression-layer-1-selection.json'),preparedStack.layers[0].conditioned.selection_json);
      let selected;
      for (const adaptive of [false,true]) for (const version of [1,2]) {
        const request=structuredClone(version===1?{schema:'ftx-compressed-thermal-history/1',setup,holds:[hold(0.010)]}:cycle);
        if(adaptive) request.adaptive={absolute_temperature_tolerance_k:1e-6,absolute_heat_tolerance_j_m2:1e-4,
          relative_tolerance:0,min_step_s:0.00001,max_step_s:10,max_trials:10000,max_cell_solves:262144};
        const original=await upload(request); assert.equal(await run('pressure'),'');
        const raw=await download('compression-thermal-report.json'), report=JSON.parse(raw);
        assert.equal(await page.locator('a[download="compression-stack-report.json"]').count(),0);
        assert.equal(report.schema,`ftx-compressed-thermal-history-report/${version}`);
        assert.equal(report.steps.length,version); assert.equal(await download('compression-request.json'),original);
        const t=page.locator('table').filter({has:page.locator('caption',{hasText:'Compression and heat history — chronological holds'})});
        assert.equal(await t.locator('tr').count(),version+1);
        let temperature=0, chargedCells=0;
        for (const [i,step] of report.steps.entries()) {
          const resistance=[0.25,0.5][i];
          if(adaptive) {
            temperature=20+(temperature-20)*Math.exp(-40/(100*resistance));
            assert.ok(Math.abs(step.temperature_c[0]-temperature)<0.01);
            const d=step.integration;
            assert.ok(d.max_accepted_error_ratio<=1); assert.ok(d.accepted_substeps>2);
            chargedCells+=d.cell_solves; assert.equal(d.cumulative_cell_solves,chargedCells);
            assert.ok(Math.abs(step.cumulative_stored_change_j-25*step.temperature_c[0])<1e-8);
            assert.ok(Math.abs(step.cumulative_heat_balance_error_j)<1e-8);
            const diagnostics=page.locator('table').filter({has:page.locator('caption',{hasText:'Adaptive thermal integration — local estimates and charged work'})});
            assert.deepEqual(await diagnostics.locator('tr').nth(i+1).locator('td').allTextContents(),
              [step.elapsed_s,d.accepted_substeps,d.rejected_trials,d.cell_solves,d.cumulative_cell_solves,d.max_accepted_error_ratio].map(String));
          } else {
            temperature=(10*temperature+2/resistance*40)/(10+4/resistance);
            assert.ok(Math.abs(step.temperature_c[0]-temperature)<1e-10);
            assert.ok(Math.abs(step.cumulative_stored_change_j-25*temperature)<1e-9);
            assert.ok(Math.abs(step.cumulative_heat_balance_error_j)<1e-9);
            assert.equal(step.integration,undefined);
          }
          assert.ok(Math.abs(step.cumulative_external_work_j-[0.625,0][i])<1e-10);
          assert.equal(step.elapsed_s,(i+1)*10); assert.equal(step.reference_mass_kg,0.025);
          assert.equal(await t.locator('tr').nth(i+1).locator('td').nth(3).textContent(),String(step.temperature_c[0]));
        }
        if(version===2) {assert.equal(report.transitions.length,1);assert.equal(report.transitions[0].before_hold,1);}
        selected=report.final_compression.layers[0].conditioned.selection_json;
        assert.equal(await download('compression-layer-1-selection.json'),selected);
        assert.equal(await page.inputValue('#selection'),selected);
        assert.match(await page.textContent('#outputs'),/External mechanical work is separate from sensible heat/);
        const prefix=adaptive?'adaptive-':'';
        const requestFile=path.join(work,`${prefix}history-v${version}-request.json`);
        fs.writeFileSync(requestFile,original,{flag:'wx'});
        fs.writeFileSync(path.join(work,`${prefix}history-v${version}-report.json`),raw,{flag:'wx'});
        if(index>=0) assert.deepEqual(report,JSON.parse(invoke('thermal-compression',requestFile)),
          `native/browser ${prefix}history v${version}`);
        if(adaptive && version===2) {
          const limited=structuredClone(request); limited.adaptive.max_cell_solves=report.steps[0].integration.cell_solves;
          await upload(limited); assert.notEqual(await run('pressure'),'');
          assert.equal(await page.locator('a[download="compression-layer-1-selection.json"]').count(),0);
          assert.equal(await page.isDisabled('#assign'),true);
          await upload(request); assert.equal(await run('pressure'),'');
          assert.equal(await download('compression-thermal-report.json'),raw);
        }
      }
      await page.click('#assign'); assert.equal(await run('bind'),'');
      const bound=JSON.parse(await download('pattern.json'));
      assert.deepEqual(bound.pieces,pattern.pieces);
      assert.equal(bound.fabric.material.expected_sha256,JSON.parse(selected).expected_sha256);
      fs.writeFileSync(path.join(work,'history-bound-pattern.json'),await download('pattern.json'),{flag:'wx'});
      await page.screenshot({path:path.join(work,'compression-history.png'),fullPage:true});
      await page.fill('#compressionLayer','missing');
      assert.equal(await page.locator('a[download="compression-thermal-report.json"]').count(),0);
      assert.equal(await page.isDisabled('#assign'),true);
      assert.match(await run('pressure'),/layer ID/);
      await page.fill('#compressionLayer','layer');
      for (const mutate of [
        r=>{r.legs[1].branch_change.transitions={};},
        r=>{r.legs[1].holds[0].outside_c=-300;},
        r=>{r.legs[1].branch_change.heat_fraction=0.9;}
      ]) {
        const bad=structuredClone(cycle); mutate(bad); await upload(bad);
        assert.notEqual(await run('pressure'),'');
        assert.equal(await page.locator('a[download="compression-thermal-report.json"]').count(),0);
        assert.equal(await page.locator('a[download="compression-layer-1-selection.json"]').count(),0);
        assert.equal(await page.isDisabled('#assign'),true);
      }
      assert.deepEqual(errors,[]); assert.deepEqual(external,[]); assert.ok(methods.every(m=>m==='GET'));
      console.log('PASS: real Chromium runs fixed and adaptive heat in both compression history versions, matches independent RC answers, displays native local-error/work diagnostics, retains exact source and selections, binds without geometry changes and refuses aggregate exhaustion/missing links/late heat/unknown fields. Synthetic software evidence, no global-error, measured textile/contact/fit claim. Artifacts:',work);
      return;
    }
    if (outfitProof) {
      const drafts = JSON.parse(fs.readFileSync(path.join(root,'tests/fixtures/oracle/pattern/drafts.json'),'utf8')).cases;
      const request = load('synthetic-joint-outfit.json'), fabric = request.garments[0].pattern.fabric;
      for (const [i,id] of ['zouave_bolero-920','zouave_trousers-920'].entries()) {
        request.garments[i].id = ['jacket','trousers'][i];
        request.garments[i].pattern = structuredClone(drafts.find(c => c.id === id).input.pattern);
        request.garments[i].pattern.fabric = structuredClone(fabric);
      }
      request.interfaces = [];
      const original = JSON.stringify(request);
      await input('patternFile',request);
      await page.waitForFunction(() => /^outfit (complete|refused)/.test(document.getElementById('status').textContent));
      assert.equal(await page.locator('#error').isVisible(),false,await page.textContent('#error'));
      assert.match(await page.textContent('#patternName'),/2 garments in one composed outfit/);
      assert.equal(await page.isChecked('#selfContact'),true); assert.equal(await page.isDisabled('#selfContact'),true);
      assert.equal(await download('outfit-request.json'),original);
      const raw = await download('outfit-pattern.json'), pattern = JSON.parse(raw);
      const casings = pattern.meta.solved.elastic_casings, source = request.garments[1].pattern.meta;
      assert.equal(casings.length,1); assert.ok(casings[0].instance.startsWith('trousers::'));
      assert.ok(casings[0].load_instances.length > 0 && casings[0].load_instances.every(i => i.startsWith('trousers::')));
      assert.equal(casings[0].relaxed_m,(source.solved.elastic_cut_mm-source.style.elastic_overlap)*0.001);
      fs.writeFileSync(path.join(work,'outfit-pattern.json'),raw,{flag:'wx'});
      fs.writeFileSync(path.join(work,'outfit-request.json'),original,{flag:'wx'});
      await page.screenshot({path:path.join(work,'drafted-outfit-import.png'),fullPage:true});

      const simple=load('synthetic-joint-outfit.json'),transition=load('kanat-ozdil-2026-denim-1-treatment.json');
      await input('patternFile',simple);
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('outfit complete'));
      const composition=await download('outfit-composition.json');
      await page.fill('#selection',JSON.stringify(transition.before));assert.equal(await run('inspect'),'');
      await page.selectOption('#target','@outfit');await page.click('#assign');assert.equal(await run('bind'),'');
      const before=await download('pattern.json'),ids=JSON.parse(before).pieces.map(piece=>piece.id);
      const treatment={schema:'ftx-pattern-treatment/1',mode:'treat',transitions:{launder:transition},
        pieces:Object.fromEntries(ids.map(id=>[id,'launder']))};
      await input('treatmentRequest',treatment);assert.equal(await run('treatment'),'');
      const derived=await download('treat-pattern.json');
      await page.click('#useTreatment');
      assert.match(await page.textContent('#patternName'),/Derived treatment pattern/);
      assert.equal(await page.isChecked('#selfContact'),true);assert.equal(await page.isDisabled('#selfContact'),true);
      assert.equal(await page.locator('#patternFile').evaluate(e=>e.files.length),0);
      assert.deepEqual(await page.locator('#target option').evaluateAll(options=>options.slice(1).map(o=>o.value)),
        ['@outfit','@garment:0','@garment:1',...ids]);
      assert.equal(await page.locator('a[download="treat-pattern.json"]').count(),0);
      assert.equal(await run('bind'),'');
      const rebound=await download('pattern.json'),bindings=JSON.parse(await download('material-bindings.json'));
      assert.ok(bindings.pieces.every(piece=>piece.material_id===transition.after.id));
      assert.equal(bindings.drape_materials_with_self_contact.ready,false);
      assert.equal(await download('outfit-request.json'),JSON.stringify(simple));
      assert.equal(await download('outfit-composition.json'),composition);
      for(const [name,raw] of [['treatment-source-pattern.json',before],['treatment-request.json',JSON.stringify(treatment)],
        ['treated-outfit-pattern.json',derived],['rebound-treated-outfit.json',rebound]])
        fs.writeFileSync(path.join(work,name),raw,{flag:'wx'});
      await page.screenshot({path:path.join(work,'treated-outfit-adopted.png'),fullPage:true});
      await input('patternFile',simple);
      await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('outfit complete'));
      assert.match(await page.textContent('#patternName'),/2 garments in one composed outfit/);
      assert.deepEqual(errors,[]); assert.deepEqual(external,[]); assert.ok(methods.every(m => m==='GET'));
      console.log('PASS: real Chromium imports drafted bolero/trousers and adopts/rebinds a treated synthetic outfit with original correspondence, required self-contact and a reset file chooser; no errors or uploads. Measured dimensional transition on synthetic flat geometry only; no drape, sewn-treatment or fit claim. Artifacts:',work);
      return;
    }
    if (stripProof) {
      const sha = bytes => createHash('sha256').update(bytes).digest('hex');
      const manifest = JSON.parse(fs.readFileSync(path.join(stripProof,'manifest.json'),'utf8'));
      assert.match(manifest.source_commit,/^[a-f0-9]{40}$/);
      assert.match(manifest.binary_sha256,/^[a-f0-9]{64}$/);
      for (const [file, digest] of Object.entries(manifest.inputs))
        assert.equal(sha(fs.readFileSync(path.join(root,file))),digest,`Changed native input: ${file}`);
      const reference = name => {
        const raw = fs.readFileSync(path.join(stripProof,name));
        assert.equal(sha(raw),manifest.reports[name],`Changed native report: ${name}`);
        return JSON.parse(raw);
      };
      const retain = (name, raw) => fs.writeFileSync(path.join(work,name),raw,{flag:'wx'});
      await page.fill('#query','mit.raw-2013.');
      assert.equal(await run('search'),'');
      assert.equal(await page.locator('#catalog option').count(),52);
      const acquisition = path.join(root,'crates/ftx-pattern/src/material_catalog/knit-strip-measurements.json');
      await page.locator('details').filter({has:page.locator('#stripAcquisition')}).evaluate(e => {e.open=true;});
      await page.setInputFiles('#stripAcquisitionRequest',acquisition);
      assert.equal(await run('stripAcquisition'),'');
      const acquiredRaw = await download('strip-acquisition-report.json'), acquired = JSON.parse(acquiredRaw);
      assert.deepEqual(acquired,reference('acquisition.json'));
      assert.equal(await download('strip-acquisition-input.json'),fs.readFileSync(acquisition,'utf8'));
      assert.equal(acquired.curves.length,9); assert.equal(acquired.curves[0].observations.length,916);
      assert.equal(acquired.curves[0].observations.at(-1).branch,'unloading');
      assert.equal(acquired.transverse_curves.length,9); assert.equal(acquired.selection,undefined);
      assert.match(await page.locator('#outputs').textContent(),/not converted to widths, local strains or Poisson ratios/);
      retain('acquisition.json',acquiredRaw);
      await page.setInputFiles('#patternFile',fixture('synthetic-sewing-pattern.json'));
      await page.waitForFunction(() => document.getElementById('patternName').textContent.includes('Original retained'));
      await page.selectOption('#calibrationMode','clamped_strip');
      await page.setInputFiles('#calibrationRequest',fixture('synthetic-clamped-strip.json'));
      for (const admission of [false,true]) {
        await page.setChecked('#calibrationEstimates',admission);
        assert.equal(await page.isDisabled('#assign'),true);
        assert.equal(await page.locator('a[download="material-calibration.json"]').count(),0);
        assert.equal(await run('calibrate'),'');
        const raw = await download('material-calibration.json'), report = JSON.parse(raw);
        const expected = reference(admission ? 'admitted.json' : 'denied.json');
        for (const field of ['calibration','selection','selection_json']) assert.deepEqual(report[field],expected[field],field);
        assert.equal(report.calibration.accepted,true); assert.equal(report.calibration.domain_replay_verified,true);
        assert.equal(report.calibration.fit.components,12); assert.equal(report.calibration.check.components,2);
        assert.equal(report.selection.allow_estimates,admission);
        assert.equal(report.material.capabilities.mechanical_coefficients.ready,false);
        assert.equal(await download('calibration-input.json'),fs.readFileSync(fixture('synthetic-clamped-strip.json'),'utf8'));
        assert.equal(await download('calibrated-selection.json'),report.selection_json);
        assert.equal(await page.inputValue('#selection'),report.selection_json);
        for (const caption of ['Clamped strip observations — independent partitions',
          'Identified orthotropic sheet coefficients','Actual strip geometry and declared width comparison',
          'Actual refined strip predictions and observation residuals'])
          assert.equal(await page.locator('caption').filter({hasText:caption}).count(),1);
        const observed = page.locator('table').filter({has:page.locator('caption',{
          hasText:'Clamped strip observations — independent partitions'})});
        for (const [i,key] of ['fit','check'].entries()) {
          const q = report.calibration[key];
          assert.deepEqual(await observed.locator('tr').nth(i+1).locator('td').allTextContents(),
            [key.toUpperCase(),q.components,q.rms_scaled,q.peak_scaled].map(String));
        }
        await page.click('#assign'); assert.equal(await run('bind'),'');
        const bound = JSON.parse(await download('pattern.json')), original = load('synthetic-sewing-pattern.json');
        assert.deepEqual(bound.pieces,original.pieces); assert.deepEqual(bound.seams,original.seams);
        assert.equal(bound.fabric.material.expected_sha256,report.selection.expected_sha256);
        const binding = JSON.parse(await download('material-bindings.json'));
        assert.equal(binding.geometry_changed,false); assert.equal(binding.drape_materials_with_self_contact.ready,false);
        retain(`accepted-${admission}.json`,raw); retain(`pattern-${admission}.json`,await download('pattern.json'));
      }
      // The dedicated input takes estimate policy from its file, independently of the generic checkbox.
      await page.setChecked('#calibrationEstimates',false);
      await page.setInputFiles('#stripFitRequest',fixture('synthetic-clamped-strip.json'));
      assert.equal(await run('stripFit'),'');
      const dedicatedRaw = await download('strip-calibration-report.json'), dedicated = JSON.parse(dedicatedRaw);
      for (const field of ['calibration','selection','selection_json'])
        assert.deepEqual(dedicated[field],reference('admitted.json')[field],`Dedicated strip ${field}`);
      assert.equal(await download('strip-calibration-input.json'),fs.readFileSync(fixture('synthetic-clamped-strip.json'),'utf8'));
      assert.equal(await download('strip-calibrated-selection.json'),dedicated.selection_json);
      assert.equal(await page.inputValue('#selection'),dedicated.selection_json);
      assert.equal(await page.isDisabled('#assign'),false);
      retain('dedicated-strip.json',dedicatedRaw);
      const nonlinearInput = path.join(root,'examples/strip-identification/synthetic-nonlinear-calibration.json');
      await page.setInputFiles('#stripFitRequest',nonlinearInput);
      assert.equal(await run('stripFit'),'');
      const nonlinearRaw = await download('strip-calibration-report.json'), nonlinear = JSON.parse(nonlinearRaw);
      for (const field of ['calibration','selection','selection_json'])
        assert.deepEqual(nonlinear[field],reference('nonlinear.json')[field],`Nonlinear strip ${field}`);
      assert.equal(nonlinear.calibration.accepted,true);
      assert.equal(await download('strip-calibration-input.json'),fs.readFileSync(nonlinearInput,'utf8'));
      assert.equal(await download('strip-calibrated-selection.json'),nonlinear.selection_json);
      const coefficients = page.locator('table').filter({has:page.locator('caption',{
        hasText:'Identified nonlinear shape scales and coupling'})});
      for (const [i,d] of nonlinear.calibration.parameter_descriptors.entries())
        assert.deepEqual(await coefficients.locator('tr').nth(i+1).locator('td').allTextContents(),
          [d.label,nonlinear.calibration.parameters[i],d.unit,...nonlinear.calibration.input.parameter_bounds[i]].map(String));
      assert.match(await page.locator('#outputs').textContent(),/does not identify the curve shapes or impose area preservation/);
      retain('nonlinear-strip.json',nonlinearRaw);
      await page.screenshot({path:path.join(work,'accepted.png'),fullPage:true});
      const unfinished = load('synthetic-clamped-strip.json'); unfinished.policy.max_iterations=1;
      await input('stripFitRequest',unfinished);
      assert.equal(await page.isDisabled('#assign'),true);
      assert.equal(await page.locator('a[download="strip-calibrated-selection.json"]').count(),0);
      await input('calibrationRequest',unfinished);
      assert.equal(await page.isDisabled('#assign'),true);
      assert.equal(await page.locator('a[download="calibrated-selection.json"]').count(),0);
      assert.equal(await run('calibrate'),'');
      const unfinishedRaw = await download('material-calibration.json'), rejected = JSON.parse(unfinishedRaw);
      assert.equal(rejected.calibration.accepted,false); assert.ok(rejected.calibration.reasons.length>0);
      assert.ok(rejected.calibration.starts.length>0); assert.equal(rejected.selection_json,null);
      assert.equal(await page.isDisabled('#assign'),true);
      assert.equal(await page.locator('a[download="calibrated-selection.json"]').count(),0);
      assert.match(await page.locator('#outputs').textContent(),/NOT ACCEPTED/);
      retain('unaccepted.json',unfinishedRaw);
      await page.screenshot({path:path.join(work,'unaccepted.png'),fullPage:true});
      const exhausted = load('synthetic-clamped-strip.json'); exhausted.policy.max_forward_solves=1;
      await input('calibrationRequest',exhausted);
      assert.equal(await page.locator('a[download="material-calibration.json"]').count(),0);
      assert.match(await run('calibrate'),/budget/i);
      assert.equal(await page.isDisabled('#assign'),true);
      assert.equal(await page.locator('a[download="calibrated-selection.json"]').count(),0);
      assert.deepEqual(errors,[]); assert.deepEqual(external,[]); assert.ok(methods.every(m => m==='GET'));
      const fingerprint = {native:manifest,browser:browser.version(),node:process.version,files:{}};
      for (const file of ['web/pkg/ftx_wasm_bg.wasm','web/pkg/ftx_wasm.js','web/materials-page.js',
        'web/materials-worker.js','web/materials.html','tools/check_materials_web.cjs'])
        fingerprint.files[file]=sha(fs.readFileSync(path.join(root,file)));
      retain('fingerprint.json',JSON.stringify(fingerprint,null,2));
      console.log('PASS: real Chromium source acquisitions, complete native strip equality under both estimate policies, exact downloads, frozen pattern binding, unaccepted diagnostics, budget refusal and stale-result withdrawal.');
      console.log('Strip-only lane; no measured textile, garment fit, benchmark or full workbench claim. Artifacts:',work);
      return;
    }
    // The largest supported sensor worksheet, including one missing and one out-of-limit reading.
    const sensorRun={...load('nist-7282-transient.json'),steps:64,record_every:1};
    const expectedHeat=JSON.parse(invoke('thermal-transient',write('sensor.json',sensorRun)));
    await page.setViewportSize({width:390,height:844});
    await input('thermalRequest',sensorRun);
    await page.click('#historyCheck summary');await page.check('#historyCheckEnabled');
    for(const [key,value] of Object.entries({Specimen:'Synthetic trial',Method:'Practice',Cell:'8',
      Steps:Array.from({length:64},(_,i)=>i+1).join(' '),Count:'50',Limit:'0.5'}))await page.fill('#historyCheck'+key,value);
    assert.equal(await run('thermalHistory'),'');
    const predicted=JSON.parse(await download('thermal-history-prediction.json'));
    assert.deepEqual(predicted.targets.map(t=>t.prediction),expectedHeat.trace.slice(1).map(t=>t.temperature_c[7]));
    const worksheet=(await download('thermal-history-readings.csv')).trim().split(/\r?\n/);
    assert.equal(worksheet.length,3201);
    const pasted=worksheet.map((row,i)=>i?row+(i===10?'?':i===3200?55:predicted.targets[Math.floor((i-1)/50)].prediction):row)
      .join('\n').replaceAll(',','\t');
    await page.click('#thermalHistoryResult .coupon-check summary');
    await page.fill('#historyCheckTable',pasted);await page.click('#historyCheckApply');await page.click('#historyCheckCompare');
    const measured=JSON.parse(await download('thermal-history-comparison.json'));
    assert.equal(measured.frozen_request_json,predicted.frozen_request_json);
    assert.deepEqual([measured.coverage.within,measured.coverage.outside,measured.coverage.missing],[3198,1,1]);
    assert.ok(await page.isChecked('#historyCheckExceptions'));
    const shown=page.locator('#thermalHistoryResult .coupon-check tr:has(td)');
    assert.equal(await shown.count(),2);
    await page.uncheck('#historyCheckExceptions');
    assert.equal(await shown.count(),3200);
    assert.deepEqual(JSON.parse(await download('thermal-history-comparison.json')),measured);
    await page.fill('#historyCheckTable',pasted.replace('8\t1\t0.5','8\t2\t0.5'));await page.click('#historyCheckApply');
    assert.equal(await page.locator('a[download="thermal-history-comparison.json"]').count(),0);
    assert.ok(await page.isDisabled('#historyCheckCompare'));
    const plate={...sensorRun,area_m2:0.04,steps:19,record_every:5};
    const plateHeat=JSON.parse(invoke('thermal-transient',write('plate.json',plate)));
    await input('thermalRequest',plate);
    await page.fill('#historyCheckSteps','5 19');await page.fill('#historyCheckCount','1');
    for(const face of ['inside','outside'])for(const field of ['heat_w','flux_w_m2','mean_flux_w_m2']){
      const key=face+'_'+field,mean=field==='mean_flux_w_m2',power=field==='heat_w';
      await page.selectOption('#historyCheckQuantity',key);
      assert.ok(await page.isHidden('#historyCheckCell'));
      assert.equal(await page.isVisible('#historyCheckMean'),mean);
      assert.equal(await page.inputValue('#historyCheckLimit'),'');
      assert.equal(await page.inputValue('#historyCheckWidth'),'');
      assert.equal(await page.locator('a[download="thermal-history-comparison.json"]').count(),0);
      await page.fill('#historyCheckLimit','0.1');await page.fill('#historyCheckWidth','0.01');
      assert.equal(await run('thermalHistory'),'');
      const plan=JSON.parse(await download('thermal-history-prediction.json'));
      const readings=[plateHeat.trace[1][key],plateHeat.trace.at(-1)[key]];
      assert.deepEqual(plan.targets.map(t=>t.prediction),readings);
      assert.equal(plan.plan.unit,power?'W':'W/m²');
      await page.selectOption('#historyBoundary',field);
      const samples=page.locator('#thermalHistoryResult .history-samples');
      assert.ok(await samples.evaluate(t=>t.parentElement.scrollWidth<=t.parentElement.clientWidth));
      const column=face==='inside'?2:3;
      const reading=samples.locator('tbody tr').last().locator('td').nth(column);
      assert.equal(await reading.getAttribute('title'),await samples.locator('th').nth(column).textContent());
      assert.equal(Number(await reading.textContent()),readings[1]);
      if(mean){
        assert.deepEqual(plan.targets.map(t=>t.interval_start_seconds),[0,7.5]);
        assert.match(await page.textContent('#thermalHistoryResult'),/7\.5–9\.5/);
      }
      const sheet=(await download('thermal-history-readings.csv')).trim().split(/\r?\n/);
      assert.deepEqual(sheet,['face,area_m2,step,'+(mean?'start_s,end_s':'time_s')+',repeat,'+(power?'power_W':'flux_W_m2'),
        face+',0.04,5,'+(mean?'0,':'')+'2.5,1,',face+',0.04,19,'+(mean?'7.5,':'')+'9.5,1,']);
      await page.click('#thermalHistoryResult .coupon-check summary');
      await page.fill('#historyCheckTable',sheet.map((row,i)=>i?row+readings[i-1]:row).join('\n'));
      await page.click('#historyCheckApply');await page.click('#historyCheckCompare');
      const compared=JSON.parse(await download('thermal-history-comparison.json'));
      assert.equal(compared.coverage.within,2);assert.equal(compared.independent_readings_declared,false);
    }
    await page.selectOption('#historyCheckQuantity','cell_centre_temperature');
    assert.ok(await page.isVisible('#historyCheckCell'));
    assert.equal(await page.locator('a[download="thermal-history-prediction.json"]').count(),0);
    await page.uncheck('#historyCheckEnabled');await page.setViewportSize({width:1280,height:900});
    await page.fill('#query','cotton'); assert.equal(await run('search'), '');
    assert.ok(await page.locator('#catalog option').count() > 0);
    // Only the common temperature interval can supply a heat-storage evaluation.
    const thermalPanel=page.locator('#thermalSources');
    const points=thermalPanel.locator('a[href="#thermalPointTemperature"]');
    const sample=load('synthetic-variable-thermal.json').layers[0];
    const {conductivity,specific_heat}=sample.record.thermal_response;
    specific_heat.points[0].temperature_c=10;
    specific_heat.points[1].temperature_c=50;
    conductivity.conditions={reading_counts_by_temperature:'broken annotation'};
    await page.fill('#selection',JSON.stringify({...sample,allow_estimates:false}));
    assert.equal(await run('inspect'),'');
    assert.equal(await points.count(),0);
    const sampleFile=write('thermal-source.json',sample);
    const exact=JSON.stringify(sample);
    await page.fill('#selection',exact);assert.equal(await run('inspect'),'');
    assert.deepEqual(await points.allTextContents(),['10','50']);
    assert.equal(await thermalPanel.locator('th',{hasText:'Readings'}).count(),0);
    await points.first().click();
    await page.locator('a[download="thermal-point-report.json"]').waitFor();
    assert.equal(await download('thermal-point-source-selection.json'),exact);
    assert.deepEqual(JSON.parse(await download('thermal-point-report.json')),
      JSON.parse(invoke('thermal-at','--selection',sampleFile,'10')));
    await page.fill('#selection', JSON.stringify({id:'fsri/hfm/cotton-sheet/dry/220330-r1',allow_estimates:true}));
    assert.equal(await page.locator('a[download="thermal-point-report.json"]').count(),0);
    assert.equal(await run('inspect'), '');
    const caps = await page.locator('#capabilities').textContent();
    assert.match(caps, /steady conductionCoefficient inputs available/);
    assert.match(caps, /specific_heat|areal_density|characterization/);
    assert.equal(await points.count(),0);
    assert.match(await thermalPanel.innerText(),/Specific heat unavailable/);
    assert.match(await thermalPanel.innerText(),/Within-run sample SD/);
    assert.deepEqual(await thermalPanel.locator('table tr').nth(1).locator('td').allTextContents(),
      ['15','0.022633333333333335','0.00027300793639257695','3']);
    await page.setViewportSize({width:390,height:844});
    // Both the source and the comparison can be taller than the phone viewport.
    const capturePhonePanel=async (panel,filename)=>{
      const height=await panel.evaluate(el=>Math.ceil(el.getBoundingClientRect().height));
      await page.setViewportSize({width:390,height:Math.max(844,height+2)});
      await panel.evaluate(el=>el.scrollIntoView({behavior:'instant',block:'start'}));
      await page.screenshot({path:path.join(work,filename),clip:await panel.boundingBox()});
      await page.setViewportSize({width:390,height:844});
    };
    await capturePhonePanel(thermalPanel,'cotton-source.png');
    await page.selectOption('#steadySource','nist');
    await thermalPanel.getByRole('link').click();
    assert.equal(await page.inputValue('#steadySource'),'selection');
    for(const [key,value] of Object.entries({Area:'0.01', Inside:'60', Outside:'20', InsideFilm:'0.01', OutsideFilm:'0.02'}))
      await page.fill('#steady'+key,value);
    const solveSteady=async name=>{
      assert.equal(await run('thermalSteady'),'');
      const frozen=await download('thermal-steady-replay.json'), file=path.join(work,name+'.json');
      fs.writeFileSync(file,frozen,{flag:'wx'});
      const result=JSON.parse(await download('thermal-steady-report.json'));
      assert.deepEqual(result,JSON.parse(invoke('thermal-steady',file)));
      if(result.request.layers[0].id.startsWith('fsri/hfm/')){
        assert.ok(await page.isDisabled('#thermalFromSteady'));
        assert.equal(await page.locator('#thermalSteadyResult a[href="#thermalFromSteady"]').count(),0);
        assert.match(await page.innerText('#thermalSteadyResult'),/Missing mass per area \(kg\/m²\)/);
        assert.match(await page.innerText('#thermalStackInfo'),/History unavailable for layer 1/);
      }
      return {result,frozen};
    };
    await page.click('#steadyCheck summary');await page.check('#steadyCheckEnabled');
    await page.selectOption('#steadyCheckQuantity','inside_to_outside_power');
    for(const [field,value] of Object.entries({Specimen:'Dry sheet practice',Method:'Synthetic meter readings',
      Count:'3',Limit:'0.2',Width:'0.1'}))await page.fill('#steadyCheck'+field,value);
    const meter=await solveSteady('meter-power');
    const prediction=JSON.parse(await download('thermal-steady-prediction.json'));
    assert.equal(prediction.plan.unit,'W');
    assert.deepEqual(prediction.targets,[{location:'Steady power',area_m2:0.01,prediction:meter.result.power_w}]);
    assert.equal(await download('thermal-steady-readings.csv'),'repeat,power_W\r\n1,\r\n2,\r\n3,\r\n');
    await page.click('#thermalSteadyResult .coupon-check summary');
    await page.fill('#steadyCheckTable','repeat,power_W\n1,9.54\n2,9.1\n3,?');
    await page.click('#steadyCheckApply');await page.click('#steadyCheckCompare');
    const check=JSON.parse(await download('thermal-steady-comparison.json'));
    assert.deepEqual(check.trials.map(t=>t.status),['within','outside','missing']);
    assert.equal(check.independent_readings_declared,false);
    await page.selectOption('#steadyCheckQuantity','inside_to_outside_flux');
    assert.equal(await page.inputValue('#steadyCheckLimit'),'');
    assert.equal(await page.inputValue('#steadyCheckWidth'),'');
    assert.equal(await page.locator('a[download="thermal-steady-comparison.json"]').count(),0);
    await page.uncheck('#steadyCheckEnabled');
    const dry=await solveSteady('dry-reference');
    assert.equal(dry.frozen,meter.frozen);
    const editor=await page.inputValue('#selection');
    const openLayer=async root=>{
      const box=page.locator(root+' .frozen-layer').first();
      await box.locator(':scope > summary').click();
      await box.locator('.thermal-sources').waitFor();
      assert.equal(await box.locator('a[href="#steadySource"]').count(),0);
      assert.ok(await box.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
      return box;
    };
    const dryBox=await openLayer('#thermalSteadyResult');
    const layer=await download('thermal-steady-layer-1.json');
    assert.ok(dry.frozen.includes(layer));
    assert.deepEqual(await dryBox.locator('table tr').nth(1).locator('td').allTextContents(),
      ['15','0.022633333333333335','0.00027300793639257695','3']);
    await page.click('#steadyKeep');
    assert.equal(await download('thermal-reference-replay.json'),dry.frozen);
    await page.selectOption('#steadySource','fsri/hfm/cotton-sheet/wet/220318-r1');
    assert.ok(await page.isDisabled('#thermalSteady'));
    await page.check('#steadyConsent');
    const wet=await solveSteady('as-received'),diff=page.locator('#steadyDifference');
    const reference=await openLayer('#steadyReference'),current=await openLayer('#thermalSteadyResult');
    assert.match(await reference.innerText(),/Dry_Conductivity_220330_R1/);
    assert.match(await current.innerText(),/220318_R1/);
    assert.deepEqual(await current.locator('.thermal-sources td:nth-child(4)').allTextContents(),['3','3']);
    assert.equal(await download('thermal-reference-layer-1.json'),layer);
    assert.ok(wet.frozen.includes(await download('thermal-steady-layer-1.json')));
    assert.equal(await page.inputValue('#selection'),editor);
    assert.equal(await page.locator('#thermalSources').count(),1);
    assert.equal(await diff.locator('tr').count(),5);
    const flux=await diff.locator('tr').nth(1).locator('td').allTextContents();
    assert.equal(Number(flux[3]),Number((wet.result.state.flux_w_m2-dry.result.state.flux_w_m2).toPrecision(7)));
    assert.ok(Number(flux[3])<0);
    const changes=await download('thermal-steady-changes.csv');
    assert.equal(changes.trim().split(/\r?\n/).length,5);
    const a=dry.result.state.flux_w_m2,b=wet.result.state.flux_w_m2;
    assert.deepEqual(changes.split('\r\n')[1].split(','),
      ['Heat flux (W/m²)',String(a),String(b),String(b-a),dry.result.request_sha256,wet.result.request_sha256]);
    assert.ok(await diff.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    assert.ok(await diff.locator('td:last-child').evaluateAll(cells=>cells.every(cell=>{
      const range=document.createRange();range.selectNodeContents(cell);
      return range.getClientRects().length===1;
    })), 'the numeric changes remain on one line at phone width');
    await capturePhonePanel(diff,'cotton-difference.png');
    await page.fill('#steadyArea','0.02');
    assert.equal(await diff.locator('tr').count(),0);
    assert.equal(await page.locator('a[download="thermal-steady-changes.csv"]').count(),0);
    await solveSteady('different-area');
    assert.match(await diff.innerText(),/withheld.*area/);
    await page.click('#steadyRestore');
    assert.equal(await page.inputValue('#steadyArea'),'0.01');
    assert.equal((await solveSteady('restored')).frozen,wet.frozen);
    assert.equal(await download('thermal-steady-changes.csv'),changes);
    fs.writeFileSync(path.join(work,'thermal-steady-changes.csv'),changes,{flag:'wx'});
    await page.click('#steadyForget');
    assert.equal(await page.locator('#steadyReference .frozen-layer').count(),0);
    assert.equal(await diff.locator('tr').count(),0);
    assert.equal(await page.locator('a[download="thermal-reference-replay.json"]').count(),0);
    assert.equal(await download('thermal-steady-replay.json'),wet.frozen);
    await page.setViewportSize({width:1280,height:900});
    await page.selectOption('#steadySource','nist');
    await page.click('#steadyFill');await page.check('#steadyConsent');
    const nist=await solveSteady('nist-stack');
    assert.match(await (await openLayer('#thermalSteadyResult')).innerText(),/fitted law/);
    assert.ok(nist.frozen.includes(await download('thermal-steady-layer-2.json')));
    await page.click('#thermalSteadyResult a[href="#thermalFromSteady"]');
    assert.ok(await page.isChecked('#thermalFromSteady'));
    assert.match(await page.innerText('#thermalStackInfo'),/20 to 70 °C/);
    assert.equal(await page.getAttribute('#stackInitial','min'),'20');
    assert.equal(await page.getAttribute('#stackInitial','max'),'70');
    for(const [key,value] of Object.entries({stackInitial:23,layerCells:4,layerStep:0.5,layerSteps:20,layerRecord:5}))
      await page.fill('#'+key,String(value));
    assert.equal(await run('thermalHistory'),'');
    const insideHistory=JSON.parse(await download('thermal-history-report.json'));
    assert.deepEqual(insideHistory,JSON.parse(invoke('thermal-transient',fixture('nist-7282-transient.json'))));
    await page.click('#historyKeep');
    assert.equal(await download('thermal-steady-replay.json'),nist.frozen);
    await page.click('#steadyKeep');
    await page.setViewportSize({width:390,height:844});
    await page.click('#steadyEdit');
    assert.equal(await page.inputValue('#steadySource'),'comparison');
    assert.ok(await page.isVisible('#steadyReturn'));
    assert.equal(await page.locator('a[download="thermal-history-report.json"]').count(),0);
    assert.equal(await page.locator('#steadyLayers > li').count(),2);
    const contact=page.locator('#steadyLayers input');
    assert.equal(await contact.inputValue(),'0.005');
    assert.equal((await solveSteady('unchanged-copy')).frozen,nist.frozen);
    await page.click('#steadyReverse');
    const other=await solveSteady('nomex-inside');
    assert.deepEqual(other.result.request.layers,nist.result.request.layers.slice().reverse());
    assert.equal(await contact.inputValue(),'0.005');
    assert.equal(await run('thermalHistory'),'');
    const outsideHistory=JSON.parse(await download('thermal-history-report.json'));
    const reversed=load('nist-7282-transient.json');reversed.layers.reverse();
    assert.deepEqual(outsideHistory,JSON.parse(invoke('thermal-transient',write('nomex-history.json',reversed))));
    assert.equal(await download('thermal-history-reference-replay.json'),insideHistory.replay_request_json);
    const changesFile=await download('thermal-history-changes.csv');
    const historyBox=page.locator('#historyDifference');
    assert.ok(await historyBox.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    assert.equal(changesFile.trim().split('\r\n').length,1+outsideHistory.trace.length);
    const difference=outsideHistory.stored_energy_change_j-insideHistory.stored_energy_change_j;
    assert.equal(Number(changesFile.trim().split(',').at(-1)),difference);
    assert.ok((await historyBox.innerText()).includes('+'+Number(difference.toPrecision(7))));
    const scrub=historyBox.locator('input[type=range]');
    await scrub.press('Home');
    assert.equal(await scrub.getAttribute('aria-valuetext'),'2.5 s');
    await capturePhonePanel(historyBox,'reversed-heat.png');
    await page.click('#steadyReverse');
    assert.equal(await historyBox.locator('a').count(),0);
    assert.equal(await download('thermal-history-reference-replay.json'),insideHistory.replay_request_json);
    await page.check('#thermalFromReverse');
    assert.ok(await page.isHidden('#thermalFileForm'));
    assert.equal(await run('thermalHistory'),'');
    assert.equal(await download('thermal-history-request.json'),outsideHistory.replay_request_json);
    assert.deepEqual(JSON.parse(await download('thermal-history-report.json')),outsideHistory);
    assert.equal(await download('thermal-history-changes.csv'),changesFile);
    await page.check('#thermalFromFile');
    await page.setInputFiles('#thermalRequest',write('history-report.json',{...outsideHistory,trace:[],stored_energy_change_j:0}));
    assert.equal(await run('thermalHistory'),'');
    assert.equal(await download('thermal-history-request.json'),outsideHistory.replay_request_json);
    assert.deepEqual(JSON.parse(await download('thermal-history-report.json')),outsideHistory);
    assert.equal(await download('thermal-history-changes.csv'),changesFile);
    await page.click('#historyForget');
    assert.equal(await historyBox.locator('a').count(),0);
    await page.setInputFiles('#thermalRequest',[]);
    assert.equal((await solveSteady('order-restored')).frozen,nist.frozen);
    await page.click('#steadyLayers > li:first-child button');
    assert.equal(await contact.inputValue(),'');
    assert.equal(await page.locator('a[download="thermal-steady-changes.csv"]').count(),0);
    await contact.fill('0.01');
    const variant=await solveSteady('cotton-inside');
    assert.equal(variant.result.request.layers[0].id,dry.result.request.layers[0].id);
    assert.deepEqual(variant.result.request.layers[1],nist.result.request.layers[1]);
    assert.match(await diff.innerText(),/Layer 1 changed/);
    assert.match(await diff.innerText(),/Contact 1–2 changed/);
    assert.equal(await download('thermal-reference-replay.json'),nist.frozen);
    assert.ok(await page.locator('#steadyStack').evaluate(el=>el.scrollWidth<=el.clientWidth+1));
    await page.click('#steadyReset');
    assert.equal((await solveSteady('reset-copy')).frozen,nist.frozen);
    await page.click('#steadyForget');await page.selectOption('#steadySource','nist');
    await page.setViewportSize({width:1280,height:900});
    await page.fill('#steadyArea','2');
    assert.ok(await page.isDisabled('#thermalFromSteady'));
    assert.equal(await page.locator('a[download="thermal-history-report.json"]').count(),0);
    await page.check('#thermalFromFile');
    console.log('PASS: FSRI source readings, same-boundary changes, mismatch withdrawal and exact native replays on a phone.');
    await page.setViewportSize({width:390,height:844});
    await page.click('#loadedInsulation');
    await page.waitForFunction(()=>document.querySelectorAll('#catalog option').length===6 && !document.querySelector('#inspect').disabled);
    for(const [force,r] of [[0.95,0.2229],[9.5,0.1095]]){
      const id='zagreb/rogale-2023/m4/force-'+force+'n';
      await page.selectOption('#catalog',id);
      assert.equal(await thermalPanel.count(),0);
      assert.equal(await run('inspect'),'');
      assert.match(await thermalPanel.innerText(),/cannot be converted to pressure/);
      assert.ok(await thermalPanel.evaluate(el=>el.scrollWidth<=el.clientWidth+1));
      await thermalPanel.getByText(/^Sheet resistance ·/).click();
      // Source text is formatted lazily on the details toggle event.
      await thermalPanel.locator('details[open] pre').filter({hasText:'Table 3 Rct'}).waitFor();
      await thermalPanel.getByRole('link').click();
      if(force===0.95)for(const [key,value] of Object.entries({Area:1,Inside:40,Outside:20,InsideFilm:0,OutsideFilm:0}))
        await page.fill('#steady'+key,String(value));
      const {result}=await solveSteady('quilt-'+force);
      assert.equal(result.request.layers[0].id,id);assert.equal(result.request.layers[0].allow_estimates,false);
      assert.ok(Math.abs(result.power_w-20/r)<1e-8);assert.ok(await page.isDisabled('#thermalFromSteady'));
      if(force===0.95)await page.click('#steadyKeep');
    }
    assert.match(await diff.innerText(),/force-0\.95n[\s\S]*force-9\.5n/);
    await page.click('#steadyForget');await page.setViewportSize({width:1280,height:900});
    await page.setInputFiles('#patternFile', fixture('synthetic-sewing-pattern.json'));
    await page.waitForFunction(() => !document.getElementById('assign').disabled);
    for (const [mode, filename] of [['nonlinear','synthetic-nonlinear-swatch.json'],
      ['relaxation','synthetic-relaxation-history.json'], ['relaxation','synthetic-orthotropic-relaxation-history.json'],
      ['relaxation','synthetic-orthotropic-relaxation-search.json']]) {
      await page.selectOption('#calibrationMode',mode);
      await page.setInputFiles('#calibrationRequest',fixture(filename));
      for (const admission of [false,true]) {
        await page.setChecked('#calibrationEstimates',admission);
        assert.equal(await run('calibrate'),'');
        const report=JSON.parse(await download('material-calibration.json'));
        const expected=JSON.parse(invoke('calibrate-'+mode,fixture(filename),...(admission ? ['--allow-estimates'] : [])));
        assert.deepEqual(report.calibration,expected.calibration);
        assert.deepEqual(report.selection,expected.selection);
        assert.equal(report.material.capabilities.mechanical_coefficients.ready,admission);
        assert.equal(await download('calibration-input.json'),fs.readFileSync(fixture(filename),'utf8'));
        assert.equal(await download('calibrated-selection.json'),report.selection_json);
        assert.equal(await page.inputValue('#selection'),report.selection_json);
        assert.match(await page.locator('#outputs').textContent(),/Observed force errors/);
        if (report.calibration.orthotropic_fit) {
          const c=report.calibration, search=c.orthotropic_fit.time_search;
          assert.match(await page.locator('#outputs').textContent(),search ?
            /Directional recovery — published stiffness at identified times/ : /Directional recovery — published stiffness at supplied times/);
          if (search) {
            const windows=page.locator('table').filter({has:page.locator('caption',{
              hasText:'Directional time search — declared windows and local sensitivity'})});
            for (const [i, row] of c.orthotropic_fit.candidates.entries()) {
              const bounds=c.input.orthotropic.time_bounds_seconds[i];
              assert.deepEqual(await windows.locator('tr').nth(i+1).locator('td').allTextContents(),
                [bounds[0],row.time_seconds,bounds[1],search.time_sensitivity[i],search.boundary_distance_fraction[i]].map(String));
            }
            assert.ok(search.starts_converged>0);
            assert.equal(search.starts_attempted,c.starts_attempted);
            assert.match(await page.locator('#outputs').textContent(),/Directional time search — local optimizer diagnostics/);
          } else assert.match(await page.locator('#outputs').textContent(),/Inactive/);
        }
        await page.click('#assign'); assert.equal(await run('bind'),'');
        const selected=JSON.parse(await download('pattern.json'));
        assert.equal(selected.fabric.material.expected_sha256,report.selection.expected_sha256);
        assert.deepEqual(selected.pieces,load('synthetic-sewing-pattern.json').pieces);
        const binding=JSON.parse(await download('material-bindings.json'));
        assert.equal(binding.drape_materials_with_self_contact.ready,admission);
      }
    }
    await input('calibrationRequest',{}); assert.equal(await page.isDisabled('#assign'),true);
    assert.equal(await page.locator('a[download="material-calibration.json"]').count(),0);
    assert.notEqual(await run('calibrate'),''); assert.equal(await page.isDisabled('#assign'),true);
    const permanent=load('synthetic-membrane-plasticity.json'), permanentLaws=[];
    for (const yieldWarp of [0.2,0.6]) {
      const selected=structuredClone(permanent);
      selected.record.properties.membrane_yield_warp.value=yieldWarp;
      const bound=await assign(selected);
      assert.deepEqual(bound.pieces,load('synthetic-sewing-pattern.json').pieces);
      const binding=JSON.parse(await download('material-bindings.json'));
      assert.equal(binding.drape_materials_without_self_contact.ready,true);
      const filename=path.join(work,`permanent-${yieldWarp}.json`);
      fs.writeFileSync(filename,await download('pattern.json'));
      const expected=JSON.parse(invoke('resolve',filename));
      assert.deepEqual(binding.drape_materials_without_self_contact.value,expected);
      assert.match(expected.membrane_plasticity_law_sha256,/^[a-f0-9]{64}$/);
      permanentLaws.push(expected.membrane_plasticity_law_sha256);
    }
    assert.notEqual(...permanentLaws);
    delete permanent.record.properties.membrane_yield_weft;
    await assign(permanent);
    assert.equal(JSON.parse(await download('material-bindings.json')).drape_materials_without_self_contact.ready,false);
    let bound = await assign(sheet(0.1,0.4));
    assert.deepEqual(bound.pieces, load('synthetic-sewing-pattern.json').pieces);
    const boundPath = path.join(work,'bound.json'), selectionPath = write('selection.json',sheet(0.1,0.4));
    // Native consumers receive the same frozen number spellings as the browser consumers.
    fs.writeFileSync(boundPath,await download('pattern.json'));
    invoke('bind',fixture('synthetic-sewing-pattern.json'),selectionPath,path.join(work,'native-bound.json'));
    assert.deepEqual(bound,JSON.parse(fs.readFileSync(path.join(work,'native-bound.json'),'utf8')));
    const cut = {copies:1,gap_mm:2,edge_margin_mm:0,end_margin_mm:0};
    await input('cutOptions',cut); const cutPath = write('cut.json',cut);
    assert.equal(await run('cut'),''); const marker = JSON.parse(await download('cut-plan.json'));
    assert.deepEqual(marker,JSON.parse(invoke('cut-plan',boundPath,cutPath)));
    invoke('cut-svg',boundPath,cutPath,'0',path.join(work,'native-roll.svg'));
    assert.equal(await download('roll-0.svg'),fs.readFileSync(path.join(work,'native-roll.svg'),'utf8'));
    await page.setInputFiles('#sewOptions',fixture('synthetic-sewing-options.json')); assert.equal(await run('sew'),'');
    assert.deepEqual(JSON.parse(await download('sewing-program.json')),JSON.parse(invoke('sew-stitches',boundPath,fixture('synthetic-sewing-options.json'))));
    const quotes = {schema:'ftx-textile-quotes/1',quotes:[]}, market = {currency:'USD',region:'US',quality:'test',terms:'test',as_of:'2026-10-15',max_age_days:30};
    await input('quotes',quotes); await input('market',market); assert.equal(await run('price'),'');
    const cost = JSON.parse(await download('cut-price.json'));
    assert.equal(cost.complete_offer_coverage,false); assert.equal(cost.least_observed_independent_order_total,null);
    assert.deepEqual(cost,JSON.parse(invoke('cut-price',boundPath,cutPath,write('quotes.json',quotes),write('market.json',market))));
    await page.screenshot({path:path.join(work,'workbench.png'),fullPage:true});
    bound = await assign(sheet(0.06,2));
    assert.deepEqual(bound.pieces,load('synthetic-sewing-pattern.json').pieces);
    assert.equal(await page.locator('a[download="sewing-program.json"]').count(),0);
    assert.equal(await run('cut'),''); const changed = JSON.parse(await download('cut-plan.json'));
    assert.ok(changed.rolls[0].length_m > marker.rolls[0].length_m);
    assert.match(await run('sew'),/stack/); assert.equal(await page.locator('a[download="sewing-program.json"]').count(),0);
    // Execute the actual thermal worker on an explicitly synthetic frozen report, not a claimed body drape.
    const worker = async msg => page.evaluate(msg => new Promise((resolve,reject) => {
      const w = new Worker('./materials-worker.js',{type:'module'});
      const timer = setTimeout(() => {w.terminate();reject(Error('worker timeout'));},60000);
      w.onmessage = ({data}) => { if(data.type==='ready') w.postMessage({...msg,request:99});
        else if(data.type==='result'||data.type==='error'||data.type==='loadError') {clearTimeout(timer);w.terminate();resolve(data);} };
      w.onerror = e => {clearTimeout(timer);w.terminate();reject(Error(e.message));};
    }), msg);
    const report = fs.readFileSync(fixture('synthetic-steady-surface-report.json'),'utf8');
    const conditions = fs.readFileSync(fixture('steady-surface-conditions.json'),'utf8');
    const heat = await worker({type:'heat',report,conditions});
    assert.equal(heat.type,'result');
    assert.deepEqual(heat.result,JSON.parse(invoke('thermal-steady-surface',fixture('synthetic-steady-surface-report.json'),fixture('steady-surface-conditions.json'))));
    const coverage = await worker({type:'coverage',report,
      map:fs.readFileSync(fixture('steady-coverage-map.json'),'utf8'),
      conditions:fs.readFileSync(fixture('steady-coverage-conditions.json'),'utf8')});
    assert.equal(coverage.type,'result');
    assert.deepEqual(coverage.result,JSON.parse(invoke('thermal-steady-coverage',fixture('synthetic-steady-surface-report.json'),fixture('steady-coverage-map.json'),fixture('steady-coverage-conditions.json'))));
    // Actual compiled browser solver: explicit source-normal assignment changes the selected finish.
    const opticalStack = load('synthetic-asymmetric-exterior.json'), opticalResults = [];
    const browserSteady = request => page.evaluate(async request => {
      const ftx = await import('./pkg/ftx_wasm.js'); await ftx.default();
      try { return {result:JSON.parse(ftx.thermal_steady(request))}; }
      catch (e) { return {error:String(e)}; }
    }, JSON.stringify(request));
    for (const reversed of [false,true]) {
      const input = structuredClone(opticalStack), faces = input.layers[0].record.optical_faces;
      if (reversed) [faces.positive,faces.negative] = [faces.negative,faces.positive];
      const computed = await browserSteady(input);
      assert.equal(computed.error,undefined);
      assert.deepEqual(computed.result,JSON.parse(invoke('thermal-steady',write(`optical-${reversed}.json`,input))));
      const selected = computed.result.exterior_exchange.material_face;
      assert.equal(selected.side,'positive');
      assert.equal(selected.face,reversed ? 'reverse' : 'finish');
      assert.equal(selected.emissivity_property,reversed ? 'reverse_emissivity' : 'finish_emissivity');
      opticalResults.push(computed.result);
    }
    assert.notEqual(opticalResults[0].power_w,opticalResults[1].power_w);
    assert.notEqual(opticalResults[0].request_sha256,opticalResults[1].request_sha256);
    delete opticalStack.layers[0].record.optical_faces;
    assert.match((await browserSteady(opticalStack)).error,/no source-sheet optical face mapping/);
    // Actual Chromium UI + worker + native equality for cylindrical-holder forward experiment and L01 refusal.
    await page.locator('summary',{hasText:'Clamped-strip acquisitions and inverse identification'}).click();
    await page.setInputFiles('#cylinderExperimentRequest',fixture('synthetic-cylinder-experiment.json'));
    assert.equal(await run('cylinderExperiment'),'');
    const cylReport = JSON.parse(await download('cylinder-experiment-report.json'));
    const expectedCyl = JSON.parse(invoke('cylinder-experiment',fixture('synthetic-cylinder-experiment.json')));
    assert.deepEqual(cylReport,expectedCyl);
    assert.equal(await download('cylinder-experiment-input.json'),fs.readFileSync(fixture('synthetic-cylinder-experiment.json'),'utf8'));
    assert.equal(await download('cylinder-experiment-replay.json'),cylReport.replay_request_json);
    assert.match(await page.locator('#outputs').textContent(),/Cylindrical-holder reactions and energy history/);
    assert.match(await page.locator('#outputs').textContent(),/Protocol discrepancies/);
    const cylUncal = load('synthetic-cylinder-experiment.json');
    cylUncal.material = {id:'fabric101-2026/l01'};
    await input('cylinderExperimentRequest',cylUncal);
    assert.equal(await page.locator('a[download="cylinder-experiment-report.json"]').count(),0);
    assert.match(await run('cylinderExperiment'),/mechanical|uncalibrated|bending|stiffness/i);
    assert.equal(await page.locator('a[download="cylinder-experiment-report.json"]').count(),0);
    const badModel = await worker({type:'fold',bytes:new ArrayBuffer(8),pattern:JSON.stringify(bound),fit:'{}',measurements:'{}',selfContactMm:2});
    assert.equal(badModel.type,'error');
    await page.setInputFiles('#patternFile',{name:'bad.json',mimeType:'application/json',buffer:Buffer.from('{')});
    await page.waitForFunction(() => !document.getElementById('error').hidden);
    assert.equal(await page.locator('a[download="pattern.json"]').count(),0); assert.equal(await page.isDisabled('#bind'),true);
    // A saved surface is sufficient on a blank page, including when only half the body is covered.
    await page.goto(origin+'/materials.html?blank=1');
    await page.waitForFunction(()=>document.getElementById('status').textContent.startsWith('Ready'));
    while (await closedFolds.count()) await closedFolds.first().click();
    await page.selectOption('#exchangeSource','file');
    await page.setInputFiles('#exchangeReport',fixture('synthetic-steady-surface-report.json'));
    await page.setInputFiles('#heatConditions',fixture('steady-surface-conditions.json'));
    assert.equal(await page.isDisabled('#fold'),true);
    assert.equal(await run('heat'),'');
    assert.deepEqual(JSON.parse(await download('thermal-surface.json')),heat.result);
    assert.equal(await download('heat-source-drape.json'),report);
    assert.equal(await download('heat-surface-conditions.json'),conditions);
    const shiftedMap = load('steady-coverage-map.json');
    for (const point of shiftedMap.body_positions_m) point[0] += 0.5;
    await input('map',shiftedMap);
    await page.setInputFiles('#coverageConditions',fixture('steady-coverage-conditions.json'));
    assert.equal(await run('coverage'),'');
    assert.equal(await download('coverage-source-drape.json'),report);
    assert.deepEqual(JSON.parse(await download('coverage-map.json')),shiftedMap);
    assert.equal(await download('coverage-conditions.json'),fs.readFileSync(fixture('steady-coverage-conditions.json'),'utf8'));
    const partial = JSON.parse(await download('thermal-coverage.json')).steady;
    assert.equal(partial.covered_area_m2,0.5);
    assert.ok(Math.abs(partial.bare_power_w - 50) < 1e-9);
    await page.setViewportSize({width:390,height:844});
    assert.match(await page.locator('.covered-power').innerText(),/Bare body power\s+50\s+W/);
    for (const op of ['heat','coverage']) {
      const plot = page.locator('#'+op+'Result .exchange-map');
      assert.equal(await plot.locator('canvas').count(),0);
      await plot.locator('summary').click();
      const canvas = plot.locator('canvas'), output = plot.locator('output'), index = plot.locator('input');
      await canvas.waitFor({state:'visible'});
      const width = await canvas.evaluate(c=>c.clientWidth);
      assert.ok(width > 200 && width < 390);
      assert.equal(await plot.locator('select').inputValue(),'Top');
      await canvas.click({position:{x:width/4,y:3*width/4}});
      assert.equal(await index.inputValue(),'0');
      assert.match(await output.innerText(),op==='heat' ? /front .*42\.85714 W\/m²/ : /75% covered/);
      await index.fill('1');
      assert.match(await output.innerText(),op==='heat' ? /back .*27\.27273 W\/m²/ : /25% covered/);
      await plot.screenshot({path:path.join(work,op+'-map.png')});
      await plot.locator('select').selectOption('Side');
      assert.match(await output.innerText(),/No visible area/);
      await plot.locator('select').selectOption('Top');
      assert.match(await output.innerText(),/Triangle 1/);
    }
    for (const [selector,expected] of [['.sheet-power',/21\.42857/],['.covered-power',/Bare area\s+0\.5/]]) {
      const table = page.locator(selector);
      assert.match(await table.innerText(),expected);
      assert.ok(await table.evaluate(t=>t.getBoundingClientRect().width <= t.parentElement.clientWidth+1));
      await table.screenshot({path:path.join(work,selector.slice(1)+'.png')});
    }
    await page.setViewportSize({width:1280,height:900});
    const reverse = JSON.parse(conditions);
    reverse.boundaries[0].inside_c = -10;
    await input('heatConditions',reverse);
    assert.equal(await page.locator('#heatResult canvas').count(),0);
    assert.equal(await run('heat'),'');
    await page.locator('#heatResult .exchange-map summary').click();
    await page.locator('#heatResult .exchange-map input').fill('0');
    assert.match(await page.locator('#heatResult .exchange-map output').innerText(),/-14\.28571 W\/m²/);
    await page.setInputFiles('#exchangeReport',{name:'changed.json',mimeType:'application/json',
      buffer:Buffer.from(report.replace('29daad30','09daad30'))});
    assert.equal(await page.locator('.exchange-map').count(),0);
    for (const source of ['heat','coverage'])
      assert.equal(await page.locator(`a[download="${source}-source-drape.json"]`).count(),0);
    assert.ok(await run('heat'));
    assert.equal(await page.locator('a[download="thermal-surface.json"]').count(),0);
    assert.deepEqual(errors,[]); assert.deepEqual(external,[]); assert.ok(methods.every(m => m==='GET'));
    console.log('PASS: real browser nonlinear/proportional/directional calibration with fixed and identified times, estimate admission, catalog, frozen binding, permanent membrane law selection, material substitution, cutting/SVG, sewing, cost, source-locked thermal worker/native equality, automatic asymmetric optical faces, invalidation and model refusal.');
    console.log('No successful model-backed browser drape or real textile validation asserted. Artifacts:',work);
  } finally { await browser.close(); await new Promise(resolve => server.close(resolve)); }
})().catch(e => { console.error(e); server.close(); process.exitCode=1; });
