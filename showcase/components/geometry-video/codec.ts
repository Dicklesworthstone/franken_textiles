/**
 * Pattern-Aligned Per-Panel 2D-DCT + Temporal-DPCM Geometry Video codec (`.ftxgv` v2),
 * frequency-domain wrinkle/ringing diagnostics, and 10-bit `3W×H` luma frame packing.
 *
 * Wire-format & determinism parity with Rust `crates/ftx-export/src/geometry_video.rs`:
 * - Exact 48-byte FTGV v2 header + optional `FLAG_EMBED_FLAT_UV (0x08)` quantized flat UVs.
 * - UTF-8 byte ordering matching Rust `String::cmp` / `BTreeMap`.
 * - `f32`-snapped bounding box + `roundHalfAway` matching Rust `f64::round()`.
 * - Standard RFC 1950 ZLIB transport (`miniz_oxide::*_zlib` == Node `zlib.deflateSync` == Browser `CompressionStream("deflate")`).
 *
 * Scope & honesty boundary (Four Claims):
 * - Display, diagnostics, and web-replay transport only. Decoded positions are NEVER authoritative
 *   for flat-pattern measurements, contact admission, or collision checks (those stay on exact FP64 outputs).
 */

export const FLAG_HARMONIC_GUTTER = 0x01;
export const FLAG_WELD_SEAMS = 0x02;
export const FLAG_SIMULATE_420 = 0x04;
export const FLAG_EMBED_FLAT_UV = 0x08;
const KNOWN_FLAGS_MASK = FLAG_HARMONIC_GUTTER | FLAG_WELD_SEAMS | FLAG_SIMULATE_420 | FLAG_EMBED_FLAT_UV;
export const MAX_ATLAS_DIM = 2048;
const MAX_SAFE_DCT_INT = 4503599627370496; // 2^52, matching Rust `(1_i64 << 52)`

const _f32ScratchBuf = new ArrayBuffer(4);
const _f32Scratch = new Float32Array(_f32ScratchBuf);
const _u32Scratch = new Uint32Array(_f32ScratchBuf);

function nextUpF32(x: number): number {
  const f = Math.fround(x);
  if (Number.isNaN(f) || f === Infinity) return f;
  if (f === 0) return 1.401298464324817e-45;
  _f32Scratch[0] = f;
  const bits = _u32Scratch[0];
  _u32Scratch[0] = f > 0 ? bits + 1 : bits - 1;
  return _f32Scratch[0];
}

function nextDownF32(x: number): number {
  const f = Math.fround(x);
  if (Number.isNaN(f) || f === -Infinity) return f;
  if (f === 0) return -1.401298464324817e-45;
  _f32Scratch[0] = f;
  const bits = _u32Scratch[0];
  _u32Scratch[0] = f < 0 ? bits + 1 : bits - 1;
  return _f32Scratch[0];
}

export interface SeamPairList {
  side_a: number[];
  side_b: number[];
}

export interface GarmentMeshDescriptor {
  vertices: number;
  triangles: ArrayLike<number>;
  panels: Record<string, [number, number]>;
  seams: Record<string, SeamPairList>;
}

export interface PanelRect {
  name: string;
  lo: number;
  hi: number;
  /** Atlas pixel tile [x0, y0, w, h] inside [0..atlasW, 0..atlasH]. */
  x0: number;
  y0: number;
  w: number;
  h: number;
  /** Flat pattern bounds in metres. */
  uMin: number;
  vMin: number;
  scaleX: number;
  scaleY: number;
}

export interface PatternAtlas {
  width: number;
  height: number;
  vertices: number;
  panels: PanelRect[];
  /** Square-grid pitch in metres per panel. */
  meshPitchM: Float64Array;
  /** Triangle slots and corner order used to compute the barycentric weights. */
  readonly rasterTriangles: Uint32Array;
  /** Original flat 2D pattern coordinates [u0, v0, u1, v1, ...] in metres. */
  flatUv: Float32Array;
  /** Per-vertex continuous atlas coordinate strictly inside its panel tile's texel centers. */
  vertU: Float32Array;
  vertV: Float32Array;
  /** Per-vertex panel index. */
  vertPanel: Int16Array;
  /** 1 if texel falls inside a flat pattern triangle, 0 if off-panel silhouette margin. */
  texelMask: Uint8Array;
  /** Panel index owning this texel tile (-1 if outside every panel rectangle). */
  texelPanel: Int16Array;
  /** Source triangle index per active texel (-1 for silhouette margin). */
  texelTri: Int32Array;
  /** Barycentric weights (w0, w1, w2) per active texel. */
  texelBary: Float32Array;
  /** Nearest active texel index WITHIN THE SAME PANEL TILE for panel-private harmonic seeding. */
  gutterSeed: Int32Array;
  /** 1-ring affine extrapolation flag for silhouette-adjacent texels within the same panel tile. */
  skirtMask: Uint8Array;
  skirtTri: Int32Array;
  skirtBary: Float32Array;
  /** All seam vertex index pairs flattened [a0, b0, a1, b1, ...] in verified sewn orientation. */
  seamPairs: Int32Array;
  /** Per-seam orientation (`1` = side_b reversed, `0` = forward) in UTF-8 sorted `mesh.seams` order. */
  seamReversed: Uint8Array;
  /** Fraction of atlas texels covered by active garment panels. */
  fillFraction: number;
}

export interface BBox3 {
  min: [number, number, number];
  max: [number, number, number];
}

export interface EncodeOptions {
  /** Normalized radial cutoff in [0.02, 1.0], matching the native encoder. */
  freqCutoff: number;
  /** Quantization bit depth: 8, 10, 12, or 16 bits per channel. */
  bits: 8 | 10 | 12 | 16;
  /** If true, run panel-private 1-ring affine + harmonic silhouette fill before per-panel 2D-DCT. */
  harmonicGutter: boolean;
  /** If true, simulate naive YUV 4:2:0 2×2 chroma subsampling on (X, Y, Z) to demonstrate Trap #2. */
  simulate420: boolean;
  /** If true, project sewn seam components to one canonical coordinate (0.0000 mm seam crack). */
  weldSeams: boolean;
  /** If true, embed quantized flat 2D UVs so the `.ftxgv` decodes standalone without frame 0 `.bin`. */
  embedFlatUv?: boolean;
  /** Defaults to the bit-derived stream step. Zero requests cutoff alone in a single-frame preview. */
  dctQuantStep?: number;
}

export interface DecodedFrameResult {
  positions: Float32Array;
  /** Members of nontrivial seam groups in this frame, absent before sewing or with welding off. */
  weldedVertices?: Uint8Array;
  atlasRgb: Float32Array;
  spectrumLog: Float32Array;
  vertexErrorMm: Float32Array;
  rmsMm: number;
  p95Mm: number;
  maxMm: number;
  maxSeamCrackMm: number;
  activeSeamPairs: number;
  zeroCoeffFraction: number;
  nonzeroCoeffs: number;
  totalCoeffs: number;
}

export interface EncodedSequenceStream {
  bytes: Uint8Array;
  bbox: BBox3;
  qStep: number;
  bits: 8 | 10 | 12 | 16;
  frames: number;
  width: number;
  height: number;
  embedFlatUv: boolean;
  zeroDeltaFraction: number;
}

export interface SequenceCompressionReport {
  frames: number;
  vertices: number;
  atlasWidth: number;
  atlasHeight: number;
  rawFloat32Bytes: number;
  dpcmStreamBytes: number;
  compressedBytes: number;
  compressionRatioVsRaw: number;
  zeroDeltaFraction: number;
  meanRmsMm: number;
  worstRmsMm: number;
  worstP95Mm: number;
  worstMaxMm: number;
  worstSeamCrackMm: number;
  perFrameRmsMm: number[];
  perFrameMaxMm: number[];
  perFrameSeamCrackMm: number[];
}

export interface PanelWrinkleDiagnostics {
  panel: string;
  tileW: number;
  tileH: number;
  lowBandFrac: number;
  midBandFrac: number;
  highBandFrac: number;
  anisotropyUOverV: number;
  dominantWavelengthMm: number;
  temporalHfFlicker: number;
  numericalRingingSuspect: boolean;
  temporalHfJitterSuspect: boolean;
}

export interface WrinkleDiagnosticsReport {
  diagnosticOnly: true;
  frameIndex: number;
  prevFrameIndex: number | null;
  meanHighBandFrac: number;
  maxHighBandFrac: number;
  maxTemporalHfFlicker: number;
  anyRingingOrJitterFlag: boolean;
  panels: PanelWrinkleDiagnostics[];
}

// UTF-8 preserves scalar order. JS relational comparison orders UTF-16 surrogates
// before U+E000..U+FFFF, which changes the wire indices of tiles and seam flags.
function compareUtf8(a: string, b: string): number {
  let i = 0;
  while (i < a.length && i < b.length) {
    const x = a.codePointAt(i)!, y = b.codePointAt(i)!;
    if (x !== y) return x - y;
    i += x > 0xffff ? 2 : 1;
  }
  return a.length - b.length;
}

function validVertex(index: number, vertices: number): boolean {
  return Number.isInteger(index) && index >= 0 && index < vertices;
}

function panelRange(mesh: GarmentMeshDescriptor, name: string) {
  const range = mesh.panels[name];
  const [lo, hi] = range;
  if (!validVertex(lo, mesh.vertices) || !Number.isInteger(hi) || hi <= lo || hi > mesh.vertices) {
    throw new Error(`Invalid panel vertex range [${lo}..${hi}) for panel ${name}`);
  }
  return range;
}

function seamsInWireOrder(mesh: GarmentMeshDescriptor): SeamPairList[] {
  return Object.keys(mesh.seams).sort(compareUtf8).map(name => {
    const seam = mesh.seams[name];
    const len = Math.min(seam.side_a.length, seam.side_b.length);
    for (let k = 0; k < len; k++) {
      if (!validVertex(seam.side_a[k], mesh.vertices) || !validVertex(seam.side_b[k], mesh.vertices)) {
        throw new Error(`Seam '${name}' references vertex index out of range`);
      }
    }
    return seam;
  });
}

/** Match Rust `f64::round()` (ties away from zero) identically across JS and Rust. */
function roundHalfAway(x: number): number {
  return x >= 0 ? Math.floor(x + 0.5) : -Math.floor(-x + 0.5);
}

/** Precomputed orthonormal 1D DCT-II cosine matrix of size N × N. */
export class DctTable {
  readonly n: number;
  readonly cos: Float64Array;

  constructor(n: number) {
    this.n = n;
    this.cos = new Float64Array(n * n);
    const invN = Math.sqrt(1 / n);
    const inv2N = Math.sqrt(2 / n);
    for (let k = 0; k < n; k++) {
      const alpha = k === 0 ? invN : inv2N;
      const row = k * n;
      for (let x = 0; x < n; x++) {
        this.cos[row + x] = alpha * Math.cos((Math.PI * (2 * x + 1) * k) / (2 * n));
      }
    }
  }
}

const dctTableCache = new Map<number, DctTable>();
export function getDctTable(n: number): DctTable {
  let t = dctTableCache.get(n);
  if (!t) {
    t = new DctTable(n);
    dctTableCache.set(n, t);
  }
  return t;
}

