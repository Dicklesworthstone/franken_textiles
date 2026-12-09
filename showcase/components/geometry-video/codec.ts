/**
 * Pattern-Atlas Per-Panel 2D-DCT + Temporal DPCM Geometry Video codec for FrankenTextiles cloth replays.
 *
 * Scope & honesty boundary (Four Claims):
 * - Display & web-replay transport only. Decoded positions are NEVER authoritative for flat-pattern
 *   measurements, contact admission, or collision checks (those stay on exact FP64 solver outputs).
 * - Exploits flat 2D sewing-pattern panel coordinates (frame 0 cutting-board layout) + canonical
 *   welded seam pairs so multi-panel garment meshes pack into one compact W × H Geometry Video atlas
 *   with Pattern-Aligned Per-Panel 2D-DCT blocks (eliminating inter-panel step cliffs), panel-private
 *   1-ring tangent-plane + harmonic silhouette fill, and mathematically zero hairline seam cracks.
 */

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
  /** Fraction of atlas texels covered by active garment panels. */
  fillFraction: number;
}

export interface BBox3 {
  min: [number, number, number];
  max: [number, number, number];
}

export interface EncodeOptions {
  /** Fraction of 2D-DCT spatial frequencies kept in [0.04, 1.0] (normalized radial cutoff). */
  freqCutoff: number;
  /** Quantization bit depth: 8, 10, 12, or 16 bits per channel. */
  bits: 8 | 10 | 12 | 16;
  /** If true, run panel-private 1-ring affine + harmonic silhouette fill before per-panel 2D-DCT. */
  harmonicGutter: boolean;
  /** If true, simulate naive YUV 4:2:0 2×2 chroma subsampling on (X, Y, Z) to demonstrate Trap #2. */
  simulate420: boolean;
  /** If true, project sewn seam components to one canonical coordinate (0.0000 mm seam crack). */
  weldSeams: boolean;
  /** Optional quantization step in DCT domain (0 = pure frequency cutoff in single-frame preview). */
  dctQuantStep?: number;
}

export interface DecodedFrameResult {
  /** Decoded 3D positions (x, y, z per vertex, metres). */
  positions: Float32Array;
  /** Encoded/decoded W × H × 3 normalized [0, 1] atlas image for RGB or 3W×H luma display. */
  atlasRgb: Float32Array;
  /** Assembled per-panel log-magnitude 2D-DCT spectrum [0, 1] of length W × H. */
  spectrumLog: Float32Array;
  /** Per-vertex Euclidean error in millimetres against reference frame. */
  vertexErrorMm: Float32Array;
  rmsMm: number;
  p95Mm: number;
  maxMm: number;
  /** Max gap across active sewn seams (mm). Strictly 0 when `weldSeams` is true. */
  maxSeamCrackMm: number;
  /** Active sewn seam pair count in this frame. */
  activeSeamPairs: number;
  /** Fraction of per-panel 2D-DCT coefficients equal to exact zero after cutoff & quantization. */
  zeroCoeffFraction: number;
  nonzeroCoeffs: number;
  totalCoeffs: number;
}

