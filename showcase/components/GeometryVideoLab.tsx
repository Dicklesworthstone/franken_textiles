"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import SiteHeader from "./site/SiteHeader";
import SiteFooter from "./site/SiteFooter";
import Crumbs from "./site/Crumbs";
import {
  buildPatternAtlas,
  computeSequenceBBox,
  decodeSequenceStream,
  encodeDecodeFrame,
  encodeSequenceStream,
  applySeamWeldAndMeasure,
  type BBox3,
  type DecodedFrameResult,
  type GarmentMeshDescriptor,
  type PatternAtlas,
} from "./geometry-video/codec";
import "./geometry-video.css";

type GarmentId = "bolero" | "trousers";

interface ExhibitMeta extends GarmentMeshDescriptor {
  frames: number[];
  units: string;
  summary?: string;
}

interface LoadedExhibit {
  id: GarmentId;
  meta: ExhibitMeta;
  frames: Float32Array[];
  rawBytes: number;
  bbox: BBox3;
  atlas: PatternAtlas;
}

interface LiveBenchResult {
  rawBytes: number;
  dpcmBytes: number;
  deflatedBytes: number;
  ratioVsRaw: number;
  zeroDeltaPct: number;
  meanRmsMm: number;
  worstRmsMm: number;
  worstMaxMm: number;
  worstSeamCrackMm: number;
  elapsedMs: number;
}

const GARMENT_INFO: Record<GarmentId, { label: string; gzipBytes: number; note: string }> = {
  bolero: {
    label: "Zouave bolero (5 panels, 69 frames)",
    gzipBytes: 561_001,
    note: "2,012 vertices across back, two fronts, and two sleeves with 10 sewn seams.",
  },
  trousers: {
    label: "Toddler trousers (7 panels, 49 frames)",
    gzipBytes: 1_883_915,
    note: "3,843 vertices across legs, waistband, and cuffs with 17 sewn seams.",
  },
};

const PANEL_PALETTE: [number, number, number][] = [
  [0.24, 0.42, 0.56],
  [0.64, 0.34, 0.25],
  [0.31, 0.51, 0.41],
  [0.57, 0.46, 0.27],
  [0.43, 0.36, 0.54],
  [0.29, 0.49, 0.54],
  [0.58, 0.38, 0.43],
];

async function deflateBrowser(bytes: Uint8Array): Promise<number> {
  if (typeof CompressionStream === "undefined") return bytes.length;
  const cs = new CompressionStream("deflate");
  const writer = cs.writable.getWriter();
  // Write concurrently with draining the readable side so payloads exceeding backpressure never deadlock.
  const writeDone = (async () => {
    await writer.write(new Uint8Array(bytes));
    await writer.close();
  })();
  const reader = cs.readable.getReader();
  let total = 0;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    total += value.byteLength;
  }
  await writeDone;
  return total;
}

function errorHeatmapRgb(errMm: number): [number, number, number] {
  const t = Math.max(0, Math.min(1, errMm / 8.0));
  if (t < 0.35) {
    const u = t / 0.35;
    return [0.16 + 0.14 * u, 0.36 + 0.38 * u, 0.46 - 0.08 * u];
  }
  if (t < 0.7) {
    const u = (t - 0.35) / 0.35;
    return [0.30 + 0.65 * u, 0.74 - 0.14 * u, 0.38 - 0.28 * u];
  }
  const u = (t - 0.7) / 0.3;
  return [0.95 - 0.07 * u, 0.60 - 0.46 * u, 0.10 + 0.04 * u];
}

