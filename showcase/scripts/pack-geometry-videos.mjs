#!/usr/bin/env node
/**
 * Pack real FrankenTextiles showcase cloth replays into standalone RFC 1950 ZLIB `.ftxgv` v2
 * Geometry Video streams (with embedded flat UVs and canonical 0.0000 mm seam welding), verify
 * every single file via standalone decode round-trip, and write a corpus audit manifest.
 *
 * Rule 1 safety: NEVER deletes or overwrites any legacy `.bin` / `.bin.gz` / `.gz` source file.
 * Four-Claims honesty: `.ftxgv` streams are strictly display/web-replay transport; exact solver
 * JSON reports and PC2 SHA-256 digests remain untouched as the sole audit source.
 */

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFile, writeFile, readdir } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import { deflateSync, gunzipSync, gzipSync, inflateSync } from "node:zlib";
import ts from "typescript";
import { runInNewContext } from "node:vm";

const here = dirname(fileURLToPath(import.meta.url));
const showcaseRoot = join(here, "..");
const pubDir = join(showcaseRoot, "public");

async function loadCodec() {
  const src = await readFile(join(showcaseRoot, "components/geometry-video/codec.ts"), "utf8");
  const out = ts.transpileModule(src, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
  }).outputText;
  const mod = { exports: {} };
  runInNewContext(out, { exports: mod.exports, module: mod });
  return mod.exports;
}

function measureErrors(refFrames, decFrames, atlas, codec) {
  const n = atlas.vertices;
  let sumRms = 0, worstRms = 0, worstMax = 0, worstSeam = 0;
  for (let fi = 0; fi < refFrames.length; fi++) {
    const ref = refFrames[fi], dec = decFrames[fi];
    const { maxCrackMm } = codec.applySeamWeldAndMeasure(dec, ref, atlas.seamPairs, n, false);
    let sq = 0, mx = 0;
    for (let v = 0; v < n; v++) {
      const e = Math.hypot(dec[v * 3] - ref[v * 3], dec[v * 3 + 1] - ref[v * 3 + 1], dec[v * 3 + 2] - ref[v * 3 + 2]) * 1000;
      sq += e * e;
      if (e > mx) mx = e;
    }
    const rms = Math.sqrt(sq / n);
    sumRms += rms;
    if (rms > worstRms) worstRms = rms;
    if (mx > worstMax) worstMax = mx;
    if (maxCrackMm > worstSeam) worstSeam = maxCrackMm;
  }
  return { meanRmsMm: sumRms / refFrames.length, worstRmsMm: worstRms, worstMaxMm: worstMax, worstSeamCrackMm: worstSeam };
}

function packAndVerify(codec, mesh, flatUv, frames, options, atlasW = 64, atlasH = 64) {
  const atlas = codec.buildPatternAtlasFromUv(mesh, flatUv, atlasW, atlasH, frames[frames.length - 1]);
  const encoded = codec.encodeSequenceStream(atlas, mesh, frames, { ...options, embedFlatUv: true });
  const zlibBytes = deflateSync(encoded.bytes, { level: 9 });
  // True standalone decode round-trip from ZLIB bytes + mesh topology ONLY (zero frame 0 / .bin input).
  const inflated = inflateSync(zlibBytes);
  const { atlas: rebuiltAtlas, frames: decFrames } = codec.decodeStandaloneStream(mesh, inflated);
  assert.equal(decFrames.length, frames.length);
  const metrics = measureErrors(frames, decFrames, rebuiltAtlas, codec);
  assert.equal(metrics.worstSeamCrackMm, 0, "welded seam crack must be exact 0.0000 mm");
  return { zlibBytes, encoded, metrics, rawFloat32Bytes: frames.length * mesh.vertices * 3 * 4 };
}

