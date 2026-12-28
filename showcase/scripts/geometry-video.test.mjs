// End-to-end verification suite for Pattern-Aligned Per-Panel 2D-DCT Geometry Videos:
// 1. Orthonormal 2D DCT/IDCT precision.
// 2. Real bolero & trousers exhibits: all 4 production traps + standalone decode with embedded flat UVs.
// 3. Frequency-domain drape/wrinkle diagnostics: clean drape vs injected checkerboard ringing/HF jitter.
// 4. 10-bit 3W×H luma packing + WGSL 4-neighbor finite-difference vertex normal accuracy + f16 encoding.
// 5. Real packed corpus .ftxgv v2 RFC 1950 ZLIB files standalone round-trip verification.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { deflateSync, gunzipSync, inflateSync } from "node:zlib";
import { test } from "node:test";
import ts from "typescript";
import { runInNewContext } from "node:vm";
import * as THREE from "three";
import { createHash } from "node:crypto";
import { matchesDrape, recordedPieces, selectDrape } from "./outfit-cloth.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const showcaseRoot = join(here, "..");

async function loadTsModule(relPath, extraMocks = {}) {
  const src = await readFile(join(showcaseRoot, relPath), "utf8");
  const out = ts.transpileModule(src, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const mod = { exports: {} };
  const req = (id) => {
    if (extraMocks[id]) return extraMocks[id];
    throw new Error(`Unexpected require('${id}') in ${relPath}`);
  };
  runInNewContext(out, { exports: mod.exports, module: mod, require: req, DecompressionStream, Uint8Array, Float32Array, ArrayBuffer });
  return mod.exports;
}

async function loadExhibit(name) {
  const meta = JSON.parse(await readFile(join(showcaseRoot, `public/exhibits/${name}.json`), "utf8"));
  const bin = await readFile(join(showcaseRoot, `public/exhibits/${name}.bin`));
  const f32 = new Float32Array(bin.buffer, bin.byteOffset, bin.byteLength / 4);
  const stride = meta.vertices * 3;
  const frameCount = Array.isArray(meta.frames) ? meta.frames.length : meta.frames;
  const frames = [];
  for (let f = 0; f < frameCount; f++) {
    frames.push(f32.subarray(f * stride, (f + 1) * stride));
  }
  return { meta, frames, rawBytes: bin.byteLength };
}

test("FTGV panel tiles and seam flags follow Rust UTF-8 order across Unicode planes", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  // Fullwidth A sorts before the spool in UTF-8, after its leading UTF-16 surrogate.
  const mesh = {
    vertices: 6, triangles: [0, 1, 2, 3, 4, 5],
    panels: { "cut🧵": [3, 6], "cutＡ": [0, 3] },
    seams: {
      "edge🧵": { side_a: [1, 2], side_b: [5, 4] },
      "edgeＡ": { side_a: [0, 1], side_b: [3, 4] },
    },
  };
  const flat = Float32Array.of(0,0,0, 1,0,0, 0,0,1, 2,0,0, 3,0,0, 2,0,1);
  const sewn = flat.slice();
  sewn.set(flat.subarray(0, 9), 9);
  const atlas = codec.buildPatternAtlas(mesh, flat, 32, 32, sewn);
  const settings = { bits: 12, freqCutoff: 1, harmonicGutter: true, weldSeams: true, embedFlatUv: true };
  const { bytes } = codec.encodeSequenceStream(atlas, mesh, [flat, sewn], settings);
  for (const layout of [atlas, codec.decodeStandaloneStream(mesh, bytes).atlas]) {
    assert.deepEqual(Array.from(layout.panels, p => p.name), ["cutＡ", "cut🧵"]);
    assert.deepEqual([...layout.seamReversed], [0, 1]);
    assert.deepEqual([...layout.seamPairs], [0, 3, 1, 4, 1, 4, 2, 5]);
  }
  const renamed = { ...mesh, panels: { back: [0, 3], "cut🧵": [3, 6] } };
  assert.throws(() => codec.encodeSequenceStream(atlas, renamed, [flat], settings), /panel/i);
  const rewired = structuredClone(mesh);
  rewired.seams["edgeＡ"].side_a.reverse();
  assert.throws(() => codec.encodeSequenceStream(atlas, rewired, [flat], settings), /seam/i);
  // Two valid name indices still cannot own the same texels.
  const secondTile = 48 + 20 + 4 * mesh.vertices + 2 + 10;
  const overlap = bytes.slice();
  overlap.fill(0, secondTile + 2, secondTile + 6);
  assert.throws(() => codec.decodeStandaloneStream(mesh, overlap), /overlapping/i);
});

test("FTGV refuses invalid panel, triangle and seam references before typed-array conversion", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const { meta, frames } = await loadExhibit("bolero");
  const raw = inflateSync(await readFile(join(showcaseRoot, "public/exhibits/bolero.ftxgv")));
  const build = mesh => codec.buildPatternAtlas(mesh, frames[0], 32, 32, frames.at(-1));
  const key = Object.keys(meta.seams)[0];
  for (const [side, index] of [["side_a", 2 ** 32], ["side_b", -1], ["side_b", 1.5], ["side_a", meta.vertices]]) {
    const mesh = structuredClone(meta);
    mesh.seams[key][side][0] = index;
    assert.throws(() => build(mesh), /seam.*vertex/i);
    assert.throws(() => codec.decodeStandaloneStream(mesh, raw), /seam.*vertex/i);
  }
  const panel = structuredClone(meta);
  Object.values(panel.panels)[0][0] = -1;
  assert.throws(() => build(panel), /panel/i);
  assert.throws(() => codec.decodeStandaloneStream(panel, raw), /panel/i);
  assert.throws(() => build({ ...meta, triangles: [0, 1, meta.vertices] }), /triangle/i);
  assert.throws(() => codec.buildPatternAtlas(meta, frames[0], 32, 32, frames.at(-1).subarray(3)), /sewn/i);
  assert.throws(() => codec.buildPatternAtlasFromUv(meta, new Float32Array(2)), /flat_uv/i);
});

test("standalone garment tiles support another compression pass and wrinkle inspection", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const options = { bits: 12, freqCutoff: 1, harmonicGutter: true, simulate420: false, weldSeams: true, embedFlatUv: true };
  for (const name of ["bolero", "trousers"]) {
    const { meta } = await loadExhibit(name);
    const raw = inflateSync(await readFile(join(showcaseRoot, `public/exhibits/${name}.ftxgv`)));
    const { atlas, frames } = codec.decodeStandaloneStream(meta, raw);
    const last = frames.at(-1);
    const { bytes } = codec.encodeSequenceStream(atlas, meta, [last], options);
    const { atlas: rebuilt, frames: [again] } = codec.decodeStandaloneStream(meta, bytes);
    const rms = 1000 * Math.sqrt(again.reduce((s, v, i) => s + (v - last[i]) ** 2, 0) / meta.vertices);
    assert.ok(rms < 1, `${name} lost its shape in a second pass (${rms} mm RMS)`);
    assert.deepEqual(rebuilt.seamPairs, atlas.seamPairs);
    const spectrum = codec.analyzeWrinkleSpectrum(atlas, meta, last, frames.at(-2), frames.length-1, frames.length-2);
    assert.equal(spectrum.panels.length, Object.keys(meta.panels).length);
    const bounds = codec.computeSequenceBBox([last], meta.vertices);
    const preview = codec.encodeDecodeFrame(atlas, meta, last, bounds, options);
    assert.ok(preview.rmsMm < 1);
  }
});

test("raster consumers reject in-place triangle edits even at the same vertex count", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const { meta, frames } = await loadExhibit("bolero");
  const end = frames.at(-1);
  const atlas = codec.buildPatternAtlas(meta, frames[0], 64, 64, end);
  const options = { bits: 12, freqCutoff: 1, harmonicGutter: true, simulate420: false, weldSeams: true };
  const bounds = codec.computeSequenceBBox([end], meta.vertices);
  meta.triangles.reverse();
  assert.throws(() => codec.encodeSequenceStream(atlas, meta, [end], options), /triangle/i);
  assert.throws(() => codec.encodeDecodeFrame(atlas, meta, end, bounds, options), /triangle/i);
  meta.triangles.length = 0;
  assert.throws(() => codec.analyzeWrinkleSpectrum(atlas, meta, end, null, 0), /triangle/i);
});

test("preview coefficient precision matches the encoded stream at each bit depth", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const { meta, frames } = await loadExhibit("bolero");
  const atlas = codec.buildPatternAtlas(meta, frames[0], 64, 64, frames.at(-1));
  const poses = [frames[0], frames.at(-2), frames.at(-1)];
  const box = codec.computeSequenceBBox(poses, meta.vertices);
  for (const invalid of [{ bits: 7, freqCutoff: .65 }, { bits: 12, freqCutoff: NaN },
    { bits: 12, freqCutoff: .019 }, { bits: 12, freqCutoff: 1.01 }]) {
    const expected = invalid.bits === 7 ? /bit depth/ : /freqCutoff/;
    assert.throws(() => codec.encodeDecodeFrame(atlas, meta, poses[0], box, invalid), expected);
    assert.throws(() => codec.encodeSequenceStream(atlas, meta, poses, invalid), expected);
  }
  for (const bits of [8, 10, 12, 16]) {
    const settings = { bits, freqCutoff: .65, harmonicGutter: true, simulate420: false, weldSeams: true };
    const preview = codec.createPreviewDecoder(atlas, meta, poses, box, settings);
    const { bytes } = codec.encodeSequenceStream(atlas, meta, poses, settings);
    const decoded = codec.decodeSequenceStream(atlas, bytes);
    for (const [index, positions] of decoded.entries()) {
      const shown = preview(index).positions;
      assert.ok(positions.every((x, i) => x === shown[i]), `${bits} bits, frame ${index}`);
    }
  }
});

test("neighbouring decoded previews survive seeks without leaking a synthetic impulse or old settings", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const { meta, frames } = await loadExhibit("bolero");
  const atlas = codec.buildPatternAtlas(meta, frames[0], 64, 64, frames.at(-1));
  const box = codec.computeSequenceBBox(frames, meta.vertices);
  const settings = { bits: 10, freqCutoff: 1, harmonicGutter: true, simulate420: false, weldSeams: true };
  const preview = codec.createPreviewDecoder(atlas, meta, frames, box, settings);
  const k = frames.length - 2, clean = preview(k);
  preview(k-1);
  preview(k+1);
  assert.strictEqual(preview(k), clean);
  const impulse = frames[k].map((v, i) => i % 3 === 1 ? v + .016 : v);
  assert.deepEqual(preview(k, impulse), codec.encodeDecodeFrame(atlas, meta, impulse, box, settings, frames[k]));
  assert.strictEqual(preview(k), clean);
  for (const i of [0, k-1, 1, k+1, k]) {
    assert.deepEqual(preview(i), codec.encodeDecodeFrame(atlas, meta, frames[i], box, settings));
  }
  settings.freqCutoff = .08;
  const low = codec.createPreviewDecoder(atlas, meta, frames, box, settings);
  assert.notDeepEqual(low(k).positions, clean.positions);
  assert.deepEqual(preview(k).positions, clean.positions);
  assert.throws(() => preview(-1), /outside the recording/);
});

test("2D orthonormal DCT-II / IDCT-II round-trips to machine precision on non-square grids", async () => {
  const { dct2d, idct2d } = await loadTsModule("components/geometry-video/codec.ts");
  const w = 24, h = 16;
  const src = new Float32Array(w * h);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      src[y * w + x] = 0.5 + 0.3 * Math.sin(x * 0.4 + y * 0.25) + 0.15 * Math.cos(x * 0.9 - y * 0.6);
    }
  }
  const spec = dct2d(src, w, h);
  const rec = idct2d(spec, w, h);
  let maxErr = 0;
  for (let i = 0; i < src.length; i++) maxErr = Math.max(maxErr, Math.abs(src[i] - rec[i]));
  assert.ok(maxErr < 1e-6, `DCT/IDCT round-trip maxErr=${maxErr}`);
});

test("odd panel widths preserve the last DCT mode and reuse supplied buffers", async () => {
  const { dct2d, idct2d } = await loadTsModule("components/geometry-video/codec.ts");
  const h = 5;
  for (const w of [2, 5, 6, 7, 11]) {
    const basis = (i, n) => Math.sqrt(2/n)*Math.cos(Math.PI*(2*i+1)*(n-1)/(2*n));
    const input = Float64Array.from({ length: w*h }, (_,i) => basis(i%w,w)*basis(Math.floor(i/w),h));
    const coeff = new Float64Array(w*h).fill(NaN), output = new Float32Array(w*h).fill(NaN);
    assert.equal(dct2d(input, w, h, coeff), coeff);
    assert.ok(coeff.every((v,i) => Math.abs(v - Number(i === w*h-1)) < 1e-12));
    assert.equal(idct2d(coeff, w, h, output), output);
    assert.ok(output.every((x,i) => Math.abs(x-input[i]) < 1e-7));
  }
});

test("seam upload closes a three-panel junction, then reopens just the released edge", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const gpu = await loadTsModule("components/geometry-video/webgpuPlayer.ts");
  const seamPairs = new Int32Array([1, 0, 2, 1]);
  const { slots, pack } = gpu.createSeamUpload({ vertices: 4, seamPairs });
  assert.equal(slots[3], 0);
  const frame = (x, weld = true) => {
    const positions = new Float32Array([0,0,0, 1,0,0, 5,0,0, 3,0,0]);
    const reference = new Float32Array(12);
    reference[6] = x;
    const result = codec.applySeamWeldAndMeasure(positions, reference, seamPairs, 4, weld);
    return pack({ positions, ...result });
  };
  const joined = frame(0);
  for (const slot of slots.slice(0, 3)) {
    assert.deepEqual(Array.from(joined.slice(4 * slot - 4, 4 * slot)), [2, 0, 0, 1]);
  }
  const open = frame(0.02);
  assert.equal(open[4 * slots[2] - 1], 0);
  assert.equal(open[4 * slots[0] - 4], 0.5);
  assert.equal(frame(0, false), null);
});

test("the preview follows the sewn garment and keeps its orbit in a portrait card", async () => {
  const gpu = await loadTsModule("components/geometry-video/webgpuPlayer.ts");
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  for (const name of ["bolero", "trousers"]) {
    const { meta, frames } = await loadExhibit(name);
    const all = codec.computeSequenceBBox(frames, meta.vertices);
    const bounds = codec.computeSequenceBBox([frames.at(-1)], meta.vertices);
    const wide = gpu.garmentFraming(bounds, 1.5);
    const narrow = gpu.garmentFraming(bounds, 0.6);
    assert.ok(wide.distance < gpu.garmentFraming(all, 1.5).distance);
    assert.ok(narrow.distance > wide.distance);
    const radius = Math.hypot(...bounds.max.map((v, i) => v - bounds.min[i])) / 2;
    assert.ok(radius / narrow.distance < Math.sin(Math.atan(Math.tan(Math.PI / 10) * 0.6)));
    assert.equal(wide.z, (bounds.min[2] + bounds.max[2]) / 2);
  }
});