// Multiply two row-major matrices into a panel. Four adjacent outputs
// share each left-hand load. Keep each dot product in increasing k order
// so quantization at a half step gives the very same stream bytes.
function panelProduct(left: Float32Array | Float64Array, right: Float64Array,
  out: Float32Array | Float64Array, w: number, h: number, inner: number,
  transpose: "left" | "right" | "none") {
  const row = transpose === "left" ? 1 : inner, stepA = transpose === "left" ? h : 1;
  const col = transpose === "right" ? inner : 1, stepB = transpose === "right" ? 1 : w;
  for (let y = 0; y < h; y++) {
    let x = 0;
    for (; x + 3 < w; x += 4) {
      let s0 = 0, s1 = 0, s2 = 0, s3 = 0;
      for (let k = 0, i = y*row, j = x*col; k < inner; k++, i += stepA, j += stepB) {
        const a = left[i];
        s0 += a * right[j];
        s1 += a * right[j + col];
        s2 += a * right[j + 2*col];
        s3 += a * right[j + 3*col];
      }
      const dst = y*w + x;
      out[dst] = s0; out[dst+1] = s1; out[dst+2] = s2; out[dst+3] = s3;
    }
    for (; x < w; x++) {
      let sum = 0;
      for (let k = 0; k < inner; k++) sum += left[y*row + k*stepA] * right[x*col + k*stepB];
      out[y*w + x] = sum;
    }
  }
}

/** Orthonormal separable 2D DCT-II: src (H × W) -> dst (H × W). */
export function dct2d(src: Float32Array | Float64Array, w: number, h: number, dst?: Float64Array): Float64Array {
  const out = dst && dst.length === w * h ? dst : new Float64Array(w * h);
  const tmp = new Float64Array(w * h);
  const tw = getDctTable(w).cos;
  const th = getDctTable(h).cos;

  panelProduct(src, tw, tmp, w, h, w, "right");
  panelProduct(th, tmp, out, w, h, h, "none");
  return out;
}

/** Exact orthonormal separable 2D IDCT-II (transpose of DCT-II): coeff (H × W) -> dst (H × W). */
export function idct2d(coeff: Float64Array, w: number, h: number, dst?: Float32Array): Float32Array {
  const out = dst && dst.length === w * h ? dst : new Float32Array(w * h);
  const tmp = new Float64Array(w * h);
  const tw = getDctTable(w).cos;
  const th = getDctTable(h).cos;

  panelProduct(th, coeff, tmp, w, h, h, "left");
  panelProduct(tmp, tw, out, w, h, w, "none");
  return out;
}

/** Compute `f32`-snapped padded 3D axis-aligned bounding box across frames (matches Rust `compute_bbox`). */
export function computeSequenceBBox(frames: ArrayLike<number>[], vertices: number): BBox3 {
  if (frames.length === 0 || vertices <= 0) {
    throw new Error("computeSequenceBBox requires non-empty frames and vertices > 0");
  }
  const min: [number, number, number] = [Infinity, Infinity, Infinity];
  const max: [number, number, number] = [-Infinity, -Infinity, -Infinity];
  for (const frame of frames) {
    if (frame.length < vertices * 3) {
      throw new Error("Frame buffer shorter than vertices * 3");
    }
    for (let i = 0; i < vertices * 3; i += 3) {
      for (let c = 0; c < 3; c++) {
        const v = frame[i + c];
        if (!Number.isFinite(v)) {
          throw new Error("Non-finite vertex coordinate in computeSequenceBBox");
        }
        if (v < min[c]) min[c] = v;
        if (v > max[c]) max[c] = v;
      }
    }
  }
  const pad = 1e-4;
  const outMin: [number, number, number] = [0, 0, 0];
  const outMax: [number, number, number] = [0, 0, 0];
  for (let c = 0; c < 3; c++) {
    let lo = Math.fround(min[c] - pad);
    let hi = Math.fround(Math.max(max[c] + pad, lo + 2 * pad));
    if (!Number.isFinite(lo) || !Number.isFinite(hi)) {
      throw new Error("Vertex coordinates exceed f32 bounding-box range");
    }
    if (lo > min[c]) lo = nextDownF32(lo);
    if (hi < max[c]) hi = nextUpF32(hi);
    if (hi <= lo) hi = nextUpF32(lo);
    if (!Number.isFinite(lo) || !Number.isFinite(hi)) {
      throw new Error("Vertex coordinates exceed f32 bounding-box range");
    }
    outMin[c] = lo;
    outMax[c] = hi;
  }
  return { min: outMin, max: outMax };
}

/** Extract flat 2D `(u, v) = (x, z)` metres array from a frame-0 cutting-board 3D buffer. */
export function extractFlatUvFromFrame0(flatFrame: ArrayLike<number>, vertices: number): Float32Array {
  if (flatFrame.length !== vertices * 3) throw new Error("Flat frame length does not match vertex count");
  const flatUv = new Float32Array(vertices * 2);
  for (let v = 0; v < vertices; v++) {
    flatUv[v * 2] = flatFrame[v * 3];
    flatUv[v * 2 + 1] = flatFrame[v * 3 + 2];
  }
  return flatUv;
}

/**
 * Build a PatternAtlas directly from 2D flat pattern coordinates `flatUv` (`[u0, v0, ...]` in metres),
 * matching Rust `ftx_export::geometry_video::build_pattern_atlas` identically.
 */
export function buildPatternAtlasFromUv(
  mesh: GarmentMeshDescriptor,
  flatUv: ArrayLike<number>,
  width = 64,
  height = 64,
  sewnFrame?: ArrayLike<number>,
): PatternAtlas {
  const n = mesh.vertices;
  if (!Number.isSafeInteger(n) || n <= 0 || flatUv.length !== n * 2) {
    throw new Error("flat_uv length does not match mesh.vertices");
  }
  if (sewnFrame && sewnFrame.length !== n * 3) throw new Error("Invalid sewn frame length");
  if (!Number.isInteger(width) || !Number.isInteger(height) ||
      width < 8 || height < 8 || width > MAX_ATLAS_DIM || height > MAX_ATLAS_DIM) {
    throw new Error(`Atlas dimensions ${width}×${height} out of supported range [8..${MAX_ATLAS_DIM}]`);
  }
  const gap = 1;
  const minDim = 4;

  interface RawPanel { name: string; lo: number; hi: number; uMin: number; uMax: number; vMin: number; vMax: number; du: number; dv: number }
  const rawPanels: RawPanel[] = [];
  for (const name of Object.keys(mesh.panels)) {
    const [lo, hi] = panelRange(mesh, name);
    let uMin = Infinity, uMax = -Infinity, vMin = Infinity, vMax = -Infinity;
    for (let v = lo; v < hi; v++) {
      const u = flatUv[v * 2];
      const w = flatUv[v * 2 + 1];
      if (!Number.isFinite(u) || !Number.isFinite(w)) throw new Error("Non-finite flat_uv coordinate");
      if (u < uMin) uMin = u;
      if (u > uMax) uMax = u;
      if (w < vMin) vMin = w;
      if (w > vMax) vMax = w;
    }
    rawPanels.push({ name, lo, hi, uMin, uMax, vMin, vMax, du: Math.max(uMax - uMin, 1e-5), dv: Math.max(vMax - vMin, 1e-5) });
  }
  rawPanels.sort((a, b) => Math.round(b.dv * 1000) - Math.round(a.dv * 1000) || Math.round(b.du * 1000) - Math.round(a.du * 1000) || compareUtf8(a.name, b.name));

  const tryPack = (scale: number): PanelRect[] | null => {
    const placed: PanelRect[] = [];
    let cx = 0, cy = 0, shelfH = 0;
    for (const p of rawPanels) {
      const pw = Math.max(minDim, Math.ceil(p.du * scale) + 1);
      const ph = Math.max(minDim, Math.ceil(p.dv * scale) + 1);
      if (cx > 0 && cx + pw > width) {
        cx = 0;
        cy += shelfH + gap;
        shelfH = 0;
      }
      if (cx + pw > width || cy + ph > height) return null;
      const scaleX = (pw - 1) / p.du;
      const scaleY = (ph - 1) / p.dv;
      placed.push({ name: p.name, lo: p.lo, hi: p.hi, x0: cx, y0: cy, w: pw, h: ph, uMin: p.uMin, vMin: p.vMin, scaleX, scaleY });
      cx += pw + gap;
      if (ph > shelfH) shelfH = ph;
    }
    return placed;
  };

  let loScale = 0.5, hiScale = Math.max(width, height) / 0.02;
  for (let it = 0; it < 36; it++) {
    const mid = 0.5 * (loScale + hiScale);
    if (tryPack(mid)) loScale = mid; else hiScale = mid;
  }
  const panels = tryPack(loScale) ?? tryPack(loScale * 0.95);
  if (!panels) throw new Error(`Cannot pack ${rawPanels.length} panels into ${width}×${height} atlas`);

  return rasterizePanels(mesh, flatUv, width, height, panels, { sewnFrame });
}

