// Unit checks of the actual page/worker modules with explicit DOM/WASM doubles.
// This is NOT a browser-rendering or WASM-execution test.
// node --experimental-vm-modules --test tools/check_trace_frontend.cjs
require('./check_materials_frontend.cjs');
require('./check_material_study_builder.cjs');
require('./check_design_worst_case_frontend.cjs');
require('./check_stock_job_frontend.cjs');
require('./check_compression_frontend.cjs');
require('./check_photo_frontend.cjs');
require('./check_video_masks_frontend.cjs');
require('./check_body_draft_worker.cjs');
const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const root = path.resolve(__dirname, '..');
const read = n => fs.readFileSync(path.join(root, 'web', n), 'utf8');

async function workerModule({ rejectLoad = false, failFiles = false } = {}) {
  const sent = [], instances = [], reviews = [];
  class WebTrace {
    constructor(bytes) {
      if (bytes[0] === 0) throw Error('bad source');
      this.freed = false; instances.push(this);
    }
    free() { assert.equal(this.freed, false); this.freed = true; }
    review(names) {
      assert.equal(this.freed, false);
      JSON.parse(names);
      const r = { freed: false,
        report: () => JSON.stringify({ scale_status: 'UNSCALED' }),
        names: () => JSON.stringify(['pattern.json']),
        file: () => { if (failFiles) throw Error('file failure'); return new Uint8Array([1, 2]); },
        zip: () => new Uint8Array([3, 4]),
        free: () => { assert.equal(r.freed, false); r.freed = true; }
      }; reviews.push(r); return r;
    }
  }
  const context = vm.createContext({ Uint8Array, JSON, Error, URL, self: {}, postMessage: m => sent.push(m) });
  const imports = new vm.SyntheticModule(['default', 'WebTrace'], function () {
    this.setExport('default', () => rejectLoad ? Promise.reject(Error('load failure')) : Promise.resolve());
    this.setExport('WebTrace', WebTrace);
  }, { context });
  const module = new vm.SourceTextModule(read('trace-worker.js'), {
    context,
    initializeImportMeta: meta => { meta.url = 'https://unit.invalid/trace-worker.js'; },
  });
  await module.link(() => imports); await module.evaluate();
  const send = async data => { await context.self.onmessage({ data }); return sent.at(-1); };
  return { send, sent, instances, reviews };
}

test('worker transfers complete products and frees temporary reviews', async () => {
  const w = await workerModule();
  const r = await w.send({ type: 'trace', request: 7, bytes: new Uint8Array([1]), options: '{}' });
  assert.equal(r.type, 'result'); assert.equal(r.request, 7);
  assert.deepEqual([...r.files[0].bytes], [1, 2]);
  assert.equal(w.reviews[0].freed, true); assert.equal(w.instances[0].freed, false);
});
test('failed replacement destroys the old source; failed edits preserve the original', async () => {
  const w = await workerModule();
  await w.send({ type: 'trace', bytes: new Uint8Array([1]), options: '{}' });
  assert.equal((await w.send({ type: 'review', names: '{', targets: '[]', labels: '[]' })).type, 'error');
  assert.equal(w.instances[0].freed, false);
  assert.equal((await w.send({ type: 'trace', bytes: new Uint8Array([0]), options: '{}' })).type, 'error');
  assert.equal(w.instances[0].freed, true);
  assert.match((await w.send({ type: 'review' })).message, /Trace the selected image first/);
});
test('failed file materialization frees both initial review and candidate', async () => {
  const w = await workerModule({ failFiles: true });
  assert.equal((await w.send({ type: 'trace', bytes: new Uint8Array([1]), options: '{}' })).type, 'error');
  assert.equal(w.instances[0].freed, true); assert.equal(w.reviews[0].freed, true);
});
test('initialization rejection is visible without any user request', async () => {
  const w = await workerModule({ rejectLoad: true });
  await w.send({ type: 'trace' });
  assert.ok(w.sent.some(m => m.type === 'loadError'));
  assert.ok(!w.sent.some(m => m.type === 'ready' || m.type === 'result'));
});