export interface EncodedSequenceStream {
  /** Self-contained `.ftxgv` raw DPCM bitstream (48-byte header + per-panel temporal-DPCM DCT channels). */
  bytes: Uint8Array;
  bbox: BBox3;
  qStep: number;
  bits: 8 | 10 | 12 | 16;
  frames: number;
  width: number;
  height: number;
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

/** Orthonormal separable 2D DCT-II: src (H × W) -> dst (H × W). */
export function dct2d(src: Float32Array | Float64Array, w: number, h: number, dst?: Float64Array): Float64Array {
  const out = dst && dst.length === w * h ? dst : new Float64Array(w * h);
  const tmp = new Float64Array(w * h);
  const tw = getDctTable(w).cos;
  const th = getDctTable(h).cos;

  for (let y = 0; y < h; y++) {
    const sRow = y * w;
    for (let ku = 0; ku < w; ku++) {
      const cRow = ku * w;
      let sum = 0;
      for (let x = 0; x < w; x++) sum += src[sRow + x] * tw[cRow + x];
      tmp[sRow + ku] = sum;
    }
  }
  for (let ku = 0; ku < w; ku++) {
    for (let kv = 0; kv < h; kv++) {
      const cRow = kv * h;
      let sum = 0;
      for (let y = 0; y < h; y++) sum += tmp[y * w + ku] * th[cRow + y];
      out[kv * w + ku] = sum;
    }
  }
  return out;
}

/** Exact orthonormal separable 2D IDCT-II (transpose of DCT-II): coeff (H × W) -> dst (H × W). */
export function idct2d(coeff: Float64Array, w: number, h: number, dst?: Float32Array): Float32Array {
  const out = dst && dst.length === w * h ? dst : new Float32Array(w * h);
  const tmp = new Float64Array(w * h);
  const tw = getDctTable(w).cos;
  const th = getDctTable(h).cos;

  for (let ku = 0; ku < w; ku++) {
    for (let y = 0; y < h; y++) {
      let sum = 0;
      for (let kv = 0; kv < h; kv++) sum += coeff[kv * w + ku] * th[kv * h + y];
      tmp[y * w + ku] = sum;
    }
  }
  for (let y = 0; y < h; y++) {
    const row = y * w;
    for (let x = 0; x < w; x++) {
      let sum = 0;
      for (let ku = 0; ku < w; ku++) sum += tmp[row + ku] * tw[ku * w + x];
      out[row + x] = sum;
    }
  }
  return out;
}

/** Compute tight 3D axis-aligned bounding box across one or more frames (padded by 1e-4 m). */
export function computeSequenceBBox(frames: ArrayLike<number>[], vertices: number): BBox3 {
  let minX = Infinity, minY = Infinity, minZ = Infinity;
  let maxX = -Infinity, maxY = -Infinity, maxZ = -Infinity;
  for (const frame of frames) {
    for (let i = 0; i < vertices * 3; i += 3) {
      const x = frame[i], y = frame[i + 1], z = frame[i + 2];
      if (x < minX) minX = x;
      if (x > maxX) maxX = x;
      if (y < minY) minY = y;
      if (y > maxY) maxY = y;
      if (z < minZ) minZ = z;
      if (z > maxZ) maxZ = z;
    }
  }
  const pad = 1e-4;
  return {
    min: [minX - pad, minY - pad, minZ - pad],
    max: [Math.max(maxX + pad, minX + 2 * pad), Math.max(maxY + pad, minY + 2 * pad), Math.max(maxZ + pad, minZ + 2 * pad)],
  };
}

/**
 * Shelf-pack every flat sewing panel from `flatFrame` (frame 0 cutting-board layout: x = u, z = v)
 * into disjoint panel tiles inside a `width × height` Geometry Video atlas.
 *
 * Key invariants:
 * 1. Every vertex in panel `p` maps strictly inside texel centers `[x0 + 0.5 .. x0 + pw - 0.5] ×
 *    [y0 + 0.5 .. y0 + ph - 0.5]`, so bilinear sampling NEVER crosses into another panel tile.
 * 2. Narrow strips (waistbands, cuffs) get at least `minDim = 4` texels across their narrow axis
 *    so they never collapse into 1–2 texel slivers.
 * 3. Every off-panel silhouette texel inside a panel tile is seeded strictly from within that same
 *    panel tile (zero cross-panel bleed).
 */
export function buildPatternAtlas(
  mesh: GarmentMeshDescriptor,
  flatFrame: ArrayLike<number>,
  width = 64,
  height = 64,
  sewnFrame?: ArrayLike<number>,
): PatternAtlas {
  const n = mesh.vertices;
  const gap = 1;
  const minDim = 4;

  interface RawPanel { name: string; lo: number; hi: number; uMin: number; uMax: number; vMin: number; vMax: number; du: number; dv: number }
  const rawPanels: RawPanel[] = [];
  for (const [name, [lo, hi]] of Object.entries(mesh.panels)) {
    let uMin = Infinity, uMax = -Infinity, vMin = Infinity, vMax = -Infinity;
    for (let v = lo; v < hi; v++) {
      const u = flatFrame[v * 3];
      const w = flatFrame[v * 3 + 2];
      if (u < uMin) uMin = u;
      if (u > uMax) uMax = u;
      if (w < vMin) vMin = w;
      if (w > vMax) vMax = w;
    }
    rawPanels.push({ name, lo, hi, uMin, uMax, vMin, vMax, du: Math.max(uMax - uMin, 1e-5), dv: Math.max(vMax - vMin, 1e-5) });
  }
  rawPanels.sort((a, b) => b.dv - a.dv || b.du - a.du || a.name.localeCompare(b.name));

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

  const vertU = new Float32Array(n);
  const vertV = new Float32Array(n);
  const vertPanel = new Int16Array(n).fill(-1);
  const total = width * height;
  const texelPanel = new Int16Array(total).fill(-1);

  for (let pi = 0; pi < panels.length; pi++) {
    const p = panels[pi];
    for (let v = p.lo; v < p.hi; v++) {
      // Strictly inside [x0 + 0.5, x0 + w - 0.5] × [y0 + 0.5, y0 + h - 0.5].
      vertU[v] = p.x0 + 0.5 + (flatFrame[v * 3] - p.uMin) * p.scaleX;
      vertV[v] = p.y0 + 0.5 + (flatFrame[v * 3 + 2] - p.vMin) * p.scaleY;
      vertPanel[v] = pi;
    }
    for (let ly = 0; ly < p.h; ly++) {
      const row = (p.y0 + ly) * width + p.x0;
      for (let lx = 0; lx < p.w; lx++) texelPanel[row + lx] = pi;
    }
  }
  for (let v = 0; v < n; v++) {
    if (vertPanel[v] < 0) throw new Error(`Vertex ${v} is not covered by any panel in mesh.panels`);
  }

  const texelMask = new Uint8Array(total);
  const texelTri = new Int32Array(total).fill(-1);
  const texelBary = new Float32Array(total * 3);

  // Rasterize every triangle strictly within its owning panel tile.
  const tris = mesh.triangles;
  for (let t = 0; t < tris.length; t += 3) {
    const a = tris[t], b = tris[t + 1], c = tris[t + 2];
    const pi = vertPanel[a];
    if (pi < 0 || vertPanel[b] !== pi || vertPanel[c] !== pi) continue;
    const p = panels[pi];
    const ax = vertU[a], ay = vertV[a];
    const bx = vertU[b], by = vertV[b];
    const cx = vertU[c], cy = vertV[c];
    const det = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy);
    if (Math.abs(det) < 1e-10) continue;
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

  // Panel-private BFS seeding + 1-ring tangent-plane affine extrapolation strictly within each panel tile.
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

  // Flatten seam pairs in verified sewn orientation (opposing CCW panel borders match reversed).
  const pairBuf: number[] = [];
  for (const seam of Object.values(mesh.seams)) {
    const len = Math.min(seam.side_a.length, seam.side_b.length);
    let reverse = true;
    if (sewnFrame && len > 0) {
      let fwdSum = 0, revSum = 0;
      for (let k = 0; k < len; k++) {
        const a = seam.side_a[k] * 3;
        const bf = seam.side_b[k] * 3;
        const br = seam.side_b[len - 1 - k] * 3;
        fwdSum += Math.hypot(sewnFrame[a] - sewnFrame[bf], sewnFrame[a + 1] - sewnFrame[bf + 1], sewnFrame[a + 2] - sewnFrame[bf + 2]);
        revSum += Math.hypot(sewnFrame[a] - sewnFrame[br], sewnFrame[a + 1] - sewnFrame[br + 1], sewnFrame[a + 2] - sewnFrame[br + 2]);
      }
      reverse = revSum <= fwdSum;
    }
    for (let k = 0; k < len; k++) {
      pairBuf.push(seam.side_a[k], reverse ? seam.side_b[len - 1 - k] : seam.side_b[k]);
    }
  }

  return {
    width,
    height,
    vertices: n,
    panels,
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
    fillFraction: activeCount / total,
  };
}

/** Rasterize one 3D frame into 3 normalized [0, 1] channels of length W × H (panel-private fill). */
export function rasterizeFrame(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frame: ArrayLike<number>,
  bbox: BBox3,
  harmonicGutter: boolean,
): [Float32Array, Float32Array, Float32Array] {
  const { width, height, panels, texelMask, texelTri, texelBary, gutterSeed, skirtMask, skirtTri, skirtBary } = atlas;
  const total = width * height;
  const chX = new Float32Array(total);
  const chY = new Float32Array(total);
  const chZ = new Float32Array(total);
  const invX = 1 / (bbox.max[0] - bbox.min[0]);
  const invY = 1 / (bbox.max[1] - bbox.min[1]);
  const invZ = 1 / (bbox.max[2] - bbox.min[2]);
  const tris = mesh.triangles;

  for (let i = 0; i < total; i++) {
    if (!texelMask[i]) continue;
    const t = texelTri[i];
    const a = tris[t] * 3, b = tris[t + 1] * 3, c = tris[t + 2] * 3;
    const w0 = texelBary[i * 3], w1 = texelBary[i * 3 + 1], w2 = texelBary[i * 3 + 2];
    const x = w0 * frame[a] + w1 * frame[b] + w2 * frame[c];
    const y = w0 * frame[a + 1] + w1 * frame[b + 1] + w2 * frame[c + 1];
    const z = w0 * frame[a + 2] + w1 * frame[b + 2] + w2 * frame[c + 2];
    chX[i] = Math.max(0, Math.min(1, (x - bbox.min[0]) * invX));
    chY[i] = Math.max(0, Math.min(1, (y - bbox.min[1]) * invY));
    chZ[i] = Math.max(0, Math.min(1, (z - bbox.min[2]) * invZ));
  }

  if (harmonicGutter) {
    // Panel-private silhouette fill: each panel tile fills ONLY its own off-silhouette pixels.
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
            chX[idx] = Math.max(0, Math.min(1, (x - bbox.min[0]) * invX));
            chY[idx] = Math.max(0, Math.min(1, (y - bbox.min[1]) * invY));
            chZ[idx] = Math.max(0, Math.min(1, (z - bbox.min[2]) * invZ));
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
  return [chX, chY, chZ];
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

/**
 * Union-find canonical seam welding using an explicit boolean/bitmask `activeMask` (length = pairCount)
 * OR a `reference` frame (coincident within 1 mm). Every connected component of active seam vertices
 * receives the exact same mean decoded coordinate, making hairline seam cracks mathematically 0.0000 mm.
 */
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
): { maxCrackMm: number; activePairs: number } {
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
    return { maxCrackMm: 0, activePairs };
  }

  return { maxCrackMm: Math.sqrt(maxCrackSq) * 1000, activePairs };
}

/** Extract one panel tile `(p.x0, p.y0, p.w, p.h)` from a full W × H channel buffer. */
function extractPanelBlock(ch: Float32Array, atlasW: number, p: PanelRect): Float32Array {
  const block = new Float32Array(p.w * p.h);
  for (let ly = 0; ly < p.h; ly++) {
    const srcOff = (p.y0 + ly) * atlasW + p.x0;
    const dstOff = ly * p.w;
    for (let lx = 0; lx < p.w; lx++) block[dstOff + lx] = ch[srcOff + lx];
  }
  return block;
}

/** Copy a reconstructed panel tile back into a full W × H channel buffer. */
function writePanelBlock(dst: Float32Array, atlasW: number, p: PanelRect, block: Float32Array) {
  for (let ly = 0; ly < p.h; ly++) {
    const dstOff = (p.y0 + ly) * atlasW + p.x0;
    const srcOff = ly * p.w;
    for (let lx = 0; lx < p.w; lx++) dst[dstOff + lx] = block[srcOff + lx];
  }
}

/**
 * Encode and decode one cloth frame through Pattern-Aligned Per-Panel 2D-DCT, returning decoded
 * vertex positions, live RGB atlas pixels, per-panel DCT spectrum canvas, and exact error metrics.
 */
export function encodeDecodeFrame(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frame: ArrayLike<number>,
  bbox: BBox3,
  options: EncodeOptions,
): DecodedFrameResult {
  const { width, height, vertices, panels } = atlas;
  const total = width * height;
  const [chX, chY, chZ] = rasterizeFrame(atlas, mesh, frame, bbox, options.harmonicGutter);
  const srcChannels = [chX, chY, chZ];
  const decodedChannels = [new Float32Array(total), new Float32Array(total), new Float32Array(total)];
  const levels = (1 << options.bits) - 1;
  const invLevels = 1 / levels;
  const cutoff = Math.max(0.02, Math.min(1, options.freqCutoff));
  const cutoffSq = cutoff >= 0.9999 ? Infinity : 2 * cutoff * cutoff;
  const qStep = options.dctQuantStep ?? 0;

  const spectrumLog = new Float32Array(total);
  let maxLog = 1e-9;
  let nonzeroCoeffs = 0;
  let totalCoeffs = 0;

  for (const p of panels) {
    const blockLen = p.w * p.h;
    totalCoeffs += blockLen * 3;
    for (let c = 0; c < 3; c++) {
      const block = extractPanelBlock(srcChannels[c], width, p);
      for (let i = 0; i < blockLen; i++) {
        block[i] = Math.round(block[i] * levels) * invLevels;
      }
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
            dct[bIdx] = Math.round(dct[bIdx] / qStep) * qStep;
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
  const { maxCrackMm, activePairs } = applySeamWeldAndMeasure(positions, frame, atlas.seamPairs, vertices, options.weldSeams);

  const vertexErrorMm = new Float32Array(vertices);
  let sumSq = 0;
  let maxMm = 0;
  for (let v = 0; v < vertices; v++) {
    const errMm = Math.hypot(
      positions[v * 3] - frame[v * 3],
      positions[v * 3 + 1] - frame[v * 3 + 1],
      positions[v * 3 + 2] - frame[v * 3 + 2],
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

/** Write signed zigzag-varint into byte array (deterministic, zero-dependency entropy packer). */
function pushSignedVarint(out: number[], val: number) {
  let u = val >= 0 ? val * 2 : -val * 2 - 1;
  while (u >= 0x80) {
    out.push((u % 0x80) | 0x80);
    u = Math.floor(u / 0x80);
  }
  out.push(u);
}

/** Read signed zigzag-varint from byte array at cursor `{ pos }`. */
function readSignedVarint(buf: Uint8Array, cur: { pos: number }): number {
  let u = 0;
  let mul = 1;
  while (cur.pos < buf.length) {
    const b = buf[cur.pos++];
    u += (b & 0x7f) * mul;
    if ((b & 0x80) === 0) break;
    mul *= 128;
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

/** Encode a cloth sequence into a real, decodable `.ftxgv` Per-Panel 2D-DCT + Temporal-DPCM bitstream. */
export function encodeSequenceStream(
  atlas: PatternAtlas,
  mesh: GarmentMeshDescriptor,
  frames: ArrayLike<number>[],
  options: EncodeOptions,
): EncodedSequenceStream {
  const { width, height, vertices, panels } = atlas;
  const bbox = computeSequenceBBox(frames, vertices);
  const levels = (1 << options.bits) - 1;
  const cutoff = Math.max(0.02, Math.min(1, options.freqCutoff));
  const cutoffSq = cutoff >= 0.9999 ? Infinity : 2 * cutoff * cutoff;
  const qStep = options.dctQuantStep && options.dctQuantStep > 0 ? options.dctQuantStep : 2.0 / levels;
  const panelScans = panels.map(p => buildZigzagOrder(p.w, p.h));

  // 48-byte little-endian header: magic "FTGV" (4B), ver=2 (2B), width (2B), height (2B),
  // bits (1B), flags (1B), frames (4B), bbox min/max f32×6 (24B), qStep f64 (8B).
  const header = new Uint8Array(48);
  const view = new DataView(header.buffer);
  header[0] = 0x46; header[1] = 0x54; header[2] = 0x47; header[3] = 0x56;
  view.setUint16(4, 2, true);
  view.setUint16(6, width, true);
  view.setUint16(8, height, true);
  header[10] = options.bits;
  header[11] = (options.harmonicGutter ? 1 : 0) | (options.weldSeams ? 2 : 0) | (options.simulate420 ? 4 : 0);
  view.setUint32(12, frames.length, true);
  view.setFloat32(16, bbox.min[0], true);
  view.setFloat32(20, bbox.min[1], true);
  view.setFloat32(24, bbox.min[2], true);
  view.setFloat32(28, bbox.max[0], true);
  view.setFloat32(32, bbox.max[1], true);
  view.setFloat32(36, bbox.max[2], true);
  view.setFloat64(40, qStep, true);

  const stream: number[] = Array.from(header);
  const pairCount = atlas.seamPairs.length >> 1;
  const maskBytes = options.weldSeams ? Math.ceil(pairCount / 8) : 0;
  const prevSeamMask = new Uint8Array(maskBytes);

  const prevQ: [Int32Array, Int32Array, Int32Array][] = panels.map(p => [
    new Int32Array(p.w * p.h),
    new Int32Array(p.w * p.h),
    new Int32Array(p.w * p.h),
  ]);
  let totalCoeffsAll = 0;
  let zeroDeltasAll = 0;

  for (let fi = 0; fi < frames.length; fi++) {
    // Store standalone XOR-delta seam-active bitset so the decoder never needs reference frames.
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
        const curQ = new Int32Array(blockLen);
        let zeroRun = 0;
        for (let s = 0; s < blockLen; s++) {
          const idx = scanOrder[s];
          const ku = idx % p.w;
          const kv = (idx - ku) / p.w;
          const nu = ku / Math.max(1, p.w - 1);
          const nv = kv / Math.max(1, p.h - 1);
          const q = (ku + kv > 0 && nu * nu + nv * nv > cutoffSq) ? 0 : Math.round(dct[idx] / qStep);
          curQ[idx] = q;
          const delta = fi === 0 ? q : q - prevQ[pi][c][idx];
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
    zeroDeltaFraction: zeroDeltasAll / Math.max(1, totalCoeffsAll),
  };
}

/** Decode a self-contained `.ftxgv` bitstream back into per-frame 3D vertex positions (standalone, zero reference frames needed). */
export function decodeSequenceStream(
  atlas: PatternAtlas,
  bytes: Uint8Array,
): Float32Array[] {
  if (bytes.length < 48 || bytes[0] !== 0x46 || bytes[1] !== 0x54 || bytes[2] !== 0x47 || bytes[3] !== 0x56) {
    throw new Error("Invalid FTGV Geometry Video stream header");
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const width = view.getUint16(6, true);
  const height = view.getUint16(8, true);
  if (width !== atlas.width || height !== atlas.height) {
    throw new Error(`Stream dimensions ${width}×${height} do not match atlas ${atlas.width}×${atlas.height}`);
  }
  const bits = bytes[10];
  const flags = bytes[11];
  const weldSeams = (flags & 2) !== 0;
  const simulate420 = (flags & 4) !== 0;
  const frameCount = view.getUint32(12, true);
  const bbox: BBox3 = {
    min: [view.getFloat32(16, true), view.getFloat32(20, true), view.getFloat32(24, true)],
    max: [view.getFloat32(28, true), view.getFloat32(32, true), view.getFloat32(36, true)],
  };
  const qStep = view.getFloat64(40, true);
  const levels = (1 << bits) - 1;
  const invLevels = 1 / levels;
  const total = width * height;
  const { panels } = atlas;
  const panelScans = panels.map(p => buildZigzagOrder(p.w, p.h));
  const cur = { pos: 48 };
  const pairCount = atlas.seamPairs.length >> 1;
  const maskBytes = weldSeams ? Math.ceil(pairCount / 8) : 0;
  const seamMask = new Uint8Array(maskBytes);

  const prevQ: [Int32Array, Int32Array, Int32Array][] = panels.map(p => [
    new Int32Array(p.w * p.h),
    new Int32Array(p.w * p.h),
    new Int32Array(p.w * p.h),
  ]);

  const outFrames: Float32Array[] = [];
  for (let fi = 0; fi < frameCount; fi++) {
    if (weldSeams && maskBytes > 0) {
      for (let m = 0; m < maskBytes; m++) {
        seamMask[m] ^= bytes[cur.pos++] ?? 0;
      }
    }
    const recChannels = [new Float32Array(total), new Float32Array(total), new Float32Array(total)];
    for (let pi = 0; pi < panels.length; pi++) {
      const p = panels[pi];
      const blockLen = p.w * p.h;
      const scanOrder = panelScans[pi];
      for (let c = 0; c < 3; c++) {
        const curQ = fi === 0 ? new Int32Array(blockLen) : new Int32Array(prevQ[pi][c]);
        let s = 0;
        while (cur.pos < bytes.length) {
          if (bytes[cur.pos] === 0) {
            cur.pos++;
            const run = readSignedVarint(bytes, cur);
            if (run === 0) break;
            s += run;
          } else {
            const delta = readSignedVarint(bytes, cur);
            if (s < blockLen) {
              const idx = scanOrder[s];
              curQ[idx] = (fi === 0 ? 0 : prevQ[pi][c][idx]) + delta;
            }
            s++;
          }
        }
        prevQ[pi][c] = curQ;
        const deq = new Float64Array(blockLen);
        for (let i = 0; i < blockLen; i++) deq[i] = curQ[i] * qStep;
        const rec = idct2d(deq, p.w, p.h);
        for (let i = 0; i < blockLen; i++) {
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