test("bolero & trousers real exhibits compress cleanly, weld seams to 0.0000 mm, and prove all 4 traps", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const gpu = await loadTsModule("components/geometry-video/webgpuPlayer.ts");
  for (const name of ["bolero", "trousers"]) {
    const { meta, frames, rawBytes } = await loadExhibit(name);
    const atlas = codec.buildPatternAtlas(meta, frames[0], 64, 64, frames[frames.length - 1]);
    assert.ok(atlas.fillFraction > 0.25, `${name} atlas fillFraction=${atlas.fillFraction}`);

    const bbox = codec.computeSequenceBBox(frames, meta.vertices);
    const drapedFrame = frames[frames.length - 1];

    // 1. Harmonic gutter + 1-ring affine skirt strictly improves edge accuracy vs raw zero-gutter
    const withHarmonic = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 0.45, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true,
    });
    const withoutHarmonic = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 0.45, bits: 12, harmonicGutter: false, simulate420: false, weldSeams: true,
    });
    assert.ok(withHarmonic.rmsMm < withoutHarmonic.rmsMm);

    // 2. Canonical seam welding mathematically eliminates hairline seam cracks (0.0000 mm)
    const unwelded = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 0.45, bits: 10, harmonicGutter: true, simulate420: false, weldSeams: false,
    });
    assert.ok(unwelded.activeSeamPairs > 50);
    assert.ok(unwelded.maxSeamCrackMm > 0.2);
    assert.equal(withHarmonic.maxSeamCrackMm, 0);
    const upload = gpu.createSeamUpload(atlas);
    const packed = upload.pack(withHarmonic);
    assert.equal(packed.length, new Set(atlas.seamPairs).size * 4);
    for (const v of atlas.seamPairs) {
      const offset = (upload.slots[v] - 1) * 4;
      assert.equal(packed[offset + 3], withHarmonic.weldedVertices[v]);
      for (let c = 0; c < 3; c++) assert.equal(packed[offset + c], withHarmonic.positions[3 * v + c]);
    }
    assert.equal(upload.pack(unwelded), null);
    const noisy = Float32Array.from(drapedFrame);
    for (let v = 0; v < meta.vertices; v++) {
      noisy[3*v+1] += ((Math.round(atlas.vertU[v])+Math.round(atlas.vertV[v])) & 1) ? -.016 : .016;
    }
    const perturbed = codec.encodeDecodeFrame(atlas, meta, noisy, bbox, {
      freqCutoff: 0.45, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true,
    }, drapedFrame);
    assert.equal(perturbed.activeSeamPairs, withHarmonic.activeSeamPairs);
    assert.deepEqual(perturbed.weldedVertices, withHarmonic.weldedVertices);
    assert.equal(codec.applySeamWeldAndMeasure(perturbed.positions, drapedFrame,
      atlas.seamPairs, meta.vertices, false).maxCrackMm, 0);
    for (let i = 0; i < meta.vertices; i++) {
      const p = 3*i;
      const distance = Math.hypot(...[0,1,2].map(k => perturbed.positions[p+k] - drapedFrame[p+k]));
      assert.equal(perturbed.vertexErrorMm[i], Math.fround(1000 * distance));
    }
    const invalid = drapedFrame.slice();
    invalid[0] = NaN;
    assert.throws(() => codec.encodeDecodeFrame(atlas, meta, noisy, bbox, {}, invalid), /Non-finite/);
    assert.throws(() => codec.encodeDecodeFrame(atlas, meta, noisy, bbox, {}, noisy.subarray(3)), /vertex count/);

    // 3. YUV 4:2:0 trap demonstrably degrades spatial accuracy vs full 4:4:4 / 3W×H luma
    const full444 = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 1.0, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true,
    });
    const bad420 = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 1.0, bits: 12, harmonicGutter: true, simulate420: true, weldSeams: true,
    });
    assert.ok(bad420.rmsMm > full444.rmsMm * 1.25);

    // 4. Full-sequence Pattern-Aligned Per-Panel 2D-DCT + Temporal-DPCM + RFC 1950 ZLIB benchmark
    const rep = codec.benchmarkSequenceCompression(
      atlas, meta, frames,
      { freqCutoff: 0.65, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true, dctQuantStep: 0.008 },
      (bytes) => deflateSync(bytes, { level: 9 }),
    );
    assert.equal(rep.worstSeamCrackMm, 0);
    assert.ok(rep.compressionRatioVsRaw > 250, `${name} ratio=${rep.compressionRatioVsRaw}`);
    assert.ok(rep.meanRmsMm < 2.6, `${name} meanRmsMm=${rep.meanRmsMm}`);
    assert.ok(rawBytes > 1_500_000);
  }
});

test("a flat patch and a 24 mm wave keep their spectra under rotation and translation", async () => {
  const { buildPatternAtlasFromUv, analyzeWrinkleSpectrum } = await loadTsModule("components/geometry-video/codec.ts");
  const uv = [], triangles = [], n = 12;
  for (let i = 0; i < n*n; i++) {
    uv.push(.01*(i%n), .01*Math.floor(i/n));
    if (i >= n && i%n) triangles.push(i-n-1,i-n,i, i,i-1,i-n-1);
  }
  const mesh = { vertices: n*n, triangles, panels: { front: [0,n*n] }, seams: {} };
  const atlas = buildPatternAtlasFromUv(mesh, uv, n, n);
  let original;
  for (const [s,c] of [[0,1],[.6,.8]]) {
    const placed = amplitude => Array.from({ length: n*n }, (_,i) => {
      const x = uv[2*i], z = amplitude * Math.cos((i%n+.5)*10*Math.PI/n);
      return [c*x-s*z, uv[2*i+1], s*x+c*z+.25];
    }).flat();
    const plane = placed(0);
    const flat = analyzeWrinkleSpectrum(atlas, mesh, plane, null, 0);
    assert.equal(flat.panels[0].dominantWavelengthMm, 0);
    assert.equal(flat.anyRingingOrJitterFlag, false);
    const wave = analyzeWrinkleSpectrum(atlas, mesh, placed(.0001), plane, 1, 0).panels[0];
    assert.ok(Math.abs(wave.dominantWavelengthMm - 24) < 1e-6);
    assert.ok(wave.highBandFrac > .999 && wave.temporalHfFlicker > .999);
    original ??= placed(.0001);
    const flicker = amplitude => analyzeWrinkleSpectrum(atlas, mesh, placed(amplitude), original, 1, 0).panels[0].temporalHfFlicker;
    assert.equal(flicker(.0001), 0);
    assert.ok(flicker(-.0001) > .999);
    assert.throws(() => analyzeWrinkleSpectrum(atlas, mesh, plane.slice(3), null, 0), /vertex count/);
  }
  for (const [ku, kv, aspect] of [[4,4,1], [4,2,1.05], [2,4,1]]) {
    const coords = uv.map((x,i) => i%2 ? x/aspect : x);
    const layout = buildPatternAtlasFromUv(mesh, coords, n, n);
    const phase = j => (j+.5)*Math.PI/n;
    const wave = Array.from({ length: n*n }, (_,i) => [
      coords[2*i], coords[2*i+1], .002*Math.cos(ku*phase(i%n))*Math.cos(kv*phase(Math.floor(i/n))),
    ]).flat();
    const p = analyzeWrinkleSpectrum(layout, mesh, wave, null, 0).panels[0];
    assert.ok(Math.abs(p.anisotropyUOverV - (ku/(kv*aspect))**2) < 1e-6);
  }
});

test("cloth ringing and the injected impulse survive changes of atlas resolution", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  for (const name of ["bolero", "trousers"]) {
    const { meta, frames } = await loadExhibit(name);
    const last = frames.length - 1, reference = frames[last].slice();
    let impulse;
    for (const side of [64, 96, 128, 192]) {
      const atlas = codec.buildPatternAtlas(meta, frames[0], side, side, reference);
      const diagnose = frame => codec.analyzeWrinkleSpectrum(atlas, meta, frame, frames[last-1], last, last-1);
      const clean = diagnose(reference);
      assert.equal(clean.diagnosticOnly, true);
      assert.equal(clean.anyRingingOrJitterFlag, false, `clean ${name} at ${side}`);
      if (name === "bolero") {
        assert.ok(clean.panels.every(p => p.dominantWavelengthMm > 15 && p.dominantWavelengthMm < 600));
      }
      const noisy = codec.injectCheckerboard(atlas, frames[last]);
      impulse ??= noisy;
      assert.deepEqual(noisy, impulse);
      assert.deepEqual(frames[last], reference);
      const flagged = diagnose(noisy);
      assert.equal(flagged.anyRingingOrJitterFlag, true, `noisy ${name} at ${side}`);
      assert.ok(flagged.maxHighBandFrac > clean.maxHighBandFrac * 2.5);
      assert.ok(flagged.maxTemporalHfFlicker > 0.35);
    }
  }
});

test("10-bit 3W×H luma shader math & live 4-neighbor finite-difference normals match analytical cloth surface", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const gpu = await loadTsModule("components/geometry-video/webgpuPlayer.ts", { "./codec": codec });

  // Verify WGSL shader exposes the expected entrypoints and textureLoad / 4-neighbor normal ops.
  assert.ok(gpu.LUMA_3W_WGSL.includes("fn vs_main"));
  assert.ok(gpu.LUMA_3W_WGSL.includes("fn fs_main"));
  assert.ok(gpu.LUMA_3W_WGSL.includes("textureLoad(uLumaTex"));

  // Verify IEEE-754 f32 -> f16 packing accuracy across [0, 1].
  assert.equal(gpu.f32ToF16(0), 0x0000);
  assert.equal(gpu.f32ToF16(1), 0x3c00);
  assert.equal(gpu.f32ToF16(0.5), 0x3800);
  assert.equal(gpu.f32ToF16(0.5 + 2 ** -12), 0x3800);
  assert.equal(gpu.f32ToF16(0.5 + 3 * 2 ** -12), 0x3802);
  assert.equal(gpu.f32ToF16(1 - 2 ** -12), 0x3c00);
  assert.equal(gpu.f32ToF16(2 ** -25), 0);
  assert.equal(gpu.f32ToF16(3 * 2 ** -25), 2);
  assert.equal(gpu.f32ToF16(2 ** -14 - 2 ** -25), 0x400);
  assert.throws(() => gpu.packAtlasRgbToLuma3w(new Float32Array(5), 2, 1), /channels/);
  assert.throws(() => gpu.packAtlasRgbToLuma3w(new Float32Array([0, NaN, 0]), 1, 1), /finite/);
  const rgb = new Float32Array([1, .5, 0, 65534/65535, .51, .03, .7, .4, .1, .71, .41, .11]);
  const scratch = new Float32Array(rgb.length);
  const planar = gpu.packAtlasRgbToLuma3w(rgb, 2, 2, scratch);
  assert.equal(planar, scratch);
  assert.deepEqual([...planar], [0,3,1,4,2,5,6,9,7,10,8,11].map(i => rgb[i]));
  assert.notEqual(planar[0], planar[1], "adjacent 16-bit coordinates stay distinct");
  assert.deepEqual([...gpu.packAtlasRgbToLuma3w(rgb, 2, 2, rgb)], [...planar]);

  // Verify 10-bit 3W×H luma decode + 4-neighbor normals on real draped bolero.
  const { meta, frames } = await loadExhibit("bolero");
  const atlas = codec.buildPatternAtlas(meta, frames[0], 64, 64, frames[frames.length - 1]);
  const bbox = codec.computeSequenceBBox(frames, meta.vertices);
  const last = frames[frames.length - 1];
  const [chX, chY, chZ] = codec.rasterizeFrame(atlas, meta, last, bbox, true);
  const luma10 = codec.packLuma3wFrame10Bit(chX, chY, chZ, atlas.width, atlas.height);
  const { positions, normals } = gpu.evaluateLuma3wShaderCpu(atlas, luma10, bbox);

  // Compute reference smooth vertex normals directly from the mesh triangles.
  const refN = new Float64Array(meta.vertices * 3);
  const tris = meta.triangles;
  for (let t = 0; t < tris.length; t += 3) {
    const a = tris[t] * 3, b = tris[t + 1] * 3, c = tris[t + 2] * 3;
    const e1x = last[b] - last[a], e1y = last[b + 1] - last[a + 1], e1z = last[b + 2] - last[a + 2];
    const e2x = last[c] - last[a], e2y = last[c + 1] - last[a + 1], e2z = last[c + 2] - last[a + 2];
    const nx = e1y * e2z - e1z * e2y, ny = e1z * e2x - e1x * e2z, nz = e1x * e2y - e1y * e2x;
    for (const v of [a, b, c]) { refN[v] += nx; refN[v + 1] += ny; refN[v + 2] += nz; }
  }

  let sqErr = 0, cosSum = 0;
  for (let v = 0; v < meta.vertices; v++) {
    const e = Math.hypot(positions[v * 3] - last[v * 3], positions[v * 3 + 1] - last[v * 3 + 1], positions[v * 3 + 2] - last[v * 3 + 2]) * 1000;
    sqErr += e * e;
    const rl = Math.hypot(refN[v * 3], refN[v * 3 + 1], refN[v * 3 + 2]) || 1;
    const dot = Math.abs(
      (normals[v * 3] * refN[v * 3] + normals[v * 3 + 1] * refN[v * 3 + 1] + normals[v * 3 + 2] * refN[v * 3 + 2]) / rl,
    );
    cosSum += dot;
  }
  const rmsMm = Math.sqrt(sqErr / meta.vertices);
  const meanAbsCos = cosSum / meta.vertices;
  assert.ok(rmsMm < 1.2, `10-bit 3W×H luma position RMS=${rmsMm.toFixed(2)} mm`);
  assert.ok(meanAbsCos > 0.96, `4-neighbor finite-diff normal alignment=${meanAbsCos.toFixed(4)}`);
});