class Element {
  constructor() { this._value = ''; this.files = []; this.children = []; this.handlers = {}; this.checked = false; }
  get value() { return this._value; }
  set value(v) { this._value=this.type==='textarea'?v.replace(/\r\n?/g,'\n'):v; if(this.type==='file' && v==='')this.files=[]; }
  get childElementCount() { return this.children.length; }
  addEventListener(name, fn) { this.handlers[name] = fn; }
  append(...items) { this.children.push(...items); }
  replaceChildren(...items) { this.children = items; }
}
async function pageModule() {
  const elements = Object.fromEntries([...read('trace.html').matchAll(/id="([^"]+)"/g)].map(m => [m[1], new Element()]));
  const source = ['image', 'mask', 'channel', 'threshold', 'invert', 'stroke', 'area', 'crop', 'dashes',
    'erase', 'bg', 'close', 'open', 'cornerDeg', 'softDeg', 'simplify', 'smooth'].map(k => elements[k]);
  for (const id of ['image', 'mask']) elements[id].type = 'file';
  for (const id of ['crop', 'erase', 'bg']) elements[id].type = 'text';
  for (const id of ['stroke', 'area', 'close', 'open', 'cornerDeg', 'softDeg', 'simplify', 'smooth']) elements[id].type = 'number';
  const edits = ['names', 'targets', 'labels'].map(k => elements[k]);
  edits.forEach(e=>{e.type='textarea';});if(elements.draftFile)elements.draftFile.type='file';
  Object.assign(elements.channel, { value: 'auto' });
  elements.threshold.value = 'otsu'; elements.invert.value = 'auto'; elements.area.value = '0.01';
  elements.names.value = '{}'; elements.targets.value = elements.labels.value = '[]';
  const workers = [], live = new Set(), blobs = new Map(), events={},popups=[]; let next = 0,popupBlocked=false;
  class Worker {
    constructor() { this.messages = []; this.dead = false; workers.push(this); }
    postMessage(message) { assert.equal(this.dead, false); this.messages.push(message); }
    terminate() { this.dead = true; }
    emit(message) { this.onmessage({ data: message }); }
  }
  class LocalURL extends URL {}
  LocalURL.createObjectURL = blob => { const id = `blob:${++next}`; live.add(id);blobs.set(id,blob);return id; };
  LocalURL.revokeObjectURL = id => { assert.equal(live.delete(id), true);blobs.delete(id); };
  const pageLocation = { href: 'https://unit.invalid/trace.html?blank=1' };
  const context = vm.createContext({ Worker, URL: LocalURL, Blob, TextEncoder, TextDecoder, Uint8Array, JSON, Number,
    location: pageLocation,
    crypto:{getRandomValues:a=>{a.fill(popups.length+1);return a;}},
    document: {
      getElementById: id => { assert.ok(elements[id], `missing HTML id ${id}`); return elements[id]; },
      querySelectorAll: q => q.startsWith('#source') ? source : edits,
      createElement: () => new Element(),
    }, window: { location: pageLocation, addEventListener:(name,fn)=>{events[name]=fn;},open:(url,target)=>{
      if(popupBlocked)return null;
      const child={url,target,messages:[],postMessage(m,origin){this.messages.push({data:m,origin});}};popups.push(child);return child;
    } }
  });
  const module = new vm.SourceTextModule(read('trace-page.js'), {
    context, initializeImportMeta: m => { m.url = 'https://unit.invalid/trace-page.js'; }
  });
  await module.link(() => { throw Error('unexpected page import'); }); await module.evaluate();
  const current = () => workers.at(-1);
  const select = () => {
    elements.image.files = [{ size: 2, arrayBuffer: async () => new Uint8Array([1, 2]).buffer }];
    elements.image.handlers.change(); current().emit({ type: 'ready' });
  };
  const result = request => ({ type: 'result', request,
    report: { source_sha256:'a'.repeat(64),scale_status: 'UNSCALED', audit: { summary: { ok: false } },
      pieces: [{ id: '<tag>', edges: ['e1'], vertices: ['c1'] }], no_claim: 'review only' },
    files: [{ name: 'pattern.json', bytes: new Uint8Array([1, 2]) }]
  });
  const trace=async()=>{await elements.trace.onclick();current().emit(result(current().messages.at(-1).request));};
  return { e: elements, workers, current, select, result, live,blobs,trace,events,popups,blockPopups:()=>{popupBlocked=true;} };
}

for(const [button,destination] of [['openPattern','index.html'],['openMaterials','materials.html']])
test(`trace ${button} handoff sends only current review to its same-origin requesting window`,async()=>{
  const p=await pageModule();assert.ok(p.e[button],'Continue traced pattern without download/reupload');p.select();
  const prepare=async()=>{
    await p.trace();
    if(button==='openMaterials') {
      assert.equal(p.e.openMaterials.disabled,true,'Unscaled traces keep ordinary Pattern Workbench review');
      const count=p.popups.length;p.e.openMaterials.onclick();assert.equal(p.popups.length,count);
      p.e.apply.onclick();const message=p.result(p.current().messages.at(-1).request);
      message.report.scale_status='FITTED';p.current().emit(message);assert.equal(p.e.openMaterials.disabled,false);
    }
  };
  await prepare();
  p.e[button].onclick();const child=p.popups[0],token=new URL(child.url).searchParams.get('traceImport');
  assert.equal(new URL(child.url).pathname,'/'+destination);
  assert.equal(child.target,'_blank');assert.equal(new URL(child.url).origin,'https://unit.invalid');assert.ok(token);
  p.e[button].onclick();assert.equal(p.popups.length,1,'One pending handoff cannot orphan an earlier tab');
  const ready={type:'ftx-trace-pattern-ready',token};
  for(const [origin,source,data] of [['https://wrong.invalid',child,ready],['https://unit.invalid',{},ready],['https://unit.invalid',child,{...ready,token:'wrong'}]]){
    p.events.message({origin,source,data});assert.equal(child.messages.length,0);
  }
  p.events.message({origin:'https://unit.invalid',source:child,data:ready});
  assert.equal(child.messages.length,1);const sent=child.messages[0];assert.equal(sent.origin,'https://unit.invalid');
  assert.equal(sent.data.type,'ftx-trace-pattern');assert.equal(sent.data.source_sha256,'a'.repeat(64));
  assert.deepEqual([...new Uint8Array(await sent.data.pattern.arrayBuffer())],[1,2]);
  p.events.message({origin:'https://unit.invalid',source:child,data:ready});assert.equal(child.messages.length,1);
  p.e[button].onclick();const stale=p.popups[1],oldToken=new URL(stale.url).searchParams.get('traceImport');
  p.e.names.handlers.input();p.events.message({origin:'https://unit.invalid',source:stale,data:{...ready,token:oldToken}});
  assert.equal(stale.messages[0].data.type,'ftx-trace-pattern-cancelled');assert.equal(stale.messages[0].data.pattern,undefined);
  await prepare();p.blockPopups();p.e[button].onclick();assert.match(p.e.status.textContent,/popup blocked/);
});

test('tracing edit drafts retain exact text before applying and after native refusal',async()=>{
  const p=await pageModule();assert.ok(p.e.saveDraft,'Save unfinished tracing edits');p.select();await p.trace();
  p.e.names.value='{';p.e.names.handlers.input();p.e.saveDraft.onclick();
  const a=p.e.draftDownloads.children[0];assert.ok(a);const text=await p.blobs.get(a.href).text(),draft=JSON.parse(text);
  assert.equal(draft.schema,'ftx-trace-edits/1');assert.equal(draft.source_sha256,'a'.repeat(64));assert.equal(draft.names,'{');
  assert.equal(p.e.results.hidden,true);p.e.names.value='{}';p.e.names.handlers.input();assert.equal(p.e.draftDownloads.children.length,0);
  const raw=' {\r\n"pieces":{}\r\n}\r\n';draft.names=raw;
  const input=s=>({size:Buffer.byteLength(s),arrayBuffer:async()=>new TextEncoder().encode(s).buffer});
  p.e.draftFile.files=[input(JSON.stringify(draft))];await p.e.draftFile.handlers.change();
  assert.equal(p.e.names.value,raw.replace(/\r\n/g,'\n'));assert.equal(p.e.draftFile.files.length,0);
  p.e.labels.value='[ ]';p.e.labels.handlers.input();p.e.apply.onclick();
  assert.equal(p.current().messages.at(-1).names,raw,'Editing another field preserves original source');
  p.current().emit({type:'error',request:p.current().messages.at(-1).request,message:'bad edit'});
  p.e.saveDraft.onclick();assert.equal(JSON.parse(await p.blobs.get(p.e.draftDownloads.children[0].href).text()).names,raw);
  p.e.names.handlers.input();p.e.apply.onclick();assert.equal(p.current().messages.at(-1).names,p.e.names.value);
});

test('tracing edit draft reads are atomic, bounded and discard late completions',async()=>{
  const p=await pageModule();assert.ok(p.e.draftFile,'Restore tracing edits');p.select();await p.trace();
  p.e.saveDraft.onclick();const draft=JSON.parse(await p.blobs.get(p.e.draftDownloads.children[0].href).text());
  const input=s=>({size:Buffer.byteLength(s),arrayBuffer:async()=>new TextEncoder().encode(s).buffer});
  for(const bad of [null,[],{}, {...draft,source_sha256:'b'.repeat(64)},{...draft,options:'{}'},
    {...draft,names:7},{...draft,extra:true},{...draft,names:'x'.repeat(256*1024+1)}]){
    p.e.draftFile.files=[input(JSON.stringify(bad))];await p.e.draftFile.handlers.change();
    assert.equal(p.e.names.value,'{}');assert.equal(p.e.targets.value,'[]');assert.equal(p.e.labels.value,'[]');assert.equal(p.e.error.hidden,false);
  }
  let reads=0;p.e.draftFile.files=[{size:8*1024*1024+1,arrayBuffer:async()=>{reads++;return new ArrayBuffer(0);}}];await p.e.draftFile.handlers.change();assert.equal(reads,0);
  for(const bytes of [new Uint8Array([255]),new TextEncoder().encode('\ufeff{}'),new TextEncoder().encode('{')]){
    p.e.draftFile.files=[{size:bytes.length,arrayBuffer:async()=>bytes.buffer}];await p.e.draftFile.handlers.change();assert.equal(p.e.error.hidden,false);
  }
  for(const reject of [false,true])for(const change of ['source','cancel','edit','replacement']){
    const q=await pageModule();q.select();await q.trace();let finish;
    const read=new Promise((resolve,fail)=>{finish=()=>reject?fail(Error('late read')):resolve(new TextEncoder().encode(JSON.stringify({...draft,names:'{"old":true}'})).buffer);});
    q.e.draftFile.files=[{size:200,arrayBuffer:()=>read}];const old=q.e.draftFile.handlers.change();
    if(change==='source'){const beforeWorkers=q.workers.length;q.e.channel.value='dark';q.e.channel.handlers.change();assert.equal(q.workers.length,beforeWorkers+1);q.current().emit({type:'ready'});await q.trace();}
    if(change==='cancel'){q.e.cancel.onclick();q.current().emit({type:'ready'});await q.trace();}
    if(change==='edit'){q.e.names.value='{"new":true}';q.e.names.handlers.input();}
    if(change==='replacement'){q.e.draftFile.files=[input(JSON.stringify({...draft,names:'{"new":true}'}))];await q.e.draftFile.handlers.change();}
    q.e.apply.onclick();const worker=q.current(),before=q.e.names.value,id=worker.messages.at(-1).request;
    finish();await old;assert.equal(q.e.names.value,before,change);assert.equal(q.e.cancel.disabled,false,change);
    worker.emit(q.result(id));assert.equal(q.e.results.hidden,false,change);
  }
});

test('page invalidates edited downloads and ignores wrong request identities', async () => {
  const p = await pageModule(); p.select();
  await p.e.trace.onclick(); const id = p.current().messages.at(-1).request;
  p.current().emit(p.result(id + 1)); assert.equal(p.e.results.hidden, true);
  p.current().emit(p.result(id)); assert.equal(p.e.results.hidden, false);
  assert.equal(p.live.size, 1); assert.match(p.e.pieces.children[0].textContent, /<tag>/);
  p.e.names.handlers.input(); assert.equal(p.live.size, 0); assert.equal(p.e.results.hidden, true);
  p.e.apply.onclick(); const edit = p.current().messages.at(-1).request;
  p.current().emit({ type: 'error', request: edit, message: 'bad edit' });
  assert.equal(p.e.results.hidden, true); assert.equal(p.e.apply.disabled, false);
});
test('cancelling a pending file read prevents transfer or late-result publication', async () => {
  const p = await pageModule(); p.select();
  let finish;
  p.e.image.files[0].arrayBuffer = () => new Promise(resolve => { finish = resolve; });
  const old = p.current(), running = p.e.trace.onclick();
  p.e.cancel.onclick(); finish(new Uint8Array([1]).buffer); await running;
  assert.equal(old.dead, true); assert.equal(old.messages.length, 0);
  old.emit(p.result(1)); old.emit({ type: 'ready' });
  assert.equal(p.e.results.hidden, true); assert.equal(p.e.trace.disabled, true);
  p.current().emit({ type: 'ready' }); assert.equal(p.e.apply.disabled, true);
});
test('source changes reset edits and failed replacement cannot reuse a sheet', async () => {
  const p = await pageModule(); p.select(); await p.e.trace.onclick();
  p.current().emit(p.result(p.current().messages.at(-1).request));
  p.e.names.value = '{"previous":"edits"}'; p.e.channel.value = 'dark'; p.e.channel.handlers.change();
  assert.equal(p.e.names.value, '{}'); assert.equal(p.e.apply.disabled, true); assert.equal(p.live.size, 0);
  p.current().emit({ type: 'ready' }); await p.e.trace.onclick();
  p.current().emit({ type: 'error', request: p.current().messages.at(-1).request, message: 'bad PNG' });
  assert.equal(p.e.apply.disabled, true); assert.equal(p.e.error.textContent, 'bad PNG');
});
test('a typed setting is traced by the Trace press itself and its later blur keeps that review', async () => {
  const p = await pageModule(); p.select(); await p.trace();
  // Pressing Trace does not move focus, so the typed box's change does not withdraw the review mid-press.
  let prevented = false; p.e.trace.handlers.mousedown({ preventDefault() { prevented = true; } });
  assert.equal(prevented, true);
  const worker = p.current(), count = p.workers.length;
  p.e.crop.value = '0,0,1,1'; await p.e.trace.onclick();
  p.e.crop.handlers.change();   // starting the trace disables, and so blurs, the focused box
  assert.equal(worker.dead, false); assert.equal(p.workers.length, count);
  worker.emit(p.result(worker.messages.at(-1).request));
  assert.deepEqual(JSON.parse(worker.messages.at(-1).options).crop, [0, 0, 1, 1]);
  const kept = p.live.size; assert.ok(kept > 0);
  p.e.crop.handlers.change();   // the box blurs after the trace that used its value
  assert.equal(p.live.size, kept); assert.equal(p.e.apply.disabled, false); assert.equal(p.e.results.hidden, false);
  // A real change withdraws the review but keeps the loaded worker, so Trace stays usable at once.
  p.e.crop.value = '0,0,2,2'; p.e.crop.handlers.change();
  assert.equal(p.workers.length, count); assert.equal(worker.dead, false);
  assert.equal(p.e.trace.disabled, false); assert.equal(p.e.apply.disabled, true);
  assert.equal(p.e.results.hidden, true); assert.equal(p.live.size, 0);
  await p.e.trace.onclick();
  assert.deepEqual(JSON.parse(worker.messages.at(-1).options).crop, [0, 0, 2, 2]);
});
test('load errors and image read limits do not hang the page or publish files', async () => {
  const p = await pageModule(); p.select();
  p.e.image.files[0].size = 16 * 1024 * 1024 + 1;
  await p.e.trace.onclick(); assert.equal(p.current().messages.length, 0);
  assert.match(p.e.error.textContent, /16 MiB/); assert.equal(p.e.cancel.disabled, true);
  p.current().emit({ type: 'loadError', message: 'missing module' });
  assert.equal(p.e.trace.disabled, true); assert.match(p.e.error.textContent, /missing module/);
});

test('all five browser workers reject missing or mismatched wasm_interface_stamp on real web/pkg bundles and accept the matching stamp', async () => {
  const rustLib = fs.readFileSync(path.join(__dirname, '..', 'crates', 'ftx-wasm', 'src', 'lib.rs'), 'utf8');
  const stampMatch = rustLib.match(/pub const WASM_INTERFACE_STAMP: &str = "([^"]+)";/);
  assert.ok(stampMatch, 'crates/ftx-wasm/src/lib.rs must define WASM_INTERFACE_STAMP');
  const EXPECTED_STAMP = 'ftx-wasm-interface/2026-12-08.1';
  assert.equal(stampMatch[1], EXPECTED_STAMP, 'crates/ftx-wasm/src/lib.rs WASM_INTERFACE_STAMP must match worker tests');
  const EXPECTED_REV = EXPECTED_STAMP.split('/')[1];
  for (const w of ['worker.js', 'materials-worker.js', 'knit-worker.js', 'photo-worker.js', 'trace-worker.js']) {
    assert.ok(read(w).includes(`?v=${EXPECTED_REV}`), `${w} must carry matching ?v=${EXPECTED_REV} WASM cache-buster`);
  }
  for (const mode of ['missing', 'mismatch', 'previous', 'match']) {
    const stampExport = mode === 'missing'
      ? {}
      : { wasm_interface_stamp: () => (mode === 'match' ? EXPECTED_STAMP :
        mode === 'previous' ? 'ftx-wasm-interface/2026-11-30.1' : 'ftx-wasm-interface/stale') };

    // 1. web/worker.js
    {
      const sent = [];
      const values = {
        default: async () => {},
        initSync: () => {},
        program_info: () => '{}',
        calibration_dictionaries: () => '[]',
        ...stampExport,
      };
      const context = vm.createContext({ JSON, Date, TextDecoder, Uint8Array, WebAssembly, Error, self: {}, onmessage: null, postMessage: m => sent.push(m) });
      const imports = new vm.SyntheticModule(Object.keys(values), function () {
        for (const [k, v] of Object.entries(values)) this.setExport(k, v);
      }, { context });
      await imports.link(() => {}); await imports.evaluate();
      const mod = new vm.SourceTextModule(read('worker.js'), { context, importModuleDynamically: () => imports });
      await mod.link(() => {}); await mod.evaluate();
      await context.onmessage({ data: { type: 'init', pkg: './pkg/', request: 1 } });
      if (mode === 'match') {
        assert.equal(sent.at(-1).type, 'ready');
      } else {
        assert.equal(sent.at(-1).type, 'error');
        assert.match(sent.at(-1).message, /rebuild web\/pkg via \.\/tools\/build_web\.sh/);
      }
    }

    // 2. web/materials-worker.js
    {
      const sent = [];
      const values = { default: () => Promise.resolve(), initSync: () => {}, ...stampExport };
      const context = vm.createContext({ Uint8Array, TextEncoder, WebAssembly, JSON, Error, URL, self: {}, postMessage: m => sent.push(m) });
      const imports = new vm.SyntheticModule(Object.keys(values), function () {
        for (const [k, v] of Object.entries(values)) this.setExport(k, v);
      }, { context });
      const mod = new vm.SourceTextModule(read('materials-worker.js'), {
        context, initializeImportMeta: meta => { meta.url = 'https://unit.invalid/materials-worker.js'; },
      });
      await mod.link(() => imports); await mod.evaluate();
      await new Promise(resolve => setImmediate(resolve));
      if (mode === 'match') {
        assert.equal(sent.at(-1).type, 'ready');
      } else {
        assert.equal(sent.at(-1).type, 'loadError');
        assert.match(sent.at(-1).message, /rebuild web\/pkg via \.\/tools\/build_web\.sh/);
      }
    }

    // 3. web/photo-worker.js
    {
      const sent = [];
      const values = {
        default: async () => {},
        initSync: () => {},
        photo_section: () => '{"section":{}}',
        ...stampExport,
      };
      const context = vm.createContext({ Uint8Array, ArrayBuffer, TextEncoder, JSON, Error, URL, self: { postMessage: m => sent.push(m) } });
      const imports = new vm.SyntheticModule(Object.keys(values), function () {
        for (const [k, v] of Object.entries(values)) this.setExport(k, v);
      }, { context });
      await imports.link(() => {}); await imports.evaluate();
      const mod = new vm.SourceTextModule(read('photo-worker.js'), {
        context,
        initializeImportMeta: m => { m.url = 'https://unit.invalid/photo-worker.js'; },
        importModuleDynamically: () => imports,
      });
      await mod.link(() => {}); await mod.evaluate();
      await context.self.onmessage({ data: { request: 9, op: 'section', front: '{}', side: '{}', options: '{}' } });
      if (mode === 'match') {
        assert.equal(sent.at(-1).type, 'result');
      } else {
        assert.equal(sent.at(-1).type, 'error');
        assert.match(sent.at(-1).message, /rebuild web\/pkg via \.\/tools\/build_web\.sh/);
      }
    }

    // 4. web/trace-worker.js
    {
      const sent = [];
      const values = { default: () => Promise.resolve(), initSync: () => {}, WebTrace: class {}, ...stampExport };
      const context = vm.createContext({ Uint8Array, JSON, Error, URL, self: {}, postMessage: m => sent.push(m) });
      const imports = new vm.SyntheticModule(Object.keys(values), function () {
        for (const [k, v] of Object.entries(values)) this.setExport(k, v);
      }, { context });
      const mod = new vm.SourceTextModule(read('trace-worker.js'), {
        context,
        initializeImportMeta: meta => { meta.url = 'https://unit.invalid/trace-worker.js'; },
      });
      await mod.link(() => imports); await mod.evaluate();
      await new Promise(resolve => setImmediate(resolve));
      if (mode === 'match') {
        assert.equal(sent.at(-1).type, 'ready');
      } else {
        assert.equal(sent.at(-1).type, 'loadError');
        assert.match(sent.at(-1).message, /rebuild web\/pkg via \.\/tools\/build_web\.sh/);
      }
    }

    // 5. web/knit-worker.js
    {
      const sent = [];
      const values = {
        default: () => Promise.resolve(),
        initSync: () => {},
        knit_swatch_json: () => '{"ok":true,"result":{}}',
        knit_panel_preview_json: () => '{"ok":true,"result":{}}',
        knit_export_json: () => '{"ok":true,"result":{}}',
        knit_inspect_json: () => '{"ok":true,"result":{}}',
        knit_pullover_json: () => '{"ok":true,"result":{}}',
        knit_shape_json: () => '{"ok":true,"result":{}}',
        knit_body_json: () => '{"ok":true,"result":{}}',
        knit_drape_json: () => '{"ok":true,"result":{}}',
        knit_shell_json: () => '{"ok":true,"result":{}}',
        knit_anny_shell_json: () => '{"ok":true,"result":{}}',
        dye_optimize_json: () => '{"ok":true,"result":{}}',
        dye_export_json: () => '{"ok":true,"result":{}}',
        dye_swatch_json: () => '{"ok":true,"result":{}}',
        ...stampExport,
      };
      const context = vm.createContext({ JSON, Error, URL, self: {}, postMessage: m => sent.push(m) });
      const imports = new vm.SyntheticModule(Object.keys(values), function () {
        for (const [k, v] of Object.entries(values)) this.setExport(k, v);
      }, { context });
      const mod = new vm.SourceTextModule(read('knit-worker.js'), {
        context,
        initializeImportMeta: meta => { meta.url = 'https://unit.invalid/knit-worker.js'; },
      });
      await mod.link(() => imports); await mod.evaluate();
      await new Promise(resolve => setImmediate(resolve));
      if (mode === 'match') {
        assert.equal(sent.at(-1).type, 'ready');
      } else {
        assert.equal(sent.at(-1).type, 'loadError');
        assert.match(sent.at(-1).message, /rebuild web\/pkg via \.\/tools\/build_web\.sh/);
      }
    }
  }
});