// Keep embedded tiles in wire order. Repacking quantized UVs can exchange
// symmetric panels and change which coefficients belong to which piece.
function rasterizePanels(
  mesh: GarmentMeshDescriptor, flatUv: ArrayLike<number>, width: number, height: number,
  panels: PanelRect[], orientation: { sewnFrame?: ArrayLike<number> } | { flags: Uint8Array },
): PatternAtlas {
  const n = mesh.vertices;
  const flatCopy = Float32Array.from(flatUv);
  const vertU = new Float32Array(n);
  const vertV = new Float32Array(n);
  const vertPanel = new Int16Array(n).fill(-1);
  const total = width * height;
  const texelPanel = new Int16Array(total).fill(-1);

  for (let pi = 0; pi < panels.length; pi++) {
    const p = panels[pi];
    for (let v = p.lo; v < p.hi; v++) {
      if (vertPanel[v] >= 0) throw new Error(`Vertex ${v} is covered by more than one panel`);
      vertU[v] = p.x0 + 0.5 + (flatCopy[v * 2] - p.uMin) * p.scaleX;
      vertV[v] = p.y0 + 0.5 + (flatCopy[v * 2 + 1] - p.vMin) * p.scaleY;
      vertPanel[v] = pi;
    }
    for (let ly = 0; ly < p.h; ly++) {
      const row = (p.y0 + ly) * width + p.x0;
      for (let lx = 0; lx < p.w; lx++) {
        if (texelPanel[row + lx] !== -1) throw new Error("Overlapping panel tiles");
        texelPanel[row + lx] = pi;
      }
    }
  }
  for (let v = 0; v < n; v++) {
    if (vertPanel[v] < 0) throw new Error(`Vertex ${v} is not covered by any panel in mesh.panels`);
  }

  const texelMask = new Uint8Array(total);
  const texelTri = new Int32Array(total).fill(-1);
  const texelBary = new Float32Array(total * 3);
  const doubleArea = new Float64Array(panels.length);
  const faceCount = new Uint32Array(panels.length);

  const tris = mesh.triangles;
  for (let t = 0; t < tris.length; t += 3) {
    const a = tris[t], b = tris[t + 1], c = tris[t + 2];
    if (!validVertex(a, n) || !validVertex(b, n) || !validVertex(c, n)) {
      throw new Error("Triangle index out of range");
    }
    const pi = vertPanel[a];
    if (pi < 0 || vertPanel[b] !== pi || vertPanel[c] !== pi) continue;
    const p = panels[pi];
    const ax = vertU[a], ay = vertV[a];
    const bx = vertU[b], by = vertV[b];
    const cx = vertU[c], cy = vertV[c];
    const det = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
    if (Math.abs(det) < 1e-10) continue;
    // A regular grid of pitch h has two triangles of area h²/2 per cell.
    // Measure on the pattern so repacking the same mesh preserves the pitch.
    const u = flatUv[2*a] - flatUv[2*c], v = flatUv[2*a+1] - flatUv[2*c+1];
    doubleArea[pi] += Math.abs(u*(flatUv[2*b+1]-flatUv[2*c+1]) - v*(flatUv[2*b]-flatUv[2*c]));
    faceCount[pi]++;
    const invDet = 1 / det;
    const minX = Math.max(p.x0, Math.floor(Math.min(ax, bx, cx)) - 1);
    const maxX = Math.min(p.x0 + p.w - 1, Math.ceil(Math.max(ax, bx, cx)) + 1);
    const minY = Math.max(p.y0, Math.floor(Math.min(ay, by, cy)) - 1);
    const maxY = Math.min(p.y0 + p.h - 1, Math.ceil(Math.max(ay, by, cy)) + 1);
    for (let gy = minY; gy <= maxY; gy++) {
      const py = gy + 0.5;
      for (let gx = minX; gx <= maxX; gx++) {
        const px = gx + 0.5;
        const w0 = ((by - cy) * (px - cx) + (cx - bx) * (py - cy)) * invDet;
        const w1 = ((cy - ay) * (px - cx) + (ax - cx) * (py - cy)) * invDet;
        const w2 = 1 - w0 - w1;
        if (w0 >= -1e-4 && w1 >= -1e-4 && w2 >= -1e-4) {
          const idx = gy * width + gx;
          if (!texelMask[idx]) {
            texelMask[idx] = 1;
            texelTri[idx] = t;
            const c0 = Math.max(0, w0), c1 = Math.max(0, w1), c2 = Math.max(0, w2);
            const s = c0 + c1 + c2 || 1;
            texelBary[idx * 3] = c0 / s;
            texelBary[idx * 3 + 1] = c1 / s;
            texelBary[idx * 3 + 2] = c2 / s;
          }
        }
      }
    }
  }

  const gutterSeed = new Int32Array(total).fill(-1);
  const skirtMask = new Uint8Array(total);
  const skirtTri = new Int32Array(total).fill(-1);
  const skirtBary = new Float32Array(total * 3);
  const queue = new Int32Array(total);
  let activeCount = 0;

  for (let pi = 0; pi < panels.length; pi++) {
    const p = panels[pi];
    let qHead = 0, qTail = 0;
    for (let ly = 0; ly < p.h; ly++) {
      const gy = p.y0 + ly;
      for (let lx = 0; lx < p.w; lx++) {
        const gx = p.x0 + lx;
        const idx = gy * width + gx;
        if (texelMask[idx]) {
          gutterSeed[idx] = idx;
          queue[qTail++] = idx;
          activeCount++;
        }
      }
    }
    while (qHead < qTail) {
      const cur = queue[qHead++];
      const gx = cur % width, gy = (cur - gx) / width;
      const seed = gutterSeed[cur];
      if (gx > p.x0 && gutterSeed[cur - 1] < 0) { gutterSeed[cur - 1] = seed; queue[qTail++] = cur - 1; }
      if (gx + 1 < p.x0 + p.w && gutterSeed[cur + 1] < 0) { gutterSeed[cur + 1] = seed; queue[qTail++] = cur + 1; }
      if (gy > p.y0 && gutterSeed[cur - width] < 0) { gutterSeed[cur - width] = seed; queue[qTail++] = cur - width; }
      if (gy + 1 < p.y0 + p.h && gutterSeed[cur + width] < 0) { gutterSeed[cur + width] = seed; queue[qTail++] = cur + width; }
    }
    for (let ly = 0; ly < p.h; ly++) {
      const gy = p.y0 + ly;
      for (let lx = 0; lx < p.w; lx++) {
        const gx = p.x0 + lx;
        const idx = gy * width + gx;
        if (texelMask[idx]) continue;
        const seed = gutterSeed[idx];
        if (seed < 0) continue;
        const sx = seed % width, sy = (seed - sx) / width;
        if (Math.abs(gx - sx) > 1 || Math.abs(gy - sy) > 1) continue;
        const t = texelTri[seed];
        if (t < 0) continue;
        const a = tris[t], b = tris[t + 1], c = tris[t + 2];
        const ax = vertU[a], ay = vertV[a];
        const bx = vertU[b], by = vertV[b];
        const cx = vertU[c], cy = vertV[c];
        const det = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
        if (Math.abs(det) < 1e-10) continue;
        const invDet = 1 / det;
        const px = gx + 0.5, py = gy + 0.5;
        const w0 = ((by - cy) * (px - cx) + (cx - bx) * (py - cy)) * invDet;
        const w1 = ((cy - ay) * (px - cx) + (ax - cx) * (py - cy)) * invDet;
        const w2 = 1 - w0 - w1;
        if (Math.abs(w0) <= 2.5 && Math.abs(w1) <= 2.5 && Math.abs(w2) <= 2.5) {
          skirtMask[idx] = 1;
          skirtTri[idx] = t;
          skirtBary[idx * 3] = w0;
          skirtBary[idx * 3 + 1] = w1;
          skirtBary[idx * 3 + 2] = w2;
        }
      }
    }
  }

  const seams = seamsInWireOrder(mesh);
  const sewnFrame = "flags" in orientation ? undefined : orientation.sewnFrame;
  const seamReversed = "flags" in orientation ? orientation.flags : new Uint8Array(seams.length).fill(1);
  if (seamReversed.length !== seams.length) throw new Error("Embedded seam count does not match mesh.seams");
  const pairBuf: number[] = [];
  for (const [si, seam] of seams.entries()) {
    const len = Math.min(seam.side_a.length, seam.side_b.length);
    if (sewnFrame && len > 0) {
      let fwdSum = 0, revSum = 0;
      for (let k = 0; k < len; k++) {
        const a = seam.side_a[k] * 3;
        const bf = seam.side_b[k] * 3;
        const br = seam.side_b[len - 1 - k] * 3;
        fwdSum += Math.hypot(sewnFrame[a] - sewnFrame[bf], sewnFrame[a + 1] - sewnFrame[bf + 1], sewnFrame[a + 2] - sewnFrame[bf + 2]);
        revSum += Math.hypot(sewnFrame[a] - sewnFrame[br], sewnFrame[a + 1] - sewnFrame[br + 1], sewnFrame[a + 2] - sewnFrame[br + 2]);
      }
      if (!Number.isFinite(fwdSum) || !Number.isFinite(revSum)) throw new Error("Non-finite sewn seam distance");
      seamReversed[si] = revSum <= fwdSum ? 1 : 0;
    }
    for (let k = 0; k < len; k++) {
      pairBuf.push(seam.side_a[k], seam.side_b[seamReversed[si] ? len - 1 - k : k]);
    }
  }

  return {
    width,
    height,
    vertices: n,
    panels,
    rasterTriangles: Uint32Array.from(tris),
    meshPitchM: doubleArea.map((area, i) => faceCount[i] ? Math.sqrt(area / faceCount[i]) : 0),
    flatUv: flatCopy,
    vertU,
    vertV,
    vertPanel,
    texelMask,
    texelPanel,
    texelTri,
    texelBary,
    gutterSeed,
    skirtMask,
    skirtTri,
    skirtBary,
    seamPairs: new Int32Array(pairBuf),
    seamReversed,
    fillFraction: activeCount / total,
  };
}

/** Shelf-pack flat sewing panels from a frame-0 cutting-board 3D buffer `(u = x, v = z)`. */
export function buildPatternAtlas(
  mesh: GarmentMeshDescriptor,
  flatFrame: ArrayLike<number>,
  width = 64,
  height = 64,
  sewnFrame?: ArrayLike<number>,
): PatternAtlas {
  return buildPatternAtlasFromUv(mesh, extractFlatUvFromFrame0(flatFrame, mesh.vertices), width, height, sewnFrame);
}

/** Rasterize one frame with panel-private fill. Pass null for signed
 * diagnostic displacements in metres, a box for [0, 1] transport channels. */
export function rasterizeFrame(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frame: ArrayLike<number>,
  bbox: BBox3 | null,
  harmonicGutter: boolean,
): [Float32Array, Float32Array, Float32Array] {
  const { width, height, panels, texelMask, texelTri, texelBary, gutterSeed, skirtMask, skirtTri, skirtBary } = atlas;
  const tris = atlas.rasterTriangles;
  if (mesh.vertices !== atlas.vertices || frame.length !== atlas.vertices * 3 ||
      tris.length !== mesh.triangles.length) throw new Error("Frame or triangle count does not match atlas");
  for (let i = 0; i < tris.length; i++) {
    if (tris[i] !== mesh.triangles[i]) throw new Error("Triangle order does not match atlas");
  }
  const total = width * height;
  const chX = new Float32Array(total);
  const chY = new Float32Array(total);
  const chZ = new Float32Array(total);
  const invX = bbox ? 1 / (bbox.max[0] - bbox.min[0]) : 1;
  const invY = bbox ? 1 / (bbox.max[1] - bbox.min[1]) : 1;
  const invZ = bbox ? 1 / (bbox.max[2] - bbox.min[2]) : 1;
  function store(i: number, x: number, y: number, z: number) {
    chX[i] = bbox ? Math.max(0, Math.min(1, (x - bbox.min[0]) * invX)) : x;
    chY[i] = bbox ? Math.max(0, Math.min(1, (y - bbox.min[1]) * invY)) : y;
    chZ[i] = bbox ? Math.max(0, Math.min(1, (z - bbox.min[2]) * invZ)) : z;
  }
  for (let i = 0; i < total; i++) {
    if (!texelMask[i]) continue;
    const t = texelTri[i];
    const a = tris[t] * 3, b = tris[t + 1] * 3, c = tris[t + 2] * 3;
    const w0 = texelBary[i * 3], w1 = texelBary[i * 3 + 1], w2 = texelBary[i * 3 + 2];
    const x = w0 * frame[a] + w1 * frame[b] + w2 * frame[c];
    const y = w0 * frame[a + 1] + w1 * frame[b + 1] + w2 * frame[c + 1];
    const z = w0 * frame[a + 2] + w1 * frame[b + 2] + w2 * frame[c + 2];
    store(i, x, y, z);
  }

  if (harmonicGutter) {
    for (const p of panels) {
      for (let ly = 0; ly < p.h; ly++) {
        const gy = p.y0 + ly;
        for (let lx = 0; lx < p.w; lx++) {
          const idx = gy * width + (p.x0 + lx);
          if (texelMask[idx]) continue;
          if (skirtMask[idx]) {
            const t = skirtTri[idx];
            const a = tris[t] * 3, b = tris[t + 1] * 3, c = tris[t + 2] * 3;
            const w0 = skirtBary[idx * 3], w1 = skirtBary[idx * 3 + 1], w2 = skirtBary[idx * 3 + 2];
            const x = w0 * frame[a] + w1 * frame[b] + w2 * frame[c];
            const y = w0 * frame[a + 1] + w1 * frame[b + 1] + w2 * frame[c + 1];
            const z = w0 * frame[a + 2] + w1 * frame[b + 2] + w2 * frame[c + 2];
            store(idx, x, y, z);
          } else {
            const s = gutterSeed[idx];
            if (s >= 0) {
              chX[idx] = chX[s];
              chY[idx] = chY[s];
              chZ[idx] = chZ[s];
            }
          }
        }
      }
      for (let pass = 0; pass < 16; pass++) {
        for (let ly = 0; ly < p.h; ly++) {
          const gy = p.y0 + ly;
          for (let lx = 0; lx < p.w; lx++) {
            const idx = gy * width + (p.x0 + lx);
            if (texelMask[idx] || skirtMask[idx]) continue;
            let sx = 0, sy = 0, sz = 0, cnt = 0;
            if (lx > 0) { sx += chX[idx - 1]; sy += chY[idx - 1]; sz += chZ[idx - 1]; cnt++; }
            if (lx + 1 < p.w) { sx += chX[idx + 1]; sy += chY[idx + 1]; sz += chZ[idx + 1]; cnt++; }
            if (ly > 0) { sx += chX[idx - width]; sy += chY[idx - width]; sz += chZ[idx - width]; cnt++; }
            if (ly + 1 < p.h) { sx += chX[idx + width]; sy += chY[idx + width]; sz += chZ[idx + width]; cnt++; }
            if (cnt > 0) {
              const inv = 1 / cnt;
              chX[idx] = sx * inv;
              chY[idx] = sy * inv;
              chZ[idx] = sz * inv;
            }
          }
        }
      }
    }
  }
  // A seeded tile is flood-filled to every corner. Quantization may leave
  // no triangle samples, in which case only a constant can be recovered.
  for (const p of panels) {
    if (gutterSeed[p.y0 * width + p.x0] >= 0) continue;
    const i = 3 * p.lo;
    for (let j = i + 3; j < 3 * p.hi; j += 3) {
      if (frame[j] !== frame[i] || frame[j + 1] !== frame[i + 1] || frame[j + 2] !== frame[i + 2]) {
        throw new Error(`No triangle samples for panel '${p.name}'`);
      }
    }
    for (let y = p.y0; y < p.y0 + p.h; y++) {
      for (let x = p.x0; x < p.x0 + p.w; x++) store(y * width + x, frame[i], frame[i + 1], frame[i + 2]);
    }
  }
  return [chX, chY, chZ];
}