test("published standalone .ftxgv v2 corpus files inflate via RFC 1950 ZLIB and decode cleanly", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const { restorePhysicalFrames, decodeRecording, decodeFtxgvResponse } = await loadTsModule("components/geometry-video/streamLoader.ts", { "./codec": codec });
  async function checkRecording(name, packed, stride, first, reference, source) {
    const bytes = await readFile(join(showcaseRoot, `public/exhibits/${name}.fp32z`));
    assert.deepEqual(bytes.subarray(16, 48), createHash("sha256").update(source).digest());
    const restore = (data, start = first) => restorePhysicalFrames(packed, new Response(data), stride, start);
    await assert.rejects(restore(bytes, first + 1), /Mismatched/);
    await assert.rejects(restorePhysicalFrames(packed, new Response(bytes), stride + 1, first), /Mismatched/);
    const corrupt = Buffer.from(bytes);
    corrupt[0] ^= 1;
    await assert.rejects(restore(corrupt), /Mismatched/);
    await assert.rejects(restore(bytes.subarray(0, 47)), /Mismatched/);
    await assert.rejects(restore(bytes.subarray(0, bytes.length - 4)));
    const assembly = packed.slice(stride, first * stride);
    await restore(bytes);
    const got = Buffer.from(packed.buffer, packed.byteOffset, packed.byteLength);
    assert.equal(got.length, reference.length);
    assert.equal(Buffer.compare(got.subarray(0, stride * 4), reference.subarray(0, stride * 4)), 0);
    assert.deepEqual(packed.subarray(stride, first * stride), assembly);
    assert.equal(Buffer.compare(got.subarray(first * stride * 4), reference.subarray(first * stride * 4)), 0);
    const prefix = await readFile(join(showcaseRoot, `public/exhibits/${name}.assembly.fp32z`));
    assert.deepEqual(prefix.subarray(16, 48), bytes.subarray(16, 48));
    const count = packed.length / stride;
    const decode = (a, b, n = count) => decodeRecording(new Response(a), new Response(b), stride, n, first);
    await assert.rejects(decode(bytes, prefix), /Mismatched/);
    const stale = Buffer.from(prefix);
    stale[47] ^= 1;
    await assert.rejects(decode(stale, bytes), /Mismatched FPZ1 recording sources/);
    await assert.rejects(decode(prefix.subarray(0, 47), bytes), /Mismatched/);
    await assert.rejects(decode(prefix, bytes, 1e12), /Mismatched/);
    const exact = await decode(prefix, bytes);
    assert.equal(Buffer.compare(Buffer.from(exact.buffer), reference), 0, `${name}: all ${count} recorded frames`);
    assert.ok(prefix.length + bytes.length < source.length / 2);
    return bytes.length;
  }
  const manifest = JSON.parse(await readFile(join(showcaseRoot, "public/exhibits/geometry-video-manifest.json"), "utf8"));
  assert.equal(manifest.display_transport_only, true);
  assert.equal(manifest.totals.exhibitsCount, 24);
  assert.ok(manifest.totals.diskReductionPct > 98.0, `reduction=${manifest.totals.diskReductionPct}%`);
  assert.equal(manifest.totals.worstSeamCrackMm, 0);

  for (const name of ["bolero", "trousers"]) {
    const { meta, frames } = await loadExhibit(name);
    const zlibBytes = await readFile(join(showcaseRoot, `public/exhibits/${name}.ftxgv`));
    const raw = inflateSync(zlibBytes);
    const { atlas, frames: dec, packed } = codec.decodeStandaloneStream(meta, new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength));
    assert.equal(dec.length, frames.length);
    const lastRef = frames[frames.length - 1];
    const lastDec = dec[dec.length - 1];
    const { maxCrackMm } = codec.applySeamWeldAndMeasure(lastDec, lastRef, atlas.seamPairs, meta.vertices, false);
    assert.equal(maxCrackMm, 0, `${name}.ftxgv seam crack must be 0.0000 mm`);
    const first = meta.frames.findIndex(f => f >= meta.phases.fold + meta.phases.zip - 1);
    const prefix = await decodeFtxgvResponse(meta, new Response(zlibBytes), { firstSewn: first, total: frames.length });
    assert.deepEqual(prefix.packed, packed.subarray(0, first * meta.vertices * 3));
    await assert.rejects(decodeFtxgvResponse(meta, new Response(zlibBytes), { firstSewn: first, total: frames.length + 1 }), /Mismatched/);
    packed.fill(0, prefix.packed.length);
    const source = await readFile(join(showcaseRoot, `public/exhibits/${name}.bin`));
    const precision = await checkRecording(name, packed, meta.vertices * 3, first, source, source);
    assert.ok(precision + zlibBytes.length < source.length / 3);
  }

  // The joint atlas remains available for codec comparisons. The exact player
  // uses the same static body plus two disjoint FPZ1 windows.
  const fullGz = await readFile(join(showcaseRoot, "public/exhibits/poses/ensemble.gz"));
  const bodyGz = await readFile(join(showcaseRoot, "public/exhibits/poses/ensemble-body.bin.gz"));
  const upperGv = await readFile(join(showcaseRoot, "public/exhibits/poses/ensemble-upper.ftxgv"));
  const lowerGv = await readFile(join(showcaseRoot, "public/exhibits/poses/ensemble-lower.ftxgv"));
  assert.ok(bodyGz.byteLength + upperGv.byteLength + lowerGv.byteLength < fullGz.byteLength * 0.05);

  const fullUnpacked = gunzipSync(fullGz);
  const bodyUnpacked = gunzipSync(bodyGz);
  const head = new DataView(bodyUnpacked.buffer, bodyUnpacked.byteOffset, bodyUnpacked.byteLength);
  const bn = head.getUint32(0, true), bi = head.getUint32(4, true);
  assert.equal(bodyUnpacked.byteLength, 8 + bn * 12 + bi * 4);
  assert.equal(Buffer.compare(bodyUnpacked, fullUnpacked.subarray(0, bodyUnpacked.byteLength)), 0);

  const boleroMeta = JSON.parse(await readFile(join(showcaseRoot, "public/exhibits/bolero.json"), "utf8"));
  const trousersMeta = JSON.parse(await readFile(join(showcaseRoot, "public/exhibits/trousers.json"), "utf8"));
  const jointMeta = JSON.parse(await readFile(join(showcaseRoot, "public/exhibits/poses/ensemble.json"), "utf8"));
  const uDec = codec.decodeStandaloneStream(boleroMeta, inflateSync(upperGv));
  const lDec = codec.decodeStandaloneStream(trousersMeta, inflateSync(lowerGv));
  assert.equal(uDec.frames.length, jointMeta.frames);
  assert.equal(lDec.frames.length, jointMeta.frames);
  const stride = 3 * (boleroMeta.vertices + trousersMeta.vertices);
  const joint = new Float32Array(stride * jointMeta.frames);
  for (let f = 0; f < jointMeta.frames; f++) {
    joint.set(uDec.frames[f], f * stride);
    joint.set(lDec.frames[f], f * stride + boleroMeta.vertices * 3);
  }
  const precision = await checkRecording("poses/ensemble", joint, stride, jointMeta.phases.fold + jointMeta.phases.zip - 1,
    fullUnpacked.subarray(bodyUnpacked.byteLength), fullGz);
  assert.ok(precision + bodyGz.length + upperGv.length + lowerGv.length < fullGz.length / 4);
});

test("the sewn ensemble keeps both skins on their own sides of the trouser folds", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const exhibit = path => readFile(join(showcaseRoot, "public/exhibits", path));
  const meta = JSON.parse(await exhibit("trousers.json"));
  const joint = JSON.parse(await exhibit("poses/ensemble.json"));
  const all = gunzipSync(await exhibit("poses/ensemble.gz"));
  const start = 8 + 12 * all.readUInt32LE(0) + 4 * all.readUInt32LE(4);
  const [top, n] = joint.counts;
  const frame = i => new Float32Array(all.buffer, all.byteOffset + start + 12 * (i * (top + n) + top), 3 * n);
  const shell = new ClothShell({ ...meta, seams: Object.values(meta.seams) }, .0011, frame(joint.frames - 1), 0);
  const board = frame(0);
  shell.rest(Float32Array.from({ length: 2 * n }, (_, i) => board[3 * (i >> 1) + 2 * (i % 2)]));
  const x = frame(joint.phases.fold + joint.phases.zip - 1);
  const source = x.slice();
  shell.update(x);
  assert.deepEqual(x, source);
  const pos = shell.geometry.attributes.position.array;
  const face = t => meta.triangles.slice(3 * t, 3 * t + 3);
  const [a, b] = [face(5423), face(3789)];
  const v = (array, i) => new THREE.Vector3().fromArray(array, i * 3);
  // Both opposing corners span the contact. This direction is common
  // to the two segments' normal planes, independent of the shell code.
  const axis = v(x,a[1]).sub(v(x,a[2])).cross(v(x,b[2]).sub(v(x,b[0]))).normalize();
  const gapMm = (points, pair) => {
    const project = f => f.flatMap(i => pair ? [i, i + n] : [i]).map(i => axis.dot(v(points,i)));
    const l = project(a), r = project(b);
    return 1000 * Math.max(Math.min(...l) - Math.max(...r), Math.min(...r) - Math.max(...l));
  };
  assert.ok(Math.abs(gapMm(x, false) - .95173) < .0001);
  assert.ok(gapMm(pos, true) > .01);
  assert.ok(shell.clearance.reducedVertices > 0);
  assert.equal(shell.clearance.unresolvedPairs, 0);
  // On this later fold the projection is positive in double precision
  // but can change sign in the actual Float32 vertex buffer.
  const tight = frame(112);
  shell.update(tight);
  const [i,j,k] = face(5940);
  const p = v(tight,j), normal = v(tight,k).sub(p).cross(v(tight,i).sub(p)).normalize();
  assert.ok(normal.dot(v(pos,j).sub(p)) >= 0);
  assert.ok(normal.dot(v(pos,j+n).sub(p)) <= 0);
  if (v(pos,j).equals(v(pos,j+n))) assert.ok(shell.clearance.collapsedVertices > 0);
  shell.dispose();
});

test("material changes retain independent yarn and leather pixels, repeat and sampling state", async () => {
  const weave = await loadTsModule("components/atelier3d/weave.ts", { three: THREE });
  const hashes = new Set();
  for (const make of [n => weave.weaveMaps("twill", n), n => weave.weaveMaps("plain", n), weave.leatherMaps]) {
    const first = make(2);
    const hash = maps => createHash("sha256").update(maps.colour.image.data).update(maps.normal.image.data).digest("hex");
    const expected = hash(first);
    hashes.add(expected);
    for (const tex of Object.values(first)) {
      tex.image.data.fill(0);
      tex.repeat.set(3, 5);
      tex.dispose();
    }
    const next = make(4);
    assert.equal(hash(next), expected);
    for (const tex of Object.values(next)) {
      assert.equal(tex.anisotropy, 4);
      assert.deepEqual(tex.repeat.toArray(), [1, 1]);
      tex.dispose();
    }
  }
  assert.equal(hashes.size, 3);
});

function borderMap(material) {
  const { vertexShader, fragmentShader } = THREE.ShaderLib.physical;
  const shader = { vertexShader, fragmentShader, uniforms: {} };
  material.onBeforeCompile(shader);
  return shader.uniforms.patternBorder.value;
}

function borderAt(map, u, v) {
  const { data, width, height } = map.image;
  const k = 4 * (Math.floor(u * width) + width * Math.floor(v * height));
  return [data[k] * .018 / 255, data[k+1] * .012 / 255, data[k+2], data[k+3]];
}

test("stitching turns the corner without filling a triangle or leaking onto a coincident cut piece", async () => {
  const cloth = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const weave = await loadTsModule("components/atelier3d/weave.ts", { three: THREE });
  const { dressCloth } = await loadTsModule("components/atelier3d/garment.ts", { three: THREE, "./cloth": cloth, "./weave": weave });
  const mesh = { vertices: 6, triangles: [0,1,2,3,4,5], panels: { first: [0,3], second: [3,6] },
    seams: [{ side_a: [0,1,2], side_b: [] }] };
  const tri = [0,.03, 0,0, .03,0];
  const flat = [...tri, ...tri];
  assert.throws(() => dressCloth(mesh, flat.slice(1), weave.fabrics.greenWool), /pattern coordinate/);
  for (const roundOutline of [false, true]) {
    const garment = dressCloth(mesh, flat, weave.fabrics.greenWool, { roundOutline });
    const map = borderMap(garment.materials[0]);
    assert.equal(borderMap(garment.materials[1]), map);
    const uv = garment.shell.geometry.attributes.borderUv;
    const sample = (base, x, y) => borderAt(map,
      uv.getX(base+1) + x * (uv.getX(base+2) - uv.getX(base+1)),
      uv.getY(base+1) + y * (uv.getY(base) - uv.getY(base+1)));
    const [cut, seam] = sample(0, 1/3, 1/3);
    assert.ok(Math.abs(seam - .01) < .0004 && Math.abs(cut - .01 / Math.SQRT2) < .0004);
    assert.equal(sample(0, .5, 0)[1], 0);
    assert.equal(sample(3, .5, 0)[0], 0);
    assert.equal(sample(3, .5, 0)[1], .012);
    const stitches = Array.from({ length: 30 }, (_, i) => sample(0, i/40, .17)[3]);
    assert.ok(Math.min(...stitches) < 64 && Math.max(...stitches) === 255);
    let disposed = 0;
    map.addEventListener("dispose", () => ++disposed);
    garment.dispose();
    assert.equal(disposed, 1);
  }
});

test("a satin panel keeps its own finish through refinement and the cut rim carries the panel dye", async () => {
  const cloth = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const weave = await loadTsModule("components/atelier3d/weave.ts", { three: THREE });
  const { dressCloth } = await loadTsModule("components/atelier3d/garment.ts", { three: THREE, "./cloth": cloth, "./weave": weave });
  const mesh = { vertices: 6, triangles: [0,1,2, 3,4,5], seams: [], panels: { wool: [0,3], satin: [3,6] } };
  const flat = [0,0, .02,0, .02,.02, .03,0, .05,0, .03,.02];
  const satin = { ...weave.fabrics.rustTwill, finish: "silk", yarnPitchMm: .45 };
  for (const roundOutline of [false, true]) {
    const garment = dressCloth(mesh, flat, weave.fabrics.navyTwill, { roundOutline, panelFabrics: new Map([["satin", satin]]) });
    const geo = garment.mesh.geometry, size = roundOutline ? 12 : 3;
    garment.tints([0,0,1, 0,0,1, 0,0,1, 1,0,0, 1,0,0, 1,0,0]);
    garment.update(flat.flatMap((x, i) => i % 2 ? [x, 0] : [x]));
    const [w, s, woolBack, satinBack, edge] = geo.groups;
    assert.equal(w.count, size);
    assert.equal(s.start, size);
    assert.equal(s.count, size);
    assert.equal(garment.materials[w.materialIndex].anisotropy, 0);
    assert.ok(garment.materials[s.materialIndex].anisotropy > 0);
    assert.equal(woolBack.start, 2*size);
    assert.equal(woolBack.count, size);
    assert.equal(satinBack.start, 3*size);
    assert.equal(satinBack.count, size);
    const inner = garment.materials[satinBack.materialIndex];
    assert.equal(inner.anisotropy, 0);
    assert.ok(inner.roughness > garment.materials[s.materialIndex].roughness);
    assert.equal(inner.map.repeat.x, garment.materials[s.materialIndex].map.repeat.x);
    assert.notEqual(inner.map.repeat.x, garment.materials[woolBack.materialIndex].map.repeat.x);
    assert.equal(edge.start, 4*size);
    assert.equal(edge.start + edge.count, geo.index.count);
    const edgeRed = Array.from(geo.index.array.slice(edge.start), i => geo.attributes.color.getX(i));
    assert.deepEqual(new Set(edgeRed), new Set([0, 1]));
    assert.equal(garment.materials[edge.materialIndex].vertexColors, true);
    for (const material of garment.materials) {
      const { vertexShader, fragmentShader } = THREE.ShaderLib[material.isMeshPhysicalMaterial ? "physical" : "standard"];
      const program = { vertexShader, fragmentShader, uniforms: {} };
      material.onBeforeCompile(program);
      assert.equal(program.vertexShader.includes("centroid out vec2 coveredZW"), roundOutline);
      assert.equal(program.fragmentShader.includes("gl_FragDepth = .5 * (coveredZW.x"), roundOutline);
      if (material.isMeshPhysicalMaterial) {
        assert.equal(geo.attributes.press.itemSize, 3);
        assert.match(program.vertexShader, /attribute vec3 press;/);
        // Extrapolation at a partly covered pixel can otherwise feed a negative strain to sqrt.
        assert.match(program.fragmentShader, /max\(clothPress\.z, difference\)/);
      }
    }
    garment.dispose();
  }
});

