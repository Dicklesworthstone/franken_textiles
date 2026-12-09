// Fingerprinted wasm32 (Node V8) Exp-1 (FTX-K09 / GK3) benchmark & native-vs-WASM digest check.
// Runs the exact same ftx_drape::knit::exp1 kernels as `cargo bench -p ftx-drape --bench exp1_knit_rve_bolero`.
//
// Usage:
//   EXP1_REPEATS=5 node tools/bench_exp1_wasm.cjs
// Optional digest verification against native:
//   EXP1_NATIVE_RVE_DIGEST=<hex> EXP1_NATIVE_BASE_DIGEST=<hex> EXP1_NATIVE_KNIT_DIGEST=<hex> node tools/bench_exp1_wasm.cjs
const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {performance} = require('node:perf_hooks');
const {pathToFileURL} = require('node:url');

const root = path.resolve(__dirname, '..');

function stats(xs) {
  const sorted = [...xs].sort((a, b) => a - b);
  const med = sorted[Math.floor(sorted.length / 2)];
  const p95 = sorted[Math.min(Math.floor((sorted.length * 95) / 100), sorted.length - 1)];
  return {min: sorted[0], med, p95, max: sorted[sorted.length - 1]};
}

(async () => {
  const pkg = process.env.FTX_WASM_PKG ? path.resolve(process.env.FTX_WASM_PKG) : path.join(root, 'web/pkg');
  const wasmPath = path.join(pkg, 'ftx_wasm_bg.wasm');
  const jsPath = path.join(pkg, 'ftx_wasm.js');
  assert(fs.existsSync(wasmPath) && fs.existsSync(jsPath), `Missing ${wasmPath} or ${jsPath}`);

  const wasmBytes = fs.readFileSync(wasmPath);
  const ftx = await import(pathToFileURL(jsPath).href);
  ftx.initSync({module: wasmBytes});
  assert.equal(typeof ftx.knit_exp1_rve_json, 'function', 'Rebuild web/pkg: missing knit_exp1_rve_json');
  assert.equal(typeof ftx.knit_exp1_bolero_json, 'function', 'Rebuild web/pkg: missing knit_exp1_bolero_json');

  const drafts = JSON.parse(fs.readFileSync(path.join(root, 'tests/fixtures/oracle/pattern/drafts.json'), 'utf8'));
  const boleroCase = drafts.cases.find((c) => c.id === 'zouave_bolero-920');
  assert(boleroCase, 'Missing zouave_bolero-920 case in drafts.json');
  const patternJson = JSON.stringify(boleroCase.input.pattern);

  const repeats = Math.max(1, Number.parseInt(process.env.EXP1_REPEATS || '5', 10) || 5);
  const parseOk = (raw, label) => {
    const parsed = JSON.parse(raw);
    assert.equal(parsed.ok, true, `${label} failed: ${raw}`);
    return parsed.result;
  };

  // Warmup
  parseOk(ftx.knit_exp1_rve_json(), 'warmup RVE');

  const rveTimes = [];
  const baseTimes = [];
  const knitTimes = [];
  let rve = null;
  let base = null;
  let knit = null;

  for (let i = 0; i < repeats; i += 1) {
    const t0 = performance.now();
    rve = parseOk(ftx.knit_exp1_rve_json(), `rve[${i}]`);
    rveTimes.push(performance.now() - t0);

    const t1 = performance.now();
    base = parseOk(ftx.knit_exp1_bolero_json(patternJson, false), `bolero_base[${i}]`);
    baseTimes.push(performance.now() - t1);

    const t2 = performance.now();
    knit = parseOk(ftx.knit_exp1_bolero_json(patternJson, true), `bolero_knit[${i}]`);
    knitTimes.push(performance.now() - t2);
  }

  const rs = stats(rveTimes);
  const bs = stats(baseTimes);
  const ks = stats(knitTimes);
  const ratio = bs.med > 0 ? ks.med / bs.med : 1.0;

  const checkDigest = (envKey, actual, label) => {
    const expected = process.env[envKey];
    if (expected) {
      assert.equal(actual, expected, `${label} wasm32 digest mismatch vs native (${actual} !== ${expected})`);
    }
  };
  checkDigest('EXP1_NATIVE_RVE_DIGEST', rve.digest, 'RVE');
  checkDigest('EXP1_NATIVE_BASE_DIGEST', base.digest, 'bolero_base');
  checkDigest('EXP1_NATIVE_KNIT_DIGEST', knit.digest, 'bolero_knit');

  const cpus = os.cpus();
  const payload = {
    schema: 'ftx-exp1-telemetry/1',
    target: 'wasm32-unknown-unknown',
    runtime: `node ${process.version} (V8 ${process.versions.v8})`,
    cpu: cpus[0] ? cpus[0].model : 'unknown',
    wasm_bytes: wasmBytes.length,
    repeats,
    rve_4st: {
      dofs: rve.dofs,
      wall_ms_med: Number(rs.med.toFixed(2)),
      wall_ms_min: Number(rs.min.toFixed(2)),
      wall_ms_p95: Number(rs.p95.toFixed(2)),
      wall_ms_max: Number(rs.max.toFixed(2)),
      newton_iters: rve.iterations,
      psd_projections: rve.projected_iterations,
      factorizations: rve.factorizations,
      krylov_iters: rve.pcg_iterations,
      fallbacks: rve.fallbacks,
      final_residual_inf: rve.final_residual,
      wasm_digest: rve.digest,
    },
    bolero: {
      verts: base.vertices,
      tris: base.triangles,
      base_ms_med: Number(bs.med.toFixed(2)),
      base_ms_min: Number(bs.min.toFixed(2)),
      base_ms_p95: Number(bs.p95.toFixed(2)),
      base_ms_max: Number(bs.max.toFixed(2)),
      knit_ms_med: Number(ks.med.toFixed(2)),
      knit_ms_min: Number(ks.min.toFixed(2)),
      knit_ms_p95: Number(ks.p95.toFixed(2)),
      knit_ms_max: Number(ks.max.toFixed(2)),
      ratio: Number(ratio.toFixed(3)),
      base_iters: base.iterations,
      knit_iters: knit.iterations,
      psd_projections: knit.projected_iterations,
      base_factorizations: base.factorizations,
      knit_factorizations: knit.factorizations,
      krylov_iters: knit.pcg_iterations,
      fallbacks: knit.fallbacks,
      final_residual_inf: knit.final_residual,
      base_wasm_digest: base.digest,
      knit_wasm_digest: knit.digest,
    },
    honesty: {
      hardware_execution_authorized: false,
      physical_knitting_validated: false,
      physical_dyeing_validated: false,
      fit_claimed: false,
    },
  };
  console.log(`EXP1_WASM_RVE_4ST repeats=${repeats} dofs=${rve.dofs} wall_ms_med=${rs.med.toFixed(2)} wall_ms_min=${rs.min.toFixed(2)} wall_ms_p95=${rs.p95.toFixed(2)} iters=${rve.iterations} psd_proj=${rve.projected_iterations} fact=${rve.factorizations} pcg=${rve.pcg_iterations} fallbacks=${rve.fallbacks} digest=${rve.digest}`);
  console.log(`EXP1_WASM_BOLERO repeats=${repeats} verts=${base.vertices} tris=${base.triangles} base_ms_med=${bs.med.toFixed(2)} base_ms_min=${bs.min.toFixed(2)} base_ms_p95=${bs.p95.toFixed(2)} knit_ms_med=${ks.med.toFixed(2)} knit_ms_min=${ks.min.toFixed(2)} knit_ms_p95=${ks.p95.toFixed(2)} ratio=${ratio.toFixed(3)} base_iters=${base.iterations} knit_iters=${knit.iterations} base_fact=${base.factorizations} knit_fact=${knit.factorizations} knit_pcg=${knit.pcg_iterations} knit_fallbacks=${knit.fallbacks} base_digest=${base.digest} knit_digest=${knit.digest}`);
  console.log(`EXP1_WASM_JSON ${JSON.stringify(payload)}`);
})().catch((err) => {
  console.error(err);
  process.exit(1);
});