test('the workbench worker runs the threaded engine on an isolated page and one thread wherever it cannot start', async () => {
  const revision = '?v=2026-12-08.1', stamp = 'ftx-wasm-interface/2026-12-08.1';
  const chrome = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36';
  const safari = 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.2 Safari/605.1.15';
  const run = async ({ isolated = true, cores = 8, browser = chrome, missing = false, compiles = true, threadStamp = stamp, pool = async () => {} }) => {
    const sent = [], loaded = [], pools = [], scripts = [];
    class Pool { constructor(script, options) { assert.equal(options.type, 'module'); this.script = script; } }
    const context = vm.createContext({ JSON, Date, TextDecoder, Uint8Array, WebAssembly, Error, Promise, clearTimeout: () => {},
      setTimeout: (late, ms, ...args) => { assert.equal(ms, 15000); setImmediate(late, ...args); },
      Blob, URL: { createObjectURL: blob => blob }, crypto: { randomUUID: () => 'one-page' },
      navigator: { hardwareConcurrency: cores, userAgent: browser }, self: { crossOriginIsolated: isolated, Worker: Pool }, onmessage: null, postMessage: m => sent.push(m) });
    const engine = async (name, values) => {
      const module = new vm.SyntheticModule(Object.keys(values), function () {
        for (const [k, v] of Object.entries(values)) this.setExport(k, v);
      }, { context });
      await module.link(() => {}); await module.evaluate();
      return module;
    };
    const mod = new vm.SourceTextModule(read('worker.js'), { context, importModuleDynamically: spec => {
      const threaded = spec === './pkg-threads/ftx_wasm.js' + revision;
      assert.ok(threaded || spec === './pkg/ftx_wasm.js' + revision, spec);
      if (threaded && missing) throw Error('404');
      const dir = threaded ? './pkg-threads/' : './pkg/';
      return engine(dir, {
        default: async options => {
          assert.equal(options.module_or_path, dir + 'ftx_wasm_bg.wasm' + revision);
          if (threaded && !compiles) throw new WebAssembly.CompileError('invalid value type');
          loaded.push(dir);
        },
        initSync: () => {}, wasm_interface_stamp: () => threaded ? threadStamp : stamp,
        program_info: () => JSON.stringify({ dir }), calibration_dictionaries: () => '[]',
        ...(threaded ? { initThreadPool: count => {
          pools.push(count); scripts.push(new context.self.Worker('blob:pool', { type: 'module' }).script.text()); return pool();
        } } : {}),
      });
    } });
    await mod.link(() => {}); await mod.evaluate();
    await context.onmessage({ data: { type: 'init', pkg: './pkg/', request: 1 } });
    const ready = sent.at(-1); assert.equal(ready.type, 'ready', ready.message);
    // A thread that stops tells the page itself: this worker is waiting for it and cannot.
    for (const script of await Promise.all(scripts)) {
      assert.match(script, /^import "blob:pool";\naddEventListener\("unhandledrejection".*BroadcastChannel\("ftx-solver-one-page"\)/);
    }
    assert.equal(ready.alarm, ready.info.dir === './pkg-threads/' ? 'ftx-solver-one-page' : undefined);
    assert.equal(context.self.Worker, Pool);
    return { dir: ready.info.dir, version: ready.version, pools, loaded };
  };
  for (const [cores, threads] of [[3, 2], [4, 3], [8, 6], [64, 6]]) {
    const got = await run({ cores });
    assert.deepEqual([got.dir, got.version, got.pools, got.loaded],
      ['./pkg-threads/', `FrankenTextiles, WebAssembly, ${threads} threads`, [threads], ['./pkg-threads/']]);
  }
  for (const [name, options, pools] of [
    ['a plain local server', { isolated: false }, []], ['two cores', { cores: 2 }, []], ['no threaded engine', { missing: true }, []],
    ['a browser without WebAssembly SIMD', { compiles: false }, []], ['Safari', { browser: safari }, []],
    ['Chrome on an iPhone', { browser: safari.replace('Version/26.2', 'CriOS/143.0.0.0') }, []],
    ['a stale threaded engine', { threadStamp: 'ftx-wasm-interface/stale' }, []],
    ['a refused pool', { pool: async () => { throw Error('no shared memory'); } }, [6]],
    ['a pool worker that never answers', { pool: () => new Promise(() => {}) }, [6]],
  ]) {
    const got = await run(options);
    assert.deepEqual([got.dir, got.version, got.pools, got.loaded.at(-1)], ['./pkg/', 'FrankenTextiles, WebAssembly', pools, './pkg/'], name);
  }
});

test('blank crop slots and empty area fraction are refused instead of coercing to zero', async () => {
  const p = await pageModule(); p.select();
  p.e.crop.value = '10,,200,200';
  await p.e.trace.onclick();
  assert.equal(p.current().messages.length, 0);
  assert.match(p.e.error.textContent, /four nonnegative integers/);
  p.e.crop.value = '';
  p.e.area.value = '   ';
  await p.e.trace.onclick();
  assert.equal(p.current().messages.length, 0);
  assert.match(p.e.error.textContent, /Area fraction must be finite/);
});

test('a mask selected first on a blank page survives the first image but never follows a replacement', async () => {
  const p = await pageModule();
  p.e.mask.files = [new Blob(['painted'])]; p.e.mask.handlers.change();
  p.select(); await p.trace();
  assert.ok(p.current().messages.at(-1).mask instanceof ArrayBuffer);
  p.e.area.value = '0.02'; p.e.area.handlers.change();
  await p.trace();
  assert.ok(p.current().messages.at(-1).mask instanceof ArrayBuffer);
  p.e.image.files = [new Blob(['different sheet'])]; p.e.image.handlers.change();
  assert.equal(p.e.mask.files.length, 0);
  assert.match(p.e.status.textContent, /mask/i);
  await p.trace();
  assert.equal(p.current().messages.at(-1).mask, null);
  assert.equal(JSON.parse(p.current().messages.at(-1).options).channel, 'auto');
});

test('a used mask cannot shift to an equal-sized crop even if Trace precedes blur', async () => {
  const p = await pageModule(); p.select();
  p.e.crop.value = '0, 0, 400, 200';
  p.e.mask.files = [new Blob(['painted'])]; p.e.mask.handlers.change();
  await p.trace();
  p.e.crop.value = '0,0,400,200'; p.e.crop.handlers.change();
  assert.equal(p.e.results.hidden, false);
  p.e.crop.value = '10,0,400,200';
  await p.e.trace.onclick();
  assert.equal(p.current().messages.length, 1);
  assert.equal(p.e.mask.files.length, 0);
  assert.match(p.e.error.textContent, /crop/i);
  await p.trace();
  assert.equal(p.current().messages.at(-1).mask, null);
});

test('the crop belongs to the mask from selection, including before its first trace', async () => {
  const p = await pageModule(); p.select();
  p.e.crop.value = '0,0,400,200';
  p.e.mask.files = [new Blob(['painted'])]; p.e.mask.handlers.change();
  p.e.crop.value = '0,50,400,200'; p.e.crop.handlers.change();
  await p.e.trace.onclick();
  assert.equal(p.current().messages.length, 0);
  assert.equal(p.e.mask.files.length, 0);
  p.e.mask.files = [new Blob(['replacement'])]; p.e.mask.handlers.change();
  await p.trace();
  assert.ok(p.current().messages.at(-1).mask instanceof ArrayBuffer);
});

test('typing a setting withdraws downloads and an outstanding handoff before blur', async () => {
  const p = await pageModule(); p.select(); await p.trace();
  p.e.names.value = '{"pieces":{}}';
  p.e.saveDraft.onclick(); p.e.openPattern.onclick();
  const child = p.popups[0], token = new URL(child.url).searchParams.get('traceImport');
  p.e.crop.value = '10,'; p.e.crop.handlers.input();
  assert.equal(p.e.results.hidden, true); assert.equal(p.live.size, 0);
  assert.equal(p.e.apply.disabled, true); assert.equal(p.e.saveDraft.disabled, true);
  p.events.message({ origin: 'https://unit.invalid', source: child, data: { type: 'ftx-trace-pattern-ready', token } });
  assert.equal(child.messages[0].data.type, 'ftx-trace-pattern-cancelled');
  p.e.crop.value = ''; p.e.crop.handlers.input(); p.e.crop.handlers.change();
  assert.equal(p.e.names.value, '{"pieces":{}}'); assert.equal(p.e.apply.disabled, false);
  assert.equal(p.e.results.hidden, true);
});

test('an incomplete number cannot become an empty optional tracing setting', async () => {
  const p = await pageModule(); p.select();
  for (const id of ['stroke', 'close', 'open', 'cornerDeg', 'softDeg', 'simplify', 'smooth']) {
    p.e[id].validity = { badInput: true };
    await p.e.trace.onclick();
    assert.equal(p.current().messages.length, 0, id);
    assert.match(p.e.error.textContent, /number/);
    p.e[id].validity.badInput = false;
  }
  p.e.close.validity.badInput = true;
  p.e.mask.files = [new Blob(['painted'])]; p.e.mask.handlers.change();
  await p.trace();
  assert.ok(p.current().messages.at(-1).mask instanceof ArrayBuffer, 'a mask bypasses Close gaps');
});

test('edited-mask traces strip channel-stage options and bind edit drafts to mask_sha256', async () => {
  const p = await pageModule(); p.select();
  p.e.bg.value = '255,255,255';
  p.e.close.value = '4';
  p.e.mask.files = [{ size: 4, arrayBuffer: async () => new Uint8Array([9, 8, 7, 6]).buffer }];
  await p.e.trace.onclick();
  const msg = p.current().messages.at(-1);
  assert.ok(msg.mask instanceof ArrayBuffer);
  const opts = JSON.parse(msg.options);
  for (const forbidden of ['channel', 'threshold', 'invert', 'bg_rgb', 'close_px']) {
    assert.equal(Object.hasOwn(opts, forbidden), false, `edited mask trace must omit ${forbidden}`);
  }
  const first = p.result(msg.request);
  first.report.mask_sha256 = 'm'.repeat(64);
  p.current().emit(first);
  p.e.names.value = '{"pieces":{"p1":{"id":"front"}}}';
  p.e.names.handlers.input();
  p.e.saveDraft.onclick();
  const draft = JSON.parse(await p.blobs.get(p.e.draftDownloads.children[0].href).text());
  assert.equal(draft.mask_sha256, 'm'.repeat(64));

  const input = s => ({ size: Buffer.byteLength(s), arrayBuffer: async () => new TextEncoder().encode(s).buffer });
  // A draft saved for a different edited mask is refused.
  p.e.names.value = '{}'; p.e.names.handlers.input();
  p.e.draftFile.files = [input(JSON.stringify({ ...draft, mask_sha256: 'n'.repeat(64) }))];
  await p.e.draftFile.handlers.change();
  assert.equal(p.e.names.value, '{}');
  assert.equal(p.e.error.hidden, false);

  // The matching edited-mask draft restores cleanly.
  p.e.draftFile.files = [input(JSON.stringify(draft))];
  await p.e.draftFile.handlers.change();
  assert.equal(p.e.names.value, '{"pieces":{"p1":{"id":"front"}}}');
  assert.equal(p.e.error.hidden, true);

  // Loading an edited-mask draft onto an unmasked trace is refused.
  const q = await pageModule(); q.select(); await q.trace();
  q.e.draftFile.files = [input(JSON.stringify(draft))];
  await q.e.draftFile.handlers.change();
  assert.equal(q.e.names.value, '{}');
  assert.equal(q.e.error.hidden, false);
});

test('compiled WASM bundles share the exact source stamp, export surface, and Cloudflare 25 MiB cap', {
  skip: process.env.FTX_REAL_WASM !== '1' && 'set FTX_REAL_WASM=1 to verify compiled WASM bundles',
}, async () => {
  const root = path.join(__dirname, '..');
  const rustLib = fs.readFileSync(path.join(root, 'crates', 'ftx-wasm', 'src', 'lib.rs'), 'utf8');
  const stampMatch = rustLib.match(/pub const WASM_INTERFACE_STAMP: &str = "([^"]+)";/);
  assert.ok(stampMatch, 'WASM_INTERFACE_STAMP missing in crates/ftx-wasm/src/lib.rs');
  const expectedStamp = stampMatch[1];
  const CLOUDFLARE_LIMIT = 26_214_400; // 25 MiB

  const webPkgDir = path.join(root, 'web', 'pkg');
  const dts = fs.readFileSync(path.join(webPkgDir, 'ftx_wasm.d.ts'), 'utf8');
  const expectedTopLevel = [...dts.matchAll(/^export (?:function|class) ([A-Za-z0-9_]+)/gm)].map(m => m[1]).sort();
  assert.ok(expectedTopLevel.length >= 100, `expected >= 100 exports in web/pkg/ftx_wasm.d.ts, got ${expectedTopLevel.length}`);
  const sessionBlock = dts.match(/export class WebDrapeSession \{[\s\S]*?\n\}/);
  assert.ok(sessionBlock, 'WebDrapeSession declaration missing from web/pkg/ftx_wasm.d.ts');
  const expectedSessionMethods = [...sessionBlock[0].matchAll(/^\s+(?:static\s+)?([a-z][A-Za-z0-9_]*)\s*\(/gm)]
    .map(m => m[1])
    .filter(m => m !== 'free')
    .sort();

  const bundles = [
    { label: 'web/pkg', dir: webPkgDir, required: true },
    { label: 'showcase/public/workbench/pkg', dir: path.join(root, 'showcase', 'public', 'workbench', 'pkg'), required: false },
    { label: 'showcase/public/workbench/pkg-threads', dir: path.join(root, 'showcase', 'public', 'workbench', 'pkg-threads'), required: false },
    { label: 'showcase/public/live/engine/wasm', dir: path.join(root, 'showcase', 'public', 'live', 'engine', 'wasm'), required: false },
  ];
  for (const b of bundles) {
    const wasmPath = path.join(b.dir, 'ftx_wasm_bg.wasm');
    const jsPath = path.join(b.dir, 'ftx_wasm.js');
    if (!fs.existsSync(wasmPath)) {
      assert.equal(b.required, false, `missing required WASM bundle ${wasmPath}`);
      continue;
    }
    const bytes = fs.readFileSync(wasmPath);
    assert.ok(bytes.length <= CLOUDFLARE_LIMIT, `${b.label}: ${bytes.length} B exceeds 25 MiB Cloudflare limit`);
    const jsText = fs.readFileSync(jsPath, 'utf8');
    assert.ok(bytes.toString('latin1').includes(expectedStamp), `${b.label}: binary missing stamp ${expectedStamp}`);
    const missingTop = expectedTopLevel.filter(sym => !new RegExp(`(?:export (?:function|class) ${sym}\\b|export \\{[^}]*\\b${sym}\\b)`).test(jsText));
    assert.deepEqual(missingTop, [], `${b.label}: missing top-level exports vs web/pkg/ftx_wasm.d.ts`);
    const missingMethods = expectedSessionMethods.filter(m => !new RegExp(`\\b${m}\\s*\\(`).test(jsText));
    assert.deepEqual(missingMethods, [], `${b.label}: missing WebDrapeSession methods vs web/pkg/ftx_wasm.d.ts`);
  }

  // Ensure Next.js static export never duplicates ftx_wasm_bg.wasm into out/_next/static/media/.
  const nextMedia = path.join(root, 'showcase', 'out', '_next', 'static', 'media');
  if (fs.existsSync(nextMedia)) {
    const dupWasm = fs.readdirSync(nextMedia).filter(name => name.endsWith('.wasm'));
    assert.deepEqual(dupWasm, [], `Turbopack duplicated WASM into showcase/out/_next/static/media/: ${dupWasm.join(', ')}`);
  }
});