test("mixed panels retain their own thickness, share a closed seam and reopen on rewind", async () => {
  const cloth = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const weave = await loadTsModule("components/atelier3d/weave.ts", { three: THREE });
  const { dressCloth } = await loadTsModule("components/atelier3d/garment.ts", { three: THREE, "./cloth": cloth, "./weave": weave });
  const mesh = { vertices: 6, triangles: [0,1,2, 3,4,5], panels: { first: [0,3], second: [3,6] },
    weld: [0,1,2,1,3,2], seams: [{ side_a: [1,2], side_b: [3,5] }] };
  const flat = [0,0, .03,0, 0,.03, .03,0, .03,.03, 0,.03];
  const sewn = flat.flatMap((p, i) => i % 2 ? [p, 0] : [p]);
  const open = sewn.map((p, i) => i >= 9 && i%3 === 0 ? p+.1 : p);
  const wool = weave.fabrics.navyTwill, satin = { ...wool, thickness: .0009, finish: "silk" };
  for (const scale of [[1], [1,1,1,1,1,1.1], [1,1,1,NaN,1,1]]) {
    assert.throws(() => new cloth.ClothShell(mesh, .001, sewn, 1, Float32Array.from(scale)), /thickness fraction/);
  }
  for (const [first, second, thickness] of [[wool, satin], [satin, wool], [wool, satin, .0008], [wool, satin, 0]]) {
    const garment = dressCloth(mesh, flat, first, { sewn, thickness, roundOutline: true, panelFabrics: new Map([["second", second]]) });
    const p = garment.shell.geometry.attributes.position;
    const h = f => (thickness ?? .55*f.thickness)/2;
    for (const pose of [open, sewn, open]) {
      garment.update(pose);
      assert.ok(Math.abs(p.getZ(0) - h(first)) < 1e-9);
      assert.ok(Math.abs(p.getZ(4) - h(second)) < 1e-9);
      const seam = Math.min(h(first), h(second));
      for (const [a,b] of [[1,3], [2,5]]) {
        assert.ok(Math.abs(p.getZ(a) - (pose === sewn ? seam : h(first))) < 1e-9);
        assert.ok(Math.abs(p.getZ(b) - (pose === sewn ? seam : h(second))) < 1e-9);
        if (pose === sewn) assert.equal(p.getZ(a), p.getZ(b));
      }
    }
    garment.dispose();
  }
});

test("trim anchors follow the actual outer faces through two levels of curved subdivision", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const mesh = { vertices: 4, triangles: [0,1,2, 2,1,3], seams: [] };
  const points = [0,0,0, .03,0,0, 0,.03,0, .03,.03,.012];
  for (const levels of [0, 1, 2]) {
    const shell = new ClothShell(mesh, .0011, undefined, levels);
    shell.rest([0,0, .03,0, 0,.03, .03,.03]);
    // Interpolate coarse barycentric coordinates independently through
    // the shell's own vertex attributes. Read back every child's interior.
    const basis = shell.attribute("basis", [1,0,0,0, 0,1,0,0, 0,0,1,0, 0,0,0,1], 4);
    for (const height of [0, .012, -.012]) {
      points[11] = height;
      shell.update(points);
      const { index, attributes, groups } = shell.geometry;
      for (let i = 0; i < groups[0].count; i+=3) {
        const coarse = Math.floor(i / (3 * 4**levels));
        const expected = new THREE.Vector3(), actual = new THREE.Vector3();
        const weights = [0,0,0];
        for (const [k,w] of [.2,.35,.45].entries()) {
          const v = index.array[i+k];
          expected.addScaledVector(new THREE.Vector3().fromBufferAttribute(attributes.position, v), w);
          for (let j = 0; j < 3; j++) weights[j] += w * basis.array[4*v+mesh.triangles[3*coarse+j]];
        }
        const direction = new THREE.Vector3();
        shell.facePoint(coarse, weights[0], weights[1], actual, direction);
        assert.ok(actual.distanceTo(expected) < 1e-9);
        const corner = k => new THREE.Vector3().fromBufferAttribute(attributes.position, index.array[i+k]);
        const face = new THREE.Triangle(corner(0), corner(1), corner(2));
        assert.ok(direction.distanceTo(face.getNormal(new THREE.Vector3())) < 1e-9);
        if (height === 0) assert.ok(Math.abs(actual.z - .00055) < 1e-9);
      }
    }
    shell.dispose();
  }
});

test("pelisse ties follow every row from its own toggle to the braid on the same front", async () => {
  const { pelisseTies } = await loadTsModule("components/atelier3d/trim.ts", { three: THREE });
  const outfits = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-ensembles.json")));
  for (const [size, { source }] of Object.entries(outfits["hussar-pelisse"])) {
    const file = join(showcaseRoot, "public", source);
    const layout = JSON.parse(await readFile(file + ".json"));
    const bin = gunzipSync(await readFile(file + ".gz"));
    const offset = 16 + 12 * bin.readUInt32LE(0) + 4 * bin.readUInt32LE(4);
    const flat = new Float32Array(bin.buffer, bin.byteOffset + offset, 2 * layout.vertices);
    const ties = pelisseTies(layout, flat);
    for (const instance of ["pelisse::front.L", "pelisse::front.R"]) {
      const [lo, hi] = layout.panels[instance];
      const row = ties.filter(t => t.instance === instance);
      // Two cords to a row, from one toggle.
      assert.equal(row.length, 2 * (size === "child-5y" ? 13 : 16));
      assert.equal(new Set(row.map(t => t.anchors.slice(0, 3).join())).size, row.length / 2);
      for (const { anchors } of row) {
        assert.ok(layout.buttons.some(b => b.instance === instance && b.anchor.join() === anchors.slice(0, 3).join()));
        assert.ok(layout.cords.some(c => c.instance === instance && c.anchors.slice(0, 3).join() === anchors.slice(-3).join()));
        for (let i = 0; i < anchors.length; i += 3) {
          const k = 3 * anchors[i];
          assert.ok(layout.triangles.slice(k, k+3).every(v => v >= lo && v < hi));
        }
      }
    }
  }
});

test("the 1761 dolman carries every cord and button on the live shell through bending and rewind", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const { makeTrim, matchesTrim } = await loadTsModule("components/atelier3d/trim.ts", { three: THREE });
  const dir = join(showcaseRoot, "public/live/dolman");
  const h = JSON.parse(await readFile(join(dir, "garment.json")));
  const pack = JSON.parse(await readFile(join(showcaseRoot, "public", h.source.drape)));
  const bin = await readFile(join(dir, "garment.bin"));
  const arr = (key, Type) => new Type(bin.buffer, bin.byteOffset + h.arrays[key].offset, h.arrays[key].count);
  const triangles = arr("mesh_triangles", Uint32Array), x = arr("mesh_xyz", Float32Array);
  const matches = (layout, hash = h.source.pc2_sha256) => matchesTrim(layout, hash, triangles, h.display);
  assert.ok(matches(pack));
  assert.ok(!matches(pack, "other"));
  for (const key of ["panels", "triangles", "cords", "buttons"]) assert.equal(matches({ ...pack, [key]: undefined }), false);
  for (const anchor of [[1, NaN, .2], [triangles.length / 3, .1, .5], [.5, .3, .2], [1, .6, .5], [1, .2]]) {
    assert.equal(matches({ ...pack, buttons: [{ anchor }] }), false);
    assert.equal(matches({ ...pack, cords: [{ width_mm: 3, anchors: [0,0,0,...anchor] }] }), false);
  }
  const changed = structuredClone(pack);
  changed.triangles.reverse();
  assert.ok(!matches(changed));
  changed.triangles.reverse();
  changed.panels[h.display.pieces[0].id][1]--;
  assert.ok(!matches(changed));
  assert.equal(pack.cords.length, 24);
  assert.equal(pack.buttons.length, 24);
  const shell = new ClothShell({ triangles, vertices: pack.vertices, seams: h.display.seams,
    weld: arr("weld", Uint32Array) }, .0011, x, 1);
  const trim = makeTrim(pack, x, { wardrobe: true });
  const [braid, buttons] = trim.group.children;
  assert.equal(trim.group.children.length, 2);
  const p = braid.geometry.attributes.position;
  const bent = Float32Array.from(x, (v,i) => i%3 === 1 ? v + .15*x[i-1]**2 : v);
  const point = new THREE.Vector3(), contact = new THREE.Vector3(), matrix = new THREE.Matrix4();
  const poses = [];
  for (const pose of [x, bent, x]) {
    shell.update(pose);
    trim.update(shell);
    assert.equal(braid.geometry.attributes.position, p);
    let start = 0;
    for (const { anchors } of pack.cords) {
      for (let i = 0; i < anchors.length; i += 3) {
        shell.facePoint(anchors[i], anchors[i+1], anchors[i+2], point);
        // The two corners of the channel's underside straddle the attachment.
        contact.fromBufferAttribute(p, start+9).lerp(new THREE.Vector3().fromBufferAttribute(p, start+10), .5);
        assert.ok(point.distanceTo(contact) < 1e-7);
        start += 11;
      }
    }
    assert.equal(start, p.count);
    const reference = new THREE.BufferGeometry().setIndex(braid.geometry.index).setAttribute("position", p);
    reference.computeVertexNormals();
    assert.deepEqual(braid.geometry.attributes.normal.array, reference.attributes.normal.array);
    reference.dispose();
    assert.equal(buttons.count, 24);
    pack.buttons.forEach(({ anchor }, i) => {
      shell.facePoint(...anchor, point);
      buttons.getMatrixAt(i, matrix);
      contact.set(0,0,buttons.geometry.boundingBox.min.z).applyMatrix4(matrix);
      assert.ok(point.distanceTo(contact) < 1e-7);
    });
    poses.push(createHash("sha256").update(p.array).update(buttons.instanceMatrix.array).digest("hex"));
  }
  assert.notEqual(poses[0], poses[1]);
  assert.equal(poses[0], poses[2]);
  trim.dispose();
  shell.dispose();
});

test("both turned cuffs match the printable point and meet across the mirrored sleeve seams in live and replay charts", async () => {
  const dir = join(showcaseRoot, "public");
  const json = async path => JSON.parse(await readFile(join(dir, path + ".json")));
  const pattern = await json("exhibits/hussar/dolman-pattern");
  const { dolmanCuffs } = await loadTsModule("components/hussar/cuff.ts", {
    three: THREE, "../../public/exhibits/hussar/dolman-pattern.json": { default: pattern },
  });
  const pack = await json("exhibits/hussar/dolman"), live = await json("live/dolman/garment");
  const raw = gunzipSync(await readFile(join(dir, "exhibits/hussar/dolman.gz")));
  const board = new Float32Array(raw.buffer, raw.byteOffset + 16 + 12*raw.readUInt32LE(0) + 4*raw.readUInt32LE(4), 2*pack.vertices);
  const bin = await readFile(join(dir, "live/dolman/garment.bin")), { offset, count } = live.arrays.mesh_pattern_mm;
  const flat = Float32Array.from(new Float32Array(bin.buffer, bin.byteOffset + offset, count), x => x/1000);
  const { uv, heights, colour } = dolmanCuffs(flat, pack.panels, Object.fromEntries(live.display.seams.map(s => [s.id,s])));
  const yellow = dolmanCuffs(board, pack.panels, pack.seams, "Yellow");
  // The centre fronts meet in the solve. Their binding is a finish on the
  // two outsides, independent of the free hem and the pale lining.
  const cloth = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const weave = await loadTsModule("components/atelier3d/weave.ts", { three: THREE });
  const { dressCloth } = await loadTsModule("components/atelier3d/garment.ts", { three: THREE, "./cloth": cloth, "./weave": weave });
  const opening = pack.seams.dolman_front_closure;
  const jacket = dressCloth({ vertices: pack.vertices, triangles: pack.triangles, seams: Object.values(pack.seams),
    panels: pack.panels }, board, weave.fabrics.dolmanBlue, { cuffs: yellow, boundOpening: opening, roundOutline: true });
  const { openingDistance, borderUv } = jacket.mesh.geometry.attributes;
  const borders = borderMap(jacket.materials[0]);
  for (const side of [opening.side_a, opening.side_b]) {
    for (const i of side) assert.ok(openingDistance.getX(i) < 1e-6);
    const middle = side[Math.floor(side.length / 2)];
    const [cutDistance, seamDistance] = borderAt(borders, borderUv.getX(middle), borderUv.getY(middle));
    assert.ok(cutDistance > .01 && seamDistance < .0005);
  }
  for (const [id,[lo,hi]] of Object.entries(pack.panels)) if (!id.startsWith("dolman_front.")) {
    for (let i = lo; i < hi; i++) assert.ok(openingDistance.getX(i) > .07);
  }
  for (const [i, surface] of jacket.materials.slice(0,2).entries()) {
    const { vertexShader, fragmentShader } = THREE.ShaderLib.physical;
    const program = { vertexShader, fragmentShader, uniforms: {} };
    surface.onBeforeCompile(program);
    assert.equal(program.vertexShader.includes("openingDistance"), i === 0);
    if (i === 0) assert.equal(program.uniforms.cuffCord.value.getHexString(), yellow.cord.slice(1));
  }
  jacket.dispose();
  const fore = pack.seams.dolman_forearm_L;
  const changed = seam => dolmanCuffs(board, pack.panels, { ...pack.seams, dolman_forearm_L: seam });
  assert.deepEqual(changed({ side_a: fore.side_b, side_b: fore.side_a }).uv, yellow.uv);
  assert.equal(changed(undefined), undefined);
  assert.equal(changed({ side_a: fore.side_a, side_b: fore.side_b.slice(1) }), undefined);
  assert.equal(changed({ side_a: fore.side_a.slice(0,2), side_b: fore.side_b.slice(0,2) }), undefined);
  assert.equal(changed({ side_a: fore.side_b, side_b: fore.side_b }), undefined);
  assert.notEqual(yellow.colour, colour);
  assert.ok(uv.every((x,i) => Math.abs(x-yellow.uv[i]) < .00001));
  const piece = p => p.pieces.find(x => x.id === "dolman_cuff");
  const { vertices: v } = piece(pattern);
  for (const regiment of ["blue","yellow"]) {
    const cut = piece(await json("patterns/hussar-"+regiment));
    assert.deepEqual(cut.vertices, v);
    assert.deepEqual(cut.edges, piece(pattern).edges);
  }
  for (const [x,y] of [v.v3,v.v4,v.v5,v.v6]) {
    assert.ok(Math.abs(1000*heights[Math.round(x/v.v2[0]*(heights.length-1))]-y) < .12);
  }
  for (const side of ["L","R"]) {
    for (const join of ["forearm","elbow"]) {
      const s = pack.seams["dolman_"+join+"_"+side];
      const wristFirst = ids => ids.toSorted((a,b) => flat[2*a+1]-flat[2*b+1]);
      const top = wristFirst(s.side_a), under = wristFirst(s.side_b);
      const split = v.v1[0]/v.v2[0];
      for (let k = 0; k <= 6; k++) {
        const a = top[k]*2, b = under[k]*2;
        assert.ok(Math.abs(uv[a]-(join === "elbow" ? split : 0)) < 1e-6);
        assert.ok(Math.abs(uv[b]-(join === "elbow" ? split : 1)) < 1e-6);
        assert.ok(Math.abs(uv[a+1]-uv[b+1]) < 1e-6);
        if (!k) assert.ok(Math.abs(uv[a+1]) < 1e-6);
        else assert.ok(uv[a+1] > uv[2*top[k-1]+1]);
      }
      assert.ok(uv[2*top[6]+1] > .091);
    }
  }
});

