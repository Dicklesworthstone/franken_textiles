// Native-vs-wasm32 bit-identical NeDO & SubspaceVBD determinism digest verification
// (docs/nedo-solver-plan.md §6) + live wasm32 stiff-cloth (10,000 N/m wool) benchmark.
//
// Usage:
//   node --experimental-vm-modules tools/check_nedo_wasm.cjs
// Optional environment variables:
//   FTX_WASM_PKG=/path/to/web/pkg            (default: web/pkg)
//   FTX_NATIVE_BIN=/path/to/ftx              (if provided, compares WASM directly against live native `ftx nedo digest`)
//   FTX_NEDO_WEIGHTS=/path/to/.ftxnedo       (defaults to showcase/public/live/nedo-2026-12-05.ftxnedo when present)
//   FTX_NEDO_WASM_BENCH=1                    (also run stiff-cloth 10,000 N/m WASM timing table)
const assert = require('node:assert/strict');
const {execFileSync} = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {performance} = require('node:perf_hooks');
const {pathToFileURL} = require('node:url');

const root = path.resolve(__dirname, '..');

function runNativeDigest(nativeBin, weightsPath) {
  const args = ['nedo', 'digest', '--json'];
  if (weightsPath) args.push('--weights', weightsPath);
  const stdout = execFileSync(nativeBin, args, {encoding: 'utf8'});
  const parsed = JSON.parse(stdout);
  return parsed.result ?? parsed;
}