/** Pack normalized `[chX, chY, chZ]` into a `3W×H` 10-bit `Uint16Array` grayscale luma frame (`0..1023`). */
export function packLuma3wFrame10Bit(
  chX: Float32Array,
  chY: Float32Array,
  chZ: Float32Array,
  width: number,
  height: number,
): Uint16Array {
  const out = new Uint16Array(width * 3 * height);
  const w3 = width * 3;
  for (let y = 0; y < height; y++) {
    const sRow = y * width;
    const dRow = y * w3;
    for (let x = 0; x < width; x++) {
      out[dRow + x] = Math.round(Math.max(0, Math.min(1, chX[sRow + x])) * 1023);
      out[dRow + width + x] = Math.round(Math.max(0, Math.min(1, chY[sRow + x])) * 1023);
      out[dRow + width * 2 + x] = Math.round(Math.max(0, Math.min(1, chZ[sRow + x])) * 1023);
    }
  }
  return out;
}

/** Apply BT.709 RGB -> YCbCr -> 2×2 chroma box-downsample -> RGB to demonstrate Trap #2 (YUV 4:2:0). */
function applyYuv420Blur(chX: Float32Array, chY: Float32Array, chZ: Float32Array, w: number, h: number) {
  const total = w * h;
  const Y = new Float32Array(total);
  const Cb = new Float32Array(total);
  const Cr = new Float32Array(total);
  for (let i = 0; i < total; i++) {
    const r = chX[i], g = chY[i], b = chZ[i];
    Y[i] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    Cb[i] = -0.114572 * r - 0.385428 * g + 0.5 * b;
    Cr[i] = 0.5 * r - 0.454153 * g - 0.045847 * b;
  }
  for (let y = 0; y < h; y += 2) {
    const y1 = Math.min(h - 1, y + 1);
    for (let x = 0; x < w; x += 2) {
      const x1 = Math.min(w - 1, x + 1);
      const i00 = y * w + x, i10 = y * w + x1, i01 = y1 * w + x, i11 = y1 * w + x1;
      const mCb = 0.25 * (Cb[i00] + Cb[i10] + Cb[i01] + Cb[i11]);
      const mCr = 0.25 * (Cr[i00] + Cr[i10] + Cr[i01] + Cr[i11]);
      Cb[i00] = Cb[i10] = Cb[i01] = Cb[i11] = mCb;
      Cr[i00] = Cr[i10] = Cr[i01] = Cr[i11] = mCr;
    }
  }
  for (let i = 0; i < total; i++) {
    const l = Y[i], cb = Cb[i], cr = Cr[i];
    chX[i] = Math.max(0, Math.min(1, l + 1.5748 * cr));
    chY[i] = Math.max(0, Math.min(1, l - 0.187324 * cb - 0.468124 * cr));
    chZ[i] = Math.max(0, Math.min(1, l + 1.8556 * cb));
  }
}

/** Sample decoded atlas channels strictly within each vertex's own panel tile. */
export function sampleAtlasToVertices(
  atlas: PatternAtlas,
  chX: Float32Array,
  chY: Float32Array,
  chZ: Float32Array,
  bbox: BBox3,
  out?: Float32Array,
): Float32Array {
  const { width, vertices, panels, vertU, vertV, vertPanel } = atlas;
  const pos = out && out.length === vertices * 3 ? out : new Float32Array(vertices * 3);
  const dx = bbox.max[0] - bbox.min[0];
  const dy = bbox.max[1] - bbox.min[1];
  const dz = bbox.max[2] - bbox.min[2];

  for (let v = 0; v < vertices; v++) {
    const p = panels[vertPanel[v]];
    const minX = p.x0, maxX = p.x0 + p.w - 1;
    const minY = p.y0, maxY = p.y0 + p.h - 1;
    const fx = Math.max(minX, Math.min(maxX, vertU[v] - 0.5));
    const fy = Math.max(minY, Math.min(maxY, vertV[v] - 0.5));
    const x0 = Math.floor(fx), y0 = Math.floor(fy);
    const x1 = Math.min(maxX, x0 + 1), y1 = Math.min(maxY, y0 + 1);
    const tx = fx - x0, ty = fy - y0;
    const i00 = y0 * width + x0, i10 = y0 * width + x1;
    const i01 = y1 * width + x0, i11 = y1 * width + x1;
    const w00 = (1 - tx) * (1 - ty), w10 = tx * (1 - ty), w01 = (1 - tx) * ty, w11 = tx * ty;

    const nx = w00 * chX[i00] + w10 * chX[i10] + w01 * chX[i01] + w11 * chX[i11];
    const ny = w00 * chY[i00] + w10 * chY[i10] + w01 * chY[i01] + w11 * chY[i11];
    const nz = w00 * chZ[i00] + w10 * chZ[i10] + w01 * chZ[i01] + w11 * chZ[i11];
    pos[v * 3] = bbox.min[0] + nx * dx;
    pos[v * 3 + 1] = bbox.min[1] + ny * dy;
    pos[v * 3 + 2] = bbox.min[2] + nz * dz;
  }
  return pos;
}

/** Union-find canonical seam welding using an explicit bitmask `activeBits`. */
export function applySeamWeldFromMask(
  decoded: Float32Array,
  seamPairs: Int32Array,
  n: number,
  activeBits: Uint8Array,
): { maxCrackMm: number; activePairs: number } {
  const pairCount = seamPairs.length >> 1;
  let activePairs = 0;
  const parent = new Int32Array(n);
  for (let i = 0; i < n; i++) parent[i] = i;

  const find = (x: number): number => {
    while (parent[x] !== x) {
      parent[x] = parent[parent[x]];
      x = parent[x];
    }
    return x;
  };

  for (let k = 0; k < pairCount; k++) {
    if (((activeBits[k >> 3] >> (k & 7)) & 1) === 0) continue;
    activePairs++;
    const a = seamPairs[k * 2], b = seamPairs[k * 2 + 1];
    const ra = find(a), rb = find(b);
    if (ra !== rb) {
      if (ra < rb) parent[rb] = ra; else parent[ra] = rb;
    }
  }

  if (activePairs > 0) {
    const sum = new Float64Array(n * 3);
    const cnt = new Int32Array(n);
    for (let i = 0; i < n; i++) {
      const r = find(i);
      parent[i] = r;
      sum[r * 3] += decoded[i * 3];
      sum[r * 3 + 1] += decoded[i * 3 + 1];
      sum[r * 3 + 2] += decoded[i * 3 + 2];
      cnt[r]++;
    }
    for (let i = 0; i < n; i++) {
      const r = parent[i];
      if (cnt[r] > 1) {
        const inv = 1 / cnt[r];
        decoded[i * 3] = sum[r * 3] * inv;
        decoded[i * 3 + 1] = sum[r * 3 + 1] * inv;
        decoded[i * 3 + 2] = sum[r * 3 + 2] * inv;
      }
    }
  }
  return { maxCrackMm: 0, activePairs };
}

export function applySeamWeldAndMeasure(
  decoded: Float32Array,
  reference: ArrayLike<number>,
  seamPairs: Int32Array,
  n: number,
  weld: boolean,
): { maxCrackMm: number; activePairs: number; weldedVertices?: Uint8Array } {
  let activePairs = 0;
  let maxCrackSq = 0;
  const parent = weld ? new Int32Array(n) : null;
  if (parent) for (let i = 0; i < n; i++) parent[i] = i;

  const find = (x: number): number => {
    while (parent![x] !== x) {
      parent![x] = parent![parent![x]];
      x = parent![x];
    }
    return x;
  };

  for (let p = 0; p < seamPairs.length; p += 2) {
    const a = seamPairs[p], b = seamPairs[p + 1];
    const rx = reference[a * 3] - reference[b * 3];
    const ry = reference[a * 3 + 1] - reference[b * 3 + 1];
    const rz = reference[a * 3 + 2] - reference[b * 3 + 2];
    if (rx * rx + ry * ry + rz * rz > 1e-6) continue;
    activePairs++;
    if (parent) {
      const ra = find(a), rb = find(b);
      if (ra !== rb) {
        if (ra < rb) parent[rb] = ra; else parent[ra] = rb;
      }
    } else {
      const dx = decoded[a * 3] - decoded[b * 3];
      const dy = decoded[a * 3 + 1] - decoded[b * 3 + 1];
      const dz = decoded[a * 3 + 2] - decoded[b * 3 + 2];
      const d2 = dx * dx + dy * dy + dz * dz;
      if (d2 > maxCrackSq) maxCrackSq = d2;
    }
  }

  if (parent && activePairs > 0) {
    const weldedVertices = new Uint8Array(n);
    const sum = new Float64Array(n * 3);
    const cnt = new Int32Array(n);
    for (let i = 0; i < n; i++) {
      const r = find(i);
      parent[i] = r;
      sum[r * 3] += decoded[i * 3];
      sum[r * 3 + 1] += decoded[i * 3 + 1];
      sum[r * 3 + 2] += decoded[i * 3 + 2];
      cnt[r]++;
    }
    for (let i = 0; i < n; i++) {
      const r = parent[i];
      if (cnt[r] > 1) {
        weldedVertices[i] = 1;
        const inv = 1 / cnt[r];
        decoded[i * 3] = sum[r * 3] * inv;
        decoded[i * 3 + 1] = sum[r * 3 + 1] * inv;
        decoded[i * 3 + 2] = sum[r * 3 + 2] * inv;
      }
    }
    return { maxCrackMm: 0, activePairs, weldedVertices };
  }

  return { maxCrackMm: Math.sqrt(maxCrackSq) * 1000, activePairs };
}

function extractPanelBlock(ch: Float32Array, atlasW: number, p: PanelRect): Float32Array {
  const block = new Float32Array(p.w * p.h);
  for (let ly = 0; ly < p.h; ly++) {
    const srcOff = (p.y0 + ly) * atlasW + p.x0;
    const dstOff = ly * p.w;
    for (let lx = 0; lx < p.w; lx++) block[dstOff + lx] = ch[srcOff + lx];
  }
  return block;
}