test("cut-on-fold braid follows both halves of the Hussar back and collar on their own triangles", async () => {
  const { unfoldCords } = await loadTsModule("components/atelier3d/garment.ts", { three: THREE, "./cloth": {}, "./weave": {} });
  const outfits = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-ensembles.json")));
  for (const entry of Object.values(outfits["hussar-dolman"])) {
    const base = join(showcaseRoot, "public", entry.source);
    const pack = JSON.parse(await readFile(base + ".json"));
    const raw = gunzipSync(await readFile(base + ".gz"));
    const at = 16 + 12*raw.readUInt32LE(0) + 4*raw.readUInt32LE(4);
    const flat = new Float32Array(raw.buffer, raw.byteOffset + at, 2*pack.vertices);
    const cords = unfoldCords(pack, flat, entry.cloths.foldNormals);
    const xy = (line, i) => {
      const face = 3*line[i], a = line[i+1], b = line[i+2];
      return [0, 1].map(j => a*flat[2*pack.triangles[face]+j] + b*flat[2*pack.triangles[face+1]+j]
        + (1-a-b)*flat[2*pack.triangles[face+2]+j]);
    };
    for (const panel of ["dolman::back", "dolman::collar"]) {
      const [lo, hi] = pack.panels[panel];
      const xs = flat.slice(lo*2, hi*2).filter((_, i) => i%2 === 0);
      const span = Math.min(...xs) + Math.max(...xs);
      const lines = cords.filter(c => c.instance === panel);
      const n = pack.cords.filter(c => c.instance === panel).length;
      assert.ok(n > 0);
      assert.equal(lines.length, 2*n);
      for (let k = 0; k < n; k++) {
        const a = lines[k].anchors, b = lines[k+n].anchors;
        assert.equal(a.length, b.length);
        for (let i = 0; i < a.length; i += 3) {
          const [x, y] = xy(a, i), [u, v] = xy(b, i);
          assert.ok(Math.hypot(x+u-span, y-v) < 1e-6);
          const vertex = pack.triangles[b[i]*3];
          assert.ok(vertex >= lo && vertex < hi);
        }
      }
    }
  }
  // The diagonal of this square is the fold. A cord on it is already complete.
  const pack = { panels: { bib: [0,4] }, triangles: [0,1,2, 0,2,3], cords: [
    { instance: "bib", anchors: [0,1,0, 0,0,0] }, { instance: "bib", anchors: [0,1,0, 0,0,1] },
  ] };
  const cords = unfoldCords(pack, new Float32Array([0,0, 1,0, 1,1, 0,1]), { bib: [Math.SQRT1_2, -Math.SQRT1_2] });
  assert.equal(cords.length, 3);
  assert.equal(cords[2].anchors[3], 1);
});

test("the Renaissance neck band crosses the fold without two open ends", async () => {
  const { unfoldCords } = await loadTsModule("components/atelier3d/garment.ts", { three: THREE, "./cloth": {}, "./weave": {} });
  const data = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-data.json")));
  const entry = data["renaissance-dress"]["toddler-2y"].dress.drape;
  const base = join(showcaseRoot, "public", entry.source);
  const pack = JSON.parse(await readFile(base + ".json"));
  const raw = gunzipSync(await readFile(base + ".gz"));
  const at = 16 + 12*raw.readUInt32LE(0) + 4*raw.readUInt32LE(4);
  const flat = new Float32Array(raw.buffer, raw.byteOffset + at, 2*pack.vertices);
  const bands = unfoldCords(pack, flat, entry.cloths.foldNormals, "stomacher").filter(c => c.instance === "stomacher");
  assert.equal(bands.length, 1);
  const original = pack.cords.find(c => c.instance === "stomacher").anchors;
  const path = bands[0].anchors;
  assert.equal(path.length, original.length*2);
  assert.deepEqual(Array.from(path.slice(original.length)), original);
  const xs = [];
  for (let i = 0; i < path.length; i += 3) {
    const k = 3*path[i], a = path[i+1], b = path[i+2];
    xs.push(a*flat[2*pack.triangles[k]] + b*flat[2*pack.triangles[k+1]] + (1-a-b)*flat[2*pack.triangles[k+2]]);
  }
  assert.ok(xs[0]-xs.at(-1) > .119);
  assert.ok(xs.slice(1).every((x, i) => x < xs[i] && xs[i]-x < .004));
});

test("the woven shell closes cut edges and keeps both sides welded through a fold", async () => {
  const cloth = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const weave = await loadTsModule("components/atelier3d/weave.ts", { three: THREE });
  const { dressCloth } = await loadTsModule("components/atelier3d/garment.ts", { three: THREE, "./cloth": cloth, "./weave": weave });
  const mesh = { vertices: 6, triangles: [0, 1, 2, 3, 4, 5], seams: [{ side_a: [1, 2], side_b: [3, 5] }], weld: [0, 1, 2, 1, 3, 2] };
  const flat = [0, 0, .02, 0, .02, .02, .02, 0, .04, 0, .02, .02];
  const garment = dressCloth(mesh, flat, weave.fabrics.greenWool);
  const geo = garment.mesh.geometry;
  assert.equal(geo.groups[2].count, 4 * 6);
  for (const angle of [0, 1.2, 2.9, 0]) {
    const points = flat.flatMap((x, i) => i % 2 ? [x, 0] : [x]);
    points[12] = .02 + .02 * Math.cos(angle);
    points[14] = .02 * Math.sin(angle);
    garment.update(points);
    const pos = geo.attributes.position.array;
    assert.ok(pos.every(Number.isFinite) && geo.attributes.normal.array.every(Number.isFinite));
    for (const offset of [0, 18]) for (const [a, b] of [[1, 3], [2, 5]]) {
      for (let k = 0; k < 3; k++) assert.equal(pos[offset + a * 3 + k], pos[offset + b * 3 + k]);
    }
    for (let i = 0; i < 18; i++) assert.ok(Math.abs(.5 * (pos[i] + pos[18 + i]) - points[i]) < 1e-8);
    if (angle === 0) assert.ok(pos[2] - pos[20] > .001);
    if (angle === 2.9) assert.ok(Math.hypot(pos[3] - pos[21], pos[5] - pos[23]) > 0);
  }
  // A narrow panel on a much larger one. The area-weighted shading normal
  // points behind the narrow panel at 120°. Both have a common outward side.
  const folded = [0,0,0, .02,0,0, .02,.02,0, .02,0,0, .019,0,.001 * Math.sqrt(3), .02,.02,0];
  garment.update(folded);
  for (const levels of [0, 1, 2]) {
    const shell = new cloth.ClothShell(mesh, garment.shell.thickness, undefined, levels);
    shell.update(folded);
    const { index, groups, attributes } = shell.geometry;
    for (const { start, count } of groups.slice(0, 2)) {
      for (let k = start; k < start + count; k += 3) {
        const p = [0,1,2].map(j => new THREE.Vector3().fromBufferAttribute(attributes.position, index.getX(k+j)));
        const outward = new THREE.Triangle(...p).getNormal(new THREE.Vector3());
        for (let j = k; j < k+3; j++) {
          const n = new THREE.Vector3().fromBufferAttribute(attributes.normal, index.getX(j));
          assert.ok(Math.abs(n.length()-1) < 1e-6 && n.dot(outward) > 0, `fold level ${levels} corner ${j}`);
        }
      }
    }
    shell.dispose();
  }
  const xyz = geo.attributes.position.array;
  for (const v of [1, 2, 3, 5]) {
    const dx = xyz[3 * v] - xyz[18 + 3 * v], dz = xyz[3 * v + 2] - xyz[20 + 3 * v];
    assert.ok(dz > 0 && -Math.sqrt(3) * dx - dz > 0, "both panels must have an outward offset");
    assert.ok(Math.hypot(dx, dz) <= garment.shell.thickness + 1e-8);
  }
  for (const offset of [0, 18]) for (const [a, b] of [[1, 3], [2, 5]]) {
    for (let k = 0; k < 3; k++) assert.equal(xyz[offset + a * 3 + k], xyz[offset + b * 3 + k]);
  }
  folded[14] = 0; // Exact 180° reversal has no common outward direction.
  garment.update(folded);
  for (let j = 3; j < 6; j++) assert.equal(xyz[j], xyz[j + 18]);
  garment.shell.thickness = 0;
  garment.update(flat.flatMap((x, i) => i % 2 ? [x, 0] : [x]));
  assert.equal(geo.attributes.position.array[2], geo.attributes.position.array[20]);
  garment.dispose();
});

test("close layers leave room for both skins and the open rim without moving the pattern", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const panel = [0,0,0, .03,0,0, 0,.03,0];
  for (const winding of [[3,4,5], [3,5,4]]) {
    const shell = new ClothShell({ vertices: 9, triangles: [0,1,2, ...winding, 6,7,8], seams: [] }, .001, undefined, 0);
    // Cross the thickness threshold in small increments, then open and return.
    for (const gap of [.0004, .00115, .00085, .0012, .004, .0004]) {
      const x = Float32Array.from([...panel, ...panel.map((p, k) => k % 3 === 2 ? gap : p),
        ...panel.map((p, k) => k % 3 === 0 ? p + .1 : p)]);
      const source = x.slice();
      shell.update(x);
      const pos = shell.geometry.attributes.position.array;
      let lower = -Infinity, upper = Infinity;
      for (let i = 0; i < pos.length; i += 3) {
        if (pos[i] > .09) { assert.ok(Math.abs(Math.abs(pos[i+2]) - .0005) < 1e-9); continue; }
        // The first three vertices of each skin and each rim ring belong to the lower panel.
        if ((i / 3) % 9 < 3) lower = Math.max(lower, pos[i+2]);
        else upper = Math.min(upper, pos[i+2]);
      }
      assert.ok(lower < upper && lower > 0 && upper < gap, JSON.stringify({ gap, lower, upper }));
      assert.deepEqual(x, source);
      for (let i = 0; i < x.length; i++) assert.ok(Math.abs((pos[i] + pos[i + x.length]) / 2 - x[i]) < 1e-8);
      assert.equal(shell.clearance.reducedVertices, gap < .001 ? 6 : 0);
      assert.equal(shell.clearance.unresolvedPairs, 0);
    }
    shell.dispose();
  }
});

test("fold lighting measures the same mean curvature across sleeve diagonals and uneven rows", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const radius = .04, columns = 16;
  for (const detail of [0, 1]) for (const reverse of [false, true]) {
    const x = [], triangles = [];
    for (const y of [-.06, -.008, 0, .027, .045]) for (let i = 0; i < columns; i++) {
      const a = 2 * Math.PI * i / columns;
      x.push(radius * Math.sin(a), y, radius * Math.cos(a));
    }
    for (let row = 0; row < 4; row++) for (let i = 0; i < columns; i++) {
      const a = columns * row + i, b = columns * row + (i + 1) % columns;
      const c = a + columns, d = b + columns;
      if (i % 2) triangles.push(a, b, c, c, b, d);
      else triangles.push(a, b, d, a, d, c);
    }
    if (reverse) triangles.reverse();
    const shell = new ClothShell({ vertices: x.length / 3, triangles, seams: [] }, .001, x, detail);
    shell.update(x);
    const bend = shell.geometry.getAttribute("fold");
    const expected = (reverse ? 1 : -1) / (2 * radius);
    for (let i = 2 * columns; i < 3 * columns; i++) {
      assert.ok(Math.abs(bend.getX(i) - expected) < .001, `vertex ${i} got ${bend.getX(i)} per metre`);
    }
    shell.dispose();
  }
});

test("a moving crease lights the ridge and valley with opposite signs and clears when flat", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const x = [], triangles = [];
  for (let row = 0; row < 3; row++) for (let i = 0; i < 5; i++) {
    x.push((i - 2) * .02, row * .02, 0);
    const a = row * 5 + i;
    if (row < 2 && i < 4) triangles.push(a, a+1, a+6, a, a+6, a+5);
  }
  const shell = new ClothShell({ vertices: 15, triangles, seams: [] }, .001, x, 1);
  for (const slope of [-1, 1, 0]) {
    for (let i = 0; i < 15; i++) x[3*i + 2] = slope * Math.abs(x[3*i]);
    shell.update(x);
    const bend = shell.geometry.getAttribute("fold");
    assert.equal(bend.getX(5), 0);
    assert.equal(bend.getX(9), 0);
    if (slope) assert.ok(slope * bend.getX(7) > Math.abs(bend.getX(6)));
    else assert.equal(bend.getX(7), 0);
  }
  shell.dispose();
});

test("rounded sleeve follows a cylinder, keeps its weld and yields to a nearby form", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  // Three panels on a 40 mm cylinder. Each has its own cut vertices.
  const radius = .04, chord = radius * Math.cos(.2);
  const x = [], triangles = [], weld = [];
  for (let j = 0; j < 3; j++) {
    const a = 4 * j;
    for (const i of [j, j + 1]) for (const y of [-.01, .01]) {
      const angle = .4 * (i - 1.5);
      x.push(radius * Math.sin(angle), y, radius * Math.cos(angle));
      weld.push(2 * i + Number(y > 0));
    }
    triangles.push(a, a+2, a+3, a, a+3, a+1);
  }
  const topology = { vertices: weld.length, triangles, weld, seams: [] };
  const shell = new ClothShell(topology, .001, x, 1);
  const geo = shell.geometry, pos = geo.attributes.position.array;
  const reverse = geo.index.array[geo.groups[1].start] - geo.index.array[0];
  const mid = geo.index.array[24 + 2]; // centre panel's diagonal
  const z = () => .5 * (pos[3*mid+2] + pos[3*(mid+reverse)+2]);
  shell.update(x);
  assert.ok(Math.abs(z() - radius) < .0001, `rounded radius ${z()}`);
  for (const side of [0, reverse]) {
    const at = k => 3 * (geo.index.array[k] + side);
    // Matching cut copies of the first and second panels' common edge.
    assert.deepEqual(pos.slice(at(5), at(5)+3), pos.slice(at(38), at(38)+3));
  }
  const plane = chord + .0008;
  shell.update(x, { points: Float32Array.of(-.06,-.04,plane, .06,-.04,plane, 0,.05,plane), triangles: [0,1,2] });
  assert.ok(shell.clearance.formChecked && pos[3*mid+2] < plane);
  assert.ok(z() >= chord - 1e-8 && z() < chord + .0004);
  for (let i = 0; i < x.length; i++) assert.ok(Math.abs(.5 * (pos[i] + pos[3*reverse+i]) - x[i]) < 1e-8);
  shell.thickness = 0;
  shell.update(x);
  assert.ok(Math.abs(z() - chord) < 1e-8);
  shell.dispose();

  // Two facing sleeves have 0.2 mm left after adding 1 mm of fabric.
  // Either unconstrained arc alone would use more than the entire gap.
  const split = chord + .0006;
  const mirror = x.map((v, i) => i % 3 === 2 ? 2 * split - v : v);
  const pair = new ClothShell({
    vertices: weld.length * 2, triangles: [...triangles, ...triangles.map(v => v + weld.length)],
    weld: [...weld, ...weld.map(v => v + 8)], seams: [],
  }, .001, undefined, 1);
  pair.update([...x, ...mirror]);
  const p = pair.geometry.attributes.position.array;
  const index = pair.geometry.index.array;
  const left = index[26], right = index[4 * triangles.length + 26];
  const back = index[pair.geometry.groups[1].start] - index[0];
  assert.equal(pair.clearance.unresolvedPairs, 0);
  for (const side of [0, back]) assert.ok(p[3*(left+side)+2] < split && p[3*(right+side)+2] > split);
  pair.dispose();
});