(async () => {
  const pkg = process.env.FTX_WASM_PKG ? path.resolve(process.env.FTX_WASM_PKG) : path.join(root, 'web/pkg');
  const wasmPath = path.join(pkg, 'ftx_wasm_bg.wasm');
  const jsPath = path.join(pkg, 'ftx_wasm.js');
  assert(fs.existsSync(wasmPath) && fs.existsSync(jsPath), `Rebuild web/pkg: missing ${wasmPath} or ${jsPath}`);

  const wasmBytes = fs.readFileSync(wasmPath);
  const ftx = await import(pathToFileURL(jsPath).href);
  ftx.initSync({module: wasmBytes});

  assert.equal(typeof ftx.nedo_determinism_digest_json, 'function', 'Rebuild web/pkg: missing nedo_determinism_digest_json');
  assert.equal(typeof ftx.nedo_stiff_cloth_eval_json, 'function', 'Rebuild web/pkg: missing nedo_stiff_cloth_eval_json');

  const nativeBin = process.env.FTX_NATIVE_BIN || null;
  const checkMode = (label, weightsPath) => {
    const bytes = weightsPath ? fs.readFileSync(weightsPath) : new Uint8Array(0);
    const wasm1 = JSON.parse(ftx.nedo_determinism_digest_json(bytes));
    const wasm2 = JSON.parse(ftx.nedo_determinism_digest_json(bytes));
    assert.deepEqual(wasm1, wasm2, `${label}: wasm32 must be bit-identical across repeated runs`);
    for (const k of ['nedo_polished', 'nedo_fixed_k4', 'nedo_whitened_fixed_k4', 'subspace_vbd_polished']) {
      assert.equal(wasm1[k].digest.length, 64, `${label}.${k}: expected 64-char SHA-256 hex`);
    }
    if (nativeBin && fs.existsSync(nativeBin)) {
      const nat = runNativeDigest(nativeBin, weightsPath);
      assert.equal(wasm1.weights_sha256, nat.weights_sha256, `${label}: weights_sha256 mismatch`);
      for (const k of ['nedo_polished', 'nedo_fixed_k4', 'nedo_whitened_fixed_k4', 'subspace_vbd_polished']) {
        assert.equal(
          wasm1[k].digest,
          nat[k].digest,
          `${label}.${k}: NATIVE vs WASM32 BIT-IDENTITY MISMATCH (${nat[k].digest} vs ${wasm1[k].digest})`,
        );
      }
      console.log(`check_nedo_wasm.cjs [${label}]: BIT-IDENTICAL native == wasm32`, {
        weights_sha256: wasm1.weights_sha256.slice(0, 16) + '...',
        nedo_polished: wasm1.nedo_polished.digest.slice(0, 16) + '...',
        nedo_fixed_k4: wasm1.nedo_fixed_k4.digest.slice(0, 16) + '...',
        nedo_whitened_fixed_k4: wasm1.nedo_whitened_fixed_k4.digest.slice(0, 16) + '...',
        subspace_vbd_polished: wasm1.subspace_vbd_polished.digest.slice(0, 16) + '...',
      });
    } else {
      console.log(`check_nedo_wasm.cjs [${label}]: wasm32 deterministic (set FTX_NATIVE_BIN to live-compare native)`, {
        weights_sha256: wasm1.weights_sha256.slice(0, 16) + '...',
        nedo_polished: wasm1.nedo_polished.digest,
        nedo_fixed_k4: wasm1.nedo_fixed_k4.digest,
        nedo_whitened_fixed_k4: wasm1.nedo_whitened_fixed_k4.digest,
        subspace_vbd_polished: wasm1.subspace_vbd_polished.digest,
      });
    }
    return wasm1;
  };

  // 1. Unconditional synthetic weights check.
  checkMode('synthetic_w32_d1', null);

  // 2. Pinned pretrained 2026-12-05 checkpoint check (when present or FTX_NEDO_WEIGHTS is set).
  const defaultWeights = path.join(root, 'showcase/public/live/nedo-2026-12-05.ftxnedo');
  const weightsPath = process.env.FTX_NEDO_WEIGHTS || (fs.existsSync(defaultWeights) ? defaultWeights : null);
  if (weightsPath && fs.existsSync(weightsPath)) {
    checkMode('pinned_2026_12_05', weightsPath);
  }

  // 3. Optional live wasm32 stiff-cloth (10,000 N/m wool) benchmark table.
  if (process.env.FTX_NEDO_WASM_BENCH === '1') {
    const bytes = weightsPath && fs.existsSync(weightsPath) ? fs.readFileSync(weightsPath) : new Uint8Array(0);
    console.log(`\n--- WASM32 Stiff-Cloth Benchmark (Node ${process.version}, V8 ${process.versions.v8}, cpu=${os.cpus()[0]?.model || 'unknown'}) ---`);
    const strategies = [
      'projected_newton',
      'nedo_pn_k4',
      'nedo_whitened_pn_k4',
      'nedo_fixed_k8',
      'nedo_whitened_fixed_k8',
      'subspace_vbd_pn',
      'subspace_vbd_fixed',
    ];
    for (const [label, nx, ny, steps, trials] of [
      ['stiff_20x20_441v', 20, 20, 4, 3],
      ['stiff_32x32_1089v', 32, 32, 3, 3],
    ]) {
      for (const strat of strategies) {
        const ms = [];
        let last = null;
        for (let t = 0; t < trials; t++) {
          const t0 = performance.now();
          last = JSON.parse(ftx.nedo_stiff_cloth_eval_json(bytes, strat, nx, ny, steps));
          ms.push((performance.now() - t0) / steps);
        }
        ms.sort((a, b) => a - b);
        const med = ms[Math.floor(ms.length / 2)];
        console.log(
          `${label.padEnd(19)} ${strat.padEnd(24)} verts=${String(last.verts).padStart(4)} med=${med.toFixed(2).padStart(8)} ms/st [${ms[0].toFixed(2)}..${ms.at(-1).toFixed(2)}] newt=${String(last.newton_iters).padStart(3)} aux=${String(last.aux_iters).padStart(3)} fact=${String(last.factorizations).padStart(3)} res=${last.final_residual_n.toExponential(2)} E=${last.final_energy_j.toExponential(3)} dig=${last.digest.slice(0, 12)}`,
        );
      }
    }
  }
})();