function writePanelBlock(dst: Float32Array, atlasW: number, p: PanelRect, block: Float32Array) {
  for (let ly = 0; ly < p.h; ly++) {
    const dstOff = (p.y0 + ly) * atlasW + p.x0;
    const srcOff = ly * p.w;
    for (let lx = 0; lx < p.w; lx++) dst[dstOff + lx] = block[srcOff + lx];
  }
}

/** A preview of one immutable recording at fixed settings. Neighbouring
 * frames always occupy different slots, including after a backwards seek.
 * Callers treat the returned buffers as read-only. */
export function createPreviewDecoder(
  atlas: PatternAtlas, mesh: GarmentMeshDescriptor, frames: readonly Float32Array[], bbox: BBox3, options: EncodeOptions,
) {
  const settings = { ...options };
  const slots: { index: number; result: DecodedFrameResult }[] = [];
  return (index: number, input = frames[index]): DecodedFrameResult => {
    const reference = frames[index];
    if (!reference) throw new RangeError("Preview frame outside the recording");
    // An injected impulse must never become the next frame's clean predecessor.
    if (input !== reference) return encodeDecodeFrame(atlas, mesh, input, bbox, settings, reference);
    const slot = index % 2;
    if (slots[slot]?.index !== index) {
      slots[slot] = { index, result: encodeDecodeFrame(atlas, mesh, reference, bbox, settings) };
    }
    return slots[slot].result;
  };
}

function checkedDctOptions({ bits, freqCutoff, dctQuantStep }: EncodeOptions) {
  if (bits !== 8 && bits !== 10 && bits !== 12 && bits !== 16) {
    throw new Error(`Unsupported FTGV bit depth ${bits}`);
  }
  if (!Number.isFinite(freqCutoff) || freqCutoff < 0.02 || freqCutoff > 1) {
    throw new Error(`freqCutoff must lie in [0.02, 1], got ${freqCutoff}`);
  }
  const levels = (1 << bits) - 1;
  const qStep = dctQuantStep === undefined || dctQuantStep === 0 ? 2 / levels : dctQuantStep;
  if (!Number.isFinite(qStep) || qStep < 1e-12) {
    throw new Error(`dctQuantStep must be finite and >= 1e-12, got ${qStep}`);
  }
  const cutoffSq = freqCutoff >= 0.9999 ? Infinity : 2 * freqCutoff * freqCutoff;
  return { levels, cutoffSq, qStep };
}

/** Encode and decode one cloth frame through Pattern-Aligned Per-Panel 2D-DCT.
 * Diagnostics can perturb the input. The original pose still defines which
 * seams have closed and the reference surface for the error heatmap. */
export function encodeDecodeFrame(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frame: ArrayLike<number>,
  bbox: BBox3,
  options: EncodeOptions,
  reference: ArrayLike<number> = frame,
): DecodedFrameResult {
  const { width, height, vertices, panels } = atlas;
  if (mesh.vertices !== vertices || reference.length !== 3 * vertices || frame.length !== 3 * vertices) {
    throw new RangeError("Frame and reference must match the atlas vertex count");
  }
  for (let i = 0; i < frame.length; i++) {
    if (!Number.isFinite(frame[i]) || (reference !== frame && !Number.isFinite(reference[i]))) {
      throw new RangeError("Non-finite frame or reference coordinate");
    }
  }
  const { levels, cutoffSq, qStep: streamStep } = checkedDctOptions(options);
  const total = width * height;
  const [chX, chY, chZ] = rasterizeFrame(atlas, mesh, frame, bbox, options.harmonicGutter);
  const srcChannels = [chX, chY, chZ];
  const decodedChannels = [new Float32Array(total), new Float32Array(total), new Float32Array(total)];
  const invLevels = 1 / levels;
  const qStep = options.dctQuantStep === 0 ? 0 : streamStep;

  const spectrumLog = new Float32Array(total);
  let maxLog = 1e-9;
  let nonzeroCoeffs = 0;
  let totalCoeffs = 0;

  for (const p of panels) {
    const blockLen = p.w * p.h;
    totalCoeffs += blockLen * 3;
    for (let c = 0; c < 3; c++) {
      const block = extractPanelBlock(srcChannels[c], width, p);
      // The stream quantizes coefficients, then reconstructed texels.
      // Rounding the source first adds a second, spatial staircase.
      const dct = dct2d(block, p.w, p.h);
      for (let kv = 0; kv < p.h; kv++) {
        const nv = kv / Math.max(1, p.h - 1);
        for (let ku = 0; ku < p.w; ku++) {
          const nu = ku / Math.max(1, p.w - 1);
          const bIdx = kv * p.w + ku;
          const aIdx = (p.y0 + kv) * width + (p.x0 + ku);
          spectrumLog[aIdx] += Math.log1p(Math.abs(dct[bIdx]) * 40);
          if (ku + kv > 0 && nu * nu + nv * nv > cutoffSq) {
            dct[bIdx] = 0;
          } else if (qStep > 0) {
            dct[bIdx] = roundHalfAway(dct[bIdx] / qStep) * qStep;
          }
          if (dct[bIdx] !== 0) nonzeroCoeffs++;
        }
      }
      const rec = idct2d(dct, p.w, p.h);
      for (let i = 0; i < blockLen; i++) {
        rec[i] = Math.round(Math.max(0, Math.min(1, rec[i])) * levels) * invLevels;
      }
      writePanelBlock(decodedChannels[c], width, p, rec);
    }
  }

  for (let i = 0; i < total; i++) {
    spectrumLog[i] /= 3;
    if (spectrumLog[i] > maxLog) maxLog = spectrumLog[i];
  }
  for (let i = 0; i < total; i++) spectrumLog[i] /= maxLog;

  if (options.simulate420) {
    applyYuv420Blur(decodedChannels[0], decodedChannels[1], decodedChannels[2], width, height);
  }

  const atlasRgb = new Float32Array(total * 3);
  for (let i = 0; i < total; i++) {
    atlasRgb[i * 3] = decodedChannels[0][i];
    atlasRgb[i * 3 + 1] = decodedChannels[1][i];
    atlasRgb[i * 3 + 2] = decodedChannels[2][i];
  }

  const positions = sampleAtlasToVertices(atlas, decodedChannels[0], decodedChannels[1], decodedChannels[2], bbox);
  const { maxCrackMm, activePairs, weldedVertices } = applySeamWeldAndMeasure(
    positions, reference, atlas.seamPairs, vertices, options.weldSeams,
  );

  const vertexErrorMm = new Float32Array(vertices);
  let sumSq = 0;
  let maxMm = 0;
  for (let v = 0; v < vertices; v++) {
    const errMm = Math.hypot(
      positions[v * 3] - reference[v * 3],
      positions[v * 3 + 1] - reference[v * 3 + 1],
      positions[v * 3 + 2] - reference[v * 3 + 2],
    ) * 1000;
    vertexErrorMm[v] = errMm;
    sumSq += errMm * errMm;
    if (errMm > maxMm) maxMm = errMm;
  }
  const sorted = Float32Array.from(vertexErrorMm).sort();
  const p95Mm = sorted[Math.min(vertices - 1, Math.floor(vertices * 0.95))];
  const rmsMm = Math.sqrt(sumSq / Math.max(1, vertices));

  return {
    positions,
    weldedVertices,
    atlasRgb,
    spectrumLog,
    vertexErrorMm,
    rmsMm,
    p95Mm,
    maxMm,
    maxSeamCrackMm: maxCrackMm,
    activeSeamPairs: activePairs,
    zeroCoeffFraction: 1 - nonzeroCoeffs / Math.max(1, totalCoeffs),
    nonzeroCoeffs,
    totalCoeffs,
  };
}

// A tilted plane contributes energy even at high odd DCT frequencies.
// Fit each coordinate against the two pattern axes before filling the gutter.
function panelResiduals(atlas: PatternAtlas, frame: ArrayLike<number>, previous: ArrayLike<number> | null) {
  const flat = atlas.flatUv;
  const copy = (points: ArrayLike<number>) => {
    if (points.length !== 3*atlas.vertices) throw Error("Spectrum frame vertex count mismatch");
    const out = Float64Array.from(points);
    if (!out.every(x => Number.isFinite(Math.fround(x)))) throw Error("Invalid display vertex coordinate");
    return out;
  };
  const cur = copy(frame), prev = previous && copy(previous);
  const cross = (a: number[], b: number[]) =>
    [a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]];
  const squared = ([x,y,z]: number[]) => x*x+y*y+z*z;
  for (const { lo, hi, name } of atlas.panels) {
    const n = hi-lo;
    let u0 = 0, v0 = 0;
    for (let i = lo; i < hi; i++) { u0 += flat[2*i]; v0 += flat[2*i+1]; }
    u0 /= n; v0 /= n;
    let uu = 0, uv = 0, vv = 0;
    for (let i = lo; i < hi; i++) {
      const u = flat[2*i]-u0, v = flat[2*i+1]-v0;
      uu += u*u; uv += u*v; vv += v*v;
    }
    const det = uu*vv - uv*uv;
    if (!Number.isFinite(det) || det <= Number.EPSILON*uu*vv) throw Error("Singular flat panel " + name);
    const detrend = (out: Float64Array) => {
      const du = [], dv = [];
      for (let axis = 0; axis < 3; axis++) {
        let mean = 0, ux = 0, vx = 0;
        for (let i = lo; i < hi; i++) mean += out[3*i+axis];
        mean /= n;
        for (let i = lo; i < hi; i++) {
          const x = out[3*i+axis]-mean;
          ux += (flat[2*i]-u0)*x;
          vx += (flat[2*i+1]-v0)*x;
        }
        du[axis] = (vv*ux - uv*vx)/det;
        dv[axis] = (uu*vx - uv*ux)/det;
        for (let i = lo; i < hi; i++) out[3*i+axis] -= mean + du[axis]*(flat[2*i]-u0) + dv[axis]*(flat[2*i+1]-v0);
      }
      const normal = cross(du,dv), length = Math.sqrt(squared(normal));
      if (length <= 1e-8*Math.max(squared(du), squared(dv))) return null;
      const width = Math.sqrt(squared(du));
      const x = du.map(t => t/width), z = normal.map(t => t/length);
      return [x, cross(z,x), z];
    };
    const current = detrend(cur);
    if (prev) {
      // Align the old residual without removing changes in amplitude or sign.
      // Without a stable panel normal, keep both samples in world axes.
      const before = detrend(prev);
      if (before && current) for (let i = 3*lo; i < 3*hi; i += 3) {
        const [a,b,c] = before.map(v => v[0]*prev[i] + v[1]*prev[i+1] + v[2]*prev[i+2]);
        for (let k = 0; k < 3; k++) prev[i+k] = current[0][k]*a + current[1][k]*b + current[2][k]*c;
      }
    }
  }
  return { cur, prev };
}

/** One-frame ±16 mm diagnostic impulse in material coordinates, independent of atlas packing. */
export function injectCheckerboard(atlas: PatternAtlas, frame: Float32Array): Float32Array {
  if (frame.length !== 3*atlas.vertices) throw Error("Checkerboard frame vertex count mismatch");
  const noisy = new Float32Array(frame);
  const { flatUv, meshPitchM } = atlas;
  for (const [i, p] of atlas.panels.entries()) {
    const h = meshPitchM[i];
    if (!Number.isFinite(h) || h <= 0) throw Error(`No mesh samples for panel ${p.name}`);
    for (let j = p.lo; j < p.hi; j++) {
      const u = Math.round((flatUv[2*j] - p.uMin) / h);
      const v = Math.round((flatUv[2*j+1] - p.vMin) / h);
      noisy[3*j+1] += ((u + v) & 1) === 0 ? 0.016 : -0.016;
    }
  }
  return noisy;
}