test("the open cuff stays apart when its incident faces wrap around the offset direction", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  // Cotton arm lift, frame 64. The four faces at display vertex 952
  // covered 368 degrees in projection even with positive normal dots.
  const x = Float32Array.from([
    0,0,0, 7.793,-.666,13.301, -10.781,-1.259,19.481, -19.468,3.869,7.158,
    -14.180,15.394,7.328, -6.493,3.205,13.646,
  ], mm => mm * .001);
  const triangles = [0,1,2, 0,2,3, 0,3,4, 0,4,5];
  const shell = new ClothShell({ vertices: 6, triangles, seams: [] }, .00055, undefined, 0);
  for (const thickness of [.00055, 0, .0002, .00055]) {
    shell.thickness = thickness;
    shell.update(x);
    const pos = shell.geometry.attributes.position.array, indices = shell.geometry.index.array;
    const point = i => new THREE.Vector3().fromArray(pos, 3*i);
    if (!thickness) {
      assert.deepEqual([...pos.slice(0, x.length)], [...x]);
      continue;
    }
    assert.ok(point(0).distanceTo(point(6)) > 0);
    // Include the rim triangles with their duplicated skin vertices.
    for (let i = 0; i < indices.length; i++) {
      const a = point(indices[i]), b = point(indices[i - i%3 + (i+1)%3]);
      const ray = new THREE.Ray(a, b.clone().sub(a).normalize());
      for (let t = 0; t < indices.length; t += 3) {
        const tri = [point(indices[t]), point(indices[t+1]), point(indices[t+2])];
        if (tri.some(v => v.equals(a) || v.equals(b))) continue;
        const hit = ray.intersectTriangle(...tri, false, new THREE.Vector3());
        assert.ok(!hit || a.distanceTo(hit) >= a.distanceTo(b) - 1e-9 || a.distanceTo(hit) < 1e-9,
          `edge ${i} crosses face ${t/3} at thickness ${thickness}`);
      }
    }
  }
  shell.dispose();
});

test("wrinkle lighting retains both principal shortenings through ties, refinement and the reverse", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const shell = new ClothShell({ vertices: 3, triangles: [0,1,2], seams: [] }, .00055, undefined, 1);
  shell.rest([0,0, 1,0, 0,1]);
  const check = (x, y, shear, expected) => {
    // Rotate the chart into the xz plane. The strain directions stay in pattern coordinates.
    shell.update([0,0,0, x,0,shear, shear,0,y]);
    const press = shell.geometry.attributes.press;
    for (let i = 0; i < press.count; i++) {
      const a = press.getX(i), b = press.getY(i), trace = press.getZ(i);
      const actual = [a, b, trace];
      assert.ok(actual.every((v, k) => Math.abs(v - expected[k]) < 3e-7), `vertex ${i}: ${actual} vs ${expected}`);
    }
  };
  check(.9, .9, 0, [0, 0, .2]);
  for (const dx of [-1e-6, 1e-6]) check(.9 + dx, .9, 0, [-dx, 0, .2 - dx]);
  check(.9, 1.1, 0, [.1, 0, .1]);
  check(.9, .9, .05, [0, -.1, .2]);
  check(1.1, 1.2, 0, [0, 0, 0]);
  shell.detail = 0;
  check(.9, .85, 0, [0, 0, 0]);
  shell.dispose();

  // Two equal-area triangles shorten by 10% on perpendicular axes. Rotate
  // the second to keep the diagonal sewn. Its directional part cancels at
  // the seam, leaving 5% compression on each axis at both ends.
  const pair = new ClothShell({ vertices: 4, triangles: [0,1,2, 0,2,3], seams: [] }, .00055, undefined, 1);
  pair.rest([0,0, 1,0, 1,1, 0,1]);
  const recorded = Float32Array.of(0,0,0, .9,0,0, .9,1,0, -.9*.19/1.81,.9*1.8/1.81,0);
  pair.update(recorded);
  const press = pair.geometry.attributes.press;
  for (const i of [0,2]) {
    assert.ok(Math.hypot(press.getX(i), press.getY(i)) < 1e-7);
    assert.ok(Math.abs(press.getZ(i) - .1) < 1e-7);
  }
  // Change one triangle's area and curvature for a portrait. Its pattern
  // compression, including the weighted average on the diagonal, must stay put.
  const originalPress = press.array.slice();
  const portrait = recorded.slice();
  portrait.set([.6, 0, .35], 3);
  pair.update(portrait, undefined, recorded);
  assert.deepEqual(pair.geometry.attributes.press.array, originalPress);
  assert.ok(pair.geometry.attributes.fold.array.some(x => Math.abs(x) > .01));
  pair.update(portrait);
  assert.notDeepEqual(pair.geometry.attributes.press.array, originalPress);
  pair.dispose();
});

test("a crowded stack retains every layer pair on subsequent updates", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const count = 10;
  const shell = new ClothShell({
    vertices: 3 * count, triangles: Array.from({ length: 3 * count }, (_, i) => i), seams: [],
  }, .001, undefined, 0);
  const x = Float32Array.from(Array(count).fill([0,0,0, .03,0,0, 0,.03,0]).flat());
  for (let i = 0; i < 2; i++) {
    shell.update(x);
    assert.equal(shell.clearance.unresolvedPairs, count * (count - 1) / 2);
  }
  shell.dispose();
});

test("the four live forms end below the jaw with a single joined neck under the cap", async () => {
  const { parseRig } = await import("../public/live/engine/rig.mjs");
  const { ClothShell, extendFormNeck, insetDisplayForm } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  for (const id of ["bolero", "trousers", "sundress", "dolman"]) {
    const dir = join(showcaseRoot, "public/live", id);
    const { form } = JSON.parse(await readFile(join(dir, "manifest.json")));
    const h = JSON.parse(await readFile(join(dir, form.header)));
    const rig = parseRig(h, gunzipSync(await readFile(join(dir, form.data))));
    const d = rig.surfaces.display, base = d.base.slice(), kept = [], arms = [];
    const cap = (h.floor_mm + h.landmarks.torso.snp + 30) / 1000;
    let jaw = Infinity;
    for (let i = 0; i < d.vertices; i++) {
      const start = i*d.k, weights = d.weights.subarray(start, start+d.k);
      const bone = rig.bones[d.bones[start + weights.indexOf(Math.max(...weights))]].name;
      if (bone === "jaw") jaw = Math.min(jaw, d.base[3*i+2]);
      arms.push(/arm|wrist|metacarpal|finger|thumb|hand|clavicle|shoulder/.test(bone));
      base[3*i+1] = d.base[3*i+2]; base[3*i+2] = -d.base[3*i+1];
    }
    assert.ok(jaw < cap+.006, id);
    const cut = Math.min(cap, jaw);
    for (let t = 0; t < d.tris.length; t += 3) {
      const f = d.tris.subarray(t, t+3);
      if (f.every(v => arms[v] || base[3*v+1] < cut)) kept.push(...f);
    }
    const before = kept.length;
    const { rest, ring, neck } = extendFormNeck(base, kept, cut, cap, id === "dolman");
    assert.equal(kept.length - before, 6*ring.length);
    const loop = new Map();
    for (let i = 0; i < ring.length; i++) {
      const [b,a,u,c,w,v] = kept.slice(before+6*i,before+6*i+6);
      assert.ok(base[3*a+1] < jaw && base[3*b+1] < jaw);
      assert.equal(c,b); assert.equal(w,u);
      assert.equal(rest[3*u+1], Math.fround(cap));
      assert.equal(ring[v-d.vertices], b);
      loop.set(a,b);
    }
    let v = ring[0];
    while (loop.size) { const next = loop.get(v); assert.ok(loop.delete(v), id); v = next; }
    assert.equal(v,ring[0]);
    const geom = new THREE.BufferGeometry().setIndex(kept);
    geom.setAttribute("position", new THREE.BufferAttribute(rest, 3));
    geom.computeVertexNormals();
    const { points } = insetDisplayForm(geom, .0025, ring);
    const mid = neck.getCenter(new THREE.Vector3()), size = neck.getSize(new THREE.Vector3());
    const relative = i => new THREE.Vector3().fromArray(points, 3*i).sub(mid);
    for (let i = before; i < kept.length; i += 3) {
      const face = new THREE.Triangle(...kept.slice(i, i+3).map(relative));
      const radial = face.getMidpoint(new THREE.Vector3()).setY(0);
      assert.ok(face.getNormal(new THREE.Vector3()).dot(radial) > 0, id);
    }
    for (let i = d.vertices; i < points.length/3; i++) {
      const p = relative(i);
      assert.ok(Math.hypot(p.x / size.x, p.z / size.z) < .525, id);
    }
    if (id === "dolman") {
      const head = JSON.parse(await readFile(join(dir, "garment.json")));
      const bin = await readFile(join(dir, "garment.bin"));
      const arr = (key, Type) => new Type(bin.buffer, bin.byteOffset + head.arrays[key].offset, head.arrays[key].count);
      const upright = arr("mesh_xyz", Float32Array).slice();
      for (let i = 0; i < upright.length; i += 3) [upright[i+1], upright[i+2]] = [upright[i+2], -upright[i+1]];
      const jacket = new ClothShell({ vertices: head.display.mesh_vertices, triangles: arr("mesh_triangles", Uint32Array),
        seams: head.display.seams, weld: arr("weld", Uint32Array) }, .0011, upright, 1);
      const plate = new THREE.CylinderGeometry(1, 1.04, .017, 64)
        .scale(size.x*.525, 1, size.z*.525).translate(mid.x, cap+.0045, mid.z);
      jacket.update(upright, { points, triangles: kept.slice(before) });
      assert.equal(jacket.clearance.unresolvedFormPairs, 0, "neck under the standing collar");
      jacket.update(upright, { points: plate.attributes.position.array, triangles: plate.index.array });
      assert.equal(jacket.clearance.unresolvedFormPairs, 0, "wooden cap under the standing collar");
      plate.dispose();
      jacket.dispose();
    }
    geom.dispose();
  }
  const split = [0,1,2, 3,4,5];
  assert.throws(() => extendFormNeck(new Float32Array(18), split, .01, .02), /one closed/);
  assert.deepEqual(split, [0,1,2, 3,4,5]);
});

test("picking, drawing and clearance share one inset on only the retained faces of each pose", async () => {
  const { ClothShell, insetDisplayForm } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const x = Float32Array.of(0,0,0, .03,0,0, 0,.03,0);
  const shell = new ClothShell({ vertices: 3, triangles: [0,1,2], seams: [] }, .001, x, 1);
  const geom = new THREE.BufferGeometry().setIndex([0,1,2]);
  const p = new THREE.Float32BufferAttribute([
    0,0,.006, .03,0,.006, 0,.03,.006,
    0,0,.0027, .03,0,.0027, 0,.03,.0027,
  ], 3);
  geom.setAttribute("position", p);
  const mesh = new THREE.Mesh(geom);
  const ray = new THREE.Raycaster(new THREE.Vector3(.01,.01,.1), new THREE.Vector3(0,0,-1));
  for (const z of [.006, .0027, .0023, -.01, .006]) {
    for (let i = 0; i < 3; i++) p.setZ(i, z);
    geom.computeVertexNormals();
    const form = insetDisplayForm(geom, .0025);
    assert.equal(form.points, p.array);
    assert.ok(Math.abs(ray.intersectObject(mesh)[0].point.z - (z-.0025)) < 1e-8);
    shell.update(x, form);
    assert.equal(shell.clearance.formChecked, true);
    assert.equal(shell.clearance.reducedVertices, Math.abs(z-.0025) < .0005 ? 3 : 0);
    assert.equal(shell.clearance.unresolvedFormPairs, 0);
  }
  geom.setIndex([3,4,5]);
  geom.computeVertexNormals();
  shell.update(x, insetDisplayForm(geom, .0025));
  assert.equal(shell.clearance.reducedVertices, 3);
  assert.ok(Math.abs(p.getZ(3)-.0002) < 1e-8);
  mesh.material.dispose();
  shell.dispose();
  geom.dispose();
});

test("a nearby form limits both sides of a sewn edge and reports a pierced garment", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const x = Float32Array.of(0,0,0, .03,0,0, 0,.03,0, .03,0,0, .03,.03,0, 0,.03,0);
  const shell = new ClothShell({
    vertices: 6, triangles: [0,1,2, 3,4,5], weld: [0,1,2,1,3,2],
    seams: [{ side_a: [1,2], side_b: [3,5] }],
  }, .001, x, 0);
  const pos = shell.geometry.attributes.position.array;
  for (const side of [-1, 1]) {
    const z = side * .0002;
    const form = { points: Float32Array.of(.001,.001,z, .015,.001,z, .001,.015,z), triangles: [0,1,2] };
    shell.update(x, form);
    assert.equal(shell.clearance.formChecked, true);
    assert.equal(shell.clearance.reducedVertices, 5);
    assert.equal(shell.clearance.unresolvedFormPairs, 0);
    assert.ok(pos[2] > 0 && pos[2] < .0002 && pos[20] < 0 && pos[20] > -.0002);
    assert.ok(pos[14] > .00049, "far corner keeps its gauge");
    for (const k of [0,18]) {
      assert.equal(pos[k+5], pos[k+11]);
      assert.equal(pos[k+8], pos[k+17]);
    }
    form.points[2] *= -1;
    shell.update(x, form);
    assert.equal(shell.clearance.unresolvedFormPairs, 1);
    assert.deepEqual([...shell.clearance.firstFormPair], [0,0]);
    shell.update(x);
    assert.equal(shell.clearance.formChecked, false);
    assert.equal(shell.clearance.unresolvedFormPairs, 0);
    assert.ok(pos[2] > .00049);
  }
  shell.dispose();
});

test("shell distinguishes coplanar neighbors from crossed layers and restores diagram geometry", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  const shell = new ClothShell({ vertices: 6, triangles: [0,1,2, 3,4,5], seams: [] }, .001, undefined, 0);
  const x = Float32Array.of(0,0,0, .03,0,0, 0,.03,0, .03,.03,0, .0002,.03,0, .03,.0002,0);
  shell.update(x);
  assert.equal(shell.clearance.reducedVertices, 0);
  assert.equal(shell.clearance.unresolvedPairs, 0);
  x.set([.005,.005,-.001, .02,.005,.002, .005,.02,.002], 9);
  shell.update(x);
  assert.equal(shell.clearance.unresolvedPairs, 1);
  assert.equal(shell.clearance.collapsedVertices, 6);
  assert.deepEqual([...shell.clearance.firstUnresolved], [0,1]);
  shell.thickness = 0;
  shell.update(x);
  assert.equal(shell.clearance.unresolvedPairs, 0);
  assert.equal(shell.clearance.collapsedVertices, 0);
  assert.equal(shell.clearance.reducedVertices, 0);
  const pos = shell.geometry.attributes.position.array;
  for (let i = 0; i < x.length; i++) assert.equal(pos[i], x[i]);
  shell.dispose();
});