// The atlas can lose folds narrower than a texel. Preserve the board and
// sewn samples in their original stream, and the intervening assembly in a
// disjoint window. Both use the same temporal predictor and byte planes.
async function packPhysicalFrames() {
  for (const name of ["bolero", "trousers", "poses/ensemble"]) {
    const root = join(pubDir, "exhibits", name);
    const joint = name === "poses/ensemble";
    const meta = JSON.parse(await readFile(root + ".json", "utf8"));
    const source = await readFile(root + (joint ? ".gz" : ".bin"));
    const raw = joint ? gunzipSync(source) : source;
    const offset = joint ? 8 + raw.readUInt32LE(0) * 12 + raw.readUInt32LE(4) * 4 : 0;
    const stride = 3 * (joint ? meta.counts[0] + meta.counts[1] : meta.vertices);
    const count = joint ? meta.frames : meta.frames.length;
    const joined = meta.phases.fold + meta.phases.zip - 1;
    const first = joint ? joined : meta.frames.findIndex(f => f >= joined);
    assert.ok(first >= 3 && first < count);
    assert.equal(raw.length, offset + count * stride * 4);
    const digest = createHash("sha256").update(source).digest();
    await writeWindow(root + ".fp32z", raw, offset, stride, count, first, digest);
    await writeWindow(root + ".assembly.fp32z", raw, offset + stride * 4, stride, first - 1, 1, digest);
  }
}

async function writeWindow(path, raw, offset, stride, count, first, digest) {
  const words = (1 + count - first) * stride;
  const planes = Buffer.alloc(4 * words);
  for (let i = 0; i < words; i++) {
    const at = offset + 4 * (i < stride ? i : i + (first - 1) * stride);
    const prev = i < 2 * stride ? 0 : raw.readUInt32LE(at - 4 * stride);
    const delta = raw.readUInt32LE(at) - prev;
    const zig = (delta << 1) ^ (delta >> 31);
    for (let b = 0; b < 4; b++) planes[b * words + i] = zig >>> (8 * b);
  }
  const header = Buffer.alloc(48);
  header.write("FPZ1");
  header.writeUInt32LE(stride, 4);
  header.writeUInt32LE(count, 8);
  header.writeUInt32LE(first, 12);
  digest.copy(header, 16);
  const packed = Buffer.concat([header, deflateSync(planes, { level: 9 })]);
  try {
    await writeFile(path, packed, { flag: "wx" });
  } catch (error) {
    if (error.code !== "EEXIST") throw error;
    const existing = await readFile(path);
    assert.ok(existing.subarray(0, 48).equals(header) && inflateSync(existing.subarray(48)).equals(planes),
      `Stale precision recording at ${path}. Regenerate it alongside the new source recording.`);
  }
  console.log(path, "samples", 1 + count - first, "lossless bytes", packed.length);
}