/** Frequency-domain drape, wrinkle wavelength, pattern-axis anisotropy, and numerical ringing diagnostics. */
export function analyzeWrinkleSpectrum(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frame: ArrayLike<number>,
  prevFrame: ArrayLike<number> | null,
  frameIndex: number,
  prevFrameIndex: number | null = null,
): WrinkleDiagnosticsReport {
  const { cur, prev } = panelResiduals(atlas, frame, prevFrame);
  const chCur = rasterizeFrame(atlas, mesh, cur, null, true);
  const chPrev = prev ? rasterizeFrame(atlas, mesh, prev, null, true) : null;

  const panels: PanelWrinkleDiagnostics[] = [];
  let sumHf = 0, maxHf = 0, maxFlicker = 0;
  let anyFlag = false;

  for (const [i, p] of atlas.panels.entries()) {
    const blockLen = p.w * p.h;
    // DCT-II reflects half a sample outside each end of the grid.
    const spanUMm = p.w / p.scaleX * 1000;
    const spanVMm = p.h / p.scaleY * 1000;
    // k / (2 span) relative to the lower of mesh and raster Nyquist limits.
    const pitchMm = atlas.meshPitchM[i] * 1000;
    if (!Number.isFinite(pitchMm) || pitchMm <= 0) throw Error(`No mesh samples for panel ${p.name}`);
    const denomU = Math.min(p.w, spanUMm / pitchMm);
    const denomV = Math.min(p.h, spanVMm / pitchMm);

    let eLow = 0, eMid = 0, eHigh = 0;
    let dtTotal = 0, dtHigh = 0;
    const modeEnergy = new Float64Array(blockLen);

    for (let c = 0; c < 3; c++) {
      const dctCur = dct2d(extractPanelBlock(chCur[c], atlas.width, p), p.w, p.h);
      const dctPrev = chPrev ? dct2d(extractPanelBlock(chPrev[c], atlas.width, p), p.w, p.h) : null;

      for (let kv = 0; kv < p.h; kv++) {
        const nv = kv / denomV;
        for (let ku = 0; ku < p.w; ku++) {
          if (ku + kv < 2) continue;
          const nu = ku / denomU;
          const idx = kv * p.w + ku;
          const r = Math.sqrt(0.5 * (nu * nu + nv * nv));
          const e = dctCur[idx] * dctCur[idx];
          modeEnergy[idx] += e;
          if (r <= 0.25) eLow += e;
          else if (r <= 0.45) eMid += e;
          else eHigh += e;
          if (dctPrev) {
            const diff = dctCur[idx] - dctPrev[idx];
            const de = diff * diff;
            dtTotal += de;
            if (r > 0.45) dtHigh += de;
          }
        }
      }
    }

    const noise = 1e-14 * blockLen; // 0.1 micrometre RMS on the f32 display grid
    const eAc = eLow + eMid + eHigh;
    const lowBandFrac = eAc > noise ? eLow / eAc : 0;
    const midBandFrac = eAc > noise ? eMid / eAc : 0;
    const highBandFrac = eAc > noise ? eHigh / eAc : 0;
    const temporalHfFlicker = dtTotal > noise ? dtHigh / dtTotal : 0;

    let bestIdx = 0, bestE = -1;
    let eU = 0, eV = 0;
    for (let kv = 0; kv < p.h; kv++) {
      const v2 = (kv / spanVMm) ** 2;
      for (let ku = 0; ku < p.w; ku++) {
        if (ku + kv < 2) continue;
        const idx = kv * p.w + ku;
        // Project onto the physical pattern axes. A diagonal contributes to both.
        const u2 = (ku / spanUMm) ** 2;
        const energy = modeEnergy[idx] / (u2 + v2);
        eU += energy * u2;
        eV += energy * v2;
        if (modeEnergy[idx] > bestE) {
          bestE = modeEnergy[idx];
          bestIdx = idx;
        }
      }
    }
    const anisotropyUOverV = eAc > noise ? eU / Math.max(1e-18, eV) : 0;
    let dominantWavelengthMm = 0;
    if (eAc > noise && bestE > 0) {
      const ku = bestIdx % p.w;
      const kv = (bestIdx - ku) / p.w;
      const kU = ku / (2 * spanUMm);
      const kV = kv / (2 * spanVMm);
      const kMag = Math.hypot(kU, kV);
      if (kMag > 1e-9) dominantWavelengthMm = 1 / kMag;
    }

    const numericalRingingSuspect = highBandFrac > 0.12;
    const temporalHfJitterSuspect = temporalHfFlicker > 0.35;
    if (numericalRingingSuspect || temporalHfJitterSuspect) anyFlag = true;
    sumHf += highBandFrac;
    if (highBandFrac > maxHf) maxHf = highBandFrac;
    if (temporalHfFlicker > maxFlicker) maxFlicker = temporalHfFlicker;

    panels.push({
      panel: p.name,
      tileW: p.w,
      tileH: p.h,
      lowBandFrac,
      midBandFrac,
      highBandFrac,
      anisotropyUOverV,
      dominantWavelengthMm,
      temporalHfFlicker,
      numericalRingingSuspect,
      temporalHfJitterSuspect,
    });
  }

  return {
    diagnosticOnly: true,
    frameIndex,
    prevFrameIndex,
    meanHighBandFrac: sumHf / Math.max(1, atlas.panels.length),
    maxHighBandFrac: maxHf,
    maxTemporalHfFlicker: maxFlicker,
    anyRingingOrJitterFlag: anyFlag,
    panels,
  };
}

function pushSignedVarint(out: number[], val: number) {
  if (!Number.isSafeInteger(val) || Math.abs(val) > MAX_SAFE_DCT_INT) {
    throw new Error(`Signed varint value out of safe integer range: ${val}`);
  }
  let u = val >= 0 ? val * 2 : -val * 2 - 1;
  while (u >= 0x80) {
    out.push((u % 0x80) | 0x80);
    u = Math.floor(u / 0x80);
  }
  out.push(u);
}

function readSignedVarint(buf: Uint8Array, cur: { pos: number }): number {
  let u = 0;
  let mul = 1;
  let shift = 0;
  for (;;) {
    if (cur.pos >= buf.length) throw new Error("Truncated varint in FTGV stream");
    if (shift >= 53) throw new Error("Varint overflow in FTGV stream");
    const b = buf[cur.pos++];
    u += (b & 0x7f) * mul;
    if (!Number.isSafeInteger(u)) throw new Error("Varint overflow in FTGV stream");
    if ((b & 0x80) === 0) break;
    mul *= 128;
    shift += 7;
  }
  return (u % 2 === 0) ? u / 2 : -((u + 1) / 2);
}

/** Build deterministic diagonal zigzag scan order over a W × H DCT frequency block. */
export function buildZigzagOrder(width: number, height: number): Int32Array {
  const total = width * height;
  const scanOrder = new Int32Array(total);
  const coords: [number, number, number][] = [];
  for (let kv = 0; kv < height; kv++) {
    for (let ku = 0; ku < width; ku++) {
      coords.push([ku + kv, kv, ku]);
    }
  }
  coords.sort((a, b) => a[0] - b[0] || ((a[0] & 1) === 0 ? a[1] - b[1] : b[1] - a[1]));
  for (let i = 0; i < total; i++) scanOrder[i] = coords[i][1] * width + coords[i][2];
  return scanOrder;
}

function pushEmbeddedFlatUv(out: number[], atlas: PatternAtlas, mesh: GarmentMeshDescriptor) {
  const { flatUv, vertices, panels } = atlas;
  if (vertices <= 0 || vertices > 0xffffffff) {
    throw new Error(`Embedded flat_uv vertex count out of range: ${vertices}`);
  }
  if (panels.length > 0xffff || atlas.seamReversed.length > 0xffff) {
    throw new Error("Embedded panel or seam count exceeds u16 limit");
  }
  let uMin = Infinity, uMax = -Infinity, vMin = Infinity, vMax = -Infinity;
  for (let v = 0; v < vertices; v++) {
    const u = flatUv[v * 2], w = flatUv[v * 2 + 1];
    if (!Number.isFinite(u) || !Number.isFinite(w)) {
      throw new Error("Non-finite flat_uv coordinate");
    }
    if (u < uMin) uMin = u;
    if (u > uMax) uMax = u;
    if (w < vMin) vMin = w;
    if (w > vMax) vMax = w;
  }
  let u0 = Math.fround(uMin), v0 = Math.fround(vMin);
  let u1 = Math.fround(Math.max(uMax, uMin + 1e-5));
  let v1 = Math.fround(Math.max(vMax, vMin + 1e-5));
  if (!Number.isFinite(u0) || !Number.isFinite(v0) || !Number.isFinite(u1) || !Number.isFinite(v1)) {
    throw new Error("flat_uv coordinates exceed f32 range");
  }
  if (u0 > uMin) u0 = nextDownF32(u0);
  if (v0 > vMin) v0 = nextDownF32(v0);
  if (u1 < uMax) u1 = nextUpF32(u1);
  if (v1 < vMax) v1 = nextUpF32(v1);
  if (u1 <= u0) u1 = nextUpF32(u0);
  if (v1 <= v0) v1 = nextUpF32(v0);
  if (!Number.isFinite(u0) || !Number.isFinite(v0) || !Number.isFinite(u1) || !Number.isFinite(v1)) {
    throw new Error("flat_uv coordinates exceed f32 range");
  }
  const spanU = u1 - u0, spanV = v1 - v0;

  const sortedNames = Object.keys(mesh.panels).sort(compareUtf8);
  const seams = seamsInWireOrder(mesh);
  const seamCount = atlas.seamReversed.length;
  if (vertices !== mesh.vertices || panels.length !== sortedNames.length || seamCount !== seams.length) {
    throw new Error("Atlas vertex, panel or seam count does not match mesh");
  }
  // A standalone decoder reconstructs the mask order from the supplied cut.
  let pair = 0;
  for (const [si, { side_a, side_b }] of seams.entries()) {
    const len = Math.min(side_a.length, side_b.length);
    for (let k = 0; k < len; k++) {
      const b = side_b[atlas.seamReversed[si] ? len - 1 - k : k];
      if (atlas.seamPairs[pair] !== side_a[k] || atlas.seamPairs[pair + 1] !== b) {
        throw new Error("Atlas seam pairs do not match mesh");
      }
      pair += 2;
    }
  }
  if (pair !== atlas.seamPairs.length) throw new Error("Atlas seam pair count does not match mesh");
  const orientBytes = Math.ceil(seamCount / 8);
  const hdr = new Uint8Array(20 + vertices * 4 + 2 + panels.length * 10 + 2 + orientBytes);
  const view = new DataView(hdr.buffer);
  view.setUint32(0, vertices, true);
  view.setFloat32(4, u0, true);
  view.setFloat32(8, v0, true);
  view.setFloat32(12, u1, true);
  view.setFloat32(16, v1, true);
  for (let v = 0; v < vertices; v++) {
    const qu = Math.round(Math.max(0, Math.min(1, (flatUv[v * 2] - u0) / spanU)) * 65535);
    const qv = Math.round(Math.max(0, Math.min(1, (flatUv[v * 2 + 1] - v0) / spanV)) * 65535);
    view.setUint16(20 + v * 4, qu, true);
    view.setUint16(20 + v * 4 + 2, qv, true);
  }
  let off = 20 + vertices * 4;
  view.setUint16(off, panels.length, true);
  off += 2;
  for (const p of panels) {
    const nameIdx = sortedNames.indexOf(p.name);
    if (nameIdx < 0 || mesh.panels[p.name][0] !== p.lo || mesh.panels[p.name][1] !== p.hi) {
      throw new Error(`Atlas panel '${p.name}' does not match mesh`);
    }
    view.setUint16(off, nameIdx, true);
    view.setUint16(off + 2, p.x0, true);
    view.setUint16(off + 4, p.y0, true);
    view.setUint16(off + 6, p.w, true);
    view.setUint16(off + 8, p.h, true);
    off += 10;
  }
  view.setUint16(off, seamCount, true);
  off += 2;
  for (let si = 0; si < seamCount; si++) {
    if (atlas.seamReversed[si]) hdr[off + (si >> 3)] |= 1 << (si & 7);
  }
  for (let i = 0; i < hdr.length; i++) out.push(hdr[i]);
}