test("a three-face corner keeps the same outward offset in every panel order", async () => {
  const { ClothShell } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  // Perpendicular faces with a 100:1 area ratio. No two-face bisector
  // gives positive clearance from the third. The optimum is (1,1,1)/√3.
  const faces = [[0,1,2], [0,2,3], [0,3,1]];
  for (const order of [[0,1,2], [0,2,1], [1,0,2], [1,2,0], [2,0,1], [2,1,0]]) {
    const topology = { vertices: 4, triangles: order.flatMap(i => faces[i]), seams: [] };
    const shell = new ClothShell(topology, .001, undefined, 0);
    shell.update([0,0,0, .1,0,0, 0,.1,0, 0,0,.001]);
    const p = shell.geometry.attributes.position.array;
    assert.ok(p[0] > 0 && Math.abs(p[1] - p[0]) < 1e-8 && Math.abs(p[2] - p[0]) < 1e-8);
    for (let j = 0; j < 3; j++) assert.equal(p[j], -p[12 + j]);
    shell.dispose();
  }
});

test("hostile FTGV headers and NaN f16 inputs refuse cleanly without OOM or NaN propagation", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");
  const gpu = await loadTsModule("components/geometry-video/webgpuPlayer.ts");
  const { meta } = await loadExhibit("bolero");

  const makeHeader = (ver, w, h, flags) => {
    const buf = new Uint8Array(48);
    const v = new DataView(buf.buffer);
    buf.set([0x46, 0x54, 0x47, 0x56], 0);
    v.setUint16(4, ver, true);
    v.setUint16(6, w, true);
    v.setUint16(8, h, true);
    buf[10] = 12;
    buf[11] = flags;
    return buf;
  };
  assert.throws(() => codec.decodeStandaloneStream(meta, makeHeader(2, 65535, 65535, codec.FLAG_EMBED_FLAT_UV)), /out of supported range/);
  assert.throws(() => codec.decodeStandaloneStream(meta, makeHeader(99, 64, 64, codec.FLAG_EMBED_FLAT_UV)), /Unsupported FTGV version/);
  assert.throws(() => codec.decodeStandaloneStream(meta, makeHeader(2, 64, 64, codec.FLAG_EMBED_FLAT_UV | 0x80)), /Unsupported FTGV header flags/);
  // Hostile huge qStep (1e308) overflowing curQ * qStep -> Inf -> NaN must throw instead of emitting NaN vertices.
  const boleroRaw = inflateSync(await readFile(join(showcaseRoot, "public/exhibits/bolero.ftxgv")));
  const hostileQStep = new Uint8Array(boleroRaw);
  new DataView(hostileQStep.buffer, hostileQStep.byteOffset, hostileQStep.byteLength).setFloat64(40, 1e308, true);
  assert.throws(() => codec.decodeStandaloneStream(meta, hostileQStep), /Non-finite/);
  assert.equal(gpu.f32ToF16(Number.NaN), 0);
  assert.equal(gpu.f32ToF16(-0.5), 0);
  assert.equal(gpu.f32ToF16(1.0), 0x3c00);

  // Sub-picometer dctQuantStep and non-finite coordinates must fail closed instead of Int32Array wraparound / NaN.
  const { frames } = await loadExhibit("bolero");
  const boleroAtlas = codec.buildPatternAtlas(meta, frames[0], 32, 32, frames[frames.length - 1]);
  assert.throws(
    () => codec.encodeSequenceStream(boleroAtlas, meta, frames.slice(0, 2), {
      freqCutoff: 1.0, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true, dctQuantStep: 1e-300,
    }),
    /dctQuantStep/,
  );
  // Large world offset (>= 10_000 m where 1e-4 < 1 ULP(f32)) must keep strict bbox containment and finite decode.
  const shiftedFrames = frames.slice(0, 2).map((f) => {
    const out = new Float32Array(f.length);
    for (let i = 0; i < f.length; i++) out[i] = 10_000 + f[i] * 1e-6;
    return out;
  });
  const shiftedBbox = codec.computeSequenceBBox(shiftedFrames, meta.vertices);
  for (let c = 0; c < 3; c++) assert.ok(shiftedBbox.max[c] > shiftedBbox.min[c]);
  const shiftedUv = new Float32Array(meta.vertices * 2);
  for (let v = 0; v < meta.vertices; v++) {
    shiftedUv[v * 2] = 10_000 + boleroAtlas.flatUv[v * 2] * 1e-6;
    shiftedUv[v * 2 + 1] = 10_000 + boleroAtlas.flatUv[v * 2 + 1] * 1e-6;
  }
  const shiftedAtlas = codec.buildPatternAtlasFromUv(meta, shiftedUv, 32, 32, shiftedFrames[1]);
  for (const fill of [false, true]) {
    const planes = codec.rasterizeFrame(shiftedAtlas, meta, shiftedFrames[0], null, fill);
    for (const p of shiftedAtlas.panels) {
      for (const channel of planes) assert.equal(channel[p.y0 * 32 + p.x0], 10_000);
    }
    assert.throws(() => codec.rasterizeFrame(shiftedAtlas, meta, frames[0], null, fill), /no triangle samples/i);
  }
  const encShifted = codec.encodeSequenceStream(shiftedAtlas, meta, shiftedFrames, {
    freqCutoff: 0.7, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true, embedFlatUv: true,
  });
  const decShifted = codec.decodeStandaloneStream(meta, encShifted.bytes);
  assert.equal(decShifted.frames.length, 2);
  assert.ok(decShifted.packed.every((v) => Number.isFinite(v)));
});

test("a changed wrist band, notch or gather invalidates a costume recording", async () => {
  const data = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-data.json")));
  const { source } = data["zouave-turban"]["toddler-2y"].shirt.drape;
  const solved = JSON.parse(await readFile(join(showcaseRoot, "public", source + "-pattern.json")));
  const flat = structuredClone(solved);
  const cuff = flat.pieces.find(p => p.id === "wrist_band");
  cuff.cut.material = "white linen";
  cuff.placement.y0 += 10;
  cuff.internal.push({ kind: "draw", pts: [[0, 1], [2, 1]], crease_angle_deg: 0 });
  cuff.note = "Fold to the marked line.";
  flat.pieces.push({ id: "lace", sim: false });
  flat.seams.push({ a: "lace/top", b: "wrist_band.L/bottom" });
  assert.ok(matchesDrape(flat, solved));
  const signed = structuredClone(flat);
  const corners = signed.pieces.flatMap(p => Object.values(p.vertices ?? {})).filter(v => v[0] === 0);
  assert.ok(corners.length);
  for (const v of corners) v[0] = Object.is(v[0], -0) ? 0 : -0;
  assert.ok(matchesDrape(signed, solved));
  const jacket = data["zouave-turban"]["toddler-2y"].jacket.drape;
  const wool = JSON.parse(await readFile(join(showcaseRoot, "public", jacket.source + "-pattern.json")));
  const frozen = { ...solved, fabric: wool.fabric };
  assert.ok(!matchesDrape(flat, frozen));
  assert.ok(matchesDrape({ ...flat, fabric: { areal_g_m2: 380 } }, frozen));
  const heavier = structuredClone(frozen);
  heavier.fabric.material.record.properties.areal_density.value *= 2;
  assert.ok(!matchesDrape(heavier, frozen));
  assert.ok(matchesDrape(structuredClone(frozen), frozen));
  for (const update of [
    p => { p.fabric.areal_g_m2 = 380; },
    p => { p.fabric.bending_Nm = .00012; },
    p => { p.pieces.find(q => q.id === "wrist_band").sim_scale[1] = 1; },
    p => { p.pieces.find(q => q.id === "wrist_band").internal[0].crease_angle_deg = 60; },
    p => { p.pieces.find(q => q.id === "sleeve").grain = [[0, 0], [1, 0]]; },
    p => { p.seams.find(s => s.id === "gather_R").presew = "b"; },
    p => { p.seams.find(s => s.id === "gather_L").crease_angle_deg = 30; },
    p => { p.pieces.find(q => q.id === "sleeve").notches[0].s += 0.01; },
    p => { p.seams.find(s => s.id === "gather_R").ratio = 1; },
    p => { p.seams.find(s => s.id === "gather_L").gather_compression = 0.1; },
    p => { p.seams.find(s => s.id === "gather_R").gather_relief_mm = 0; },
    p => { p.seams.find(s => s.id === "button_L").reverse = false; },
    p => { p.seams = p.seams.filter(s => s.id !== "button_R"); },
  ]) {
    const changed = structuredClone(flat);
    update(changed);
    assert.ok(!matchesDrape(changed, solved), String(update));
  }
});

test("a stale fastening or failed retry cannot suppress the newest compatible shirt", async () => {
  const data = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-data.json")));
  const { source } = data["zouave-turban"]["toddler-2y"].shirt.drape;
  const flat = JSON.parse(await readFile(join(showcaseRoot, "public", source + "-pattern.json")));
  const report = { numerical: { settled: true }, gating: [] };
  const round = { basis: { sim: "no gating flags" }, sim: { gating: [] } };
  const solo = { sim: "solo", closed: false, solved: flat, report, round };
  const closures = [{ id: "loop", a: "front.R", b: "front.L", points: [[[1, 1], [1, 1]]] }];
  const fastened = { sim: "fastened", closed: true, solved: { ...flat, closures }, report };
  const stale = structuredClone(fastened);
  stale.solved.seams.find(s => s.id === "gather_R").ratio = 1;
  const failed = [
    stale, { ...solo, report: null }, { ...solo, report: { numerical: report.numerical } },
    { ...solo, report: { ...report, gating: ["contact"] } },
    { ...solo, report: { gating: [], numerical: { settled: false } } },
    { ...solo, round: { ...round, sim: { gating: ["strain"] } } },
    { ...solo, solved: fastened.solved },
  ];
  assert.equal(selectDrape(flat, failed).sim, undefined);
  assert.equal(selectDrape(flat, [...failed, solo, { ...solo, sim: "older" }]).sim, "solo");
  assert.equal(selectDrape(flat, [stale, fastened, solo]).sim, "fastened");
  assert.equal(selectDrape(fastened.solved, [solo]).sim, undefined);
});

test("portrait articulation carries sleeves and footwear without rescaling the cut or moving the drum", async () => {
  const { portraitPose } = await loadTsModule("components/atelier3d/portrait.ts", { three: THREE });
  const h = .87, pose = portraitPose("renaissance-dress", 0, h, .347 * h);
  const at = (point, part, panels) => {
    const p = Float32Array.from(point, v => v * h);
    pose(p, part, panels);
    return p;
  };
  const wrist = [.294, .49, .047];
  const raised = at(wrist, "form");
  assert.ok(raised[1] > .60 * h && raised[2] > .14 * h);
  for (const part of ["cloth", "gathered_frill", "frill_edge", "sleeve_panes", "sleeve_puffs"]) {
    assert.deepEqual(at(wrist, part), raised, part);
  }
  for (const part of ["drum_head", "drum_rope", "drum_shell_68311c"]) {
    assert.deepEqual(at(wrist, part), Float32Array.from(wrist, v => v * h), part);
  }
  for (const fixed of [[.09, .61, .07], [.02, .9, 0], [.13, .41, .08]]) {
    assert.deepEqual(at(fixed, "cloth"), Float32Array.from(fixed, v => v * h));
  }
  // The skirt hangs from the waist: the folds reach its whole width and its bands, and the arm leaves it alone. A band
  // keeps its 2.6 mm off the cloth all round, from where the folds begin to the widest hem.
  const skirt = { skirt_front: [0, 1] };
  for (const hem of [[.17, .18, .02], [.25, .18, .06]]) {
    assert.notDeepEqual(at(hem, "cloth", skirt), Float32Array.from(hem, v => v * h));
  }
  for (let r = .125; r < .26; r += .003) for (let a = 0; a < 6.28; a += .05) {
    const on = d => [(r + d/h) * Math.sin(a), .1, .092 + (r + d/h) * Math.cos(a)];
    const cloth = at(on(0), "cloth", skirt), band = at(on(.0026), "applied_pink_wool");
    assert.ok(Math.abs(Math.hypot(...band.map((v, i) => v - cloth[i])) - .0026) < 2e-6, `band at ${r}, ${a}`);
  }
  assert.ok(Math.abs(at([.22, .45, .05], "cloth", skirt)[1] - .45*h) < 1e-6);
  const stripe = at([.17, .18, .021], "applied_green_wool");
  assert.ok(Math.abs(stripe[1] - .18*h) < 1e-6);
  const shoe = [.1, .02, .04], foot = at(shoe, "form");
  assert.ok(foot[0] > .05 * h && foot[0] < .07 * h);
  for (const part of ["sole", "shoes", "welt", "heel_counter", "instep_strap", "vamp_stitches"]) {
    assert.deepEqual(at(shoe, part), foot, part);
  }
});

test("the wardrobe inset preserves exposed finger width on either hand and clears the sleeves", async () => {
  const { wardrobeInset } = await loadTsModule("components/atelier3d/portrait.ts", { three: THREE });
  const { insetDisplayForm } = await loadTsModule("components/atelier3d/cloth.ts", { three: THREE });
  for (const [height, shoulder] of [[.87, .742], [1.1, .755]]) {
    for (const degrees of [35, 45, 50]) for (const side of [-1, 1]) {
      const floor = -.51, angle = THREE.MathUtils.degToRad(degrees);
      const inset = wardrobeInset(floor, height, .0025);
      const geometry = new THREE.BufferGeometry();
      const points = [.28, .335, .4].flatMap(reach => {
        const x = side * height * (.112 + reach * Math.sin(angle));
        const y = floor + height * (shoulder - reach * Math.cos(angle));
        return [x,y,-.005, x,y,.005];
      });
      geometry.setAttribute("position", new THREE.Float32BufferAttribute(points, 3));
      geometry.setAttribute("normal", new THREE.Float32BufferAttribute([0,0,-1,0,0,1, 0,0,-1,0,0,1, 0,0,-1,0,0,1], 3));
      geometry.setIndex([0,1,2,3,4,5]);
      const result = insetDisplayForm(geometry, inset);
      const width = i => result.points[i+5] - result.points[i+2];
      assert.ok(Math.abs(width(0) - .005) < 1e-7);
      assert.ok(Math.abs(width(6) - .0075) < 1e-7);
      assert.ok(Math.abs(width(12) - .010) < 1e-7);
      assert.equal(inset(.07 * height, floor), .0025);
    }
  }
});

