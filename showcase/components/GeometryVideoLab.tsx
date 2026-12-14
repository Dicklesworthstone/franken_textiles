"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
import { dressCloth } from "./atelier3d/garment";
import { fabrics } from "./atelier3d/weave";
import type { SewingPhases } from "./construction/replay";
import { publishedGeometry } from "./replayAsset";
import SiteHeader from "./site/SiteHeader";
import SiteFooter from "./site/SiteFooter";
import Crumbs from "./site/Crumbs";
import {
  analyzeWrinkleSpectrum,
  applySeamWeldAndMeasure,
  buildPatternAtlas,
  computeSequenceBBox,
  decodeStandaloneStream,
  createPreviewDecoder,
  encodeSequenceStream,
  extractFlatUvFromFrame0,
  injectCheckerboard,
  type BBox3,
  type DecodedFrameResult,
  type GarmentMeshDescriptor,
  type PatternAtlas,
  type WrinkleDiagnosticsReport,
} from "./geometry-video/codec";
import {
  createWebGpuLuma3wPlayer,
  garmentFraming,
  requestLumaDevice,
  type WebGpuLuma3wPlayer,
} from "./geometry-video/webgpuPlayer";
import "./geometry-video.css";

type GarmentId = "bolero" | "trousers";
type PreviewFrame = DecodedFrameResult & { viewBounds: BBox3 };

interface ExhibitMeta extends GarmentMeshDescriptor {
  frames: number[] | number;
  phases?: SewingPhases;
  units: string;
  summary?: string;
}

interface LoadedExhibit {
  id: GarmentId;
  meta: ExhibitMeta;
  sewingIndex: number;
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

interface CorpusManifest {
  totals: {
    exhibitsCount: number;
    totalSourceDiskBytes: number;
    totalRawFloat32Bytes: number;
    totalFtxgvBytes: number;
    overallRatioVsRaw: number;
    overallRatioVsDisk: number;
    diskReductionPct: number;
    meanRmsMm: number;
    worstSeamCrackMm: number;
  };
  entries: {
    id: string;
    group: string;
    sourceDiskBytes: number;
    rawFloat32Bytes: number;
    ftxgvBytes: number;
    ratioVsDisk: number;
    ratioVsRaw: number;
    meanRmsMm: number;
    worstMaxMm: number;
    seamCrackMm: number;
  }[];
}

const GARMENT_INFO: Record<GarmentId, { label: string; note: string }> = {
  bolero: {
    label: "Zouave bolero (5 panels, 69 frames)",
    note: "2,012 vertices across back, two fronts, and two sleeves with 10 sewn seams.",
  },
  trousers: {
    label: "Toddler trousers (7 panels, 49 frames)",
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
  if (typeof CompressionStream === "undefined") throw new Error("This browser lacks ZLIB compression");
  const reader = new Blob([new Uint8Array(bytes)]).stream().pipeThrough(new CompressionStream("deflate")).getReader();
  let total = 0;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) break;
    total += value.byteLength;
  }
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

function WebGpuLumaViewport({
  exhibit,
  decoded,
  onFallback,
}: {
  exhibit: LoadedExhibit | null;
  decoded: PreviewFrame | null;
  onFallback: () => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const playerRef = useRef<WebGpuLuma3wPlayer | null>(null);
  const onFallbackRef = useRef(onFallback);
  const latestDecodedRef = useRef(decoded);
  onFallbackRef.current = onFallback;
  latestDecodedRef.current = decoded;
  const camRef = useRef({ yaw: 0.35, pitch: 0.22, zoom: 1.0, dragging: false, lx: 0, ly: 0 });
  const [uploadMs, setUploadMs] = useState<number | null>(null);
  const gpuRef = useRef<ReturnType<typeof requestLumaDevice> | null>(null);

  useEffect(() => {
    let active = true;
    const pending = requestLumaDevice().catch(() => null);
    gpuRef.current = pending;
    void pending.then(gpu => gpu?.device.lost.then(info => {
      if (active && info.reason !== "destroyed") onFallbackRef.current();
    }));
    return () => {
      active = false;
      gpuRef.current = null;
      void pending.then(gpu => gpu?.device.destroy());
    };
  }, []);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || !exhibit) return;
    setUploadMs(null);
    camRef.current.dragging = false;
    let cancelled = false;
    const size = () => {
      const scale = Math.min(window.devicePixelRatio || 1, 2);
      return [Math.round((canvas.clientWidth || 440) * scale), Math.round((canvas.clientHeight || 370) * scale)] as const;
    };
    [canvas.width, canvas.height] = size();

    gpuRef.current?.then(gpu => {
      if (cancelled) return;
      const player = gpu && createWebGpuLuma3wPlayer(canvas, exhibit.atlas, exhibit.meta, exhibit.bbox, gpu);
      if (!player) {
        onFallbackRef.current();
        return;
      }
      playerRef.current = player;
      player.resize(...size());
      const cur = latestDecodedRef.current;
      if (cur) {
        const c = camRef.current;
        setUploadMs(player.uploadAtlasRgbAndRender(cur, c.yaw, c.pitch, c.zoom));
      }
    }).catch(error => {
      if (!cancelled) {
        console.warn("WebGPU cloth preview failed", error);
        onFallbackRef.current();
      }
    });

    const ro = new ResizeObserver(() => {
      const p = playerRef.current;
      if (!p || !canvas) return;
      p.resize(...size());
      const c = camRef.current;
      p.render(c.yaw, c.pitch, c.zoom);
    });
    ro.observe(canvas);

    return () => {
      cancelled = true;
      ro.disconnect();
      playerRef.current?.dispose();
      playerRef.current = null;
    };
  }, [exhibit]);

  useEffect(() => {
    const p = playerRef.current;
    if (!p || !decoded) return;
    const c = camRef.current;
    setUploadMs(p.uploadAtlasRgbAndRender(decoded, c.yaw, c.pitch, c.zoom));
  }, [decoded]);

  return (
    <div className="gv-viewport-3d">
      <canvas
        ref={canvasRef}
        style={{ width: "100%", height: "100%", cursor: "grab" }}
        onPointerDown={e => {
          camRef.current.dragging = true;
          camRef.current.lx = e.clientX;
          camRef.current.ly = e.clientY;
          e.currentTarget.setPointerCapture(e.pointerId);
        }}
        onPointerMove={e => {
          const c = camRef.current;
          if (!c.dragging || !playerRef.current) return;
          c.yaw += (e.clientX - c.lx) * 0.01;
          c.pitch = Math.max(-1.2, Math.min(1.2, c.pitch + (e.clientY - c.ly) * 0.01));
          c.lx = e.clientX;
          c.ly = e.clientY;
          playerRef.current.render(c.yaw, c.pitch, c.zoom);
        }}
        onPointerUp={e => {
          camRef.current.dragging = false;
          if (e.currentTarget.hasPointerCapture(e.pointerId)) {
            e.currentTarget.releasePointerCapture(e.pointerId);
          }
        }}
        onPointerCancel={e => {
          camRef.current.dragging = false;
          if (e.currentTarget.hasPointerCapture(e.pointerId)) {
            e.currentTarget.releasePointerCapture(e.pointerId);
          }
        }}
        onWheel={e => {
          if (!playerRef.current) return;
          const c = camRef.current;
          c.zoom = Math.max(0.5, Math.min(3.5, c.zoom * (e.deltaY > 0 ? 0.92 : 1.08)));
          playerRef.current.render(c.yaw, c.pitch, c.zoom);
        }}
      />
      <div className="gv-viewport-note">
        WebGPU 3W×H r32float · normals from four adjacent samples
        {uploadMs !== null ? ` · ${uploadMs.toFixed(2)} ms CPU pack and submit` : ""}
      </div>
    </div>
  );
}