function readEmbeddedFlatUv(
  bytes: Uint8Array,
  cur: { pos: number },
): { flatUv: Float32Array; tiles: [number, number, number, number, number][]; seamReversed: Uint8Array } {
  if (cur.pos + 20 > bytes.length) throw new Error("Truncated embedded flat_uv header");
  const view = new DataView(bytes.buffer, bytes.byteOffset + cur.pos, bytes.byteLength - cur.pos);
  const n = view.getUint32(0, true);
  const u0 = view.getFloat32(4, true);
  const v0 = view.getFloat32(8, true);
  const u1 = view.getFloat32(12, true);
  const v1 = view.getFloat32(16, true);
  cur.pos += 20;
  if (!Number.isFinite(u0) || !Number.isFinite(v0) || !Number.isFinite(u1) || !Number.isFinite(v1) || u1 < u0 || v1 < v0) {
    throw new Error("Invalid embedded flat_uv bounds");
  }
  if (cur.pos + n * 4 + 2 > bytes.length) throw new Error("Truncated embedded flat_uv payload");
  const uv = new Float32Array(n * 2);
  const dView = new DataView(bytes.buffer, bytes.byteOffset + cur.pos, n * 4 + 2);
  const spanU = u1 - u0, spanV = v1 - v0;
  for (let i = 0; i < n; i++) {
    uv[i * 2] = u0 + (dView.getUint16(i * 4, true) / 65535) * spanU;
    uv[i * 2 + 1] = v0 + (dView.getUint16(i * 4 + 2, true) / 65535) * spanV;
  }
  const panelCount = dView.getUint16(n * 4, true);
  cur.pos += n * 4 + 2;
  if (cur.pos + panelCount * 10 + 2 > bytes.length) throw new Error("Truncated embedded panel tiles");
  const tView = new DataView(bytes.buffer, bytes.byteOffset + cur.pos, panelCount * 10 + 2);
  const tiles: [number, number, number, number, number][] = [];
  for (let i = 0; i < panelCount; i++) {
    tiles.push([
      tView.getUint16(i * 10, true),
      tView.getUint16(i * 10 + 2, true),
      tView.getUint16(i * 10 + 4, true),
      tView.getUint16(i * 10 + 6, true),
      tView.getUint16(i * 10 + 8, true),
    ]);
  }
  const seamCount = tView.getUint16(panelCount * 10, true);
  cur.pos += panelCount * 10 + 2;
  const orientBytes = Math.ceil(seamCount / 8);
  if (cur.pos + orientBytes > bytes.length) throw new Error("Truncated embedded seam orientation bitmask");
  const seamReversed = new Uint8Array(seamCount);
  for (let si = 0; si < seamCount; si++) {
    seamReversed[si] = (bytes[cur.pos + (si >> 3)] >> (si & 7)) & 1;
  }
  cur.pos += orientBytes;
  return { flatUv: uv, tiles, seamReversed };
}

function buildPatternAtlasWithExplicitTiles(
  mesh: GarmentMeshDescriptor,
  flatUv: Float32Array,
  width: number,
  height: number,
  tiles: [number, number, number, number, number][],
  seamReversed: Uint8Array,
): PatternAtlas {
  const n = mesh.vertices;
  if (width < 8 || height < 8 || width > MAX_ATLAS_DIM || height > MAX_ATLAS_DIM) {
    throw new Error(`Atlas dimensions ${width}×${height} out of supported range [8..${MAX_ATLAS_DIM}]`);
  }
  if (n === 0 || flatUv.length !== n * 2) throw new Error("Embedded flat_uv length does not match mesh.vertices");
  const sortedNames = Object.keys(mesh.panels).sort(compareUtf8);
  if (tiles.length !== sortedNames.length) throw new Error("Embedded panel count does not match mesh.panels");
  const panels: PanelRect[] = [];
  for (const [nameIdx, x0, y0, w, h] of tiles) {
    const name = sortedNames[nameIdx];
    if (name === undefined) throw new Error("Embedded panel index out of range");
    const [lo, hi] = panelRange(mesh, name);
    if (w < 2 || h < 2 || x0 + w > width || y0 + h > height) {
      throw new Error("Embedded panel tile out of atlas bounds");
    }
    let uMin = Infinity, uMax = -Infinity, vMin = Infinity, vMax = -Infinity;
    for (let v = lo; v < hi; v++) {
      const u = flatUv[v * 2], vv = flatUv[v * 2 + 1];
      if (u < uMin) uMin = u;
      if (u > uMax) uMax = u;
      if (vv < vMin) vMin = vv;
      if (vv > vMax) vMax = vv;
    }
    const du = Math.max(uMax - uMin, 1e-5);
    const dv = Math.max(vMax - vMin, 1e-5);
    panels.push({ name, lo, hi, x0, y0, w, h, uMin, vMin, scaleX: (w - 1) / du, scaleY: (h - 1) / dv });
  }
  return rasterizePanels(mesh, flatUv, width, height, panels, { flags: seamReversed });
}

/** Encode a cloth sequence into a real, decodable `.ftxgv` v2 Per-Panel 2D-DCT + Temporal-DPCM bitstream. */
export function encodeSequenceStream(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frames: ArrayLike<number>[],
  options: EncodeOptions,
): EncodedSequenceStream {
  const { width, height, vertices, panels } = atlas;
  if (frames.length === 0) throw new Error("encodeSequenceStream requires at least one frame");
  const { cutoffSq, qStep } = checkedDctOptions(options);
  const bbox = computeSequenceBBox(frames, vertices);
  const embedFlatUv = options.embedFlatUv ?? false;
  const panelScans = panels.map(p => buildZigzagOrder(p.w, p.h));

  const header = new Uint8Array(48);
  const view = new DataView(header.buffer);
  header[0] = 0x46; header[1] = 0x54; header[2] = 0x47; header[3] = 0x56;
  view.setUint16(4, 2, true);
  view.setUint16(6, width, true);
  view.setUint16(8, height, true);
  header[10] = options.bits;
  header[11] =
    (options.harmonicGutter ? FLAG_HARMONIC_GUTTER : 0) |
    (options.weldSeams ? FLAG_WELD_SEAMS : 0) |
    (options.simulate420 ? FLAG_SIMULATE_420 : 0) |
    (embedFlatUv ? FLAG_EMBED_FLAT_UV : 0);
  view.setUint32(12, frames.length, true);
  view.setFloat32(16, bbox.min[0], true);
  view.setFloat32(20, bbox.min[1], true);
  view.setFloat32(24, bbox.min[2], true);
  view.setFloat32(28, bbox.max[0], true);
  view.setFloat32(32, bbox.max[1], true);
  view.setFloat32(36, bbox.max[2], true);
  view.setFloat64(40, qStep, true);

  const stream: number[] = Array.from(header);
  if (embedFlatUv) pushEmbeddedFlatUv(stream, atlas, mesh);

  const pairCount = atlas.seamPairs.length >> 1;
  const maskBytes = options.weldSeams ? Math.ceil(pairCount / 8) : 0;
  const prevSeamMask = new Uint8Array(maskBytes);

  const prevQ: [Float64Array, Float64Array, Float64Array][] = panels.map(p => [
    new Float64Array(p.w * p.h),
    new Float64Array(p.w * p.h),
    new Float64Array(p.w * p.h),
  ]);
  let totalCoeffsAll = 0;
  let zeroDeltasAll = 0;

  for (let fi = 0; fi < frames.length; fi++) {
    if (options.weldSeams && maskBytes > 0) {
      const ref = frames[fi];
      const curMask = new Uint8Array(maskBytes);
      for (let k = 0; k < pairCount; k++) {
        const a = atlas.seamPairs[k * 2] * 3, b = atlas.seamPairs[k * 2 + 1] * 3;
        const dx = ref[a] - ref[b], dy = ref[a + 1] - ref[b + 1], dz = ref[a + 2] - ref[b + 2];
        if (dx * dx + dy * dy + dz * dz <= 1e-6) curMask[k >> 3] |= 1 << (k & 7);
      }
      for (let m = 0; m < maskBytes; m++) {
        stream.push(curMask[m] ^ prevSeamMask[m]);
        prevSeamMask[m] = curMask[m];
      }
    }
    const [chX, chY, chZ] = rasterizeFrame(atlas, mesh, frames[fi], bbox, options.harmonicGutter);
    const channels = [chX, chY, chZ];
    for (let pi = 0; pi < panels.length; pi++) {
      const p = panels[pi];
      const blockLen = p.w * p.h;
      const scanOrder = panelScans[pi];
      for (let c = 0; c < 3; c++) {
        const block = extractPanelBlock(channels[c], width, p);
        const dct = dct2d(block, p.w, p.h);
        const curQ = new Float64Array(blockLen);
        let zeroRun = 0;
        for (let s = 0; s < blockLen; s++) {
          const idx = scanOrder[s];
          const ku = idx % p.w;
          const kv = (idx - ku) / p.w;
          const nu = ku / Math.max(1, p.w - 1);
          const nv = kv / Math.max(1, p.h - 1);
          let q = 0;
          if (!(ku + kv > 0 && nu * nu + nv * nv > cutoffSq)) {
            q = roundHalfAway(dct[idx] / qStep);
            if (!Number.isSafeInteger(q) || Math.abs(q) > MAX_SAFE_DCT_INT) {
              throw new Error(`Quantized DCT coefficient overflows exact integer range for qStep ${qStep}`);
            }
          }
          curQ[idx] = q;
          const delta = fi === 0 ? q : q - prevQ[pi][c][idx];
          if (!Number.isSafeInteger(delta) || Math.abs(delta) > MAX_SAFE_DCT_INT) {
            throw new Error("Temporal DCT delta overflow");
          }
          totalCoeffsAll++;
          if (delta === 0) {
            zeroDeltasAll++;
            zeroRun++;
          } else {
            if (zeroRun > 0) {
              stream.push(0);
              pushSignedVarint(stream, zeroRun);
              zeroRun = 0;
            }
            pushSignedVarint(stream, delta);
          }
        }
        stream.push(0, 0);
        prevQ[pi][c] = curQ;
      }
    }
  }

  return {
    bytes: new Uint8Array(stream),
    bbox,
    qStep,
    bits: options.bits,
    frames: frames.length,
    width,
    height,
    embedFlatUv,
    zeroDeltaFraction: zeroDeltasAll / Math.max(1, totalCoeffsAll),
  };
}