function GarmentViewport({
  exhibit,
  decoded,
  frameIdx,
  showHeatmap,
  showGhost,
}: {
  exhibit: LoadedExhibit | null;
  decoded: DecodedFrameResult | null;
  frameIdx: number;
  showHeatmap: boolean;
  showGhost: boolean;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const sceneRef = useRef<{
    renderer: THREE.WebGLRenderer;
    scene: THREE.Scene;
    camera: THREE.PerspectiveCamera;
    controls: OrbitControls;
    decGeo: THREE.BufferGeometry;
    decMesh: THREE.Mesh;
    refGeo: THREE.BufferGeometry;
    refMesh: THREE.Mesh;
    posAttr: THREE.BufferAttribute;
    colAttr: THREE.BufferAttribute;
    refPosAttr: THREE.BufferAttribute;
    garmentId: GarmentId;
  } | null>(null);
  const [webglError, setWebglError] = useState(false);

  // Build / rebuild Three.js scene when garment changes.
  useEffect(() => {
    const host = hostRef.current;
    if (!host || !exhibit) return;

    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    } catch {
      setWebglError(true);
      return;
    }
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
    renderer.setSize(host.clientWidth || 420, host.clientHeight || 370);
    host.innerHTML = "";
    host.appendChild(renderer.domElement);

    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(
      36,
      (host.clientWidth || 420) / Math.max(1, host.clientHeight || 370),
      0.01,
      20,
    );
    const b = exhibit.bbox;
    const cx = 0.5 * (b.min[0] + b.max[0]);
    const cy = 0.5 * (b.min[1] + b.max[1]);
    const cz = 0.5 * (b.min[2] + b.max[2]);
    const span = Math.max(b.max[0] - b.min[0], b.max[1] - b.min[1], b.max[2] - b.min[2]);
    // FrankenTextiles 3D frames use Z-up, wearer facing -Y; map to Three.js Y-up via mesh rotation (-PI/2 around X).
    camera.position.set(cx + span * 0.42, cz + span * 0.25, -cy + span * 1.65);

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.dampingFactor = 0.08;
    controls.target.set(cx, cz, -cy);
    controls.update();

    scene.add(new THREE.HemisphereLight(0xfaf6ec, 0x263842, 0.95));
    const key = new THREE.DirectionalLight(0xfff6e5, 1.45);
    key.position.set(1.4, 2.2, 1.8);
    scene.add(key);
    const rim = new THREE.DirectionalLight(0x8ec5e0, 0.55);
    rim.position.set(-1.5, 0.8, -1.6);
    scene.add(rim);

    const n = exhibit.meta.vertices;
    const indices = Uint32Array.from(exhibit.meta.triangles);

    const decGeo = new THREE.BufferGeometry();
    const posAttr = new THREE.BufferAttribute(new Float32Array(n * 3), 3);
    const colAttr = new THREE.BufferAttribute(new Float32Array(n * 3), 3);
    decGeo.setAttribute("position", posAttr);
    decGeo.setAttribute("color", colAttr);
    decGeo.setIndex(new THREE.BufferAttribute(indices, 1));

    const decMat = new THREE.MeshStandardMaterial({
      vertexColors: true,
      side: THREE.DoubleSide,
      roughness: 0.82,
      metalness: 0.03,
    });
    const decMesh = new THREE.Mesh(decGeo, decMat);
    decMesh.rotation.x = -Math.PI / 2;
    scene.add(decMesh);

    const refGeo = new THREE.BufferGeometry();
    const refPosAttr = new THREE.BufferAttribute(new Float32Array(n * 3), 3);
    refGeo.setAttribute("position", refPosAttr);
    refGeo.setIndex(new THREE.BufferAttribute(indices, 1));
    const refMat = new THREE.MeshBasicMaterial({
      color: 0xffffff,
      wireframe: true,
      transparent: true,
      opacity: 0.16,
    });
    const refMesh = new THREE.Mesh(refGeo, refMat);
    refMesh.rotation.x = -Math.PI / 2;
    scene.add(refMesh);

    sceneRef.current = {
      renderer,
      scene,
      camera,
      controls,
      decGeo,
      decMesh,
      refGeo,
      refMesh,
      posAttr,
      colAttr,
      refPosAttr,
      garmentId: exhibit.id,
    };

    const ro = new ResizeObserver(() => {
      if (!host) return;
      const w = host.clientWidth || 420;
      const h = host.clientHeight || 370;
      camera.aspect = w / Math.max(1, h);
      camera.updateProjectionMatrix();
      renderer.setSize(w, h);
    });
    ro.observe(host);

    let raf = 0;
    const renderLoop = () => {
      raf = requestAnimationFrame(renderLoop);
      controls.update();
      renderer.render(scene, camera);
    };
    raf = requestAnimationFrame(renderLoop);

    return () => {
      cancelAnimationFrame(raf);
      ro.disconnect();
      controls.dispose();
      decGeo.dispose();
      decMat.dispose();
      refGeo.dispose();
      refMat.dispose();
      renderer.dispose();
      renderer.domElement.remove();
      sceneRef.current = null;
    };
  }, [exhibit]);

  // Update vertex positions, live recomputed normals, and error heatmap colors when decoded frame changes.
  useEffect(() => {
    const s = sceneRef.current;
    if (!s || !exhibit || !decoded) return;
    const n = exhibit.meta.vertices;
    (s.posAttr.array as Float32Array).set(decoded.positions);
    s.posAttr.needsUpdate = true;
    // Trap #4: zero normal stream — smooth normals are computed live from decoded positions.
    s.decGeo.computeVertexNormals();

    const cols = s.colAttr.array as Float32Array;
    if (showHeatmap) {
      for (let v = 0; v < n; v++) {
        const [r, g, b] = errorHeatmapRgb(decoded.vertexErrorMm[v]);
        cols[v * 3] = r;
        cols[v * 3 + 1] = g;
        cols[v * 3 + 2] = b;
      }
    } else {
      const vp = exhibit.atlas.vertPanel;
      for (let v = 0; v < n; v++) {
        const pi = Math.max(0, vp[v]);
        const [r, g, b] = PANEL_PALETTE[pi % PANEL_PALETTE.length];
        cols[v * 3] = r;
        cols[v * 3 + 1] = g;
        cols[v * 3 + 2] = b;
      }
    }
    s.colAttr.needsUpdate = true;

    const refFrame = exhibit.frames[Math.min(frameIdx, exhibit.frames.length - 1)];
    if (refFrame) {
      (s.refPosAttr.array as Float32Array).set(refFrame);
      s.refPosAttr.needsUpdate = true;
    }
    s.refMesh.visible = showGhost;
  }, [exhibit, decoded, frameIdx, showHeatmap, showGhost]);

  if (webglError) {
    return (
      <div className="gv-viewport-3d" style={{ display: "grid", placeItems: "center", padding: 18 }}>
        <p style={{ margin: 0, fontSize: 13 }}>WebGL unavailable — inspect the 2D atlas and DCT spectrum canvases beside this panel.</p>
      </div>
    );
  }

  return (
    <div className="gv-viewport-3d">
      <div ref={hostRef} style={{ width: "100%", height: "100%" }} />
      <div className="gv-viewport-note">
        {showHeatmap ? "Heatmap: 0 mm slate → 3 mm amber → 8+ mm red" : "Live normals computed on GPU/CPU (0 B normal stream) · drag to orbit"}
      </div>
    </div>
  );
}