async function main() {
  if (process.argv.includes("--physical-only")) return packPhysicalFrames();
  const codec = await loadCodec();
  const entries = [];
  const optsHigh = { freqCutoff: 0.72, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true, dctQuantStep: 0.005 };
  const optsSkirt = { freqCutoff: 0.68, bits: 12, harmonicGutter: true, simulate420: false, weldSeams: true, dctQuantStep: 0.006 };

  // 1. Core exhibits: bolero.bin & trousers.bin -> bolero.ftxgv & trousers.ftxgv (loaded directly by loadGarment!)
  for (const name of ["bolero", "trousers"]) {
    const meta = JSON.parse(await readFile(join(pubDir, `exhibits/${name}.json`), "utf8"));
    const bin = await readFile(join(pubDir, `exhibits/${name}.bin`));
    const f32 = new Float32Array(bin.buffer, bin.byteOffset, bin.byteLength / 4);
    const stride = meta.vertices * 3;
    const frames = Array.from({ length: meta.frames.length }, (_, f) => f32.subarray(f * stride, (f + 1) * stride));
    const flatUv = codec.extractFlatUvFromFrame0(frames[0], meta.vertices);
    const { zlibBytes, encoded, metrics, rawFloat32Bytes } = packAndVerify(codec, meta, flatUv, frames, optsHigh, 64, 64);
    const outPath = join(pubDir, `exhibits/${name}.ftxgv`);
    await writeFile(outPath, zlibBytes);
    entries.push({
      id: `exhibits/${name}`,
      group: "exhibits",
      writtenFile: `/exhibits/${name}.ftxgv`,
      sourceFile: `/exhibits/${name}.bin`,
      sourceDiskBytes: bin.byteLength,
      rawFloat32Bytes,
      ftxgvBytes: zlibBytes.byteLength,
      ratioVsRaw: +(rawFloat32Bytes / zlibBytes.byteLength).toFixed(1),
      ratioVsDisk: +(bin.byteLength / zlibBytes.byteLength).toFixed(1),
      zeroDeltaPct: +(encoded.zeroDeltaFraction * 100).toFixed(1),
      frames: frames.length,
      vertices: meta.vertices,
      meanRmsMm: +metrics.meanRmsMm.toFixed(2),
      worstMaxMm: +metrics.worstMaxMm.toFixed(2),
      seamCrackMm: metrics.worstSeamCrackMm,
    });
  }

  // 2. Drape-room pose matrix: 9 runs in exhibits/poses/{480,520,540}-{35,75,90}.bin.gz
  const boleroMeta = JSON.parse(await readFile(join(pubDir, "exhibits/bolero.json"), "utf8"));
  const runsMeta = JSON.parse(await readFile(join(pubDir, "exhibits/poses/runs.json"), "utf8"));
  for (const [id, run] of Object.entries(runsMeta.cases)) {
    const gzPath = join(pubDir, `exhibits/poses/${id}.bin.gz`);
    const gzBytes = await readFile(gzPath);
    const packed = gunzipSync(gzBytes);
    const view = new DataView(packed.buffer, packed.byteOffset, packed.byteLength);
    const bn = view.getUint32(0, true), bi = view.getUint32(4, true);
    const clothOff = 8 + bn * 12 + bi * 4;
    const frameCount = run.frames.length;
    const stride = boleroMeta.vertices * 3;
    const f32 = new Float32Array(packed.buffer, packed.byteOffset + clothOff, frameCount * stride);
    const frames = Array.from({ length: frameCount }, (_, f) => f32.subarray(f * stride, (f + 1) * stride));
    const flatUv = codec.extractFlatUvFromFrame0(frames[0], boleroMeta.vertices);
    const { zlibBytes, encoded, metrics, rawFloat32Bytes } = packAndVerify(codec, boleroMeta, flatUv, frames, optsHigh, 64, 64);
    const outPath = join(pubDir, `exhibits/poses/${id}.cloth.ftxgv`);
    await writeFile(outPath, zlibBytes);
    entries.push({
      id: `poses/${id}`,
      group: "poses",
      writtenFile: `/exhibits/poses/${id}.cloth.ftxgv`,
      sourceFile: `/exhibits/poses/${id}.bin.gz`,
      sourceDiskBytes: gzBytes.byteLength,
      rawFloat32Bytes,
      ftxgvBytes: zlibBytes.byteLength,
      ratioVsRaw: +(rawFloat32Bytes / zlibBytes.byteLength).toFixed(1),
      ratioVsDisk: +(gzBytes.byteLength / zlibBytes.byteLength).toFixed(1),
      zeroDeltaPct: +(encoded.zeroDeltaFraction * 100).toFixed(1),
      frames: frameCount,
      vertices: boleroMeta.vertices,
      meanRmsMm: +metrics.meanRmsMm.toFixed(2),
      worstMaxMm: +metrics.worstMaxMm.toFixed(2),
      seamCrackMm: metrics.worstSeamCrackMm,
    });
  }

  // 3. Coupled two-garment outfit: exhibits/poses/ensemble.gz (7.5 MB -> two .ftxgv streams!)
  {
    const joint = JSON.parse(await readFile(join(pubDir, "exhibits/poses/ensemble.json"), "utf8"));
    const trousersMeta = JSON.parse(await readFile(join(pubDir, "exhibits/trousers.json"), "utf8"));
    const gzBytes = await readFile(join(pubDir, "exhibits/poses/ensemble.gz"));
    const packed = gunzipSync(gzBytes);
    const view = new DataView(packed.buffer, packed.byteOffset, packed.byteLength);
    const bn = view.getUint32(0, true), bi = view.getUint32(4, true);
    const clothOff = 8 + bn * 12 + bi * 4;
    const totalN = boleroMeta.vertices + trousersMeta.vertices;
    const f32 = new Float32Array(packed.buffer, packed.byteOffset + clothOff, joint.frames * totalN * 3);

    const upperFrames = [];
    const lowerFrames = [];
    for (let f = 0; f < joint.frames; f++) {
      const base = f * totalN * 3;
      upperFrames.push(f32.subarray(base, base + boleroMeta.vertices * 3));
      lowerFrames.push(f32.subarray(base + boleroMeta.vertices * 3, base + totalN * 3));
    }
    const uRes = packAndVerify(codec, boleroMeta, codec.extractFlatUvFromFrame0(upperFrames[0], boleroMeta.vertices), upperFrames, optsHigh, 64, 64);
    const lRes = packAndVerify(codec, trousersMeta, codec.extractFlatUvFromFrame0(lowerFrames[0], trousersMeta.vertices), lowerFrames, optsHigh, 64, 64);
    await writeFile(join(pubDir, "exhibits/poses/ensemble-body.bin.gz"), gzipSync(packed.subarray(0, clothOff), { level: 9 }));
    await writeFile(join(pubDir, "exhibits/poses/ensemble-upper.ftxgv"), uRes.zlibBytes);
    await writeFile(join(pubDir, "exhibits/poses/ensemble-lower.ftxgv"), lRes.zlibBytes);
    const combinedGv = uRes.zlibBytes.byteLength + lRes.zlibBytes.byteLength;
    const combinedRaw = uRes.rawFloat32Bytes + lRes.rawFloat32Bytes;
    entries.push({
      id: "poses/ensemble",
      group: "poses",
      writtenFile: "/exhibits/poses/ensemble-{upper,lower}.ftxgv",
      sourceFile: "/exhibits/poses/ensemble.gz",
      sourceDiskBytes: gzBytes.byteLength,
      rawFloat32Bytes: combinedRaw,
      ftxgvBytes: combinedGv,
      ratioVsRaw: +(combinedRaw / combinedGv).toFixed(1),
      ratioVsDisk: +(gzBytes.byteLength / combinedGv).toFixed(1),
      zeroDeltaPct: +(((uRes.encoded.zeroDeltaFraction + lRes.encoded.zeroDeltaFraction) * 50)).toFixed(1),
      frames: joint.frames,
      vertices: totalN,
      meanRmsMm: +(((uRes.metrics.meanRmsMm + lRes.metrics.meanRmsMm) / 2)).toFixed(2),
      worstMaxMm: +Math.max(uRes.metrics.worstMaxMm, lRes.metrics.worstMaxMm).toFixed(2),
      seamCrackMm: Math.max(uRes.metrics.worstSeamCrackMm, lRes.metrics.worstSeamCrackMm),
    });
  }

  // 4. Skirt atelier: all 12 runs in atelier/{column,flare}-{650..800}.gz (10.2 MB total!)
  const study = JSON.parse(await readFile(join(pubDir, "atelier/study.json"), "utf8"));
  for (const [key, run] of Object.entries(study.runs)) {
    const top = JSON.parse(await readFile(join(pubDir, `atelier/${run.patternStem}-mesh.json`), "utf8"));
    const gzBytes = await readFile(join(pubDir, `atelier/${key}.gz`));
    const unpacked = (gzBytes[0] === 31 && gzBytes[1] === 139) ? gunzipSync(gzBytes) : gzBytes;
    const n = top.uvMm.length / 2;
    const k = top.frames.length;
    const i16 = new Int16Array(unpacked.buffer, unpacked.byteOffset, n * 3 * k);
    const frames = [];
    for (let f = 0; f < k; f++) {
      const arr = new Float32Array(n * 3);
      const off = f * n * 3;
      for (let i = 0; i < n * 3; i++) arr[i] = i16[off + i] / 10000;
      frames.push(arr);
    }
    const flatUv = new Float32Array(n * 2);
    for (let i = 0; i < n * 2; i++) flatUv[i] = top.uvMm[i] / 1000;
    const panelsObj = {};
    top.panels.forEach(([lo, hi], idx) => { panelsObj[`gore_${idx}`] = [lo, hi]; });
    const seamsObj = {};
    (top.joins || []).forEach((j, idx) => { seamsObj[`join_${idx}`] = j; });
    const meshDesc = { vertices: n, triangles: top.tri, panels: panelsObj, seams: seamsObj };

    const { zlibBytes, encoded, metrics, rawFloat32Bytes } = packAndVerify(codec, meshDesc, flatUv, frames, optsSkirt, 64, 64);
    const outPath = join(pubDir, `atelier/${key}.ftxgv`);
    await writeFile(outPath, zlibBytes);
    entries.push({
      id: `atelier/${key}`,
      group: "atelier",
      writtenFile: `/atelier/${key}.ftxgv`,
      sourceFile: `/atelier/${key}.gz`,
      sourceDiskBytes: gzBytes.byteLength,
      rawFloat32Bytes,
      ftxgvBytes: zlibBytes.byteLength,
      ratioVsRaw: +(rawFloat32Bytes / zlibBytes.byteLength).toFixed(1),
      ratioVsDisk: +(gzBytes.byteLength / zlibBytes.byteLength).toFixed(1),
      zeroDeltaPct: +(encoded.zeroDeltaFraction * 100).toFixed(1),
      frames: k,
      vertices: n,
      meanRmsMm: +metrics.meanRmsMm.toFixed(2),
      worstMaxMm: +metrics.worstMaxMm.toFixed(2),
      seamCrackMm: metrics.worstSeamCrackMm,
    });
  }

  const totals = {
    exhibitsCount: entries.length,
    totalSourceDiskBytes: entries.reduce((s, e) => s + e.sourceDiskBytes, 0),
    totalRawFloat32Bytes: entries.reduce((s, e) => s + e.rawFloat32Bytes, 0),
    totalFtxgvBytes: entries.reduce((s, e) => s + e.ftxgvBytes, 0),
    worstSeamCrackMm: Math.max(...entries.map(e => e.seamCrackMm)),
    meanRmsMm: +(entries.reduce((s, e) => s + e.meanRmsMm, 0) / entries.length).toFixed(2),
  };
  totals.overallRatioVsRaw = +(totals.totalRawFloat32Bytes / totals.totalFtxgvBytes).toFixed(1);
  totals.overallRatioVsDisk = +(totals.totalSourceDiskBytes / totals.totalFtxgvBytes).toFixed(1);
  totals.diskReductionPct = +((1 - totals.totalFtxgvBytes / totals.totalSourceDiskBytes) * 100).toFixed(2);

  const manifest = {
    schema: "ftx-geometry-video-manifest/1",
    display_transport_only: true,
    measurement_or_contact_authority: false,
    fit_claimed: false,
    note: "Standalone RFC 1950 ZLIB .ftxgv v2 cloth trajectories with embedded flat UVs and 0.0000 mm welded seam cracks. Legacy .bin/.gz files remain untouched.",
    totals,
    entries,
  };
  await writeFile(join(pubDir, "exhibits/geometry-video-manifest.json"), JSON.stringify(manifest, null, 2) + "\n");

  console.log(`\n=== CORPUS .ftxgv v2 PACK & STANDALONE VERIFY COMPLETE (${entries.length} trajectories) ===`);
  for (const e of entries) {
    console.log(
      `  ${e.id.padEnd(20)} | disk ${(e.sourceDiskBytes / 1024).toFixed(0).padStart(5)} KB -> .ftxgv ${(e.ftxgvBytes / 1024).toFixed(1).padStart(5)} KB ` +
      `(${String(e.ratioVsDisk).padStart(5)}x vs disk, ${String(e.ratioVsRaw).padStart(5)}x vs FP32) | RMS ${e.meanRmsMm.toFixed(2)} mm | max ${e.worstMaxMm.toFixed(2)} mm | seam ${e.seamCrackMm.toFixed(4)} mm`,
    );
  }
  console.log(
    `\nTOTAL: disk ${(totals.totalSourceDiskBytes / (1024 * 1024)).toFixed(2)} MB (raw FP32 ${(totals.totalRawFloat32Bytes / (1024 * 1024)).toFixed(2)} MB) ` +
    `-> .ftxgv ${(totals.totalFtxgvBytes / 1024).toFixed(1)} KB (${totals.overallRatioVsDisk}x smaller than on-disk .bin/.gz, ${totals.diskReductionPct}% reduction, ` +
    `${totals.overallRatioVsRaw}x vs raw FP32, mean RMS ${totals.meanRmsMm} mm, max seam crack ${totals.worstSeamCrackMm.toFixed(4)} mm)`,
  );
}

main().catch(err => { console.error(err); process.exit(1); });
