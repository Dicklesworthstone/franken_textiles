// Focused checks of the actual photo page/worker with explicit DOM/WASM doubles.
// Numerical/image fidelity is covered by portable Rust tests and check_photo_web.cjs.
const test=require('node:test'), assert=require('node:assert/strict');
const fs=require('node:fs'), path=require('node:path'), vm=require('node:vm');
const root=path.resolve(__dirname,'..'), read=n=>fs.readFileSync(path.join(root,'web',n),'utf8');

function cameraReport(overrides={}) {
  return {schema:'ftx-camera-calibration/1',status:'ACCEPTED',solution:{intrinsics:{focal_px:[900,900]}},
    input:{lens_id:'declared-camera',image_model:'pinhole_zero_skew',views:[]},flags:[],advisories:[],
    checks:[{frame:{stream:'capture',timestamp_us:12},partition:'held_out',failure:null,
      corners:[{id:'1',partition:'fit',error_px:0.2},{id:'2',partition:'held_out',error_px:0.4}]}],...overrides};
}
async function photoWorker({failConstruction=false,failMeasure=false,failImage=false,failSection=false,failTriangulation=false,failBundle=false,failStill=false,failBodyFit=false,failBodyReview=false,failBodyStart=false,failBodyImage=false,failBodyImagePreview=false,bodyImageClass=null,bodyStartReview=null,bodyStarts=null,bodyObservations=null,bodyMask=undefined,bodyTargets=null,bodyCaptureCatalogue=undefined,bodyCaptureClass=undefined,lensTriangulation=undefined,cameraTriangulation=undefined,referenceScaleTriangulation=undefined,distanceTriangulation=undefined,calibrationReport=cameraReport()}={}) {
  const sent=[],transfers=[],calls=[],instances=[];
  class WebPhoto {
    constructor(bytes,paper) { calls.push({kind:'plain',bytes:[...bytes],paper}); instances.push(this); }
    static from_reference(bytes,sheet,calibration,capture) {
      calls.push({kind:'charuco',bytes:[...bytes],sheet,calibration,capture});
      if(failConstruction) throw Error('retained calibration refused');
      const photo=Object.create(WebPhoto.prototype); instances.push(photo); return photo;
    }
    report() { return '{"ok":true,"reference":"charuco","intrinsic_uncertainty":{"retained":true}}'; }
    preview() { return new Uint8Array([2,3]); }
    measure(points,options) { if(failMeasure) throw Error('measurement refused'); return JSON.stringify({points,options,records:[]}); }
    free() { assert.equal(this.freed,undefined); this.freed=true; }
  }
  class WebCameraCalibration {
    constructor(input,sheet,noise){this.input=JSON.parse(input);calls.push({kind:'calibration',input,sheet,noise});instances.push(this);}
    image_ids(){return JSON.stringify(this.input.views.map(v=>v.image));}
    add_image(id,bytes){calls.push({kind:'image',id,bytes:[...bytes]});if(failImage)throw Error('source acquisition refused');return JSON.stringify({image:id,retained_corners:16});}
    finish(){calls.push({kind:'finish'});return JSON.stringify(calibrationReport);}
    free(){assert.equal(this.freed,undefined);this.freed=true;}
  }
  class WebBodyFitImage {
    constructor(image,review){calls.push({kind:'body-frame-image',image:[...image],review});if(failBodyImage)throw Error('original capture image SHA-256 mismatch');instances.push(this);}
    preview(){if(failBodyImagePreview)throw Error('image preview failed');return new Uint8Array([8,5,3]);}
    report(){return ' {"verified":"original image"}\r\n';}
    free(){assert.equal(this.freed,undefined);this.freed=true;}
  }
  class WebBodyCapture {
    constructor(manifest,calibration,sheet){this.manifest=JSON.parse(manifest);calls.push({kind:'body-capture',manifest,calibration,sheet});instances.push(this);}
    image_ids(){return JSON.stringify(this.manifest.images);}
    add_image(id,bytes){calls.push({kind:'body-capture-image',id,bytes:[...bytes]});return JSON.stringify({image:id,sheet_pose:{ok:true,held_out_points:1}});}
    finish(model,choices){calls.push({kind:'body-capture-finish',model:[...model],choices});return JSON.stringify(bodyCaptureReport());}
    free(){assert.equal(this.freed,undefined);this.freed=true;}
  }
  function body_capture_catalogue(model){calls.push({kind:'body-capture-catalogue',model:[...model]});return JSON.stringify(bodyCaptureCatalogueReport());}
  function camera_calibration(input,noise){calls.push({kind:'coordinates',input,noise});return JSON.stringify(calibrationReport);}
  function photo_section(width,depth,options){calls.push({kind:'section',width,depth,options});if(failSection)throw Error('section evidence refused');return JSON.stringify(sectionReport());}
  function triangulate(input,noise){calls.push({kind:'triangulate',input,noise});if(failTriangulation)throw Error('capture evidence refused');return JSON.stringify(triangulationReport());}
  function triangulate_distance(input){calls.push({kind:'triangulate-distance',input});if(failTriangulation)throw Error('distance evidence refused');return JSON.stringify(distanceReport());}
  function triangulate_with_lens_noise(input,noise,lensNoise){calls.push({kind:'triangulate-lens',input,noise,lensNoise});if(failTriangulation)throw Error('retained lens calibration refused');return JSON.stringify(triangulationReport());}
  function triangulate_with_camera_noise(input,noise,lensNoise,sheetNoise){calls.push({kind:'triangulate-camera',input,noise,lensNoise,sheetNoise});if(failTriangulation)throw Error('retained sheet pose refused');return JSON.stringify(triangulationReport());}
  function triangulate_with_reference_scale_noise(input,noise,lensNoise,sheetNoise,referenceScaleNoise){calls.push({kind:'triangulate-reference-scale',input,noise,lensNoise,sheetNoise,referenceScaleNoise});if(failTriangulation)throw Error('retained reference scale refused');return JSON.stringify(triangulationReport());}
  function bundle_adjust(input,iterations){calls.push({kind:'bundle-adjust',input,iterations});if(failBundle)throw Error('metric controls refused');return JSON.stringify(bundleReport());}
  function still_window(input,source){calls.push({kind:'still-window',input,source});if(failStill)throw Error('track evidence refused');return JSON.stringify(stillReport());}
  function fit_body(model,input,iterations,maxEvaluations){calls.push({kind:'fit-body',model:[...model],input,iterations,maxEvaluations});if(failBodyFit)throw Error('model SHA-256 mismatch');return JSON.stringify(bodyFitReport());}
  function body_fit_starts(model,input,edits){calls.push({kind:'body-starts',model:[...model],input,edits});return JSON.stringify(bodyStartsReport({input}));}
  function body_fit_observations(model,input,edits){calls.push({kind:'body-observations',model:[...model],input,edits});return JSON.stringify(bodyPointsReport({input}));}
  function body_fit_mask(model,input,mask,selection){calls.push({kind:'body-mask',model:[...model],input,mask:[...mask],selection});return ' {"imported":"native mask result"}\r\n';}
  function body_fit_targets(model,input,edits){calls.push({kind:'body-targets',model:[...model],input,edits});return JSON.stringify(bodyTargetsReport({input}));}
  function review_body_fit_start(model,input,startIndex,frameIndex){calls.push({kind:'body-start-review',model:[...model],input,startIndex,frameIndex});if(failBodyStart)throw Error('no declared initialization at that index');return JSON.stringify(bodyStartFrameReport({start_index:Number(startIndex),frame_index:Number(frameIndex),start_count:4,frame_count:8}));}
  function review_body_fit_frame(model,report,frameIndex){calls.push({kind:'body-frame-review',model:[...model],report,frameIndex});if(failBodyReview)throw Error('full mesh keypoint disagrees with the accepted 3-pixel fit gate');return JSON.stringify(bodyFrameReport());}
  const context=vm.createContext({Uint8Array,ArrayBuffer,TextEncoder,JSON,Error,URL,self:{postMessage:(m,transfer)=>{sent.push(m);transfers.push(transfer || []);}}});
  const imports=new vm.SyntheticModule(['default','WebPhoto','WebCameraCalibration','WebBodyFitImage','camera_calibration','photo_section','triangulate','triangulate_distance','triangulate_with_lens_noise','triangulate_with_camera_noise','triangulate_with_reference_scale_noise','bundle_adjust','still_window','fit_body','body_fit_starts','body_fit_observations','body_fit_mask','body_fit_targets','review_body_fit_start','review_body_fit_frame','body_capture_catalogue','WebBodyCapture'],function(){
    this.setExport('default',async()=>{}); this.setExport('WebPhoto',WebPhoto);
    this.setExport('WebCameraCalibration',WebCameraCalibration);this.setExport('camera_calibration',camera_calibration);
    this.setExport('WebBodyFitImage',bodyImageClass ?? WebBodyFitImage);
    this.setExport('photo_section',photo_section);
    this.setExport('triangulate',triangulate);
    this.setExport('triangulate_distance',distanceTriangulation===undefined?triangulate_distance:distanceTriangulation);
    this.setExport('triangulate_with_lens_noise',lensTriangulation===undefined?triangulate_with_lens_noise:lensTriangulation);
    this.setExport('triangulate_with_camera_noise',cameraTriangulation===undefined?triangulate_with_camera_noise:cameraTriangulation);
    this.setExport('triangulate_with_reference_scale_noise',referenceScaleTriangulation===undefined?triangulate_with_reference_scale_noise:referenceScaleTriangulation);
    this.setExport('bundle_adjust',bundle_adjust);
    this.setExport('still_window',still_window);
    this.setExport('fit_body',fit_body);
    this.setExport('body_fit_starts',bodyStarts ?? body_fit_starts);
    this.setExport('body_fit_observations',bodyObservations ?? body_fit_observations);
    this.setExport('body_fit_mask',bodyMask===undefined?body_fit_mask:bodyMask);
    this.setExport('body_fit_targets',bodyTargets ?? body_fit_targets);
    this.setExport('body_capture_catalogue',bodyCaptureCatalogue===undefined?body_capture_catalogue:bodyCaptureCatalogue);
    this.setExport('WebBodyCapture',bodyCaptureClass===undefined?WebBodyCapture:bodyCaptureClass);
    this.setExport('review_body_fit_start',bodyStartReview ?? review_body_fit_start);
    this.setExport('review_body_fit_frame',review_body_fit_frame);
  },{context});
  await imports.link(()=>{}); await imports.evaluate();
  const module=new vm.SourceTextModule(read('photo-worker.js'),{
    context,initializeImportMeta:m=>{m.url='https://unit.invalid/photo-worker.js';},
    importModuleDynamically:()=>imports,
  });
  await module.link(()=>{}); await module.evaluate();
  return {calls,instances,sent,transfers,send:async m=>{await context.self.onmessage({data:m});return sent.at(-1);}};
}

test('photo worker passes exact ChArUco sources and capture assertions to the portable authority',async()=>{
  const w=await photoWorker(), source={request:7,op:'analyze',bytes:new Uint8Array([1,4]).buffer,
    referenceMode:'charuco',sheet:' {"sheet":"original λ"}\n',calibration:' {"retained":"report"} ',capture:'{"rotation_cw_deg":90}'};
  const result=await w.send(source);
  assert.equal(result.type,'result'); assert.equal(result.request,7); assert.equal(w.calls.length,1);
  assert.deepEqual(w.calls[0],{kind:'charuco',bytes:[1,4],sheet:source.sheet,calibration:source.calibration,capture:source.capture});
  assert.equal(result.scale.intrinsic_uncertainty.retained,true); assert.deepEqual([...result.preview],[2,3]);
  assert.equal(w.instances[0].freed,true);
});

test('photo worker never falls back after a calibrated refusal and frees failed measurements',async()=>{
  const failed=await photoWorker({failConstruction:true});
  assert.equal((await failed.send({op:'analyze',bytes:[1],referenceMode:'charuco',sheet:'{}',calibration:'bad',capture:'{}'})).type,'error');
  assert.deepEqual(failed.calls.map(c=>c.kind),['charuco']); assert.equal(failed.instances.length,0);
  const w=await photoWorker({failMeasure:true});
  assert.equal((await w.send({op:'measure',bytes:[1],referenceMode:'plain',paper:'letter',points:'{}',options:'{}'})).type,'error');
  assert.equal(w.instances[0].freed,true); assert.equal(w.calls[0].kind,'plain');
  assert.equal((await w.send({op:'analyze',bytes:[1],referenceMode:'unknown'})).type,'error');
  assert.equal(w.calls.length,1);
});

class Element {
  constructor(){this._value='';this.files=[];this.children=[];this.handlers={};this.hidden=false;this.disabled=false;this.textContent='';}
  get value(){return this._value;}
  set value(v){this._value=this.type==='textarea'?v.replace(/\r\n?/g,'\n'):v;if(this.type==='file' && v==='')this.files=[];}
  addEventListener(event,fn){this.handlers[event]=fn;}
  append(...items){this.children.push(...items);}
  replaceChildren(...items){this.children=items;}
  getContext(){const element=this,mark=(kind,args)=>(element.drawing ||= []).push([kind,...args]);return {
    drawImage(...args){mark('image',args);},save(){},restore(){},setLineDash(){},beginPath(){},moveTo(){},lineTo(){},closePath(){},stroke(){},arc(){},fill(){},
    fillRect(...args){mark('fill',args);},fillText(...args){(element.labels ||= []).push(args);mark('label',args);}};}
}
const file=(text,name='source.json')=>{const bytes=new TextEncoder().encode(text);return {name,size:bytes.length,arrayBuffer:async()=>bytes.buffer};};
async function photoPage({decode,materialsToken=null,strip=false}={}) {
  const e=Object.fromEntries([...read('photo.html').matchAll(/id="([^"]+)"/g)].map(m=>[m[1],new Element()]));
  for(const id of ['photo','sheet','calibration','cameraInput','cameraSheet','cameraImages','cameraDirectory','cameraNoise'])e[id].type='file';
  for(const id of ['pointFile','optionsFile','draftFile','sectionWidthFile','sectionDepthFile','triangulationInput','triangulationNoise','triangulationLensNoise','triangulationSheetNoise','triangulationReferenceScaleNoise','bodyFitModel','bodyFitInput','bodyFitSaved','bodyFitReviewImage','bodyPointsImage','bodyMaskFile','bodyCaptureImages','bodyCaptureCalibration','bodyCaptureSheet'])if(e[id])e[id].type='file';e.points.type='textarea';
  for(const [id,value] of Object.entries({referenceMode:'plain',paper:'auto',points:'{}',distance:'2500',depth:'0',click:'3',level:'1.5',bootstrap:'200',name:'across_back',cameraMode:'images',geometryOperation:'triangulate',bundleIterations:'50'}))e[id].value=value;
  for(const [id,value] of Object.entries({sectionLevel:'waist',sectionMode:'girth',sectionClothing:'0',sectionRatio:'1',sectionRatioSigma:'0',sectionTapeSigma:'10'}))e[id].value=value;
  e.bodyFitIterations.value='50';e.bodyFitEvaluations.value='100000';
  e.bodyFitStartIndex.value='1';e.bodyFitStartFrame.value='1';e.bodyCaptureRotation.value='0';
  const workers=[],urls=new Map(),closed=[],windowEvents={},popups=[]; let serial=0;
  class Worker {
    constructor(){this.messages=[];workers.push(this);}
    postMessage(m){assert.equal(this.dead,undefined);this.messages.push(m);}
    terminate(){this.dead=true;}
    async emit(m){await this.onmessage({data:m});}
  }
  class LocalURL extends URL {}
  LocalURL.createObjectURL=blob=>{const u=`blob:${++serial}`;urls.set(u,blob);return u;};
  LocalURL.revokeObjectURL=u=>{assert.equal(urls.delete(u),true);};
  const bitmap=()=>({width:1600,height:1200,close(){closed.push(this);}});
  const openerMessages=[],opener={closed:false,postMessage:(data,origin)=>openerMessages.push({data,origin})};
  const context=vm.createContext({Worker,URL:LocalURL,Blob,TextDecoder,JSON,Number,Set,Uint8Array,ArrayBuffer,
    createImageBitmap:decode || (async()=>bitmap()),
    document:{getElementById:id=>{assert.ok(e[id],`missing photo control ${id}`);return e[id];},createElement:()=>new Element()},
    crypto:{getRandomValues:a=>a.fill(7)},
    window:{opener,location:{href:'https://unit.invalid/photo.html'+(materialsToken?'?materialsReturn='+materialsToken:'')+(strip?'&strip=1':'')},addEventListener:(name,fn)=>{windowEvents[name]=fn;},open:url=>{
      const messages=[],target={closed:false,postMessage:(data,origin)=>messages.push({data,origin})};
      popups.push({url,target,messages});return target;
    }},
  });
  const module=new vm.SourceTextModule(read('photo-page.js'),{context,initializeImportMeta:m=>{m.url='https://unit.invalid/photo-page.js';}});
  await module.link(()=>{throw Error('unexpected photo page import');});await module.evaluate();
  const current=()=>workers.at(-1);
  function select(calibrated=true){
    e.photo.files=[file('image')];e.referenceMode.value='charuco';e.sheet.files=[file(' {"sheet":"λ"}\n')];
    e.calibration.files=calibrated?[file(' {"calibration":"retained"}\n')]:[];
    e.lensId.value='photo-lens';e.rotation.value='0';e.independence.value='Separate acquisition';
    e.referenceMode.handlers.change();
  }
  function scaleResult(request){const scale={ok:true,reference:'charuco',paper:'letter',mm_per_px:0.5,inliers:12,corners_detected:12,inlier_ids:[3],
    intrinsic_uncertainty:{retained:true},lens_input:{recomputed:true},warnings:[],image_input:{charuco_detection:{reference_input:{corners:[{id:3,point_px:[40,50]}]}}}};
    return {type:'result',request,scale,scaleText:JSON.stringify(scale),preview:new Uint8Array([1,2])};}
  async function analyze(){await e.analyze.onclick();const w=current();await w.emit(scaleResult(w.messages.at(-1).request));return w;}
  async function measure(){e.points.value='{"across_back":[[30,40],[80,40]]}';await e.measure.onclick();const w=current();await w.emit({type:'result',request:w.messages.at(-1).request,report:'{"records":[{"name":"across_back","value_mm":25,"sigma_mm":2}]}'});return w;}
  function selectCamera(mode='images'){
    e.cameraMode.value=mode;e.cameraInput.files=[file(mode==='images'?' {"views":[{"image":"first.png"},{"image":"second.png"}]}\n':' {"schema":"ftx-camera-calibration-input/1","views":[]}\n')];
    e.cameraSheet.files=[file(' {"sheet":"original λ"}\n')];e.cameraNoise.files=[file(' {"noise":"explicit source"}\n')];
    e.cameraImages.files=[file('first pixels','first.png'),file('second pixels','second.png')];e.cameraMode.handlers.change();
  }
  async function calibrate(report=cameraReport()){await e.cameraRun.onclick();const w=current();await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(report)});return w;}
  return {e,workers,urls,closed,current,select,analyze,measure,scaleResult,bitmap,selectCamera,calibrate,windowEvents,popups,opener,openerMessages};
}

test('photo records handoff transfers only the current exact measurement snapshot once to its own tab',async()=>{
  const p=await photoPage();assert.ok(p.e.openWorkbench,'Local photo-record handoff control');
  assert.equal(p.e.openWorkbench.disabled,true);p.select();await p.analyze();await p.measure();
  assert.equal(p.e.openWorkbench.disabled,false);
  const text=p.e.report.textContent;p.e.openWorkbench.onclick();p.e.openWorkbench.onclick();
  assert.equal(p.popups.length,1,'Only one pending tab');
  const popup=p.popups[0],token=new URL(popup.url).searchParams.get('photoImport');assert.match(token,/^[0-9a-f]{32}$/);
  const data={type:'ftx-photo-records-ready',token};
  for(const [origin,source,m] of [['https://foreign.invalid',popup.target,data],['https://unit.invalid',{},data],['https://unit.invalid',popup.target,{...data,token:'wrong'}]]) {
    p.windowEvents.message({origin,source,data:m});assert.equal(popup.messages.length,0);
  }
  const ready=()=>p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data});
  ready();assert.equal(popup.messages.length,1);assert.equal(popup.messages[0].data.type,'ftx-photo-records');
  assert.equal(await popup.messages[0].data.records.text(),text);assert.equal(popup.messages[0].origin,'https://unit.invalid');
  ready();assert.equal(popup.messages.length,1);
  p.e.openWorkbench.onclick();const stale=p.popups[1];p.e.points.handlers.input();assert.equal(p.e.openWorkbench.disabled,true);
  p.windowEvents.message({origin:'https://unit.invalid',source:stale.target,data:{type:'ftx-photo-records-ready',token:new URL(stale.url).searchParams.get('photoImport')}});
  assert.equal(stale.messages[0].data.type,'ftx-photo-records-cancelled');
});

test('photo strip returns use the originating recorder and omit wearer and girth instructions',async()=>{
  const token='ab'.repeat(16),p=await photoPage({materialsToken:token,strip:true}),e=p.e;
  assert.equal(e.returnMaterials.textContent,'Return to strip recorder');
  assert.equal(e.openWorkbench.hidden,true);assert.equal(e.sectionMaterials.hidden,true);
  p.select();await p.analyze();assert.match(e.status.textContent,/S0_FIT_2N_gauge/);
  await p.measure();e.returnMaterials.onclick();
  for(const type of ['ftx-photo-records-ready','ftx-materials-photo-received']){
    p.windowEvents.message({origin:'https://unit.invalid',source:p.opener,data:{type,token}});
  }
  assert.equal(await p.openerMessages[1].data.records.text(),e.report.textContent);
  assert.match(e.status.textContent,/strip recorder/);assert.doesNotMatch(e.status.textContent,/wearer/);
  assert.equal(e.returnMaterials.disabled,true);
});
test('photo material return offers only a current exact snapshot to its initiating session',async()=>{
  const token='ab'.repeat(16),p=await photoPage({materialsToken:token});assert.equal(p.e.returnMaterials.hidden,false);assert.equal(p.e.returnMaterials.disabled,true);
  p.select();await p.analyze();await p.measure();const raw=p.e.report.textContent;p.e.returnMaterials.onclick();
  assert.equal(p.openerMessages[0].data.type,'ftx-photo-records-offer');p.e.returnMaterials.onclick();assert.equal(p.openerMessages.length,1);
  for(const [origin,source] of [['https://foreign.invalid',p.opener],['https://unit.invalid',{}]]) {
    p.windowEvents.message({origin,source,data:{type:'ftx-photo-records-ready',token}});assert.equal(p.openerMessages.length,1);
  }
  p.windowEvents.message({origin:'https://unit.invalid',source:p.opener,data:{type:'ftx-photo-records-ready',token}});
  assert.equal(await p.openerMessages[1].data.records.text(),raw);
  p.windowEvents.message({origin:'https://unit.invalid',source:p.opener,data:{type:'ftx-materials-photo-received',token}});
  assert.equal(p.e.returnMaterials.disabled,true);assert.match(p.e.status.textContent,/received by Material Workbench/);
  p.e.returnMaterials.onclick();assert.equal(p.openerMessages.length,2);
});
test('photo material return withdraws changed snapshots and closes the one-use return on cancellation or exit',async()=>{
  const token='ab'.repeat(16),p=await photoPage({materialsToken:token});p.select();await p.analyze();await p.measure();
  p.e.returnMaterials.onclick();p.e.points.handlers.input();
  p.windowEvents.message({origin:'https://unit.invalid',source:p.opener,data:{type:'ftx-photo-records-ready',token}});
  assert.equal(p.openerMessages[1].data.type,'ftx-photo-records-cancelled');
  p.windowEvents.message({origin:'https://unit.invalid',source:p.opener,data:{type:'ftx-materials-photo-cancelled',token}});
  assert.equal(p.e.returnMaterials.disabled,true);assert.match(p.e.status.textContent,/cancelled this return/);
  const exited=await photoPage({materialsToken:token});exited.windowEvents.pagehide();assert.equal(exited.openerMessages[0].data.type,'ftx-photo-records-cancelled');
  const closed=await photoPage({materialsToken:token});closed.select();await closed.analyze();await closed.measure();closed.opener.closed=true;
  closed.e.returnMaterials.onclick();assert.equal(closed.openerMessages.length,0);assert.match(closed.e.status.textContent,/closed/);
  assert.equal((await photoPage()).e.returnMaterials.hidden,true);
});
test('photo controls retain exact local documents and explicitly asserted capture settings',async()=>{
  const p=await photoPage();p.select();await p.analyze();
  const m=p.current().messages[0];
  assert.equal(m.referenceMode,'charuco');assert.equal(m.sheet,' {"sheet":"λ"}\n');assert.equal(m.calibration,' {"calibration":"retained"}\n');
  assert.deepEqual(JSON.parse(m.capture),{capture_lens_id:'photo-lens',rotation_cw_deg:0,independent_calibration_evidence:'Separate acquisition'});
  assert.equal(p.e.image.width,1600);assert.equal(p.e.image.height,1200);assert.equal(p.e.measure.disabled,false);
  assert.match(p.e.summary.textContent,/Verified conditional lens uncertainty included/);
  for(const [name,expected] of [['photo-sheet.json',m.sheet],['photo-calibration.json',m.calibration],['photo-capture.json',m.capture]]){
    const link=p.e.sourceDownloads.children.find(a=>a.download===name);assert.ok(link);assert.equal(await p.urls.get(link.href).text(),expected);
  }
  await p.measure();assert.equal(p.e.result.hidden,false);
  p.e.clearCalibration.onclick();assert.equal(p.e.calibration.files.length,0);assert.equal(p.e.preview.hidden,true);assert.equal(p.e.measure.disabled,true);assert.equal(p.urls.size,0);
  await p.analyze();assert.equal(p.current().messages[0].calibration,'');assert.equal(p.current().messages[0].capture,'{}');
});

async function rulerPage() {
  const p=await photoPage({materialsToken:"1".repeat(32)}), {e}=p;
  p.select(); await p.analyze(); await p.measure();
  e.rulerRequired.checked=true; e.rulerRequired.handlers.change();
  e.rulerInstrument.value='Synthetic ticks'; e.rulerRepeats.value='2';
  e.rulerLength.value='200'; e.rulerLimit.value='0.1';
  e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  const click=x=>e.image.onclick({clientX:(x+.5)/2,clientY:20.25});
  const start=async()=>{e.rulerStart.onclick(); click(30); click(430); click(31); await click(431);};
  const reply=(worker,values,scaleText=e.scale.textContent)=>worker.emit({type:'result',request:worker.messages[0].request,
    scaleText,report:JSON.stringify({records:values.map((value_mm,i)=>({name:'ruler_'+(i+1),value_mm,sigma_mm:3})).reverse()})});
  return {...p,click,start,reply};
}
test('a magnified point is provisional, source-bound and never replaces an annotation by itself',async()=>{
  const p=await photoPage({materialsToken:'1'.repeat(32)}), {e}=p;
  p.select(); await p.analyze(); await p.measure();
  const original=e.points.value;
  e.finePlacement.checked=true;
  e.pointPicker.showModal=()=>{e.pointPicker.open=true;};
  e.pointPicker.close=()=>{e.pointPicker.open=false;};
  Object.assign(e.pointZoom,{width:81,height:51,getContext:()=>({clearRect(){},drawImage(){}})});
  e.image.getBoundingClientRect=()=>({left:20,top:60,width:320,height:240});
  const start=()=>e.image.onclick({clientX:20,clientY:60});
  start();
  assert.equal(e.pointPicker.open,true);
  for(const id of ['measure','openWorkbench','saveDraft','returnMaterials','sectionKeepWidth','rulerStart'])
    assert.equal(e[id].disabled,true,id);
  assert.equal(e.downloads.children.length,0);
  e.pointLeft.onclick(); assert.match(e.pointPosition.textContent,/edge.*X 0.*Y 0/);
  e.pointDown.onclick(); e.usePoint.onclick();
  start(); e.discardPoint.onclick(); assert.equal(e.points.value,original);
  assert.equal(e.cancelPoint.disabled,false);
  start(); e.pointRight.onclick(); e.usePoint.onclick();
  assert.deepEqual(JSON.parse(e.points.value).across_back,[[0,1],[1,0]]);
  start(); e.name.handlers.input(); assert.equal(e.pointPicker.open,false);
  start(); e.photo.handlers.change(); assert.equal(e.pointPicker.open,false);
  e.usePoint.onclick(); assert.equal(e.points.value,'{}');
});
test('known span keeps every signed residual separate and blocks evidence if any repeat fails',async()=>{
  const p=await rulerPage(), {e}=p, original=e.points.value;
  assert.equal(e.downloads.children.length,0); assert.equal(e.openWorkbench.disabled,true);
  for(const invalid of ['','0','-1','0.12','Infinity']) {
    e.rulerLimit.value=invalid; e.rulerStart.onclick(); assert.equal(e.rulerStart.disabled,false);
  }
  e.rulerLimit.value='0.1'; e.rulerStart.onclick();
  assert.equal(e.rulerLength.disabled,true);
  p.click(30); p.click(30); assert.match(e.rulerStatus.textContent,/different/);
  p.click(430); p.click(31); await p.click(431);
  assert.equal(e.points.value,original);
  const w=p.current(), m=w.messages[0];
  assert.equal(m.op,'measure'); assert.ok(m.calibration); assert.ok(m.sheet);
  assert.deepEqual(JSON.parse(m.points),{ruler_1:{points:[[30,40],[430,40]],depth_offset_mm:0},
    ruler_2:{points:[[31,40],[431,40]],depth_offset_mm:0}});
  await p.reply(w,[199.9,200.2]);
  const result=JSON.parse(await p.urls.get(e.rulerDownloads.children[0].href).text());
  assert.equal(result.passed,false); assert.equal(result.scale,e.scale.textContent);
  assert.deepEqual(result.trials.map(t=>[t.error_mm,t.absolute_error_mm,t.conditional_sigma_mm,t.passed]),
    [[-0.1,0.1,3,true],[0.2,0.2,3,false]]);
  assert.equal(e.rulerRows.children.length,2); assert.equal(e.downloads.children.length,0);
  for(const id of ['measure','openWorkbench','returnMaterials','sectionKeepWidth','sectionKeepDepth']) assert.equal(e[id].disabled,true,id);
  await e.measure.onclick(); assert.equal(p.current(),w);
  e.rulerReset.onclick(); assert.equal(e.rulerDownloads.children.length,0);
  await p.start(); await p.reply(p.current(),[199.9,200.1]);
  e.points.handlers.input(); assert.equal(e.measure.disabled,false);
  await e.measure.onclick(); const wearer=p.current(); assert.equal(wearer.messages[0].points,original);
  await wearer.emit({type:'result',request:wearer.messages[0].request,scaleText:e.scale.textContent,report:'{"records":[]}'});
  assert.equal(e.openWorkbench.disabled,false); assert.equal(e.sectionKeepWidth.disabled,false);
  e.click.value='2'; e.click.handlers.input();
  assert.equal(e.rulerDownloads.children.length,0); assert.equal(e.measure.disabled,true); assert.equal(e.openWorkbench.disabled,true);
});
test('two spans freeze separate limits, refuse reuse in reverse and never average away a failed mark',async()=>{
  const p=await rulerPage(), {e}=p;
  e.rulerSecond.checked=true; e.rulerSecond.handlers.change();
  assert.equal(e.rulerSecondFields.hidden,false);
  e.rulerInstrumentB.value='Synthetic cross marks'; e.rulerLengthB.value='120'; e.rulerLimitB.value='0.01';
  e.rulerStart.onclick(); assert.equal(e.rulerStart.disabled,false);
  e.rulerLimitB.value='0.2'; await p.start();
  assert.match(e.rulerStatus.textContent,/Span B.*1 of 2/);
  for(const id of ['rulerSecond','rulerInstrumentB','rulerLimit','rulerLengthB','rulerRepeats','measure'])
    assert.equal(e[id].disabled,true,id);
  p.click(431); p.click(31); assert.match(e.rulerStatus.textContent,/repeat span A/);
  e.rulerCancelMark.onclick(); assert.match(e.rulerStatus.textContent,/first/);
  p.click(50); p.click(290); p.click(51); await p.click(291);
  const w=p.current(), m=w.messages[0];
  const pairs=JSON.parse(m.points);
  assert.deepEqual(pairs.ruler_b_1,{points:[[50,40],[290,40]],depth_offset_mm:0});
  const values={ruler_1:200.1,ruler_2:199.9,ruler_b_1:119.8,ruler_b_2:120.3};
  const records=Object.entries(values).map(([name,value_mm])=>({name,value_mm,sigma_mm:5})).reverse();
  await w.emit({type:'result',request:m.request,scaleText:e.scale.textContent,report:JSON.stringify({records})});
  const result=JSON.parse(await p.urls.get(e.rulerDownloads.children[0].href).text());
  assert.deepEqual(result.spans.map(s=>[s.span,s.known_mm,s.max_error_mm,s.passed]),[['A',200,0.1,true],['B',120,0.2,false]]);
  assert.deepEqual(result.trials.map(t=>[t.span,t.repeat,t.error_mm,t.passed]),
    [['A',1,0.1,true],['A',2,-0.1,true],['B',1,-0.2,true],['B',2,0.3,false]]);
  assert.equal(result.passed,false); assert.match(e.rulerStatus.textContent,/span B/i);
  for(const id of ['measure','openWorkbench','returnMaterials','sectionKeepWidth','sectionKeepDepth'])
    assert.equal(e[id].disabled,true,id);
  e.rulerReset.onclick(); e.rulerSecond.checked=false; e.rulerSecond.handlers.change();
  assert.equal(e.rulerSecondFields.hidden,true); assert.equal(e.rulerDownloads.children.length,0);
  await p.start(); await p.reply(p.current(),[200,200]);
  const single=JSON.parse(await p.urls.get(e.rulerDownloads.children[0].href).text());
  assert.equal(single.known_mm,200); assert.equal(single.spans,undefined); assert.equal(single.passed,true);
});
test('ruler checks cannot survive cancellation, omitted repeats, changed calibration or imported settings',async()=>{
  const p=await rulerPage(), {e}=p;
  await p.start(); const stale=p.current(); e.cancel.onclick(); await p.reply(stale,[200,200]);
  assert.equal(e.measure.disabled,true); assert.equal(e.rulerStart.disabled,false);
  await p.start(); await p.reply(p.current(),[200]);
  assert.match(e.error.textContent,/Incomplete/); assert.equal(e.measure.disabled,true);
  await p.start(); await p.reply(p.current(),[200,200]); assert.equal(e.measure.disabled,false);
  e.optionsFile.files=[file('{"seed":18446744073709551615}')]; await e.optionsFile.handlers.change();
  assert.equal(e.measure.disabled,true); assert.equal(e.rulerDownloads.children.length,0);
  await p.start(); assert.equal(p.current().messages[0].options,'{"seed":18446744073709551615}');
  await p.reply(p.current(),[200,200],'{"changed":true}');
  assert.equal(e.preview.hidden,true); assert.equal(e.measure.disabled,true); assert.equal(p.urls.size,0);
  await p.analyze(); await p.start(); await p.reply(p.current(),[200,200]);
  e.lensId.handlers.input(); assert.equal(e.rulerDownloads.children.length,0); assert.equal(e.measure.disabled,true);
});
test('photo canvas replacement sends the new endpoints with their original measurement annotations',async()=>{
  const p=await photoPage();p.select();await p.analyze();
  const across={points:[[30,40],[80,40]],view:'back',depth_offset_mm:40,definition_id:'across_back'};
  const other=[[5,6],[9,10]];
  p.e.points.value=JSON.stringify({across_back:across,arm_length:other});p.e.points.handlers.input();
  p.e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  p.e.image.onclick({clientX:30.25,clientY:40.25});
  assert.deepEqual(JSON.parse(p.e.points.value).across_back,across);
  p.e.image.onclick({clientX:70.25,clientY:80.25});
  await p.e.measure.onclick();
  assert.deepEqual(JSON.parse(p.current().messages[0].points),{
    across_back:{...across,points:[[60,80],[140,160]]},arm_length:other,
  });
});

test('photo canvas replacement leaves invalid input untouched and reports a failed edit',async()=>{
  const p=await photoPage();p.select();await p.analyze();
  p.e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  for(const text of ['{','{"across_back":{"points":"xy"}}']){
    p.e.points.value=text;p.e.points.handlers.input();
    p.e.image.onclick({clientX:30.25,clientY:40.25});p.e.image.onclick({clientX:70.25,clientY:80.25});
    assert.equal(p.e.points.value,text);
    assert.ok(p.e.error.textContent);assert.equal(p.e.cancelPoint.disabled,true);
    assert.doesNotMatch(p.e.clickStatus.textContent,/added/i);assert.doesNotMatch(p.e.status.textContent,/pairs changed/i);
  }
});

test('photo pair removal keeps other annotations and cancels stale measurement replies',async()=>{
  for(const completed of [false,true]){
    const p=await photoPage();p.select();await p.analyze();
    assert.ok(p.e.removePair,'Remove only the named photo pair');
    const other={points:[[90,110],[110,140]],view:'front',depth_offset_mm:0};
    p.e.points.value=JSON.stringify({across_back:[[30,40],[80,40]],arm_length:other});p.e.points.handlers.input();
    const sourceLinks=p.e.sourceDownloads.children.map(a=>a.href);
    await p.e.measure.onclick();const old=p.current(),request=old.messages[0].request;
    if(completed){
      await old.emit({type:'result',request,report:'{"records":[{"name":"across_back","value_mm":25,"sigma_mm":2}]}'});
      assert.equal(p.e.result.hidden,false);assert.equal(p.e.downloads.children.length,3);
    }
    assert.equal(p.e.removePair.disabled,false,'Saved pairs can be edited during or after a measurement');
    p.e.removePair.onclick();
    assert.equal(old.dead,true);assert.deepEqual(JSON.parse(p.e.points.value),{arm_length:other});
    assert.equal(p.e.result.hidden,true);assert.equal(p.e.downloads.children.length,0);
    assert.match(p.e.status.textContent,/removed/);
    assert.equal(p.e.preview.hidden,false);assert.equal(p.e.measure.disabled,false);
    assert.deepEqual(p.e.sourceDownloads.children.map(a=>a.href),sourceLinks);
    assert.equal(p.urls.size,sourceLinks.length);for(const url of sourceLinks)assert.equal(p.urls.has(url),true);
    await old.emit({type:'result',request,report:'{"records":[]}'});
    assert.equal(p.e.result.hidden,true);assert.equal(p.e.downloads.children.length,0);
    await p.e.measure.onclick();assert.deepEqual(JSON.parse(p.current().messages[0].points),{arm_length:other});
    for(const name of ['missing','  ']){
      p.e.name.value=name;p.e.name.handlers.input();
      const unchanged=p.e.points.value;assert.equal(p.e.removePair.disabled,true);
      p.e.removePair.onclick();assert.equal(p.e.points.value,unchanged);
    }
    for(const text of ['{','[]','null']){
      p.e.points.value=text;p.e.points.handlers.input();
      assert.equal(p.e.removePair.disabled,true);p.e.removePair.onclick();assert.equal(p.e.points.value,text);
    }
  }
});

test('pending photo click cancellation preserves exact saved pairs and permits re-addition',async()=>{
  const p=await photoPage();p.select();await p.analyze();
  assert.ok(p.e.cancelPoint,'Cancel only the first click');
  const saved=' {"across_back":[[30,40],[80,40]],"arm_length":{"points":[[5,6],[9,10]],"view":"front"}}\n';
  p.e.points.value=saved;p.e.points.handlers.input();
  p.e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  p.e.image.onclick({clientX:50.25,clientY:60.25});
  assert.equal(p.e.measure.disabled,true);assert.equal(p.e.cancelPoint.disabled,false);
  p.e.cancelPoint.onclick();assert.equal(p.e.points.value,saved);
  assert.match(p.e.status.textContent,/cancelled/);
  assert.equal(p.e.cancelPoint.disabled,true);assert.equal(p.e.measure.disabled,false);
  p.e.image.onclick({clientX:30.25,clientY:40.25});assert.equal(p.e.points.value,saved);
  p.e.image.onclick({clientX:70.25,clientY:80.25});
  const pairs=JSON.parse(p.e.points.value);
  assert.deepEqual(pairs.across_back,[[60,80],[140,160]]);assert.deepEqual(pairs.arm_length,JSON.parse(saved).arm_length);
  p.e.image.onclick({clientX:40.25,clientY:50.25});p.e.removePair.onclick();
  assert.equal(p.e.cancelPoint.disabled,true);assert.deepEqual(JSON.parse(p.e.points.value),{arm_length:pairs.arm_length});
  p.e.image.onclick({clientX:60.25,clientY:70.25});assert.equal(p.e.measure.disabled,true);
  assert.equal(JSON.parse(p.e.points.value).across_back,undefined,'Removal also discards the pending replacement');
  p.e.cancelPoint.onclick();p.e.clearPoints.onclick();
  assert.equal(p.e.points.value,'{}');assert.equal(p.e.removePair.disabled,true);assert.equal(p.e.cancelPoint.disabled,true);
  assert.match(p.e.clickStatus.textContent,/cleared/);
  assert.match(p.e.status.textContent,/cleared/);
  p.e.image.onclick({clientX:60.25,clientY:70.25});p.e.name.value='shoulder_length';p.e.name.handlers.input();
  assert.equal(p.e.clickStatus.textContent,'');assert.equal(p.e.cancelPoint.disabled,true);
});

test('photo annotation drafts save work before measurement and restore exact bound sources',async()=>{
  const p=await photoPage();assert.ok(p.e.saveDraft,'Save unfinished annotation work');
  assert.equal(p.e.saveDraft.disabled,true);p.select();await p.analyze();
  const points=' {\r\n"across_back":[[30,40],[80,40]]\r\n}\r\n',opts=' {"seed":18446744073709551615,"bootstrap":19}\r\n';
  p.e.pointFile.files=[file(points)];await p.e.pointFile.handlers.change();
  p.e.optionsFile.files=[file(opts)];await p.e.optionsFile.handlers.change();
  p.e.saveDraft.onclick();
  const link=p.e.draftDownloads.children.find(a=>a.download==='photo-annotations.json');assert.ok(link);
  const text=await p.urls.get(link.href).text(),saved=JSON.parse(text);
  assert.deepEqual(saved,{schema:'ftx-photo-annotations/1',scale:p.e.scale.textContent,points,options:opts});
  assert.equal(p.e.downloads.children.length,0);assert.equal(p.e.result.hidden,true);
  p.e.clearPoints.onclick();assert.equal(p.e.draftDownloads.children.length,0);
  p.e.useFormOptions.onclick();
  p.e.draftFile.files=[file(text)];await p.e.draftFile.handlers.change();
  assert.equal(p.e.points.value,points.replace(/\r\n/g,'\n'));assert.equal(p.e.optionsSource.textContent,opts);
  assert.equal(p.e.draftFile.files.length,0);assert.equal(p.e.click.disabled,true);
  await p.e.measure.onclick();const w=p.current();assert.equal(w.messages[0].points,points);assert.equal(w.messages[0].options,opts);
  await w.emit({type:'error',request:w.messages[0].request,message:'bootstrap refused'});
  assert.equal(p.e.result.hidden,true);assert.equal(p.e.saveDraft.disabled,false);
  p.e.saveDraft.onclick();assert.ok(p.e.draftDownloads.children.find(a=>a.download==='photo-annotations.json'),'Refused work remains saveable');
  p.e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  p.e.image.onclick({clientX:30.25,clientY:40.25});assert.equal(p.e.saveDraft.disabled,true);
  assert.equal(p.e.draftDownloads.children.length,0);p.e.cancelPoint.onclick();assert.equal(p.e.saveDraft.disabled,false);
});

test('photo annotation draft loading refuses wrong sources atomically and ignores superseded reads',async()=>{
  const p=await photoPage();assert.ok(p.e.draftFile,'Restore source-bound annotation work');p.select();await p.analyze();
  const points=' {"arm_length":[[3,4],[8,4]]}\n',opts=' {"seed":7}\n';
  p.e.pointFile.files=[file(points)];await p.e.pointFile.handlers.change();
  p.e.optionsFile.files=[file(opts)];await p.e.optionsFile.handlers.change();
  const draft={schema:'ftx-photo-annotations/1',scale:p.e.scale.textContent,points:'{"across_back":[[1,2],[3,4]]}',options:'{"seed":9}'};
  const load=async f=>{p.e.draftFile.files=[f];await p.e.draftFile.handlers.change();};
  for(const bad of [null,[],{}, {...draft,scale:draft.scale+' '},{...draft,schema:'fabric-measurements/1'},
    {...draft,extra:true},{...draft,points:'{"bad":null}'},{...draft,options:'{"records":[]}'},
    {...draft,options:7},{...draft,points:' '.repeat(256*1024)+'{}'},{...draft,options:' '.repeat(256*1024)+'{}'}]){
    await load(file(JSON.stringify(bad)));assert.ok(p.e.error.textContent);
    assert.equal(p.e.points.value,points);assert.equal(p.e.optionsSource.textContent,opts);
  }
  for(const bytes of [new Uint8Array([255]),new TextEncoder().encode('\ufeff{}'),new TextEncoder().encode('{')]){
    await load({size:bytes.length,arrayBuffer:async()=>bytes.buffer});assert.ok(p.e.error.textContent);
    assert.equal(p.e.points.value,points);assert.equal(p.e.optionsSource.textContent,opts);
  }
  let reads=0;await load({size:32*1024*1024+1,arrayBuffer:async()=>{reads++;return new ArrayBuffer(0);}});assert.equal(reads,0);
  await load({size:1,arrayBuffer:async()=>{throw Error('active draft read failure');}});
  assert.match(p.e.error.textContent,/active draft read failure/);assert.equal(p.e.optionsSource.textContent,opts);assert.equal(p.e.points.value,points);
  for(const reject of [false,true])for(const change of ['source','points','options','cancel','replacement']){
    const q=await photoPage();q.select();await q.analyze();let finish;
    const text=JSON.stringify({...draft,scale:q.e.scale.textContent}),read=new Promise((resolve,fail)=>{finish=()=>reject?fail(Error('late draft failure')):resolve(new TextEncoder().encode(text).buffer);});
    q.e.draftFile.files=[{size:text.length,arrayBuffer:()=>read}];const old=q.e.draftFile.handlers.change();
    if(change==='source'){q.e.photo.handlers.change();await q.analyze();}
    if(change==='points'){q.e.points.value=points;q.e.points.handlers.input();}
    if(change==='options'){q.e.optionsFile.files=[file(opts)];await q.e.optionsFile.handlers.change();}
    if(change==='cancel')q.e.cancel.onclick();
    if(change==='replacement'){q.e.draftFile.files=[file(text)];await q.e.draftFile.handlers.change();}
    await q.e.measure.onclick();const worker=q.current(),before=[q.e.points.value,q.e.optionsSource.textContent,q.e.status.textContent];
    finish();await old;assert.deepEqual([q.e.points.value,q.e.optionsSource.textContent,q.e.status.textContent],before,change);
    assert.equal(worker.dead,undefined,change);
  }
});

test('saved photo settings replay exact source and explicitly replace inactive form values',async()=>{
  const p=await photoPage();assert.ok(p.e.optionsFile,'Replay saved measurement settings');
  p.select();await p.analyze();
  const raw=' {\r\n"camera_distance_mm":3100,"click_px":2,"bootstrap":80,"seed":18446744073709551615\r\n}\r\n';
  p.e.optionsFile.files=[file(raw)];await p.e.optionsFile.handlers.change();
  assert.equal(p.e.optionsSource.textContent,raw);assert.equal(p.e.optionsFile.files.length,0);
  for(const id of ['distance','depth','click','level','bootstrap'])assert.equal(p.e[id].disabled,true,id);
  assert.equal(p.e.useFormOptions.disabled,false);assert.match(p.e.optionsSummary.textContent,/imported/i);
  p.e.points.value='{"across_back":[[30,40],[80,40]]}';await p.e.measure.onclick();
  const w=p.current();assert.equal(w.messages[0].options,raw);
  await w.emit({type:'result',request:w.messages[0].request,report:'{"records":[]}'});
  const link=p.e.downloads.children.find(a=>a.download==='photo-options.json');
  assert.equal(await p.urls.get(link.href).text(),raw);
  p.e.name.handlers.input();p.e.cancel.onclick();p.e.photo.handlers.change();await p.analyze();
  await p.measure();assert.equal(p.current().messages[0].options,raw,'Accepted settings remain explicit across source changes');
  p.e.useFormOptions.onclick();assert.equal(p.e.optionsSource.textContent,'');
  for(const id of ['distance','depth','click','level','bootstrap'])assert.equal(p.e[id].disabled,false,id);
  assert.equal(p.e.downloads.children.length,0);assert.equal(p.e.result.hidden,true);
  await p.measure();assert.deepEqual(JSON.parse(p.current().messages[0].options),{depth_offset_mm:0,camera_distance_mm:2500,click_px:3,sheet_level_sigma_deg:1.5,bootstrap:200,seed:0});
});

test('saved photo settings refuse wrong files atomically and discard stale reads',async()=>{
  const p=await photoPage();assert.ok(p.e.optionsFile,'Atomic saved-settings reader');p.select();await p.analyze();
  const raw=' {"bootstrap":100,"seed":17}\n';
  const load=async f=>{p.e.optionsFile.files=[f];await p.e.optionsFile.handlers.change();};
  await load(file(raw));
  for(const text of ['{','null','[]','\ufeff{}','{"records":[]}','{"across_back":[[1,2],[3,4]]}']){
    await load(file(text));assert.equal(p.e.optionsSource.textContent,raw);assert.ok(p.e.error.textContent);
  }
  let oversizedReads=0;
  await load({size:256*1024+1,arrayBuffer:async()=>{oversizedReads++;return new ArrayBuffer(0);}});
  assert.equal(oversizedReads,0);assert.equal(p.e.optionsSource.textContent,raw);
  await load({size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer});
  assert.ok(p.e.error.textContent);assert.equal(p.e.optionsSource.textContent,raw);
  for(const reject of [false,true])for(const change of ['source','points','form','cancel','replacement']){
    const q=await photoPage();q.select();await q.analyze();
    q.e.optionsFile.files=[file(raw)];await q.e.optionsFile.handlers.change();
    let finish;const read=new Promise((resolve,fail)=>{finish=()=>reject?fail(Error('late read failure')):resolve(new TextEncoder().encode('{"seed":99}').buffer);});
    q.e.optionsFile.files=[{size:11,arrayBuffer:()=>read}];const old=q.e.optionsFile.handlers.change();
    if(change==='source')q.e.photo.handlers.change();
    if(change==='points')q.e.points.handlers.input();
    if(change==='form')q.e.useFormOptions.onclick();
    if(change==='cancel')q.e.cancel.onclick();
    if(change==='replacement'){q.e.optionsFile.files=[file('{"seed":42}')];await q.e.optionsFile.handlers.change();}
    if(change==='source')await q.analyze();
    q.e.points.value='{"across_back":[[30,40],[80,40]]}';await q.e.measure.onclick();
    const worker=q.current(),before=q.e.optionsSource.textContent,message=q.e.status.textContent;
    finish();await old;assert.equal(q.e.optionsSource.textContent,before,change);
    assert.equal(q.e.status.textContent,message,change);assert.equal(worker.dead,undefined,change);
    await worker.emit({type:'result',request:worker.messages[0].request,report:'{"records":[]}'});
    assert.equal(q.e.result.hidden,false,change);
  }
});

test('saved photo points reload exact source while display and edits retain their own text',async()=>{
  const p=await photoPage();assert.ok(p.e.pointFile,'Load saved point annotations directly');
  assert.equal(p.e.pointFile.disabled,true);p.select();await p.analyze();
  const raw=' {\r\n"across_back":[[30,40],[80,40]],"arm_length":{"points":[[5,6],[9,10]],"view":"front"}\r\n}\r\n';
  const load=async()=>{p.e.pointFile.files=[file(raw,'saved-points.json')];await p.e.pointFile.handlers.change();};
  const sent=async()=>{await p.e.measure.onclick();return p.current().messages[0].points;};
  await load();assert.equal(p.e.points.value,raw.replace(/\r\n/g,'\n'));assert.equal(p.e.pointFile.files.length,0);
  p.e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  p.e.image.onclick({clientX:50.25,clientY:60.25});p.e.cancelPoint.onclick();
  p.e.distance.handlers.input();assert.equal(await sent(),raw);
  const w=p.current();await w.emit({type:'result',request:w.messages[0].request,report:'{"records":[]}'});
  const download=p.e.downloads.children.find(a=>a.download==='photo-points.json');
  assert.equal(await p.urls.get(download.href).text(),raw);
  for(const edit of ['input','remove','canvas','clear']){
    await load();
    if(edit==='input')p.e.points.handlers.input();
    if(edit==='remove')p.e.removePair.onclick();
    if(edit==='canvas'){p.e.image.onclick({clientX:30.25,clientY:40.25});p.e.image.onclick({clientX:70.25,clientY:80.25});}
    if(edit==='clear')p.e.clearPoints.onclick();
    assert.equal(await sent(),p.e.points.value,edit);assert.notEqual(p.current().messages[0].points,raw,edit);
  }
});

test('saved photo point reads are bounded, atomic and cannot replace newer edits or sources',async()=>{
  const p=await photoPage();assert.ok(p.e.pointFile,'Bounded saved-point reader');p.select();await p.analyze();
  const saved=' {"across_back":[[30,40],[80,40]]}\n';p.e.points.value=saved;p.e.points.handlers.input();
  for(const text of ['{','[]','null','\ufeff{}','{"schema":"fabric-measurements/1","records":[]}',
    '{"bad":null}','{"bad":[[1,2]]}','{"bad":[[1,2],[3,"four"]]}']){
    p.e.pointFile.files=[file(text)];await p.e.pointFile.handlers.change();
    assert.equal(p.e.points.value,saved);assert.ok(p.e.error.textContent);assert.equal(p.e.cancel.disabled,true);
  }
  let oversizedReads=0;
  for(const invalid of [
    {size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer},
    {size:256*1024+1,arrayBuffer:async()=>{++oversizedReads;return new TextEncoder().encode(saved).buffer;}},
  ]){
    p.e.pointFile.files=[invalid];await p.e.pointFile.handlers.change();
    assert.equal(p.e.points.value,saved);assert.ok(p.e.error.textContent);
  }
  assert.equal(oversizedReads,0,'Oversized point JSON must be rejected before reading');
  for(const change of ['source','input','clear','cancel','remove','replace'])for(const fails of [false,true]){
    const q=await photoPage();q.select();await q.analyze();q.e.points.value=saved;q.e.points.handlers.input();
    let resolve,reject;q.e.pointFile.files=[{size:32,arrayBuffer:()=>new Promise((yes,no)=>{resolve=yes;reject=no;})}];
    const old=q.e.pointFile.handlers.change();assert.equal(q.e.cancel.disabled,false);let newest;
    if(change==='source')q.e.photo.handlers.change();
    if(change==='input'){q.e.points.value='{"arm_length":[[4,5],[6,7]]}';q.e.points.handlers.input();}
    if(change==='clear')q.e.clearPoints.onclick();
    if(change==='cancel')q.e.cancel.onclick();
    if(change==='remove')q.e.removePair.onclick();
    if(change==='replace'){
      q.e.pointFile.files=[file('{"arm_length":[[4,5],[6,7]]}')];await q.e.pointFile.handlers.change();
      await q.e.measure.onclick();newest=q.current();
    }
    const before=q.e.points.value,message=q.e.status.textContent;
    if(fails)reject(Error('Old source read failed'));else resolve(new TextEncoder().encode('{"old":[[1,2],[3,4]]}').buffer);
    await old;assert.equal(q.e.points.value,before,change);assert.equal(q.e.status.textContent,message,change);
    if(newest)assert.equal(newest.dead,undefined,'An old read cannot terminate a newer measurement');
  }
});

test('every reference or capture edit cancels pending measurement and withdraws old scale and downloads',async()=>{
  for(const id of ['referenceMode','sheet','calibration','lensId','rotation','independence']){
    const p=await photoPage();p.select();await p.analyze();await p.measure();
    await p.e.measure.onclick();const pending=p.current(),request=pending.messages[0].request;
    p.e[id].handlers[['lensId','independence'].includes(id)?'input':'change']();
    assert.equal(pending.dead,true,id);assert.equal(p.e.measure.disabled,true,id);assert.equal(p.e.preview.hidden,true,id);assert.equal(p.urls.size,0,id);
    await pending.emit({type:'result',request,report:'{"records":[]}'});
    assert.equal(p.e.result.hidden,true,id);assert.equal(p.e.downloads.children.length,0,id);
  }
});

test('superseded source reads and preview decodes cannot publish stale calibrated output',async()=>{
  const p=await photoPage();p.select();let release;
  p.e.calibration.files=[{size:10,arrayBuffer:()=>new Promise(resolve=>{release=resolve;})}];
  const run=p.e.analyze.onclick();p.e.sheet.handlers.change();release(new TextEncoder().encode('{}').buffer);await run;
  assert.equal(p.workers.length,0);assert.equal(p.urls.size,0);
  let decoded;const q=await photoPage({decode:()=>new Promise(resolve=>{decoded=resolve;})});q.select();await q.e.analyze.onclick();
  const pending=q.current().emit(q.scaleResult(q.current().messages[0].request));q.e.independence.handlers.input();
  const bitmap=q.bitmap();decoded(bitmap);await pending;
  assert.equal(q.closed[0],bitmap);assert.equal(q.e.preview.hidden,true);assert.equal(q.urls.size,0);
});

test('a rejected stale preview decode cannot cancel a newer worker or erase its published scale',async()=>{
  for(const publishNew of [false,true]){
    let rejectOld,decodes=0;
    const p=await photoPage({decode:()=>++decodes===1?new Promise((_,reject)=>{rejectOld=reject;}):Promise.resolve(p.bitmap())});
    p.select();await p.e.analyze.onclick();const old=p.current();
    const pending=old.emit(p.scaleResult(old.messages[0].request));
    p.e.calibration.handlers.change();await p.e.analyze.onclick();const current=p.current();
    if(publishNew)await current.emit(p.scaleResult(current.messages[0].request));
    rejectOld(Error('old preview cannot decode'));await pending;
    assert.equal(p.e.error.textContent,'');
    if(publishNew){assert.equal(p.e.preview.hidden,false);assert.equal(p.e.measure.disabled,false);assert.ok(p.urls.size>0);}
    else {assert.equal(current.dead,undefined);assert.equal(p.e.cancel.disabled,false);}
  }
});

test('photo source budgets and malformed UTF-8 refuse before worker creation',async()=>{
  for(const [id,size] of [['sheet',256*1024+1],['calibration',16*1024*1024+1]]){
    const p=await photoPage();p.select();let read=false;p.e[id].files=[{size,arrayBuffer:async()=>{read=true;return new ArrayBuffer(0);}}];
    await p.e.analyze.onclick();assert.equal(read,false);assert.equal(p.workers.length,0);assert.match(p.e.error.textContent,/at most/);
  }
  const p=await photoPage();p.select();p.e.sheet.files=[{size:2,arrayBuffer:async()=>new Uint8Array([0xc3,0x28]).buffer}];
  await p.e.analyze.onclick();assert.equal(p.workers.length,0);assert.notEqual(p.e.error.textContent,'');
});

test('ordinary point edits and cancellation preserve current scale but remove previous measurements',async()=>{
  const p=await photoPage();p.select(false);await p.analyze();await p.measure();const sourceCount=p.e.sourceDownloads.children.length;
  p.e.points.handlers.input();assert.equal(p.e.preview.hidden,false);assert.equal(p.e.measure.disabled,false);assert.equal(p.e.downloads.children.length,0);
  assert.equal(p.urls.size,sourceCount);await p.e.measure.onclick();const w=p.current();p.e.cancel.onclick();
  assert.equal(w.dead,true);assert.equal(p.e.cancel.disabled,true);assert.equal(p.urls.size,sourceCount);
});

test('manual point JSON edits abandon the previous unfinished canvas pair',async()=>{
  const p=await photoPage();p.select(false);await p.analyze();
  p.e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  const click=(x,y)=>p.e.image.onclick({clientX:(x+.5)/2,clientY:(y+.5)/2});
  click(100,120);
  const typed='{"across_back":[[30,40],[80,40]]}';
  p.e.points.value=typed;p.e.points.handlers.input();
  click(200,240);
  assert.equal(p.e.points.value,typed,'the next click starts a new pair, not a pair with the old first click');
  click(500,540);
  assert.deepEqual(JSON.parse(p.e.points.value).across_back,[[200,240],[500,540]]);
});

test('an unfinished canvas pair withdraws results and cannot launch measurement',async()=>{
  const p=await photoPage();p.select(false);await p.analyze();await p.measure();
  p.e.image.getBoundingClientRect=()=>({left:0,top:0,width:800,height:600});
  const click=x=>p.e.image.onclick({clientX:(x+.5)/2,clientY:20.25});
  click(100);assert.equal(p.e.measure.disabled,true);assert.equal(p.e.downloads.children.length,0);
  const workers=p.workers.length;await p.e.measure.onclick();assert.equal(p.workers.length,workers);
  click(200);assert.equal(p.e.measure.disabled,false);
  assert.deepEqual(JSON.parse(p.e.points.value).across_back,[[100,40],[200,40]]);
  click(300);assert.equal(p.e.measure.disabled,true);
  p.e.clearPoints.onclick();assert.equal(p.e.measure.disabled,false);
  assert.equal(p.e.points.value,'{}');
});

test('camera worker acquires each exact declared image sequentially and retains the ordinary report',async()=>{
  const w=await photoWorker(),reads=[],input=' {"views":[{"image":"a.png"},{"image":"nested/b.jpg"}]}\n';
  let releaseFirst,notifyRead;const firstRead=new Promise(resolve=>{notifyRead=resolve;});
  const running=w.send({request:41,op:'calibrate-images',input,sheet:' sheet λ ',noise:' explicit noise ',images:[
    {id:'nested/b.jpg',file:{size:1,arrayBuffer:async()=>{reads.push('b');assert.ok(w.calls.some(c=>c.kind==='image'&&c.id==='a.png'));return new Uint8Array([2]).buffer;}}},
    {id:'a.png',file:{size:1,arrayBuffer:()=>{reads.push('a');return new Promise(resolve=>{releaseFirst=resolve;notifyRead();});}}},
  ]});
  await Promise.race([firstRead,running.then(()=>{throw Error('worker finished before acquiring the first image');})]);
  assert.deepEqual(reads,['a']);releaseFirst(new Uint8Array([1]).buffer);
  const result=await running;
  assert.deepEqual(reads,['a','b']);assert.equal(result.type,'result');assert.equal(result.request,41);
  assert.deepEqual(w.calls[0],{kind:'calibration',input,sheet:' sheet λ ',noise:' explicit noise '});
  assert.deepEqual(w.calls.filter(c=>c.kind==='image').map(c=>c.id),['a.png','nested/b.jpg']);
  assert.equal(w.sent.filter(m=>m.type==='calibration-view').length,2);assert.equal(w.instances[0].freed,true);
  assert.deepEqual(JSON.parse(result.report),cameraReport());
});

test('camera worker refuses incomplete, duplicate and oversized selections before reading, and frees failed acquisition',async()=>{
  const input='{"views":[{"image":"a.png"},{"image":"b.png"}]}';
  for(const ids of [['a.png'],['a.png','a.png'],['a.png','other.png']]){
    const w=await photoWorker();let reads=0;
    const result=await w.send({op:'calibrate-images',input,sheet:'{}',noise:'',images:ids.map(id=>({id,file:{size:1,arrayBuffer:async()=>{reads++;return new ArrayBuffer(1);}}}))});
    assert.equal(result.type,'error');assert.equal(reads,0);assert.equal(w.instances[0].freed,true);assert.ok(!w.calls.some(c=>c.kind==='finish'));
  }
  const w=await photoWorker({failImage:true});
  const result=await w.send({op:'calibrate-images',input,sheet:'{}',noise:'',images:['a.png','b.png'].map(id=>({id,file:file('pixels',id)}))});
  assert.equal(result.type,'error');assert.equal(w.instances[0].freed,true);assert.equal(w.calls.filter(c=>c.kind==='image').length,1);
  assert.ok(!w.calls.some(c=>c.kind==='finish'));
  const oversized=await photoWorker();let read=false;
  assert.equal((await oversized.send({op:'calibrate-images',input:'{"views":[{"image":"a.png"}]}',sheet:'{}',noise:'',
    images:[{id:'a.png',file:{size:64*1024*1024+1,arrayBuffer:async()=>{read=true;}}}]})).type,'error');
  assert.equal(read,false);assert.equal(oversized.instances[0].freed,true);
});

test('coordinate camera calibration preserves the exact noise request and rejected diagnostics',async()=>{
  const report=cameraReport({status:'UNOBSERVABLE',solution:null,flags:['insufficient independent tilt']}),w=await photoWorker({calibrationReport:report});
  const input=' {"coordinates":"original λ"}\n',noise=' {"sigma_px":0.2}\n';
  const result=await w.send({request:3,op:'calibrate-coordinates',input,noise});
  assert.deepEqual(w.calls,[{kind:'coordinates',input,noise}]);assert.deepEqual(JSON.parse(result.report),report);assert.equal(w.instances.length,0);
});

async function guidedCamera(model='pinhole_zero_skew') {
  const p=await photoPage();p.selectCamera();
  p.e.cameraAuthor.checked=true;
  p.e.cameraInput.files=[];
  p.e.cameraImages.files=Array.from({length:5},(_,i)=>file('synthetic',`view-${i}.png`));
  p.e.cameraAuthor.handlers.change();
  const values={cameraAuthorLens:'lens λ',cameraAuthorStream:'tripod stream',cameraAuthorWidth:'1600',
    cameraAuthorHeight:'1200',cameraAuthorRotation:'90',cameraAuthorModel:model,cameraAuthorEvidence:'Known camera pipeline',
    cameraAuthorReference:'Rigid flat board scale checked',cameraAuthorCorners:'0, 6, 28, 34',cameraAuthorRadius:'0.83'};
  for(const [id,value] of Object.entries(values))p.e[id].value=value;
  for(const [i,group] of p.e.cameraAuthorViews.children.entries()) {
    group.children[1].children[0].value=(18446744073709551611n+BigInt(i)).toString();
    group.children[2].children[0].value=i===0?'held_out':'fit';
  }
  return p;
}

test('guided camera calibration authors replayable pinhole and Brown views with exact identities and independent CHECK roles',async()=>{
  for(const model of ['pinhole_zero_skew','brown5_zero_skew']){
    const p=await guidedCamera(model);
    assert.equal(p.e.cameraRun.disabled,false);assert.equal(p.e.cameraInputControl.hidden,true);
    const report=cameraReport(),frame={stream:'tripod stream',timestamp_us:JSON.rawJSON('18446744073709551615')};
    report.input.views=[{frame}];report.checks[0].frame=frame;
    const w=await p.calibrate(report),m=w.messages[0];
    const manifest=JSON.parse(m.input,(key,value,ctx)=>key==='timestamp_us'?ctx.source:value);
    assert.equal(m.op,'calibrate-images');assert.equal(manifest.schema,'ftx-camera-calibration-images/1');
    assert.equal(manifest.lens_id,'lens λ');assert.deepEqual(manifest.image_size_px,[1600,1200]);
    assert.deepEqual(manifest.views.map(v=>v.image),Array.from(m.images,v=>v.id));
    assert.equal(manifest.views[0].partition,'held_out');assert.equal(manifest.views.at(-1).frame.timestamp_us,'18446744073709551615');
    assert.ok(manifest.views.every(v=>v.frame.stream==='tripod stream'));
    assert.deepEqual(manifest.held_out_corner_ids,[0,6,28,34]);
    if(model==='brown5_zero_skew'){
      assert.deepEqual(manifest.distortion_fit,{model_evidence:'Known camera pipeline',max_radius:0.83});assert.equal(manifest.pinhole_evidence,undefined);
    } else {assert.equal(manifest.pinhole_evidence,'Known camera pipeline');assert.equal(manifest.distortion_fit,undefined);}
    const saved=p.e.cameraDownloads.children.find(a=>a.download==='camera-image-manifest.json');
    assert.equal(await p.urls.get(saved.href).text(),m.input);
    const coordinateFile=p.e.cameraDownloads.children.find(a=>a.download==='camera-detected-coordinates.json');
    assert.match(await p.urls.get(coordinateFile.href).text(),/"timestamp_us": 18446744073709551615/);
    assert.match(p.e.cameraChecks.children[0].children[0].textContent,/18446744073709551615/);
    p.e.cameraAuthorViews.children[1].children[2].children[0].handlers.change();
    assert.equal(p.e.cameraResult.hidden,true);assert.equal(p.e.cameraDownloads.children.length,0);
  }
});

test('guided camera calibration refuses guessed identities, incomplete partitions and stale selections before worker acquisition',async()=>{
  const p=await guidedCamera(),first=p.e.cameraAuthorViews.children[0],last=p.e.cameraAuthorViews.children.at(-1);
  const ts=last.children[1].children[0],valid=ts.value;
  for(const invalid of ['',first.children[1].children[0].value,'18446744073709551616','1.5']){
    ts.value=invalid;await p.e.cameraRun.onclick();
    assert.equal(p.workers.length,0);assert.match(p.e.cameraError.textContent,/timestamp/);
  }
  ts.value=valid;
  first.children[2].children[0].value='fit';await p.e.cameraRun.onclick();assert.match(p.e.cameraError.textContent,/independent CHECK/);
  p.e.cameraImages.files[0]=file('replacement','view-0.png');await p.e.cameraRun.onclick();
  assert.match(p.e.cameraError.textContent,/declare their views again/);assert.equal(p.workers.length,0);
  p.e.cameraImages.handlers.change();assert.equal(p.e.cameraAuthorViews.children[0].children[1].children[0].value,'');
});

test('browser calibration keeps exact source and noise downloads and can immediately calibrate the current photo',async()=>{
  const p=await photoPage();p.select(false);p.selectCamera();
  let imageReads=0;for(const f of p.e.cameraImages.files)f.arrayBuffer=async()=>{imageReads++;throw Error('page must not decode images');};
  const camera=await p.calibrate(),m=camera.messages[0];
  assert.equal(m.op,'calibrate-images');assert.equal(imageReads,0);assert.equal(m.images[0].file,p.e.cameraImages.files[0]);
  assert.equal(p.e.cameraResult.hidden,false);assert.equal(p.e.cameraUse.disabled,false);assert.equal(p.e.cameraChecks.children.length,1);
  for(const [name,expected] of [['camera-image-manifest.json',m.input],['camera-sheet.json',m.sheet],['camera-corner-noise.json',m.noise]]){
    const a=p.e.cameraDownloads.children.find(a=>a.download===name);assert.ok(a);assert.equal(await p.urls.get(a.href).text(),expected);
  }
  const retained=p.e.cameraDownloads.children.find(a=>a.download==='camera-calibration.json'),exact=await p.urls.get(retained.href).text();
  p.e.cameraUse.onclick();assert.match(p.e.cameraActive.textContent,/declared-camera/);assert.equal(p.e.lensId.value,'photo-lens');
  await p.analyze();assert.equal(p.current().messages[0].calibration,exact);
  assert.deepEqual(JSON.parse(p.current().messages[0].capture),{capture_lens_id:'photo-lens',rotation_cw_deg:0,independent_calibration_evidence:'Separate acquisition'});
  const photoCalibration=p.e.sourceDownloads.children.find(a=>a.download==='photo-calibration.json');
  assert.equal(await p.urls.get(photoCalibration.href).text(),exact);
  p.e.cameraNoise.handlers.change();assert.equal(p.e.preview.hidden,true);assert.equal(p.e.measure.disabled,true);assert.equal(p.e.cameraActive.textContent,'');assert.equal(p.urls.size,0);
});

test('rejected calibration or unavailable requested uncertainty cannot activate a previous generated result',async()=>{
  for(const report of [cameraReport({status:'REJECTED',solution:null,flags:['held-out residual']}),
    cameraReport({conditional_uncertainty:{status:'UNAVAILABLE',estimate:null,flags:['noise model unresolved']}})]){
    const p=await photoPage();p.select(false);p.selectCamera('coordinates');await p.calibrate();p.e.cameraUse.onclick();await p.analyze();
    await p.calibrate(report);assert.equal(p.e.cameraResult.hidden,false);assert.equal(p.e.cameraUse.disabled,true);
    assert.equal(p.e.cameraActive.textContent,'');assert.equal(p.e.preview.hidden,true);p.e.cameraUse.onclick();
    await p.analyze();assert.equal(p.current().messages[0].calibration,'');assert.equal(p.current().messages[0].capture,'{}');
    const a=p.e.cameraDownloads.children.find(a=>a.download==='camera-calibration.json');assert.deepEqual(JSON.parse(await p.urls.get(a.href).text()),report);
  }
});

test('all calibration source edits and cancellation reject stale replies without changing unrelated photo evidence',async()=>{
  for(const id of ['cameraMode','cameraInput','cameraSheet','cameraImages','cameraDirectory','cameraNoise','cameraCancel']){
    const p=await photoPage();p.select();await p.analyze();const photoLinks=p.e.sourceDownloads.children.length;p.selectCamera();
    await p.e.cameraRun.onclick();const worker=p.current(),request=worker.messages[0].request;
    assert.equal(p.e.analyze.disabled,true);assert.equal(p.e.measure.disabled,true);
    if(id==='cameraCancel')p.e.cameraCancel.onclick();else p.e[id].handlers.change();
    assert.equal(worker.dead,true,id);assert.equal(p.e.preview.hidden,false,id);assert.equal(p.e.measure.disabled,false,id);
    await worker.emit({type:'result',request,report:JSON.stringify(cameraReport())});
    assert.equal(p.e.cameraResult.hidden,true,id);assert.equal(p.e.cameraDownloads.children.length,0,id);assert.equal(p.urls.size,photoLinks,id);
  }
});

test('calibration source read races, exact directory identities and input budgets are bounded',async()=>{
  const p=await photoPage();p.selectCamera();let release;
  p.e.cameraInput.files=[{size:1,arrayBuffer:()=>new Promise(resolve=>{release=resolve;})}];
  const pending=p.e.cameraRun.onclick();p.e.cameraNoise.handlers.change();release(new TextEncoder().encode('{}').buffer);await pending;
  assert.equal(p.workers.length,0);assert.equal(p.e.cameraCancel.disabled,true);assert.equal(p.urls.size,0);
  const q=await photoPage();q.selectCamera();q.e.cameraImages.files=[];
  q.e.cameraDirectory.files=[{...file('pixels','a.png'),webkitRelativePath:'capture/nested/a.png'},
    {...file('{}','views.json'),webkitRelativePath:'capture/views.json'}];
  await q.e.cameraRun.onclick();assert.equal(q.current().messages[0].images.length,1);assert.equal(q.current().messages[0].images[0].id,'nested/a.png');
  for(const [id,size] of [['cameraInput',16*1024*1024+1],['cameraNoise',16*1024*1024+1],['cameraSheet',256*1024+1]]){
    const r=await photoPage();r.selectCamera();let read=false;r.e[id].files=[{size,arrayBuffer:async()=>{read=true;}}];
    await r.e.cameraRun.onclick();assert.equal(read,false);assert.equal(r.workers.length,0);assert.match(r.e.cameraError.textContent,/at most/);
  }
  const r=await photoPage();r.selectCamera();r.e.cameraImages.files=Array.from({length:33},(_,i)=>file('pixels',`${i}.png`));
  await r.e.cameraRun.onclick();assert.equal(r.workers.length,0);assert.match(r.e.cameraError.textContent,/1–32/);
  const invalid=await photoPage();invalid.selectCamera();invalid.e.cameraNoise.files=[{size:2,arrayBuffer:async()=>new Uint8Array([0xc3,0x28]).buffer}];
  await invalid.e.cameraRun.onclick();assert.equal(invalid.workers.length,0);assert.notEqual(invalid.e.cameraError.textContent,'');
});

function sectionReport() {
  return {schema:'fabric-measurements/1',level:'waist',girth_mm:484.2,sigma_mm:14.6,
    sigma_terms_mm:{width:6.99,depth:7.87,k:10.05},clothing_mm_per_side:0,notes:'UNCERTAIN section-shape assumption',
    records:[{name:'waist',value_mm:484.2,sigma_mm:14.6,provenance:'PHOTO_ESTIMATED'}]};
}
function selectSection(p) {
  p.e.sectionWidthFile.files=[file(' {"front":"original λ","seed":18446744073709551615}\r\n','front.json')];
  p.e.sectionDepthFile.files=[file(' {"side":"original","value":-0.0}\r\n','side.json')];
  p.e.sectionWidthFile.handlers.change();p.e.sectionDepthFile.handlers.change();
  p.e.sectionConsent.checked=true;p.e.sectionConsent.handlers.change();
}
async function sectionResult(p,report=sectionReport()) {
  await p.e.sectionRun.onclick();const w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(report)});return w;
}

test('section worker passes exact photo sources to the shared authority without constructing a photo',async()=>{
  const source={request:11,op:'section',width:' {"front":18446744073709551615}\r\n',depth:' {"side":-0.0}\n',options:' {"level":"waist"}\n'};
  const w=await photoWorker(),result=await w.send(source);
  assert.deepEqual(w.calls,[{kind:'section',width:source.width,depth:source.depth,options:source.options}]);
  assert.equal(w.instances.length,0);assert.equal(result.request,11);assert.deepEqual(JSON.parse(result.report),sectionReport());
  const refused=await photoWorker({failSection:true});assert.equal((await refused.send(source)).type,'error');
  assert.equal(refused.instances.length,0);assert.deepEqual(refused.calls.map(c=>c.kind),['section']);
});

test('retained front and side photo snapshots survive later photo edits and require fresh source consent',async()=>{
  const p=await photoPage();p.select(false);await p.analyze();await p.measure();
  const exact=p.e.report.textContent;p.e.sectionKeepWidth.onclick();
  assert.match(p.e.sectionWidthSource.textContent,/Measured snapshot/);assert.equal(p.e.sectionRun.disabled,true);
  p.e.photo.handlers.change();assert.match(p.e.sectionWidthSource.textContent,/Measured snapshot/);
  p.e.sectionDepthFile.files=[file(' {"side":"saved"}\r\n','side.json')];p.e.sectionDepthFile.handlers.change();
  assert.equal(p.e.sectionRun.disabled,true);p.e.sectionConsent.checked=true;p.e.sectionConsent.handlers.change();
  assert.equal(p.e.sectionRun.disabled,false);const w=await sectionResult(p);
  assert.equal(w.messages[0].width,exact);assert.equal(w.messages[0].depth,' {"side":"saved"}\r\n');
  assert.equal(p.e.sectionResult.hidden,false);assert.match(p.e.sectionSummary.textContent,/484\.2.*14\.6.*PHOTO_ESTIMATED/);
  assert.match(p.e.sectionUncertainty.textContent,/6\.99.*7\.87.*10\.05/);
  p.e.sectionWidthFile.files=[file('replacement','front.json')];p.e.sectionWidthFile.handlers.change();
  assert.equal(p.e.sectionConsent.checked,false);assert.equal(p.e.sectionRun.disabled,true);
  assert.equal(p.e.sectionResult.hidden,true);assert.equal(p.e.sectionDownloads.children.length,0);
  p.e.sectionClear.onclick();assert.equal(p.e.sectionClear.disabled,true);assert.equal(p.e.sectionWidthFile.files.length,0);
});

test('section download and one-use handoff retain exact source bytes and invalidate only the edited evidence',async()=>{
  const p=await photoPage();selectSection(p);const w=await sectionResult(p),m=w.messages[0];
  for(const [name,expected] of [['section-front-measurements.json',m.width],['section-side-measurements.json',m.depth],['section-options.json',m.options]]) {
    const a=p.e.sectionDownloads.children.find(a=>a.download===name);assert.ok(a);assert.equal(await p.urls.get(a.href).text(),expected);
  }
  const exact=p.e.sectionReport.textContent;p.e.sectionWorkbench.onclick();const popup=p.popups[0];
  p.e.points.handlers.input();assert.equal(p.e.sectionWorkbench.disabled,false,'retained section snapshots are independent of photo edits');
  const ready=target=>p.windowEvents.message({origin:'https://unit.invalid',source:target.target,data:{type:'ftx-photo-records-ready',token:new URL(target.url).searchParams.get('photoImport')}});
  ready(popup);assert.equal(await popup.messages[0].data.records.text(),exact);assert.equal(popup.messages[0].data.type,'ftx-photo-records');
  p.e.sectionWorkbench.onclick();const stale=p.popups[1];p.e.sectionLevel.value='hip';p.e.sectionLevel.handlers.change();ready(stale);
  assert.equal(stale.messages[0].data.type,'ftx-photo-records-cancelled');assert.equal(p.e.sectionWorkbench.disabled,true);
  p.select(false);await p.analyze();await p.measure();const photo=p.e.report.textContent;p.e.openWorkbench.onclick();
  p.e.sectionClothing.handlers.input();ready(p.popups[2]);assert.equal(await p.popups[2].messages[0].data.records.text(),photo);
});

test('section calibration keeps coefficients separate from measurement handoff and sends only active settings',async()=>{
  const p=await photoPage();selectSection(p);await sectionResult(p);
  p.e.sectionMode.value='calibrate';p.e.sectionMode.handlers.change();p.e.sectionTape.value='505';
  p.e.sectionK.value='9';p.e.sectionKSigma.value='9';p.e.sectionRatio.value='9';p.e.sectionRatioSigma.value='9';
  const report={level:'waist',k_child:1.1058,k_child_sigma:0.0197,k_ratio:1.0432,k_ratio_sigma:0.0186};
  const w=await sectionResult(p,report);
  assert.deepEqual(JSON.parse(w.messages[0].options),{level:'waist',same_wearer:true,clothing_mm:0,tape_girth_mm:505,sigma_tape_mm:10});
  assert.equal(p.e.sectionGirthControls.hidden,true);assert.equal(p.e.sectionTapeControls.hidden,false);
  assert.equal(p.e.sectionWorkbench.disabled,true);assert.equal(p.e.sectionMaterials.disabled,true);
  p.e.sectionWorkbench.onclick();assert.equal(p.popups.length,0);
  assert.ok(p.e.sectionDownloads.children.some(a=>a.download==='section-calibration.json'));
  assert.ok(!p.e.sectionDownloads.children.some(a=>a.download==='section-measurements.json'));
  assert.match(p.e.sectionNotes.textContent,/not another independent/);
  p.e.sectionTape.value='';p.e.sectionTape.handlers.input();const count=p.workers.length;await p.e.sectionRun.onclick();
  assert.equal(p.workers.length,count);assert.match(p.e.sectionError.textContent,/finite numbers/);
});

test('section source bounds, invalid UTF-8, combined documents and native refusals remain explicit',async()=>{
  const p=await photoPage();selectSection(p);let reads=0;
  p.e.sectionWidthFile.files=[{name:'large.json',size:16*1024*1024,arrayBuffer:async()=>{reads++;}}];p.e.sectionWidthFile.handlers.change();
  p.e.sectionConsent.checked=true;await p.e.sectionRun.onclick();assert.equal(reads,0);assert.equal(p.workers.length,0);
  assert.match(p.e.sectionError.textContent,/16 MiB/);
  selectSection(p);p.e.sectionWidthFile.files=[{name:'bad.json',size:2,arrayBuffer:async()=>new Uint8Array([0xc3,0x28]).buffer}];
  p.e.sectionWidthFile.handlers.change();p.e.sectionConsent.checked=true;await p.e.sectionRun.onclick();assert.equal(p.workers.length,0);
  assert.notEqual(p.e.sectionError.textContent,'');
  selectSection(p);p.e.sectionCombined.checked=true;p.e.sectionCombined.handlers.change();assert.equal(p.e.sectionConsent.checked,false);
  p.e.sectionConsent.checked=true;p.e.sectionConsent.handlers.change();await p.e.sectionRun.onclick();
  const w=p.current();assert.equal(w.messages[0].depth,'');assert.equal(p.e.sectionDepthControls.hidden,true);
  await w.emit({type:'error',request:w.messages[0].request,message:'conflicting photo dimensions require REMEASURE'});
  assert.equal(p.e.sectionResult.hidden,true);assert.equal(p.e.sectionDownloads.children.length,0);
  assert.match(p.e.sectionError.textContent,/REMEASURE/);assert.equal(p.e.sectionRun.disabled,false);
});

test('section cancellation and edits discard late reads or worker replies without stopping newer work',async()=>{
  for(const reject of [false,true])for(const action of ['cancel','source','level','consent','clear']) {
    const p=await photoPage();selectSection(p);let resolve,rejectRead;
    p.e.sectionWidthFile.files=[{name:'held.json',size:10,arrayBuffer:()=>new Promise((yes,no)=>{resolve=yes;rejectRead=no;})}];
    p.e.sectionWidthFile.handlers.change();p.e.sectionConsent.checked=true;
    const reading=p.e.sectionRun.onclick();assert.equal(p.e.sectionCancel.disabled,false);
    if(action==='cancel')p.e.sectionCancel.onclick();
    else if(action==='source')p.e.sectionDepthFile.handlers.change();
    else if(action==='level')p.e.sectionLevel.handlers.change();
    else if(action==='consent'){p.e.sectionConsent.checked=false;p.e.sectionConsent.handlers.change();}
    else p.e.sectionClear.onclick();
    selectSection(p);await p.e.sectionRun.onclick();const current=p.current();
    if(reject)rejectRead(Error('late read failed'));else resolve(new TextEncoder().encode('stale').buffer);
    await reading;assert.equal(current.dead,undefined);assert.equal(p.workers.length,1);assert.equal(p.e.sectionResult.hidden,true);
    p.e.sectionCancel.onclick();assert.equal(current.dead,true);
    await current.emit({type:'result',request:current.messages[0].request,report:JSON.stringify(sectionReport())});
    assert.equal(p.e.sectionResult.hidden,true);assert.equal(p.e.sectionDownloads.children.length,0);
  }
});

test('section evidence can return to its material session and page exit withdraws pending transfers',async()=>{
  const token='ab'.repeat(16),p=await photoPage({materialsToken:token});selectSection(p);await sectionResult(p);
  assert.equal(p.e.sectionMaterials.hidden,false);assert.equal(p.e.sectionMaterials.disabled,false);
  const exact=p.e.sectionReport.textContent;p.e.sectionMaterials.onclick();assert.equal(p.openerMessages[0].data.type,'ftx-photo-records-offer');
  p.windowEvents.message({origin:'https://unit.invalid',source:p.opener,data:{type:'ftx-photo-records-ready',token}});
  assert.equal(await p.openerMessages[1].data.records.text(),exact);
  p.windowEvents.message({origin:'https://unit.invalid',source:p.opener,data:{type:'ftx-materials-photo-received',token}});
  assert.equal(p.e.sectionMaterials.disabled,true);
  p.e.sectionWorkbench.onclick();const popup=p.popups[0];p.windowEvents.pagehide();
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-photo-records-ready',token:new URL(popup.url).searchParams.get('photoImport')}});
  assert.equal(popup.messages[0].data.type,'ftx-photo-records-cancelled');assert.equal(p.e.sectionResult.hidden,true);
});

function triangulationReport(overrides={}) {
  return {schema:'ftx-triangulation/1',status:'ACCEPTED',point_m:[0,0,1.3],fit_views:2,held_out_views:1,
    flags:[],advisories:[],reprojection:[],no_claim:'Synthetic conditional geometry only',...overrides};
}

function distanceReport(overrides={}) {
  return {schema:'ftx-triangulation-distance/1',status:'ACCEPTED',distance_m:0.3,
    input:{schema:'ftx-triangulation-distance-input/1',endpoints:[{name:'lower'},{name:'upper'}]},
    endpoints:[{name:'lower',triangulation:triangulationReport()},{name:'upper',triangulation:triangulationReport()}],
    flags:[],no_claim:'Straight chord only; not a surface tape path or total measurement uncertainty.',...overrides};
}

test('triangulated distance worker retains complete sources and refuses stale or failed engines',async()=>{
  const source={request:17,op:'triangulate-distance',input:' \r\n{"timestamp_us":18446744073709551615,"source":"λ"}\r\n'};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'triangulate-distance',input:source.input}]);
  const stale=await photoWorker({distanceTriangulation:null});
  assert.match((await stale.send(source)).message,/missing calibrated landmark distance/);assert.equal(stale.calls.length,0);
  const refused=await photoWorker({failTriangulation:true});
  assert.match((await refused.send(source)).message,/distance evidence refused/);
  assert.deepEqual(refused.calls.map(call=>call.kind),['triangulate-distance']);
  assert.equal((await w.send({...source,input:{}})).type,'error');assert.equal(w.calls.length,1);
});

test('triangulated distance page separates precision, preserves zero cancellation and downloads exact source bytes',async()=>{
  const p=await photoPage();p.e.geometryOperation.value='triangulate-distance';p.e.geometryOperation.handlers.change();
  assert.equal(p.e.geometryNoiseControls.hidden,true);assert.equal(p.e.geometryDistanceHelp.hidden,false);
  assert.equal(p.e.geometryInputKind.textContent,'ftx-triangulation-distance-input/1');
  const input=' \r\n{"schema":"ftx-triangulation-distance-input/1","endpoints":[{"name":"lower","click_noise":{}},{"name":"upper","click_noise":{}}],"lens_noise":{},"reference_scale_noise":{},"timestamp_us":18446744073709551615}\r\n';
  p.e.triangulationInput.files=[file(input)];await p.e.triangulationRun.onclick();
  const w=p.current(),message=w.messages[0];assert.equal(message.op,'triangulate-distance');assert.equal(message.input,input);
  assert.equal(message.noise,'');assert.equal(message.lensNoise,'');
  const report=distanceReport({
    conditional_click_uncertainty:{status:'AVAILABLE',sigma_m:0.002,variance_m2:0.000004,flags:[]},
    conditional_lens_uncertainty:{status:'AVAILABLE',sigma_m:0,variance_m2:0,flags:[]},
    conditional_reference_scale_uncertainty:{status:'UNAVAILABLE',sigma_m:null,variance_m2:null,flags:['source precision unavailable']}});
  report.endpoints[0].triangulation.held_out_views=0;
  report.endpoints[0].triangulation.advisories=['no_held_out_views','<literal endpoint advisory>'];
  const raw=JSON.stringify(report);
  await w.emit({type:'result',request:message.request,report:raw});
  assert.equal(p.e.triangulationResult.hidden,false);assert.match(p.e.triangulationPoint.textContent,/Straight distance \[m\]: 0.3/);
  assert.match(p.e.triangulationPrecision.textContent,/Shared lens: AVAILABLE. Conditional one-sigma \[m\]: 0\./);
  assert.match(p.e.triangulationStatus.textContent,/reference-scale uncertainty is unavailable/);
  assert.match(p.e.triangulationFlags.textContent,/source precision unavailable/);
  assert.match(p.e.triangulationSummary.textContent,/lower: 2 FIT views, 0 held-out views/);
  assert.match(p.e.triangulationFlags.textContent,/lower: no_held_out_views/);
  assert.match(p.e.triangulationFlags.textContent,/lower: <literal endpoint advisory>/);
  assert.deepEqual(await Promise.all(p.e.triangulationDownloads.children.map(a=>p.urls.get(a.href).text())),[raw,input]);
  assert.deepEqual(p.e.triangulationDownloads.children.map(a=>a.download),['triangulation-distance.json','triangulation-distance-input.json']);
  p.e.triangulationInput.handlers.change();assert.equal(p.urls.size,0);assert.equal(p.e.triangulationResult.hidden,true);
  await w.emit({type:'result',request:message.request,report:raw});assert.equal(p.e.triangulationResult.hidden,true);
});

test('triangulated distance page enforces source bounds and cancellation during original-byte reads',async()=>{
  const p=await photoPage();p.e.geometryOperation.value='triangulate-distance';p.e.geometryOperation.handlers.change();
  let reads=0;
  p.e.triangulationInput.files=[{size:16*1024*1024+1,arrayBuffer:async()=>{reads++;throw Error('must not read');}}];
  await p.e.triangulationRun.onclick();assert.equal(reads,0);assert.equal(p.workers.length,0);
  assert.match(p.e.triangulationError.textContent,/16 MiB/);
  const large=' '.repeat(256*1024)+'{}';p.e.triangulationInput.files=[file(large)];
  await p.e.triangulationRun.onclick();assert.equal(p.current().messages[0].input,large);
  p.e.triangulationCancel.onclick();assert.equal(p.current().dead,true);
  let finish;
  p.e.triangulationInput.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const count=p.workers.length,pending=p.e.triangulationRun.onclick();
  p.e.triangulationCancel.onclick();finish(new TextEncoder().encode('{}').buffer);await pending;
  assert.equal(p.workers.length,count);assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
});

test('triangulated distance page rejects missing precision and endpoints and isolates operation changes',async()=>{
  const p=await photoPage();p.e.geometryOperation.value='triangulate-distance';p.e.geometryOperation.handlers.change();
  p.e.triangulationInput.files=[file('{"endpoints":[{"click_noise":{}},{"click_noise":{}}]}')];
  await p.e.triangulationRun.onclick();let w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(distanceReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.match(p.e.triangulationError.textContent,/requested distance click precision/);
  p.e.triangulationInput.files=[file('{}')];
  await p.e.triangulationRun.onclick();w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(distanceReport({endpoints:[]}))});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
  await p.e.triangulationRun.onclick();w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(distanceReport({distance_m:null,status:'REJECTED',flags:['endpoint rejected']}))});
  assert.equal(p.e.triangulationResult.hidden,false);assert.match(p.e.triangulationPoint.textContent,/No usable distance/);
  await p.e.triangulationRun.onclick();w=p.current();
  p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
  assert.equal(w.dead,true);assert.equal(p.e.geometryDistanceHelp.hidden,true);assert.equal(p.e.geometryNoiseControls.hidden,false);
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(distanceReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
});

test('triangulation worker uses exact source strings and never falls back to photo analysis',async()=>{
  const source={request:17,op:'triangulate',input:' \r\n{"timestamp_us":18446744073709551615}\r\n',noise:' {"noise":"declared λ"}\r\n'};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'triangulate',input:source.input,noise:source.noise}]);assert.equal(w.instances.length,0);
  const failed=await photoWorker({failTriangulation:true});const result=await failed.send(source);
  assert.equal(result.type,'error');assert.match(result.message,/capture evidence refused/);assert.equal(failed.calls.length,1);
});

test('shared-lens triangulation worker preserves calibration text and refuses missing or rejected engines without fallback',async()=>{
  const source={request:17,op:'triangulate',input:' {"timestamp_us":18446744073709551615}\r\n',noise:' {"click":"λ"}\n',lensNoise:' {"calibration":"original λ"}\r\n'};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'triangulate-lens',input:source.input,noise:source.noise,lensNoise:source.lensNoise}]);
  const failed=await photoWorker({failTriangulation:true});assert.equal((await failed.send(source)).type,'error');
  assert.deepEqual(failed.calls.map(c=>c.kind),['triangulate-lens']);
  const stale=await photoWorker({lensTriangulation:null});assert.match((await stale.send(source)).message,/Rebuild web\/pkg/);assert.equal(stale.calls.length,0);
  assert.equal((await w.send({...source,lensNoise:{}})).type,'error');assert.equal(w.calls.length,1);
});

test('shared-lens page retains exact three-source replay and separates conditional components from measurement records',async()=>{
  const p=await photoPage(),input=' {"timestamp_us":18446744073709551615}\r\n',noise=' {"click":"original"}\n',lens=' {"lens":"original λ"}\r\n';
  p.e.triangulationInput.files=[file(input)];p.e.triangulationNoise.files=[file(noise)];p.e.triangulationLensNoise.files=[file(lens)];p.e.triangulationLensNoise.handlers.change();
  await p.e.triangulationRun.onclick();const w=p.current(),m=w.messages[0];assert.equal(m.lensNoise,lens);
  const raw=JSON.stringify(triangulationReport({
    conditional_click_uncertainty:{status:'AVAILABLE',sigma_m:[0.001,0.002,0.001],flags:[],no_claim:'click only'},
    conditional_lens_uncertainty:{status:'AVAILABLE',sigma_m:[0.003,0.004,0.003],flags:[],no_claim:'lens only; poses fixed'}}));
  await w.emit({type:'result',request:m.request,report:raw});
  assert.deepEqual(await Promise.all(p.e.triangulationDownloads.children.map(a=>p.urls.get(a.href).text())),[raw,input,noise,lens]);
  assert.match(p.e.triangulationPrecision.textContent,/Conditional click uncertainty: AVAILABLE/);
  assert.match(p.e.triangulationPrecision.textContent,/shared-lens uncertainty: AVAILABLE/);
  assert.match(p.e.triangulationPrecision.textContent,/Camera centers and rotations remain fixed/);
  assert.match(p.e.triangulationPrecision.textContent,/no total measurement uncertainty/);
  assert.equal(p.e.openWorkbench.disabled,true);assert.equal(p.e.report.textContent,'');
  p.e.triangulationLensNoise.handlers.change();assert.equal(p.urls.size,0);assert.equal(p.e.triangulationResult.hidden,true);
  await w.emit({type:'result',request:m.request,report:raw});assert.equal(p.e.triangulationResult.hidden,true);
});

test('shared-lens page keeps unavailable covariance separate from accepted geometry and refuses omitted requested results',async()=>{
  const p=await photoPage();p.e.triangulationInput.files=[file('{}')];p.e.triangulationLensNoise.files=[file('{}')];
  await p.e.triangulationRun.onclick();let w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(triangulationReport({
    conditional_lens_uncertainty:{status:'UNAVAILABLE',sigma_m:null,flags:['unstable lens differential'],no_claim:'poses fixed'}}))});
  assert.equal(p.e.triangulationResult.hidden,false);assert.match(p.e.triangulationPoint.textContent,/World point/);
  assert.match(p.e.triangulationStatus.textContent,/requested lens uncertainty is unavailable/);
  assert.match(p.e.triangulationPrecision.textContent,/No covariance estimate/);
  assert.match(p.e.triangulationFlags.textContent,/unstable lens differential/);
  await p.e.triangulationRun.onclick();w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(triangulationReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
  assert.match(p.e.triangulationError.textContent,/did not return the requested shared-lens/);
});

test('shared-lens sources enforce their byte limit and reject empty or invalid UTF-8 without starting a worker',async()=>{
  const p=await photoPage();let reads=0;
  p.e.triangulationInput.files=[{size:2,arrayBuffer:async()=>{reads++;return new TextEncoder().encode('{}').buffer;}}];
  p.e.triangulationLensNoise.files=[{size:16*1024*1024+1,arrayBuffer:async()=>{reads++;throw Error('must not read');}}];
  await p.e.triangulationRun.onclick();assert.equal(reads,0);assert.equal(p.workers.length,0);assert.match(p.e.triangulationError.textContent,/16 MiB/);
  p.e.triangulationLensNoise.files=[file('')];await p.e.triangulationRun.onclick();assert.match(p.e.triangulationError.textContent,/lens-noise file is empty/);
  p.e.triangulationLensNoise.files=[{size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer}];await p.e.triangulationRun.onclick();assert.equal(p.workers.length,0);
  p.e.triangulationClearLensNoise.onclick();assert.equal(p.e.triangulationLensNoise.files.length,0);
  await p.e.triangulationRun.onclick();assert.equal(p.current().messages[0].lensNoise,'');
});

test('shared-lens removal and operation changes cancel late reads and isolate independent photo evidence',async()=>{
  const p=await photoPage();p.select();await p.analyze();await p.measure();const photo=p.e.report.textContent,photoUrls=[...p.urls.keys()];
  p.e.triangulationInput.files=[file('{}')];let finish;const before=p.workers.length;
  p.e.triangulationLensNoise.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const pending=p.e.triangulationRun.onclick();p.e.triangulationClearLensNoise.onclick();finish(new TextEncoder().encode('{}').buffer);await pending;
  assert.equal(p.workers.length,before);assert.equal(p.e.triangulationResult.hidden,true);
  p.e.triangulationLensNoise.files=[file('{}')];await p.e.triangulationRun.onclick();const old=p.current();
  p.e.geometryOperation.value='bundle-adjust';p.e.geometryOperation.handlers.change();assert.equal(old.dead,true);
  assert.equal(p.e.triangulationLensNoise.files.length,0);assert.equal(p.e.triangulationLensNoise.disabled,true);
  assert.equal(p.e.triangulationClearLensNoise.disabled,true);
  await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(triangulationReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.deepEqual([...p.urls.keys()],photoUrls);
  assert.equal(p.e.report.textContent,photo);assert.equal(p.e.openWorkbench.disabled,false);
});

test('sheet-corner triangulation worker preserves all original sources and never falls back from missing or refused camera propagation',async()=>{
  const source={request:17,op:'triangulate',input:' {"timestamp_us":18446744073709551615}\r\n',noise:' {"click":"λ"}\n',
    lensNoise:' {"schema":"ftx-triangulation-lens-noise/2"}\r\n',sheetNoise:' {"sheet":"original λ"}\r\n'};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'triangulate-camera',input:source.input,noise:source.noise,lensNoise:source.lensNoise,sheetNoise:source.sheetNoise}]);
  assert.equal(w.instances.length,0);
  const sheetOnly=await photoWorker({lensTriangulation:null});assert.equal((await sheetOnly.send({...source,lensNoise:undefined})).type,'result');
  assert.equal(sheetOnly.calls[0].lensNoise,'');assert.equal(sheetOnly.calls[0].kind,'triangulate-camera');
  const failed=await photoWorker({failTriangulation:true});const refusal=await failed.send(source);
  assert.equal(refusal.type,'error');assert.match(refusal.message,/retained sheet pose refused/);assert.deepEqual(failed.calls.map(c=>c.kind),['triangulate-camera']);
  const stale=await photoWorker({cameraTriangulation:null});assert.match((await stale.send(source)).message,/Rebuild web\/pkg/);assert.equal(stale.calls.length,0);
  for(const changed of [{sheetNoise:{}},{lensNoise:[]}])assert.equal((await w.send({...source,...changed})).type,'error');
  assert.equal(w.calls.length,1);
});

test('sheet-corner page retains four-source replay and displays separate covariance with shared-lens pose replay',async()=>{
  const p=await photoPage(),input=' {"timestamp_us":18446744073709551615}\r\n',noise=' {"click":"original"}\n',
    lens=' {"schema":"ftx-triangulation-lens-noise/2","source":"λ"}\r\n',sheet=' {"sheet":"original λ"}\r\n';
  for(const [id,text] of [['triangulationInput',input],['triangulationNoise',noise],['triangulationLensNoise',lens],['triangulationSheetNoise',sheet]])p.e[id].files=[file(text)];
  p.e.triangulationSheetNoise.handlers.change();assert.equal(p.e.triangulationClearSheetNoise.disabled,false);
  await p.e.triangulationRun.onclick();const w=p.current(),m=w.messages[0];assert.equal(m.sheetNoise,sheet);assert.equal(m.lensNoise,lens);
  const raw=JSON.stringify(triangulationReport({
    conditional_click_uncertainty:{status:'AVAILABLE',sigma_m:[0.001,0.002,0.001],flags:[],no_claim:'click only'},
    conditional_lens_uncertainty:{status:'AVAILABLE',input:{schema:'ftx-triangulation-lens-noise/2'},sigma_m:[0.003,0.004,0.003],flags:[],no_claim:'one correlated lens and induced pose term'},
    conditional_sheet_uncertainty:{status:'AVAILABLE',sigma_m:[0.005,0.006,0.005],covariance_m2:{rows:[[0.000025,0.000001,0],[0.000001,0.000036,0],[0,0,0.000025]]},flags:[],no_claim:'independent corners; fixed metric scale'}}))
    .replace('"reprojection":[]','"reprojection":[{"frame":{"timestamp_us":18446744073709551615}}]');
  await w.emit({type:'result',request:m.request,report:raw});
  assert.equal(p.e.triangulationReport.textContent,raw);
  assert.deepEqual(await Promise.all(p.e.triangulationDownloads.children.map(a=>p.urls.get(a.href).text())),[raw,input,noise,lens,sheet]);
  assert.deepEqual(p.e.triangulationDownloads.children.map(a=>a.download),['triangulation.json','triangulation-input.json','triangulation-click-noise.json','triangulation-lens-noise.json','triangulation-sheet-noise.json']);
  assert.match(p.e.triangulationPrecision.textContent,/Conditional click uncertainty: AVAILABLE/);
  assert.match(p.e.triangulationPrecision.textContent,/shared-lens uncertainty: AVAILABLE/);
  assert.match(p.e.triangulationPrecision.textContent,/Camera poses are replayed.*one shared-lens component/);
  assert.doesNotMatch(p.e.triangulationPrecision.textContent,/Camera centers and rotations remain fixed/);
  assert.match(p.e.triangulationPrecision.textContent,/sheet-corner uncertainty: AVAILABLE/);
  assert.match(p.e.triangulationPrecision.textContent,/Sheet-only covariance \[m²\].*0.000025, 0.000001, 0/);
  assert.match(p.e.triangulationPrecision.textContent,/fixed lens parameters.*measurement clicks are excluded/);
  assert.match(p.e.triangulationPrecision.textContent,/no total measurement uncertainty/);
  assert.match(p.e.triangulationFlags.textContent,/independent corners; fixed metric scale/);
  assert.equal(p.e.openWorkbench.disabled,true);assert.equal(p.e.report.textContent,'');
  p.e.triangulationSheetNoise.handlers.change();assert.equal(p.urls.size,0);assert.equal(p.e.triangulationResult.hidden,true);
  await w.emit({type:'result',request:m.request,report:raw});assert.equal(p.e.triangulationResult.hidden,true);
});

test('sheet-corner uncertainty can be unavailable while geometry is accepted and requested components cannot disappear',async()=>{
  const p=await photoPage();p.e.triangulationInput.files=[file('{}')];p.e.triangulationSheetNoise.files=[file('{}')];
  await p.e.triangulationRun.onclick();let w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(triangulationReport({
    conditional_sheet_uncertainty:{status:'UNAVAILABLE',sigma_m:null,covariance_m2:null,flags:['unstable sheet differential'],no_claim:'fixed intrinsics'}}))});
  assert.equal(p.e.triangulationResult.hidden,false);assert.match(p.e.triangulationPoint.textContent,/World point/);
  assert.match(p.e.triangulationStatus.textContent,/requested sheet-corner uncertainty is unavailable/);
  assert.match(p.e.triangulationPrecision.textContent,/No covariance estimate/);assert.doesNotMatch(p.e.triangulationPrecision.textContent,/Sheet-only covariance/);
  assert.match(p.e.triangulationFlags.textContent,/unstable sheet differential/);
  assert.equal(p.e.triangulationDownloads.children.length,3);
  await p.e.triangulationRun.onclick();w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(triangulationReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
  assert.match(p.e.triangulationError.textContent,/did not return the requested sheet-corner/);
});

test('sheet-corner sources preflight their own byte budget and reject empty or invalid UTF-8 without a worker',async()=>{
  const p=await photoPage();let reads=0;
  for(const id of ['triangulationInput','triangulationNoise','triangulationLensNoise'])p.e[id].files=[{size:2,arrayBuffer:async()=>{reads++;return new TextEncoder().encode('{}').buffer;}}];
  p.e.triangulationSheetNoise.files=[{size:16*1024*1024+1,arrayBuffer:async()=>{reads++;throw Error('must not read');}}];
  await p.e.triangulationRun.onclick();assert.equal(reads,0);assert.equal(p.workers.length,0);assert.match(p.e.triangulationError.textContent,/Sheet-corner.*16 MiB/);
  p.e.triangulationSheetNoise.files=[file('')];await p.e.triangulationRun.onclick();assert.match(p.e.triangulationError.textContent,/sheet-noise file is empty/);
  p.e.triangulationSheetNoise.files=[{size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer}];await p.e.triangulationRun.onclick();assert.equal(p.workers.length,0);
  p.e.triangulationClearSheetNoise.onclick();assert.equal(p.e.triangulationSheetNoise.files.length,0);
  await p.e.triangulationRun.onclick();assert.equal(p.current().messages[0].sheetNoise,'');assert.equal(p.current().messages[0].lensNoise,'{}');
});

test('sheet-corner removal, operation changes and page exit cancel pending work without withdrawing independent photo evidence',async()=>{
  const p=await photoPage();p.select();await p.analyze();await p.measure();const photo=p.e.report.textContent,photoUrls=[...p.urls.keys()];
  p.e.triangulationInput.files=[file('{}')];let finish;const before=p.workers.length;
  p.e.triangulationSheetNoise.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const pending=p.e.triangulationRun.onclick();p.e.triangulationClearSheetNoise.onclick();finish(new TextEncoder().encode('{}').buffer);await pending;
  assert.equal(p.workers.length,before);assert.equal(p.e.triangulationResult.hidden,true);
  for(const operation of ['bundle-adjust','still-window']) {
    p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
    p.e.triangulationSheetNoise.files=[file('{}')];await p.e.triangulationRun.onclick();const old=p.current();
    p.e.geometryOperation.value=operation;p.e.geometryOperation.handlers.change();assert.equal(old.dead,true);
    assert.equal(p.e.triangulationSheetNoise.files.length,0);assert.equal(p.e.triangulationSheetNoise.disabled,true);assert.equal(p.e.triangulationClearSheetNoise.disabled,true);
    await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(triangulationReport())});
    assert.equal(p.e.triangulationResult.hidden,true);assert.deepEqual([...p.urls.keys()],photoUrls);
    assert.equal(p.e.report.textContent,photo);assert.equal(p.e.openWorkbench.disabled,false);
  }
  p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
  p.e.triangulationSheetNoise.files=[file('{}')];await p.e.triangulationRun.onclick();const old=p.current();p.windowEvents.pagehide();
  assert.equal(old.dead,true);await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(triangulationReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
});

test('reference-scale worker preserves shared source bytes and refuses a missing or rejected engine',async()=>{
  const source={request:19,op:'triangulate',input:' {"timestamp_us":18446744073709551615}\r\n',
    noise:' {"click":"λ"}\n',lensNoise:' {"lens":"original"}\r\n',sheetNoise:' {"corners":"original"}\r\n',
    referenceScaleNoise:' {"scale":"original λ"}\r\n'};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'triangulate-reference-scale',input:source.input,noise:source.noise,
    lensNoise:source.lensNoise,sheetNoise:source.sheetNoise,referenceScaleNoise:source.referenceScaleNoise}]);
  const scaleOnly=await photoWorker({lensTriangulation:null,cameraTriangulation:null});
  assert.equal((await scaleOnly.send({...source,lensNoise:undefined,sheetNoise:undefined})).type,'result');
  assert.equal(scaleOnly.calls[0].lensNoise,'');assert.equal(scaleOnly.calls[0].sheetNoise,'');
  const failed=await photoWorker({failTriangulation:true});const refusal=await failed.send(source);
  assert.equal(refusal.type,'error');assert.match(refusal.message,/retained reference scale refused/);
  assert.deepEqual(failed.calls.map(c=>c.kind),['triangulate-reference-scale']);
  const stale=await photoWorker({referenceScaleTriangulation:null});
  assert.match((await stale.send(source)).message,/Rebuild web\/pkg/);assert.equal(stale.calls.length,0);
  for(const changed of [{referenceScaleNoise:{}},{sheetNoise:[]},{lensNoise:[]}])
    assert.equal((await w.send({...source,...changed})).type,'error');
  assert.equal(w.calls.length,1);
});

test('reference-scale page retains five-source replay and displays the common covariance separately',async()=>{
  const p=await photoPage(),input=' {"timestamp_us":18446744073709551615}\r\n',noise=' {"click":"original"}\n',
    lens=' {"schema":"ftx-triangulation-lens-noise/2","source":"λ"}\r\n',sheet=' {"sheet":"original"}\r\n',
    scale=' {"sigma_fraction":0.005,"evidence":"original λ"}\r\n';
  for(const [id,text] of [['triangulationInput',input],['triangulationNoise',noise],['triangulationLensNoise',lens],
    ['triangulationSheetNoise',sheet],['triangulationReferenceScaleNoise',scale]])p.e[id].files=[file(text)];
  p.e.triangulationReferenceScaleNoise.handlers.change();assert.equal(p.e.triangulationClearReferenceScaleNoise.disabled,false);
  await p.e.triangulationRun.onclick();const w=p.current(),m=w.messages[0];assert.equal(m.referenceScaleNoise,scale);
  const raw=JSON.stringify(triangulationReport({
    conditional_click_uncertainty:{status:'AVAILABLE',sigma_m:[0.001,0.002,0.001],flags:[],no_claim:'click only'},
    conditional_lens_uncertainty:{status:'AVAILABLE',input:{schema:'ftx-triangulation-lens-noise/2'},sigma_m:[0.003,0.004,0.003],flags:[],no_claim:'lens only'},
    conditional_sheet_uncertainty:{status:'AVAILABLE',sigma_m:[0.005,0.006,0.005],flags:[],no_claim:'corners only'},
    conditional_reference_scale_uncertainty:{status:'AVAILABLE',sigma_m:[0.001,0.002,0.003],
      covariance_m2:{rows:[[0.000001,-0.000002,0.000003],[-0.000002,0.000004,-0.000006],[0.000003,-0.000006,0.000009]]},
      reference_origin_m:[0,0,0],flags:[],no_claim:'uniform scale only; excludes sheet flatness'}}))
    .replace('"reprojection":[]','"reprojection":[{"frame":{"timestamp_us":18446744073709551615}}]');
  await w.emit({type:'result',request:m.request,report:raw});
  assert.equal(p.e.triangulationReport.textContent,raw);
  assert.deepEqual(await Promise.all(p.e.triangulationDownloads.children.map(a=>p.urls.get(a.href).text())),[raw,input,noise,lens,sheet,scale]);
  assert.equal(p.e.triangulationDownloads.children.at(-1).download,'triangulation-reference-scale-noise.json');
  assert.match(p.e.triangulationPrecision.textContent,/Conditional reference-scale uncertainty: AVAILABLE/);
  assert.match(p.e.triangulationPrecision.textContent,/Scale-only covariance \[m²\].*0.000001, -0.000002, 0.000003/);
  assert.match(p.e.triangulationPrecision.textContent,/shared by all views.*adding views does not average it away/);
  assert.match(p.e.triangulationPrecision.textContent,/no total measurement uncertainty/);
  assert.match(p.e.triangulationFlags.textContent,/excludes sheet flatness/);
  assert.equal(p.e.openWorkbench.disabled,true);assert.equal(p.e.report.textContent,'');
  p.e.triangulationReferenceScaleNoise.handlers.change();assert.equal(p.urls.size,0);assert.equal(p.e.triangulationResult.hidden,true);
  await w.emit({type:'result',request:m.request,report:raw});assert.equal(p.e.triangulationResult.hidden,true);
});

test('reference-scale unavailable precision stays separate from accepted geometry and cannot silently disappear',async()=>{
  const p=await photoPage();p.e.triangulationInput.files=[file('{}')];p.e.triangulationReferenceScaleNoise.files=[file('{}')];
  await p.e.triangulationRun.onclick();let w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(triangulationReport({
    conditional_reference_scale_uncertainty:{status:'UNAVAILABLE',sigma_m:null,covariance_m2:null,
      flags:['scale covariance not representable'],no_claim:'uniform scale only'}}))});
  assert.equal(p.e.triangulationResult.hidden,false);assert.match(p.e.triangulationPoint.textContent,/World point/);
  assert.match(p.e.triangulationStatus.textContent,/requested reference-scale uncertainty is unavailable/);
  assert.doesNotMatch(p.e.triangulationPrecision.textContent,/Scale-only covariance/);
  assert.match(p.e.triangulationFlags.textContent,/not representable/);assert.equal(p.e.triangulationDownloads.children.length,3);
  await p.e.triangulationRun.onclick();w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(triangulationReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
  assert.match(p.e.triangulationError.textContent,/did not return the requested reference-scale/);
});

test('reference-scale sources preflight the byte limit and reject empty and invalid UTF-8 before starting a worker',async()=>{
  const p=await photoPage();let reads=0;
  p.e.triangulationInput.files=[{size:2,arrayBuffer:async()=>{reads++;return new TextEncoder().encode('{}').buffer;}}];
  p.e.triangulationReferenceScaleNoise.files=[{size:16*1024*1024+1,arrayBuffer:async()=>{reads++;throw Error('must not read');}}];
  await p.e.triangulationRun.onclick();assert.equal(reads,0);assert.equal(p.workers.length,0);
  assert.match(p.e.triangulationError.textContent,/Reference-size.*16 MiB/);
  p.e.triangulationReferenceScaleNoise.files=[file('')];await p.e.triangulationRun.onclick();
  assert.match(p.e.triangulationError.textContent,/reference-scale file is empty/);
  p.e.triangulationReferenceScaleNoise.files=[{size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer}];
  await p.e.triangulationRun.onclick();assert.equal(p.workers.length,0);
  p.e.triangulationClearReferenceScaleNoise.onclick();assert.equal(p.e.triangulationReferenceScaleNoise.files.length,0);
  await p.e.triangulationRun.onclick();assert.equal(p.current().messages[0].referenceScaleNoise,'');
});

test('reference-scale edits, removal, operation changes and page exit cancel stale work without changing photo evidence',async()=>{
  const p=await photoPage();p.select();await p.analyze();await p.measure();
  const photo=p.e.report.textContent,photoUrls=[...p.urls.keys()],before=p.workers.length;
  p.e.triangulationInput.files=[file('{}')];let finish;
  p.e.triangulationReferenceScaleNoise.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const pending=p.e.triangulationRun.onclick();p.e.triangulationClearReferenceScaleNoise.onclick();
  finish(new TextEncoder().encode('{}').buffer);await pending;assert.equal(p.workers.length,before);
  for(const operation of ['bundle-adjust','still-window']) {
    p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
    p.e.triangulationReferenceScaleNoise.files=[file('{}')];await p.e.triangulationRun.onclick();const old=p.current();
    p.e.geometryOperation.value=operation;p.e.geometryOperation.handlers.change();assert.equal(old.dead,true);
    assert.equal(p.e.triangulationReferenceScaleNoise.files.length,0);assert.equal(p.e.triangulationReferenceScaleNoise.disabled,true);
    assert.equal(p.e.triangulationClearReferenceScaleNoise.disabled,true);
    await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(triangulationReport())});
    assert.equal(p.e.triangulationResult.hidden,true);assert.deepEqual([...p.urls.keys()],photoUrls);
    assert.equal(p.e.report.textContent,photo);assert.equal(p.e.openWorkbench.disabled,false);
  }
  p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
  p.e.triangulationReferenceScaleNoise.files=[file('{}')];await p.e.triangulationRun.onclick();const old=p.current();
  p.windowEvents.pagehide();assert.equal(old.dead,true);
  await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(triangulationReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
});

test('triangulation page retains exact reports and sources, including full-width timestamps, without creating photo records',async()=>{
  const p=await photoPage();assert.equal(p.e.triangulationRun.disabled,true);
  const input=' \r\n{"timestamp_us":18446744073709551615}\r\n',noise=' {"sigma":"original λ"}\r\n';
  p.e.triangulationInput.files=[file(input)];p.e.triangulationNoise.files=[file(noise)];p.e.triangulationInput.handlers.change();
  assert.equal(p.e.triangulationRun.disabled,false);await p.e.triangulationRun.onclick();const w=p.current(),message=w.messages[0];
  assert.equal(message.input,input);assert.equal(message.noise,noise);assert.equal(message.op,'triangulate');
  assert.equal(p.e.triangulationRun.disabled,true);assert.equal(p.e.triangulationCancel.disabled,false);
  const raw=JSON.stringify(triangulationReport()).replace('"reprojection":[]','"reprojection":[{"frame":{"timestamp_us":18446744073709551615}}]');
  await w.emit({type:'result',request:message.request,report:raw});
  assert.equal(p.e.triangulationReport.textContent,raw);assert.equal(p.e.triangulationResult.hidden,false);
  assert.equal(p.e.triangulationRun.disabled,false);assert.equal(p.e.triangulationCancel.disabled,true);
  assert.match(p.e.triangulationPrecision.textContent,/No click uncertainty/);
  const downloads=p.e.triangulationDownloads.children;
  assert.deepEqual(await Promise.all(downloads.map(a=>p.urls.get(a.href).text())),[raw,input,noise]);
  assert.equal(p.e.openWorkbench.disabled,true);assert.equal(p.e.report.textContent,'');
  p.e.triangulationNoise.handlers.change();assert.equal(p.urls.size,0);assert.equal(p.e.triangulationResult.hidden,true);
  await w.emit({type:'result',request:message.request,report:raw});assert.equal(p.e.triangulationResult.hidden,true);
});

test('triangulation page shows unavailable precision separately and retains rejected diagnostics',async()=>{
  const p=await photoPage();p.e.triangulationInput.files=[file('{}')];p.e.triangulationInput.handlers.change();
  for(const report of [triangulationReport({conditional_click_uncertainty:{status:'UNAVAILABLE',sigma_m:null,flags:['lens boundary'],no_claim:'click only'}}),
    triangulationReport({status:'UNOBSERVABLE',point_m:null,flags:['weak parallax']})]) {
    await p.e.triangulationRun.onclick();const w=p.current();
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(report)});
    assert.equal(p.e.triangulationResult.hidden,false);assert.equal(p.e.triangulationDownloads.children.length,2);
    if(report.point_m) {assert.match(p.e.triangulationStatus.textContent,/requested click uncertainty is unavailable/);assert.match(p.e.triangulationPrecision.textContent,/No covariance estimate/);}
    else {assert.match(p.e.triangulationStatus.textContent,/not accepted/);assert.match(p.e.triangulationPoint.textContent,/No usable point/);}
    assert.equal(p.e.openWorkbench.disabled,true);
  }
});

test('triangulation cancels late reads and stale worker events without withdrawing independent photo evidence',async()=>{
  const p=await photoPage();p.select();await p.analyze();await p.measure();const photo=p.e.report.textContent;
  p.e.triangulationInput.files=[file('{}')];p.e.triangulationInput.handlers.change();await p.e.triangulationRun.onclick();
  const old=p.current(),request=old.messages[0].request;
  await old.emit({type:'result',request:request+1,report:JSON.stringify(triangulationReport())});assert.equal(p.e.triangulationResult.hidden,true);
  p.e.triangulationCancel.onclick();assert.equal(old.dead,true);
  await old.emit({type:'result',request,report:JSON.stringify(triangulationReport())});assert.equal(p.e.triangulationResult.hidden,true);
  assert.equal(p.e.report.textContent,photo);assert.equal(p.e.openWorkbench.disabled,false);
  let finish;const count=p.workers.length;
  p.e.triangulationInput.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const pending=p.e.triangulationRun.onclick();p.e.triangulationInput.handlers.change();finish(new TextEncoder().encode('{}').buffer);await pending;
  assert.equal(p.workers.length,count);assert.equal(p.e.triangulationResult.hidden,true);
  p.e.triangulationInput.files=[file('{}')];await p.e.triangulationRun.onclick();const live=p.current();
  p.windowEvents.pagehide();await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(triangulationReport())});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
});

test('triangulation preflights both byte budgets, rejects empty/invalid noise files and clears failed outputs',async()=>{
  for(const oversized of ['triangulationInput','triangulationNoise']) {
    const p=await photoPage();let reads=0;p.e.triangulationInput.files=[{size:2,arrayBuffer:async()=>{reads++;return new TextEncoder().encode('{}').buffer;}}];
    p.e[oversized].files=[{size:256*1024+1,arrayBuffer:async()=>{reads++;throw Error('must not read');}}];
    await p.e.triangulationRun.onclick();assert.equal(reads,0);assert.equal(p.workers.length,0);assert.match(p.e.triangulationError.textContent,/256 KiB/);
  }
  const p=await photoPage();p.e.triangulationInput.files=[file('{}')];p.e.triangulationNoise.files=[file('')];
  await p.e.triangulationRun.onclick();assert.equal(p.workers.length,0);assert.match(p.e.triangulationError.textContent,/file is empty/);
  p.e.triangulationClearNoise.onclick();assert.equal(p.e.triangulationNoise.files.length,0);
  p.e.triangulationNoise.files=[{size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer}];await p.e.triangulationRun.onclick();assert.equal(p.workers.length,0);
  p.e.triangulationClearNoise.onclick();await p.e.triangulationRun.onclick();const w=p.current();
  await w.emit({type:'error',request:w.messages[0].request,message:'native capture refusal'});
  assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);assert.match(p.e.triangulationError.textContent,/native capture refusal/);
  await p.e.triangulationRun.onclick();p.current().onerror({message:'worker crash'});assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
});

function bundleReport(overrides={}) {
  return {schema:'ftx-bundle/1',status:'ACCEPTED',solution:{views:[],landmarks:[{id:'p',position_m:[0,-0.4,1.2]}]},
    input:{views:[{},{},{}],landmarks:[{id:'p'}]},iterations:7,objective_history:[100,0],checks:[],flags:[],advisories:[],no_claim:'Synthetic local anchored geometry only',...overrides};
}

test('bundle worker forwards exact raw sources and textual limits without invoking another estimator',async()=>{
  const source={request:21,op:'bundle-adjust',input:' \r\n{"timestamp_us":18446744073709551615}\r\n',iterations:'50.5',noise:'must not use'};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'bundle-adjust',input:source.input,iterations:'50.5'}]);assert.equal(w.instances.length,0);
  const failed=await photoWorker({failBundle:true});assert.equal((await failed.send(source)).type,'error');
  assert.deepEqual(failed.calls.map(call=>call.kind),['bundle-adjust']);
});

test('bundle mode clears separate noise and retains exact input, limit and native report downloads',async()=>{
  const p=await photoPage(),input=' \r\n{"bundle":"original λ","timestamp_us":18446744073709551615}\r\n';
  p.e.triangulationInput.files=[file(input)];p.e.triangulationNoise.files=[file('old triangulation noise')];
  p.e.geometryOperation.value='bundle-adjust';p.e.geometryOperation.handlers.change();
  assert.equal(p.e.triangulationNoise.files.length,0);assert.equal(p.e.triangulationNoise.disabled,true);
  assert.equal(p.e.geometryNoiseControls.hidden,true);assert.equal(p.e.geometryBundleControls.hidden,false);
  assert.equal(p.e.geometryInputKind.textContent,'ftx-bundle-input/1');p.e.bundleIterations.value='050';
  await p.e.triangulationRun.onclick();const w=p.current(),message=w.messages[0];
  assert.equal(message.op,'bundle-adjust');assert.equal(message.input,input);assert.equal(message.iterations,'050');assert.equal(message.noise,'');
  const raw=JSON.stringify(bundleReport());await w.emit({type:'result',request:message.request,report:raw});
  assert.match(p.e.triangulationPoint.textContent,/Refined landmarks/);assert.match(p.e.triangulationSummary.textContent,/limit 050/);
  assert.match(p.e.triangulationSummary.textContent,/normalized residual sum of squares: 100 → 0/);
  const links=p.e.triangulationDownloads.children;
  assert.deepEqual(links.map(a=>a.download),['bundle.json','bundle-input.json','bundle-iterations.txt']);
  assert.deepEqual(await Promise.all(links.map(a=>p.urls.get(a.href).text())),[raw,input,'050']);
  assert.equal(p.e.openWorkbench.disabled,true);assert.match(p.e.triangulationPrecision.textContent,/no camera.*covariance/);
  p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
  assert.equal(p.urls.size,0);assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.e.bundleIterations.disabled,true);
  assert.equal(p.e.geometryInputKind.textContent,'ftx-triangulation-input/1');
  await w.emit({type:'result',request:message.request,report:raw});assert.equal(p.e.triangulationResult.hidden,true);
});

test('bundle budget edits cancel reads/workers and failed solves expose diagnostics without initial guesses as results',async()=>{
  const p=await photoPage();p.e.geometryOperation.value='bundle-adjust';p.e.geometryOperation.handlers.change();p.e.triangulationInput.files=[file('{}')];
  for(const status of ['BUDGET_STOP','UNOBSERVABLE','REJECTED']) {
    await p.e.triangulationRun.onclick();const w=p.current();
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bundleReport({status,solution:null}))});
    assert.equal(p.e.triangulationResult.hidden,false);assert.match(p.e.triangulationPoint.textContent,/No optimized geometry/);
    assert.match(p.e.triangulationPoint.textContent,/initial guesses/);assert.equal(p.e.triangulationDownloads.children.length,3);
    assert.equal(p.e.openWorkbench.disabled,true);
  }
  await p.e.triangulationRun.onclick();const old=p.current();p.e.bundleIterations.value='1';p.e.bundleIterations.handlers.input();
  assert.equal(old.dead,true);await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(bundleReport())});
  assert.equal(p.urls.size,0);assert.equal(p.e.triangulationResult.hidden,true);
  let finish;const count=p.workers.length;p.e.triangulationInput.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const pending=p.e.triangulationRun.onclick();p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
  finish(new TextEncoder().encode('{}').buffer);await pending;assert.equal(p.workers.length,count);
  p.e.geometryOperation.value='unsupported';await p.e.triangulationRun.onclick();assert.equal(p.workers.length,count);
  assert.match(p.e.triangulationError.textContent,/supported geometry operation/);
});

async function compiledPhotoBindings(){
  const pkg=process.env.FTX_WASM_PKG?path.resolve(process.env.FTX_WASM_PKG):path.join(root,'web/pkg');
  const ftx=await import(require('node:url').pathToFileURL(path.join(pkg,'ftx_wasm.js')).href);
  ftx.initSync({module:fs.readFileSync(path.join(pkg,'ftx_wasm_bg.wasm'))});return ftx;
}

function stillReport(overrides={}) {
  return {schema:'ftx-still-window/1',status:'STILL_CANDIDATE',input:{frames:[{},{},{},{}],max_motion_mm:5},
    fit_landmarks:3,held_out_landmarks:1,checks:[{name:'held',partition:'held_out',motion_mm:0,passed:true,flags:[]}],
    flags:[],advisories:[],no_claim:'Human review required',...overrides};
}

function bodyFitReport(overrides={}) {
  return {schema:'ftx-body-fit/1',status:'ACCEPTED',input:{frames:[{frame:{stream:'synthetic',timestamp_us:1}}]},
    model:{measurements:['stature']},model_evaluations:42,flags:[],advisories:['Conditional on supplied cameras'],
    attempts:[{status:'CONVERGED',model_evaluations:42,cost_history:[8,0.01],flags:[],checks:[
      {frame:{stream:'synthetic',timestamp_us:1},name:'shoulder',partition:'held_out',unit:'px',residual:0.5,limit:3,passed:true},
      {frame:null,name:'stature',partition:'fit',unit:'m',residual:0.001,limit:0.006,passed:true}]}],
    solution:{shape:[0.6],poses:[],predicted_measurements_m:[1.3]},no_claim:'Not measured anatomy or physical fit.',...overrides};
}
function bodyFrameReport(overrides={}) {
  return {schema:'ftx-body-frame-review/1',frame_index:0,frame:{stream:'synthetic',timestamp_us:1},
    frame_label:'synthetic @ 18446744073709551615 us',image_size_px:[640,480],rotation_cw_deg:90,
    camera:{source:'native'},mesh_obj:'# exact native MODEL_FIT\nv 0.12345678912345678 -0 2\nf 1 2 3\n',
    triangles:[[0,1,2]],projected_vertices_px:[[20,30],[70,30],[20,80],null],unprojectable_vertices:1,
    projection_kind:'straight_edges',keypoints:[
      {name:'shoulder',partition:'held_out',observed_px:[20,30],predicted_px:[20.5,30],sigma_px:1,residual_px:0.5},
      {name:'waist',partition:'fit',observed_px:[30,40],predicted_px:[30,40],sigma_px:1,residual_px:0}],
    silhouette:{lines:[{observation:{axis:'horizontal',at_px:70,partition:'held_out',intervals_px:[[10,40]]},
      comparison:{predicted_intervals_px:[[11,41]],passed:true}}]},no_claim:'Not full-mask, occlusion or real-wearer fit.',...overrides};
}
function bodyStartFrameReport(overrides={}) {
  return bodyFrameReport({schema:'ftx-body-start-frame-review/1',status:'INITIALIZATION_REVIEW',body_fitted:false,
    start_index:0,start_count:2,frame_count:2,pose_evaluations:1,
    shape_parameters:[{name:'height',lower:0,upper:1,unit:'coefficient'}],shape_values:[0.6],
    pose_parameters:[{name:'root_tx',lower:-3,upper:3,unit:'m'}],pose_values:[0.2],diagnostics:[],
    mesh_obj:'# declared INITIALIZATION; no fitted body\nv 0.12345678912345678 -0 2\nf 1 2 3\n',
    no_claim:'Declared starting pose only. No optimization or acceptance was performed.',...overrides});
}
function selectBodyFit(p,input=' {"timestamp_us":18446744073709551615,"evidence":"λ"}\r\n') {
  p.e.bodyFitModel.files=[Object.assign(new Blob(['original model']),{name:'model.ftxbody'})];p.e.bodyFitInput.files=[file(input)];
  p.e.bodyFitInput.handlers.change();return input;
}
function selectSavedBodyFit(p,report=JSON.stringify(bodyFitReport())) {
  p.e.bodyFitModel.files=[Object.assign(new Blob(['original model']),{name:'model.ftxbody'})];
  p.e.bodyFitSaved.files=[file(report,'accepted-fit.json')];p.e.bodyFitSaved.handlers.change();return report;
}
async function openCaptureBodyReview(p,overrides={}) {
  selectSavedBodyFit(p);await p.e.bodyFitOpen.onclick();
  const source_image={frame:{stream:'synthetic',timestamp_us:1},image_name:'capture & <original>.png',
    image_sha256:'ab'.repeat(32),image_size_px:[640,480],rotation_cw_deg:90};
  const review=' \r\n'+JSON.stringify(bodyFrameReport({source_image,...overrides}))
    .replaceAll('"timestamp_us":1','"timestamp_us":18446744073709551615')+'\r\n';
  const w=p.current();await w.emit({type:'result',request:w.messages[0].request,report:review});return review;
}
function selectBodyReviewImage(p,image=file('original capture bytes','capture.png')) {
  p.e.bodyFitReviewImage.files=[image];p.e.bodyFitReviewImage.handlers.change();
}
function bodyTargetsReport(overrides={}) {
  return {schema:'ftx-body-target-authoring/1',body_fitted:false,input:'{}',input_sha256:'a'.repeat(64),
    original_input_sha256:'a'.repeat(64),model_sha256:'c'.repeat(64),start_count:2,target_count:2,
    editor_html:'<!doctype html><p>Shared native target picker</p>',...overrides};
}
async function loadBodyTargets(p,overrides={}) {
  await p.e.bodyTargetsLoad.onclick();const w=p.current(),request=w.messages[0];
  assert.equal(request.op,'body-fit-targets');assert.equal(request.edits,'');
  const view=bodyTargetsReport({input:request.input,...overrides});
  await w.emit({type:'result',request:request.request,report:JSON.stringify(view)});
  const messages=[],source={postMessage:(m,origin)=>messages.push({m,origin})};
  p.e.bodyTargetsFrame.contentWindow=source;p.e.bodyTargetsFrame.onload();
  assert.equal(messages[0].m.type,'ftx-body-target-connect');assert.match(messages[0].m.token,/^[0-9a-f]{32}$/);
  return {view,source,token:messages[0].m.token};
}
function targetReturn(view,token) {
  return {type:'ftx-body-target-apply',token,annotations:{schema:'ftx-body-targets/1',source_input:'',
    source_input_sha256:view.input_sha256,model_sha256:view.model_sha256,
    keypoints:{landmark:{kind:'surface',face:0,barycentric:[0.2,0.3,0.5]}}}};
}

test('body-target worker delegates exact source-bound definitions and rejects transport failures',async()=>{
  const request={request:77,op:'body-fit-targets',model:new Uint8Array([4,2]).buffer,
    input:' {"timestamp_us":18446744073709551615}\r\n',edits:' {"keypoints":{}}\r\n'};
  const w=await photoWorker(),result=await w.send(request);
  assert.equal(result.type,'result');assert.deepEqual(w.calls,[{kind:'body-targets',model:[4,2],input:request.input,edits:request.edits}]);
  for(const bad of [{input:null},{edits:null},{edits:' '.repeat(256*1024+1)},{model:new ArrayBuffer(0)}]) {
    const failed=await photoWorker();assert.equal((await failed.send({...request,...bad})).type,'error');assert.equal(failed.calls.length,0);
  }
  const failed=await photoWorker({bodyTargets:()=>{throw Error('observed target missing');}});
  assert.match((await failed.send(request)).message,/observed target missing/);
});

test('body-target picker returns only through its current isolated source and feeds the exact edited snapshot to fitting',async()=>{
  const p=await photoPage(),input=selectBodyFit(p,' {"timestamp_us":18446744073709551615,"target":"original"}\r\n');
  const {view,source,token}=await loadBodyTargets(p),message=targetReturn(view,token),count=p.workers.length;
  assert.match(read('photo.html'),/sandbox="allow-scripts allow-downloads"/);
  assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyStartsLoad.disabled,true);assert.equal(p.e.bodyPointsLoad.disabled,true);
  await p.e.bodyFitRun.onclick();await p.e.bodyStartsLoad.onclick();assert.equal(p.workers.length,count);
  for(const event of [{origin:'https://foreign.invalid',source,data:message},{origin:'null',source:{},data:message},
    {origin:'null',source,data:{...message,token:'wrong'}}]) await p.windowEvents.message(event);
  assert.equal(p.workers.length,count);
  await p.windowEvents.message({origin:'null',source,data:{...message,annotations:{...message.annotations,model_sha256:'d'.repeat(64)}}});
  assert.equal(p.workers.length,count);assert.match(p.e.bodyTargetsError.textContent,/match the current/);
  await p.windowEvents.message({origin:'null',source,data:message});const worker=p.current(),request=worker.messages[0];
  assert.equal(request.input,input);assert.equal(p.e.bodyTargetsFrame.hidden,true);
  assert.deepEqual(JSON.parse(request.edits),{input_sha256:view.input_sha256,model_sha256:view.model_sha256,keypoints:message.annotations.keypoints});
  const edited=input.replace('original','authored');
  await worker.emit({type:'result',request:request.request,report:JSON.stringify(bodyTargetsReport({input:edited,input_sha256:'b'.repeat(64)}))});
  assert.equal(p.e.bodyTargetsError.textContent,'');assert.equal(p.e.bodyTargetsFrame.srcdoc,'');assert.equal(p.e.bodyFitRun.disabled,false);
  assert.equal(await p.urls.get(p.e.bodyTargetsDownloads.children[0].href).text(),edited);
  await p.windowEvents.message({origin:'null',source,data:message});assert.equal(p.current(),worker,'closed picker cannot return twice');
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,edited);
});

test('body-target cancellation and source replacement discard delayed reads workers and old review channels',async()=>{
  for(const cancel of [p=>p.e.bodyTargetsCancel.onclick(),p=>p.e.bodyFitInput.handlers.change(),p=>p.windowEvents.pagehide()]) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyTargetsLoad.onclick();const worker=p.current();cancel(p);
    await worker.emit({type:'result',request:worker.messages[0].request,report:JSON.stringify(bodyTargetsReport({input:worker.messages[0].input}))});
    assert.equal(worker.dead,true);assert.equal(p.e.bodyTargetsFrame.hidden,true);assert.equal(p.urls.size,0);
  }
  const p=await photoPage();selectBodyFit(p);let finish;
  p.e.bodyFitInput.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const pending=p.e.bodyTargetsLoad.onclick();p.e.bodyTargetsCancel.onclick();finish(new TextEncoder().encode('{}').buffer);await pending;
  assert.equal(p.workers.length,0);
  selectBodyFit(p);const {view,source,token}=await loadBodyTargets(p),onload=p.e.bodyTargetsFrame.onload;
  p.e.bodyTargetsCancel.onclick();onload();await p.windowEvents.message({origin:'null',source,data:targetReturn(view,token)});
  assert.equal(p.workers.length,1);assert.equal(p.e.bodyTargetsFrame.srcdoc,'');
  await p.e.bodyTargetsLoad.onclick();const worker=p.current();
  await worker.emit({type:'result',request:worker.messages[0].request,report:JSON.stringify(bodyTargetsReport({input:'replaced source'}))});
  assert.match(p.e.bodyTargetsError.textContent,/complete source-bound/);assert.equal(p.e.bodyTargetsFrame.hidden,true);
});

function targetPicker(html,script,data) {
  const elements=Object.fromEntries([...html.matchAll(/id="([^"]+)"/g)].map(m=>[m[1],new Element()]));
  for(const e of Object.values(elements)){e.dataset={};e.removeAttribute=name=>{delete e[name];};e.add=value=>e.children.push(value);}
  elements.targetCanvas.width=960;elements.targetCanvas.height=720;elements.yaw.value='0';elements.pitch.value='0';elements.zoom.value='1';
  elements.targetData.textContent=JSON.stringify(data);
  const messages=[],events={},parent={postMessage:(m,origin)=>messages.push({m,origin})};
  class LocalURL extends URL {}let serial=0;LocalURL.createObjectURL=()=>`blob:${++serial}`;LocalURL.revokeObjectURL=()=>{};
  const context=vm.createContext({document:{getElementById:id=>elements[id],querySelectorAll:()=>[]},
    window:{parent,addEventListener:(name,fn)=>{events[name]=fn;}},URL:LocalURL,Blob,TextEncoder,TextDecoder,structuredClone,
    requestAnimationFrame:()=>0,Option:class {constructor(text,value){this.textContent=text;this.value=value;}}});
  vm.runInContext(script,context);
  return {elements,messages,events,parent};
}
test('body-target shared native picker requires an explicit parent channel and reviewed complete target return',()=>{
  const base=path.join(root,'crates/ftx-cli/src/measure/body_fit'),html=fs.readFileSync(base+'/target_review.html','utf8');
  const annotations={schema:'ftx-body-targets/1',source_input:'',source_input_sha256:'a'.repeat(64),model_sha256:'c'.repeat(64),keypoints:{}};
  const {elements,messages,events,parent}=targetPicker(html,fs.readFileSync(base+'/target_review.js','utf8'),
    {portable:true,annotations,observed_names:[],preview:{status:'UNFITTED'},
      mesh:{vertices_m:[[0,0,0],[1,0,0],[0,0,1]],triangles:[[0,1,2]]},bones:[{name:'root',head_m:[0,0,0],tail_m:[0,0,1]}]});
  elements.targetKind.value='bone_head';elements.targetBone.value='root';elements.targetKind.handlers.change();
  elements.targetName.value='landmark';elements.targetName.handlers.input();elements.applyTarget.handlers.click();
  assert.match(elements.targetStatus.textContent,/Applied landmark/);assert.equal(elements.targetReturn.disabled,true);
  events.message({source:{},data:{type:'ftx-body-target-connect',token:'1'.repeat(32)}});assert.equal(elements.targetReturn.disabled,true);
  events.message({source:parent,data:{type:'ftx-body-target-connect',token:'2'.repeat(32)}});assert.equal(elements.targetReturn.disabled,false);
  events.message({source:parent,data:{type:'ftx-body-target-connect',token:'3'.repeat(32)}});
  elements.targetReturn.handlers.click();assert.equal(messages.length,1);assert.equal(messages[0].m.token,'2'.repeat(32));
  assert.equal(messages[0].m.type,'ftx-body-target-apply');assert.equal(messages[0].m.annotations.source_input_sha256,annotations.source_input_sha256);
  assert.equal(messages[0].m.annotations.keypoints.landmark.kind,'bone_head');
  elements.targetName.handlers.input();assert.equal(elements.targetReturn.disabled,true);assert.equal(messages.at(-1).m.type,'ftx-body-target-dirty');
  elements.targetReturn.handlers.click();assert.equal(messages.filter(x=>x.m.type==='ftx-body-target-apply').length,1);
});

function bodyStartsReport(overrides={}) {
  return {schema:'ftx-body-starts-review/1',input:'{}',input_sha256:'a'.repeat(64),original_input_sha256:'a'.repeat(64),model_sha256:'c'.repeat(64),
    shape:[{name:'height <λ>',lower:0,upper:1,unit:'dimensionless'}],pose:[{name:'root_x_m',lower:-3,upper:3,unit:'m'}],
    frames:[{frame_index:0,label:'Frame 1: late <λ> @ 18446744073709551615 us',identity:{stream:'late <λ>',timestamp_us:'18446744073709551615'}},
      {frame_index:1,label:'Frame 2: early @ 9007199254740993 us',identity:{stream:'early',timestamp_us:'9007199254740993'}}],
    starts:[{shape:[0.4],poses:[{frame_index:0,values:[0.1]},{frame_index:1,values:[0.2]}]},
      {shape:[0.6],poses:[{frame_index:0,values:[0.15]},{frame_index:1,values:[0.25]}]}],...overrides};
}
function bodyStartField(p,id) {
  const descend=node=>[node,...node.children.flatMap(descend)];
  const input=descend(p.e.bodyStartsFields).find(node=>node.id===id);assert.ok(input,`missing start field ${id}`);return input;
}

// Exercise the native review's embedded editor as shipped, including its prepared-input download.
function nativeStartsData({fixed=0.7,starts=2}={}) {
  const view=bodyStartsReport();
  view.pose=[{name:'root_x_m',lower:-2,upper:2,unit:'m'}];
  view.frames[0].fixed_pose={values:{root_x_m:fixed},evidence:'Explicit first-frame placement'};
  view.frames[1].fixed_pose={values:{root_x_m:-0.4},evidence:'Explicit second-frame placement'};
  view.annotations={schema:'ftx-body-starts/1',source_input:'/checked/input.json',source_input_sha256:view.input_sha256,
    model_sha256:view.model_sha256,capture_sources_sha256:null,silhouettes:null,
    starts:view.starts.slice(0,starts).map(start=>({...start,poses:[{frame_index:0,values:[fixed]},
      {frame_index:1,values:[-0.4]}]}))};
  return view;
}
function nativeStartsEditor(data=nativeStartsData(),changePrepared=()=>{}) {
  const script=fs.readFileSync(path.join(root,'crates/ftx-cli/src/measure/body_fit/start_edit.js'),'utf8');
  const element=()=>{const e=new Element();e.dataset={};e.removeAttribute=name=>{delete e[name];};return e;};
  const ids=new Set(['startData',...Array.from(script.matchAll(/byId\('([^']+)'\)/g),m=>m[1])]);
  const e=Object.fromEntries([...ids].map(id=>[id,element()]));
  e.startDraftFile.type='file';e.startData.textContent=JSON.stringify(data);
  const prepared={schema:'ftx-anny-body-fit-input/1',model:{model_sha256:data.model_sha256,keypoints:{anchor:{kind:'bone_head',bone:'root'}}},
    fit:{schema:'ftx-body-fit-input/1',frames:data.frames.map(frame=>({
      frame:{stream:frame.identity.stream,timestamp_us:JSON.rawJSON(frame.identity.timestamp_us)},
      ...(Object.hasOwn(frame,'fixed_pose')?{fixed_pose:structuredClone(frame.fixed_pose)}:{}),
      keypoints:[{name:'anchor',pixel_px:[10,20],sigma_px:1,partition:'held_out'}]
    })),starts:[]}};
  changePrepared(prepared);e.startPreparedInput.textContent=JSON.stringify(prepared);
  const urls=new Map(),events={};let serial=0;
  class LocalURL extends URL {}
  LocalURL.createObjectURL=blob=>{const url=`blob:native-start-${++serial}`;urls.set(url,blob);return url;};
  LocalURL.revokeObjectURL=url=>{assert.equal(urls.delete(url),true);};
  const context=vm.createContext({document:{getElementById:id=>{assert.ok(e[id],`missing native start control ${id}`);return e[id];},createElement:element},
    window:{addEventListener:(name,fn)=>{events[name]=fn;}},URL:LocalURL,Blob,TextEncoder,TextDecoder,structuredClone,JSON});
  vm.runInContext(script,context);
  return {e,urls,events,data};
}
function nativeStartField(p,id) {
  return bodyStartField({e:{bodyStartsFields:p.e.startParameters}},id);
}
function editNativeStart(p,id,value) {
  const input=nativeStartField(p,id);input.value=value;input.handlers.input();
}

function nativeFixedControls(p,frame,index=0) {
  const group=p.e.startFixedFields.children[frame];
  return {prescribe:group.children[1+2*index].children[0],value:group.children[2+2*index].children[1],
    evidence:group.children.at(-1).children[1]};
}

test('native review authors frame constraints, reconciles all starts and reopens both source-bound handoffs',async()=>{
  const data=nativeStartsData();
  delete data.frames[0].fixed_pose;
  for(const [i,start] of data.annotations.starts.entries()) start.poses[0].values[0]=0.1+i/10;
  const p=nativeStartsEditor(data);
  const first=nativeFixedControls(p,0),second=nativeFixedControls(p,1);
  first.prescribe.checked=true;first.prescribe.handlers.change();
  first.value.value='0.83';first.value.handlers.input();
  first.evidence.value='Independent fixture position λ';first.evidence.handlers.input();
  second.prescribe.checked=false;second.prescribe.handlers.change();
  assert.equal(p.e.applyStart.disabled,true);assert.equal(p.e.startDraftDownload.hidden,true);
  // Start actions invoked while frame constraints are pending must preserve unapplied constraint edits.
  p.e.newStart.handlers.click();p.e.duplicateStart.handlers.click();p.e.midpointStart.handlers.click();
  p.e.applyStart.handlers.click();p.e.removeStart.handlers.click();
  p.e.startList.value='1';p.e.startList.handlers.change();
  assert.equal(p.e.startList.value,'0');
  assert.equal(nativeFixedControls(p,0).value.value,'0.83');
  assert.equal(p.e.applyFixedStarts.disabled,false);
  p.e.applyFixedStarts.handlers.click();
  assert.equal(p.e.startDownload.hidden,false,p.e.startStatus.textContent);
  assert.equal(nativeStartField(p,'start-pose-0-0').disabled,true);
  assert.equal(nativeStartField(p,'start-pose-1-0').disabled,false);
  const annotations=JSON.parse(await p.urls.get(p.e.startDownload.href).text());
  const fixed={values:{root_x_m:0.83},evidence:'Independent fixture position λ'};
  assert.deepEqual(annotations.fixed_poses,[{frame_index:0,fixed_pose:fixed},{frame_index:1,fixed_pose:null}]);
  assert.deepEqual(annotations.starts.map(s=>s.poses.map(p=>p.values)),[[[0.83],[-0.4]],[[0.83],[-0.4]]]);
  const exported=JSON.parse(await p.urls.get(p.e.startPreparedDownload.href).text(),
    (key,value,context)=>key==='timestamp_us'?context.source:value);
  assert.deepEqual(exported.fit.frames[0].fixed_pose,fixed);
  assert.equal(Object.hasOwn(exported.fit.frames[1],'fixed_pose'),false);
  for(const [i,frame] of exported.fit.frames.entries()){
    assert.deepEqual(frame.frame,data.frames[i].identity);
    assert.deepEqual(frame.keypoints,[{name:'anchor',pixel_px:[10,20],sigma_px:1,partition:'held_out'}]);
  }
  for(const start of exported.fit.starts)assert.deepEqual(start.poses.map(p=>p.frame),data.frames.map(f=>f.identity));
  p.e.resetStarts.handlers.click();
  annotations.fixed_poses.reverse();
  p.e.startDraftFile.files=[file(JSON.stringify(annotations))];await p.e.startDraftFile.handlers.change();
  assert.equal(nativeFixedControls(p,0).evidence.value,fixed.evidence);
  assert.equal(nativeFixedControls(p,1).prescribe.checked,false);
  assert.equal(p.e.startDownload.hidden,true);
  p.e.applyStart.handlers.click();assert.equal(p.e.startDownload.hidden,false);
  const stale=structuredClone(annotations);stale.source_input_sha256='0'.repeat(64);
  p.e.startDraftFile.files=[file(JSON.stringify(stale))];await p.e.startDraftFile.handlers.change();
  assert.match(p.e.startStatus.textContent,/different source/);
  assert.equal(p.e.startPreparedDownload.hidden,true);
  p.e.cancelStart.handlers.click();assert.equal(p.e.startPreparedDownload.hidden,false);
});

test('native review refuses invalid prescriptions and duplicate starts atomically and saves constraints before initializing',async()=>{
  const data=nativeStartsData();
  delete data.frames[0].fixed_pose;
  data.annotations.starts[1].shape=[0.4];
  data.annotations.starts[1].poses[0].values=[0.9];
  const p=nativeStartsEditor(data),control=nativeFixedControls(p,0);
  control.prescribe.checked=true;control.prescribe.handlers.change();control.value.value='0.51';
  for(const [evidence,value,expected] of [[' ','0.51',/evidence/],['λ'.repeat(2049),'0.51',/4096/],
    ['fixture','2',/inside the bounds/],['fixture','0.51',/duplicates/]]){
    control.evidence.value=evidence;control.value.value=value;p.e.applyFixedStarts.handlers.click();
    assert.match(p.e.startStatus.textContent,expected);assert.equal(p.e.startDownload.hidden,true);
  }
  p.e.cancelStart.handlers.click();
  assert.equal(nativeFixedControls(p,0).prescribe.checked,false);
  assert.equal(nativeStartField(p,'start-pose-0-0').value,'0.7');
  const empty=nativeStartsEditor(nativeStartsData({starts:0})),early=nativeFixedControls(empty,0);
  early.value.value='0.88';early.value.handlers.input();empty.e.applyFixedStarts.handlers.click();
  assert.equal(empty.e.startDownload.hidden,true);assert.equal(empty.e.startPreparedDownload.hidden,true);
  const draft=await empty.urls.get(empty.e.startDraftDownload.href).text();
  empty.e.resetStarts.handlers.click();
  empty.e.startDraftFile.files=[file(draft)];await empty.e.startDraftFile.handlers.change();
  empty.e.newStart.handlers.click();assert.equal(nativeStartField(empty,'start-pose-0-0').value,'0.88');
});

test('native body-start editor preserves fixed declarations through blanks midpoints copies and exact prepared exports',async()=>{
  const p=nativeStartsEditor(nativeStartsData({starts:0}));
  p.e.newStart.handlers.click();assert.equal(nativeStartField(p,'start-shape-0').value,'');
  for(const [index,value] of [0.7,-0.4].entries()){
    const control=nativeStartField(p,`start-pose-${index}-0`);
    assert.equal(control.value,String(value));assert.equal(control.readOnly,true);assert.equal(control.disabled,true);
  }
  assert.match(p.e.startParameters.children[1].children[1].children[0].textContent,/fixed for this frame.*Explicit first-frame/);
  p.e.midpointStart.handlers.click();p.e.applyStart.handlers.click();
  assert.match(p.e.startStatus.textContent,/1 applied start/);
  p.e.duplicateStart.handlers.click();editNativeStart(p,'start-shape-0','0.65');p.e.applyStart.handlers.click();
  assert.equal(p.e.startPreparedDownload.hidden,false);
  const text=await p.urls.get(p.e.startPreparedDownload.href).text();
  const prepared=JSON.parse(text,(key,value,context)=>key==='timestamp_us'?context.source:value);
  assert.deepEqual(prepared.fit.starts.map(start=>start.shape),[[0.5],[0.65]]);
  for(const start of prepared.fit.starts){
    assert.deepEqual(start.poses.map(pose=>pose.values),[[0.7],[-0.4]]);
    assert.deepEqual(start.poses.map(pose=>pose.frame.timestamp_us),p.data.frames.map(frame=>frame.identity.timestamp_us));
  }
  assert.deepEqual(prepared.fit.frames.map(frame=>frame.fixed_pose),p.data.frames.map(frame=>frame.fixed_pose));
  assert.deepEqual(prepared.fit.frames[0].keypoints,[{name:'anchor',pixel_px:[10,20],sigma_px:1,partition:'held_out'}]);
});

test('native body-start editor rejects direct and imported changes to fixed controls',async()=>{
  const p=nativeStartsEditor();
  editNativeStart(p,'start-pose-0-0','0.9');p.e.applyStart.handlers.click();
  assert.match(p.e.startStatus.textContent,/declared fixed value/);assert.equal(p.e.startPreparedDownload.hidden,true);
  p.e.cancelStart.handlers.click();assert.equal(nativeStartField(p,'start-pose-0-0').value,'0.7');
  const annotations=structuredClone(p.data.annotations);annotations.starts[1].poses[0].values[0]=0.9;
  p.e.startDraftFile.files=[file(JSON.stringify(annotations))];await p.e.startDraftFile.handlers.change();
  assert.match(p.e.startStatus.textContent,/Draft not loaded:.*declared fixed/);
  assert.equal(p.e.startDownload.hidden,true);assert.equal(p.e.startPreparedDownload.hidden,true);
  p.e.cancelStart.handlers.click();assert.equal(nativeStartField(p,'start-pose-0-0').value,'0.7');
});

test('native body-start editor retains exact interior fixed values when normalization would round to a bound',async()=>{
  const fixed=1.9999999999999998;assert.equal((fixed+2)/4,1);
  const p=nativeStartsEditor(nativeStartsData({fixed}));
  editNativeStart(p,'start-shape-0','0.45');p.e.applyStart.handlers.click();
  assert.equal(p.e.startPreparedDownload.hidden,false,p.e.startStatus.textContent+' '+p.e.startPreparedNotice.textContent);
  const prepared=JSON.parse(await p.urls.get(p.e.startPreparedDownload.href).text());
  assert.equal(prepared.fit.frames[0].fixed_pose.values.root_x_m,fixed);
  for(const start of prepared.fit.starts)assert.equal(start.poses[0].values[0],fixed);
  const annotations=structuredClone(p.data.annotations);annotations.starts[0].shape[0]=0.46;
  p.e.startDraftFile.files=[file(JSON.stringify(annotations))];await p.e.startDraftFile.handlers.change();
  assert.match(p.e.startStatus.textContent,/applied starts restored/);
  p.e.applyStart.handlers.click();assert.equal(p.e.startPreparedDownload.hidden,false);
});

test('native body-start editor binds prepared frame constraints to reviewed metadata independent of key order',()=>{
  for(const change of [frame=>{delete frame.fixed_pose;},frame=>{frame.fixed_pose=null;},
    frame=>{frame.fixed_pose.values.root_x_m=0.8;},frame=>{frame.fixed_pose.evidence='different placement source';}]){
    const p=nativeStartsEditor(nativeStartsData(),prepared=>change(prepared.fit.frames[0]));
    editNativeStart(p,'start-shape-0','0.45');p.e.applyStart.handlers.click();
    assert.equal(p.e.startPreparedDownload.hidden,true);assert.match(p.e.startPreparedNotice.textContent,/fixed|constraint/i);
    assert.equal(p.e.startDownload.hidden,false,'native source-bound annotation path remains available');
  }
  const data=nativeStartsData();data.pose.push({name:'root_y_m',lower:-2,upper:2,unit:'m'});
  for(const frame of data.frames)frame.fixed_pose.values.root_y_m=0.3;
  for(const start of data.annotations.starts)for(const pose of start.poses)pose.values.push(0.3);
  const p=nativeStartsEditor(data,prepared=>{
    const fixed=prepared.fit.frames[0].fixed_pose;prepared.fit.frames[0].fixed_pose={evidence:fixed.evidence,
      values:{root_y_m:fixed.values.root_y_m,root_x_m:fixed.values.root_x_m}};
  });
  editNativeStart(p,'start-shape-0','0.45');p.e.applyStart.handlers.click();assert.equal(p.e.startPreparedDownload.hidden,false);
  const legacy=nativeStartsData();for(const frame of legacy.frames)delete frame.fixed_pose;
  const old=nativeStartsEditor(legacy,prepared=>{prepared.fit.frames[0].fixed_pose=null;});
  editNativeStart(old,'start-shape-0','0.45');old.e.applyStart.handlers.click();assert.equal(old.e.startPreparedDownload.hidden,false);
});

function editBodyStart(p,id,value) {const input=bodyStartField(p,id);input.value=value;input.handlers.input();}
async function loadBodyStarts(p,overrides={}) {
  await p.e.bodyStartsLoad.onclick();const w=p.current(),message=w.messages[0];
  assert.equal(message.op,'body-fit-starts');assert.equal(message.edits,'');
  const view=bodyStartsReport({input:message.input,...overrides});
  await w.emit({type:'result',request:message.request,report:JSON.stringify(view)});return view;
}

test('body-start editor worker preserves source and edit bytes and refuses transport limits without another estimator',async()=>{
  const source={request:91,op:'body-fit-starts',model:new Uint8Array([8,5,3]).buffer,
    input:' \r\n{"timestamp_us":18446744073709551615,"evidence":"λ"}\r\n',edits:' {"starts":[]}\r\n'};
  const w=await photoWorker(),result=await w.send(source);
  assert.equal(result.type,'result');assert.equal(result.request,91);
  assert.deepEqual(w.calls,[{kind:'body-starts',model:[8,5,3],input:source.input,edits:source.edits}]);
  assert.equal(JSON.parse(result.report).input,source.input);assert.equal(w.instances.length,0);
  const failed=await photoWorker({bodyStarts:()=>{throw Error('duplicate starts refused');}});
  assert.match((await failed.send(source)).message,/duplicate starts refused/);
  for(const bad of [{input:null},{input:' '.repeat(16*1024*1024+1)},{edits:null},{edits:' '.repeat(64*1024+1)},
    {model:[]},{model:new ArrayBuffer(0)},{model:new ArrayBuffer(512*1024*1024+1)}]) {
    const invalid=await photoWorker();assert.equal((await invalid.send({...source,...bad})).type,'error');assert.equal(invalid.calls.length,0);
  }
});

test('body-start editor applies every named pose natively and uses exact edited input for preview fit and download',async()=>{
  const p=await photoPage(),original=selectBodyFit(p),view=await loadBodyStarts(p);
  assert.equal(p.e.bodyStartsEditor.hidden,false);assert.equal(p.e.bodyStartsFields.children[1].children[0].textContent,view.frames[0].label);
  assert.match(p.e.bodyStartsFields.children[0].children[1].children[0].textContent,/height <λ>/);
  editBodyStart(p,'bodyStart-shape-0','0.45');editBodyStart(p,'bodyStart-pose-1-0','-0');
  p.e.bodyStartsSelect.value='1';p.e.bodyStartsSelect.handlers.change();editBodyStart(p,'bodyStart-shape-0','0.65');
  p.e.bodyStartsSelect.value='0';p.e.bodyStartsSelect.handlers.change();assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.45');
  await p.e.bodyStartsApply.onclick();const apply=p.current(),message=apply.messages[0],edits=JSON.parse(message.edits);
  assert.equal(message.input,original);assert.equal(new TextDecoder().decode(message.model),'original model');
  assert.equal(edits.input_sha256,view.original_input_sha256);assert.equal(edits.model_sha256,view.model_sha256);
  assert.deepEqual(edits.starts.map(start=>start.shape),[[0.45],[0.65]]);assert.ok(Object.is(edits.starts[0].poses[1].values[0],-0));
  assert.deepEqual(edits.starts[0].poses.map(pose=>pose.frame_index),[0,1]);assert.equal(p.e.bodyFitRun.disabled,true);
  const native=' {"timestamp_us":18446744073709551615,"other_frame":9007199254740993,"edited":"native λ"}\r\n';
  await apply.emit({type:'result',request:message.request,report:JSON.stringify({...view,input:native,input_sha256:'b'.repeat(64),starts:edits.starts})});
  assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.e.bodyFitRun.disabled,false);assert.equal(p.e.bodyStartsApply.disabled,true);
  assert.equal(await p.urls.get(p.e.bodyStartsDownloads.children[0].href).text(),native);
  assert.equal(await new Blob([await p.e.bodyFitInput.files[0].arrayBuffer()]).text(),original);
  await p.e.bodyFitStartRun.onclick();const preview=p.current();assert.equal(preview.messages[0].input,native);
  await p.e.bodyFitRun.onclick();const fit=p.current();assert.equal(preview.dead,true);assert.equal(fit.messages[0].input,native);
  await fit.emit({type:'result',request:fit.messages[0].request,report:JSON.stringify(bodyFitReport())});
  assert.equal(await p.urls.get(p.e.bodyFitDownloads.children.find(a=>a.download==='body-fit-input.json').href).text(),native);
  p.e.bodyStartsReset.onclick();assert.equal(p.e.bodyStartsEditor.hidden,true);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.urls.size,0);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,original);
});

test('body-start editor keeps fixed pose frame identities while editing distinct shared shapes',async()=>{
  const p=await photoPage();selectBodyFit(p);
  const starts=[0.4,0.6].map(value=>({shape:[value],poses:[{frame_index:0,values:[]},{frame_index:1,values:[]}]}));
  const view=await loadBodyStarts(p,{pose:[],starts});
  assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.e.bodyStartsEditor.hidden,false);
  editBodyStart(p,'bodyStart-shape-0','0.45');
  await p.e.bodyStartsApply.onclick();const worker=p.current(),message=worker.messages[0],edits=JSON.parse(message.edits);
  assert.deepEqual(edits.starts.map(start=>start.shape),[[0.45],[0.6]]);
  for(const start of edits.starts)assert.deepEqual(start.poses,[{frame_index:0,values:[]},{frame_index:1,values:[]}]);
  const input=' {"fixed_pose":true,"timestamp_us":18446744073709551615}\r\n';
  await worker.emit({type:'result',request:message.request,
    report:JSON.stringify({...view,input,input_sha256:'b'.repeat(64),starts:edits.starts})});
  assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.e.bodyFitRun.disabled,false);
  assert.equal(await p.urls.get(p.e.bodyStartsDownloads.children[0].href).text(),input);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,input);
});


test('body-start editor preserves per-frame fixed pose values through blanks midpoints copies and worker edits',async()=>{
  const p=await photoPage();selectBodyFit(p);
  const frames=bodyStartsReport().frames;
  frames[0].fixed_pose={values:{root_x_m:0.7},evidence:'Explicit first-frame root placement'};
  frames[1].fixed_pose={values:{root_x_m:-0.4},evidence:'Explicit second-frame root placement'};
  const view=await loadBodyStarts(p,{frames,starts:[]});
  p.e.bodyStartsAdd.onclick();
  assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'');
  for(const [index,value] of [0.7,-0.4].entries()){
    const input=bodyStartField(p,'bodyStart-pose-'+index+'-0');
    assert.equal(input.value,String(value));assert.equal(input.readOnly,true);assert.equal(input.disabled,true);
  }
  const label=p.e.bodyStartsFields.children[1].children[1].children[0].textContent;
  assert.match(label,/fixed for this frame/);assert.match(label,/Explicit first-frame/);
  p.e.bodyStartsMidpoint.onclick();
  assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.5');
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').value,'0.7');
  assert.equal(bodyStartField(p,'bodyStart-pose-1-0').value,'-0.4');
  p.e.bodyStartsCopy.onclick();editBodyStart(p,'bodyStart-shape-0','0.65');
  // Programmatic events on disabled controls cannot alter the retained draft.
  editBodyStart(p,'bodyStart-pose-0-0','0.9');
  await p.e.bodyStartsApply.onclick();const worker=p.current(),message=worker.messages[0],edits=JSON.parse(message.edits);
  assert.equal(message.op,'body-fit-starts');assert.equal(edits.starts.length,2);
  for(const start of edits.starts)assert.deepEqual(start.poses,[{frame_index:0,values:[0.7]},{frame_index:1,values:[-0.4]}]);
  const input=' {"retained_fixed_frames":true,"timestamp_us":18446744073709551615}\r\n';
  await worker.emit({type:'result',request:message.request,
    report:JSON.stringify({...view,input,input_sha256:'b'.repeat(64),starts:edits.starts})});
  assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.e.bodyFitRun.disabled,false);
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').disabled,true);
  assert.equal(await p.urls.get(p.e.bodyStartsDownloads.children[0].href).text(),input);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,input);
});

test('body-start editor rejects invalid fixed pose metadata and mismatched checked starts',async()=>{
  for(const fixed of [null,{values:{},evidence:'source'},{values:{unknown:0},evidence:'source'},
    {values:{root_x_m:3},evidence:'source'},{values:{root_x_m:'0.1'},evidence:'source'},
    {values:{root_x_m:0.1},evidence:' '},{values:{root_x_m:0.1},evidence:'source',extra:true}]){
    const p=await photoPage();selectBodyFit(p);const frames=bodyStartsReport().frames;
    frames[0].fixed_pose=fixed;await loadBodyStarts(p,{frames,starts:[]});
    assert.equal(p.e.bodyStartsEditor.hidden,true);assert.match(p.e.bodyStartsError.textContent,/fixed pose/);
  }
  const p=await photoPage();selectBodyFit(p);const frames=bodyStartsReport().frames;
  frames[0].fixed_pose={values:{root_x_m:0.1},evidence:'source'};
  await loadBodyStarts(p,{frames}); // Second start disagrees with the fixed first-frame coordinate.
  assert.equal(p.e.bodyStartsEditor.hidden,true);assert.match(p.e.bodyStartsError.textContent,/fixed pose/);
});

test('body-start editor leaves unfixed frame controls editable and rejects changed fixed metadata on apply',async()=>{
  const p=await photoPage();selectBodyFit(p);const frames=bodyStartsReport().frames;
  frames[0].fixed_pose={values:{root_x_m:0.1},evidence:'Explicit fixed first frame'};
  const starts=bodyStartsReport().starts;starts[1].poses[0].values[0]=0.1;
  const view=await loadBodyStarts(p,{frames,starts});
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').disabled,true);
  assert.equal(bodyStartField(p,'bodyStart-pose-1-0').disabled,false);
  editBodyStart(p,'bodyStart-pose-1-0','0.8');
  await p.e.bodyStartsApply.onclick();const worker=p.current(),message=worker.messages[0],edits=JSON.parse(message.edits);
  assert.equal(edits.starts[0].poses[0].values[0],0.1);
  assert.equal(edits.starts[0].poses[1].values[0],0.8);
  const changedFrames=JSON.parse(JSON.stringify(frames));changedFrames[0].fixed_pose.evidence='different source';
  await worker.emit({type:'result',request:message.request,report:JSON.stringify({...view,
    input:'{"changed":true}',input_sha256:'b'.repeat(64),starts:edits.starts,frames:changedFrames})});
  assert.match(p.e.bodyStartsError.textContent,/controls or frames/);
  assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.urls.size,0);
});

test('body-start draft edits withdraw accepted handoffs and invalid applies cannot fit or restore stale output',async()=>{
  const p=await photoPage();selectBodyFit(p);await loadBodyStarts(p);await p.e.bodyFitRun.onclick();let w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyFitReport())});
  p.e.bodyFitWorkbench.onclick();const popup=p.popups[0];
  editBodyStart(p,'bodyStart-shape-0','1');
  assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.urls.size,0);
  assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyFitStartRun.disabled,true);
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-body-fit-sources-ready',token:new URL(popup.url).searchParams.get('bodyFitImport')}});
  assert.equal(popup.messages[0].data.type,'ftx-body-fit-sources-cancelled');
  let count=p.workers.length;await p.e.bodyStartsApply.onclick();assert.equal(p.workers.length,count);assert.match(p.e.bodyStartsError.textContent,/strictly between/);
  await p.e.bodyFitRun.onclick();await p.e.bodyFitStartRun.onclick();assert.equal(p.workers.length,count);
  editBodyStart(p,'bodyStart-shape-0','0.49');await p.e.bodyStartsApply.onclick();w=p.current();
  await w.emit({type:'error',request:w.messages[0].request,message:'native evidence refused'});
  assert.match(p.e.bodyStartsError.textContent,/native evidence refused/);assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.urls.size,0);
  p.e.bodyStartsCancel.onclick();assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.4');
  assert.equal(p.e.bodyFitRun.disabled,false);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.e.bodyFitWorkbench.disabled,true);
});

test('body-start editor creates empty starts explicitly and separates one-start preview from fitting',async()=>{
  const p=await photoPage();selectBodyFit(p);const view=await loadBodyStarts(p,{starts:[]});
  assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyFitStartRun.disabled,true);
  p.e.bodyStartsAdd.onclick();assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'');
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').value,'');await p.e.bodyStartsApply.onclick();assert.equal(p.workers.length,1);
  assert.match(p.e.bodyStartsError.textContent,/finite/);p.e.bodyStartsMidpoint.onclick();
  assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.5');assert.equal(bodyStartField(p,'bodyStart-pose-1-0').value,'0');
  await p.e.bodyStartsApply.onclick();let w=p.current(),edits=JSON.parse(w.messages[0].edits);
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify({...view,input:'{"one_start":"native"}',input_sha256:'b'.repeat(64),starts:edits.starts})});
  assert.equal(p.e.bodyFitStartRun.disabled,false);assert.equal(p.e.bodyFitRun.disabled,true);
  const count=p.workers.length;await p.e.bodyFitRun.onclick();assert.equal(p.workers.length,count);
  p.e.bodyStartsCopy.onclick();editBodyStart(p,'bodyStart-shape-0','0.7');await p.e.bodyStartsApply.onclick();
  w=p.current();edits=JSON.parse(w.messages[0].edits);assert.equal(edits.starts.length,2);
  assert.equal(w.messages[0].input,'{"one_start":"native"}');assert.equal(edits.input_sha256,'b'.repeat(64));
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify({...view,input:'{"two_starts":"native"}',input_sha256:'d'.repeat(64),original_input_sha256:'b'.repeat(64),starts:edits.starts})});
  assert.equal(p.e.bodyFitRun.disabled,false);p.e.bodyStartsCopy.onclick();p.e.bodyStartsCopy.onclick();
  assert.equal(p.e.bodyStartsAdd.disabled,true);assert.equal(p.e.bodyStartsCopy.disabled,true);
  p.e.bodyStartsRemove.onclick();assert.equal(p.e.bodyStartsAdd.disabled,false);
  p.e.bodyStartsCancel.onclick();assert.equal(p.e.bodyStartsSelect.children.length,2);assert.equal(p.e.bodyFitRun.disabled,false);
});

test('body-start editor cancellation and source changes ignore old workers and native refusals',async()=>{
  for(const invalidate of [p=>p.e.bodyStartsCancel.onclick(),p=>p.e.bodyStartsReset.onclick(),p=>p.e.bodyFitInput.handlers.change(),
    p=>p.e.bodyFitModel.handlers.click(),p=>p.e.bodyFitInput.handlers.cancel(),p=>p.windowEvents.pagehide()]) {
    for(const late of ['result','error','crash']) {
      const p=await photoPage();selectBodyFit(p);const view=await loadBodyStarts(p);
      editBodyStart(p,'bodyStart-shape-0','0.45');await p.e.bodyStartsApply.onclick();const old=p.current(),request=old.messages[0].request;
      invalidate(p);const message=p.e.bodyStartsStatus.textContent,downloadCount=p.urls.size;
      if(late==='crash')old.onerror({message:'old crash'});
      else await old.emit(late==='error'?{type:'error',request,message:'old refusal'}:
        {type:'result',request,report:JSON.stringify({...view,input:'{"stale":true}',input_sha256:'b'.repeat(64)})});
      assert.equal(old.dead,true);assert.equal(p.e.bodyStartsStatus.textContent,message);assert.equal(p.e.bodyStartsError.textContent,'');
      assert.equal(p.urls.size,downloadCount);assert.equal(p.e.bodyFitResult.hidden,true);
    }
  }
});

test('body-start source read races and inconsistent native replies never replace the checked editor',async()=>{
  for(const which of ['bodyFitInput','bodyFitModel'])for(const rejected of [false,true]) {
    const p=await photoPage();selectBodyFit(p);let finish,fail,entered;
    const reading=new Promise(resolve=>{entered=resolve;});
    p.e[which].files=[{size:2,arrayBuffer:()=>{entered();return new Promise((yes,no)=>{finish=yes;fail=no;});}}];
    const pending=p.e.bodyStartsLoad.onclick();await reading;p.e.bodyStartsCancel.onclick();
    selectBodyFit(p);await loadBodyStarts(p);const message=p.e.bodyStartsStatus.textContent;
    if(rejected)fail(Error('stale read failed'));else finish(new TextEncoder().encode('{}').buffer);
    await pending;assert.equal(p.workers.length,1);assert.equal(p.e.bodyStartsStatus.textContent,message);
    assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.e.bodyStartsEditor.hidden,false);
  }
  for(const override of [{input:'{"wrong":true}'},{model_sha256:'bad'},{frames:[]},{starts:[{shape:[1],poses:[]}]},
    {frames:[{frame_index:0,label:'rounded',identity:{stream:'x',timestamp_us:18446744073709551615}}]}]) {
    const p=await photoPage();selectBodyFit(p);await loadBodyStarts(p,override);
    assert.equal(p.e.bodyStartsEditor.hidden,true);assert.ok(p.e.bodyStartsError.textContent);assert.equal(p.urls.size,0);
  }
  const p=await photoPage();selectBodyFit(p);const view=await loadBodyStarts(p);
  editBodyStart(p,'bodyStart-shape-0','0.45');await p.e.bodyStartsApply.onclick();const w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify({...view,input:'{"changed":true}',input_sha256:'b'.repeat(64),original_input_sha256:'d'.repeat(64)})});
  assert.match(p.e.bodyStartsError.textContent,/source-bound/);assert.equal(p.e.bodyFitRun.disabled,true);
  p.e.bodyStartsCancel.onclick();assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.4');
});

test('body-start editor retains applied and pending values through source chooser cancellation until explicit recovery',async()=>{
  for(const source of ['bodyFitInput','bodyFitModel'])for(const pending of [false,true]) {
    const p=await photoPage(),original=selectBodyFit(p),view=await loadBodyStarts(p);
    editBodyStart(p,'bodyStart-shape-0','0.45');await p.e.bodyStartsApply.onclick();
    const applied=p.current(),request=applied.messages[0],native='{"applied":"exact native text"}';
    const starts=JSON.parse(request.edits).starts;
    await applied.emit({type:'result',request:request.request,report:JSON.stringify({...view,input:native,input_sha256:'b'.repeat(64),starts})});
    assert.equal(p.e.bodyStartsLoad.disabled,true);
    let count=p.workers.length;await p.e.bodyStartsLoad.onclick();assert.equal(p.workers.length,count);
    assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.45');
    if(pending)editBodyStart(p,'bodyStart-shape-0','0.49');
    for(const event of ['click','cancel']) {
      p.e[source].handlers[event]();assert.equal(p.e.bodyStartsEditor.hidden,false);
      assert.equal(bodyStartField(p,'bodyStart-shape-0').value,pending?'0.49':'0.45');
      assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyFitStartRun.disabled,true);assert.equal(p.urls.size,0);
      count=p.workers.length;await p.e.bodyStartsLoad.onclick();assert.equal(p.workers.length,count);
    }
    p.e.bodyStartsCancel.onclick();assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.45');
    assert.equal(await p.urls.get(p.e.bodyStartsDownloads.children[0].href).text(),native);
    await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,native);
    p.e[source].handlers.change();assert.equal(p.e.bodyStartsEditor.hidden,true);assert.equal(p.urls.size,0);
    await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,original);
  }
});

test('body-start input events retire in-flight application workers and reads before newer values can be overwritten',async()=>{
  for(const late of ['result','error','crash']) {
    const p=await photoPage();selectBodyFit(p);const view=await loadBodyStarts(p);
    editBodyStart(p,'bodyStart-shape-0','0.45');await p.e.bodyStartsApply.onclick();
    const old=p.current(),request=old.messages[0].request;
    editBodyStart(p,'bodyStart-shape-0','0.47');const status=p.e.bodyStartsStatus.textContent;
    assert.equal(old.dead,true);
    if(late==='crash')old.onerror({message:'obsolete application crashed'});
    else await old.emit(late==='error'?{type:'error',request,message:'obsolete refusal'}:
      {type:'result',request,report:JSON.stringify({...view,input:'{"obsolete":true}',input_sha256:'b'.repeat(64)})});
    assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.47');assert.equal(p.e.bodyStartsStatus.textContent,status);
    assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.urls.size,0);assert.equal(p.e.bodyFitRun.disabled,true);
    await p.e.bodyStartsApply.onclick();const current=p.current(),edits=JSON.parse(current.messages[0].edits);
    assert.equal(edits.starts[0].shape[0],0.47);assert.equal(edits.input_sha256,view.original_input_sha256);
    assert.equal(edits.model_sha256,view.model_sha256);
  }
  for(const rejected of [false,true]) {
    const p=await photoPage();selectBodyFit(p);await loadBodyStarts(p);let resolve,reject,entered;
    const reading=new Promise(done=>{entered=done;});
    p.e.bodyFitModel.files[0].arrayBuffer=()=>{entered();return new Promise((yes,no)=>{resolve=yes;reject=no;});};
    editBodyStart(p,'bodyStart-shape-0','0.45');const pending=p.e.bodyStartsApply.onclick();await reading;
    editBodyStart(p,'bodyStart-shape-0','0.48');const status=p.e.bodyStartsStatus.textContent;
    if(rejected)reject(Error('obsolete model read'));else resolve(new ArrayBuffer(4));
    await pending;assert.equal(p.workers.length,1);assert.equal(bodyStartField(p,'bodyStart-shape-0').value,'0.48');
    assert.equal(p.e.bodyStartsStatus.textContent,status);assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.urls.size,0);
  }
});

function bodyPointsReport(overrides={}) {
  const image_review=' {"schema":"ftx-body-observation-frame-review/1","status":"OBSERVATION_REVIEW","body_fitted":false,"frame":{"stream":"synthetic","timestamp_us":18446744073709551615},"image_size_px":[640,480],"rotation_cw_deg":90,"source_image":{"image_name":"original.png"}}\r\n';
  return {schema:'ftx-body-observations-review/1',status:'OBSERVATION_REVIEW',body_fitted:false,input:'{}',input_sha256:'a'.repeat(64),original_input_sha256:'a'.repeat(64),model_sha256:'c'.repeat(64),start_count:2,
    targets:[{name:'p0 <λ>',definition:{kind:'vertex',index:0}},{name:'p1',definition:{kind:'vertex',index:1}}],
    frames:[{frame_index:0,label:'synthetic @ 18446744073709551615 us',image_size_px:[640,480],rotation_cw_deg:90,image_name:'original.png',image_review,
      silhouette:null,silhouette_editable:true,silhouette_reason:'Rectified manual silhouettes may be authored.',
      keypoints:[{name:'p0 <λ>',pixel_px:[10,20],sigma_px:1,partition:'held_out'}]},
      {frame_index:1,label:'second @ 9007199254740993 us',image_size_px:[640,480],rotation_cw_deg:0,image_name:null,image_review:null,keypoints:[],
        silhouette:null,silhouette_editable:true,silhouette_reason:'Rectified manual silhouettes may be authored.'}],...overrides};
}
async function loadBodyPoints(p,overrides={}) {
  await p.e.bodyPointsLoad.onclick();const w=p.current(),message=w.messages[0];
  assert.equal(message.op,'body-fit-observations');assert.equal(message.edits,'');
  const view=bodyPointsReport({input:message.input,...overrides});
  await w.emit({type:'result',request:message.request,report:JSON.stringify(view)});return view;
}
function chooseBodyPoint(p,name,frame=0) {
  p.e.bodyPointsFrame.value=String(frame);p.e.bodyPointsFrame.handlers.change();
  p.e.bodyPointsTarget.value=name;p.e.bodyPointsTarget.handlers.change();
}
function pointField(p,id,value) {p.e[id].value=value;p.e[id].handlers[id==='bodyPointsPartition'?'change':'input']();}
async function applyBodyPoints(p,view,input,digest) {
  await p.e.bodyPointsApply.onclick();const w=p.current(),message=w.messages[0],edits=JSON.parse(message.edits);
  const result={...view,input,input_sha256:digest,original_input_sha256:edits.input_sha256,
    frames:view.frames.map(frame=>{
      const edit=edits.frames.find(f=>f.frame_index===frame.frame_index);
      return {...frame,keypoints:edit.keypoints,silhouette:edit.silhouette_edit?.action==='replace'?edit.silhouette_edit.silhouette:
        edit.silhouette_edit?.action==='remove'?null:frame.silhouette};
    })};
  await w.emit({type:'result',request:message.request,report:JSON.stringify(result)});
  assert.equal(p.e.bodyPointsError.textContent,'');return {result,message,edits};
}
const observationImageResult=request=>({type:'result',request,preview:new Uint8Array([8,5,3]),
  report:JSON.stringify({schema:'ftx-body-frame-image/1',review_kind:'OBSERVATION_REVIEW',orientation:'already_applied_stored_pixels'})});
function silhouetteField(p,id,value) {
  if(id==='bodySilhouetteBackground')p.e[id].checked=value;else p.e[id].value=value;
  p.e[id].handlers[['bodySilhouetteAxis','bodySilhouettePartition','bodySilhouetteBackground'].includes(id)?'change':'input']();
}
function addSilhouette(p,overrides={}) {
  p.e.bodySilhouetteAdd.onclick();
  for(const [id,value] of Object.entries({bodySilhouetteAxis:'horizontal',bodySilhouetteAt:'100.25',bodySilhouetteSigma:'1.5',
    bodySilhouettePartition:'held_out',bodySilhouetteIntervals:'30.5, 90.75\n120, 200',bodySilhouetteEvidence:'Synthetic rectified outline; no clothing or occlusion.',...overrides})) silhouetteField(p,id,value);
}

function selectBodyMask(p,overrides={}) {
  p.e.bodyMaskFile.files=[file('binary PNG bytes','body-mask.png')];p.e.bodyMaskFile.handlers.change();
  for(const [id,value] of Object.entries({bodyMaskFitRows:'200',bodyMaskCheckRows:'100',bodyMaskFitColumns:'',
    bodyMaskCheckColumns:'300',bodyMaskSigma:'1.5',bodyMaskEvidence:'Reviewed synthetic segmentation; no clothing or occlusion.',...overrides})) {
    p.e[id].value=value;p.e[id].handlers.input();
  }
}
function maskImportResult(view,message) {
  const request=JSON.parse(message.selection),encoded='d'.repeat(64),decoded='e'.repeat(64),frame=view.frames[request.frame_index];
  const result={...view,input:' {"native":"sampled mask","timestamp_us":18446744073709551615}\r\n',
    input_sha256:'b'.repeat(64),original_input_sha256:request.input_sha256,
    frames:view.frames.map((frame,index)=>index!==request.frame_index?frame:{...frame,silhouette_editable:false,silhouette_reason:'Imported mask samples are source-bound and read-only.',
      silhouette:{evidence:request.evidence+'; encoded_mask_sha256:'+encoded+'; decoded_mask_sha256:'+decoded,
        lines:request.samples.map(s=>({axis:s.axis,at_px:s.index,sigma_px:s.sigma_px,partition:s.partition,intervals_px:[[20.5,90.5]]}))}}),
    mask_import:{schema:'ftx-body-mask-import/1',frame_index:request.frame_index,source_input_sha256:request.input_sha256,
      input_sha256:'b'.repeat(64),model_sha256:request.model_sha256,mask_name:request.mask_name,evidence:request.evidence,
      samples:request.samples.map(s=>({axis:s.axis,index:s.index,partition:s.partition,sigma_px:s.sigma_px})),
      image_size_px:frame.image_size_px,rotation_cw_deg:frame.rotation_cw_deg,encoded_mask_sha256:encoded,decoded_mask_sha256:decoded}};
  return result;
}

test('body-mask worker forwards exact mask bytes and refuses missing engines and transport limits',async()=>{
  const request={request:68,op:'body-fit-mask',model:new Uint8Array([1,5]).buffer,mask:new Uint8Array([8,4,2]).buffer,
    input:' {"timestamp_us":18446744073709551615}\r\n',selection:' {"samples":[]}\n'};
  const w=await photoWorker(),result=await w.send(request);
  assert.equal(result.type,'result');assert.equal(result.report,' {"imported":"native mask result"}\r\n');
  assert.deepEqual(w.calls,[{kind:'body-mask',model:[1,5],input:request.input,mask:[8,4,2],selection:request.selection}]);
  const missing=await photoWorker({bodyMask:null});
  assert.match((await missing.send(request)).message,/missing binary body-mask import/);
  const refused=await photoWorker({bodyMask:()=>{throw Error('mask pixels are not binary');}});
  assert.match((await refused.send(request)).message,/not binary/);
  for(const bad of [{selection:null},{selection:' '.repeat(64*1024+1)},{input:null},{model:new ArrayBuffer(0)},{mask:new ArrayBuffer(0)}]) {
    const current=await photoWorker();assert.equal((await current.send({...request,...bad})).type,'error');assert.equal(current.calls.length,0);
  }
});

test('body-mask controls preserve declared samples and hand source-bound read-only observations to fitting',async()=>{
  const p=await photoPage(),source=selectBodyFit(p),view=await loadBodyPoints(p);selectBodyMask(p);
  await p.e.bodyMaskImport.onclick();const w=p.current(),message=w.messages[0],request=JSON.parse(message.selection);
  assert.equal(message.op,'body-fit-mask');assert.equal(message.input,source);
  assert.equal(request.input_sha256,view.input_sha256);assert.equal(request.model_sha256,view.model_sha256);
  assert.equal(request.mask_name,'body-mask.png');assert.equal(request.frame_index,0);
  assert.deepEqual(request.samples,[{axis:'horizontal',index:200,sigma_px:1.5,partition:'fit'},
    {axis:'horizontal',index:100,sigma_px:1.5,partition:'held_out'},{axis:'vertical',index:300,sigma_px:1.5,partition:'held_out'}]);
  assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyPointsDownloads.children.length,0);
  const result=maskImportResult(view,message),text=JSON.stringify(result);
  await w.emit({type:'result',request:message.request,report:text});
  assert.equal(p.e.bodyPointsError.textContent,'');assert.match(p.e.bodyPointsStatus.textContent,/Imported 3/);
  assert.equal(p.e.bodySilhouetteAdd.disabled,true);assert.equal(p.e.bodySilhouetteClear.disabled,true);
  assert.equal(p.e.bodyMaskImport.disabled,true);assert.equal(p.e.bodyMaskFile.disabled,true);
  assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),result.input);
  assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[1].href).text(),text);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,result.input);p.e.bodyFitCancel.onclick();
  chooseBodyPoint(p,'p1',1);
  assert.equal(p.e.bodyMaskFile.disabled,false);assert.equal(p.e.bodyMaskFile.files.length,0);assert.equal(p.e.bodyMaskFitRows.value,'');
});

test('silhouette-only mask authoring reaches fitting without anatomical targets',async()=>{
  const p=await photoPage(),draft=bodyPointsReport({targets:[],start_count:0});
  draft.frames=draft.frames.map(frame=>({...frame,keypoints:[]}));
  const identities=bodyStartsReport().frames.map(frame=>frame.identity);
  const snapshot=(frames,starts=[])=>' \r\n'+JSON.stringify({
    schema:'ftx-anny-body-fit-input/1',model:{model_sha256:draft.model_sha256,keypoints:{}},
    fit:{frames:frames.map((frame,index)=>({frame:identities[index],image_size_px:frame.image_size_px,
      rotation_cw_deg:frame.rotation_cw_deg,keypoints:[],silhouette:frame.silhouette})),
      starts:starts.map(start=>({shape:start.shape,poses:start.poses.map(pose=>({
        frame:identities[pose.frame_index],values:pose.values}))}))},
  }).replace(/"timestamp_us":"(\d+)"/g,'"timestamp_us":$1')+'\r\n';
  const original=selectBodyFit(p,snapshot(draft.frames)),snapshots=[original];
  let view=await loadBodyPoints(p,{...draft,input:original});
  assert.equal(p.e.bodyPointsError.textContent,'');assert.equal(p.e.bodyPointsEditor.hidden,false);
  assert.equal(p.e.bodyPointsTarget.children.length,1);assert.equal(p.e.bodyPointsX.disabled,true);
  assert.equal(p.e.bodyFitRun.disabled,true);
  for(const index of [0,1]) {
    chooseBodyPoint(p,'',index);selectBodyMask(p);assert.equal(p.e.bodyMaskImport.disabled,false);
    await p.e.bodyMaskImport.onclick();const worker=p.current(),message=worker.messages[0];
    assert.equal(message.op,'body-fit-mask');assert.equal(message.input,snapshots.at(-1));
    const selection=JSON.parse(message.selection);
    assert.equal(selection.frame_index,index);assert.equal(selection.input_sha256,view.input_sha256);
    const imported=maskImportResult(view,message),digest=(index===0?'b':'d').repeat(64);
    imported.input=snapshot(imported.frames);imported.input_sha256=digest;imported.mask_import.input_sha256=digest;
    await worker.emit({type:'result',request:message.request,report:JSON.stringify(imported)});
    assert.equal(p.e.bodyPointsError.textContent,'');assert.equal(p.e.bodyFitRun.disabled,true);
    assert.equal(p.e.bodySilhouetteAdd.disabled,true);
    assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),imported.input);
    snapshots.push(imported.input);view=imported;
  }
  assert.ok(view.frames.every(frame=>frame.silhouette.lines.some(line=>line.partition==='fit')));
  const starts=await loadBodyStarts(p,{pose:[],starts:[],
    input_sha256:view.input_sha256,original_input_sha256:view.input_sha256});
  assert.equal(p.current().messages[0].input,view.input);assert.equal(p.e.bodyStartsError.textContent,'');
  p.e.bodyStartsAdd.onclick();p.e.bodyStartsMidpoint.onclick();
  p.e.bodyStartsCopy.onclick();editBodyStart(p,'bodyStart-shape-0','0.7');
  await p.e.bodyStartsApply.onclick();const applied=p.current(),message=applied.messages[0],edits=JSON.parse(message.edits);
  assert.equal(message.input,view.input);assert.equal(edits.input_sha256,view.input_sha256);
  assert.deepEqual(edits.starts.map(start=>start.shape),[[0.5],[0.7]]);
  for(const start of edits.starts)assert.deepEqual(start.poses,[{frame_index:0,values:[]},{frame_index:1,values:[]}]);
  const input=snapshot(view.frames,edits.starts);snapshots.push(input);
  await applied.emit({type:'result',request:message.request,report:JSON.stringify({...starts,input,
    input_sha256:'f'.repeat(64),original_input_sha256:view.input_sha256,starts:edits.starts})});
  assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(p.e.bodyFitRun.disabled,false);
  assert.equal(await p.urls.get(p.e.bodyStartsDownloads.children[0].href).text(),input);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,input);
  assert.deepEqual(p.workers.flatMap(worker=>worker.messages.map(message=>message.op)),
    ['body-fit-observations','body-fit-mask','body-fit-mask','body-fit-starts','body-fit-starts','fit-body']);
  for(const source of snapshots) {
    const prepared=JSON.parse(source);
    assert.deepEqual(prepared.model.keypoints,{});
    assert.ok(prepared.fit.frames.every(frame=>frame.keypoints.length===0));
    for(const identity of identities)assert.ok(source.includes('"timestamp_us":'+identity.timestamp_us));
  }
  assert.equal(await new Blob([await p.e.bodyFitInput.files[0].arrayBuffer()]).text(),original);
  p.e.bodyFitCancel.onclick();
});

test('body-mask controls refuse ambiguous slices and cannot overwrite pending or existing silhouettes',async()=>{
  for(const [id,value,pattern] of [
    ['bodyMaskFitRows','200, 200',/distinct/],['bodyMaskFitRows','100',/both FIT and CHECK/],
    ['bodyMaskFitRows','200.5',/integers/],['bodyMaskFitRows','480',/outside/],
    ['bodyMaskSigma','',/sigma/],['bodyMaskSigma','0',/sigma/],
    ['bodyMaskEvidence','',/evidence/],['bodyMaskEvidence','encoded_mask_sha256:invented',/source-hash/]]) {
    const p=await photoPage();selectBodyFit(p);await loadBodyPoints(p);selectBodyMask(p,{[id]:value});
    const count=p.workers.length;await p.e.bodyMaskImport.onclick();assert.equal(p.workers.length,count);
    assert.match(p.e.bodyPointsError.textContent,pattern);
  }
  const p=await photoPage();selectBodyFit(p);await loadBodyPoints(p);selectBodyMask(p);addSilhouette(p);
  const count=p.workers.length;assert.equal(p.e.bodyMaskImport.disabled,true);await p.e.bodyMaskImport.onclick();assert.equal(p.workers.length,count);
  p.e.bodyPointsCancel.onclick();assert.equal(p.e.bodyMaskImport.disabled,false);
});

test('body-mask source changes and cancellation cannot publish stale imports',async()=>{
  for(const change of ['edit','cancel','source']) {
    const p=await photoPage();selectBodyFit(p);const view=await loadBodyPoints(p);selectBodyMask(p);
    await p.e.bodyMaskImport.onclick();const w=p.current(),message=w.messages[0],result=maskImportResult(view,message);
    if(change==='edit') {p.e.bodyMaskSigma.value='2';p.e.bodyMaskSigma.handlers.input();}
    else if(change==='cancel')p.e.bodyPointsCancel.onclick();
    else p.e.bodyFitModel.handlers.change();
    assert.equal(w.dead,true);
    await w.emit({type:'result',request:message.request,report:JSON.stringify(result)});
    assert.doesNotMatch(p.e.bodyPointsStatus.textContent,/Imported 3/);
    if(change==='source')assert.equal(p.e.bodyPointsEditor.hidden,true);
    else {
      assert.equal(p.e.bodySilhouetteLine.children.length,0);
      assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),view.input);
    }
  }
});

test('body-mask replies cannot change roles, other frames or image bindings',async()=>{
  for(const mutate of [
    result=>{result.frames[0].silhouette.lines[0].partition='held_out';},
    result=>{result.mask_import.encoded_mask_sha256='invalid';},
    result=>{result.frames[1].keypoints=[{name:'p1',pixel_px:[20,30],sigma_px:1,partition:'fit'}];},
    result=>{result.frames[0].image_review='different image';},
  ]) {
    const p=await photoPage();selectBodyFit(p);const view=await loadBodyPoints(p);selectBodyMask(p);
    await p.e.bodyMaskImport.onclick();const w=p.current(),message=w.messages[0],result=maskImportResult(view,message);mutate(result);
    await w.emit({type:'result',request:message.request,report:JSON.stringify(result)});
    assert.notEqual(p.e.bodyPointsError.textContent,'');assert.equal(p.e.bodySilhouetteLine.children.length,0);
    assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),view.input);
  }
});

test('body-silhouette authoring composes source-bound frame drafts with landmarks and hands the exact native input to fitting',async()=>{
  const p=await photoPage(),original=selectBodyFit(p),view=await loadBodyPoints(p);addSilhouette(p);
  assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyPointsDownloads.children.length,0);
  chooseBodyPoint(p,'p1',1);addSilhouette(p,{bodySilhouetteAxis:'vertical',bodySilhouetteAt:'50',bodySilhouettePartition:'fit',bodySilhouetteIntervals:'10, 150'});
  chooseBodyPoint(p,'p0 <λ>');assert.equal(p.e.bodySilhouetteAt.value,'100.25');pointField(p,'bodyPointsX','12.25');
  const input=' {"native":"landmarks and silhouettes","timestamp_us":18446744073709551615}\r\n';
  const applied=await applyBodyPoints(p,view,input,'b'.repeat(64));
  assert.equal(applied.message.input,original);assert.equal(applied.edits.input_sha256,view.input_sha256);
  assert.equal(applied.edits.model_sha256,view.model_sha256);
  assert.deepEqual(applied.edits.frames[0].silhouette_edit,{action:'replace',silhouette:{evidence:'Synthetic rectified outline; no clothing or occlusion.',
    lines:[{axis:'horizontal',at_px:100.25,intervals_px:[[30.5,90.75],[120,200]],sigma_px:1.5,partition:'held_out'}]}});
  assert.equal(applied.edits.frames[1].silhouette_edit.silhouette.lines[0].axis,'vertical');
  assert.deepEqual(applied.edits.frames[0].keypoints[0].pixel_px,[12.25,20]);
  assert.equal(p.e.bodySilhouetteSigma.disabled,true);assert.equal(p.e.bodySilhouettePartition.disabled,true);
  assert.equal(p.e.bodySilhouetteAxis.disabled,true);assert.equal(p.e.bodySilhouetteAt.disabled,true);
  assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),input);
  await p.e.bodyFitStartRun.onclick();assert.equal(p.current().messages[0].input,input);
  pointField(p,'bodyPointsY','20.125');const second=await applyBodyPoints(p,applied.result,'{"native":"point correction"}','d'.repeat(64));
  assert.equal(Object.hasOwn(second.edits.frames[0],'silhouette_edit'),false,'point-only edits preserve the original silhouette field');
  assert.equal(Object.hasOwn(second.edits.frames[1],'silhouette_edit'),false);
  p.e.bodySilhouetteClear.onclick();assert.equal(p.e.bodyFitRun.disabled,true);
  p.e.bodyPointsCancel.onclick();assert.equal(p.e.bodySilhouetteAt.value,'100.25');
  p.e.bodySilhouetteClear.onclick();const removed=await applyBodyPoints(p,second.result,'{"native":"silhouette removed"}','e'.repeat(64));
  assert.deepEqual(removed.edits.frames[0].silhouette_edit,{action:'remove'});
  assert.equal(removed.result.frames[1].silhouette.lines.length,1);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,'{"native":"silhouette removed"}');
});

test('body-silhouette authoring rejects missing evidence, duplicate slices, unsafe intervals and incomplete backgrounds before dispatch',async()=>{
  for(const [field,value,pattern] of [
    ['bodySilhouetteEvidence','',/evidence/],['bodySilhouetteEvidence','decoded_mask_sha256: invented',/source marker/],
    ['bodySilhouetteSigma','0',/silhouette sigma/],['bodySilhouettePartition','',/FIT or CHECK/],
    ['bodySilhouetteAt','480',/fixed coordinate/],['bodySilhouetteIntervals','30, 90\n90, 120',/disjoint/],
    ['bodySilhouetteIntervals','90, 30',/strictly before/],['bodySilhouetteIntervals','-1, 30',/endpoint/],
    ['bodySilhouetteIntervals','30, 90, 120',/pair per/],['bodySilhouetteBackground',true,/foreground on at least one/]]) {
    const p=await photoPage();selectBodyFit(p);await loadBodyPoints(p);addSilhouette(p);silhouetteField(p,field,value);
    const count=p.workers.length;await p.e.bodyPointsApply.onclick();assert.equal(p.workers.length,count);
    assert.match(p.e.bodyPointsError.textContent,pattern);assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.urls.size,0);
  }
  const p=await photoPage();selectBodyFit(p);const view=await loadBodyPoints(p);addSilhouette(p);addSilhouette(p);
  await p.e.bodyPointsApply.onclick();assert.match(p.e.bodyPointsError.textContent,/distinct/);
  silhouetteField(p,'bodySilhouetteAt','200');silhouetteField(p,'bodySilhouetteBackground',true);
  const applied=await applyBodyPoints(p,view,'{"native":"foreground and background"}','b'.repeat(64));
  assert.deepEqual(applied.edits.frames[0].silhouette_edit.silhouette.lines[1].intervals_px,[]);
  p.e.bodySilhouetteLine.value='0';p.e.bodySilhouetteLine.handlers.change();p.e.bodySilhouetteRemove.onclick();
  await p.e.bodyPointsApply.onclick();assert.match(p.e.bodyPointsError.textContent,/foreground on at least one/);
  p.e.bodyPointsCancel.onclick();assert.equal(p.e.bodySilhouetteLine.children.length,2);
});

test('body-silhouette imported masks and invalid cameras remain read-only while keypoint-only edits preserve them',async()=>{
  for(const masked of [false,true]) {
    const p=await photoPage();selectBodyFit(p);const initial=bodyPointsReport();
    Object.assign(initial.frames[0],{silhouette_editable:false,silhouette_reason:masked?'Imported source mask remains read-only.':'The camera has no certified lens domain.'});
    if(masked)initial.frames[0].silhouette={evidence:'decoded_mask_sha256: '+'f'.repeat(64),
      lines:[{axis:'vertical',at_px:40,intervals_px:[[20,150]],sigma_px:2,partition:'fit'}]};
    const view=await loadBodyPoints(p,{frames:initial.frames});assert.equal(p.e.bodyPointsError.textContent,'');
    assert.equal(p.e.bodySilhouetteAdd.disabled,true);assert.equal(p.e.bodySilhouetteClear.disabled,true);
    p.e.bodySilhouetteAdd.onclick();p.e.bodySilhouetteClear.onclick();assert.equal(p.e.bodyPointsApply.disabled,true);
    chooseBodyPoint(p,'p0 <λ>');pointField(p,'bodyPointsX','15');
    const applied=await applyBodyPoints(p,view,'{"native":"keypoints only"}','b'.repeat(64));
    assert.equal(Object.hasOwn(applied.edits.frames[0],'silhouette_edit'),false);
    assert.deepEqual(applied.result.frames[0].silhouette,initial.frames[0].silhouette);
  }
});

test('body-silhouette Brown observations retain original calibrated pixels through editing and fitting',async()=>{
  const p=await photoPage();
  const original=' {"timestamp_us":18446744073709551615,"camera":{"distortion":{"radial":[1.2,0.2,0.03],"tangential":[0.004,-0.003],"max_radius":1.5}}}\r\n';
  selectBodyFit(p,original);
  const initial=bodyPointsReport();
  initial.frames[0].silhouette_reason='Manual sampled contours use the original oriented pixels and their calibrated lens.';
  const view=await loadBodyPoints(p,{frames:initial.frames});
  assert.equal(p.e.bodySilhouetteAdd.disabled,false);
  addSilhouette(p,{bodySilhouetteAt:'100.125',bodySilhouetteIntervals:'30.125, 90.875',
    bodySilhouetteEvidence:'Original Brown-calibrated pixels; synthetic outline, no rectification.'});
  const native=' {"timestamp_us":18446744073709551615,"checked":"Brown silhouette","radial":[1.2,0.2,0.03]}\r\n';
  const applied=await applyBodyPoints(p,view,native,'b'.repeat(64));
  assert.equal(applied.message.input,original);
  assert.deepEqual(applied.edits.frames[0].silhouette_edit.silhouette.lines,[{
    axis:'horizontal',at_px:100.125,intervals_px:[[30.125,90.875]],sigma_px:1.5,partition:'held_out'}]);
  assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),native);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,native);
});

test('body-silhouette photo picking uses verified stored pixels and explicitly owns canvas clicks',async()=>{
  const p=await photoPage({decode:async()=>({width:640,height:480,close(){}})});selectBodyFit(p);const view=await loadBodyPoints(p);
  chooseBodyPoint(p,'p0 <λ>');addSilhouette(p,{bodySilhouetteIntervals:''});
  p.e.bodySilhouettePick.onclick();assert.equal(p.e.bodySilhouettePickCancel.disabled,true,'unverified pixels cannot be picked');
  p.e.bodyPointsImage.files=[file('original pixels','original.png')];await p.e.bodyPointsImageRun.onclick();let w=p.current();
  await w.emit(observationImageResult(w.messages[0].request));
  p.e.bodyPointsCanvas.getBoundingClientRect=()=>({left:10,top:20,width:320,height:240});
  const click=(x,y)=>p.e.bodyPointsCanvas.handlers.click({clientX:10+(x+.5)/2,clientY:20+(y+.5)/2});
  p.e.bodySilhouettePick.onclick();click(30.25,130);
  const count=p.workers.length;await p.e.bodyPointsApply.onclick();assert.equal(p.workers.length,count);assert.match(p.e.bodyPointsError.textContent,/Finish or cancel/);
  click(20,130);assert.match(p.e.bodyPointsError.textContent,/never reordered or clamped/);
  click(90.75,130);assert.equal(p.e.bodySilhouetteIntervals.value,'30.25, 90.75');
  assert.equal(p.e.bodyPointsX.value,'10','slice clicks do not move the selected anatomical target');
  assert.equal(p.e.bodySilhouetteAt.value,'100.25','transverse clicks never move the authored scanline');
  const applied=await applyBodyPoints(p,view,'{"native":"picked intervals"}','b'.repeat(64));
  assert.deepEqual(applied.edits.frames[0].silhouette_edit.silhouette.lines[0].intervals_px,[[30.25,90.75]]);
  p.e.bodySilhouettePick.onclick();click(100,10);p.e.bodySilhouettePickCancel.onclick();
  assert.equal(p.e.bodySilhouetteIntervals.value,'30.25, 90.75');
  p.e.bodyPointsCancel.onclick();assert.equal(p.e.bodyFitRun.disabled,false);
});

test('body-silhouette newer drafts cancel stale worker results and reject changed or ignored silhouette replies',async()=>{
  const p=await photoPage();selectBodyFit(p);const view=await loadBodyPoints(p);addSilhouette(p);
  await p.e.bodyPointsApply.onclick();let old=p.current();const staleRequest=old.messages[0].request;
  silhouetteField(p,'bodySilhouetteIntervals','40, 100');assert.equal(old.dead,true);
  await old.emit({type:'result',request:staleRequest,report:JSON.stringify({...view,input:'{"stale":true}',input_sha256:'b'.repeat(64)})});
  assert.equal(p.e.bodySilhouetteIntervals.value,'40, 100');assert.equal(p.e.bodyPointsError.textContent,'');assert.equal(p.urls.size,0);
  await p.e.bodyPointsApply.onclick();old=p.current();
  await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify({...view,input:'{"ignored":true}',input_sha256:'b'.repeat(64)})});
  assert.match(p.e.bodyPointsError.textContent,/requested silhouette/);assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.urls.size,0);
  p.e.bodyPointsCancel.onclick();assert.equal(p.e.bodySilhouetteLine.children.length,0);assert.equal(p.e.bodyFitRun.disabled,false);
  addSilhouette(p);p.e.bodyFitModel.handlers.change();assert.equal(p.e.bodyPointsEditor.hidden,true);assert.equal(p.urls.size,0);
});

test('body-silhouette remove and re-add retains original roles at the same location, including coordinate zero',async()=>{
  const p=await photoPage();selectBodyFit(p);const initial=bodyPointsReport();
  initial.frames[0].silhouette={evidence:'Synthetic reviewed original silhouette.',
    lines:[{axis:'horizontal',at_px:0,intervals_px:[[20,100]],sigma_px:3,partition:'held_out'}]};
  const view=await loadBodyPoints(p,{frames:initial.frames});p.e.bodySilhouetteClear.onclick();p.e.bodySilhouetteAdd.onclick();
  silhouetteField(p,'bodySilhouetteAxis','horizontal');assert.equal(p.e.bodySilhouetteAt.disabled,false,'a blank coordinate is not silently treated as zero');
  silhouetteField(p,'bodySilhouetteAt','0');assert.equal(p.e.bodySilhouetteAt.disabled,true);
  assert.equal(p.e.bodySilhouetteSigma.value,'3');assert.equal(p.e.bodySilhouettePartition.value,'held_out');
  silhouetteField(p,'bodySilhouetteSigma','9');silhouetteField(p,'bodySilhouettePartition','fit');
  silhouetteField(p,'bodySilhouetteIntervals','25, 105');silhouetteField(p,'bodySilhouetteEvidence','Explicitly reviewed interval correction.');
  const applied=await applyBodyPoints(p,view,'{"native":"same sampled location"}','b'.repeat(64));
  const line=applied.edits.frames[0].silhouette_edit.silhouette.lines[0];
  assert.equal(line.at_px,0);assert.equal(line.partition,'held_out');assert.equal(line.sigma_px,3);
});

test('body-silhouette changing frames cancels partial image picks without writing to either frame',async()=>{
  const p=await photoPage({decode:async()=>({width:640,height:480,close(){}})});selectBodyFit(p);await loadBodyPoints(p);
  addSilhouette(p,{bodySilhouetteIntervals:''});p.e.bodyPointsImage.files=[file('original pixels','original.png')];await p.e.bodyPointsImageRun.onclick();
  const worker=p.current();await worker.emit(observationImageResult(worker.messages[0].request));
  p.e.bodyPointsCanvas.getBoundingClientRect=()=>({left:0,top:0,width:640,height:480});
  p.e.bodySilhouettePick.onclick();p.e.bodyPointsCanvas.handlers.click({clientX:30.5,clientY:100.75});
  assert.equal(p.e.bodySilhouettePickCancel.disabled,false);chooseBodyPoint(p,'p1',1);
  assert.equal(p.e.bodySilhouettePickCancel.disabled,true);assert.equal(p.e.bodyPointsCanvas.hidden,true);
  p.e.bodyPointsCanvas.handlers.click({clientX:90.5,clientY:100.75});assert.equal(p.e.bodyPointsX.value,'');
  chooseBodyPoint(p,'p0 <λ>');assert.equal(p.e.bodySilhouetteIntervals.value,'');assert.equal(p.e.bodyPointsX.value,'10');
});

test('body-observation worker delegates exact bound drafts and transport refusals to the native authority',async()=>{
  const source={request:93,op:'body-fit-observations',model:new Uint8Array([1,5]).buffer,input:' {"timestamp_us":18446744073709551615}\r\n',edits:' {"frames":[]}\n'};
  const worker=await photoWorker(),result=await worker.send(source);
  assert.equal(result.type,'result');assert.deepEqual(worker.calls,[{kind:'body-observations',model:[1,5],input:source.input,edits:source.edits}]);
  assert.equal(worker.instances.length,0);assert.equal(JSON.parse(result.report).input,source.input);
  const refused=await photoWorker({bodyObservations:()=>{throw Error('fixed CHECK role refused');}});
  assert.match((await refused.send(source)).message,/fixed CHECK role/);
  for(const bad of [{edits:' '.repeat(256*1024+1)},{edits:null},{input:null},{model:new ArrayBuffer(0)}]) {
    const w=await photoWorker();assert.equal((await w.send({...source,...bad})).type,'error');assert.equal(w.calls.length,0);
  }
});

test('body-observation drafts compose both edit directions and send the current exact snapshot to preview fitting and downloads',async()=>{
  const p=await photoPage(),original=selectBodyFit(p);await p.e.bodyFitRun.onclick();let live=p.current();
  await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(bodyFitReport())});
  const view=await loadBodyPoints(p);assert.equal(p.e.bodyFitResult.hidden,false,'opening observations does not change the fit');
  p.e.bodyFitWorkbench.onclick();const popup=p.popups[0];chooseBodyPoint(p,'p0 <λ>');
  assert.equal(p.e.bodyPointsSigma.disabled,true);assert.equal(p.e.bodyPointsPartition.disabled,true);
  pointField(p,'bodyPointsX','100.25');assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.e.bodyFitRun.disabled,true);
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-body-fit-sources-ready',token:new URL(popup.url).searchParams.get('bodyFitImport')}});
  assert.equal(popup.messages[0].data.type,'ftx-body-fit-sources-cancelled');
  chooseBodyPoint(p,'p1',1);assert.equal(p.e.bodyPointsSigma.disabled,false);
  pointField(p,'bodyPointsX','30.5');pointField(p,'bodyPointsY','40.75');pointField(p,'bodyPointsSigma','2');pointField(p,'bodyPointsPartition','fit');
  chooseBodyPoint(p,'p0 <λ>');assert.equal(p.e.bodyPointsX.value,'100.25');
  const first=' {"native":"points","timestamp_us":18446744073709551615}\r\n';
  const points=await applyBodyPoints(p,view,first,'b'.repeat(64));
  assert.equal(points.message.input,original);assert.equal(points.edits.input_sha256,'a'.repeat(64));
  assert.deepEqual(points.edits.frames[0].keypoints[0],{name:'p0 <λ>',pixel_px:[100.25,20],sigma_px:1,partition:'held_out'});
  assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),first);
  const starts=await loadBodyStarts(p,{input_sha256:'b'.repeat(64),original_input_sha256:'b'.repeat(64)});
  assert.equal(p.current().messages[0].input,first);assert.equal(p.e.bodyPointsEditor.hidden,true);
  editBodyStart(p,'bodyStart-shape-0','0.48');await p.e.bodyStartsApply.onclick();live=p.current();
  const startEdits=JSON.parse(live.messages[0].edits),second=' {"native":"points and starts","timestamp_us":18446744073709551615}\r\n';
  assert.equal(startEdits.input_sha256,'b'.repeat(64));assert.equal(live.messages[0].input,first);
  await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify({...starts,input:second,input_sha256:'d'.repeat(64),original_input_sha256:'b'.repeat(64),starts:startEdits.starts})});
  const resumed=await loadBodyPoints(p,{...points.result,input:second,input_sha256:'d'.repeat(64),original_input_sha256:'d'.repeat(64)});
  assert.equal(p.current().messages[0].input,second);assert.equal(p.e.bodyStartsEditor.hidden,true);
  chooseBodyPoint(p,'p1',1);assert.equal(p.e.bodyPointsY.value,'40.75');assert.equal(p.e.bodyPointsPartition.disabled,true);
  pointField(p,'bodyPointsY','35.75');const final=' {"native":"both edits retained","timestamp_us":18446744073709551615}\r\n';
  const applied=await applyBodyPoints(p,resumed,final,'e'.repeat(64));
  assert.equal(applied.message.input,second);assert.equal(applied.edits.input_sha256,'d'.repeat(64));
  await p.e.bodyFitStartRun.onclick();assert.equal(p.current().messages[0].input,final);
  await p.e.bodyFitRun.onclick();live=p.current();assert.equal(live.messages[0].input,final);
  await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(bodyFitReport())});
  assert.equal(await p.urls.get(p.e.bodyFitDownloads.children.find(a=>a.download==='body-fit-input.json').href).text(),final);
  assert.equal(await new Blob([await p.e.bodyFitInput.files[0].arrayBuffer()]).text(),original);
  p.e.bodyPointsReset.onclick();assert.equal(p.e.bodyPointsEditor.hidden,true);assert.equal(p.urls.size,0);
  await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,original);
});

test('body-observation clicks require verified pixels and preserve CSS-scaled stored coordinates with recorded rotation',async()=>{
  const options=[],closed=[];const p=await photoPage({decode:async(_blob,opts)=>{options.push(opts);return {width:640,height:480,close(){closed.push(true);}};}});
  selectBodyFit(p);const view=await loadBodyPoints(p);chooseBodyPoint(p,'p0 <λ>');
  p.e.bodyPointsCanvas.getBoundingClientRect=()=>({left:10,top:20,width:320,height:240});
  const click={clientX:10+(100.25+.5)/2,clientY:20+(50.5+.5)/2};
  p.e.bodyPointsCanvas.handlers.click(click);assert.equal(p.e.bodyPointsX.value,'10');
  p.e.bodyPointsImage.files=[file('original pixels','original.png')];await p.e.bodyPointsImageRun.onclick();let w=p.current();
  assert.equal(w.messages[0].review,view.frames[0].image_review);assert.match(w.messages[0].review,/18446744073709551615/);
  await w.emit(observationImageResult(w.messages[0].request));
  assert.equal(options[0].imageOrientation,'none');assert.match(p.e.bodyPointsImageStatus.textContent,/90° rotation already applied/);
  assert.equal(p.e.bodyPointsCanvas.hidden,false);p.e.bodyPointsCanvas.handlers.click(click);
  assert.equal(p.e.bodyPointsX.value,'100.25');assert.equal(p.e.bodyPointsY.value,'50.5');
  p.e.bodyPointsCanvas.handlers.click({clientX:10,clientY:20});assert.match(p.e.bodyPointsError.textContent,/never clamped/);
  const applied=await applyBodyPoints(p,view,'{"edited":"native coordinates"}','b'.repeat(64));
  assert.deepEqual(applied.edits.frames[0].keypoints[0].pixel_px,[100.25,50.5]);
  assert.equal(p.e.bodyPointsCanvas.hidden,false,'verified original pixels remain valid after point-only edits');
  chooseBodyPoint(p,'p1',1);assert.equal(p.e.bodyPointsCanvas.hidden,true);assert.equal(closed.length,1);
  assert.equal(p.e.bodyPointsImageRun.disabled,true);assert.match(p.e.bodyPointsImageSource.textContent,/no original-image binding/);
});

test('body-observation pending values require explicit uncertainty and roles and refuse invalid native replies',async()=>{
  const p=await photoPage();selectBodyFit(p);const view=await loadBodyPoints(p);chooseBodyPoint(p,'p1',1);
  pointField(p,'bodyPointsX','32');pointField(p,'bodyPointsY','45');
  for(const [id,value,pattern] of [['bodyPointsPartition','',/Choose FIT or CHECK/],['bodyPointsPartition','fit',/finite sigma/],
    ['bodyPointsSigma','0',/finite sigma/],['bodyPointsSigma','2',null],['bodyPointsX','640',/finite x pixel/]]) {
    pointField(p,id,value);if(!pattern)continue;
    const count=p.workers.length;await p.e.bodyPointsApply.onclick();assert.equal(p.workers.length,count);
    assert.match(p.e.bodyPointsError.textContent,pattern);assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.urls.size,0);
  }
  pointField(p,'bodyPointsX','32');await p.e.bodyPointsApply.onclick();let w=p.current();
  await w.emit({type:'error',request:w.messages[0].request,message:'native camera domain refusal'});
  assert.match(p.e.bodyPointsError.textContent,/camera domain/);assert.equal(p.e.bodyPointsX.value,'32');
  for(const change of [v=>{v.original_input_sha256='f'.repeat(64);},v=>{v.frames[0].rotation_cw_deg=0;}]) {
    await p.e.bodyPointsApply.onclick();w=p.current();const candidate=structuredClone(view);candidate.input='{"edited":"native"}';
    candidate.input_sha256='b'.repeat(64);change(candidate);
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(candidate)});
    assert.ok(p.e.bodyPointsError.textContent);assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.urls.size,0);
  }
  p.e.bodyPointsCancel.onclick();assert.equal(p.e.bodyPointsX.value,'');assert.equal(p.e.bodyFitRun.disabled,false);
  chooseBodyPoint(p,'p0 <λ>');p.e.bodyPointsRemove.onclick();assert.equal(p.e.bodyPointsRows.children.length,0);
  const applied=await applyBodyPoints(p,view,'{"removed":"native"}','b'.repeat(64));
  assert.deepEqual(applied.edits.frames[0].keypoints,[]);assert.deepEqual(applied.edits.frames[1].keypoints,[]);
});

test('body-observation source chooser cancellation retains applied and pending work while actual source changes withdraw it',async()=>{
  for(const source of ['bodyFitInput','bodyFitModel']) {
    const p=await photoPage();selectBodyFit(p);const view=await loadBodyPoints(p);chooseBodyPoint(p,'p0 <λ>');
    pointField(p,'bodyPointsX','33.5');const native=' {"applied":"observations","timestamp_us":18446744073709551615}\r\n';
    await applyBodyPoints(p,view,native,'b'.repeat(64));assert.equal(p.e.bodyPointsLoad.disabled,true);
    const count=p.workers.length;await p.e.bodyPointsLoad.onclick();assert.equal(p.workers.length,count);
    pointField(p,'bodyPointsX','34.5');
    for(const event of ['click','cancel']) {
      p.e[source].handlers[event]();assert.equal(p.e.bodyPointsEditor.hidden,false);assert.equal(p.e.bodyPointsX.value,'34.5');
      assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.urls.size,0);
    }
    p.e.bodyPointsCancel.onclick();assert.equal(p.e.bodyPointsX.value,'33.5');
    assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),native);
    await p.e.bodyFitStartRun.onclick();assert.equal(p.current().messages[0].input,native);
    p.e[source].handlers.change();assert.equal(p.e.bodyPointsEditor.hidden,true);assert.equal(p.urls.size,0);
  }
});

test('body-observation edits cancel in-flight applications and delayed reads without overwriting newer drafts',async()=>{
  for(const kind of ['result','error','crash']) {
    const p=await photoPage();selectBodyFit(p);const view=await loadBodyPoints(p);chooseBodyPoint(p,'p0 <λ>');
    pointField(p,'bodyPointsX','30');await p.e.bodyPointsApply.onclick();const old=p.current(),request=old.messages[0].request;
    pointField(p,'bodyPointsX','31');const status=p.e.bodyPointsStatus.textContent;
    if(kind==='crash')old.onerror({message:'old worker crashed'});
    else await old.emit({type:kind,request,message:'old refusal',report:JSON.stringify({...view,input:'{"old":"reply"}',input_sha256:'b'.repeat(64)})});
    assert.equal(old.dead,true);assert.equal(p.e.bodyPointsX.value,'31');assert.equal(p.e.bodyPointsStatus.textContent,status);
    assert.equal(p.e.bodyPointsError.textContent,'');assert.equal(p.urls.size,0);assert.equal(p.e.bodyFitRun.disabled,true);
    await p.e.bodyPointsApply.onclick();assert.equal(JSON.parse(p.current().messages[0].edits).frames[0].keypoints[0].pixel_px[0],31);
  }
  for(const field of ['bodyFitInput','bodyFitModel']) {
    const p=await photoPage();selectBodyFit(p);let resolve,started;const reading=new Promise(done=>{started=done;});
    p.e[field].files=[{size:2,arrayBuffer:()=>{started();return new Promise(done=>{resolve=done;});}}];
    const pending=p.e.bodyPointsLoad.onclick();await reading;p.e.bodyPointsCancel.onclick();
    selectBodyFit(p);await loadBodyPoints(p);const status=p.e.bodyPointsStatus.textContent;
    resolve(new TextEncoder().encode('{}').buffer);await pending;
    assert.equal(p.workers.length,1);assert.equal(p.e.bodyPointsStatus.textContent,status);assert.equal(p.e.bodyPointsError.textContent,'');
  }
});

test('body-observation photograph cancellation closes late decoded pixels and native refusals leave manual observations usable',async()=>{
  let finish;const closed=[];const p=await photoPage({decode:()=>new Promise(done=>{finish=done;})});
  selectBodyFit(p);await loadBodyPoints(p);chooseBodyPoint(p,'p0 <λ>');p.e.bodyPointsImage.files=[file('original pixels')];
  await p.e.bodyPointsImageRun.onclick();let w=p.current();const decoding=w.emit(observationImageResult(w.messages[0].request));
  chooseBodyPoint(p,'p1',1);finish({width:640,height:480,close(){closed.push(true);}});await decoding;
  assert.equal(closed.length,1);assert.equal(p.e.bodyPointsCanvas.hidden,true);
  chooseBodyPoint(p,'p0 <λ>');p.e.bodyPointsImage.files=[file('wrong pixels')];await p.e.bodyPointsImageRun.onclick();w=p.current();
  await w.emit({type:'error',request:w.messages[0].request,message:'original encoded SHA-256 mismatch'});
  assert.match(p.e.bodyPointsImageStatus.textContent,/SHA-256 mismatch/);assert.equal(p.e.bodyPointsCanvas.hidden,true);
  pointField(p,'bodyPointsX','29');assert.equal(p.e.bodyPointsX.value,'29');assert.equal(p.e.bodyPointsApply.disabled,false);
  p.windowEvents.pagehide();assert.equal(p.e.bodyPointsEditor.hidden,true);assert.equal(p.urls.size,0);
});

test('saved body-fit worker validates the exact report and first pose without dispatching fitting',async()=>{
  const source={request:71,op:'open-body-fit',model:new Uint8Array([1,3,7]).buffer,
    report:' \r\n{"status":"ACCEPTED","timestamp_us":18446744073709551615}\r\n',iterations:'inactive',frameIndex:7};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'body-frame-review',model:[1,3,7],report:source.report,frameIndex:'0'}]);
  assert.equal(w.instances.length,0);
  const refused=await photoWorker({failBodyReview:true});assert.equal((await refused.send(source)).type,'error');
  assert.equal(refused.calls.length,1);assert.equal(refused.calls[0].kind,'body-frame-review');
  for(const bad of [{model:new ArrayBuffer(0)},{model:[1,3,7]},{report:null},{report:' '.repeat(16*1024*1024+1)}]) {
    const invalid=await photoWorker();assert.equal((await invalid.send({...source,...bad})).type,'error');
    assert.equal(invalid.calls.length,0);
  }
});

test('independent tapes exclude FIT and CHECK, retain every error, and never leave the comparison form',async()=>{
  const p=await photoPage(),{e}=p, report=bodyFitReport();
  report.input.measurements=[{name:'stature',partition:'fit'},{name:'waist',partition:'held_out'}];
  const text=JSON.stringify(report)+'\n';
  selectSavedBodyFit(p,text);await e.bodyFitOpen.onclick();
  const open=p.current();
  await open.emit({type:'result',request:open.messages[0].request,report:JSON.stringify(bodyFrameReport())});
  assert.equal(e.bodyTapePanel.hidden,false);
  for(const name of ['waist','stature','__proto__']) {
    e.bodyTapeName.value=name;e.bodyTapeAdd.onclick();assert.equal(e.bodyTapeFields.children.length,0);
  }
  e.bodyTapeName.value='hip';e.bodyTapeAdd.onclick();
  const [,limitField,valuesField]=e.bodyTapeFields.children[0].children;
  const limit=limitField.children[1], values=valuesField.children[1];
  e.bodyTapeMethod.value='Synthetic trial';e.bodyTapeCount.value='2';limit.value='0.1';values.value='510 510.2';
  e.bodyTapeCompare.onclick();assert.equal(p.current(),open);
  e.bodyTapeConsent.checked=true;
  for(const bad of ['0 510','510','NaN 510','510 510.23','510 -1','510 ? ?','5e2 510']) {
    values.value=bad;e.bodyTapeCompare.onclick();assert.equal(p.current(),open);assert.ok(e.bodyTapeError.textContent);
  }
  values.value='510 510.2';
  const start=async()=>{
    e.bodyTapeCompare.onclick();const w=p.current(),m=w.messages[0];
    assert.deepEqual(Object.keys(m).sort(),['fit','model','op','request']);
    assert.equal(m.op,'body-tapes');assert.equal(await m.fit.text(),text);assert.equal(await m.model.text(),'original model');
    return {w,send:()=>w.emit({type:'result',request:m.request,readings_mm:{hip:510.1,chest:510.10001},provenance:'MODEL_FIT',
      tape_evaluation:{status:'PARTIAL'},shape_source:{kind:'accepted_multi_frame_fit',refitted:false}})};
  };
  const read=async()=>JSON.parse(await p.urls.get(e.bodyTapeDownloads.children[0].href).text());
  const cancelled=await start();e.bodyTapeForm.handlers.input({target:limit});await cancelled.send();
  assert.equal(cancelled.w.dead,true);assert.equal(e.bodyTapeDownloads.children.length,0);
  const current=await start();await current.send();
  const accepted=await read();
  assert.equal(accepted.passed,true,'Both decimal endpoints are inclusive');
  assert.deepEqual(accepted.excluded_tapes,['stature','waist']);assert.equal(accepted.previously_revealed_here,false);
  const download=e.bodyTapeDownloads.children[0].href;
  e.bodyTapeForm.handlers.input({target:limit});assert.equal(p.urls.has(download),false);
  e.bodyTapeName.value='chest';e.bodyTapeAdd.onclick();
  const [,budget,readings]=e.bodyTapeFields.children[1].children;
  budget.children[1].value='0.1';readings.children[1].value='510 510.2';
  e.bodyTapeCompare.onclick();assert.equal(p.current(),current.w,'Reuse the same evaluated shape');
  const failed=await read(), d=failed.dimensions[1];
  assert.equal(failed.passed,false,'Display rounding must never pass a miss');
  assert.equal(failed.previously_revealed_here,true);
  assert.equal(d.trials[0].error_mm,510.10001-510);assert.equal(d.trials[1].error_mm,510.10001-510.2);
  assert.equal(d.max_abs_error_mm,d.trials[0].error_mm);assert.ok(Math.abs(d.mean_error_mm-0.00001)<1e-10);
  e.bodyTapeClear.onclick();assert.equal(e.bodyTapeDownloads.children.length,0);
  assert.equal(e.bodyTapeConsent.checked,false);assert.equal(e.bodyTapeFields.children.length,0);
  assert.equal(e.bodyFitWorkbench.disabled,false);assert.equal(e.bodyFitReport.textContent,text);
  await e.bodyFitOpen.onclick();const reopened=p.current();
  await reopened.emit({type:'result',request:reopened.messages[0].request,report:JSON.stringify(bodyFrameReport())});
  e.bodyTapeInspect.onclick();const stale=p.current();assert.notEqual(stale,reopened);
  e.bodyFitModel.handlers.change();assert.equal(stale.dead,true);assert.equal(e.bodyTapePanel.hidden,true);
  await stale.emit({type:'result',request:stale.messages[0].request,readings_mm:{hip:500}});
  assert.equal(e.bodyTapeDownloads.children.length,0);assert.equal(e.bodyTapeMethod.value,'');
});

test('saved body-fit loading preserves original evidence and model snapshots for review and garment reuse',async()=>{
  const p=await photoPage();assert.equal(p.e.bodyFitOpen.disabled,true);
  const raw=' \r\n'+JSON.stringify(bodyFitReport()).replaceAll('"timestamp_us":1','"timestamp_us":18446744073709551615')
    .replace('"shape":[0.6]','"shape":[-0.0]')+'\r\n';
  selectSavedBodyFit(p,raw);let reads=0;
  class ReadOnceModel extends Blob {
    async arrayBuffer(){assert.equal(++reads,1,'Saved-model source is snapshotted once');return super.arrayBuffer();}
  }
  p.e.bodyFitModel.files=[new ReadOnceModel(['original model'])];
  p.e.bodyFitIterations.value='not used';p.e.bodyFitEvaluations.value='not used';
  assert.equal(p.e.bodyFitOpen.disabled,false);assert.equal(p.e.bodyFitRun.disabled,true);
  await p.e.bodyFitOpen.onclick({type:'click'});const w=p.current(),m=w.messages[0];
  assert.equal(m.op,'open-body-fit');assert.equal(m.report,raw);assert.equal(m.input,undefined);
  assert.equal(m.iterations,undefined);assert.equal(m.maxEvaluations,undefined);
  assert.equal(new TextDecoder().decode(m.model),'original model');new Uint8Array(m.model).fill(0);
  assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.e.bodyFitReviewRun.disabled,true);
  const review=JSON.stringify(bodyFrameReport()).replace('"timestamp_us":1','"timestamp_us":18446744073709551615');
  await w.emit({type:'result',request:m.request,report:review});
  assert.equal(w.dead,true);assert.equal(p.e.bodyFitReport.textContent,raw);
  assert.match(p.e.bodyFitSummary.textContent,/^Saved report: ACCEPTED/);
  assert.match(p.e.bodyFitStatus.textContent,/Saved accepted fit loaded; no fitting was run/);
  assert.equal(p.e.bodyFitReviewCanvas.hidden,false);assert.match(p.e.bodyFitReviewStatus.textContent,/18446744073709551615 us/);
  assert.deepEqual(p.e.bodyFitDownloads.children.map(a=>a.download),['body-fit-report.json']);
  assert.equal(await p.urls.get(p.e.bodyFitDownloads.children[0].href).text(),raw);
  assert.equal(await p.urls.get(p.e.bodyFitReviewDownloads.children[0].href).text(),review);
  assert.equal(p.urls.size,3,'Report plus frame JSON/OBJ; no reconstructed input or work-options files');
  assert.equal(p.e.openWorkbench.disabled,true,'Loaded MODEL_FIT never becomes measurement evidence');
  p.e.bodyFitWorkbench.onclick();const popup=p.popups[0],token=new URL(popup.url).searchParams.get('bodyFitImport');
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-body-fit-sources-ready',token}});
  assert.equal(await popup.messages[0].data.fit.text(),raw);assert.equal(await popup.messages[0].data.model.text(),'original model');
  assert.equal(reads,1);
  selectBodyFit(p,' {"fresh":"original observations"}\n');p.e.bodyFitIterations.value='50';p.e.bodyFitEvaluations.value='100000';
  await p.e.bodyFitRun.onclick({type:'click'});const fresh=p.current();
  assert.equal(fresh.messages[0].op,'fit-body','Click events cannot select saved-fit mode');
  await fresh.emit({type:'result',request:fresh.messages[0].request,report:JSON.stringify(bodyFitReport())});
  assert.match(p.e.bodyFitSummary.textContent,/^ACCEPTED:/);
  assert.deepEqual(p.e.bodyFitDownloads.children.map(a=>a.download),['body-fit-report.json','body-fit-input.json','body-fit-options.json']);
});

test('saved body-fit loading withdraws old bodies and rejects cancelled reads, source changes and stale workers',async()=>{
  for(const invalidate of [p=>p.e.bodyFitCancel.onclick(),p=>p.e.bodyFitSaved.handlers.change(),
    p=>p.e.bodyFitSaved.handlers.click(),p=>p.e.bodyFitSaved.handlers.cancel(),p=>p.e.bodyFitModel.handlers.change(),
    p=>p.e.bodyFitInput.handlers.click(),p=>p.e.bodyFitIterations.handlers.input(),p=>p.windowEvents.pagehide()]) {
    const p=await photoPage();selectSavedBodyFit(p);await p.e.bodyFitOpen.onclick();let w=p.current();
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyFrameReport())});
    assert.equal(p.urls.size,3);await p.e.bodyFitOpen.onclick();w=p.current();
    assert.equal(p.urls.size,0);assert.equal(p.e.bodyFitWorkbench.disabled,true);
    invalidate(p);await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyFrameReport())});
    assert.equal(w.dead,true);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);
    assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.urls.size,0);
  }
  for(const which of ['bodyFitSaved','bodyFitModel'])for(const reject of [false,true]) {
    const p=await photoPage();selectSavedBodyFit(p);let resolve,fail,entered;
    const reading=new Promise(yes=>{entered=yes;});
    p.e[which].files=[{size:2,arrayBuffer:()=>{entered();return new Promise((yes,no)=>{resolve=yes;fail=no;});}}];
    const pending=p.e.bodyFitOpen.onclick();await reading;p.e.bodyFitCancel.onclick();
    selectSavedBodyFit(p);await p.e.bodyFitOpen.onclick();const current=p.current();
    const message=p.e.bodyFitStatus.textContent;
    if(reject)fail(Error('late read failed'));else resolve(new TextEncoder().encode('{}').buffer);
    await pending;assert.equal(p.workers.length,1);assert.equal(current.dead,undefined);
    assert.equal(p.e.bodyFitStatus.textContent,message);
    await current.emit({type:'result',request:current.messages[0].request,report:JSON.stringify(bodyFrameReport())});
    assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.urls.size,3);
  }
});

test('saved body-fit loading refuses invalid sources and incomplete validation without publishing reusable geometry',async()=>{
  for(const change of [p=>p.e.bodyFitSaved.files=[],p=>p.e.bodyFitModel.files=[],
    p=>p.e.bodyFitSaved.files=[{size:16*1024*1024+1,arrayBuffer:()=>{throw Error('oversized source read');}}],
    p=>p.e.bodyFitModel.files=[{size:512*1024*1024+1,arrayBuffer:()=>{throw Error('oversized model read');}}],
    p=>p.e.bodyFitSaved.files=[{size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer}]]) {
    const p=await photoPage();selectSavedBodyFit(p);change(p);await p.e.bodyFitOpen.onclick();
    assert.equal(p.workers.length,0);assert.ok(p.e.bodyFitError.textContent);assert.equal(p.urls.size,0);
    assert.equal(p.e.bodyFitWorkbench.disabled,true);
  }
  for(const outcome of ['refused','crash','malformed-review','wrong-frame','nonaccepted-report','invalid-report']) {
    const p=await photoPage();selectSavedBodyFit(p,outcome==='nonaccepted-report'?JSON.stringify(bodyFitReport({status:'REJECTED',solution:null})):
      outcome==='invalid-report'?'{':JSON.stringify(bodyFitReport()));
    await p.e.bodyFitOpen.onclick();const w=p.current(),request=w.messages[0].request;
    if(outcome==='refused')await w.emit({type:'error',request,message:'model SHA-256 mismatch'});
    else if(outcome==='crash')w.onerror({message:'load interrupted'});
    else await w.emit({type:'result',request,report:outcome==='malformed-review'?'{}':JSON.stringify(bodyFrameReport(outcome==='wrong-frame'?{frame_index:1}:{}))});
    assert.equal(w.dead,true);assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.e.bodyFitReviewRun.disabled,true);
    assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);
    assert.ok(p.e.bodyFitError.textContent);assert.equal(p.urls.size,0);
  }
});

test('body-fit worker preserves the model and exact observations and refuses invalid work limits',async()=>{
  const source={request:51,op:'fit-body',model:new Uint8Array([1,3,7]).buffer,
    input:' {"timestamp_us":18446744073709551615,"evidence":"λ"}\r\n',iterations:50,maxEvaluations:100000};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'fit-body',model:[1,3,7],input:source.input,iterations:'50',maxEvaluations:'100000'}]);
  assert.equal(w.instances.length,0);
  for(const change of [{iterations:0},{iterations:1.5},{iterations:4294967346},{maxEvaluations:Infinity},
    {maxEvaluations:1000001},{model:new ArrayBuffer(0)},{model:[1,3,7]},{input:' '.repeat(16*1024*1024+1)}]) {
    const refused=await photoWorker();assert.equal((await refused.send({...source,...change})).type,'error');
    assert.equal(refused.calls.length,0);
  }
  const failed=await photoWorker({failBodyFit:true});assert.match((await failed.send(source)).message,/SHA-256 mismatch/);
  assert.equal(failed.calls.length,1,'No substitute fit is attempted');
});
test('body-fit page shows every native outcome and retains original reports without promoting predictions',async()=>{
  const p=await photoPage(),input=selectBodyFit(p);
  for(const status of ['ACCEPTED','REJECTED','AMBIGUOUS','UNOBSERVABLE','NOT_CONVERGED','BUDGET_STOP']) {
    await p.e.bodyFitRun.onclick();const w=p.current(),m=w.messages[0];
    assert.equal(m.op,'fit-body');assert.equal(m.input,input);assert.equal(new TextDecoder().decode(m.model),'original model');
    assert.equal(m.iterations,50);assert.equal(m.maxEvaluations,100000);
    const value=bodyFitReport({status,solution:status==='ACCEPTED'?bodyFitReport().solution:null});
    if(status!=='ACCEPTED') {value.attempts[0].status=status;value.attempts[0].flags=['held-out observation failed'];
      value.attempts[0].checks[0].residual=null;value.attempts[0].checks[0].passed=false;}
    const raw=JSON.stringify(value).replace('"timestamp_us":1','"timestamp_us":18446744073709551615');
    await w.emit({type:'result',request:m.request,report:raw});
    assert.equal(w.dead,true);assert.equal(p.e.bodyFitResult.hidden,false);assert.match(p.e.bodyFitSummary.textContent,new RegExp(status));
    assert.equal(p.e.bodyFitAttempts.children.length,1);assert.equal(p.e.bodyFitChecks.children.length,2);
    const links=p.e.bodyFitDownloads.children;assert.deepEqual(links.map(a=>a.download),['body-fit-report.json','body-fit-input.json','body-fit-options.json']);
    assert.equal(await p.urls.get(links[0].href).text(),raw);assert.equal(await p.urls.get(links[1].href).text(),input);
    assert.deepEqual(JSON.parse(await p.urls.get(links[2].href).text()),{iterations:50,max_model_evaluations:100000});
    if(status==='ACCEPTED') {assert.match(p.e.bodyFitPredictions.textContent,/MODEL_FIT.*\n.*1300/);assert.match(p.e.bodyFitUse.textContent,/confirm the wearer/);}
    else {assert.equal(p.e.bodyFitPredictions.textContent,'');assert.match(p.e.bodyFitUse.textContent,/No accepted shape/);
      assert.match(p.e.bodyFitChecks.children[0].children[4].textContent,/Unavailable/);assert.match(p.e.bodyFitFlags.textContent,/held-out observation failed/);}
    assert.equal(p.e.openWorkbench.disabled,true);assert.equal(p.e.returnMaterials.disabled,true);
    assert.equal(p.e.downloads.children.length,0,'Predictions do not enter measurement evidence');
  }
});

test('body-frame review worker preserves exact accepted sources and dispatches no fitting call',async()=>{
  const source={request:61,op:'review-body-fit-frame',model:new Uint8Array([1,3,7]).buffer,
    report:' \r\n{"timestamp_us":18446744073709551615,"status":"ACCEPTED"}\r\n',frameIndex:1};
  const w=await photoWorker();assert.equal((await w.send(source)).type,'result');
  assert.deepEqual(w.calls,[{kind:'body-frame-review',model:[1,3,7],report:source.report,frameIndex:'1'}]);
  assert.equal(w.instances.length,0);
  for(const frameIndex of [-1,8,1.5,4294967296,NaN,'0']) {
    const rejected=await photoWorker();assert.equal((await rejected.send({...source,frameIndex})).type,'error');
    assert.equal(rejected.calls.length,0);
  }
  for(const bad of [{model:new ArrayBuffer(0)},{report:' '.repeat(16*1024*1024+1)},{report:null}]) {
    const rejected=await photoWorker();assert.equal((await rejected.send({...source,...bad})).type,'error');
    assert.equal(rejected.calls.length,0);
  }
  const refused=await photoWorker({failBodyReview:true});assert.equal((await refused.send(source)).type,'error');
  assert.equal(refused.calls.length,1);assert.match(refused.sent.at(-1).message,/3-pixel/);
});

test('body-frame review draws native projections and downloads exact frame identities and full geometry',async()=>{
  const p=await photoPage();selectBodyFit(p);p.e.bodyFitReviewMesh.checked=true;
  assert.equal(p.e.bodyFitReviewRun.disabled,true);await p.e.bodyFitReviewRun.onclick();assert.equal(p.workers.length,0);
  await p.e.bodyFitRun.onclick();const fit=p.current();
  const raw=' \r\n'+JSON.stringify(bodyFitReport()).replace('"timestamp_us":1','"timestamp_us":18446744073709551615')+'\r\n';
  await fit.emit({type:'result',request:fit.messages[0].request,report:raw});
  assert.equal(p.e.bodyFitReviewRun.disabled,false);assert.equal(p.e.bodyFitReview.hidden,false);
  assert.equal(p.e.bodyFitReviewFrame.children[0].textContent,'Frame 1: synthetic');
  await p.e.bodyFitReviewRun.onclick();const review=p.current(),request=review.messages[0];
  assert.equal(request.op,'review-body-fit-frame');assert.equal(request.report,raw);assert.equal(request.frameIndex,0);
  assert.equal(new TextDecoder().decode(request.model),'original model');
  const reviewText=JSON.stringify(bodyFrameReport()).replace('"timestamp_us":1','"timestamp_us":18446744073709551615');
  await review.emit({type:'result',request:request.request,report:reviewText});
  assert.equal(review.dead,true);assert.equal(p.e.bodyFitReviewCanvas.hidden,false);
  assert.equal(p.e.bodyFitReviewCanvas.width,640);assert.equal(p.e.bodyFitReviewCanvas.height,480);
  assert.ok(p.e.bodyFitReviewCanvas.labels.some(([label])=>label.includes('shoulder (CHECK')));
  assert.ok(p.e.bodyFitReviewCanvas.labels.some(([label])=>label.includes('waist (FIT')));
  assert.match(p.e.bodyFitReviewStatus.textContent,/18446744073709551615 us/);
  assert.match(p.e.bodyFitReviewSummary.textContent,/1 vertices cannot be projected/);
  const [json,obj]=p.e.bodyFitReviewDownloads.children;
  assert.equal(await p.urls.get(json.href).text(),reviewText);assert.equal(await p.urls.get(obj.href).text(),bodyFrameReport().mesh_obj);
  assert.equal(p.e.bodyFitReport.textContent,raw);assert.equal(p.e.bodyFitWorkbench.disabled,false);
  assert.equal(p.e.openWorkbench.disabled,true,'Frame review does not create measurement evidence');
  p.e.bodyFitReviewMesh.checked=false;p.e.bodyFitReviewMesh.handlers.change();
  assert.equal(p.workers.length,2,'Display toggle never refits or reevaluates');assert.equal(p.urls.size,5);
  p.e.bodyFitReviewFrame.value='1';p.e.bodyFitReviewFrame.handlers.change();
  assert.equal(p.e.bodyFitReviewCanvas.hidden,true);assert.equal(p.urls.size,3);
  assert.equal(p.e.bodyFitReport.textContent,raw);assert.equal(p.e.bodyFitWorkbench.disabled,false);
});

test('body-frame review cancellation, source edits and frame changes discard stale workers and downloads',async()=>{
  for(const [invalidate,keepFit] of [
    [p=>p.e.bodyFitReviewCancel.onclick(),true],
    [p=>{p.e.bodyFitReviewFrame.value='1';p.e.bodyFitReviewFrame.handlers.change();},true],
    [p=>p.e.bodyFitInput.handlers.change(),false],[p=>p.e.bodyFitModel.handlers.click(),false],
    [p=>p.e.bodyFitIterations.handlers.input(),false],[p=>p.windowEvents.pagehide(),false]]) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const fit=p.current();
    await fit.emit({type:'result',request:fit.messages[0].request,report:JSON.stringify(bodyFitReport())});
    await p.e.bodyFitReviewRun.onclick();let review=p.current();
    await review.emit({type:'result',request:review.messages[0].request,report:JSON.stringify(bodyFrameReport())});
    assert.equal(p.urls.size,5);await p.e.bodyFitReviewRun.onclick();review=p.current();
    assert.equal(p.urls.size,3,'Starting a new review revokes its previous geometry');
    invalidate(p);
    await review.emit({type:'result',request:review.messages[0].request,report:JSON.stringify(bodyFrameReport())});
    assert.equal(review.dead,true);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);
    assert.equal(p.e.bodyFitReviewDownloads.children.length,0);assert.equal(p.urls.size,keepFit?3:0);
    assert.equal(p.e.bodyFitWorkbench.disabled,!keepFit);
  }
});

test('body-frame review cancels delayed snapshot reads and retains accepted reports after review refusal',async()=>{
  for(const part of ['fit','model']) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const fit=p.current();
    await fit.emit({type:'result',request:fit.messages[0].request,report:JSON.stringify(bodyFitReport())});
    p.e.bodyFitWorkbench.onclick();const popup=p.popups[0],token=new URL(popup.url).searchParams.get('bodyFitImport');
    p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-body-fit-sources-ready',token}});
    const snapshot=popup.messages[0].data[part],method=part==='fit'?'text':'arrayBuffer';
    const original=snapshot[method].bind(snapshot);let release,entered;
    const reading=new Promise(resolve=>{entered=resolve;});
    snapshot[method]=()=>new Promise(resolve=>{release=async()=>resolve(await original());entered();});
    const pending=p.e.bodyFitReviewRun.onclick();await reading;
    p.e.bodyFitReviewCancel.onclick();await release();await pending;
    assert.equal(p.workers.length,1);assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.urls.size,3);
  }
  for(const outcome of ['refusal','wrong-frame','crash','distorted']) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const fit=p.current();
    await fit.emit({type:'result',request:fit.messages[0].request,report:JSON.stringify(bodyFitReport())});
    await p.e.bodyFitReviewRun.onclick();const review=p.current(),request=review.messages[0].request;
    if(outcome==='refusal')await review.emit({type:'error',request,message:'full-mesh projection refused'});
    else if(outcome==='crash')review.onerror({message:'review interrupted'});
    else await review.emit({type:'result',request,report:JSON.stringify(bodyFrameReport(outcome==='distorted'?
      {projection_kind:'distorted_vertices'}:{frame_index:1}))});
    assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.e.bodyFitResult.hidden,false);
    assert.equal(p.e.bodyFitReviewCanvas.hidden,outcome!=='distorted');
    if(outcome==='distorted')assert.match(p.e.bodyFitReviewSummary.textContent,/Distorted camera: only projected vertices/);
    else {assert.ok(p.e.bodyFitReviewError.textContent);assert.equal(p.urls.size,3);}
  }
  for(const status of ['REJECTED','AMBIGUOUS','UNOBSERVABLE','NOT_CONVERGED','BUDGET_STOP']) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const fit=p.current();
    await fit.emit({type:'result',request:fit.messages[0].request,report:JSON.stringify(bodyFitReport({status,solution:null}))});
    assert.equal(p.e.bodyFitReviewRun.disabled,true);await p.e.bodyFitReviewRun.onclick();assert.equal(p.workers.length,1);
  }
});

test('body-start preview worker passes exact sources and native ordinals without fitting or acceptance',async()=>{
  const source={request:84,op:'review-body-fit-start',model:new Uint8Array([1,3,7]).buffer,
    input:' \r\n{"timestamp_us":18446744073709551615,"starts":"original λ"}\r\n',startIndex:1,frameIndex:3};
  const w=await photoWorker(),result=await w.send(source);
  assert.equal(result.type,'result');assert.equal(JSON.parse(result.report).status,'INITIALIZATION_REVIEW');
  assert.deepEqual(w.calls,[{kind:'body-start-review',model:[1,3,7],input:source.input,startIndex:'1',frameIndex:'3'}]);
  for(const change of [{startIndex:-1},{startIndex:4},{startIndex:1.5},{startIndex:'0'},
    {frameIndex:-1},{frameIndex:8},{frameIndex:1.5},{frameIndex:'0'},{frameIndex:4294967296},
    {model:new ArrayBuffer(0)},{model:[1,3,7]},{input:null},{input:' '.repeat(16*1024*1024+1)}]) {
    const invalid=await photoWorker();assert.equal((await invalid.send({...source,...change})).type,'error');
    assert.equal(invalid.calls.length,0);
  }
  const refused=await photoWorker({failBodyStart:true});
  assert.match((await refused.send(source)).message,/no declared initialization/);
  assert.equal(refused.calls.length,1);assert.equal(refused.calls[0].kind,'body-start-review');
});

test('body-start preview displays a single declared start and exact sources without enabling garment reuse',async()=>{
  const p=await photoPage();assert.equal(p.e.bodyFitStartRun.disabled,true);
  const input=selectBodyFit(p);p.e.bodyFitStartFrame.value='2';
  p.e.bodyFitIterations.value='unused';p.e.bodyFitEvaluations.value='unused';
  assert.equal(p.e.bodyFitStartRun.disabled,false);await p.e.bodyFitStartRun.onclick();
  const w=p.current(),m=w.messages[0];
  assert.equal(m.op,'review-body-fit-start');assert.equal(m.input,input);assert.equal(m.startIndex,0);assert.equal(m.frameIndex,1);
  assert.equal(new TextDecoder().decode(m.model),'original model');assert.equal(m.iterations,undefined);assert.equal(m.maxEvaluations,undefined);
  assert.equal(p.e.bodyFitReviewCancel.disabled,false);assert.equal(p.e.bodyFitWorkbench.disabled,true);
  const value=bodyStartFrameReport({start_count:1,frame_index:1});
  const raw=' \r\n'+JSON.stringify(value).replaceAll('"timestamp_us":1','"timestamp_us":18446744073709551615')+'\r\n';
  await w.emit({type:'result',request:m.request,report:raw});
  assert.equal(w.dead,true);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.e.bodyFitReview.hidden,false);
  assert.equal(p.e.bodyFitReviewCanvas.hidden,false);assert.equal(p.e.bodyFitStartDetails.hidden,false);
  assert.match(p.e.bodyFitReviewHeading.textContent,/Declared initialization/);
  assert.match(p.e.bodyFitReviewStatus.textContent,/INITIALIZATION_REVIEW: start 1 of 1, frame 2 of 2/);
  assert.match(p.e.bodyFitReviewParameters.textContent,/height: 0.6 coefficient \(0 < value < 1\)/);
  assert.match(p.e.bodyFitReviewParameters.textContent,/root_tx: 0.2 m \(-3 < value < 3\)/);
  assert.equal(p.e.bodyFitReviewChecks.children.length,3);assert.equal(p.e.bodyFitAcceptedReviewControls.hidden,true);
  const [json,obj]=p.e.bodyFitReviewDownloads.children;
  assert.equal(json.download,'body-fit-start-0000-frame-0001.json');assert.equal(obj.download,'body-fit-start-0000-frame-0001.obj');
  assert.equal(await p.urls.get(json.href).text(),raw);assert.equal(await p.urls.get(obj.href).text(),value.mesh_obj);
  assert.equal(p.e.bodyFitReport.textContent,'');assert.equal(p.e.bodyFitDownloads.children.length,0);
  assert.equal(p.e.bodyFitWorkbench.disabled,true);p.e.bodyFitWorkbench.onclick();assert.equal(p.popups.length,0);
  assert.equal(p.e.openWorkbench.disabled,true);assert.equal(p.e.bodyFitReviewRun.disabled,true);
});

test('body-start preview retains failed projections, large residuals and every unavailable silhouette comparison',async()=>{
  const p=await photoPage();selectBodyFit(p);await p.e.bodyFitStartRun.onclick();const w=p.current();
  const value=bodyStartFrameReport({mesh_obj:null,triangles:[],projected_vertices_px:[],unprojectable_vertices:0,
    keypoints:[
      {name:'behind-camera',partition:'fit',observed_px:[20,30],predicted_px:null,residual_px:null,projection_refusal:{code:'InvalidGeometry',message:'point behind camera'}},
      {name:'missing-model-point',partition:'held_out',observed_px:[30,40],projection_refusal:{message:'model evaluation failed'}},
      {name:'distant-guess',partition:'fit',observed_px:[40,50],predicted_px:[10000,12000],residual_px:12345.678901}],
    silhouette:{lines:[{observation:{axis:'horizontal',at_px:70,partition:'held_out',intervals_px:[[10,40]]},comparison:null}]},
    diagnostics:[{stage:'model_surface',refusal:{message:'no usable surface'}},{stage:'silhouette_projection',refusal:{message:'coverage unavailable'}}]});
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(value)});
  assert.equal(p.e.bodyFitReviewCanvas.hidden,false);assert.equal(p.e.bodyFitReviewError.textContent,'');
  const labels=p.e.bodyFitReviewCanvas.labels.map(([text])=>text);
  assert.ok(labels.some(text=>text.includes('behind-camera (FIT, projection unavailable)')));
  assert.ok(labels.some(text=>text.includes('missing-model-point (CHECK, projection unavailable)')));
  assert.ok(labels.some(text=>text.includes('distant-guess (FIT, 12345.679 px)')));
  const rows=p.e.bodyFitReviewChecks.children.map(row=>row.children.map(cell=>cell.textContent));
  assert.equal(rows.length,4);assert.equal(rows[0][2],'Unavailable');assert.match(rows[0][3],/point behind camera/);
  assert.equal(rows[1][1],'CHECK');assert.equal(rows[2][2],'12345.678901 px');assert.equal(rows[3][2],'Unavailable');
  assert.match(p.e.bodyFitReviewDiagnostics.textContent,/no usable surface/);assert.match(p.e.bodyFitReviewDiagnostics.textContent,/coverage unavailable/);
  assert.match(p.e.bodyFitReviewSummary.textContent,/No usable mesh was produced/);
  assert.deepEqual(p.e.bodyFitReviewDownloads.children.map(a=>a.download),['body-fit-start-0000-frame-0000.json']);
  assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.e.bodyFitResult.hidden,true);
});

test('body-start preview refuses malformed files, undeclared choices and inconsistent engine output without an accepted body',async()=>{
  for(const change of [p=>p.e.bodyFitModel.files=[],p=>p.e.bodyFitInput.files=[],
    p=>p.e.bodyFitModel.files=[{size:512*1024*1024+1}],p=>p.e.bodyFitInput.files=[{size:16*1024*1024+1}],
    p=>p.e.bodyFitInput.files=[{size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer}],
    p=>p.e.bodyFitStartIndex.value='',p=>p.e.bodyFitStartIndex.value='0',p=>p.e.bodyFitStartIndex.value='5',
    p=>p.e.bodyFitStartFrame.value='9',p=>p.e.bodyFitStartFrame.value='1.5']) {
    const p=await photoPage();selectBodyFit(p);change(p);await p.e.bodyFitStartRun.onclick();
    assert.equal(p.workers.length,0);assert.ok(p.e.bodyFitReviewError.textContent);assert.equal(p.urls.size,0);
    assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);
  }
  for(const outcome of ['refused','crash',{schema:'ftx-body-frame-review/1'},{status:'ACCEPTED'},{body_fitted:true},
    {start_index:1},{frame_index:1},{start_count:0},{frame_count:1},{pose_values:[]},{diagnostics:null}]) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitStartRun.onclick();const w=p.current(),request=w.messages[0].request;
    if(outcome==='refused')await w.emit({type:'error',request,message:'no declared initialization at that index'});
    else if(outcome==='crash')w.onerror({message:'preview worker stopped'});
    else await w.emit({type:'result',request,report:JSON.stringify(bodyStartFrameReport(outcome))});
    assert.equal(w.dead,true);assert.ok(p.e.bodyFitReviewError.textContent);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);
    assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.urls.size,0);
    assert.match(p.e.bodyFitReviewStatus.textContent,/no fitting was run/);
  }
});

test('body-start selection, cancellation and source changes withdraw prior reviews and ignore stale workers',async()=>{
  for(const invalidate of [p=>p.e.bodyFitReviewCancel.onclick(),p=>p.e.bodyFitStartIndex.handlers.input(),
    p=>p.e.bodyFitStartFrame.handlers.input(),p=>p.e.bodyFitInput.handlers.change(),p=>p.e.bodyFitModel.handlers.click(),
    p=>p.e.bodyFitInput.handlers.cancel(),p=>p.e.bodyFitIterations.handlers.input(),p=>p.windowEvents.pagehide()]) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitStartRun.onclick();let w=p.current();
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyStartFrameReport())});assert.equal(p.urls.size,2);
    await p.e.bodyFitStartRun.onclick();w=p.current();assert.equal(p.urls.size,0);invalidate(p);
    const message=p.e.bodyFitReviewStatus.textContent;
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyStartFrameReport())});
    assert.equal(w.dead,true);assert.equal(p.e.bodyFitReviewStatus.textContent,message);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);
    assert.equal(p.e.bodyFitStartDetails.hidden,true);assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.urls.size,0);
  }
  const p=await photoPage();selectBodyFit(p);await p.e.bodyFitStartRun.onclick();const old=p.current();
  await p.e.bodyFitRun.onclick();const fit=p.current();
  await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(bodyStartFrameReport())});
  assert.equal(old.dead,true);assert.equal(fit.dead,undefined);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);
  await fit.emit({type:'result',request:fit.messages[0].request,report:JSON.stringify(bodyFitReport())});
  assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.e.bodyFitStartDetails.hidden,true);
});

test('body-start delayed source reads cannot create a worker or erase a newer reviewed initialization',async()=>{
  for(const which of ['bodyFitInput','bodyFitModel'])for(const rejected of [false,true]) {
    const p=await photoPage();selectBodyFit(p);let release,fail,entered;
    const reading=new Promise(resolve=>{entered=resolve;});
    p.e[which].files=[{size:2,arrayBuffer:()=>{entered();return new Promise((yes,no)=>{release=yes;fail=no;});}}];
    const pending=p.e.bodyFitStartRun.onclick();await reading;p.e.bodyFitReviewCancel.onclick();
    selectBodyFit(p);await p.e.bodyFitStartRun.onclick();const current=p.current();
    await current.emit({type:'result',request:current.messages[0].request,report:JSON.stringify(bodyStartFrameReport())});
    const message=p.e.bodyFitReviewStatus.textContent;
    if(rejected)fail(Error('old read failed'));else release(new TextEncoder().encode('{}').buffer);
    await pending;assert.equal(p.workers.length,1);assert.equal(p.e.bodyFitReviewStatus.textContent,message);
    assert.equal(p.e.bodyFitReviewCanvas.hidden,false);assert.equal(p.e.bodyFitReviewError.textContent,'');
    assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.urls.size,2);
  }
});

test('body-start preview shares verified photographs without accepting a body and clears them on a new selection',async()=>{
  let closed=0;const p=await photoPage({decode:async()=>({width:640,height:480,close(){closed++;}})});
  selectBodyFit(p);await p.e.bodyFitStartRun.onclick();const w=p.current();
  const source_image={frame:{stream:'synthetic',timestamp_us:1},image_name:'source.png',image_sha256:'ab'.repeat(32),image_size_px:[640,480],rotation_cw_deg:90};
  const review=' \r\n'+JSON.stringify(bodyStartFrameReport({source_image})).replaceAll('"timestamp_us":1','"timestamp_us":18446744073709551615')+'\r\n';
  await w.emit({type:'result',request:w.messages[0].request,report:review});
  assert.equal(p.e.bodyFitReviewImage.disabled,false);selectBodyReviewImage(p);await p.e.bodyFitReviewImageRun.onclick();
  let image=p.current();assert.equal(image.messages[0].review,review);
  await image.emit({type:'error',request:image.messages[0].request,message:'wrong source image'});
  assert.match(p.e.bodyFitReviewImageStatus.textContent,/declared start and fit inputs are unchanged/);
  await p.e.bodyFitReviewImageRun.onclick();image=p.current();
  await image.emit({type:'result',request:image.messages[0].request,preview:new Uint8Array([8,5,3])});
  assert.match(p.e.bodyFitReviewImageStatus.textContent,/does not fit or accept a body/);
  assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.urls.size,2);
  p.e.bodyFitStartIndex.value='2';p.e.bodyFitStartIndex.handlers.input();
  assert.equal(closed,1);assert.equal(p.e.bodyFitReviewCanvas.hidden,true);assert.equal(p.e.bodyFitReviewImage.disabled,true);assert.equal(p.urls.size,0);
});

test('body-start review leaves an existing accepted body separate and can return to accepted-frame inspection',async()=>{
  const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const fit=p.current(),raw=JSON.stringify(bodyFitReport());
  await fit.emit({type:'result',request:fit.messages[0].request,report:raw});
  await p.e.bodyFitStartRun.onclick();const initial=p.current();
  await initial.emit({type:'result',request:initial.messages[0].request,report:JSON.stringify(bodyStartFrameReport())});
  assert.equal(p.e.bodyFitReport.textContent,raw);assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.urls.size,5);
  p.e.bodyFitWorkbench.onclick();const popup=p.popups[0],token=new URL(popup.url).searchParams.get('bodyFitImport');
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-body-fit-sources-ready',token}});
  assert.equal(await popup.messages[0].data.fit.text(),raw,'Only the original accepted report is reusable');
  await p.e.bodyFitReviewRun.onclick();const accepted=p.current();assert.equal(accepted.messages[0].report,raw);
  await accepted.emit({type:'result',request:accepted.messages[0].request,report:JSON.stringify(bodyFrameReport())});
  assert.match(p.e.bodyFitReviewHeading.textContent,/accepted frame/);assert.equal(p.e.bodyFitStartDetails.hidden,true);
  assert.equal(p.e.bodyFitReviewChecks.children.length,0);assert.equal(p.e.bodyFitReviewDownloads.children[0].download,'body-fit-frame-0000.json');
  assert.equal(p.e.bodyFitReport.textContent,raw);assert.equal(p.urls.size,5);
});

test('body-frame photograph worker verifies exact original bytes and frees previews without refitting',async()=>{
  const source={request:81,op:'review-body-fit-image',image:new Uint8Array([255,216,0,7]).buffer,
    review:' \r\n{"timestamp_us":18446744073709551615,"source_image":{"original":"λ"}}\r\n'};
  const w=await photoWorker(),result=await w.send(source);
  assert.equal(result.type,'result');assert.deepEqual([...result.preview],[8,5,3]);
  assert.equal(result.report,' {"verified":"original image"}\r\n');
  assert.deepEqual(w.calls,[{kind:'body-frame-image',image:[255,216,0,7],review:source.review}]);
  assert.equal(w.instances[0].freed,true);
  for(const bad of [{review:null},{review:' '.repeat(16*1024*1024+1)},{image:[255,216]},
    {image:new ArrayBuffer(0)},{image:new ArrayBuffer(128*1024*1024+1)}]) {
    const refused=await photoWorker();assert.equal((await refused.send({...source,...bad})).type,'error');
    assert.equal(refused.calls.length,0);
  }
  const refused=await photoWorker({failBodyImage:true});
  assert.match((await refused.send(source)).message,/SHA-256 mismatch/);assert.equal(refused.calls.length,1);
  assert.equal(refused.instances.length,0,'No alternate decoder or unverified fallback');
  const failed=await photoWorker({failBodyImagePreview:true});
  assert.match((await failed.send(source)).message,/preview failed/);assert.equal(failed.instances[0].freed,true);
});

test('body-frame photograph import requires a retained capture source identity',async()=>{
  for(const source_image of [undefined,null]) {
    const p=await photoPage();assert.equal(p.e.bodyFitReviewImage.disabled,true);
    await openCaptureBodyReview(p,{source_image});
    assert.equal(p.e.bodyFitReviewImage.disabled,true);assert.match(p.e.bodyFitReviewImageSource.textContent,/no retained original-image identity/);
    selectBodyReviewImage(p);assert.equal(p.e.bodyFitReviewImageRun.disabled,true);
    await p.e.bodyFitReviewImageRun.onclick();assert.equal(p.workers.length,1);
    assert.equal(p.e.bodyFitReviewCanvas.hidden,false);assert.equal(p.urls.size,3);
    assert.ok(!p.e.bodyFitReviewCanvas.drawing.some(([kind])=>kind==='image'));
  }
});

test('body-frame photograph preview sits behind projections in stored orientation and leaves exact reports unchanged',async()=>{
  let closed=0;const decoded={width:640,height:480,close(){closed++;}},decodes=[];
  const p=await photoPage({decode:async(blob,options)=>{decodes.push({bytes:[...new Uint8Array(await blob.arrayBuffer())],options});return decoded;}});
  const review=await openCaptureBodyReview(p),fit=p.e.bodyFitReport.textContent;
  assert.equal(p.e.bodyFitReviewImage.disabled,false);assert.match(p.e.bodyFitReviewImageSource.textContent,/capture & <original>\.png/);
  const source='original \0 JPEG source λ';selectBodyReviewImage(p,file(source));await p.e.bodyFitReviewImageRun.onclick();
  const w=p.current(),message=w.messages[0];
  assert.equal(message.op,'review-body-fit-image');assert.equal(message.review,review);
  assert.equal(new TextDecoder().decode(message.image),source);assert.equal(p.e.bodyFitReviewImageClear.disabled,false);
  assert.equal(p.e.bodyFitReviewCancel.disabled,false);assert.equal(p.e.bodyFitReviewImageRun.disabled,true);
  p.e.bodyFitReviewCanvas.drawing=[];
  await w.emit({type:'result',request:message.request,preview:new Uint8Array([8,5,3]),report:'original verified receipt'});
  assert.equal(w.dead,true);assert.equal(decodes.length,1);assert.deepEqual(decodes[0].bytes,[8,5,3],'Only native-verified PNG bytes reach the browser decoder');
  assert.equal(decodes[0].options.imageOrientation,'none');
  const drawing=p.e.bodyFitReviewCanvas.drawing;
  assert.deepEqual(drawing[0],['fill',0,0,640,480]);assert.deepEqual(drawing[1],['image',decoded,0,0,640,480]);
  assert.ok(drawing.findIndex(([kind])=>kind==='label')>1,'Observations and labels are painted over the photograph');
  assert.match(p.e.bodyFitReviewImageStatus.textContent,/640 × 480 stored pixels; 90° clockwise rotation already applied/);
  assert.match(p.e.bodyFitReviewImageStatus.textContent,new RegExp('ab'.repeat(32)));
  assert.equal(p.e.bodyFitReviewCanvas.width,640);assert.equal(p.e.bodyFitReviewCanvas.height,480,'Recorded quarter-turn is not applied twice');
  assert.equal(p.e.bodyFitReport.textContent,fit);assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.urls.size,3);
  assert.equal(await p.urls.get(p.e.bodyFitReviewDownloads.children[0].href).text(),review);
  p.e.bodyFitReviewMesh.handlers.change();assert.equal(p.workers.length,2);assert.equal(closed,0);
  p.e.bodyFitReviewCanvas.drawing=[];p.e.bodyFitReviewImageClear.onclick();
  assert.equal(closed,1);assert.equal(p.e.bodyFitReviewImage.files.length,0);assert.equal(p.e.bodyFitReviewCanvas.hidden,false);
  assert.ok(!p.e.bodyFitReviewCanvas.drawing.some(([kind])=>kind==='image'));assert.equal(p.urls.size,3);
  assert.equal(p.e.bodyFitReviewImageRun.disabled,true);assert.equal(p.e.bodyFitReviewImageClear.disabled,true);
});

test('body-frame photograph refuses invalid sources and previews while retaining the accepted fit and geometry',async()=>{
  for(const source of [null,{size:0},{size:128*1024*1024+1}]) {
    const p=await photoPage();await openCaptureBodyReview(p);
    if(source)selectBodyReviewImage(p,source);await p.e.bodyFitReviewImageRun.onclick();
    assert.equal(p.workers.length,1);assert.match(p.e.bodyFitReviewImageError.textContent,/128 MiB/);
    assert.equal(p.e.bodyFitReviewCanvas.hidden,false);assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.urls.size,3);
  }
  const large=await photoPage();await openCaptureBodyReview(large,{image_size_px:[10000,4001]});
  selectBodyReviewImage(large);await large.e.bodyFitReviewImageRun.onclick();
  assert.equal(large.workers.length,1);assert.match(large.e.bodyFitReviewImageError.textContent,/40 million pixels/);
  for(const outcome of ['refused','crash','missing-preview','wrong-dimensions','decode-error']) {
    let decodes=0,closed=0;
    const p=await photoPage({decode:async()=>{decodes++;if(outcome==='decode-error')throw Error('PNG decode failed');
      return {width:480,height:640,close(){closed++;}};}});
    await openCaptureBodyReview(p);selectBodyReviewImage(p);await p.e.bodyFitReviewImageRun.onclick();
    const w=p.current(),request=w.messages[0].request;
    if(outcome==='refused')await w.emit({type:'error',request,message:'original capture image SHA-256 mismatch'});
    else if(outcome==='crash')w.onerror({message:'image worker stopped'});
    else await w.emit({type:'result',request,preview:outcome==='missing-preview'?new Uint8Array():new Uint8Array([8,5,3])});
    assert.equal(w.dead,true);assert.ok(p.e.bodyFitReviewImageError.textContent);
    assert.match(p.e.bodyFitReviewImageStatus.textContent,/frame review and accepted fit are unchanged/);
    assert.equal(decodes,['wrong-dimensions','decode-error'].includes(outcome)?1:0);assert.equal(closed,outcome==='wrong-dimensions'?1:0);
    assert.equal(p.e.bodyFitReviewCanvas.hidden,false);assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.urls.size,3);
    assert.ok(!p.e.bodyFitReviewCanvas.drawing.some(([kind])=>kind==='image'));assert.equal(p.e.bodyFitReviewImageRun.disabled,false);
  }
});

test('body-frame photograph cancellation and source changes discard old workers and close displayed bitmaps',async()=>{
  for(const completed of [false,true])for(const [invalidate,keepReview,keepFit] of [
    [p=>p.e.bodyFitReviewImageClear.onclick(),true,true],
    [p=>selectBodyReviewImage(p,file('replacement image')),true,true],
    [p=>p.e.bodyFitReviewCancel.onclick(),false,true],
    [p=>p.e.bodyFitReviewFrame.handlers.change(),false,true],
    [p=>p.e.bodyFitModel.handlers.change(),false,false],
    [p=>p.windowEvents.pagehide(),false,false]]) {
    let decodes=0,closed=0;const p=await photoPage({decode:async()=>{decodes++;return {width:640,height:480,close(){closed++;}};}});
    await openCaptureBodyReview(p);selectBodyReviewImage(p);await p.e.bodyFitReviewImageRun.onclick();
    const w=p.current(),result={type:'result',request:w.messages[0].request,preview:new Uint8Array([8,5,3])};
    if(completed)await w.emit(result);
    invalidate(p);const message=p.e.bodyFitReviewImageStatus.textContent;await w.emit(result);
    assert.equal(w.dead,true);assert.equal(decodes,completed?1:0);assert.equal(closed,completed?1:0);
    assert.equal(p.e.bodyFitReviewImageStatus.textContent,message);assert.equal(p.e.bodyFitReviewCanvas.hidden,!keepReview);
    assert.equal(p.e.bodyFitWorkbench.disabled,!keepFit);assert.equal(p.urls.size,keepReview?3:keepFit?1:0);
  }
});

test('body-frame photograph delayed reads and decodes cannot replace or erase a newer verified image',async()=>{
  for(const phase of ['read','decode'])for(const rejected of [false,true]) {
    let release,fail,entered,decodes=0,lateClosed=0;
    const reading=new Promise(resolve=>{entered=resolve;}),late=()=>new Promise((yes,no)=>{release=yes;fail=no;entered();});
    const currentBitmap={width:640,height:480,close(){}},lateBitmap={width:640,height:480,close(){lateClosed++;}};
    const p=await photoPage({decode:async()=>{decodes++;return phase==='decode' && decodes===1?late():currentBitmap;}});
    await openCaptureBodyReview(p);selectBodyReviewImage(p,phase==='read'?{size:4,arrayBuffer:late}:file('old image'));
    let pending=p.e.bodyFitReviewImageRun.onclick();
    if(phase==='decode') {await pending;const old=p.current();pending=old.emit({type:'result',request:old.messages[0].request,preview:new Uint8Array([8,5,3])});}
    await reading;p.e.bodyFitReviewImageClear.onclick();selectBodyReviewImage(p,file('new image'));
    await p.e.bodyFitReviewImageRun.onclick();const w=p.current();
    await w.emit({type:'result',request:w.messages[0].request,preview:new Uint8Array([8,5,3])});
    const message=p.e.bodyFitReviewImageStatus.textContent,count=p.workers.length;
    if(rejected)fail(Error('old source failed'));else release(phase==='read'?new Uint8Array([1,2]).buffer:lateBitmap);
    await pending;assert.equal(p.workers.length,count);assert.equal(p.e.bodyFitReviewImageStatus.textContent,message);
    assert.match(message,/Verified capture photograph/);assert.equal(p.e.bodyFitReviewImageError.textContent,'');
    assert.equal(lateClosed,phase==='decode' && !rejected?1:0);assert.equal(p.urls.size,3);
    assert.ok(!p.e.bodyFitReviewCanvas.drawing.some(([kind,image])=>kind==='image' && image===lateBitmap));
    assert.equal(p.e.bodyFitWorkbench.disabled,false);assert.equal(p.e.bodyFitReviewCanvas.hidden,false);
  }
});

test('accepted body handoff sends the original report and selected model once to the expected local tab',async()=>{
  const p=await photoPage();selectBodyFit(p);
  assert.equal(p.e.bodyFitWorkbench.disabled,true);
  await p.e.bodyFitRun.onclick();const w=p.current();
  const raw=JSON.stringify(bodyFitReport()).replace('"timestamp_us":1','"timestamp_us":18446744073709551615');
  await w.emit({type:'result',request:w.messages[0].request,report:raw});
  assert.equal(p.e.bodyFitWorkbench.disabled,false);
  p.e.bodyFitWorkbench.onclick();p.e.bodyFitWorkbench.onclick();assert.equal(p.popups.length,1);
  const popup=p.popups[0],token=new URL(popup.url).searchParams.get('bodyFitImport');
  assert.equal(new URL(popup.url).pathname,'/index.html');assert.match(token,/^[0-9a-f]{32}$/);
  const ready={type:'ftx-body-fit-sources-ready',token};
  for(const [origin,source,data] of [['https://foreign.invalid',popup.target,ready],
    ['https://unit.invalid',{},ready],['https://unit.invalid',popup.target,{...ready,token:'wrong'}]]) {
    p.windowEvents.message({origin,source,data});
  }
  assert.equal(popup.messages.length,0);
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:ready});
  const packet=popup.messages[0];
  assert.equal(packet.origin,'https://unit.invalid');assert.equal(packet.data.type,'ftx-body-fit-sources');
  assert.equal(await packet.data.fit.text(),raw);assert.equal(await packet.data.model.text(),'original model');
  assert.equal(p.e.openWorkbench.disabled,true,'Accepted predictions never enter the measurement handoff');
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:ready});
  assert.equal(popup.messages.length,1);
  p.e.bodyFitInput.handlers.change();assert.equal(p.e.bodyFitWorkbench.disabled,true);
  assert.equal(await packet.data.fit.text(),raw,'An already received snapshot is immutable');
});
test('accepted body handoff retains evaluated model bytes independently of later file reads and worker buffers',async()=>{
  const p=await photoPage();selectBodyFit(p);let reads=0;
  class ReadOnceModel extends Blob {
    async arrayBuffer() {
      assert.equal(++reads,1,'The evaluated model must not be read from the selected file again');
      return super.arrayBuffer();
    }
  }
  const source=new ReadOnceModel(['original model']);p.e.bodyFitModel.files=[source];
  await p.e.bodyFitRun.onclick();const w=p.current();
  assert.equal(new TextDecoder().decode(w.messages[0].model),'original model');
  // The worker owns the transferred buffer; later mutations must not alter the retained snapshot.
  new Uint8Array(w.messages[0].model).fill(0);
  const raw=' \r\n'+JSON.stringify(bodyFitReport())
    .replace('"timestamp_us":1','"timestamp_us":18446744073709551615')
    .replace('"shape":[0.6]','"shape":[-0.0]')+'\r\n';
  await w.emit({type:'result',request:w.messages[0].request,report:raw});
  p.e.bodyFitWorkbench.onclick();const popup=p.popups[0],token=new URL(popup.url).searchParams.get('bodyFitImport');
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-body-fit-sources-ready',token}});
  const packet=popup.messages[0].data;
  assert.notEqual(packet.model,source,'The handoff owns a byte snapshot, not the selected file');
  assert.equal(new TextDecoder().decode(await packet.model.arrayBuffer()),'original model');
  assert.equal(await packet.fit.text(),raw);assert.equal(reads,1);
});

test('pending accepted-body transfers are cancelled by source edits, work-limit changes and page exit',async()=>{
  for(const invalidate of [p=>p.e.bodyFitInput.handlers.change(),p=>p.e.bodyFitModel.handlers.click(),
    p=>p.e.bodyFitInput.handlers.cancel(),p=>p.e.bodyFitIterations.handlers.input(),
    p=>p.e.bodyFitEvaluations.handlers.input(),p=>p.windowEvents.pagehide()]) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const w=p.current();
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyFitReport())});
    p.e.bodyFitWorkbench.onclick();const popup=p.popups[0];
    const token=new URL(popup.url).searchParams.get('bodyFitImport');invalidate(p);
    p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,data:{type:'ftx-body-fit-sources-ready',token}});
    assert.equal(popup.messages[0].data.type,'ftx-body-fit-sources-cancelled');
    assert.equal(popup.messages[0].data.fit,undefined);assert.equal(popup.messages[0].data.model,undefined);
    assert.equal(p.e.bodyFitWorkbench.disabled,true);
  }
  for(const status of ['REJECTED','AMBIGUOUS','UNOBSERVABLE','NOT_CONVERGED','BUDGET_STOP']) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const w=p.current();
    await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyFitReport({status,solution:null}))});
    assert.equal(p.e.bodyFitWorkbench.disabled,true);p.e.bodyFitWorkbench.onclick();assert.equal(p.popups.length,0);
  }
});

test('body-fit source edits, cancellation and page exit withdraw results and discard delayed reads and workers',async()=>{
  for(const invalidate of [p=>p.e.bodyFitCancel.onclick(),p=>p.e.bodyFitInput.handlers.change(),p=>p.e.bodyFitModel.handlers.click(),
    p=>p.e.bodyFitInput.handlers.cancel(),p=>p.e.bodyFitIterations.handlers.input(),p=>p.e.bodyFitEvaluations.handlers.input(),p=>p.windowEvents.pagehide()]) {
    const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const old=p.current();invalidate(p);
    await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(bodyFitReport())});
    assert.equal(old.dead,true);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.urls.size,0);
    selectBodyFit(p);await p.e.bodyFitRun.onclick();const next=p.current();await next.emit({type:'result',request:next.messages[0].request,report:JSON.stringify(bodyFitReport())});
    assert.equal(p.urls.size,3);invalidate(p);assert.equal(p.urls.size,0);assert.equal(p.e.bodyFitResult.hidden,true);
  }
  for(const which of ['bodyFitInput','bodyFitModel']) {
    const p=await photoPage();selectBodyFit(p);let release,entered;
    const reading=new Promise(resolve=>{entered=resolve;});
    p.e[which].files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{release=resolve;entered();})}];
    const pending=p.e.bodyFitRun.onclick();await reading;
    p.e.bodyFitCancel.onclick();release(new TextEncoder().encode('{}').buffer);await pending;
    assert.equal(p.workers.length,0);assert.equal(p.e.bodyFitRun.disabled,false);
  }
});
test('body-fit page refuses malformed sources and budgets before dispatch and clears malformed engine output',async()=>{
  for(const change of [p=>p.e.bodyFitModel.files=[],p=>p.e.bodyFitModel.files=[{size:512*1024*1024+1}],
    p=>p.e.bodyFitInput.files=[{size:16*1024*1024+1}],p=>p.e.bodyFitInput.files=[{size:1,arrayBuffer:async()=>new Uint8Array([255]).buffer}],
    p=>p.e.bodyFitIterations.value='',p=>p.e.bodyFitIterations.value='101',p=>p.e.bodyFitEvaluations.value='1.5']) {
    const p=await photoPage();selectBodyFit(p);change(p);await p.e.bodyFitRun.onclick();
    assert.equal(p.workers.length,0);assert.ok(p.e.bodyFitError.textContent);assert.equal(p.urls.size,0);
  }
  const p=await photoPage();selectBodyFit(p);await p.e.bodyFitRun.onclick();const w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyFitReport({solution:null}))});
  assert.match(p.e.bodyFitError.textContent,/consistent body-fit/);assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.urls.size,0);
});

test('still-window worker calls only the original assessor with exact source text',async()=>{
  const input=' \r\n{"timestamp_us":18446744073709551615,"evidence":"λ"}\r\n';
  const source='original λ.json';
  const w=await photoWorker();assert.equal((await w.send({request:22,op:'still-window',input,source,noise:'inactive',iterations:'1.5'})).type,'result');
  assert.deepEqual(w.calls,[{kind:'still-window',input,source}]);assert.equal(w.instances.length,0);
  const failed=await photoWorker({failStill:true});assert.equal((await failed.send({request:22,op:'still-window',input,source})).type,'error');
  assert.deepEqual(failed.calls,[{kind:'still-window',input,source}]);
});

test('still-window mode preserves raw reports and source, reports motion and never promotes a candidate',async()=>{
  const p=await photoPage(),input=' \r\n{"evidence":"λ","timestamp_us":18446744073709551615}\r\n';
  p.e.triangulationInput.files=[file(input,'original λ.json')];p.e.triangulationNoise.files=[file('old noise')];p.e.bundleIterations.value='1.5';
  p.e.geometryOperation.value='still-window';p.e.geometryOperation.handlers.change();
  assert.equal(p.e.triangulationNoise.files.length,0);assert.equal(p.e.triangulationNoise.disabled,true);
  assert.equal(p.e.geometryNoiseControls.hidden,true);assert.equal(p.e.geometryBundleControls.hidden,true);
  assert.equal(p.e.geometryStillControls.hidden,false);assert.equal(p.e.bundleIterations.disabled,true);
  assert.equal(p.e.geometryInputKind.textContent,'ftx-still-window-input/1');
  for(const report of [stillReport(),stillReport({status:'REJECTED',checks:[{name:'moving',partition:'fit',motion_mm:10,passed:false,flags:['exceeds 5 mm']}]}),
    stillReport({status:'UNOBSERVABLE',checks:[{name:'weak',partition:'held_out',motion_mm:null,passed:false,flags:['below 3 deg']}]})]) {
    await p.e.triangulationRun.onclick();const w=p.current(),message=w.messages[0];
    assert.deepEqual({op:message.op,input:message.input,noise:message.noise,iterations:message.iterations},{op:'still-window',input,noise:'',iterations:''});
    assert.equal(message.source,'original λ.json');
    const raw=JSON.stringify(report);await w.emit({type:'result',request:message.request,report:raw});
    const links=p.e.triangulationDownloads.children;
    assert.deepEqual(links.map(a=>a.download),['still-window.json','still-window-input.json']);
    assert.deepEqual(await Promise.all(links.map(a=>p.urls.get(a.href).text())),[raw,input]);
    assert.match(p.e.triangulationSummary.textContent,/3 FIT landmarks, 1 held-out.*5 mm/);
    assert.match(p.e.triangulationPrecision.textContent,/Candidate only: human review/);
    assert.match(p.e.triangulationPoint.textContent,new RegExp(report.checks[0].name));
    if(report.status==='UNOBSERVABLE')assert.match(p.e.triangulationPoint.textContent,/unavailable.*below 3 deg/);
    if(report.status==='REJECTED')assert.match(p.e.triangulationPoint.textContent,/10 mm.*exceeds 5 mm/);
    assert.equal(p.e.openWorkbench.disabled,true);assert.equal(p.e.returnMaterials.disabled,true);
    assert.equal(p.e.downloads.children.length,0);
  }
});

test('still-window cancellation and mode/source edits discard late workers, reads and old downloads',async()=>{
  const p=await photoPage();p.e.geometryOperation.value='still-window';p.e.geometryOperation.handlers.change();p.e.triangulationInput.files=[file('{}')];
  for(const cancel of [()=>p.e.triangulationCancel.onclick(),()=>p.e.triangulationInput.handlers.change(),()=>{
    p.e.geometryOperation.value='bundle-adjust';p.e.geometryOperation.handlers.change();}]) {
    p.e.geometryOperation.value='still-window';p.e.geometryOperation.handlers.change();
    await p.e.triangulationRun.onclick();const old=p.current();cancel();assert.equal(old.dead,true);
    await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(stillReport())});
    assert.equal(p.e.triangulationResult.hidden,true);assert.equal(p.urls.size,0);
  }
  p.e.geometryOperation.value='still-window';p.e.geometryOperation.handlers.change();
  let finish;const count=p.workers.length;p.e.triangulationInput.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{finish=resolve;})}];
  const pending=p.e.triangulationRun.onclick();p.e.geometryOperation.value='triangulate';p.e.geometryOperation.handlers.change();
  finish(new TextEncoder().encode('{}').buffer);await pending;assert.equal(p.workers.length,count);
});

test('compiled body fitting reproduces complete native multistart reports and preserves exact source identities',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_BODY_FIT_PORTABLE_DIR},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_BODY_FIT_PORTABLE_DIR;
    const model=fs.readFileSync(path.join(dir,'model.ftxbody'));
    const parse=text=>JSON.parse(text,(key,value,meta)=>key==='timestamp_us'?meta.source:value);
    const hash=text=>require('node:crypto').createHash('sha256').update(text).digest('hex');
    for(const item of JSON.parse(fs.readFileSync(path.join(dir,'cases.json'),'utf8')).cases) {
      const input=fs.readFileSync(path.join(dir,item.input),'utf8');
      const declared=parse(input),initialText=ftx.review_body_fit_start(model,input,'0','0'),initial=parse(initialText);
      assert.equal(initial.schema,'ftx-body-start-frame-review/1');assert.equal(initial.status,'INITIALIZATION_REVIEW');
      assert.equal(initial.body_fitted,false);assert.equal(initial.pose_evaluations,1);assert.equal(initial.input_sha256,hash(input));
      assert.deepEqual(initial.frame,declared.fit.frames[0].frame,item.name+' original input frame ordinal');
      assert.deepEqual(initial.shape_values,declared.fit.starts[0].shape);
      const declaredPose=declared.fit.starts[0].poses.find(p=>p.frame.stream===initial.frame.stream && p.frame.timestamp_us===initial.frame.timestamp_us);
      assert.deepEqual(initial.pose_values,declaredPose.values,item.name+' exact authored pose');
      const startWorker=await photoWorker({bodyStartReview:ftx.review_body_fit_start});
      const startResult=await startWorker.send({request:85,op:'review-body-fit-start',model:Uint8Array.from(model).buffer,input,startIndex:0,frameIndex:0});
      assert.equal(startResult.type,'result',startResult.message);assert.deepEqual(parse(startResult.report),initial);
      const actual=ftx.fit_body(model,input,item.iterations,item.max_evaluations);
      assert.deepEqual(parse(actual),parse(fs.readFileSync(path.join(dir,item.report),'utf8')),item.name+' complete original native body-fit report');
      assert.equal(JSON.parse(actual).status,item.status);
      const savedReport=fs.readFileSync(path.join(dir,item.report),'utf8');
      if(item.status==='ACCEPTED') {
        const review=ftx.review_body_fit_frame(model,savedReport,'0');
        assert.ok(item.review,'Native fixture must retain its frame review');
        const savedReview=fs.readFileSync(path.join(dir,item.review),'utf8');
        assert.deepEqual(parse(review),parse(savedReview),item.name+' complete native frame review');
        if(item.image) {
          assert.ok(item.image_report && item.image_preview,'Native capture fixture must retain its image receipt and preview');
          const image=fs.readFileSync(path.join(dir,item.image)),expectedReceipt=parse(fs.readFileSync(path.join(dir,item.image_report),'utf8'));
          const expectedPreview=fs.readFileSync(path.join(dir,item.image_preview));
          // The receipt hashes the exact saved review bytes, including its native pretty printing.
          const photo=new ftx.WebBodyFitImage(image,savedReview);
          try {
            assert.deepEqual(parse(photo.report()),expectedReceipt,item.name+' complete native image receipt');
            assert.deepEqual(Buffer.from(photo.preview()),expectedPreview,item.name+' exact native PNG preview');
          } finally {photo.free();}
          const changed=Buffer.from(image);changed[changed.length-1]^=1;
          assert.throws(()=>new ftx.WebBodyFitImage(changed,savedReview),/SHA-256 mismatch/);
          const worker=await photoWorker({bodyImageClass:ftx.WebBodyFitImage});
          const result=await worker.send({request:82,op:'review-body-fit-image',review:savedReview,image:Uint8Array.from(image).buffer});
          assert.equal(result.type,'result',result.message);assert.deepEqual(parse(result.report),expectedReceipt);
          assert.deepEqual(Buffer.from(result.preview),expectedPreview,item.name+' compiled image through the actual worker');
          const refusedWorker=await photoWorker({bodyImageClass:ftx.WebBodyFitImage});
          const refused=await refusedWorker.send({request:83,op:'review-body-fit-image',review:savedReview,image:Uint8Array.from(changed).buffer});
          assert.equal(refused.type,'error');assert.match(refused.message,/SHA-256 mismatch/);
        }
      } else assert.throws(()=>ftx.review_body_fit_frame(model,savedReport,'0'),/ACCEPTED/);
    }
    const acceptedReport=fs.readFileSync(path.join(dir,'accepted-report.json'),'utf8');
    for(const index of ['','-1','2','8','1.5','4294967296','9007199254740993']) {
      assert.throws(()=>ftx.review_body_fit_frame(model,acceptedReport,index),/index|counts/);
    }
    const input=fs.readFileSync(path.join(dir,'accepted-input.json'),'utf8');
    for(const value of ['','0','101','1.5','4294967346','9007199254740993','NaN']) assert.throws(()=>ftx.fit_body(model,input,value,'100000'),/iterations/);
    for(const value of ['','0','1000001','1.5','4295067296','9007199254740993','NaN']) assert.throws(()=>ftx.fit_body(model,input,'50',value),/evaluations/);
    assert.throws(()=>ftx.fit_body(model,'\ufeff'+input,'50','100000'));
    assert.throws(()=>ftx.fit_body(model,' '.repeat(16*1024*1024+1),'50','100000'),/16 MiB/);
    const changed=Buffer.from(model);changed[changed.length-1]^=1;
    assert.throws(()=>ftx.fit_body(changed,input,'50','100000'),/SHA-256 mismatch/);
    assert.throws(()=>ftx.review_body_fit_frame(changed,acceptedReport,'0'),/SHA-256 mismatch/);
  });

test('compiled body-start editing preserves unchanged evidence and feeds actual preview fitting and worker paths',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_BODY_FIT_PORTABLE_DIR},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_BODY_FIT_PORTABLE_DIR;
    const model=fs.readFileSync(path.join(dir,'model.ftxbody')),input=fs.readFileSync(path.join(dir,'accepted-input.json'),'utf8');
    const parse=text=>JSON.parse(text,(key,value,meta)=>key==='timestamp_us' && typeof value==='number'?meta.source:value);
    const hash=text=>require('node:crypto').createHash('sha256').update(text).digest('hex');
    const original=parse(input),prepared=JSON.parse(ftx.body_fit_starts(model,input,''));
    assert.equal(prepared.input,input);assert.equal(prepared.input_sha256,hash(input));assert.equal(prepared.original_input_sha256,hash(input));
    assert.equal(prepared.model_sha256,hash(model));assert.equal(prepared.starts.length,original.fit.starts.length);
    prepared.frames.forEach((frame,index)=>{
      assert.equal(frame.frame_index,index);assert.deepEqual(frame.identity,original.fit.frames[index].frame);
      prepared.starts.forEach((start,startIndex)=>{
        const expected=original.fit.starts[startIndex].poses.find(p=>p.frame.stream===frame.identity.stream && p.frame.timestamp_us===frame.identity.timestamp_us);
        assert.deepEqual(start.poses.find(p=>p.frame_index===index).values,expected.values);
      });
    });
    const edits={input_sha256:prepared.original_input_sha256,model_sha256:prepared.model_sha256,starts:structuredClone(prepared.starts)},parameter=prepared.shape[0];
    const replacement=[0.25,0.5,0.75,0.125,0.875].map(t=>parameter.lower*(1-t)+parameter.upper*t)
      .find(value=>value>parameter.lower && value<parameter.upper && edits.starts.every(start=>start.shape[0]!==value));
    assert.ok(Number.isFinite(replacement),'an independent interior start value exists');edits.starts[0].shape[0]=replacement;
    const edited=JSON.parse(ftx.body_fit_starts(model,input,JSON.stringify(edits))),request=parse(edited.input);
    assert.equal(edited.original_input_sha256,hash(input));assert.equal(edited.input_sha256,hash(edited.input));
    assert.deepEqual({...request,fit:{...request.fit,starts:[]}},{...original,fit:{...original.fit,starts:[]}},'all cameras, observations, evidence, roles, source identities and bounds unchanged');
    assert.deepEqual(request.fit.starts[0].shape,edits.starts[0].shape);
    const preview=parse(ftx.review_body_fit_start(model,edited.input,'0','0'));
    assert.deepEqual(preview.shape_values,edits.starts[0].shape);assert.deepEqual(preview.frame,original.fit.frames[0].frame);
    const fit=parse(ftx.fit_body(model,edited.input,'50','100000'));
    assert.equal(fit.schema,'ftx-body-fit/1');assert.equal(fit.status,'ACCEPTED');
    const worker=await photoWorker({bodyStarts:ftx.body_fit_starts});
    const result=await worker.send({request:92,op:'body-fit-starts',model:Uint8Array.from(model).buffer,input,edits:JSON.stringify(edits)});
    assert.equal(result.type,'result',result.message);assert.deepEqual(JSON.parse(result.report),edited);
    const p=await photoPage();p.e.bodyFitInput.files=[file(input)];p.e.bodyFitModel.files=[new Blob([model])];p.e.bodyFitInput.handlers.change();
    await p.e.bodyStartsLoad.onclick();let live=p.current();
    await live.emit({type:'result',request:live.messages[0].request,report:ftx.body_fit_starts(model,input,'')});
    assert.equal(p.e.bodyStartsError.textContent,'');editBodyStart(p,'bodyStart-shape-0',String(replacement));
    await p.e.bodyStartsApply.onclick();live=p.current();
    await live.emit({type:'result',request:live.messages[0].request,report:ftx.body_fit_starts(model,live.messages[0].input,live.messages[0].edits)});
    assert.equal(p.e.bodyStartsError.textContent,'');assert.equal(await p.urls.get(p.e.bodyStartsDownloads.children[0].href).text(),edited.input);
    await p.e.bodyFitRun.onclick();assert.equal(p.current().messages[0].input,edited.input);
    const one=JSON.parse(ftx.body_fit_starts(model,input,JSON.stringify({starts:[edits.starts[0]]})));
    assert.equal(JSON.parse(ftx.review_body_fit_start(model,one.input,'0','0')).body_fitted,false);
    assert.throws(()=>ftx.fit_body(model,one.input,'50','100000'),/start/);
    assert.throws(()=>ftx.body_fit_starts(model,input,JSON.stringify({starts:[edits.starts[0],edits.starts[0]]})),/distinct|duplicate/);
    const boundary=structuredClone(edits);boundary.starts[0].shape[0]=parameter.lower;
    assert.throws(()=>ftx.body_fit_starts(model,input,JSON.stringify(boundary)),/bound|inside|interior/);
    const duplicateFrame=structuredClone(edits);duplicateFrame.starts[0].poses[1].frame_index=duplicateFrame.starts[0].poses[0].frame_index;
    assert.throws(()=>ftx.body_fit_starts(model,input,JSON.stringify(duplicateFrame)),/duplicate/);
    assert.throws(()=>ftx.body_fit_starts(model,input+'\n',JSON.stringify(edits)),/different input or model bytes/);
    assert.throws(()=>ftx.body_fit_starts(model,input,JSON.stringify({...edits,model_sha256:'0'.repeat(64)})),/different input or model bytes/);
    assert.throws(()=>ftx.body_fit_starts(model,input,JSON.stringify({input_sha256:edits.input_sha256,starts:edits.starts})),/both input_sha256 and model_sha256/);
    const changed=Buffer.from(model);changed[changed.length-1]^=1;
    assert.throws(()=>ftx.body_fit_starts(changed,input,''),/SHA-256 mismatch/);
  });

test('compiled body-target and observation authoring verifies original pixels and composes native starts preview and fitting',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_BODY_FIT_PORTABLE_DIR},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_BODY_FIT_PORTABLE_DIR;
    const item=JSON.parse(fs.readFileSync(path.join(dir,'cases.json'),'utf8')).cases.find(c=>c.name==='capture-image');
    assert.ok(item?.image);const model=fs.readFileSync(path.join(dir,'model.ftxbody')),input=fs.readFileSync(path.join(dir,item.input),'utf8');
    const parse=text=>JSON.parse(text,(key,value,meta)=>key==='timestamp_us' && typeof value==='number'?meta.source:value);
    const hash=text=>require('node:crypto').createHash('sha256').update(text).digest('hex');
    const original=parse(input),p=await photoPage();p.e.bodyFitInput.files=[file(input)];
    p.e.bodyFitModel.files=[new Blob([model])];p.e.bodyFitInput.handlers.change();
    await p.e.bodyTargetsLoad.onclick();let live=p.current();
    const targetWorker=await photoWorker({bodyTargets:ftx.body_fit_targets});
    let result=await targetWorker.send({...live.messages[0],model:Uint8Array.from(model).buffer});
    assert.equal(result.type,'result',result.message);await live.emit(result);
    const targetView=JSON.parse(result.report),html=targetView.editor_html;
    assert.equal(targetView.input,input);assert.equal(targetView.input_sha256,hash(input));
    const data=JSON.parse(html.match(/<script type="application\/json" id="targetData">([\s\S]*?)<\/script>/)[1]);
    const picker=targetPicker(html,html.match(/<script>([\s\S]*?)<\/script>/)[1],data);
    const source={postMessage:m=>picker.events.message({source:picker.parent,data:m})};
    p.e.bodyTargetsFrame.contentWindow=source;p.e.bodyTargetsFrame.onload();
    picker.elements.targetKind.value='bone_head';picker.elements.targetBone.value=data.bones[0].name;
    picker.elements.targetKind.handlers.change();picker.elements.targetName.value='authored-rest-landmark';
    picker.elements.targetName.handlers.input();picker.elements.applyTarget.handlers.click();
    assert.equal(picker.elements.targetReturn.disabled,false);picker.elements.targetReturn.handlers.click();
    const returned=picker.messages.at(-1).m;assert.equal(returned.type,'ftx-body-target-apply');
    await p.windowEvents.message({origin:'null',source,data:returned});live=p.current();
    result=await targetWorker.send({...live.messages[0],model:Uint8Array.from(model).buffer});
    assert.equal(result.type,'result',result.message);await live.emit(result);
    assert.equal(p.e.bodyTargetsError.textContent,'');const targeted=JSON.parse(result.report),targetInput=parse(targeted.input);
    const withoutTargets=v=>({...v,model:{...v.model,keypoints:{}}});
    assert.deepEqual(withoutTargets(targetInput),withoutTargets(original),'only targets change; full-width source/pose/image timestamps remain exact');
    assert.deepEqual(targetInput.model.keypoints,{...original.model.keypoints,'authored-rest-landmark':{kind:'bone_head',bone:data.bones[0].name}});
    assert.equal(await p.urls.get(p.e.bodyTargetsDownloads.children[0].href).text(),targeted.input);
    const view=JSON.parse(ftx.body_fit_observations(model,targeted.input,''));
    assert.equal(view.input,targeted.input);assert.equal(view.input_sha256,hash(targeted.input));assert.equal(view.model_sha256,hash(model));
    assert.equal(view.start_count,original.fit.starts.length);assert.equal(view.body_fitted,false);
    view.frames.forEach((frame,i)=>{assert.equal(frame.frame_index,i);assert.deepEqual(frame.keypoints,original.fit.frames[i].keypoints);
      assert.deepEqual(parse(frame.image_review).frame,original.fit.frames[i].frame);});
    const pixels=fs.readFileSync(path.join(dir,item.image)),image=new ftx.WebBodyFitImage(pixels,view.frames[0].image_review);
    try {
      const receipt=parse(image.report());assert.equal(receipt.review_kind,'OBSERVATION_REVIEW');
      assert.equal(receipt.orientation,'already_applied_stored_pixels');assert.equal(view.frames[0].rotation_cw_deg,90);
      assert.deepEqual(Buffer.from(image.preview()),fs.readFileSync(path.join(dir,item.image_preview)));
    } finally {image.free();}
    const imageWorker=await photoWorker({bodyImageClass:ftx.WebBodyFitImage});
    const checkedImage=await imageWorker.send({request:96,op:'review-body-fit-image',review:view.frames[0].image_review,image:Uint8Array.from(pixels).buffer});
    assert.equal(checkedImage.type,'result',checkedImage.message);assert.equal(JSON.parse(checkedImage.report).review_kind,'OBSERVATION_REVIEW');
    await p.e.bodyPointsLoad.onclick();live=p.current();assert.equal(live.messages[0].input,targeted.input);
    await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(view)});
    assert.equal(p.e.bodyPointsError.textContent,'');const point=view.frames[0].keypoints[0];
    chooseBodyPoint(p,point.name);pointField(p,'bodyPointsX',String(point.pixel_px[0]+0.125));
    await p.e.bodyPointsApply.onclick();live=p.current();const request=live.messages[0];
    const worker=await photoWorker({bodyObservations:ftx.body_fit_observations});result=await worker.send({...request,model:Uint8Array.from(model).buffer});
    assert.equal(result.type,'result',result.message);await live.emit({...result,request:request.request});
    assert.equal(p.e.bodyPointsError.textContent,'');const observed=JSON.parse(result.report),observations=parse(observed.input);
    const withoutPoints=v=>({...v,fit:{...v.fit,frames:v.fit.frames.map(f=>({...f,keypoints:[]}))}});
    assert.deepEqual(withoutPoints(observations),withoutPoints(targetInput));assert.equal(observations.fit.frames[0].keypoints[0].pixel_px[0],point.pixel_px[0]+0.125);
    assert.equal(await p.urls.get(p.e.bodyPointsDownloads.children[0].href).text(),observed.input);
    assert.throws(()=>ftx.body_fit_observations(model,observed.input,request.edits),/different input or model bytes/);
    await p.e.bodyStartsLoad.onclick();live=p.current();assert.equal(live.messages[0].input,observed.input);
    const starts=JSON.parse(ftx.body_fit_starts(model,live.messages[0].input,''));
    await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(starts)});
    const parameter=starts.shape[0],replacement=[0.25,0.5,0.75,0.125,0.875].map(t=>parameter.lower*(1-t)+parameter.upper*t)
      .find(value=>value>parameter.lower && value<parameter.upper && starts.starts.every(start=>start.shape[0]!==value));
    assert.ok(Number.isFinite(replacement));editBodyStart(p,'bodyStart-shape-0',String(replacement));
    await p.e.bodyStartsApply.onclick();live=p.current();assert.equal(JSON.parse(live.messages[0].edits).input_sha256,observed.input_sha256);
    const started=JSON.parse(ftx.body_fit_starts(model,live.messages[0].input,live.messages[0].edits));
    await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(started)});
    assert.equal(p.e.bodyStartsError.textContent,'');assert.deepEqual(parse(started.input).fit.frames,observations.fit.frames);
    await p.e.bodyFitStartRun.onclick();live=p.current();assert.equal(live.messages[0].input,started.input);
    const preview=parse(ftx.review_body_fit_start(model,started.input,'0','0'));
    assert.equal(preview.input_sha256,started.input_sha256);assert.equal(preview.shape_values[0],replacement);
    assert.deepEqual(preview.keypoints.find(p=>p.name===point.name).observed_px,observations.fit.frames[0].keypoints[0].pixel_px);
    await p.e.bodyFitRun.onclick();live=p.current();assert.equal(live.messages[0].input,started.input);
    const fitted=ftx.fit_body(model,started.input,'50','100000');assert.equal(JSON.parse(fitted).status,'ACCEPTED');
    await live.emit({type:'result',request:live.messages[0].request,report:fitted});
    assert.equal(await p.urls.get(p.e.bodyFitDownloads.children.find(a=>a.download==='body-fit-input.json').href).text(),started.input);
    await p.e.bodyPointsLoad.onclick();live=p.current();assert.equal(live.messages[0].input,started.input);
    const resumed=JSON.parse(ftx.body_fit_observations(model,started.input,''));
    await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(resumed)});
    chooseBodyPoint(p,point.name);pointField(p,'bodyPointsY',String(point.pixel_px[1]+0.0625));
    await p.e.bodyPointsApply.onclick();live=p.current();assert.equal(JSON.parse(live.messages[0].edits).input_sha256,started.input_sha256);
    const final=JSON.parse(ftx.body_fit_observations(model,live.messages[0].input,live.messages[0].edits));
    await live.emit({type:'result',request:live.messages[0].request,report:JSON.stringify(final)});
    assert.equal(p.e.bodyPointsError.textContent,'');assert.deepEqual(parse(final.input).fit.starts,parse(started.input).fit.starts);
    assert.equal(await new Blob([await p.e.bodyFitInput.files[0].arrayBuffer()]).text(),input);
  });

test('compiled still-window assessment matches complete original native reports and input refusals',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_STILL_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_STILL_FIXTURES;
    const parse=text=>JSON.parse(text,(key,value,meta)=>['timestamp_us','start_us','end_us'].includes(key)?meta.source:value);
    for(const name of ['stationary','fit-motion','held-out-motion','weak','full-width']) {
      const actual=ftx.still_window(fs.readFileSync(path.join(dir,name+'-input.json'),'utf8'),name+'-input.json');
      assert.deepEqual(parse(actual),parse(fs.readFileSync(path.join(dir,name+'-native.json'),'utf8')),name+' complete original native still report');
      if(name==='full-width')assert.ok(actual.includes('"end_us":18446744073709551615'));
    }
    const input=fs.readFileSync(path.join(dir,'stationary-input.json'),'utf8');
    for(const source of ['{}','\ufeff'+input,' '.repeat(256*1024+1)])assert.throws(()=>ftx.still_window(source,'input.json'));
  });

test('compiled bundle adjustment matches native solutions, failures and exact iteration parsing',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_BUNDLE_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_BUNDLE_FIXTURES;
    const parse=text=>JSON.parse(text,(key,value,meta)=>['timestamp_us','start_us','end_us','max_skew_us'].includes(key)?meta.source:value);
    for(const [name,iterations] of [['accepted','050'],['budget','1'],['held-out','50'],['degenerate','50'],['full-width','50']]) {
      const input=fs.readFileSync(path.join(dir,name+'-input.json'),'utf8');
      const actual=ftx.bundle_adjust(input,iterations),expected=fs.readFileSync(path.join(dir,name+'-native.json'),'utf8');
      assert.deepEqual(parse(actual),parse(expected),name+' complete original native bundle report');
      if(name==='full-width')assert.ok(actual.includes('"timestamp_us":18446744073709551615'));
    }
    const source=fs.readFileSync(path.join(dir,'accepted-input.json'),'utf8');
    for(const value of ['', '-1','0','101','1.5','50.0','NaN','4294967296','18446744073709551616'])assert.throws(()=>ftx.bundle_adjust(source,value),/iterations/);
    assert.throws(()=>ftx.bundle_adjust(' '.repeat(256*1024+1),'50'),/256 KiB/);
    assert.throws(()=>ftx.bundle_adjust('\ufeff'+source,'50'));
  });

test('compiled triangulation reproduces complete native reports and exact full-width frame identities',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_TRIANGULATION_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_TRIANGULATION_FIXTURES;
    const parse=text=>JSON.parse(text,(key,value,meta)=>key==='timestamp_us'?meta.source:value);
    for(const [name,hasNoise] of [['plain',false],['noise',true],['unavailable',true],['weak',false],['held-out',false],['full-width',true]]) {
      const read=name=>fs.readFileSync(path.join(dir,name),'utf8'),input=read(name+'-input.json'),noise=hasNoise?read(name+'-noise.json'):'';
      const actual=ftx.triangulate(input,noise),expected=read(name+'-native.json');
      assert.deepEqual(parse(actual),parse(expected),name+' full original native report');
      if(name==='full-width')assert.ok(actual.includes('"timestamp_us":18446744073709551615'));
    }
    const input=fs.readFileSync(path.join(dir,'plain-input.json'),'utf8');
    assert.throws(()=>ftx.triangulate(input,'{}'));
    assert.throws(()=>ftx.triangulate(input,' '.repeat(256*1024+1)),/256 KiB/);
    assert.throws(()=>ftx.triangulate('\ufeff'+input,''));
  });

test('compiled shared-lens triangulation reproduces complete native lens and click reports',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_TRIANGULATION_LENS_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_TRIANGULATION_LENS_FIXTURES;
    const read=name=>fs.readFileSync(path.join(dir,name),'utf8');
    const input=read('triangulation-lens-input.json'),noise=read('triangulation-click-noise.json'),lens=read('triangulation-lens-noise.json');
    const parse=text=>JSON.parse(text,(key,value,meta)=>key==='timestamp_us'?meta.source:value);
    for(const [click,name] of [['','triangulation-lens-result.json'],[noise,'triangulation-lens-click-result.json']]) {
      const actual=ftx.triangulate_with_lens_noise(input,click,lens);
      assert.deepEqual(parse(actual),parse(read(name)),name+' full original native report');
    }
    assert.deepEqual(parse(ftx.triangulate_with_lens_noise(input,noise,'')),parse(ftx.triangulate(input,noise)));
    assert.throws(()=>ftx.triangulate_with_lens_noise(input,'','{}'));
    assert.throws(()=>ftx.triangulate_with_lens_noise(input,'',' '.repeat(16*1024*1024+1)),/16 MiB/);
    assert.throws(()=>ftx.triangulate_with_lens_noise(input,'','\ufeff'+lens));
  });

test('compiled sheet-corner and shared-lens pose propagation reproduce complete native camera-noise reports',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_TRIANGULATION_CAMERA_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_TRIANGULATION_CAMERA_FIXTURES;
    const read=name=>fs.readFileSync(path.join(dir,name),'utf8');
    const input=read('camera-input.json'),click=read('click-noise.json'),lens=read('lens-noise.json'),sheet=read('sheet-noise.json');
    const parse=text=>JSON.parse(text,(key,value,meta)=>key==='timestamp_us'?meta.source:value);
    for(const [noise,lensNoise,name] of [['','','sheet-result.json'],[click,'','sheet-click-result.json'],['',lens,'lens-sheet-result.json'],[click,lens,'all-result.json']]) {
      const actual=ftx.triangulate_with_camera_noise(input,noise,lensNoise,sheet);
      assert.deepEqual(parse(actual),parse(read(name)),name+' complete original native camera-noise report');
    }
    assert.deepEqual(parse(ftx.triangulate_with_camera_noise(input,click,lens,'')),parse(ftx.triangulate_with_lens_noise(input,click,lens)));
    assert.deepEqual(parse(ftx.triangulate_with_camera_noise(input,click,'','')),parse(ftx.triangulate(input,click)));
    assert.throws(()=>ftx.triangulate_with_camera_noise(input,'','','{}'));
    assert.throws(()=>ftx.triangulate_with_camera_noise(input,'','',' '.repeat(16*1024*1024+1)),/16 MiB/);
    assert.throws(()=>ftx.triangulate_with_camera_noise(input,'','','\ufeff'+sheet));
  });

test('compiled shared reference scale reproduces native separate components through the actual worker',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_TRIANGULATION_CAMERA_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_TRIANGULATION_CAMERA_FIXTURES;
    const read=name=>fs.readFileSync(path.join(dir,name),'utf8');
    const input=read('camera-input.json'),click=read('click-noise.json'),lens=read('lens-noise.json'),
      sheet=read('sheet-noise.json'),scale=read('reference-scale-noise.json');
    const parse=text=>JSON.parse(text,(key,value,meta)=>key==='timestamp_us'?meta.source:value);
    for(const [noise,lensNoise,sheetNoise,name] of [
      ['','','','reference-scale-result.json'],[click,lens,sheet,'reference-scale-all-result.json']]) {
      const expected=read(name),actual=ftx.triangulate_with_reference_scale_noise(input,noise,lensNoise,sheetNoise,scale);
      assert.deepEqual(parse(actual),parse(expected),name+' complete original native report');
      const worker=await photoWorker({referenceScaleTriangulation:ftx.triangulate_with_reference_scale_noise});
      const result=await worker.send({request:31,op:'triangulate',input,noise,lensNoise,sheetNoise,referenceScaleNoise:scale});
      assert.equal(result.type,'result');assert.deepEqual(parse(result.report),parse(expected));
    }
    assert.deepEqual(parse(ftx.triangulate_with_reference_scale_noise(input,click,lens,sheet,'')),
      parse(ftx.triangulate_with_camera_noise(input,click,lens,sheet)));
    assert.throws(()=>ftx.triangulate_with_reference_scale_noise(input,'','','','{}'));
    assert.throws(()=>ftx.triangulate_with_reference_scale_noise(input,'','','',' '.repeat(16*1024*1024+1)),/16 MiB/);
    assert.throws(()=>ftx.triangulate_with_reference_scale_noise(input,'','','','\ufeff'+scale));
  });

test('compiled fresh Brown capture streams the exact native rectified PNGs and enables ordinary silhouette authoring',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_BODY_RECTIFICATION_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_BODY_RECTIFICATION_FIXTURES;
    const text=name=>fs.readFileSync(path.join(dir,name),'utf8'),bytes=name=>fs.readFileSync(path.join(dir,name));
    const sourceFile=name=>Object.assign(new Blob([bytes(name)]),{name});
    const manifest=text('manifest.json'),expected=JSON.parse(text('capture-result.json'));
    assert.equal(JSON.parse(manifest).rectify,true);assert.equal(expected.schema,'ftx-body-photo-capture-result/2');
    const worker=await photoWorker({bodyCaptureClass:ftx.WebBodyCapture});
    const result=await worker.send({request:9,op:'body-photo-capture',manifest,calibration:text('calibration.json'),sheet:text('sheet.json'),
      choices:text('choices.json'),modelFile:sourceFile('model.ftxbody'),images:JSON.parse(manifest).images.map(id=>({id,file:sourceFile(id)}))});
    assert.equal(result.type,'result',result.message);assert.deepEqual(JSON.parse(result.report),expected);
    assert.equal(expected.input,text('prepared.json'),'The generated request retains the exact native snapshot');
    const images=worker.sent.filter(message=>message.type==='body-capture-image');assert.equal(images.length,expected.frame_count);
    const targeted=JSON.parse(ftx.body_fit_targets(bytes('model.ftxbody'),expected.input,text('targets.json')));
    assert.equal(targeted.input,text('targeted.json'),'Explicit anatomical targets precede observation authoring');
    const observations=JSON.parse(ftx.body_fit_observations(bytes('model.ftxbody'),targeted.input,''));
    for(const [index,image] of images.entries()) {
      assert.deepEqual(image.image,expected.acquisition.frames[index].rectification.image);
      assert.deepEqual(Buffer.from(image.png),bytes(image.image.image_name),'Exact native/compiled corrected PNG bytes');
      assert.equal(observations.frames[index].silhouette_editable,true);
      assert.deepEqual(observations.frames[index].image_size_px,image.image.image_size_px);
      const review=observations.frames[index].image_review;
      const verified=new ftx.WebBodyFitImage(new Uint8Array(image.png),review);
      try {assert.equal(JSON.parse(verified.report()).source_image.image_sha256,image.image.image_sha256);assert.ok(verified.preview().byteLength);}
      finally {verified.free();}
      assert.throws(()=>new ftx.WebBodyFitImage(bytes(image.sourceImage),review),/SHA-256|hash|dimensions|image/i,'The raw acquisition cannot substitute for corrected pixels');
    }
  });

test('compiled WASM identifies an independently projected pinhole camera and rejects unsupported noise or altered held-out evidence',
  {skip:process.env.FTX_REAL_WASM!=='1'},async()=>{
    const ftx=await compiledPhotoBindings(),hash=text=>require('node:crypto').createHash('sha256').update(text).digest('hex');
    const controls=Array.from({length:20},(_,i)=>({id:`p${String(i).padStart(2,'0')}`,sheet_xz_m:[i%5*0.12-0.24,Math.floor(i/5)*0.12-0.18]}));
    // Independent analytic rotations/projective camera; no fitted WASM output generates input.
    const views=[[0.35,0.1],[-0.45,0.3],[0.2,-0.55],[-0.3,-0.25]].map(([a,b],i)=>({
      frame:{stream:'synthetic-lens',timestamp_us:(i+1)*200000},partition:i===3?'held_out':'fit',
      corners:controls.map(({id,sheet_xz_m:[x,z]},k)=>{
        const xx=Math.cos(b)*x+(i-1.5)*0.05, yy=-Math.cos(a)*z+Math.sin(a)*Math.sin(b)*x+0.015*i;
        const zz=-Math.sin(a)*z-Math.cos(a)*Math.sin(b)*x+1.2+0.08*i;
        return {id,pixel_px:[900*xx/zz+641,1100*yy/zz+463],partition:k===6||k===13?'held_out':'fit'};
      }),
    }));
    const input={schema:'ftx-camera-calibration-input/1',image_model:'pinhole_zero_skew',lens_id:'synthetic-pinhole',
      pinhole_evidence:'Independent analytic zero-skew projection without distortion',reference_evidence:'Synthetic 120 mm planar grid',
      image_size_px:[1280,960],rotation_cw_deg:0,controls,views};
    const source=' '+JSON.stringify(input)+'\n',noise=' '+JSON.stringify({schema:'ftx-calibration-corner-noise/1',sigma_px:0.2,
      evidence:'Explicit synthetic noise assumption for software checks',independence_evidence:'Independent synthetic fitting coordinates and views'})+'\n';
    const report=JSON.parse(ftx.camera_calibration(source,''));
    assert.equal(report.status,'ACCEPTED');assert.equal(report.input_sha256,hash(source));assert.equal(report.checks.length,4);
    assert.equal(report.conditional_uncertainty,undefined);assert.equal(report.corner_noise_input,undefined);
    assert.throws(()=>ftx.camera_calibration(source,noise),/Brown|brown5|uncertainty/i);
    for(const [key,expected] of [['focal_px',[900,1100]],['principal_px',[641,463]]]) {
      report.solution.intrinsics[key].forEach((v,i)=>assert.ok(Math.abs(v-expected[i])<1e-7));
    }
    const altered=structuredClone(input);altered.views[3].corners[6].pixel_px[0]+=20;
    const rejected=JSON.parse(ftx.camera_calibration(JSON.stringify(altered),''));
    assert.equal(rejected.status,'REJECTED');assert.equal(rejected.solution,null);assert.ok(rejected.flags.length>0);
  });

test('compiled WASM camera acquisition uses original ChArUco pixels and refuses image reuse',
  {skip:process.env.FTX_REAL_WASM!=='1'},async()=>{
    const ftx=await compiledPhotoBindings(),sheet=fs.readFileSync(path.join(root,'web/calibration/calib-sheet-letter.json'),'utf8');
    const bytes=fs.readFileSync(path.join(root,'web/calibration/calib-sheet-letter.png'));
    const manifest={schema:'ftx-camera-calibration-images/1',image_model:'pinhole_zero_skew',lens_id:'synthetic-board',
      pinhole_evidence:'Synthetic rendered board for acquisition refusal checks',reference_evidence:'Synthetic 22 mm board',
      image_size_px:[2550,3300],rotation_cw_deg:0,held_out_corner_ids:[0,6,28,34],
      views:['a.png','b.png','c.png','check.png'].map((image,i)=>({image,frame:{stream:'synthetic',timestamp_us:i*100000},partition:i===3?'held_out':'fit'}))};
    const builder=new ftx.WebCameraCalibration(JSON.stringify(manifest),sheet,'');
    try{
      assert.deepEqual(JSON.parse(builder.image_ids()),manifest.views.map(v=>v.image));
      assert.throws(()=>builder.finish(),/complete|missing|acquir|views/i);
      const receipt=JSON.parse(builder.add_image('a.png',bytes));
      assert.equal(receipt.corners_detected,35);assert.equal(receipt.held_out_corners,4);
      assert.throws(()=>builder.add_image('b.png',bytes),/duplicate|reuse/i);
      assert.throws(()=>builder.finish(),/complete|missing|acquir|views/i);
    }finally{builder.free();}
  });

test('compiled WASM uses every printable dictionary for photo measurement and camera acquisition',
  {skip:process.env.FTX_REAL_WASM!=='1'},async()=>{
    const ftx=await compiledPhotoBindings(),hash=bytes=>require('node:crypto').createHash('sha256').update(bytes).digest('hex');
    const names=JSON.parse(ftx.calibration_dictionaries());assert.equal(names.length,27);
    for(const name of names) {
      const board=new ftx.WebCalibrationSheet('letter',22,16,name);
      let photo,builder;
      try {
        const bytes=board.png(),source=board.sidecar(),sheet=JSON.parse(source),b=sheet.board;
        photo=ftx.WebPhoto.from_reference(bytes,source,'','{}');
        const report=JSON.parse(photo.report());assert.equal(report.ok,true,name);assert.equal(report.inliers,35,name);
        assert.equal(report.image_input.sha256,hash(bytes));
        assert.equal(report.image_input.charuco_detection.sheet_sha256,hash(source));
        assert.equal(report.image_input.charuco_detection.implementation.dictionary,name);
        const pixel=(x,y)=>[b.origin_px[0]-.5+x*b.size_px[0]/176,b.origin_px[1]-.5+y*b.size_px[1]/132];
        const measured=JSON.parse(photo.measure(JSON.stringify({across_back:[pixel(44,44),pixel(132,44)]}),'{}'));
        assert.ok(Math.abs(measured.records[0].value_mm-88)<.2,name);
        assert.equal(measured.records[0].provenance,'PHOTO_ESTIMATED');
        const manifest={schema:'ftx-camera-calibration-images/1',image_model:'pinhole_zero_skew',lens_id:'synthetic-board',
          pinhole_evidence:'Synthetic rendered board; no physical camera claim',reference_evidence:'Synthetic 22 mm squares',
          image_size_px:[2550,3300],rotation_cw_deg:0,held_out_corner_ids:[0,6,28,34],
          views:['a.png','b.png','c.png','check.png'].map((image,i)=>({image,frame:{stream:'synthetic',timestamp_us:i*100000},partition:i===3?'held_out':'fit'}))};
        builder=new ftx.WebCameraCalibration(JSON.stringify(manifest),source,'');
        const receipt=JSON.parse(builder.add_image('a.png',bytes));
        assert.equal(receipt.corners_detected,35,name);assert.equal(receipt.detector.dictionary,name);
        assert.throws(()=>builder.finish(),/complete|missing|acquir|views/i);
        const wrong=structuredClone(sheet);wrong.board.dictionary=name.startsWith('DICT_7X7_')?'DICT_5X5_50':'DICT_7X7_50';
        let rejected;
        try {rejected=ftx.WebPhoto.from_reference(bytes,JSON.stringify(wrong),'','{}');}
        catch(error) {assert.match(String(error),/ChArUco|marker|corner|scale/i);}
        if(rejected)try {
          assert.equal(JSON.parse(rejected.report()).ok,false,name);
          assert.throws(()=>rejected.measure(JSON.stringify({across_back:[pixel(44,44),pixel(132,44)]}),'{}'));
        } finally {rejected.free();}
      } finally {builder?.free();photo?.free();board.free();}
    }
  });

test('compiled WASM replays the complete native raster acquisition and accepted camera report',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_CAMERA_WEB_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(),dir=process.env.FTX_CAMERA_WEB_FIXTURES;
    const source=name=>fs.readFileSync(path.join(dir,name),'utf8');
    const manifest=source('manifest.json'),sheet=source('sheet.json'),expected=JSON.parse(source('report.json'));
    const builder=new ftx.WebCameraCalibration(manifest,sheet,'');
    try{
      for(const id of JSON.parse(builder.image_ids()))builder.add_image(id,fs.readFileSync(path.join(dir,id)));
      const actual=JSON.parse(builder.finish());assert.equal(actual.status,'ACCEPTED');assert.deepEqual(actual,expected);
      assert.equal(actual.image_acquisition.views.length,4);assert.equal(actual.input.views.filter(v=>v.partition==='held_out').length,1);
      assert.ok(actual.checks.every(view=>view.corners.some(c=>c.partition==='held_out')));
      assert.deepEqual(JSON.parse(builder.finish()),actual,'Repeated finish preserves the exact source observations');
    }finally{builder.free();}
  });

test('compiled WASM detects local ChArUco pixels and enforces calibrated capture assertions',
  {skip:process.env.FTX_REAL_WASM!=='1'},async()=>{
    const ftx=await compiledPhotoBindings(), bytes=fs.readFileSync(path.join(root,'web/calibration/calib-sheet-letter.png'));
    const sheet=fs.readFileSync(path.join(root,'web/calibration/calib-sheet-letter.json'),'utf8');
    const lens=JSON.stringify({schema:'ftx-photo-lens/1',lens_id:'synthetic-identity',image_size_px:[2550,3300],rotation_cw_deg:0,
      calibration_evidence:'Synthetic software fixture; not a real camera',intrinsics:{focal_px:[3000,3000],principal_px:[1275,1650]}});
    const capture='{"capture_lens_id":"synthetic-identity","rotation_cw_deg":0}';
    const photo=ftx.WebPhoto.from_reference(bytes,sheet,lens,capture);
    try{
      const report=JSON.parse(photo.report());assert.equal(report.ok,true);assert.equal(report.inliers,35);
      assert.equal(report.coordinate_source,'detected_charuco');assert.equal(report.lens_input.recomputed,false);
      assert.equal(report.image_input.charuco_detection.implementation.backend,'rust_charuco');
      const pixel=(x,y)=>[134.5+x*2079/176,93.5+y*1559/132];
      const result=JSON.parse(photo.measure(JSON.stringify({across_back:[pixel(44,44),pixel(132,44)]}),'{}'));
      assert.ok(Math.abs(result.records[0].value_mm-88)<0.2);assert.equal(result.records[0].provenance,'PHOTO_ESTIMATED');
      assert.deepEqual(result.photo.lens_input,report.lens_input);assert.ok(photo.preview().length>0);
    }finally{photo.free();}
    assert.throws(()=>ftx.WebPhoto.from_reference(bytes,sheet,lens,'{}'),/capture_lens_id/);
    assert.throws(()=>ftx.WebPhoto.from_reference(bytes,sheet,lens,capture.replace('identity','other')),/lens identifier/);
    assert.throws(()=>ftx.WebPhoto.from_reference(bytes,sheet,'',capture),/require a calibration/);
  });

test('compiled WASM retains native Brown calibration covariance and complete photo measurement results',
  {skip:process.env.FTX_REAL_WASM!=='1'||!process.env.FTX_PHOTO_WEB_FIXTURES},async()=>{
    const ftx=await compiledPhotoBindings(), dir=process.env.FTX_PHOTO_WEB_FIXTURES;
    const source=name=>fs.readFileSync(path.join(dir,`calibrated-${name}.json`),'utf8');
    const bytes=fs.readFileSync(path.join(dir,'calibrated-photo.png')),sheet=source('sheet'),lens=source('lens'),capture=source('capture');
    const saved=JSON.parse(lens),coordinates=structuredClone(saved.input),inline=coordinates.distortion_fit.corner_noise;
    delete coordinates.distortion_fit.corner_noise;
    const input=' '+JSON.stringify(coordinates)+'\n',noise=' '+JSON.stringify({schema:'ftx-calibration-corner-noise/1',
      sigma_px:inline.sigma_px,evidence:inline.evidence,independence_evidence:'Independent synthetic coordinates and views from the native Brown fixture'})+'\n';
    const identified=JSON.parse(ftx.camera_calibration(input,noise)),hash=text=>require('node:crypto').createHash('sha256').update(text).digest('hex');
    assert.equal(identified.status,'ACCEPTED');assert.equal(identified.input_sha256,hash(input));assert.equal(identified.corner_noise_input.sha256,hash(noise));
    assert.deepEqual(identified.solution,saved.solution);
    const uncertainty=identified.conditional_uncertainty,native=saved.uncertainty;
    assert.equal(uncertainty.status,'AVAILABLE');assert.deepEqual(uncertainty.flags,[]);assert.deepEqual(uncertainty.input,JSON.parse(noise));
    // Inline and separate noise retain different envelopes around the same marginalized estimate.
    assert.deepEqual(uncertainty.estimate,{intrinsics:native.intrinsics,covariance:native.covariance,
      sigma:native.standard_deviations,parameters:native.parameters,fitting_views:native.nuisance_parameters/6,
      fitting_scalar_observations:2*native.fit_corners});
    const photo=ftx.WebPhoto.from_reference(bytes,sheet,lens,capture);
    try{
      assert.deepEqual(JSON.parse(photo.report()),JSON.parse(source('scale')));
      const result=JSON.parse(photo.measure(source('points'),'{}'));
      assert.deepEqual(result,JSON.parse(source('measurements')));
      assert.ok(result.records[0].sigma_terms_mm.intrinsics>0);assert.equal(result.photo.lens_input.recomputed,true);
    }finally{photo.free();}
    const identifiedPhoto=ftx.WebPhoto.from_reference(bytes,sheet,JSON.stringify(identified),capture);
    try{
      const result=JSON.parse(identifiedPhoto.measure(source('points'),'{}'));
      assert.deepEqual(result.records,JSON.parse(source('measurements')).records);
      assert.equal(result.photo.lens_input.recomputed,true);
    }finally{identifiedPhoto.free();}
    const missing=JSON.parse(capture);delete missing.independent_calibration_evidence;
    assert.throws(()=>ftx.WebPhoto.from_reference(bytes,sheet,lens,JSON.stringify(missing)),/independent-calibration-evidence/);
    const reused=JSON.parse(lens);reused.image_acquisition={views:[{sha256:require('node:crypto').createHash('sha256').update(bytes).digest('hex')}]};
    assert.throws(()=>ftx.WebPhoto.from_reference(bytes,sheet,JSON.stringify(reused),capture),/reuses a calibration image/);
  });

// These values come from spec 02 A.5/D.5, not a report generated by this implementation.
function syntheticSectionSource(name,value,sigma,extra={}) {
  return {schema:'fabric-measurements/1',wearer:{label:'synthetic section test'},taken_on:null,
    records:[{name,value_mm:value,sigma_mm:sigma,provenance:'PHOTO_ESTIMATED',method:`synthetic ${name} view`}],
    fused:{},...extra};
}

test('compiled WASM photo sections reproduce the published girth and retain exact two-view sources through ordinary fusion',
  {skip:process.env.FTX_REAL_WASM!=='1'},async()=>{
    const ftx=await compiledPhotoBindings(),hash=text=>require('node:crypto').createHash('sha256').update(text).digest('hex');
    const front=' {\r\n"schema":"fabric-measurements/1","wearer":{"label":"synthetic section test"},"taken_on":"2026-10-01",'+
      '"records":[{"name":"waist_width","value_mm":160,"sigma_mm":4,"provenance":"PHOTO_ESTIMATED","method":"synthetic front view"}],'+
      '"fused":{"waist_width":{"value_mm":9999,"sigma_mm":0.001}},"source_integer":18446744073709551615,"source_float":1.0,"source_zero":-0.0\r\n}\r\n';
    const side=' '+JSON.stringify(syntheticSectionSource('waist_depth',130,5))+'\n';
    const options=' { "level":"waist", "same_wearer":true, "clothing_mm":-0.0 }\n';
    const raw=ftx.photo_section(front,side,options),result=JSON.parse(raw);
    assert.equal(result.girth_mm,484.2);assert.equal(result.sigma_mm,14.6);
    assert.deepEqual(result.sigma_terms_mm,{width:6.99,depth:7.87,k:10.05});
    assert.equal(result.schema,'fabric-measurements/1');assert.equal(result.records.length,1);
    assert.deepEqual(result.record,result.records[0]);assert.equal(result.record.provenance,'PHOTO_ESTIMATED');
    assert.equal(result.section_inputs.width.value_mm,160,'Original records override forged cached fusion');
    assert.equal(result.section_inputs.depth.value_mm,130);assert.equal(result.taken_on,null);
    assert.deepEqual(result.section_sources,{width:{text:front,sha256:hash(front)},depth:{text:side,sha256:hash(side)},
      depth_uses_width_source:false,options:{text:options,sha256:hash(options)}});
    assert.equal(ftx.photo_section(front,side,options),raw,'Identical sources and assumptions replay exactly');
    const body={mode:'tape',stature_cm:92,supplemental_same_wearer:true,supplemental_measurements:[raw]};
    const fused=JSON.parse(ftx.measurement_file(JSON.stringify(body),'2026-11-01'));
    assert.equal(fused.measurement_imports[0],raw);assert.equal(fused.taken_on,null);
    assert.equal(fused.fused.waist.primary_provenance,'PHOTO_ESTIMATED');
    assert.equal(fused.fused.waist.sources.find(s=>s.provenance==='PHOTO_ESTIMATED' && s.used).sigma_mm,14.6);
    // A derived girth supplies one estimate, not the other body evidence needed to draft a garment.
    assert.throws(()=>ftx.run(JSON.stringify({program:'zouave_trousers',body:{mode:'file',measurements:result}}),
      '2026-11-01','2026-11-01T12:00'),/missing measurement|stature/i);

    const combined=syntheticSectionSource('waist_width',166,4,{taken_on:'2026-10-02'});
    combined.records.push({...syntheticSectionSource('waist_depth',136,5).records[0]});
    const combinedText=JSON.stringify(combined),corrected=JSON.parse(ftx.photo_section(combinedText,'','{"clothing_mm":3}'));
    assert.equal(corrected.girth_mm,484.2);assert.equal(corrected.sigma_mm,14.6);assert.equal(corrected.taken_on,'2026-10-02');
    assert.equal(corrected.section_sources.depth,null);assert.equal(corrected.section_sources.depth_uses_width_source,true);
    assert.match(corrected.notes,/clothing offset/);
  });

test('compiled WASM photo section calibration remains a coefficient report with explicit uncertainty',
  {skip:process.env.FTX_REAL_WASM!=='1'},async()=>{
    const ftx=await compiledPhotoBindings();
    const source=syntheticSectionSource('chest_width',172,0.001);
    source.records.push(syntheticSectionSource('chest_depth',150,0.001).records[0]);
    const text=JSON.stringify(source),options='{"level":"chest","tape_girth_mm":560,"sigma_tape_mm":10}';
    const calibrated=JSON.parse(ftx.photo_section(text,'',options));
    assert.equal(calibrated.k_child,1.1058);assert.equal(calibrated.k_child_sigma,0.0197);
    assert.equal(calibrated.k_ratio,1.0335);assert.equal(calibrated.k_ratio_sigma,0.0185);
    for(const field of ['schema','record','records','readiness'])assert.equal(calibrated[field],undefined,field);
    assert.equal(calibrated.section_sources.options.text,options);
    assert.throws(()=>ftx.measurement_file(JSON.stringify({mode:'file',measurements:calibrated}),'2026-11-01'),/schema|records/);
    const estimated=JSON.parse(ftx.photo_section(text,'',JSON.stringify({level:'chest',
      k_ratio:calibrated.k_ratio,k_ratio_sigma:calibrated.k_ratio_sigma})));
    assert.ok(Math.abs(estimated.girth_mm-560)<0.2);assert.ok(estimated.sigma_mm>10);
    assert.equal(estimated.record.provenance,'PHOTO_ESTIMATED');assert.match(estimated.notes,/UNCERTAIN/);
  });

test('compiled WASM photo sections refuse missing consent, fabricated provenance, conflicting evidence and unsupported settings',
  {skip:process.env.FTX_REAL_WASM!=='1'},async()=>{
    const ftx=await compiledPhotoBindings(),front=syntheticSectionSource('waist_width',160,4),side=syntheticSectionSource('waist_depth',130,5);
    const run=(a=front,b=side,options={same_wearer:true})=>ftx.photo_section(JSON.stringify(a),JSON.stringify(b),JSON.stringify(options));
    for(const same_wearer of [undefined,false])assert.throws(()=>run(front,side,{same_wearer}),/same.wearer/i);
    assert.throws(()=>run(front,{...side,wearer:{label:'different synthetic wearer'}}),/wearer/i);
    for(const reference of [true,'demo',1])assert.throws(()=>run({...front,wearer:{...front.wearer,reference}}),/reference/i);
    for(const provenance of ['MODEL_FIT','CHART_PRIOR','MEASURED_TAPE']) {
      const changed=structuredClone(front);changed.records[0].provenance=provenance;
      assert.throws(()=>run(changed),/photo evidence|PHOTO_ESTIMATED|provenance/i);
    }
    const mixed=structuredClone(front);mixed.records.push({...mixed.records[0],provenance:'MODEL_FIT',method:'synthetic model'});
    assert.throws(()=>run(mixed),/photo evidence|PHOTO_ESTIMATED|provenance/i);
    const conflict=structuredClone(front);conflict.records.push({...conflict.records[0],value_mm:260,method:'second synthetic view'});
    assert.throws(()=>run(conflict),/remeasure|conflicting/i);
    assert.throws(()=>run({...front,records:[]}),/waist_width|no .*record/i);
    for(const changed of [{unexpected:true},{level:null},{clothing_mm:null},{k_ratio:0},{sigma_tape_mm:10},
      {tape_girth_mm:500,k:1},{tape_girth_mm:500,k_ratio:1},{tape_girth_mm:500,name:'waist'}]) {
      assert.throws(()=>run(front,side,{same_wearer:true,...changed}));
    }
    assert.throws(()=>ftx.photo_section('\ufeff'+JSON.stringify(front),JSON.stringify(side),'{"same_wearer":true}'));
    assert.throws(()=>ftx.photo_section(JSON.stringify(front),JSON.stringify(side),' '.repeat(256*1024+1)),/budget|256 KiB|exceeds/i);
  });

function bodyCaptureCatalogueReport(overrides={}) {
  const roots=['root_x_m','root_y_m','root_z_m','root_rx_rad','root_ry_rad','root_rz_rad'];
  return {schema:'ftx-body-capture-catalogue/1',body_fitted:false,model_sha256:'c'.repeat(64),catalogue:{
    shapes:[{name:'height',lower:0,upper:1,default_value:0.5,unit:'dimensionless'},
      {name:'local synthetic',lower:-1,upper:1,default_value:0,unit:'dimensionless'}],
    roots:roots.map((name,index)=>({name,lower:index<3?-1e6:-Math.PI,upper:index<3?1e6:Math.PI,default_value:0,unit:index<3?'m':'rad'})),
    joints:[{name:'synthetic elbow',index:1,parent_index:0,parent_name:'root'}],measurements:['stature','waist']},...overrides};
}
function bodyCaptureReport(overrides={}) {
  return {schema:'ftx-body-photo-capture-result/1',status:'CAPTURE_DRAFT',body_fitted:false,start_count:0,frame_count:2,
    input:' {\r\n"schema":"ftx-anny-body-fit-input/1","retained_identity":18446744073709551615,"evidence":"λ"\r\n}\r\n',
    input_sha256:'a'.repeat(64),model_sha256:'c'.repeat(64),acquisition:{frames:[{image:'front.png'},{image:'side.png'}]},...overrides};
}
function correctedCaptureFixture() {
  const outputs=['front.png','side.png'].map((sourceImage,index)=>{
    const rawHash=String(index+1).repeat(64),png=new Uint8Array([137,80,78,71,index,255]);
    const image={frame:{stream:'still-image:'+rawHash,timestamp_us:0},image_name:'rectified-'+rawHash+'.png',
      image_sha256:require('node:crypto').createHash('sha256').update(png).digest('hex'),image_size_px:[640,480],rotation_cw_deg:0};
    return {sourceImage,image,png:png.buffer,rawHash};
  });
  const frames=outputs.map(({sourceImage,image,rawHash})=>({image:sourceImage,image_sha256:rawHash,
    sheet_pose:{ok:true,held_out_points:4},rectification:{schema:'ftx-capture-rectification/1',image,
      source_image_size_px:[660,500],crop_origin_px:[10,10],image_size_px:image.image_size_px}}));
  return {outputs,report:bodyCaptureReport({schema:'ftx-body-photo-capture-result/2',acquisition:{frames}})};
}
async function completeCorrectedCapture(p,fixture=correctedCaptureFixture()) {
  p.e.bodyCaptureRectify.checked=true;p.e.bodyCaptureRectify.handlers.change();
  await p.e.bodyCaptureRun.onclick();const worker=p.current(),message=worker.messages[0];
  for(const output of fixture.outputs) await worker.emit({type:'body-capture-image',request:message.request,...output});
  await worker.emit({type:'result',request:message.request,report:JSON.stringify(fixture.report)});
  return {...fixture,worker,message};
}
function bodyCaptureRow(row) {
  const descend=node=>[node,...node.children.flatMap(descend)], all=descend(row);
  return {mode:all.find(node=>node.children.some(option=>option.value==='fit') && node.children.some(option=>option.value==='fixed')),
    field:name=>{const input=all.find(node=>node.id?.endsWith('-'+name));assert.ok(input,'capture field '+name);return input;}};
}
function fitCaptureRow(row,lower,upper) {
  const fields=bodyCaptureRow(row);fields.mode.value='fit';fields.mode.handlers.change();
  fields.field('lower').value=String(lower);fields.field('upper').value=String(upper);fields.field('upper').handlers.input();
}
async function selectBodyCapture(p) {
  if(!p.e.bodyFitModel.files.length)p.e.bodyFitModel.files=[file('original model','model.ftxbody')];
  await p.e.bodyCaptureCatalogue.onclick();const worker=p.current();
  assert.equal(worker.messages[0].op,'body-capture-catalogue');
  await worker.emit({type:'result',request:worker.messages[0].request,report:JSON.stringify(bodyCaptureCatalogueReport())});
  p.e.bodyCaptureImages.files=[file('front pixels','front.png'),file('side pixels','side.png')];
  p.e.bodyCaptureCalibration.files=[file(' { "source_timestamp_us":18446744073709551615,"calibration":"λ" }\r\n','camera.json')];
  p.e.bodyCaptureSheet.files=[file(' { "sheet":"original λ" }\r\n','sheet.json')];
  for(const [name,value] of Object.entries({Lens:'declared lens',Reference:'stationary board',Rotation:'0',OriginX:'0',OriginZ:'0.2',
    HeldOut:'0, 5, 10, 15',Stationary:'Synthetic upright flat stationary board evidence',Age:'5',Gender:'0.5',
    Scale:'Printed 40 mm squares checked independently',Evidence:'Same synthetic capture and wearer'}))p.e['bodyCapture'+name].value=value;
  p.e.bodyCaptureShapeName.value='height';p.e.bodyCaptureShapeName.handlers.change();p.e.bodyCaptureShapeAdd.onclick();
  fitCaptureRow(p.e.bodyCaptureShapes.children[0],0.1,0.9);fitCaptureRow(p.e.bodyCaptureRoots.children[0],-2,2);
  p.e.bodyCaptureImages.handlers.change();
  assert.equal(p.e.bodyCaptureRun.disabled,false);
}
async function completeBodyCapture(p,report=bodyCaptureReport()) {
  await p.e.bodyCaptureRun.onclick();const worker=p.current(),message=worker.messages[0];
  assert.equal(message.op,'body-photo-capture');
  const raw=typeof report==='string'?report:JSON.stringify(report);
  await worker.emit({type:'result',request:message.request,report:raw});return {worker,message,raw};
}
function captureLensFields(p,index=1) {
  const descend=node=>[node,...node.children.flatMap(descend)],all=descend(p.e.bodyCapturePhotoLenses.children[index]);
  return Object.fromEntries(['enabled','calibration','lens','rotation'].map(name=>[name,all.find(node=>node.id?.endsWith('-'+name))]));
}
function setCaptureLensOverride(p,index=1) {
  const fields=captureLensFields(p,index),raw=' {\r\n"calibration":"other lens λ","clock":18446744073709551615,"offset":-0.0\r\n}\r\n';
  fields.enabled.checked=true;fields.enabled.handlers.change();
  fields.calibration.files=[file(raw,'other-camera.json')];fields.lens.value='other lens <β>';
  fields.rotation.value='90';fields.rotation.handlers.change();return {...fields,raw};
}
function multiLensCaptureReport(message,corrected) {
  const manifest=JSON.parse(message.manifest),overrides=JSON.parse(message.calibrations);
  const hash=text=>require('node:crypto').createHash('sha256').update(text).digest('hex');
  const base=corrected?JSON.parse(JSON.stringify(corrected.report)):bodyCaptureReport();
  return {...base,schema:'ftx-body-photo-capture-result/3',frame_count:manifest.images.length,
    acquisition:{...base.acquisition,calibration_sha256:hash(message.calibration),
      calibration_overrides:overrides,calibration_overrides_json:message.calibrations,
      calibration_overrides_sha256:hash(message.calibrations),frames:manifest.images.map((image,index)=>{
        const override=overrides.overrides.find(row=>row.image===image),source=override || manifest;
        return {...base.acquisition.frames[index],image,calibration:{lens_id:source.lens_id,
          rotation_cw_deg:source.rotation_cw_deg,image_size_px:corrected?[660,500]:override?[480,640]:[640,480],
          calibration_sha256:hash(override?override.calibration_json:message.calibration),
          source:override?'image_override':'shared_default'}};
      })}};
}

test('multi-lens capture worker freezes exact calibration sources before sequential images and never falls back on refusal',async()=>{
  const order=[],raw=' {"source_clock":18446744073709551615,"offset":-0.0,"lens":"λ"}\r\n';
  const calibrations=' '+JSON.stringify({schema:'ftx-body-photo-calibrations/1',overrides:[
    {image:'side.png',lens_id:'side lens',rotation_cw_deg:90,calibration_json:raw}]})+'\r\n';
  let legacy=0,freed=0;
  class Capture {
    constructor(){legacy++;throw Error('The shared-lens constructor must not handle overrides');}
    static with_calibrations(manifest,calibration,sheet,overrides) {
      order.push('freeze lenses');assert.equal(calibration,raw);assert.equal(sheet,' exact sheet ');assert.equal(overrides,calibrations);
      assert.equal(JSON.parse(manifest).schema,'ftx-body-photo-capture/2');
      return {image_ids:()=>JSON.stringify(['front.png','side.png']),
        add_image:(id,bytes)=>{order.push('decode '+id);assert.ok(bytes.length);return JSON.stringify({image:id});},
        finish:(model,choices)=>{order.push('finish');assert.equal(new TextDecoder().decode(model),'model');assert.equal(choices,' exact choices ');return '{}';},
        free:()=>{freed++;}};
    }
  }
  const source=(id,text)=>({id,file:{size:text.length,arrayBuffer:async()=>{order.push('read '+id);return new TextEncoder().encode(text).buffer;}}});
  const request={request:1,op:'body-photo-capture',manifest:'{"schema":"ftx-body-photo-capture/2","images":["front.png","side.png"]}',
    calibration:raw,calibrations,sheet:' exact sheet ',choices:' exact choices ',
    modelFile:{size:5,arrayBuffer:async()=>{order.push('read model');return new TextEncoder().encode('model').buffer;}},
    images:[source('front.png','front'),source('side.png','side')]};
  const worker=await photoWorker({bodyCaptureClass:Capture});assert.equal((await worker.send(request)).type,'result');
  assert.deepEqual(order,['freeze lenses','read front.png','decode front.png','read side.png','decode side.png','read model','finish']);
  assert.equal(legacy,0);assert.equal(freed,1);
  class Missing {constructor(){legacy++;}}
  class Refused extends Missing {static with_calibrations(){throw Error('side.png: calibrated lens mismatch');}}
  for(const [bodyCaptureClass,overrides,reason] of [[Missing,calibrations,/missing independently calibrated/],
    [Refused,calibrations,/side.png: calibrated lens mismatch/],[Capture,null,/source documents/]]) {
    order.length=0;const failed=await photoWorker({bodyCaptureClass});
    const result=await failed.send({...request,calibrations:overrides});assert.equal(result.type,'error');
    assert.match(result.message,reason);assert.deepEqual(order,[]);assert.equal(legacy,0);
  }
});

test('multi-lens capture page preserves per-photo sources, exact replay downloads and the shared default',async()=>{
  for(const rectify of [false,true]) {
    const p=await photoPage();await selectBodyCapture(p);
    if(!rectify) {
      p.e.bodyCaptureImages.files=[file('front','__proto__'),file('side','<side & β>.png')];p.e.bodyCaptureImages.handlers.change();
      assert.equal(p.e.bodyCapturePhotoLenses.children[0].children[0].textContent,'__proto__');
      assert.equal(p.e.bodyCapturePhotoLenses.children[1].children[0].textContent,'<side & β>.png');
    }
    const fields=setCaptureLensOverride(p),calibration=p.e.bodyCaptureCalibration.files[0],read=calibration.arrayBuffer;
    p.e.bodyCaptureRectify.checked=rectify;p.e.bodyCaptureRectify.handlers.change();
    let release;calibration.arrayBuffer=()=>new Promise(resolve=>{release=resolve;});
    const running=p.e.bodyCaptureRun.onclick();
    fields.lens.value='changed without an input event';fields.rotation.value='180';fields.calibration.files=[file('{}','changed.json')];
    release(await read());await running;calibration.arrayBuffer=read;
    const worker=p.current(),message=worker.messages[0],manifest=JSON.parse(message.manifest);
    assert.equal(manifest.schema,'ftx-body-photo-capture/2');assert.equal(manifest.lens_id,'declared lens');assert.equal(manifest.rotation_cw_deg,0);
    assert.deepEqual(JSON.parse(message.calibrations),{schema:'ftx-body-photo-calibrations/1',overrides:[
      {image:p.e.bodyCaptureImages.files[1].name,lens_id:'other lens <β>',rotation_cw_deg:90,calibration_json:fields.raw}]});
    const corrected=rectify?correctedCaptureFixture():null;
    if(corrected)for(const output of corrected.outputs)await worker.emit({type:'body-capture-image',request:message.request,...output});
    const report=multiLensCaptureReport(message,corrected),raw=JSON.stringify(report);
    await worker.emit({type:'result',request:message.request,report:raw});assert.equal(p.e.bodyCaptureError.textContent,'');
    assert.equal(p.e.bodyTargetsLoad.disabled,false);assert.equal(p.e.bodyFitRun.disabled,true,'Acquisition never creates fitting starts');
    const downloads=new Map(p.e.bodyCaptureDownloads.children.map(link=>[link.download,p.urls.get(link.href)]));
    for(const [name,expected] of [['body-photo-manifest.json',message.manifest],['body-photo-choices.json',message.choices],
      ['body-photo-calibration.json',message.calibration],['body-photo-calibrations.json',message.calibrations],
      ['body-photo-calibration-override-1.json',fields.raw],['body-photo-sheet.json',message.sheet],
      ['body-fit-input-stills.json',report.input],['body-photo-capture.json',raw]]) {
      assert.equal(await downloads.get(name).text(),expected,name);
    }
    if(corrected)for(const output of corrected.outputs)assert.deepEqual(
      new Uint8Array(await downloads.get(output.image.image_name).arrayBuffer()),new Uint8Array(output.png));
    const descend=node=>[node,...node.children.flatMap(descend)];
    assert.equal(descend(p.e.bodyCapturePhotoLenses).some(node=>'innerHTML' in node),false);
    fields.enabled.checked=false;fields.enabled.handlers.change();assert.equal(p.e.bodyCaptureDownloads.children.length,0);
    assert.equal(p.urls.size,0);await p.e.bodyCaptureRun.onclick();const shared=p.current().messages[0];
    assert.equal(JSON.parse(shared.manifest).schema,'ftx-body-photo-capture/1');assert.equal(Object.hasOwn(shared,'calibrations'),false);
    p.e.bodyCaptureCancel.onclick();
  }
});

test('multi-lens capture edits cancel pending source reads and stale workers while image replacement clears overrides',async()=>{
  for(const stage of ['read','worker'])for(const change of ['lens','calibration','images','cancel']) {
    const p=await photoPage();await selectBodyCapture(p);const fields=setCaptureLensOverride(p);
    const previous=p.current();let release,started;
    const reading=new Promise(resolve=>{started=resolve;});
    if(stage==='read')fields.calibration.files[0].arrayBuffer=()=>{started();return new Promise(resolve=>{release=resolve;});};
    const running=p.e.bodyCaptureRun.onclick();if(stage==='read')await reading;else await running;
    const worker=p.current(),message=stage==='worker'?worker.messages[0]:null;
    if(change==='lens'){fields.lens.value='replacement';fields.lens.handlers.input();}
    else if(change==='calibration'){fields.calibration.files=[file('{}')];fields.calibration.handlers.change();}
    else if(change==='images'){p.e.bodyCaptureImages.files=p.e.bodyCaptureImages.files.map(image=>file('changed',image.name));p.e.bodyCaptureImages.handlers.change();}
    else p.e.bodyCaptureCancel.onclick();
    if(stage==='read'){release(new TextEncoder().encode(fields.raw).buffer);await running;assert.equal(p.current(),previous);}
    else {await worker.emit({type:'result',request:message.request,report:JSON.stringify(multiLensCaptureReport(message))});assert.equal(worker.dead,true);}
    assert.equal(p.e.bodyCaptureDownloads.children.length,0);assert.equal(p.urls.size,0);assert.equal(p.e.bodyPointsLoad.disabled,true);
    if(change==='images') {
      const replacement=captureLensFields(p);assert.equal(Boolean(replacement.enabled.checked),false);assert.equal(replacement.lens.value,'');
      fields.enabled.checked=true;fields.enabled.handlers.change();assert.equal(Boolean(replacement.enabled.checked),false);
    }
  }
});

test('multi-lens capture refuses incomplete overrides before reads and mismatched returned source bindings',async()=>{
  for(const invalid of ['calibration','lens','rotation','oversized','aggregate']) {
    const p=await photoPage();await selectBodyCapture(p);const fields=setCaptureLensOverride(p);let reads=0;
    p.e.bodyCaptureCalibration.files[0].arrayBuffer=async()=>{reads++;return new ArrayBuffer(0);};
    if(invalid==='calibration')fields.calibration.files=[];
    else if(invalid==='lens')fields.lens.value='β'.repeat(129);
    else if(invalid==='rotation')fields.rotation.value='';
    else fields.calibration.files=[{size:invalid==='oversized'?16*1024*1024+1:16*1024*1024,arrayBuffer:async()=>{reads++;return new ArrayBuffer(0);}}];
    await p.e.bodyCaptureRun.onclick();assert.equal(reads,0,invalid);assert.ok(p.e.bodyCaptureError.textContent,invalid);
    assert.equal(p.e.bodyCaptureDownloads.children.length,0);assert.equal(p.e.bodyTargetsLoad.disabled,true);
  }
  for(const invalid of ['original text','source content','lens','rotation','default substitution','legacy result']) {
    const p=await photoPage();await selectBodyCapture(p);setCaptureLensOverride(p);await p.e.bodyCaptureRun.onclick();
    const worker=p.current(),message=worker.messages[0],report=multiLensCaptureReport(message);
    if(invalid==='original text')report.acquisition.calibration_overrides_json+=' ';
    else if(invalid==='source content')report.acquisition.calibration_overrides.overrides[0].calibration_json+=' ';
    else if(invalid==='lens')report.acquisition.frames[1].calibration.lens_id='declared lens';
    else if(invalid==='rotation')report.acquisition.frames[1].calibration.rotation_cw_deg=0;
    else if(invalid==='default substitution')report.acquisition.frames[1].calibration.source='shared_default';
    else report.schema='ftx-body-photo-capture-result/1';
    await worker.emit({type:'result',request:message.request,report:JSON.stringify(report)});
    assert.ok(p.e.bodyCaptureError.textContent,invalid);assert.equal(p.e.bodyCaptureDownloads.children.length,0,invalid);
    assert.equal(p.e.bodyTargetsLoad.disabled,true,invalid);assert.equal(worker.dead,true,invalid);
  }
});

test('still-photo capture worker acquires source files sequentially, preserves declarations and frees native state',async()=>{
  const order=[],input=' { "original":18446744073709551615 }\r\n';
  let freed=0;
  class Capture {
    constructor(manifest,calibration,sheet){order.push('construct');assert.equal(calibration,input);assert.equal(sheet,' sheet bytes ');this.ids=JSON.parse(manifest).images;}
    image_ids(){return JSON.stringify(this.ids);}
    add_image(id,bytes){order.push('decode '+id);assert.ok(bytes.length);return JSON.stringify({image:id,sheet_pose:{ok:true}});}
    finish(model,choices){order.push('finish');assert.equal(new TextDecoder().decode(model),'model');assert.equal(choices,' exact choices ');return JSON.stringify(bodyCaptureReport());}
    free(){freed++;}
  }
  const source=(name,bytes)=>({id:name,file:{name,size:bytes.length,arrayBuffer:async()=>{order.push('read '+name);return new TextEncoder().encode(bytes).buffer;}}});
  const modelFile={size:5,arrayBuffer:async()=>{order.push('read model');return new TextEncoder().encode('model').buffer;}};
  const w=await photoWorker({bodyCaptureClass:Capture});
  const result=await w.send({request:41,op:'body-photo-capture',manifest:'{"images":["front.png","side.png"]}',
    calibration:input,sheet:' sheet bytes ',choices:' exact choices ',images:[source('front.png','front'),source('side.png','side')],modelFile});
  assert.equal(result.type,'result');assert.equal(JSON.parse(result.report).body_fitted,false);
  assert.deepEqual(order,['construct','read front.png','decode front.png','read side.png','decode side.png','read model','finish']);
  assert.equal(freed,1);assert.equal(w.sent.filter(message=>message.type==='body-capture-view').length,2);
  const catalogue=await photoWorker();await catalogue.send({request:1,op:'body-capture-catalogue',model:new Uint8Array([1,2]).buffer});
  assert.deepEqual(catalogue.calls[0],{kind:'body-capture-catalogue',model:[1,2]});
});

test('still-photo capture worker refuses stale APIs, mismatched sources and acquisition failures without reading later photos',async()=>{
  let reads=0,freed=0;
  const make=()=>({request:1,op:'body-photo-capture',manifest:'{"images":["front.png","side.png"]}',calibration:'{}',sheet:'{}',choices:'{}',
    modelFile:{size:1,arrayBuffer:async()=>{reads++;return new Uint8Array([3]).buffer;}},
    images:['front.png','side.png'].map(id=>({id,file:{size:1,arrayBuffer:async()=>{reads++;return new Uint8Array([1]).buffer;}}}))});
  class Refused {
    image_ids(){return '["front.png","side.png"]';}
    add_image(){throw Error('held-out board check failed');}
    finish(){throw Error('must not finish');}
    free(){freed++;}
  }
  let w=await photoWorker({bodyCaptureClass:Refused});let result=await w.send(make());
  assert.equal(result.type,'error');assert.match(result.message,/held-out/);assert.equal(reads,1);assert.equal(freed,1);
  class Mismatch extends Refused {image_ids(){return '["front.png","missing.png"]';}}
  reads=0;w=await photoWorker({bodyCaptureClass:Mismatch});result=await w.send(make());
  assert.match(result.message,/exactly/);assert.equal(reads,0);assert.equal(freed,2);
  w=await photoWorker({bodyCaptureClass:null});result=await w.send(make());
  assert.match(result.message,/Rebuild web\/pkg/);assert.equal(reads,0);
  w=await photoWorker({bodyCaptureCatalogue:null});result=await w.send({request:2,op:'body-capture-catalogue',model:new Uint8Array([1]).buffer});
  assert.match(result.message,/Rebuild web\/pkg/);
  const oversized=make();oversized.images[1].file.size=64*1024*1024+1;
  w=await photoWorker();result=await w.send(oversized);assert.equal(result.type,'error');assert.equal(reads,0);assert.equal(w.instances.length,0);
});

test('corrected capture worker drains each native PNG before reading another original and transfers only its exact bytes',async()=>{
  const fixture=correctedCaptureFixture(),order=[];let index=0,pending=false,freed=0;
  class Capture {
    image_ids(){return JSON.stringify(fixture.outputs.map(output=>output.sourceImage));}
    add_image(id,bytes){assert.equal(pending,false);assert.ok(bytes.byteLength);order.push('add '+id);pending=true;return JSON.stringify(fixture.report.acquisition.frames[index]);}
    take_image(){assert.equal(pending,true);order.push('take '+index);pending=false;
      const bytes=new Uint8Array(fixture.outputs[index++].png),storage=new Uint8Array(bytes.length+2);storage.set(bytes,1);return storage.subarray(1,-1);}
    finish(){assert.equal(pending,false);order.push('finish');return JSON.stringify(fixture.report);}
    free(){freed++;}
  }
  const w=await photoWorker({bodyCaptureClass:Capture});
  const result=await w.send({request:7,op:'body-photo-capture',manifest:JSON.stringify({images:['front.png','side.png'],rectify:true}),calibration:'{}',sheet:'{}',choices:'{}',
    modelFile:file('model'),images:fixture.outputs.map(output=>({id:output.sourceImage,file:{size:1,arrayBuffer:async()=>{
      order.push('read '+output.sourceImage);return new Uint8Array([1]).buffer;}}}))});
  assert.equal(result.type,'result');assert.equal(freed,1);
  assert.deepEqual(order,['read front.png','add front.png','take 0','read side.png','add side.png','take 1','finish']);
  const images=w.sent.filter(message=>message.type==='body-capture-image');assert.equal(images.length,2);
  for(const [i,image] of images.entries()) {
    assert.deepEqual(new Uint8Array(image.png),new Uint8Array(fixture.outputs[i].png));assert.deepEqual(image.image,fixture.outputs[i].image);
    assert.equal(image.sourceImage,fixture.outputs[i].sourceImage);
    const transfer=w.transfers[w.sent.indexOf(image)];assert.equal(transfer.length,1);assert.equal(transfer[0],image.png);
  }
});

test('corrected capture worker refuses a stale export or incomplete derived bytes without raw-pixel fallback',async()=>{
  const fixture=correctedCaptureFixture();let reads=0,freed=0;
  const request=()=>({request:1,op:'body-photo-capture',manifest:'{"images":["front.png","side.png"],"rectify":true}',calibration:'{}',sheet:'{}',choices:'{}',
    modelFile:file('model'),images:fixture.outputs.map(({sourceImage:id})=>({id,file:{size:1,arrayBuffer:async()=>{reads++;return new Uint8Array([1]).buffer;}}}))});
  class Old {
    image_ids(){return '["front.png","side.png"]';}
    add_image(){return JSON.stringify(fixture.report.acquisition.frames[0]);}
    finish(){throw Error('Incomplete capture must not finish');}
    free(){freed++;}
  }
  let w=await photoWorker({bodyCaptureClass:Old}),result=await w.send(request());
  assert.match(result.message,/Rebuild web\/pkg/);assert.equal(reads,0);assert.equal(freed,1);
  class Empty extends Old {take_image(){return new Uint8Array();}}
  w=await photoWorker({bodyCaptureClass:Empty});result=await w.send(request());
  assert.match(result.message,/corrected capture PNG/);assert.equal(reads,1);assert.equal(freed,2);
  assert.equal(w.sent.some(message=>message.type==='body-capture-image'),false);
  class RawReceipt extends Empty {add_image(){return '{"image":"front.png"}';}}
  w=await photoWorker({bodyCaptureClass:RawReceipt});result=await w.send(request());
  assert.match(result.message,/corrected capture image binding/);assert.equal(reads,2);assert.equal(freed,3);
  class Oversized extends Empty {add_image(){const receipt=structuredClone(fixture.report.acquisition.frames[0]);
    receipt.rectification.image.image_size_px=[4001,4000];return JSON.stringify(receipt);}}
  w=await photoWorker({bodyCaptureClass:Oversized});result=await w.send(request());
  assert.match(result.message,/corrected capture image binding/);assert.equal(w.sent.some(message=>message.type==='body-capture-image'),false);
  w=await photoWorker({bodyCaptureClass:Empty});const unchecked=request();unchecked.manifest='{"images":["front.png","side.png"]}';
  result=await w.send(unchecked);assert.match(result.message,/without the requested option/);
});

test('still-photo capture accepts a fixed pose without inventing a free root or joint',async()=>{
  const p=await photoPage();await selectBodyCapture(p);
  const root=bodyCaptureRow(p.e.bodyCaptureRoots.children[0]);
  root.mode.value='fixed';root.mode.handlers.change();root.field('value').value='0.125';root.field('value').handlers.input();
  p.e.bodyCaptureJointName.value='synthetic elbow';p.e.bodyCaptureJointName.handlers.change();p.e.bodyCaptureJointAdd.onclick();
  const joint=bodyCaptureRow(p.e.bodyCaptureJoints.children[0]);joint.mode.value='fixed';joint.mode.handlers.change();
  for(const [axis,value] of [['axisX','1'],['axisY','0'],['axisZ','0']])joint.field(axis).value=value;
  joint.field('value').value='-0.2';joint.field('value').handlers.input();
  const {message}=await completeBodyCapture(p);
  assert.equal(p.e.bodyCaptureError.textContent,'');
  const choices=JSON.parse(message.choices);
  assert.ok(choices.model.roots.every(control=>control.choice.mode==='fixed'));
  assert.equal(choices.model.roots[0].choice.value,0.125);
  assert.deepEqual(choices.model.joints,[{bone:'synthetic elbow',axis:[1,0,0],choice:{mode:'fixed',value:-0.2}}]);
  assert.deepEqual(choices.model.shapes,[{name:'height',choice:{mode:'fit',lower:0.1,upper:0.9}}]);
  root.field('value').value='0.25';root.field('value').handlers.input();
  assert.equal(p.e.bodyCaptureDownloads.children.length,0,'Changing fixed placement withdraws the old draft');
  assert.equal(p.e.bodyTargetsLoad.disabled,true);
});

test('still-photo capture page hands the exact generated draft to existing editors and never revives an old manual source',async()=>{
  const p=await photoPage();selectBodyFit(p,' old prepared input ');
  await selectBodyCapture(p);
  const input=bodyCaptureReport().input;
  const raw=JSON.stringify(bodyCaptureReport({acquisition:{calibration:{timestamp_us:'18446744073709551615'},frames:[]}}))
    .replace('"timestamp_us":"18446744073709551615"','"timestamp_us":18446744073709551615');
  const {message}=await completeBodyCapture(p,raw);
  assert.equal(message.calibration,' { "source_timestamp_us":18446744073709551615,"calibration":"λ" }\r\n');
  assert.equal(message.sheet,' { "sheet":"original λ" }\r\n');
  assert.equal(message.modelFile,p.e.bodyFitModel.files[0]);
  assert.equal(message.images[0].file,p.e.bodyCaptureImages.files[0]);
  assert.deepEqual(JSON.parse(message.manifest).held_out_corner_ids,[0,5,10,15]);
  assert.equal(Object.hasOwn(JSON.parse(message.manifest),'rectify'),false,'Unselected correction preserves the original manifest');
  const choices=JSON.parse(message.choices);
  assert.deepEqual(choices.model.shapes,[{name:'height',choice:{mode:'fit',lower:0.1,upper:0.9}}]);
  assert.equal(choices.model.roots.length,6);assert.deepEqual(choices.model.joints,[]);assert.deepEqual(choices.measurements,[]);
  assert.equal(p.e.bodyFitInput.files.length,0);assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyTargetsLoad.disabled,false);
  const links=p.e.bodyCaptureDownloads.children;
  assert.equal(await p.urls.get(links[0].href).text(),input);assert.equal(await p.urls.get(links[1].href).text(),raw);
  p.e.bodyStartsReset.onclick();assert.equal(p.e.bodyFitRun.disabled,true,'resetting edits retains the known empty draft');
  await p.e.bodyTargetsLoad.onclick();const target=p.current(),targetMessage=target.messages[0];
  assert.equal(targetMessage.op,'body-fit-targets');assert.equal(targetMessage.input,input);
  p.e.bodyCaptureOriginX.value='0.1';p.e.bodyCaptureOriginX.handlers.input();
  assert.equal(target.dead,true);assert.equal(p.e.bodyFitInput.files.length,0);
  assert.equal(p.e.bodyTargetsLoad.disabled,true);assert.equal(p.e.bodyFitRun.disabled,true);assert.equal(p.e.bodyCaptureDownloads.children.length,0);
  await target.emit({type:'result',request:targetMessage.request,report:JSON.stringify(bodyTargetsReport({input,start_count:0,target_count:0}))});
  assert.equal(p.e.bodyTargetsFrame.hidden,true,'late editor reply cannot revive the discarded draft');
});

test('corrected capture page retains exact PNG downloads and automatically verifies derived pixels for observation and start review',async()=>{
  const p=await photoPage({decode:async()=>({width:640,height:480,close(){}})});await selectBodyCapture(p);
  const fixture=await completeCorrectedCapture(p),{message,report,outputs}=fixture;
  assert.equal(p.e.bodyCaptureError.textContent,'');assert.equal(JSON.parse(message.manifest).rectify,true);
  assert.equal(message.images[0].file,p.e.bodyCaptureImages.files[0],'The acquisition keeps the original upload');
  assert.match(p.e.bodyCaptureStatus.textContent,/cropped views/);
  const downloads=new Map(p.e.bodyCaptureDownloads.children.map(link=>[link.download,p.urls.get(link.href)]));
  assert.equal(await downloads.get('body-fit-input-stills.json').text(),report.input);
  assert.equal(await downloads.get('body-photo-capture.json').text(),JSON.stringify(report));
  for(const output of outputs) assert.deepEqual(new Uint8Array(await downloads.get(output.image.image_name).arrayBuffer()),new Uint8Array(output.png));
  for(const [name,expected] of [['body-photo-manifest.json',message.manifest],['body-photo-choices.json',message.choices],
    ['body-photo-calibration.json',message.calibration],['body-photo-sheet.json',message.sheet]]) assert.equal(await downloads.get(name).text(),expected);
  const frames=bodyPointsReport().frames.map((frame,index)=>({...frame,image_name:outputs[index].image.image_name,rotation_cw_deg:0,
    image_review:JSON.stringify({source_image:outputs[index].image}),keypoints:[]}));
  await loadBodyPoints(p,{frames});assert.equal(p.e.bodyPointsImage.files.length,0);
  assert.equal(p.e.bodyPointsImageRun.disabled,false);assert.equal(p.e.bodySilhouetteAdd.disabled,false);
  await p.e.bodyPointsImageRun.onclick();let image=p.current();
  assert.deepEqual(new Uint8Array(image.messages[0].image),new Uint8Array(outputs[0].png));
  await image.emit(observationImageResult(image.messages[0].request));assert.equal(p.e.bodyPointsCanvas.hidden,false);
  p.e.bodyPointsImage.files=[p.e.bodyCaptureImages.files[0]];p.e.bodyPointsImage.handlers.change();
  await p.e.bodyPointsImageRun.onclick();image=p.current();assert.equal(new TextDecoder().decode(image.messages[0].image),'front pixels');
  await image.emit({type:'error',request:image.messages[0].request,message:'capture image SHA-256 mismatch'});
  assert.match(p.e.bodyPointsImageStatus.textContent,/refused.*SHA-256/);assert.equal(p.e.bodyPointsCanvas.hidden,true,'Raw pixels never masquerade as the corrected view');
  assert.equal(await downloads.get('body-fit-input-stills.json').text(),report.input);
  p.e.bodyPointsImageClear.onclick();await p.e.bodyFitStartRun.onclick();const review=p.current();
  assert.equal(review.messages[0].op,'review-body-fit-start');
  await review.emit({type:'result',request:review.messages[0].request,report:JSON.stringify(bodyStartFrameReport({source_image:outputs[0].image,rotation_cw_deg:0}))});
  assert.equal(p.e.bodyFitReviewImage.files.length,0);assert.equal(p.e.bodyFitReviewImageRun.disabled,false);
  await p.e.bodyFitReviewImageRun.onclick();image=p.current();
  assert.deepEqual(new Uint8Array(image.messages[0].image),new Uint8Array(outputs[0].png));
  await image.emit({type:'result',request:image.messages[0].request,preview:new Uint8Array([8,5,3]),report:'{}'});
  assert.match(p.e.bodyFitReviewImageStatus.textContent,/Verified capture photograph: rectified-/);
});

test('corrected capture page refuses missing, duplicated, mismatched and unrequested output images atomically',async()=>{
  for(const failure of ['missing','duplicate','wrong-name','wrong-report','oversized-view','empty','unrequested']) {
    const p=await photoPage();await selectBodyCapture(p);const fixture=correctedCaptureFixture();
    p.e.bodyCaptureRectify.checked=failure!=='unrequested';p.e.bodyCaptureRectify.handlers.change();
    await p.e.bodyCaptureRun.onclick();const worker=p.current(),request=worker.messages[0].request;
    const first={type:'body-capture-image',request,...fixture.outputs[0]};
    if(failure==='wrong-name')first.image={...first.image,image_name:'front.png'};
    if(failure==='oversized-view')first.image={...first.image,image_size_px:[4001,4000]};
    if(failure==='empty')first.png=new ArrayBuffer(0);
    await worker.emit(first);
    if(failure==='duplicate')await worker.emit(first);
    if(failure!=='missing')await worker.emit({type:'body-capture-image',request,...fixture.outputs[1]});
    if(failure==='wrong-report')fixture.report.acquisition.frames[0].rectification.image.image_sha256='f'.repeat(64);
    await worker.emit({type:'result',request,report:JSON.stringify(fixture.report)});
    assert.ok(p.e.bodyCaptureError.textContent,failure);assert.equal(p.e.bodyCaptureDownloads.children.length,0,failure);
    assert.equal(p.e.bodyTargetsLoad.disabled,true,failure);assert.equal(p.e.bodyPointsLoad.disabled,true,failure);assert.equal(worker.dead,true,failure);
  }
});

test('corrected capture source changes and cancellation discard pending PNGs, drafts and late image previews',async()=>{
  const changes=[p=>p.e.bodyCaptureCancel.onclick(),p=>p.e.bodyCaptureImages.handlers.change(),
    p=>{p.e.bodyCaptureRectify.checked=false;p.e.bodyCaptureRectify.handlers.change();},p=>p.e.bodyCaptureClear.onclick(),p=>p.windowEvents.pagehide()];
  for(const change of changes) {
    const p=await photoPage();await selectBodyCapture(p);const fixture=correctedCaptureFixture();
    p.e.bodyCaptureRectify.checked=true;p.e.bodyCaptureRectify.handlers.change();await p.e.bodyCaptureRun.onclick();
    const old=p.current(),request=old.messages[0].request;
    await old.emit({type:'body-capture-image',request,...fixture.outputs[0]});change(p);
    await old.emit({type:'body-capture-image',request,...fixture.outputs[1]});
    await old.emit({type:'result',request,report:JSON.stringify(fixture.report)});
    assert.equal(old.dead,true);assert.equal(p.urls.size,0);assert.equal(p.e.bodyPointsLoad.disabled,true);
  }
  const p=await photoPage();await selectBodyCapture(p);const fixture=await completeCorrectedCapture(p);
  const frames=bodyPointsReport().frames.map((frame,i)=>({...frame,image_name:fixture.outputs[i].image.image_name,
    image_review:JSON.stringify({source_image:fixture.outputs[i].image})}));
  await loadBodyPoints(p,{frames});await p.e.bodyPointsImageRun.onclick();const stale=p.current();
  p.e.bodyCaptureRectify.checked=false;p.e.bodyCaptureRectify.handlers.change();
  await stale.emit(observationImageResult(stale.messages[0].request));
  assert.equal(stale.dead,true);assert.equal(p.e.bodyPointsCanvas.hidden,true);assert.equal(p.e.bodyCaptureDownloads.children.length,0);
  assert.equal(p.e.bodyPointsImageRun.disabled,true);assert.equal(p.e.bodyTargetsLoad.disabled,true);assert.equal(p.urls.size,0);
});

test('still-photo capture page requires explicit bounds and validates budgets before reading calibration or photographs',async()=>{
  const p=await photoPage();await selectBodyCapture(p);
  let reads=0;p.e.bodyCaptureCalibration.files=[{size:2,arrayBuffer:async()=>{reads++;return new TextEncoder().encode('{}').buffer;}}];
  p.e.bodyCaptureAge.value='';await p.e.bodyCaptureRun.onclick();assert.equal(reads,0);assert.match(p.e.bodyCaptureError.textContent,/age/);
  p.e.bodyCaptureAge.value='5';const shape=bodyCaptureRow(p.e.bodyCaptureShapes.children[0]);shape.mode.value='fixed';shape.field('value').value='0.5';
  await p.e.bodyCaptureRun.onclick();assert.equal(reads,0);assert.match(p.e.bodyCaptureError.textContent,/fitted/);
  fitCaptureRow(p.e.bodyCaptureShapes.children[0],0.1,0.9);
  p.e.bodyCaptureHeldOut.value='0,0';await p.e.bodyCaptureRun.onclick();assert.equal(reads,0);assert.match(p.e.bodyCaptureError.textContent,/unique/);
  p.e.bodyCaptureHeldOut.value='0,5';await p.e.bodyCaptureRun.onclick();assert.equal(reads,0);assert.match(p.e.bodyCaptureError.textContent,/at least four/);
  p.e.bodyCaptureHeldOut.value='0,5,10,15';p.e.bodyCaptureImages.files[1]={name:'side.png',size:64*1024*1024+1,arrayBuffer:async()=>{reads++;}};
  await p.e.bodyCaptureRun.onclick();assert.equal(reads,0);assert.match(p.e.bodyCaptureError.textContent,/64 MiB/);
  p.e.bodyCaptureImages.files[1]=file('side','front.png');await p.e.bodyCaptureRun.onclick();assert.equal(reads,0);assert.match(p.e.bodyCaptureError.textContent,/distinct/);
  p.e.bodyCaptureImages.files[1]=file('side','side.png');
  p.e.bodyCaptureJointName.value='synthetic elbow';p.e.bodyCaptureJointName.handlers.change();p.e.bodyCaptureJointAdd.onclick();
  const joint=bodyCaptureRow(p.e.bodyCaptureJoints.children[0]);joint.mode.value='fit';joint.field('lower').value='-1';joint.field('upper').value='1';
  await p.e.bodyCaptureRun.onclick();assert.equal(reads,0);assert.match(p.e.bodyCaptureError.textContent,/axis x/);
});

test('still-photo capture page cancels pending source reads, stale workers and source changes before accepting drafts',async()=>{
  for(const change of ['cancel','photo','model','manual']) {
    const p=await photoPage();await selectBodyCapture(p);
    let release;p.e.bodyCaptureCalibration.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{release=resolve;})}];
    const before=p.workers.length, pending=p.e.bodyCaptureRun.onclick();
    if(change==='cancel')p.e.bodyCaptureCancel.onclick();
    if(change==='photo')p.e.bodyCaptureImages.handlers.change();
    if(change==='model')p.e.bodyFitModel.handlers.change();
    if(change==='manual'){p.e.bodyFitInput.files=[file(' new prepared source ')];p.e.bodyFitInput.handlers.change();}
    release(new TextEncoder().encode('{}').buffer);await pending;
    assert.equal(p.workers.length,before,change);assert.equal(p.e.bodyCaptureDownloads.children.length,0,change);
  }
  const p=await photoPage();await selectBodyCapture(p);await p.e.bodyCaptureRun.onclick();
  const old=p.current(),request=old.messages[0].request;
  p.e.bodyCaptureCalibration.handlers.change();
  await old.emit({type:'result',request,report:JSON.stringify(bodyCaptureReport())});
  assert.equal(old.dead,true);assert.equal(p.e.bodyCaptureDownloads.children.length,0);assert.equal(p.e.bodyTargetsLoad.disabled,true);
  await completeBodyCapture(p,bodyCaptureReport({body_fitted:true}));
  assert.match(p.e.bodyCaptureError.textContent,/complete source-bound/);assert.equal(p.e.bodyTargetsLoad.disabled,true);
});

test('still-photo capture catalogue is bound to the selected model and cancelled model reads cannot publish controls',async()=>{
  const p=await photoPage();let release;
  p.e.bodyFitModel.files=[{size:1,arrayBuffer:()=>new Promise(resolve=>{release=resolve;})}];
  const pending=p.e.bodyCaptureCatalogue.onclick();
  p.e.bodyFitModel.files=[file('replacement model')];p.e.bodyFitModel.handlers.change();
  release(new Uint8Array([1]).buffer);await pending;
  assert.equal(p.workers.length,0);assert.equal(p.e.bodyCaptureEditor.hidden,true);
  await p.e.bodyCaptureCatalogue.onclick();const old=p.current();
  p.e.bodyFitModel.handlers.change();
  await old.emit({type:'result',request:old.messages[0].request,report:JSON.stringify(bodyCaptureCatalogueReport())});
  assert.equal(p.e.bodyCaptureEditor.hidden,true);assert.equal(p.e.bodyCaptureRun.disabled,true);
  await p.e.bodyCaptureCatalogue.onclick();const current=p.current();
  await current.emit({type:'result',request:current.messages[0].request,report:JSON.stringify(bodyCaptureCatalogueReport({schema:'wrong'}))});
  assert.match(p.e.bodyCaptureError.textContent,/catalogue/);assert.equal(p.e.bodyCaptureEditor.hidden,true);
});

function addCaptureTape(p,name,values={}) {
  p.e.bodyCaptureMeasurementName.value=name;p.e.bodyCaptureMeasurementName.handlers.change();
  p.e.bodyCaptureMeasurementAdd.onclick();
  const row=p.e.bodyCaptureMeasurements.children.at(-1), fields=bodyCaptureRow(row);
  const defaults={value_mm:'950',sigma_mm:'3',evidence:' Independent synthetic tape λ; defined rest-body length. ',partition:'fit'};
  for(const [key,value] of Object.entries({...defaults,...values})) {
    const input=fields.field(key);input.value=value;input.handlers[key==='partition'?'change':'input']();
  }
  return {row,fields};
}
test('still-photo tape controls retain independent FIT and CHECK observations in native metre units',async()=>{
  const p=await photoPage();await selectBodyCapture(p);
  assert.deepEqual(p.e.bodyCaptureMeasurementName.children.slice(1).map(option=>option.value),['stature','waist']);
  const stature=addCaptureTape(p,'stature'),waist=addCaptureTape(p,'waist',{
    value_mm:'520',sigma_mm:'2.5',evidence:'Held-out synthetic waist tape; kept out of fitting.',partition:'held_out'});
  assert.deepEqual(p.e.bodyCaptureMeasurementName.children.map(option=>option.value),['']);
  const {message}=await completeBodyCapture(p),choices=JSON.parse(message.choices);
  assert.deepEqual(choices.measurements,[
    {name:'stature',value_m:0.95,sigma_m:0.003,evidence:stature.fields.field('evidence').value,partition:'fit'},
    {name:'waist',value_m:0.52,sigma_m:0.0025,evidence:waist.fields.field('evidence').value,partition:'held_out'}]);
  assert.equal(choices.model_sha256,'c'.repeat(64));
  assert.equal(p.e.bodyFitRun.disabled,true,'Tape constraints alone do not create a fitted body or starts');
  assert.equal(p.e.bodyFitWorkbench.disabled,true);
  // Removing one declaration keeps the other and permits its exact name to be selected again.
  waist.row.children.find(element=>element.textContent==='Remove waist').onclick();
  assert.equal(p.e.bodyCaptureMeasurements.children.length,1);
  assert.deepEqual(p.e.bodyCaptureMeasurementName.children.map(option=>option.value),['','waist']);
  assert.equal(stature.fields.field('value_mm').value,'950');
  assert.equal(p.e.bodyCaptureDownloads.children.length,0);
  const again=await completeBodyCapture(p);
  assert.deepEqual(JSON.parse(again.message.choices).measurements,[choices.measurements[0]]);
});
test('still-photo tape inputs require positive values, native uncertainty bounds, evidence and an explicit role before source reads',async()=>{
  const p=await photoPage();await selectBodyCapture(p);
  const {fields}=addCaptureTape(p,'stature');
  let reads=0;p.e.bodyCaptureCalibration.files=[{size:2,arrayBuffer:async()=>{reads++;return new TextEncoder().encode('{}').buffer;}}];
  const baseline={value_mm:'950',sigma_mm:'3',evidence:'Independent synthetic stature tape',partition:'fit'};
  for(const [key,value,pattern] of [
    ['value_mm','',/finite/],['value_mm','0',/positive/],['value_mm','-1',/positive/],
    ['value_mm','1e309',/finite/],['value_mm','1e-323',/positive/],
    ['sigma_mm','0.0009',/uncertainty/],['sigma_mm','1001',/uncertainty/],['sigma_mm','NaN',/finite/],
    ['evidence','  ',/evidence/],['evidence','λ'.repeat(2049),/4096 UTF-8 bytes/],
    ['evidence','not\0valid',/evidence/],['partition','',/FIT or CHECK/],['partition','check',/FIT or CHECK/]
  ]) {
    for(const [name,original] of Object.entries(baseline))fields.field(name).value=original;
    fields.field(key).value=value;fields.field(key).handlers[key==='partition'?'change':'input']();
    await p.e.bodyCaptureRun.onclick();
    assert.equal(reads,0,key+' '+value.slice(0,20));assert.match(p.e.bodyCaptureError.textContent,pattern);
  }
  for(const [name,original] of Object.entries(baseline))fields.field(name).value=original;
  for(const [sigma,expected] of [['0.001',0.000001],['1000',1]]) {
    fields.field('sigma_mm').value=sigma;fields.field('sigma_mm').handlers.input();
    await p.e.bodyCaptureRun.onclick();
    assert.equal(JSON.parse(p.current().messages[0].choices).measurements[0].sigma_m,expected);
    p.e.bodyCaptureCancel.onclick();
  }
  assert.equal(reads,2);
});
test('still-photo tape changes withdraw generated drafts and cancel delayed reads and stale workers',async()=>{
  for(const key of ['value_mm','sigma_mm','evidence','partition']) {
    const p=await photoPage();await selectBodyCapture(p);const {fields}=addCaptureTape(p,'stature');
    const {worker,message}=await completeBodyCapture(p);
    assert.equal(p.e.bodyTargetsLoad.disabled,false);
    fields.field(key).value=key==='partition'?'held_out':key==='evidence'?'Rechecked independent source':'4';
    fields.field(key).handlers[key==='partition'?'change':'input']();
    assert.equal(p.e.bodyTargetsLoad.disabled,true,key);assert.equal(p.e.bodyFitRun.disabled,true,key);
    assert.equal(p.e.bodyCaptureDownloads.children.length,0,key);
    await worker.emit({type:'result',request:message.request,report:JSON.stringify(bodyCaptureReport())});
    assert.equal(p.e.bodyCaptureDownloads.children.length,0,key);
  }
  const p=await photoPage();await selectBodyCapture(p);const {fields}=addCaptureTape(p,'stature');
  let release;p.e.bodyCaptureCalibration.files=[{size:2,arrayBuffer:()=>new Promise(resolve=>{release=resolve;})}];
  const before=p.workers.length,pending=p.e.bodyCaptureRun.onclick();
  for(const key of ['value_mm','sigma_mm','evidence','partition'])assert.equal(fields.field(key).disabled,true);
  fields.field('evidence').value='Changed during acquisition';fields.field('evidence').handlers.input();
  release(new TextEncoder().encode('{}').buffer);await pending;
  assert.equal(p.workers.length,before);assert.equal(p.e.bodyCaptureDownloads.children.length,0);
  assert.equal(fields.field('evidence').disabled,false);
  p.e.bodyCaptureCalibration.handlers.cancel();
  assert.equal(fields.field('evidence').value,'Changed during acquisition','Cancelled file choice retains current declarations');
  p.e.bodyFitModel.files=[file('replacement','other.ftxbody')];p.e.bodyFitModel.handlers.change();
  assert.equal(p.e.bodyCaptureMeasurements.children.length,0);assert.equal(p.e.bodyCaptureMeasurementAdd.disabled,true);
});
test('still-photo tape choices follow the checked catalogue and bound distinct declarations to 32',async()=>{
  const p=await photoPage();p.e.bodyFitModel.files=[file('model')];
  const catalogue=bodyCaptureCatalogueReport();
  catalogue.catalogue.measurements=Array.from({length:33},(_,i)=>'synthetic-length-'+i);
  await p.e.bodyCaptureCatalogue.onclick();const worker=p.current();
  await worker.emit({type:'result',request:worker.messages[0].request,report:JSON.stringify(catalogue)});
  p.e.bodyCaptureMeasurementName.value='unavailable';p.e.bodyCaptureMeasurementAdd.onclick();
  assert.equal(p.e.bodyCaptureMeasurements.children.length,0);
  for(const name of catalogue.catalogue.measurements) {
    p.e.bodyCaptureMeasurementName.value=name;p.e.bodyCaptureMeasurementName.handlers.change();p.e.bodyCaptureMeasurementAdd.onclick();
  }
  assert.equal(p.e.bodyCaptureMeasurements.children.length,32);assert.equal(p.e.bodyCaptureMeasurementAdd.disabled,true);
  p.e.bodyCaptureMeasurementName.value='synthetic-length-0';p.e.bodyCaptureMeasurementAdd.onclick();
  assert.equal(p.e.bodyCaptureMeasurements.children.length,32);
  p.e.bodyCaptureMeasurements.children[0].children.find(element=>element.textContent==='Remove synthetic-length-0').onclick();
  p.e.bodyCaptureMeasurementName.value='synthetic-length-32';p.e.bodyCaptureMeasurementName.handlers.change();
  assert.equal(p.e.bodyCaptureMeasurementAdd.disabled,false);
  p.e.bodyCaptureMeasurementAdd.onclick();assert.equal(p.e.bodyCaptureMeasurements.children.length,32);
  for(const names of [['stature','stature'],[' '],[null],['λ'.repeat(2049)]]) {
    await p.e.bodyCaptureCatalogue.onclick();const current=p.current(),invalid=bodyCaptureCatalogueReport();
    invalid.catalogue.measurements=names;
    await current.emit({type:'result',request:current.messages[0].request,report:JSON.stringify(invalid)});
    assert.match(p.e.bodyCaptureError.textContent,/invalid tape measurement names/);
    assert.equal(p.e.bodyCaptureEditor.hidden,true);
  }
});
test('blank photo uncertainty inputs serialize as null rather than zero and refuse draft save',async()=>{
  const p=await photoPage();p.select();await p.analyze();
  p.e.points.value='{"across_back":[[30,40],[80,40]]}';
  p.e.depth.value='';p.e.level.value='  ';
  await p.e.measure.onclick();
  const sent=JSON.parse(p.current().messages[0].options);
  assert.equal(sent.depth_offset_mm,null);
  assert.equal(sent.sheet_level_sigma_deg,null);
  p.e.cancel.onclick();
  p.e.saveDraft.onclick();
  assert.equal(p.e.draftDownloads.children.length,0);
  assert.match(p.e.error.textContent,/finite measurement settings/);
});

test('body-start editor authors and releases per-frame fixed poses with explicit reconciliation, refusals and invalidation',async()=>{
  const findById=(root,id)=>{
    if(!root) return null;
    if(root.id===id) return root;
    for(const child of root.children || []){const found=findById(child,id);if(found)return found;}
    return null;
  };
  const p=await photoPage();selectBodyFit(p);
  const view=await loadBodyStarts(p);
  assert.equal(p.e.bodyStartsFixedSection.hidden,false);
  assert.equal(p.e.bodyStartsReconcile.disabled,true);
  assert.match(p.e.bodyStartsReconcileStatus.textContent,/No per-frame fixed pose constraints prescribed/);

  // Establish an accepted fit and workbench handoff so we prove fixed-pose edits withdraw both.
  await p.e.bodyFitRun.onclick();
  let w=p.current();
  await w.emit({type:'result',request:w.messages[0].request,report:JSON.stringify(bodyFitReport())});
  p.e.bodyFitWorkbench.onclick();
  const popup=p.popups[0];

  // Prescribe Frame 1 root_x_m = 0.25 (Start 1 has 0.1, Start 2 has 0.2 -> 2 mismatches).
  const toggle0=findById(p.e.bodyStartsFixedPoses,'bodyFixed-toggle-0-0');
  assert.equal(toggle0.checked,false);
  toggle0.checked=true;toggle0.handlers.change();
  // Toggling fixed pose withdraws fit results, handoff and downloads.
  assert.equal(p.e.bodyFitResult.hidden,true);assert.equal(p.e.bodyFitWorkbench.disabled,true);assert.equal(p.urls.size,0);
  p.windowEvents.message({origin:'https://unit.invalid',source:popup.target,
    data:{type:'ftx-body-fit-sources-ready',token:new URL(popup.url).searchParams.get('bodyFitImport')}});
  assert.equal(popup.messages[0].data.type,'ftx-body-fit-sources-cancelled');

  // Fixed value initialized from Start 1 (0.1); Start 2 still has 0.2 -> 1 mismatch detected.
  const val0=findById(p.e.bodyStartsFixedPoses,'bodyFixed-value-0-0');
  const ev0=findById(p.e.bodyStartsFixedPoses,'bodyFixed-evidence-0');
  assert.equal(val0.value,'0.1');assert.equal(val0.disabled,false);assert.equal(ev0.disabled,false);
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').disabled,true);
  assert.equal(p.e.bodyStartsReconcile.disabled,false);
  assert.match(p.e.bodyStartsReconcileStatus.textContent,/1 start pose coordinate\(s\) disagree/);

  // Change fixed value to 0.25 -> now both starts disagree (2 mismatches).
  val0.value='0.25';val0.handlers.input();
  assert.match(p.e.bodyStartsReconcileStatus.textContent,/2 start pose coordinate\(s\) disagree/);

  // Applying with blank evidence refuses before worker creation.
  let workersBefore=p.workers.length;
  await p.e.bodyStartsApply.onclick();
  assert.equal(p.workers.length,workersBefore);
  assert.match(p.e.bodyStartsError.textContent,/explicit fixed-pose evidence/);

  // Supply evidence but do NOT reconcile starts yet -> refuses unreconciled disagreement before worker creation.
  ev0.value='Floor tape mark on Frame 1';ev0.handlers.input();
  await p.e.bodyStartsApply.onclick();
  assert.equal(p.workers.length,workersBefore);
  assert.match(p.e.bodyStartsError.textContent,/reconcile all starts explicitly/);

  // Boundary value refuses reconciliation, disables button, and midpoint preserves the start's existing coordinate.
  val0.value='3';val0.handlers.input();
  assert.equal(p.e.bodyStartsReconcile.disabled,true);
  assert.match(p.e.bodyStartsReconcileStatus.textContent,/strictly inside declared bounds/);
  p.e.bodyStartsMidpoint.onclick();
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').value,'0.1');
  assert.equal(bodyStartField(p,'bodyStart-pose-1-0').value,'0');
  bodyStartField(p,'bodyStart-pose-1-0').value='0.2';bodyStartField(p,'bodyStart-pose-1-0').handlers.input();
  await p.e.bodyStartsApply.onclick();
  assert.equal(p.workers.length,workersBefore);
  assert.match(p.e.bodyStartsError.textContent,/strictly between/);

  // Restore valid 0.25 and click explicit reconcile button -> updates all starts while keeping free coordinates untouched.
  const val0AfterMid=findById(p.e.bodyStartsFixedPoses,'bodyFixed-value-0-0');
  val0AfterMid.value='0.25';val0AfterMid.handlers.input();
  assert.equal(p.e.bodyStartsReconcile.disabled,false);
  p.e.bodyStartsReconcile.onclick();
  assert.equal(p.e.bodyStartsReconcile.disabled,true);
  assert.match(p.e.bodyStartsReconcileStatus.textContent,/All starts agree/);
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').value,'0.25');
  assert.equal(bodyStartField(p,'bodyStart-pose-1-0').value,'0.2');

  // Apply -> sends exact { input_sha256, model_sha256, starts, fixed_poses } payload.
  await p.e.bodyStartsApply.onclick();
  w=p.current();const msg=w.messages[0], sent=JSON.parse(msg.edits);
  assert.equal(sent.input_sha256,view.input_sha256);assert.equal(sent.model_sha256,view.model_sha256);
  assert.deepEqual(sent.fixed_poses,[
    {frame_index:0,fixed_pose:{values:{root_x_m:0.25},evidence:'Floor tape mark on Frame 1'}},
    {frame_index:1,fixed_pose:null},
  ]);
  assert.deepEqual(sent.starts.map(s=>s.poses[0].values[0]),[0.25,0.25]);
  assert.deepEqual(sent.starts.map(s=>s.poses[1].values[0]),[0.2,0.25]);

  // Tampered worker responses (mismatched evidence or >4096-byte evidence) are rejected fail-closed.
  const tamperedFrames=JSON.parse(JSON.stringify(view.frames));
  tamperedFrames[0].fixed_pose={values:{root_x_m:0.25},evidence:'tampered evidence'};
  await w.emit({type:'result',request:msg.request,report:JSON.stringify({...view,
    input:'{"tampered":true}',input_sha256:'b'.repeat(64),starts:sent.starts,frames:tamperedFrames})});
  assert.match(p.e.bodyStartsError.textContent,/controls or frames/);
  assert.equal(p.urls.size,0);
  await p.e.bodyStartsApply.onclick();
  w=p.current();const msgLong=w.messages[0];
  const oversizedFrames=JSON.parse(JSON.stringify(view.frames));
  oversizedFrames[0].fixed_pose={values:{root_x_m:0.25},evidence:'x'.repeat(4097)};
  await w.emit({type:'result',request:msgLong.request,report:JSON.stringify({...view,
    input:'{"oversized":true}',input_sha256:'b'.repeat(64),starts:sent.starts,frames:oversizedFrames})});
  assert.match(p.e.bodyStartsError.textContent,/invalid fixed pose controls/);
  assert.equal(p.urls.size,0);

  // Genuine worker response succeeds and locks Frame 1 pose control.
  await p.e.bodyStartsApply.onclick();
  w=p.current();const msg2=w.messages[0];
  const appliedFrames=JSON.parse(JSON.stringify(view.frames));
  appliedFrames[0].fixed_pose={values:{root_x_m:0.25},evidence:'Floor tape mark on Frame 1'};
  const appliedInput='{"authored_fixed_pose":true,"timestamp_us":18446744073709551615}\n';
  await w.emit({type:'result',request:msg2.request,report:JSON.stringify({...view,
    input:appliedInput,input_sha256:'c'.repeat(64),starts:sent.starts,frames:appliedFrames})});
  assert.equal(p.e.bodyStartsError.textContent,'');
  assert.equal(p.e.bodyFitRun.disabled,false);
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').disabled,true);
  assert.equal(await p.urls.get(p.e.bodyStartsDownloads.children[0].href).text(),appliedInput);

  // Cancel restores previous applied fixed poses after pending release.
  const releaseBtn=findById(p.e.bodyStartsFixedPoses,'bodyFixed-release-0');
  assert.equal(releaseBtn.disabled,false);
  releaseBtn.onclick();
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').disabled,false);
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').value,'0.25');
  p.e.bodyStartsCancel.onclick();
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').disabled,true);
  assert.equal(findById(p.e.bodyStartsFixedPoses,'bodyFixed-toggle-0-0').checked,true);

  // Actually release Frame 1 fixed pose and apply -> sends fixed_pose: null and unlocks control.
  findById(p.e.bodyStartsFixedPoses,'bodyFixed-release-0').onclick();
  await p.e.bodyStartsApply.onclick();
  w=p.current();const relMsg=w.messages[0], relSent=JSON.parse(relMsg.edits);
  assert.deepEqual(relSent.fixed_poses,[{frame_index:0,fixed_pose:null},{frame_index:1,fixed_pose:null}]);
  const releasedInput='{"released_fixed_pose":true}\n';
  await w.emit({type:'result',request:relMsg.request,report:JSON.stringify({...view,
    original_input_sha256:'c'.repeat(64),input:releasedInput,input_sha256:'d'.repeat(64),
    starts:relSent.starts,frames:view.frames})});
  assert.equal(p.e.bodyStartsError.textContent,'');
  assert.equal(bodyStartField(p,'bodyStart-pose-0-0').disabled,false);

  // Zero-start draft can prescribe and apply per-frame fixed pose constraints while keeping preview/fit disabled.
  const p0=await photoPage();selectBodyFit(p0);
  const v0=await loadBodyStarts(p0,{starts:[]});
  assert.equal(p0.e.bodyStartsApply.disabled,true);
  const t0=findById(p0.e.bodyStartsFixedPoses,'bodyFixed-toggle-0-0');
  t0.checked=true;t0.handlers.change();
  const fv0=findById(p0.e.bodyStartsFixedPoses,'bodyFixed-value-0-0');
  const fe0=findById(p0.e.bodyStartsFixedPoses,'bodyFixed-evidence-0');
  fv0.value='0.35';fv0.handlers.input();
  fe0.value='Calibration mark on zero-start draft';fe0.handlers.input();
  assert.equal(p0.e.bodyStartsApply.disabled,false);
  await p0.e.bodyStartsApply.onclick();
  const w0=p0.current(), m0=w0.messages[0], e0=JSON.parse(m0.edits);
  assert.deepEqual(e0.starts,[]);
  assert.deepEqual(e0.fixed_poses,[
    {frame_index:0,fixed_pose:{values:{root_x_m:0.35},evidence:'Calibration mark on zero-start draft'}},
    {frame_index:1,fixed_pose:null},
  ]);
  const f0=JSON.parse(JSON.stringify(v0.frames));
  f0[0].fixed_pose={values:{root_x_m:0.35},evidence:'Calibration mark on zero-start draft'};
  await w0.emit({type:'result',request:m0.request,report:JSON.stringify({...v0,
    input:'{"zero_start_fixed":true}\n',input_sha256:'e'.repeat(64),starts:[],frames:f0})});
  assert.equal(p0.e.bodyStartsError.textContent,'');
  assert.equal(p0.e.bodyFitStartRun.disabled,true);assert.equal(p0.e.bodyFitRun.disabled,true);
  // Adding a blank start now pre-populates the authored fixed pose coordinate automatically.
  p0.e.bodyStartsAdd.onclick();
  assert.equal(bodyStartField(p0,'bodyStart-pose-0-0').value,'0.35');
  assert.equal(bodyStartField(p0,'bodyStart-pose-0-0').disabled,true);
});

test('body fit summary, start preview and accepted frame review surface per-frame fixed poses and refuse tampered fixed_pose payloads', async () => {
  const p=await photoPage();selectBodyFit(p);
  // Start preview with fixed_pose annotates fixed controls + evidence and rejects mismatched/oversized fixed_pose.
  await p.e.bodyFitStartRun.onclick();
  let w=p.current(), msg=w.messages[0];
  const baseStartReview={
    schema:'ftx-body-start-frame-review/1',status:'INITIALIZATION_REVIEW',body_fitted:false,
    start_index:0,start_count:2,frame_index:0,frame_count:2,frame_label:'synthetic @ 0 us',
    image_size_px:[100,80],rotation_cw_deg:0,projection_kind:'straight_edges',
    shape_parameters:[{name:'height',lower:0,upper:1,unit:'dimensionless'}],shape_values:[0.5],
    pose_parameters:[{name:'root_x_m',lower:-3,upper:3,unit:'m'},{name:'joint:arm',lower:-1.5,upper:1.5,unit:'rad'}],
    pose_values:[0.25,0.1],keypoints:[],triangles:[[0,1,2]],projected_vertices_px:[[10,10],[20,10],[15,20]],
    unprojectable_vertices:0,mesh_obj:'v 0 0 0\n',diagnostics:[],
    no_claim:'Initialization preview only.'
  };
  await w.emit({type:'result',request:msg.request,report:JSON.stringify({
    ...baseStartReview,
    fixed_pose:{values:{root_x_m:0.25},evidence:'Floor tape mark on Frame 1'},
  })});
  assert.equal(p.e.bodyFitReviewError.textContent,'');
  assert.match(p.e.bodyFitReviewParameters.textContent,/root_x_m: 0\.25 m \(-3 < value < 3\) \[FIXED — caller assumption\]/);
  assert.doesNotMatch(p.e.bodyFitReviewParameters.textContent,/joint:arm:.*\[FIXED/);
  assert.match(p.e.bodyFitReviewParameters.textContent,/Evidence: Floor tape mark on Frame 1/);

  // Tampered start preview where fixed_pose disagrees with pose_values refuses fail-closed.
  await p.e.bodyFitStartRun.onclick();
  w=p.current();msg=w.messages[0];
  await w.emit({type:'result',request:msg.request,report:JSON.stringify({
    ...baseStartReview,
    fixed_pose:{values:{root_x_m:0.5},evidence:'Mismatched start value'},
  })});
  assert.match(p.e.bodyFitReviewError.textContent,/invalid fixed pose controls/);

  // Accepted fit summary surfaces per-frame fixed poses + zero-spread-by-constraint notice, and accepted frame review surfaces fixed_pose.
  await p.e.bodyFitRun.onclick();
  w=p.current();msg=w.messages[0];
  const fitDoc=bodyFitReport();
  fitDoc.input.frames[0].fixed_pose={values:{root_x_m:0.25},evidence:'Floor tape mark on Frame 1'};
  await w.emit({type:'result',request:msg.request,report:JSON.stringify(fitDoc)});
  assert.match(p.e.bodyFitSummary.textContent,/Prescribed fixed pose constraints on 1 frame\(s\): Frame 1 \(root_x_m; evidence: Floor tape mark on Frame 1\); zero spread on fixed controls is by constraint, not inferred precision\./);

  await p.e.bodyFitReviewRun.onclick();
  w=p.current();msg=w.messages[0];
  const baseFrameReview=bodyFrameReport();
  await w.emit({type:'result',request:msg.request,report:JSON.stringify({
    ...baseFrameReview,
    fixed_pose:{values:{root_x_m:0.25},evidence:'Floor tape mark on Frame 1'},
  })});
  assert.equal(p.e.bodyFitReviewError.textContent,'');
  assert.match(p.e.bodyFitReviewSummary.textContent,/Fixed pose controls on this frame: root_x_m=0\.25 \(evidence: Floor tape mark on Frame 1; caller assumption, not measured precision\)\./);

  // Tampered accepted frame review with oversized fixed_pose evidence refuses fail-closed.
  await p.e.bodyFitReviewRun.onclick();
  w=p.current();msg=w.messages[0];
  await w.emit({type:'result',request:msg.request,report:JSON.stringify({
    ...baseFrameReview,
    fixed_pose:{values:{root_x_m:0.25},evidence:'x'.repeat(4097)},
  })});
  assert.match(p.e.bodyFitReviewError.textContent,/invalid fixed pose controls/);

  // Tampered fit report with blank fixed_pose evidence refuses fail-closed.
  await p.e.bodyFitRun.onclick();
  w=p.current();msg=w.messages[0];
  const badFitDoc=bodyFitReport();
  badFitDoc.input.frames[0].fixed_pose={values:{root_x_m:0.25},evidence:'   '};
  await w.emit({type:'result',request:msg.request,report:JSON.stringify(badFitDoc)});
  assert.match(p.e.bodyFitError.textContent,/invalid fixed pose controls/);
  assert.equal(p.e.bodyFitResult.hidden,true);
});