test("both seated chart forms bend continuously through hip and knee with feet on the floor", async () => {
  const { portraitPose } = await loadTsModule("components/atelier3d/portrait.ts", { three: THREE });
  for (const h of [.87, 1.1]) {
    const pose = portraitPose("generals-tunic", -h/2, h, h * (h < 1 ? .347 : .436));
    const axis = h < 1 ? .077 : .062;
    const leg = new Float32Array(601 * 3);
    for (let i = 0; i <= 600; i++) leg.set([.065*h, (i/1000 - .5)*h, axis*h], 3*i);
    const stripe = leg.slice();
    pose(leg);
    pose(stripe, "applied_scarlet_wool");
    assert.deepEqual(leg, stripe);
    assert.ok(Math.abs(leg[1] + h/2) < 1e-6);
    assert.ok(leg[2] > .3*h && pose.seatDrop > .14*h);
    for (let i = 3; i < leg.length; i += 3) {
      const dy = leg[i+1] - leg[i-2], dz = leg[i+2] - leg[i-1];
      assert.ok(Math.abs(Math.hypot(dy, dz) - h/1000) < 1e-6, `step ${i/3} on form ${h}`);
    }
  }
});

test("the portrait draws only the open tunic fronts together below the belt", async () => {
  const { portraitPose } = await loadTsModule("components/atelier3d/portrait.ts", { three: THREE });
  const points = Float32Array.of(.024,.41,.16, -.021,.41,.16, .02,.41,.12, .12,.47,.05);
  const lap = points.slice(), form = points.slice(), panels = { "tunic::front.L": [0,1], "tunic::front.R": [1,2] };
  portraitPose("prussian-lap", 0, 1, .347)(lap, "cloth", panels);
  portraitPose("prussian-lap", 0, 1, .347)(form);
  assert.deepEqual(lap, form);
  assert.ok(lap[0] - lap[3] > .035);
  portraitPose("prussian-tunic", 0, 1, .347)(points, "cloth", panels);
  assert.ok(points[0] > 0 && points[3] < 0 && points[0] - points[3] < .003);
  assert.deepEqual(points.slice(6), lap.slice(6));
});

test("the parade coat follows the form in depth and width, with a lower belt front", async () => {
  const { portraitPose } = await loadTsModule("components/atelier3d/portrait.ts", { three: THREE });
  const pose = portraitPose("dress-tunic", 0, 1.1, .39);
  const points = Float32Array.of(0,.65,.17, .114,.65,.064, -.114,.65,.064, 0,.65,-.04);
  const form = points.slice();
  pose(form);
  assert.ok(form[3] - form[6] < .205 && form[3] - form[6] > .19);
  assert.ok(form[2] - form[11] < .20 && form[2] - form[11] > .18);
  assert.ok(form[1] < form[4] - .01 && form[4] === form[7]);
  for (const part of ["cloth", "parade_belt", "belt_lace_0", "buckle_plate"]) {
    const layer = points.slice();
    pose(layer, part);
    assert.deepEqual(layer, form);
  }
});

test("floor-standing costume props stay clear of both sizes of shoes and of the sleeves", async () => {
  const { portraitPose } = await loadTsModule("components/atelier3d/portrait.ts", { three: THREE });
  const outfits = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-ensembles.json")));
  for (const id of ["prussian-tunic", "zouave"]) {
    for (const [size, { accessories, source }] of Object.entries(outfits[id])) {
      const { parts } = JSON.parse(await readFile(join(showcaseRoot, "public", accessories)));
      const child = size === "child-5y", height = child ? 1.1 : .87, floor = -height / 2;
      const halfSpan = height * (id === "prussian-tunic" && !child ? .409 : .348);
      const pose = portraitPose(id, floor, height, halfSpan, parts);
      const shoe = new THREE.Box3(), prop = new THREE.Box3();
      const point = new THREE.Vector3();
      // The settled cloth in the same pose, on the side that holds the musket.
      const layout = JSON.parse(await readFile(join(showcaseRoot, "public", source + ".json")));
      const packed = gunzipSync(await readFile(join(showcaseRoot, "public", source + ".gz")));
      const end = packed.byteOffset + packed.byteLength;
      const cloth = new THREE.Float32BufferAttribute(new Float32Array(packed.buffer.slice(end - 12*layout.vertices, end)), 3);
      cloth.applyMatrix4(new THREE.Matrix4().makeRotationX(-Math.PI / 2));
      pose(cloth.array, "cloth", layout.panels);
      const sleeve = [];
      for (let i = 0; i < layout.triangles.length; i += 3) {
        if (cloth.getX(layout.triangles[i]) < -.15 * height) sleeve.push(...layout.triangles.slice(i, i+3));
      }
      assert.ok(sleeve.length > 0, source);
      for (const part of parts) {
        if (/^(musket_(stock|barrel|fittings)|bayonet(_blade)?)$/.test(part.id)) {
          const held = new THREE.Float32BufferAttribute(part.positions, 3);
          held.applyMatrix4(new THREE.Matrix4().makeRotationX(-Math.PI / 2));
          pose(held.array, part.id);
          checkPortraitCrossings(held.array, part.indices, cloth.array, sleeve, `${accessories} ${part.id}`);
        }
        const bounds = part.id === "sole" ? shoe : part.id.startsWith("musket_") ? prop : null;
        if (!bounds) continue;
        const xyz = new THREE.Float32BufferAttribute(part.positions, 3);
        xyz.applyMatrix4(new THREE.Matrix4().makeRotationX(-Math.PI / 2));
        pose(xyz.array, part.id);
        for (let i = 0; i < xyz.count; i++) {
          if (xyz.getY(i) < floor + .045) bounds.expandByPoint(point.fromBufferAttribute(xyz, i));
        }
      }
      assert.ok(Math.abs(prop.min.y - floor) < 1e-6 && !shoe.isEmpty(), accessories);
      assert.ok(prop.max.x < shoe.min.x, accessories);
    }
  }
});

test("costume replays keep the solved wrap with updated flat markings", async () => {
  const data = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-ensembles.json")));
  const { source } = data.zouave["child-5y"];
  const solved = JSON.parse(await readFile(join(showcaseRoot, "public", source + "-pattern.json")));
  const flat = structuredClone(solved);
  const front = flat.pieces.find(p => p.id === "jacket::front");
  front.placement.clearance_mm = 20;
  front.decor[0].width_mm = 5;
  flat.pieces.find(p => p.id === "trousers::waistband").placement.clearance_mm = 21;
  flat.pieces.push({ id: "new trim", sim: false });
  const pieces = recordedPieces(flat, { pieces: solved.pieces.toReversed() });
  const recorded = pieces.find(p => p.id === front.id);
  const wrap = id => solved.pieces.find(p => p.id === id).placement.clearance_mm;
  assert.ok(wrap(front.id) !== 20 && wrap("trousers::waistband") !== 21);
  assert.equal(recorded.placement.clearance_mm, wrap(front.id));
  assert.equal(pieces.find(p => p.id === "trousers::waistband").placement.clearance_mm, wrap("trousers::waistband"));
  assert.equal(recorded.decor[0].width_mm, 5);
  assert.equal(recorded.cut.material, "dark blue wool");
  assert.equal(front.placement.clearance_mm, 20);
  assert.equal(pieces.at(-1).id, "new trim");
  assert.throws(() => recordedPieces(flat, { pieces: [] }), /Missing recorded panel/);
});

test("TS 2D-DCT satisfies Parseval energy conservation on non-square tiles", async () => {
  const codec = await loadTsModule("components/geometry-video/codec.ts");

  // sum(x^2) == sum(X^2) within f32 precision.
  for (const [w, h] of [[8, 12], [16, 24], [24, 16], [19, 13]]) {
    const src = new Float32Array(w * h);
    let spatialEnergy = 0;
    for (let y = 0; y < h; y++) {
      for (let x = 0; x < w; x++) {
        const val = 0.25 + 0.6 * Math.sin(0.37 * x + 0.19 * y) - 0.35 * Math.cos(0.71 * x - 0.53 * y);
        src[y * w + x] = val;
        spatialEnergy += val * val;
      }
    }
    const spec = codec.dct2d(src, w, h);
    let spectralEnergy = 0;
    for (let i = 0; i < spec.length; i++) spectralEnergy += spec[i] * spec[i];
    const relErr = Math.abs(spectralEnergy - spatialEnergy) / spatialEnergy;
    assert.ok(relErr < 1e-5, `Parseval failed on ${w}x${h}: relErr=${relErr}`);
  }
});

// The solved recording can be clear even when a portrait bends a cuff
// through a sleeve or a hand through a trouser leg. Sweep the posed triangles
// along Y and test for transverse crossings, including cloth against the form.
// This checks just the centre surfaces at the displayed instant.
function checkPortraitCrossings(form, bodyIndex, cloth, triangles, source) {
  const faces = [];
  function add(points, indices, kind) {
    const vertices = Array.from({ length: points.length / 3 }, (_, i) => new THREE.Vector3().fromArray(points, 3*i));
    for (let i = 0; i < indices.length; i += 3) {
      const tri = [vertices[indices[i]], vertices[indices[i+1]], vertices[indices[i+2]]];
      faces.push({ tri, box: new THREE.Box3().setFromPoints(tri), kind, index: i/3 });
    }
  }
  add(form, bodyIndex, "form");
  add(cloth, triangles, "cloth");
  faces.sort((a,b) => a.box.min.y - b.box.min.y);
  const ray = new THREE.Ray(), hit = new THREE.Vector3();
  function crosses(a, b) {
    for (let i = 0; i < 3; i++) {
      const from = a[i], to = a[(i+1)%3];
      // Adjacent faces and duplicated vertices on welded seams meet by design.
      if (b.some(p => p.equals(from) || p.equals(to))) continue;
      ray.origin.copy(from);
      ray.direction.subVectors(to, from).normalize();
      if (ray.intersectTriangle(...b, false, hit) &&
          from.distanceTo(hit) > 1e-7 && from.distanceTo(hit) < from.distanceTo(to) - 1e-7) return true;
    }
    return false;
  }
  for (let i = 0; i < faces.length; i++) {
    const a = faces[i];
    for (let j = i+1; j < faces.length; j++) {
      const b = faces[j];
      if (b.box.min.y > a.box.max.y) break;
      if ((a.kind === "form" && b.kind === "form") || !a.box.intersectsBox(b.box)) continue;
      if (crosses(a.tri, b.tri) || crosses(b.tri, a.tri)) {
        assert.fail(`${source} portrait: ${a.kind} face ${a.index} crosses ${b.kind} face ${b.index}`);
      }
    }
  }
}

test("the wardrobe links to both print sizes and settled recordings of the displayed cuts", async () => {
  const { portraitPose } = await loadTsModule("components/atelier3d/portrait.ts", { three: THREE });
  // Older cuts remain on disk, so a directory scan can pass with a broken stage.
  const data = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-data.json")));
  const ensembles = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/outfit-ensembles.json")));
  const laps = JSON.parse(await readFile(join(showcaseRoot, "components/wardrobe/prussian-laps.json")));
  const expectedCostumes = [
    "dress-tunic",
    "generals-tunic",
    "hussar-dolman",
    "hussar-pelisse",
    "landsknecht",
    "prussian-tunic",
    "renaissance-dress",
    "viking",
    "zouave",
    "zouave-turban",
  ];
  const asset = path => readFile(join(showcaseRoot, "public", path));
  const integrity = bytes => "sha256-" + createHash("sha256").update(bytes).digest("base64");
  for (const costume of expectedCostumes) {
    assert.ok(Object.keys(data[costume]).length, costume);
    for (const [size, pieces] of Object.entries(data[costume])) {
      const parts = Object.values(pieces);
      for (const { files } of parts) {
        assert.notEqual(files.a4, files.letter);
        for (const path of [files.a4, files.letter]) {
          assert.equal((await asset(path)).toString("ascii", 0, 5), "%PDF-", path);
        }
      }
      const shown = [ensembles[costume]?.[size], ...parts.map(p => p.drape)].filter(Boolean);
      if (costume === "prussian-tunic") {
        const lap = laps[size];
        shown.push(lap);
        const layout = JSON.parse(await asset(lap.source + ".json"));
        assert.equal(layout.buttons.length, size === "child-5y" ? 16 : 14);
        assert.equal(layout.sourcePatternSha256, createHash("sha256").update(await asset(lap.source + "-pattern.json")).digest("hex"));
        const extras = JSON.parse(await asset(lap.accessories));
        assert.ok(extras.parts.some(p => p.id === "cuff_flap_buttons"));
      }
      assert.ok(shown.length, `${costume} ${size}`);
      for (const { source, recording } of shown) {
        const summary = JSON.parse(await asset(source + "-summary.json"));
        assert.equal(summary.settled, true, source);
        assert.deepEqual(summary.gating, [], source);
        const warning = summary.flags.find(s => s.startsWith("hem out of balance:"));
        assert.equal(recording.balance, warning?.match(/the ((?:front|back) hangs .*?) \(/)?.[1], source);
        assert.equal(summary.sourcePc2Sha256, recording.sourcePc2Sha256, source);
        const gzip = await asset(source + ".gz");
        assert.equal(integrity(gzip), recording.geometryIntegrity, source);
        assert.equal(integrity(await asset(source + ".json")), recording.layoutIntegrity, source);
        const packed = gunzipSync(gzip);
        assert.equal(packed.readUInt32LE(8), summary.vertices, source);
        const lap = costume === "prussian-tunic" && source === laps[size].source;
        if (lap || source === ensembles[costume]?.[size]?.source || (costume === "renaissance-dress" && source === pieces.dress?.drape?.source)) {
          const xyz = new THREE.BufferAttribute(new Float32Array(packed.buffer, packed.byteOffset + 16, 3 * packed.readUInt32LE(0)).slice(), 3);
          xyz.applyMatrix4(new THREE.Matrix4().makeRotationX(-Math.PI / 2));
          const before = new THREE.Box3().setFromBufferAttribute(xyz);
          const height = before.max.y - before.min.y;
          const pose = portraitPose(lap ? "prussian-lap" : costume, before.min.y, height, (before.max.x - before.min.x) / 2);
          const layout = JSON.parse(await asset(source + ".json"));
          const indices = new Uint32Array(packed.buffer, packed.byteOffset + 16 + 12*xyz.count, packed.readUInt32LE(4));
          const hands = [];
          if (costume === "generals-tunic") {
            // Check the exposed hands against each other and themselves.
            // The full form also has unrelated coincident internal surfaces.
            for (let i = 0; i < indices.length; i += 3) {
              const a = indices[i];
              const lateral = Math.abs(xyz.getX(a)) / height;
              const drop = .75 - (xyz.getY(a) - before.min.y) / height;
              if (lateral > .24 && Math.hypot(lateral - .112, drop) > .34) {
                hands.push(a, indices[i+1], indices[i+2]);
              }
            }
            assert.ok(hands.length > 0);
          }
          pose(xyz.array);
          if (hands.length) checkPortraitCrossings([], [], xyz.array, hands, source + " hands");
          const end = packed.byteOffset + packed.byteLength;
          const cloth = new THREE.Float32BufferAttribute(new Float32Array(packed.buffer, end - 12*layout.vertices, 3*layout.vertices), 3);
          cloth.applyMatrix4(new THREE.Matrix4().makeRotationX(-Math.PI / 2));
          pose(cloth.array, "cloth", layout.panels);
          checkPortraitCrossings(xyz.array, indices, cloth.array, layout.triangles, source);
          const after = new THREE.Box3().setFromBufferAttribute(xyz);
          assert.equal(after.min.y, before.min.y, source);
          assert.ok(Math.abs(after.max.y + pose.seatDrop - before.max.y) < 1e-6, source);
          assert.ok(after.max.x < before.max.x - .035 * height && after.min.x > before.min.x + .035 * height, source);
        }
      }
    }
  }
});