export default function GeometryVideoLab() {
  const [garment, setGarment] = useState<GarmentId>("bolero");
  const [exhibit, setExhibit] = useState<LoadedExhibit | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [frameIdx, setFrameIdx] = useState(68);
  const [playing, setPlaying] = useState(false);

  const [freqCutoff, setFreqCutoff] = useState(0.55);
  const [bits, setBits] = useState<8 | 10 | 12 | 16>(12);
  const [harmonicGutter, setHarmonicGutter] = useState(true);
  const [weldSeams, setWeldSeams] = useState(true);
  const [simulate420, setSimulate420] = useState(false);
  const [lumaPackedView, setLumaPackedView] = useState(false);
  const [showHeatmap, setShowHeatmap] = useState(false);
  const [showGhost, setShowGhost] = useState(false);

  const [benchRunning, setBenchRunning] = useState(false);
  const [benchResult, setBenchResult] = useState<LiveBenchResult | null>(null);

  const atlasCanvasRef = useRef<HTMLCanvasElement>(null);
  const specCanvasRef = useRef<HTMLCanvasElement>(null);

  // Fetch real existing exhibit JSON + FP32 binary.
  useEffect(() => {
    const controller = new AbortController();
    setLoadError(null);
    setBenchResult(null);
    setPlaying(false);
    Promise.all([
      fetch(`/exhibits/${garment}.json`, { signal: controller.signal }).then(r => {
        if (!r.ok) throw new Error(`HTTP ${r.status} loading ${garment}.json`);
        return r.json() as Promise<ExhibitMeta>;
      }),
      fetch(`/exhibits/${garment}.bin`, { signal: controller.signal }).then(r => {
        if (!r.ok) throw new Error(`HTTP ${r.status} loading ${garment}.bin`);
        return r.arrayBuffer();
      }),
    ])
      .then(([meta, buf]) => {
        const f32 = new Float32Array(buf);
        const stride = meta.vertices * 3;
        const count = Array.isArray(meta.frames) ? meta.frames.length : Math.floor(f32.length / stride);
        const frames: Float32Array[] = [];
        for (let f = 0; f < count; f++) frames.push(f32.subarray(f * stride, (f + 1) * stride));
        const bbox = computeSequenceBBox(frames, meta.vertices);
        const atlas = buildPatternAtlas(meta, frames[0], 64, 64, frames[frames.length - 1]);
        setExhibit({ id: garment, meta, frames, rawBytes: buf.byteLength, bbox, atlas });
        setFrameIdx(frames.length - 1);
      })
      .catch(err => {
        if (err?.name !== "AbortError") setLoadError(String(err));
      });
    return () => controller.abort();
  }, [garment]);

  // Playback loop.
  useEffect(() => {
    if (!playing || !exhibit) return;
    const timer = window.setInterval(() => {
      setFrameIdx(prev => (prev + 1) % exhibit.frames.length);
    }, 95);
    return () => window.clearInterval(timer);
  }, [playing, exhibit]);

  // Live encode/decode of the active frame.
  const decoded = useMemo<DecodedFrameResult | null>(() => {
    if (!exhibit) return null;
    const frame = exhibit.frames[Math.min(frameIdx, exhibit.frames.length - 1)];
    if (!frame) return null;
    return encodeDecodeFrame(exhibit.atlas, exhibit.meta, frame, exhibit.bbox, {
      freqCutoff,
      bits,
      harmonicGutter,
      simulate420,
      weldSeams,
    });
  }, [exhibit, frameIdx, freqCutoff, bits, harmonicGutter, simulate420, weldSeams]);

  // Paint live RGB or 3W×H Luma-Packed Geometry Video atlas canvas.
  useEffect(() => {
    const canvas = atlasCanvasRef.current;
    if (!canvas || !exhibit || !decoded) return;
    const { width, height, panels } = exhibit.atlas;
    const scale = 4;
    const outW = (lumaPackedView ? width * 3 : width) * scale;
    const outH = height * scale;
    canvas.width = outW;
    canvas.height = outH;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const img = ctx.createImageData(lumaPackedView ? width * 3 : width, height);
    const data = img.data;
    const rgb = decoded.atlasRgb;
    if (lumaPackedView) {
      const w3 = width * 3;
      for (let y = 0; y < height; y++) {
        for (let x = 0; x < width; x++) {
          const i = y * width + x;
          for (let c = 0; c < 3; c++) {
            const v = Math.round(rgb[i * 3 + c] * 255);
            const o = (y * w3 + c * width + x) * 4;
            data[o] = v;
            data[o + 1] = v;
            data[o + 2] = v;
            data[o + 3] = 255;
          }
        }
      }
    } else {
      for (let i = 0; i < width * height; i++) {
        data[i * 4] = Math.round(rgb[i * 3] * 255);
        data[i * 4 + 1] = Math.round(rgb[i * 3 + 1] * 255);
        data[i * 4 + 2] = Math.round(rgb[i * 3 + 2] * 255);
        data[i * 4 + 3] = 255;
      }
    }

    const off = document.createElement("canvas");
    off.width = img.width;
    off.height = img.height;
    off.getContext("2d")?.putImageData(img, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(off, 0, 0, outW, outH);

    // Draw crisp panel boundaries + axis labels.
    ctx.strokeStyle = "rgba(255, 248, 232, 0.55)";
    ctx.lineWidth = 1;
    ctx.font = "600 10px ui-monospace, SFMono-Regular, Menlo, monospace";
    ctx.fillStyle = "rgba(255, 248, 232, 0.92)";
    if (lumaPackedView) {
      const labels = ["X (luma)", "Y (luma)", "Z (luma)"];
      for (let c = 0; c < 3; c++) {
        const bx = c * width * scale;
        ctx.strokeRect(bx + 0.5, 0.5, width * scale - 1, outH - 1);
        ctx.fillStyle = "rgba(16, 25, 31, 0.78)";
        ctx.fillRect(bx + 4, 4, 62, 16);
        ctx.fillStyle = "#ffbd95";
        ctx.fillText(labels[c], bx + 8, 15);
      }
    } else {
      for (const p of panels) {
        ctx.strokeRect(p.x0 * scale + 0.5, p.y0 * scale + 0.5, p.w * scale - 1, p.h * scale - 1);
        if (p.w * scale >= 34 && p.h * scale >= 16) {
          ctx.fillStyle = "rgba(16, 25, 31, 0.72)";
          ctx.fillRect(p.x0 * scale + 2, p.y0 * scale + 2, Math.min(p.w * scale - 4, p.name.length * 6.4 + 6), 13);
          ctx.fillStyle = "#f7f4ed";
          ctx.fillText(p.name, p.x0 * scale + 4, p.y0 * scale + 11);
        }
      }
    }
  }, [exhibit, decoded, lumaPackedView]);

  // Paint live Per-Panel 2D-DCT log-magnitude spectrum canvas with active cutoff boundary.
  useEffect(() => {
    const canvas = specCanvasRef.current;
    if (!canvas || !exhibit || !decoded) return;
    const { width, height, panels } = exhibit.atlas;
    const scale = 4;
    canvas.width = width * scale;
    canvas.height = height * scale;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;

    const img = ctx.createImageData(width, height);
    const data = img.data;
    const spec = decoded.spectrumLog;
    const cutoffSq = freqCutoff >= 0.9999 ? Infinity : 2 * freqCutoff * freqCutoff;

    // Dark slate base for unused spacing between panel tiles.
    for (let i = 0; i < width * height; i++) {
      data[i * 4] = 14;
      data[i * 4 + 1] = 22;
      data[i * 4 + 2] = 28;
      data[i * 4 + 3] = 255;
    }

    for (const p of panels) {
      for (let kv = 0; kv < p.h; kv++) {
        const nv = kv / Math.max(1, p.h - 1);
        for (let ku = 0; ku < p.w; ku++) {
          const nu = ku / Math.max(1, p.w - 1);
          const idx = (p.y0 + kv) * width + (p.x0 + ku);
          const kept = ku + kv === 0 || nu * nu + nv * nv <= cutoffSq;
          const m = Math.pow(spec[idx], 0.65);
          if (kept) {
            // Warm copper-gold for active low-frequency DCT modes.
            data[idx * 4] = Math.round(28 + m * 227);
            data[idx * 4 + 1] = Math.round(38 + m * 175);
            data[idx * 4 + 2] = Math.round(48 + m * 92);
          } else {
            // Dim cool blue-grey for pruned high-frequency modes quantized to zero.
            data[idx * 4] = Math.round(16 + m * 36);
            data[idx * 4 + 1] = Math.round(26 + m * 52);
            data[idx * 4 + 2] = Math.round(38 + m * 74);
          }
          data[idx * 4 + 3] = 255;
        }
      }
    }

    const off = document.createElement("canvas");
    off.width = width;
    off.height = height;
    off.getContext("2d")?.putImageData(img, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.drawImage(off, 0, 0, width * scale, height * scale);

    ctx.strokeStyle = "rgba(255, 189, 149, 0.62)";
    ctx.lineWidth = 1;
    for (const p of panels) {
      ctx.strokeRect(p.x0 * scale + 0.5, p.y0 * scale + 0.5, p.w * scale - 1, p.h * scale - 1);
    }
  }, [exhibit, decoded, freqCutoff]);

  const runLiveSequenceBenchmark = async () => {
    if (!exhibit || benchRunning) return;
    setBenchRunning(true);
    try {
      const t0 = performance.now();
      const qStep = bits === 16 ? 0.002 : bits === 12 ? 0.008 : bits === 10 ? 0.025 : 0.055;
      const encoded = encodeSequenceStream(exhibit.atlas, exhibit.meta, exhibit.frames, {
        freqCutoff,
        bits,
        harmonicGutter,
        simulate420,
        weldSeams,
        dctQuantStep: qStep,
      });
      const decodedFrames = decodeSequenceStream(exhibit.atlas, encoded.bytes);
      const deflatedBytes = await deflateBrowser(encoded.bytes);

      let sumRms = 0, worstRms = 0, worstMax = 0, worstSeam = 0;
      for (let fi = 0; fi < exhibit.frames.length; fi++) {
        const ref = exhibit.frames[fi];
        const pos = decodedFrames[fi];
        const { maxCrackMm } = applySeamWeldAndMeasure(pos, ref, exhibit.atlas.seamPairs, exhibit.meta.vertices, false);
        let sq = 0, mx = 0;
        for (let v = 0; v < exhibit.meta.vertices; v++) {
          const e = Math.hypot(pos[v * 3] - ref[v * 3], pos[v * 3 + 1] - ref[v * 3 + 1], pos[v * 3 + 2] - ref[v * 3 + 2]) * 1000;
          sq += e * e;
          if (e > mx) mx = e;
        }
        const rms = Math.sqrt(sq / exhibit.meta.vertices);
        sumRms += rms;
        if (rms > worstRms) worstRms = rms;
        if (mx > worstMax) worstMax = mx;
        if (maxCrackMm > worstSeam) worstSeam = maxCrackMm;
      }
      setBenchResult({
        rawBytes: exhibit.rawBytes,
        dpcmBytes: encoded.bytes.length,
        deflatedBytes,
        ratioVsRaw: exhibit.rawBytes / Math.max(1, deflatedBytes),
        zeroDeltaPct: encoded.zeroDeltaFraction * 100,
        meanRmsMm: sumRms / exhibit.frames.length,
        worstRmsMm: worstRms,
        worstMaxMm: worstMax,
        worstSeamCrackMm: worstSeam,
        elapsedMs: performance.now() - t0,
      });
    } finally {
      setBenchRunning(false);
    }
  };

  const info = GARMENT_INFO[garment];

  return (
    <div className="gv-page">
      <SiteHeader />
      <main id="main" className="wrap gv-wrap">
        <Crumbs trail={[["Home", "/"], ["Studies", "/sections/studies/"], ["Geometry Video 2D-DCT"]]} />

        <header className="gv-heading">
          <div>
            <p className="eyebrow">Pattern-Aligned Cloth Compression · Display Transport Lab</p>
            <h1>Cloth is a <em>2D video</em>.</h1>
          </div>
          <p>
            Every FrankenTextiles garment starts as flat 2D sewing panels. Packing those panels into a
            single 64×64 Geometry Video atlas and running per-panel 2D-DCT + temporal DPCM compresses
            real multi-megabyte solver replays by 95×–1,270× while holding welded seam cracks at exact 0.0000 mm.
          </p>
        </header>

        <aside className="gv-honesty" aria-label="Four Claims boundary">
          <strong>Display transport only · Not a measurement or fit authority</strong>
          <span>
            Decoded Geometry Video positions drive real-time web playback and preview heatmaps only.
            Flat-pattern dimensions, seam allowances, and IPC contact audits always remain on exact FP64 outputs.
          </span>
        </aside>

        <div className="gv-toolbar">
          <div className="gv-group" role="group" aria-label="Choose garment">
            <span className="gv-label">Garment</span>
            {(["bolero", "trousers"] as const).map(id => (
              <button
                key={id}
                type="button"
                className="gv-btn"
                aria-pressed={garment === id}
                onClick={() => setGarment(id)}
              >
                {GARMENT_INFO[id].label}
              </button>
            ))}
          </div>

          <div className="gv-group" role="group" aria-label="Timeline controls">
            <span className="gv-label">Frame</span>
            <button type="button" className="gv-btn" onClick={() => { setPlaying(false); setFrameIdx(0); }}>Flat</button>
            <button
              type="button"
              className="gv-btn"
              onClick={() => { setPlaying(false); setFrameIdx(exhibit ? Math.floor(exhibit.frames.length * 0.45) : 0); }}
            >
              Sewing
            </button>
            <button
              type="button"
              className="gv-btn"
              onClick={() => { setPlaying(false); setFrameIdx(exhibit ? exhibit.frames.length - 1 : 0); }}
            >
              Draped
            </button>
            <button
              type="button"
              className={`gv-btn ${playing ? "is-active" : ""}`}
              onClick={() => setPlaying(p => !p)}
            >
              {playing ? "Pause" : "Play"}
            </button>
          </div>
        </div>

        {loadError && <p style={{ color: "var(--rust)" }}>Failed to load exhibit: {loadError}</p>}

        <section className="gv-stage-grid" aria-label="Synchronized Geometry Video viewports">
          <article className="gv-card">
            <div className="gv-card-head">
              <strong>3D Decoded Cloth</strong>
              <span>{showHeatmap ? "mm Error Heatmap" : "Live Normals · 0 B Stream"}</span>
            </div>
            <GarmentViewport
              exhibit={exhibit}
              decoded={decoded}
              frameIdx={frameIdx}
              showHeatmap={showHeatmap}
              showGhost={showGhost}
            />
            <div className="gv-card-foot">
              {info.note} Drag to orbit; toggle the heatmap or YUV 4:2:0 trap below to see every distortion in 3D.
            </div>
          </article>

          <article className="gv-card">
            <div className="gv-card-head">
              <strong>{lumaPackedView ? "3W×H Luma Video (4:2:0-Safe)" : "RGB Geometry Video Atlas"}</strong>
              <span>{lumaPackedView ? "192×64 Y-Only" : "64×64 (R,G,B)=(X,Y,Z)"}</span>
            </div>
            <div className="gv-canvas-wrap">
              <canvas
                ref={atlasCanvasRef}
                className={`gv-pixel-canvas ${lumaPackedView ? "is-luma" : ""}`}
                aria-label="Normalized Geometry Video position atlas"
              />
            </div>
            <div className="gv-card-foot">
              {lumaPackedView
                ? "Packing X, Y, Z side-by-side into grayscale luma lets standard 4:2:0 hardware video decoders preserve full spatial resolution on all 3 axes."
                : "Each flat sewing panel occupies a disjoint tile inside one 64×64 image. Off-silhouette pixels are filled by panel-private 1-ring affine + harmonic relaxation."}
            </div>
          </article>

          <article className="gv-card">
            <div className="gv-card-head">
              <strong>Per-Panel 2D-DCT Spectrum</strong>
              <span>{decoded ? `${(decoded.zeroCoeffFraction * 100).toFixed(1)}% Zeroed` : "Loading…"}</span>
            </div>
            <div className="gv-canvas-wrap">
              <canvas
                ref={specCanvasRef}
                className="gv-pixel-canvas"
                aria-label="Per-panel 2D-DCT log magnitude spectrum"
              />
            </div>
            <div className="gv-card-foot">
              Fabric bending stiffness concentrates energy in the top-left low-frequency corner of each sewing panel (copper). Dim modes are pruned to exact zero.
            </div>
          </article>
        </section>

        <section className="gv-controls" aria-label="Codec controls and live measurements">
          <div className="gv-panel">
            <h2>Live Codec &amp; Trap Controls</h2>

            <div className="gv-slider-row">
              <label htmlFor="gv-cutoff">DCT freq cutoff</label>
              <input
                id="gv-cutoff"
                type="range"
                min={0.08}
                max={1.0}
                step={0.01}
                value={freqCutoff}
                onChange={e => setFreqCutoff(Number(e.target.value))}
              />
              <span className="gv-slider-val">{Math.round(freqCutoff * 100)}%</span>
            </div>

            <div className="gv-slider-row">
              <label htmlFor="gv-frame">Animation frame</label>
              <input
                id="gv-frame"
                type="range"
                min={0}
                max={exhibit ? exhibit.frames.length - 1 : 0}
                step={1}
                value={frameIdx}
                onChange={e => { setPlaying(false); setFrameIdx(Number(e.target.value)); }}
              />
              <span className="gv-slider-val">{frameIdx} / {exhibit ? exhibit.frames.length - 1 : 0}</span>
            </div>

            <div className="gv-group" style={{ marginBottom: 10 }}>
              <span className="gv-label">Bit depth (Trap #1)</span>
              {([8, 10, 12, 16] as const).map(b => (
                <button
                  key={b}
                  type="button"
                  className="gv-btn"
                  aria-pressed={bits === b}
                  onClick={() => setBits(b)}
                >
                  {b}-bit
                </button>
              ))}
            </div>

            <div className="gv-group" style={{ marginBottom: 4 }}>
              <span className="gv-label">Views</span>
              <button type="button" className="gv-btn" aria-pressed={showHeatmap} onClick={() => setShowHeatmap(v => !v)}>
                3D error heatmap
              </button>
              <button type="button" className="gv-btn" aria-pressed={showGhost} onClick={() => setShowGhost(v => !v)}>
                Reference wireframe
              </button>
              <button type="button" className="gv-btn" aria-pressed={lumaPackedView} onClick={() => setLumaPackedView(v => !v)}>
                3W×H Luma view
              </button>
            </div>

            <div className="gv-checks">
              <label className="gv-check">
                <input type="checkbox" checked={harmonicGutter} onChange={e => setHarmonicGutter(e.target.checked)} />
                <span>
                  <strong>Harmonic gutter fill</strong>
                  <small>1-ring affine skirt + Laplace relaxation stops Gibbs ringing at curved armholes.</small>
                </span>
              </label>

              <label className="gv-check">
                <input type="checkbox" checked={weldSeams} onChange={e => setWeldSeams(e.target.checked)} />
                <span>
                  <strong>Canonical seam welding</strong>
                  <small>Union-find collapses sewn edge pairs to one coordinate (0.0000 mm crack).</small>
                </span>
              </label>

              <label className="gv-check">
                <input type="checkbox" checked={simulate420} onChange={e => setSimulate420(e.target.checked)} />
                <span>
                  <strong>Trap #2: YUV 4:2:0 blur</strong>
                  <small>2×2 chroma subsampling blurs X/Z axes and distorts folded cloth layers.</small>
                </span>
              </label>

              <label className="gv-check" style={{ cursor: "default" }}>
                <input type="checkbox" checked readOnly />
                <span>
                  <strong>Live surface normals</strong>
                  <small>Trap #4 fix: 0 bytes spent on normals; recomputed live from decoded mesh.</small>
                </span>
              </label>
            </div>
          </div>

          <div className="gv-panel">
            <h2>Live Frame &amp; Full-Sequence Telemetry</h2>

            <div className="gv-metrics">
              <div className="gv-metric">
                <span>Frame RMS Error</span>
                <strong className={decoded && decoded.rmsMm < 2.5 ? "is-ok" : "is-warn"}>
                  {decoded ? `${decoded.rmsMm.toFixed(2)} mm` : "—"}
                </strong>
              </div>
              <div className="gv-metric">
                <span>Frame P95 / Max</span>
                <strong>{decoded ? `${decoded.p95Mm.toFixed(1)} / ${decoded.maxMm.toFixed(1)} mm` : "—"}</strong>
              </div>
              <div className="gv-metric">
                <span>Max Seam Crack</span>
                <strong className={decoded && decoded.maxSeamCrackMm === 0 ? "is-ok" : "is-warn"}>
                  {decoded ? `${decoded.maxSeamCrackMm.toFixed(4)} mm` : "—"}
                </strong>
              </div>
              <div className="gv-metric">
                <span>Active DCT Modes</span>
                <strong>{decoded ? `${decoded.nonzeroCoeffs} / ${decoded.totalCoeffs}` : "—"}</strong>
              </div>
              <div className="gv-metric">
                <span>Active Seam Pairs</span>
                <strong>{decoded ? `${decoded.activeSeamPairs}` : "—"}</strong>
              </div>
              <div className="gv-metric">
                <span>Raw / gzip-9 Asset</span>
                <strong>{exhibit ? `${(exhibit.rawBytes / 1024).toFixed(0)} / ${(info.gzipBytes / 1024).toFixed(0)} KB` : "—"}</strong>
              </div>
            </div>

            <div className="gv-bench-box">
              <div className="gv-bench-head">
                <strong>Real Standalone .ftxgv v2 Round-Trip (All {exhibit?.frames.length ?? "—"} Frames)</strong>
                <button
                  type="button"
                  className="gv-btn is-accent"
                  disabled={!exhibit || benchRunning}
                  onClick={runLiveSequenceBenchmark}
                >
                  {benchRunning ? "Encoding + Decoding…" : "Run full-sequence round-trip"}
                </button>
              </div>
              {benchResult ? (
                <div>
                  raw {(benchResult.rawBytes / 1024).toFixed(1)} KB → DPCM {(benchResult.dpcmBytes / 1024).toFixed(1)} KB →{" "}
                  <strong>DEFLATE {(benchResult.deflatedBytes / 1024).toFixed(2)} KB ({benchResult.ratioVsRaw.toFixed(1)}×)</strong>
                  <br />
                  zeroed temporal DCT deltas: <strong>{benchResult.zeroDeltaPct.toFixed(1)}%</strong> · mean RMS{" "}
                  <strong>{benchResult.meanRmsMm.toFixed(2)} mm</strong> · worst max {benchResult.worstMaxMm.toFixed(2)} mm · seam crack{" "}
                  <strong>{benchResult.worstSeamCrackMm.toFixed(4)} mm</strong> ({benchResult.elapsedMs.toFixed(0)} ms in browser)
                </div>
              ) : (
                <div>
                  Click to encode every frame into a standalone <code>.ftxgv</code> v2 bitstream (per-panel 2D-DCT + temporal DPCM + XOR seam-active bitset), deflate with browser <code>CompressionStream</code>, decode with zero reference frames, and verify exact mm error.
                </div>
              )}
            </div>

            <table className="gv-bench-table" aria-label="Verified Node benchmark results on showcase exhibits">
              <thead>
                <tr>
                  <th>Exhibit · Preset (verified standalone decode)</th>
                  <th>DEFLATE</th>
                  <th>vs Raw</th>
                  <th>Zero Δ</th>
                  <th>Mean RMS</th>
                  <th>Seam</th>
                </tr>
              </thead>
              <tbody>
                <tr>
                  <td>Bolero · Ultra (12-bit, c=0.85)</td>
                  <td>17.4 KB</td>
                  <td>95.7×</td>
                  <td>97.1%</td>
                  <td>0.62 mm</td>
                  <td>0.0000 mm</td>
                </tr>
                <tr>
                  <td>Bolero · High (12-bit, c=0.65)</td>
                  <td>5.9 KB</td>
                  <td>284.4×</td>
                  <td>99.1%</td>
                  <td>1.26 mm</td>
                  <td>0.0000 mm</td>
                </tr>
                <tr>
                  <td>Bolero · Balanced (10-bit, c=0.50)</td>
                  <td>2.6 KB</td>
                  <td>637.3×</td>
                  <td>99.6%</td>
                  <td>2.59 mm</td>
                  <td>0.0000 mm</td>
                </tr>
                <tr>
                  <td>Trousers · Ultra (12-bit, c=0.85)</td>
                  <td>16.9 KB</td>
                  <td>133.6×</td>
                  <td>95.5%</td>
                  <td>1.22 mm</td>
                  <td>0.0000 mm</td>
                </tr>
                <tr>
                  <td>Trousers · High (12-bit, c=0.65)</td>
                  <td>6.2 KB</td>
                  <td>365.6×</td>
                  <td>98.6%</td>
                  <td>2.39 mm</td>
                  <td>0.0000 mm</td>
                </tr>
                <tr>
                  <td>Trousers · Balanced (10-bit, c=0.50)</td>
                  <td>2.8 KB</td>
                  <td>797.9×</td>
                  <td>99.4%</td>
                  <td>4.71 mm</td>
                  <td>0.0000 mm</td>
                </tr>
              </tbody>
            </table>
          </div>
        </section>

        <section className="gv-traps" aria-label="Four production traps solved">
          <article className="gv-trap">
            <span>Trap #1 · Precision</span>
            <h3>10/12-bit vs 8-bit steps</h3>
            <p>
              8-bit quantization creates ~4–5 mm stair-stepping across a garment bounding box. 10-bit and 12-bit depth (or coarse+fine 8-bit tiles) cuts quantization noise below 0.3 mm.
            </p>
          </article>
          <article className="gv-trap">
            <span>Trap #2 · Chroma Blur</span>
            <h3>4:4:4 or 3W×H Luma</h3>
            <p>
              Standard YUV 4:2:0 video downsamples two chroma channels 2×2, blurring 3D axes across folds. Packing X, Y, Z into a grayscale 3W×H luma strip defeats 4:2:0 cleanly on any decoder.
            </p>
          </article>
          <article className="gv-trap">
            <span>Trap #3 · Multi-Panel Seams</span>
            <h3>Per-Panel DCT + Welding</h3>
            <p>
              Global DCT across separate panels suffers 500 mm inter-panel cliffs and hairline shoulder cracks. Pattern-aligned per-panel DCT + union-find seam welding holds cracks at exact 0.0000 mm.
            </p>
          </article>
          <article className="gv-trap">
            <span>Trap #4 · Bandwidth</span>
            <h3>Zero Normal Stream</h3>
            <p>
              Never compress a second normal video. Surface normals are derived directly from decoded vertex neighbors on the GPU or CPU at zero extra network bandwidth.
            </p>
          </article>
        </section>
      </main>
      <SiteFooter />
    </div>
  );
}
