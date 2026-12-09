// Real-exhibit verification & compression benchmark for the Pattern-Atlas 2D-DCT Geometry Video codec.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { deflateSync } from "node:zlib";
import { test } from "node:test";
import ts from "typescript";
import { runInNewContext } from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const showcaseRoot = join(here, "..");

async function loadCodec() {
  const src = await readFile(join(showcaseRoot, "components/geometry-video/codec.ts"), "utf8");
  const out = ts.transpileModule(src, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const mod = { exports: {} };
  runInNewContext(out, { exports: mod.exports, module: mod });
  return mod.exports;
}

async function loadExhibit(name) {
  const meta = JSON.parse(await readFile(join(showcaseRoot, `public/exhibits/${name}.json`), "utf8"));
  const bin = await readFile(join(showcaseRoot, `public/exhibits/${name}.bin`));
  const f32 = new Float32Array(bin.buffer, bin.byteOffset, bin.byteLength / 4);
  const stride = meta.vertices * 3;
  const frames = [];
  const frameCount = Array.isArray(meta.frames) ? meta.frames.length : meta.frames;
  for (let f = 0; f < frameCount; f++) {
    frames.push(f32.subarray(f * stride, (f + 1) * stride));
  }
  return { meta, frames, rawBytes: bin.byteLength };
}

test("2D orthonormal DCT-II / IDCT-II round-trips to machine precision on non-square grids", async () => {
  const { dct2d, idct2d } = await loadCodec();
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
  for (let i = 0; i < src.length; i++) {
    maxErr = Math.max(maxErr, Math.abs(src[i] - rec[i]));
  }
  assert.ok(maxErr < 1e-6, `DCT/IDCT round-trip maxErr=${maxErr}`);
});

test("bolero & trousers real exhibits compress cleanly, weld seams to 0.0000 mm, and prove all 4 traps", async () => {
  const codec = await loadCodec();
  for (const name of ["bolero", "trousers"]) {
    const { meta, frames, rawBytes } = await loadExhibit(name);
    const atlas = codec.buildPatternAtlas(meta, frames[0], 64, 64, frames[frames.length - 1]);
    assert.ok(atlas.fillFraction > 0.25, `${name} atlas fillFraction=${atlas.fillFraction}`);

    const bbox = codec.computeSequenceBBox(frames, meta.vertices);
    const drapedFrame = frames[frames.length - 1];

    // 1. Harmonic gutter + 1-ring affine skirt strictly improves edge accuracy vs raw zero-gutter
    const withHarmonic = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 0.45,
      bits: 12,
      harmonicGutter: true,
      simulate420: false,
      weldSeams: true,
    });
    const withoutHarmonic = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 0.45,
      bits: 12,
      harmonicGutter: false,
      simulate420: false,
      weldSeams: true,
    });
    assert.ok(
      withHarmonic.rmsMm < withoutHarmonic.rmsMm,
      `${name} harmonic gutter should beat zero gutter: ${withHarmonic.rmsMm} vs ${withoutHarmonic.rmsMm}`,
    );

    // 2. Canonical seam welding mathematically eliminates hairline seam cracks (0.0000 mm)
    const unwelded = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 0.45,
      bits: 10,
      harmonicGutter: true,
      simulate420: false,
      weldSeams: false,
    });
    assert.ok(unwelded.activeSeamPairs > 50, `${name} should have >50 active sewn seam pairs`);
    assert.ok(unwelded.maxSeamCrackMm > 0.2, `${name} unwelded seam crack should be measurable: ${unwelded.maxSeamCrackMm}`);
    assert.equal(withHarmonic.maxSeamCrackMm, 0, `${name} welded seam crack must be exact 0.0 mm`);

    // 3. YUV 4:2:0 trap demonstrably degrades spatial accuracy vs full 4:4:4 / 3W×H luma
    const full444 = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 1.0,
      bits: 12,
      harmonicGutter: true,
      simulate420: false,
      weldSeams: true,
    });
    const bad420 = codec.encodeDecodeFrame(atlas, meta, drapedFrame, bbox, {
      freqCutoff: 1.0,
      bits: 12,
      harmonicGutter: true,
      simulate420: true,
      weldSeams: true,
    });
    assert.ok(
      bad420.rmsMm > full444.rmsMm * 1.25,
      `${name} YUV 4:2:0 should visibly degrade RMS: ${bad420.rmsMm.toFixed(3)} vs ${full444.rmsMm.toFixed(3)} mm`,
    );

    // 4. Full-sequence Pattern-Aligned Per-Panel 2D-DCT + Temporal-DPCM + DEFLATE standalone decode benchmark
    const presets = [
      { label: "ultra (12-bit, c=0.85, q=0.002)", freqCutoff: 0.85, bits: 12, dctQuantStep: 0.002 },
      { label: "high-accuracy (12-bit, c=0.65, q=0.008)", freqCutoff: 0.65, bits: 12, dctQuantStep: 0.008 },
      { label: "balanced (10-bit, c=0.50, q=0.025)", freqCutoff: 0.50, bits: 10, dctQuantStep: 0.025 },
      { label: "compact (10-bit, c=0.38, q=0.055)", freqCutoff: 0.38, bits: 10, dctQuantStep: 0.055 },
    ];
    for (const p of presets) {
      const rep = codec.benchmarkSequenceCompression(
        atlas,
        meta,
        frames,
        {
          freqCutoff: p.freqCutoff,
          bits: p.bits,
          harmonicGutter: true,
          simulate420: false,
          weldSeams: true,
          dctQuantStep: p.dctQuantStep,
        },
        (bytes) => deflateSync(bytes, { level: 9 }),
      );
      console.log(
        `[GV-BENCH] ${name} | ${p.label} | raw=${rawBytes}B -> dpcm=${rep.dpcmStreamBytes}B -> deflate=${rep.compressedBytes}B ` +
        `(${rep.compressionRatioVsRaw.toFixed(1)}x) | zeroDelta=${(rep.zeroDeltaFraction * 100).toFixed(1)}% | ` +
        `meanRMS=${rep.meanRmsMm.toFixed(2)}mm | worstRMS=${rep.worstRmsMm.toFixed(2)}mm | ` +
        `worstP95=${rep.worstP95Mm.toFixed(2)}mm | worstMax=${rep.worstMaxMm.toFixed(2)}mm | seamCrack=${rep.worstSeamCrackMm.toFixed(4)}mm`,
      );
      assert.equal(rep.worstSeamCrackMm, 0);
      assert.ok(rep.compressionRatioVsRaw > 10, `${name} ${p.label} expected >10x compression, got ${rep.compressionRatioVsRaw}`);
      assert.ok(rep.meanRmsMm < 8.5, `${name} ${p.label} meanRmsMm=${rep.meanRmsMm}`);
    }
  }
});