function GarmentViewport({
  exhibit,
  decoded,
  frameIdx,
  fabric,
  showHeatmap,
  showGhost,
}: {
  exhibit: LoadedExhibit | null;
  decoded: PreviewFrame | null;
  frameIdx: number;
  fabric: boolean;
  showHeatmap: boolean;
  showGhost: boolean;
}) {
  const hostRef = useRef<HTMLDivElement>(null);
  const sceneRef = useRef<{
    invalidate: () => void;
    reframe: (bounds: BBox3) => void;
    show: (positions: Float32Array, finish: boolean) => void;
    refGeo: THREE.BufferGeometry;
    refMesh: THREE.Mesh;
    colAttr: THREE.BufferAttribute;
    refPosAttr: THREE.BufferAttribute;
  } | null>(null);
  const [webglError, setWebglError] = useState(false);
  const meta = exhibit?.meta;
  const initialBounds = exhibit?.bbox;
  const frames = exhibit?.frames;
  const id = exhibit?.id;

  useEffect(() => {
    const host = hostRef.current;
    if (!host || !meta || !initialBounds || !frames || !id) return;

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
    camera.position.set(0.42, 0.25, 1.65).normalize();

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    controls.dampingFactor = 0.08;
    let viewBounds = initialBounds, distance = 1;
    const centre = new THREE.Vector3();
    const reframe = (bounds: BBox3) => {
      viewBounds = bounds;
      const view = garmentFraming(bounds, camera.aspect);
      // Preserve the visitor's orbit, pan and relative zoom across the cut-to-sewn transition.
      camera.position.sub(controls.target).multiplyScalar(view.distance / distance);
      controls.target.sub(centre);
      centre.set(view.x, view.z, -view.y);
      controls.target.add(centre);
      camera.position.add(controls.target);
      distance = view.distance;
      camera.far = Math.max(20, distance * 4);
      camera.updateProjectionMatrix();
      controls.update();
    };

    const sky = new THREE.HemisphereLight(0xfaf6ec, 0x263842, 0.95);
    scene.add(sky);
    const key = new THREE.DirectionalLight(0xfff6e5, 1.45);
    key.position.set(1.4, 2.2, 1.8);
    scene.add(key);
    const rim = new THREE.DirectionalLight(0x8ec5e0, 0.55);
    rim.position.set(-1.5, 0.8, -1.6);
    scene.add(rim);

    const n = meta.vertices;
    const indices = Uint32Array.from(meta.triangles);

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

    // One shell per recording, even when changing atlas size. Map the
    // weave on the flat pattern so it cannot swim with the decoded image.
    // No synthetic wrinkles or outline smoothing in a compression study.
    let cloth: ReturnType<typeof dressCloth> | undefined;
    const show = (positions: Float32Array, finish: boolean) => {
      // The dark twills need more fill. Preserve the diagnostic colour scale.
      sky.intensity = finish ? 1.75 : 0.95;
      key.intensity = finish ? 2.6 : 1.45;
      rim.intensity = finish ? 1.55 : 0.55;
      decMesh.visible = !finish;
      if (finish) {
        if (!cloth) {
          const swatch = id === "bolero" ? fabrics.greenWool : fabrics.rustTwill;
          cloth = dressCloth({ ...meta, seams: Object.values(meta.seams) },
            extractFlatUvFromFrame0(frames[0], n), { ...swatch, wrinkleScale: 0 },
            { sewn: frames[frames.length - 1], edge: id === "bolero" ? "braid" : "hem" });
          cloth.mesh.rotation.x = decMesh.rotation.x;
          scene.add(cloth.mesh);
        }
        cloth.mesh.visible = true;
        cloth.update(positions);
      } else {
        if (cloth) cloth.mesh.visible = false;
        (posAttr.array as Float32Array).set(positions);
        posAttr.needsUpdate = true;
        decGeo.computeVertexNormals();
        decGeo.computeBoundingSphere();
      }
    };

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

    // Coalesce React updates, resize and orbit input into one draw.
    // During damping controls.update emits another change until it settles.
    let raf: number | null = null;
    const invalidate = () => {
      if (raf !== null) return;
      raf = requestAnimationFrame(() => {
        raf = null;
        controls.update();
        renderer.render(scene, camera);
      });
    };
    controls.addEventListener("change", invalidate);
    renderer.domElement.addEventListener("webglcontextrestored", invalidate);
    sceneRef.current = { invalidate, reframe, show, refGeo, refMesh, colAttr, refPosAttr };

    const ro = new ResizeObserver(() => {
      if (!host) return;
      const w = host.clientWidth || 420;
      const h = host.clientHeight || 370;
      camera.aspect = w / Math.max(1, h);
      reframe(viewBounds);
      renderer.setSize(w, h);
      invalidate();
    });
    ro.observe(host);

    return () => {
      controls.removeEventListener("change", invalidate);
      renderer.domElement.removeEventListener("webglcontextrestored", invalidate);
      if (raf !== null) cancelAnimationFrame(raf);
      ro.disconnect();
      controls.dispose();
      cloth?.dispose();
      decGeo.dispose();
      decMat.dispose();
      refGeo.dispose();
      refMat.dispose();
      renderer.dispose();
      renderer.domElement.remove();
      sceneRef.current = null;
    };
  }, [meta, initialBounds, frames, id]);

  useEffect(() => {
    const s = sceneRef.current;
    if (!s || !exhibit || !decoded) return;
    s.show(decoded.positions, fabric);
    s.reframe(decoded.viewBounds);
    s.invalidate();
  }, [exhibit, decoded, fabric]);

  const heat = showHeatmap ? decoded?.vertexErrorMm : null;
  useEffect(() => {
    const s = sceneRef.current;
    if (!s || !exhibit) return;
    const n = exhibit.meta.vertices;
    const cols = s.colAttr.array as Float32Array;
    if (heat) {
      for (let v = 0; v < n; v++) {
        const [r, g, b] = errorHeatmapRgb(heat[v]);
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
    s.invalidate();
  }, [exhibit, heat]);

  useEffect(() => {
    const s = sceneRef.current;
    if (!s || !exhibit) return;
    const refFrame = showGhost && exhibit.frames[frameIdx];
    if (refFrame) {
      (s.refPosAttr.array as Float32Array).set(refFrame);
      s.refPosAttr.needsUpdate = true;
      s.refGeo.computeBoundingSphere();
    }
    s.refMesh.visible = !!refFrame;
    s.invalidate();
  }, [exhibit, frameIdx, showGhost]);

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
        {fabric ? "Display weave and edge thickness · measurements use the decoded mesh"
          : showHeatmap ? "Error from 0 mm in slate to 8+ mm in red" : "Decoded panels · drag to orbit"}
      </div>
    </div>
  );
}

export default function GeometryVideoLab() {
  const [garment, setGarment] = useState<GarmentId>("bolero");
  const [loaded, setExhibit] = useState<Omit<LoadedExhibit, "atlas"> | null>(null);
  const [atlasSide, setAtlasSide] = useState(96);
  const [manifest, setManifest] = useState<CorpusManifest | null>(null);
  const [fetchError, setLoadError] = useState<string | null>(null);
  const { exhibit, atlasError } = useMemo<{ exhibit: LoadedExhibit | null; atlasError?: string }>(() => {
    if (loaded?.id !== garment) return { exhibit: null };
    const { meta, frames } = loaded;
    try {
      const atlas = buildPatternAtlas(meta, frames[0], atlasSide, atlasSide, frames[frames.length - 1]);
      return { exhibit: { ...loaded, atlas } };
    } catch (error) {
      return { exhibit: null, atlasError: String(error) };
    }
  }, [loaded, garment, atlasSide]);
  const loadError = fetchError ?? atlasError;
  const [selectedFrame, setFrameIdx] = useState(0);
  const [playing, setPlaying] = useState(false);

  const [freqCutoff, setFreqCutoff] = useState(0.55);
  const [bits, setBits] = useState<8 | 10 | 12 | 16>(12);
  const [harmonicGutter, setHarmonicGutter] = useState(true);
  const [weldSeams, setWeldSeams] = useState(true);
  const [simulate420, setSimulate420] = useState(false);
  const [injectRinging, setInjectRinging] = useState(false);
  const [inspectDecoded, setInspectDecoded] = useState(false);
  const [lumaPackedView, setLumaPackedView] = useState(false);
  const [useWebGpu, setUseWebGpu] = useState(false);
  const [webGpuUnsupported, setWebGpuUnsupported] = useState(false);
  const [showHeatmap, setShowHeatmap] = useState(false);
  const [showGhost, setShowGhost] = useState(false);
  const [showFabric, setShowFabric] = useState(true);
  const fabric = showFabric && !useWebGpu && !showHeatmap && !showGhost;

  const [benchRunning, setBenchRunning] = useState(false);
  const [benchResult, setBenchResult] = useState<LiveBenchResult | null>(null);
  const [benchError, setBenchError] = useState<string | null>(null);
  const benchGenRef = useRef(0);

  const atlasCanvasRef = useRef<HTMLCanvasElement>(null);
  const specCanvasRef = useRef<HTMLCanvasElement>(null);

  // Load corpus-wide .ftxgv v2 manifest once.
  useEffect(() => {
    const controller = new AbortController();
    fetch("/exhibits/geometry-video-manifest.json", { signal: controller.signal })
      .then(r => (r.ok ? (r.json() as Promise<CorpusManifest>) : null))
      .then(doc => { if (doc) setManifest(doc); })
      .catch(() => {});
    return () => controller.abort();
  }, []);

  useEffect(() => {
    benchGenRef.current += 1;
    setBenchResult(null);
    setBenchError(null);
    setBenchRunning(false);
  }, [garment, atlasSide, freqCutoff, bits, harmonicGutter, simulate420, weldSeams]);

  // Fetch the exhibit JSON and FP32 binary as one recording. Never show
  // the previous geometry or its measurements under the next garment name.
  useEffect(() => {
    const controller = new AbortController();
    setLoadError(null);
    setExhibit(null);
    setPlaying(false);
    const asset = async (ext: string) => publishedGeometry(`/exhibits/${garment}.${ext}`, controller.signal);
    Promise.all([
      asset("json").then(r => r.json() as Promise<ExhibitMeta>),
      asset("bin").then(r => r.arrayBuffer()),
    ])
      .then(([meta, buf]) => {
        if (controller.signal.aborted) return;
        const f32 = new Float32Array(buf);
        const stride = meta.vertices * 3;
        const count = Array.isArray(meta.frames) ? meta.frames.length : meta.frames;
        if (!Number.isSafeInteger(meta.vertices) || stride < 3 || !Number.isSafeInteger(count) ||
            count < 1 || f32.length !== count * stride) {
          throw new Error("Recording and frame dimensions disagree");
        }
        const frames: Float32Array[] = [];
        for (let f = 0; f < count; f++) frames.push(f32.subarray(f * stride, (f + 1) * stride));
        const bbox = computeSequenceBBox(frames, meta.vertices);
        // Samples are irregularly spaced and the settling tail varies by garment.
        const { phases, frames: samples } = meta;
        let sewingIndex = -1;
        if (phases && Array.isArray(samples)) {
          const start = phases.fold + phases.zip;
          sewingIndex = samples.findIndex(f => f >= start && f < start + phases.sew);
        }
        setExhibit({ id: garment, meta, sewingIndex, frames, rawBytes: buf.byteLength, bbox });
        setFrameIdx(frames.length - 1);
      })
      .catch(err => {
        if (!controller.signal.aborted) setLoadError(String(err));
      });
    return () => controller.abort();
  }, [garment]);

  useEffect(() => {
    if (!playing || !exhibit) return;
    const timer = window.setInterval(() => {
      setFrameIdx(prev => (prev + 1) % exhibit.frames.length);
    }, 95);
    return () => window.clearInterval(timer);
  }, [playing, exhibit]);

  const frameIdx = exhibit ? Math.min(selectedFrame, exhibit.frames.length - 1) : 0;
  // Active source frame (optionally perturbed with synthetic high-frequency checkerboard ringing).
  const activeFrame = useMemo<Float32Array | null>(() => {
    if (!exhibit) return null;
    const base = exhibit.frames[frameIdx];
    if (!base) return null;
    return injectRinging ? injectCheckerboard(exhibit.atlas, base) : base;
  }, [exhibit, frameIdx, injectRinging]);

  const preview = useMemo(() => exhibit && createPreviewDecoder(
    exhibit.atlas, exhibit.meta, exhibit.frames, exhibit.bbox, { freqCutoff, bits, harmonicGutter, simulate420, weldSeams },
  ), [exhibit, freqCutoff, bits, harmonicGutter, simulate420, weldSeams]);

  const decoded = useMemo<PreviewFrame | null>(() => {
    if (!exhibit || !activeFrame || !preview) return null;
    const reference = exhibit.frames[frameIdx];
    const frame = preview(frameIdx, activeFrame);
    return { ...frame, viewBounds: computeSequenceBBox([reference], exhibit.meta.vertices) };
  }, [exhibit, activeFrame, frameIdx, preview]);

  const inspected = inspectDecoded ? decoded?.positions : activeFrame;
  const prior = useMemo(() => {
    if (!exhibit || !preview || frameIdx === 0) return null;
    // Compare like with like. The synthetic disturbance is a one-frame impulse.
    return inspectDecoded ? preview(frameIdx - 1).positions : exhibit.frames[frameIdx - 1];
  }, [exhibit, frameIdx, inspectDecoded, preview]);
  const wrinkles = useMemo<WrinkleDiagnosticsReport | null>(() => {
    if (!exhibit || !inspected) return null;
    return analyzeWrinkleSpectrum(exhibit.atlas, exhibit.meta, inspected, prior, frameIdx, prior ? frameIdx - 1 : null);
  }, [exhibit, inspected, prior, frameIdx]);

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

    ctx.strokeStyle = "rgba(255, 248, 232, 0.55)";
    ctx.lineWidth = 1;
    ctx.font = "600 10px ui-monospace, SFMono-Regular, Menlo, monospace";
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

  // Paint live Per-Panel 2D-DCT log-magnitude spectrum canvas.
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
            data[idx * 4] = Math.round(28 + m * 227);
            data[idx * 4 + 1] = Math.round(38 + m * 175);
            data[idx * 4 + 2] = Math.round(48 + m * 92);
          } else {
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
    const gen = ++benchGenRef.current;
    setBenchResult(null);
    setBenchError(null);
    setBenchRunning(true);
    try {
      const t0 = performance.now();
      const encoded = encodeSequenceStream(exhibit.atlas, exhibit.meta, exhibit.frames, {
        freqCutoff,
        bits,
        harmonicGutter,
        simulate420,
        weldSeams,
        embedFlatUv: true,
      });
      const { frames: decodedFrames } = decodeStandaloneStream(exhibit.meta, encoded.bytes);
      const deflatedBytes = await deflateBrowser(encoded.bytes);
      if (benchGenRef.current !== gen) return;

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
    } catch (err) {
      if (benchGenRef.current === gen) setBenchError(String(err));
    } finally {
      if (benchGenRef.current === gen) setBenchRunning(false);
    }
  };

  const info = GARMENT_INFO[garment];
  const asset = manifest?.entries.find(e => e.id === `exhibits/${garment}` && e.rawFloat32Bytes === exhibit?.rawBytes);

  return (
    <div className="gv-page">
      <SiteHeader />
      <main id="main" className="wrap gv-wrap">
        <Crumbs trail={[["Home", "/"], ["Studies", "/sections/studies/"], ["Geometry Video 2D-DCT"]]} />

        <header className="gv-heading">
          <div>
            <p className="eyebrow">Pattern-Aligned Cloth Compression · GPU Playback &amp; Spectral Diagnostics</p>
            <h1>Cloth is a <em>2D video</em>.</h1>
          </div>
          <p>
            Each sewing panel occupies a tile in an image. Change the compression settings to see
            which folds survive, then compare the decoded cloth with the original recording.
          </p>
        </header>

        <aside className="gv-honesty" aria-label="Four Claims boundary">
          <strong>Display &amp; diagnostics transport only · Not a measurement or fit authority</strong>
          <span>
            Decoded Geometry Video streams drive fast web/GPU playback and spectral ringing diagnostics only.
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
              disabled={!exhibit || exhibit.sewingIndex < 0}
              onClick={() => { setPlaying(false); if (exhibit) setFrameIdx(exhibit.sewingIndex); }}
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
              <strong>{useWebGpu ? "WebGPU 3W×H Shader Cloth" : "3D Decoded Cloth"}</strong>
              <span>{useWebGpu ? "WGSL textureLoad · 4-Nbr Normals" : fabric ? "Woven finish" : showHeatmap ? "mm Error Heatmap" : "Decoded mesh"}</span>
            </div>
            {!exhibit ? <div className="gv-viewport-3d" /> : useWebGpu ? (
              <WebGpuLumaViewport
                exhibit={exhibit}
                decoded={decoded}
                onFallback={() => { setUseWebGpu(false); setWebGpuUnsupported(true); }}
              />
            ) : (
              <GarmentViewport
                fabric={fabric}
                exhibit={exhibit}
                decoded={decoded}
                frameIdx={frameIdx}
                showHeatmap={showHeatmap}
                showGhost={showGhost}
              />
            )}
            <div className="gv-card-foot">
              {info.note}
              {webGpuUnsupported && " (WebGPU preview unavailable. Showing the WebGL view.)"}
            </div>
          </article>

          <article className="gv-card">
            <div className="gv-card-head">
              <strong>{lumaPackedView ? "3W×H Luma Video (4:2:0-Safe)" : "RGB Geometry Video Atlas"}</strong>
              <span>{lumaPackedView ? `${atlasSide * 3}×${atlasSide} Y-Only` : `${atlasSide}×${atlasSide} (R,G,B)=(X,Y,Z)`}</span>
            </div>
            <div className="gv-canvas-wrap">
              {decoded && <canvas
                ref={atlasCanvasRef}
                className={`gv-pixel-canvas ${lumaPackedView ? "is-luma" : ""}`}
                aria-label="Normalized Geometry Video position atlas"
              />}
            </div>
            <div className="gv-card-foot">
              {lumaPackedView
                ? "Packing X, Y, Z side-by-side into grayscale luma lets 10-bit AV1/HEVC hardware decoders (NVDEC / WebCodecs) preserve full resolution on all 3 axes."
                : "Each flat sewing panel occupies a separate tile. Pixels just outside its outline extend that panel’s surface to prevent color bleeding between pieces."}
            </div>
          </article>

          <article className="gv-card">
            <div className="gv-card-head">
              <strong>Per-Panel 2D-DCT Spectrum</strong>
              <span>{decoded ? `${(decoded.zeroCoeffFraction * 100).toFixed(1)}% Zeroed` : loadError ? "Unavailable" : "Loading…"}</span>
            </div>
            <div className="gv-canvas-wrap">
              {decoded && <canvas
                ref={specCanvasRef}
                className="gv-pixel-canvas"
                aria-label="Per-panel 2D-DCT log magnitude spectrum"
              />}
            </div>
            <div className="gv-card-foot">
              This spectrum shows the position channels used for compression. Even a tilted flat panel produces strong coefficients here. The wrinkle diagnostics below remove the panel’s placement.
            </div>
          </article>
        </section>

        <section className="gv-controls" aria-label="Codec controls and live measurements">
          <div className="gv-panel">
            <h2>Live Codec, Shader &amp; Trap Controls</h2>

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

            <div className="gv-group" role="group" aria-label="Atlas size" style={{ marginBottom: 10 }}>
              <span className="gv-label">Atlas size</span>
              {[64, 96, 128].map(side => (
                <button key={side} type="button" className="gv-btn" aria-pressed={atlasSide === side} onClick={() => setAtlasSide(side)}>
                  {side}×{side}
                </button>
              ))}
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
              <button
                type="button"
                className="gv-btn"
                aria-pressed={useWebGpu}
                disabled={webGpuUnsupported}
                onClick={() => {
                  // The heatmap and wireframe are available on the decoded mesh only.
                  setShowHeatmap(false);
                  setShowGhost(false);
                  setUseWebGpu(v => !v);
                }}
              >
                {webGpuUnsupported ? "WebGPU unavailable" : "WebGPU 3W×H shader"}
              </button>
              <button type="button" className="gv-btn" aria-pressed={fabric} onClick={() => {
                setUseWebGpu(false);
                setShowHeatmap(false);
                setShowGhost(false);
                setShowFabric(!fabric);
              }}>
                Fabric finish
              </button>
              <button type="button" className="gv-btn" aria-pressed={showHeatmap} onClick={() => { setUseWebGpu(false); setShowHeatmap(v => !v); }}>
                3D error heatmap
              </button>
              <button type="button" className="gv-btn" aria-pressed={showGhost} onClick={() => { setUseWebGpu(false); setShowGhost(v => !v); }}>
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
                  <small>Extending the cloth surface outside each panel can reduce ringing at curved armholes.</small>
                </span>
              </label>

              <label className="gv-check">
                <input type="checkbox" checked={weldSeams} onChange={e => setWeldSeams(e.target.checked)} />
                <span>
                  <strong>Canonical seam welding</strong>
                  <small>Join seam pairs once their recorded positions are within 1 mm of each other.</small>
                </span>
              </label>

              <label className="gv-check">
                <input type="checkbox" checked={simulate420} onChange={e => setSimulate420(e.target.checked)} />
                <span>
                  <strong>Trap #2: YUV 4:2:0 blur</strong>
                  <small>2×2 chroma subsampling blurs X/Z axes and distorts folded cloth layers.</small>
                </span>
              </label>

              <label className="gv-check">
                <input type="checkbox" checked={injectRinging} onChange={e => setInjectRinging(e.target.checked)} />
                <span>
                  <strong>Inject synthetic ringing</strong>
                  <small>Adds ±16 mm to the current frame only. The previous frame, seam matching, error reference and full-sequence runs use the original recording.</small>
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
                <span>Raw / published .ftxgv</span>
                <strong>{exhibit ? `${(exhibit.rawBytes / 1024).toFixed(0)} / ${asset ? (asset.ftxgvBytes / 1024).toFixed(1) : "—"} KiB` : "—"}</strong>
              </div>
            </div>

            <div className="gv-bench-box">
              <div className="gv-bench-head">
                <strong>Standalone .ftxgv v2 Round-Trip (All {exhibit?.frames.length ?? "—"} Frames + Embedded Flat UVs)</strong>
                <button
                  type="button"
                  className="gv-btn is-accent"
                  disabled={!exhibit || benchRunning}
                  onClick={runLiveSequenceBenchmark}
                >
                  {benchRunning ? "Encoding + Decoding…" : "Run full-sequence round-trip"}
                </button>
              </div>
              {benchError ? <div role="alert">{benchError}</div> : benchResult ? (
                <div>
                  raw {(benchResult.rawBytes / 1024).toFixed(1)} KiB → DPCM {(benchResult.dpcmBytes / 1024).toFixed(1)} KiB →{" "}
                  <strong>ZLIB {(benchResult.deflatedBytes / 1024).toFixed(2)} KiB ({benchResult.ratioVsRaw.toFixed(1)}×)</strong>
                  <br />
                  zeroed temporal DCT deltas: <strong>{benchResult.zeroDeltaPct.toFixed(1)}%</strong> · mean RMS{" "}
                  <strong>{benchResult.meanRmsMm.toFixed(2)} mm</strong> · worst max {benchResult.worstMaxMm.toFixed(2)} mm · seam crack{" "}
                  <strong>{benchResult.worstSeamCrackMm.toFixed(4)} mm</strong> ({benchResult.elapsedMs.toFixed(0)} ms in browser)
                </div>
              ) : (
                <div>
                  Click to encode every frame + quantized flat UVs into a self-contained <code>.ftxgv</code> v2 archive, compress with RFC 1950 ZLIB (<code>CompressionStream(&quot;deflate&quot;)</code>), decode standalone without frame 0, and measure exact mm residuals.
                </div>
              )}
            </div>

            <pre className="gv-cli-snippet">
{`# Export compact .ftxgv archive, 10-bit 3W×H Y4M, or wrinkle diagnostics from any ftx drape / ftx round dir:
ftx viewer rounds/001/sim --export-gv rounds/001/sim/replay.ftxgv --gv-size ${atlasSide}x${atlasSide} --gv-bits ${bits} --gv-cutoff ${freqCutoff} --json
ftx viewer rounds/001/sim --export-y4m cloth_3w_10bit.y4m --gv-size ${atlasSide}x${atlasSide} --gv-fps 30 --json
ftx viewer rounds/001/sim --diagnose-wrinkles --gv-size ${atlasSide}x${atlasSide} --json`}
            </pre>
          </div>
        </section>

        <section className="gv-diag-grid" aria-label="Frequency-domain wrinkle diagnostics and corpus savings">
          <div className="gv-panel">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10, marginBottom: 8 }}>
              <h2 style={{ margin: 0 }}>Wrinkles and ringing</h2>
              {wrinkles && (
                <span className={`gv-badge ${wrinkles.anyRingingOrJitterFlag ? "is-alert" : "is-ok"}`}>
                  {wrinkles.anyRingingOrJitterFlag ? "Ringing / HF Jitter Flagged" : "No high-frequency flag"}
                </span>
              )}
            </div>
            <div className="gv-group" role="group" aria-label="Wrinkle analysis" style={{ marginBottom: 10 }}>
              <button type="button" className="gv-btn" aria-pressed={!inspectDecoded} onClick={() => setInspectDecoded(false)}>Preview input</button>
              <button type="button" className="gv-btn" aria-pressed={inspectDecoded} onClick={() => setInspectDecoded(true)}>Decoded cloth</button>
            </div>
            <p style={{ margin: "0 0 10px", fontSize: 13.5, color: "#414e53", lineHeight: 1.5 }}>
              {inspectDecoded ? "The decoder uses the current settings for every frame. " : "These values describe the cloth before compression. "}
              Each panel’s spectrum shows departures from its best flat placement. λ is the strongest
              wavelength along the pattern. The u/v ratio compares energy along the flat pattern axes,
              which can differ from the grain. Frequency bands use the estimated spacing of the cloth mesh.
              Coarse atlases can miss fine folds. High frequencies can come from folds or numerical artifacts.
            </p>
            {wrinkles && (
              <table className="gv-bench-table" aria-label="Per-panel frequency-domain wrinkle diagnostics">
                <thead>
                  <tr>
                    <th>Panel</th>
                    <th>Low / Mid / High</th>
                    <th>HF %</th>
                    <th>Flicker</th>
                    <th>λ (mm)</th>
                    <th>Aniso u/v</th>
                  </tr>
                </thead>
                <tbody>
                  {wrinkles.panels.map(p => (
                    <tr key={p.panel}>
                      <td>
                        {p.panel}{" "}
                        {(p.numericalRingingSuspect || p.temporalHfJitterSuspect) && (
                          <strong style={{ color: "var(--rust)" }}>!</strong>
                        )}
                      </td>
                      <td>
                        <div className="gv-band-bar" title={`Low ${(p.lowBandFrac * 100).toFixed(1)}% · Mid ${(p.midBandFrac * 100).toFixed(1)}% · High ${(p.highBandFrac * 100).toFixed(1)}%`}>
                          <div className="gv-band-low" style={{ width: `${(p.lowBandFrac * 100).toFixed(1)}%` }} />
                          <div className="gv-band-mid" style={{ width: `${(p.midBandFrac * 100).toFixed(1)}%` }} />
                          <div className="gv-band-high" style={{ width: `${(p.highBandFrac * 100).toFixed(1)}%` }} />
                        </div>
                      </td>
                      <td style={{ color: p.numericalRingingSuspect ? "var(--rust)" : undefined }}>
                        {(p.highBandFrac * 100).toFixed(1)}%
                      </td>
                      <td style={{ color: p.temporalHfJitterSuspect ? "var(--rust)" : undefined }}>
                        {wrinkles.prevFrameIndex === null ? "–" : (p.temporalHfFlicker * 100).toFixed(0) + "%"}
                      </td>
                      <td>{p.dominantWavelengthMm ? p.dominantWavelengthMm.toFixed(0) : "–"}</td>
                      <td>{!p.dominantWavelengthMm ? "–" : p.anisotropyUOverV > 99 ? ">99" : p.anisotropyUOverV.toFixed(2)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </div>

          <div className="gv-panel">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center", gap: 10, marginBottom: 8 }}>
              <h2 style={{ margin: 0 }}>Published recordings {manifest && `(${manifest.totals.exhibitsCount})`}</h2>
              {manifest && (
                <span className="gv-badge is-ok">
                  {(manifest.totals.totalSourceDiskBytes / (1024 * 1024)).toFixed(1)} MiB → {(manifest.totals.totalFtxgvBytes / 1024).toFixed(0)} KiB (-{manifest.totals.diskReductionPct}%)
                </span>
              )}
            </div>
            <p style={{ margin: "0 0 8px", fontSize: 13.5, color: "#414e53", lineHeight: 1.5 }}>
              {manifest ? <>Across the published <code>.ftxgv</code> v2 recordings, the mean RMS error was{" "}
                <strong>{manifest.totals.meanRmsMm.toFixed(2)} mm</strong> and the largest measured seam gap was{" "}
                <strong>{manifest.totals.worstSeamCrackMm.toFixed(4)} mm</strong>.</> : "Recording statistics unavailable."}
            </p>
            {manifest && (
              <div className="gv-manifest-scroll">
                <table className="gv-bench-table" style={{ marginTop: 0 }}>
                  <thead>
                    <tr>
                      <th>Trajectory</th>
                      <th>On-Disk</th>
                      <th>.ftxgv</th>
                      <th>Ratio</th>
                      <th>RMS</th>
                    </tr>
                  </thead>
                  <tbody>
                    {manifest.entries.map(e => (
                      <tr key={e.id}>
                        <td>{e.id}</td>
                        <td>{(e.sourceDiskBytes / 1024).toFixed(0)} KiB</td>
                        <td>{(e.ftxgvBytes / 1024).toFixed(1)} KiB</td>
                        <td>{e.ratioVsDisk}×</td>
                        <td>{e.meanRmsMm.toFixed(2)} mm</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </section>

        <section className="gv-traps" aria-label="Four production traps solved">
          <article className="gv-trap">
            <span>Trap #1 · Precision</span>
            <h3>10/12-bit vs 8-bit steps</h3>
            <p>
              Across a one-metre span, one texel value step is 3.92 mm at 8 bits and 0.24 mm at 12 bits.
              Check the heatmap for the combined error from sampling, filtering and quantization.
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
              Never compress a second normal video. Surface normals are derived directly from decoded vertex neighbors via WGSL 4-neighbor finite differences at zero extra bandwidth.
            </p>
          </article>
        </section>
      </main>
      <SiteFooter />
    </div>
  );
}