function decodeSequenceInternal(atlas: PatternAtlas, bytes: Uint8Array, startPos?: number, prefix?: number): Float32Array[] {
  if (bytes.length < 48 || bytes[0] !== 0x46 || bytes[1] !== 0x54 || bytes[2] !== 0x47 || bytes[3] !== 0x56) {
    throw new Error("Invalid FTGV Geometry Video stream header");
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const ver = view.getUint16(4, true);
  if (ver !== 2) throw new Error(`Unsupported FTGV version ${ver}`);
  const width = view.getUint16(6, true);
  const height = view.getUint16(8, true);
  if (width !== atlas.width || height !== atlas.height) {
    throw new Error(`Stream dimensions ${width}×${height} do not match atlas ${atlas.width}×${atlas.height}`);
  }
  const bits = bytes[10];
  if (bits !== 8 && bits !== 10 && bits !== 12 && bits !== 16) {
    throw new Error(`Unsupported FTGV bit depth ${bits}`);
  }
  const flags = bytes[11];
  if ((flags & ~KNOWN_FLAGS_MASK) !== 0) {
    throw new Error(`Unsupported FTGV header flags 0x${flags.toString(16)}`);
  }
  const weldSeams = (flags & FLAG_WELD_SEAMS) !== 0;
  const simulate420 = (flags & FLAG_SIMULATE_420) !== 0;
  const hasFlatUv = (flags & FLAG_EMBED_FLAT_UV) !== 0;
  const frameCount = view.getUint32(12, true);
  if (prefix !== undefined && (!Number.isInteger(prefix) || prefix < 1 || prefix > frameCount)) {
    throw new Error("Invalid FTGV frame prefix");
  }
  const bbox: BBox3 = {
    min: [view.getFloat32(16, true), view.getFloat32(20, true), view.getFloat32(24, true)],
    max: [view.getFloat32(28, true), view.getFloat32(32, true), view.getFloat32(36, true)],
  };
  for (let c = 0; c < 3; c++) {
    if (!Number.isFinite(bbox.min[c]) || !Number.isFinite(bbox.max[c]) || bbox.max[c] < bbox.min[c]) {
      throw new Error("Invalid bounding box in FTGV header");
    }
  }
  const qStep = view.getFloat64(40, true);
  if (!Number.isFinite(qStep) || qStep <= 0) {
    throw new Error("Non-positive qStep in FTGV header");
  }
  const levels = (1 << bits) - 1;
  const invLevels = 1 / levels;
  const total = width * height;
  const { panels } = atlas;
  const panelScans = panels.map(p => buildZigzagOrder(p.w, p.h));
  const cur = { pos: startPos ?? 48 };
  if (startPos === undefined && hasFlatUv) {
    readEmbeddedFlatUv(bytes, cur);
  }

  const pairCount = atlas.seamPairs.length >> 1;
  const maskBytes = weldSeams ? Math.ceil(pairCount / 8) : 0;
  const seamMask = new Uint8Array(maskBytes);

  const prevQ: [Float64Array, Float64Array, Float64Array][] = panels.map(p => [
    new Float64Array(p.w * p.h),
    new Float64Array(p.w * p.h),
    new Float64Array(p.w * p.h),
  ]);

  const outFrames: Float32Array[] = [];
  for (let fi = 0; fi < (prefix ?? frameCount); fi++) {
    if (weldSeams && maskBytes > 0) {
      if (cur.pos + maskBytes > bytes.length) throw new Error("Truncated FTGV seam mask");
      for (let m = 0; m < maskBytes; m++) seamMask[m] ^= bytes[cur.pos++];
    }
    const recChannels = [new Float32Array(total), new Float32Array(total), new Float32Array(total)];
    for (let pi = 0; pi < panels.length; pi++) {
      const p = panels[pi];
      const blockLen = p.w * p.h;
      const scanOrder = panelScans[pi];
      for (let c = 0; c < 3; c++) {
        // The scan visits each coefficient at most once, so its old value is
        // still available when adding the temporal delta. Runs remain untouched.
        const curQ = prevQ[pi][c];
        let s = 0;
        let ended = false;
        while (cur.pos < bytes.length) {
          if (bytes[cur.pos] === 0) {
            cur.pos++;
            const run = readSignedVarint(bytes, cur);
            if (run === 0) { ended = true; break; }
            if (run < 0 || s + run > blockLen) throw new Error("Corrupt FTGV DCT zero-run");
            s += run;
          } else {
            if (s >= blockLen) throw new Error("Corrupt FTGV DCT coefficient overflow");
            const delta = readSignedVarint(bytes, cur);
            const idx = scanOrder[s];
            const next = curQ[idx] + delta;
            if (!Number.isSafeInteger(next) || Math.abs(next) > MAX_SAFE_DCT_INT) {
              throw new Error("DCT coefficient accumulator overflow in FTGV stream");
            }
            curQ[idx] = next;
            s++;
          }
        }
        if (!ended) throw new Error("Unexpected EOF in FTGV DCT channel");
        const deq = new Float64Array(blockLen);
        for (let i = 0; i < blockLen; i++) {
          const v = curQ[i] * qStep;
          if (!Number.isFinite(v)) {
            throw new Error("Non-finite dequantized DCT coefficient in FTGV stream");
          }
          deq[i] = v;
        }
        const rec = idct2d(deq, p.w, p.h);
        for (let i = 0; i < blockLen; i++) {
          if (!Number.isFinite(rec[i])) {
            throw new Error("Non-finite reconstructed texel in FTGV stream");
          }
          rec[i] = Math.round(Math.max(0, Math.min(1, rec[i])) * levels) * invLevels;
        }
        writePanelBlock(recChannels[c], width, p, rec);
      }
    }
    if (simulate420) applyYuv420Blur(recChannels[0], recChannels[1], recChannels[2], width, height);
    const pos = sampleAtlasToVertices(atlas, recChannels[0], recChannels[1], recChannels[2], bbox);
    if (weldSeams && maskBytes > 0) {
      applySeamWeldFromMask(pos, atlas.seamPairs, atlas.vertices, seamMask);
    }
    outFrames.push(pos);
  }
  return outFrames;
}

/** Decode a self-contained `.ftxgv` raw bitstream using a prebuilt `PatternAtlas`. */
export function decodeSequenceStream(atlas: PatternAtlas, bytes: Uint8Array): Float32Array[] {
  return decodeSequenceInternal(atlas, bytes);
}

/**
 * Decode a standalone `.ftxgv` raw bitstream with `FLAG_EMBED_FLAT_UV` set from `mesh` topology
 * alone (zero frame-0 `.bin` needed!), returning both the reconstructed `PatternAtlas` and packed frames.
 * A prefix decodes and validates only those frames, for players with a separate lossless tail.
 */
export function decodeStandaloneStream(
  mesh: GarmentMeshDescriptor,
  rawBytes: Uint8Array,
  prefix?: number,
): { atlas: PatternAtlas; frames: Float32Array[]; packed: Float32Array } {
  if (rawBytes.length < 48 || rawBytes[0] !== 0x46 || rawBytes[1] !== 0x54 || rawBytes[2] !== 0x47 || rawBytes[3] !== 0x56) {
    throw new Error("Invalid FTGV Geometry Video stream header");
  }
  const view = new DataView(rawBytes.buffer, rawBytes.byteOffset, rawBytes.byteLength);
  const ver = view.getUint16(4, true);
  if (ver !== 2) throw new Error(`Unsupported FTGV version ${ver}`);
  const width = view.getUint16(6, true);
  const height = view.getUint16(8, true);
  if (width < 8 || height < 8 || width > MAX_ATLAS_DIM || height > MAX_ATLAS_DIM) {
    throw new Error(`Atlas dimensions ${width}×${height} out of supported range [8..${MAX_ATLAS_DIM}]`);
  }
  const flags = rawBytes[11];
  if ((flags & ~KNOWN_FLAGS_MASK) !== 0) {
    throw new Error(`Unsupported FTGV header flags 0x${flags.toString(16)}`);
  }
  if ((flags & FLAG_EMBED_FLAT_UV) === 0) {
    throw new Error("Stream does not embed flat_uv; supply a PatternAtlas to decodeSequenceStream");
  }
  const cur = { pos: 48 };
  const { flatUv, tiles, seamReversed } = readEmbeddedFlatUv(rawBytes, cur);
  const atlas = buildPatternAtlasWithExplicitTiles(mesh, flatUv, width, height, tiles, seamReversed);
  const frames = decodeSequenceInternal(atlas, rawBytes, cur.pos, prefix);
  const stride = mesh.vertices * 3;
  const packed = new Float32Array(frames.length * stride);
  for (let fi = 0; fi < frames.length; fi++) packed.set(frames[fi], fi * stride);
  return { atlas, frames, packed };
}

/**
 * Compress and round-trip decode an entire multi-frame cloth simulation sequence using
 * Pattern-Aligned Per-Panel 2D-DCT + Temporal DPCM + zero-run RLE.
 */
export function benchmarkSequenceCompression(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frames: ArrayLike<number>[],
  options: EncodeOptions,
  deflateFn?: (bytes: Uint8Array) => Uint8Array,
): SequenceCompressionReport {
  const { width, height, vertices } = atlas;
  const encoded = encodeSequenceStream(atlas, mesh, frames, options);
  const decodedFrames = decodeSequenceStream(atlas, encoded.bytes);

  let sumRms = 0, worstRms = 0, worstP95 = 0, worstMax = 0, worstSeam = 0;
  const perFrameRmsMm: number[] = [];
  const perFrameMaxMm: number[] = [];
  const perFrameSeamCrackMm: number[] = [];

  for (let fi = 0; fi < frames.length; fi++) {
    const frame = frames[fi];
    const pos = decodedFrames[fi];
    const { maxCrackMm } = applySeamWeldAndMeasure(pos, frame, atlas.seamPairs, vertices, false);

    const errs = new Float32Array(vertices);
    let sq = 0, mx = 0;
    for (let v = 0; v < vertices; v++) {
      const e = Math.hypot(pos[v * 3] - frame[v * 3], pos[v * 3 + 1] - frame[v * 3 + 1], pos[v * 3 + 2] - frame[v * 3 + 2]) * 1000;
      errs[v] = e;
      sq += e * e;
      if (e > mx) mx = e;
    }
    errs.sort();
    const rms = Math.sqrt(sq / Math.max(1, vertices));
    const p95 = errs[Math.min(vertices - 1, Math.floor(vertices * 0.95))];
    perFrameRmsMm.push(rms);
    perFrameMaxMm.push(mx);
    perFrameSeamCrackMm.push(maxCrackMm);
    sumRms += rms;
    if (rms > worstRms) worstRms = rms;
    if (p95 > worstP95) worstP95 = p95;
    if (mx > worstMax) worstMax = mx;
    if (maxCrackMm > worstSeam) worstSeam = maxCrackMm;
  }

  const compressedBytes = deflateFn ? deflateFn(encoded.bytes).length : encoded.bytes.length;
  const rawFloat32Bytes = frames.length * vertices * 3 * 4;

  return {
    frames: frames.length,
    vertices,
    atlasWidth: width,
    atlasHeight: height,
    rawFloat32Bytes,
    dpcmStreamBytes: encoded.bytes.length,
    compressedBytes,
    compressionRatioVsRaw: rawFloat32Bytes / Math.max(1, compressedBytes),
    zeroDeltaFraction: encoded.zeroDeltaFraction,
    meanRmsMm: sumRms / Math.max(1, frames.length),
    worstRmsMm: worstRms,
    worstP95Mm: worstP95,
    worstMaxMm: worstMax,
    worstSeamCrackMm: worstSeam,
    perFrameRmsMm,
    perFrameMaxMm,
    perFrameSeamCrackMm,
  };
}
