"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import * as T from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { formMaterial, lightStudio, prepareRenderer, shadowFloor } from "../atelier3d/studio";
import { fullControls } from "../atelier3d/viewControls";
import { toThree } from "../doll/form";
import { studio, type StudioShape } from "./ShapeStudio";

/** Exact `ftx-knit-surface/1` payload returned by `ftx.knit_surface_json` (backed by `ftx-drape::knit::mesh_knit_doc`). */
export interface KnitSurfaceData {
  schema: "ftx-knit-surface/1";
  pattern_name: string;
  pattern_sha256: string;
  topology: "panel" | "tube";
  placement: "torso" | "left_sleeve" | "right_sleeve" | "head";
  course_growth_upward: boolean;
  course_range: [number, number];
  wale_range: [number, number];
  wale_pitch_m: number;
  course_height_m: number;
  vertex_count: number;
  triangle_count: number;
  boundary_loop_count: number;
  area_m2: number;
  positions_m: [number, number, number][];
  triangles: [number, number, number][];
  boundary_loops: number[][];
  stitch_ids: number[];
  courses: number[];
  wales: number[];
  kinds: number[];
  contrast: number[];
  scope: string;
  hardware_execution_authorized: boolean;
  physical_knitting_validated: boolean;
  fit_claimed: boolean;
}

/** One precomputed native `ftx-drape::knit::drape_knit_doc` exhibit on the 92 cm public-prior child. */
export interface ChildKnitDrapeCase {
  id: string;
  label: string;
  summary: string;
  pattern_name: string;
  pattern_sha256: string;
  receipt_sha256: string;
  topology: "panel" | "tube";
  placement: string;
  vertices: number;
  triangles: number;
  boundary_loops: number;
  sew_steps_run: number;
  drape_steps_run: number;
  steps_run: number;
  quiet_gravity_steps: number;
  newton_iterations: number;
  unconverged_steps: number;
  max_speed_m_s: number;
  settled: boolean;
  gating: string[];
  material_id: string;
  material_evidence: string;
  material_scope: string;
  native_wall_seconds: number;
  frame_count: number;
  quantum_mm: number;
  /** Byte offsets and element counts inside the accompanying gzipped binary payload. */
  arrays: {
    garment_triangles: { offset: number; count: number };
    garment_kinds: { offset: number; count: number };
    garment_contrast: { offset: number; count: number };
    garment_frames_i16: { offset: number; count: number };
  };
}

export interface ChildKnitDrapeManifest {
  schema: "ftx-knit-child-drape/1";
  wearer: string;
  model_sha256: string;
  arm_abduction_deg: number;
  body_vertices: number;
  body_triangles: number;
  arrays: {
    body_vertices_f32: { offset: number; count: number };
    body_triangles_u32: { offset: number; count: number };
  };
  cases: ChildKnitDrapeCase[];
  scope: string;
  fit_claimed: boolean;
  hardware_execution_authorized: boolean;
  physical_knitting_validated: boolean;
}

const fmt = (n: number, d = 0) => n.toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d });

// Vertex colours matching Shape Studio's stitch legend (sRGB hex converted to Three.js linear space).
const STITCH_HEX: Record<number, string> = {
  0: "#c8b295", // knit (warm oatmeal front-bed wool)
  1: "#9f8465", // purl / back-bed rib (darker rib shadow)
  2: "#a85239", // decrease (terracotta)
  3: "#48745f", // hem cast-on (sage)
  4: "#52896e", // cast-on increase / gap join
  5: "#c47d24", // held gap loop (ochre)
  6: "#475c68", // bind-off (slate)
};
const CONTRAST_HEX = "#235c73"; // deep indigo contrast yarn

function stitchVertexColors(kinds: ArrayLike<number>, contrast: ArrayLike<number>, count: number): Float32Array {
  const palette: Record<number, [number, number, number]> = {};
  const tmp = new T.Color();
  for (const [k, hex] of Object.entries(STITCH_HEX)) {
    tmp.set(hex);
    palette[Number(k)] = [tmp.r, tmp.g, tmp.b];
  }
  tmp.set(CONTRAST_HEX);
  const contrastRgb: [number, number, number] = [tmp.r, tmp.g, tmp.b];
  const fallback = palette[0];
  const colors = new Float32Array(count * 3);
  for (let i = 0; i < count; i++) {
    const rgb = contrast[i] ? contrastRgb : (palette[kinds[i]] ?? fallback);
    colors[i * 3] = rgb[0];
    colors[i * 3 + 1] = rgb[1];
    colors[i * 3 + 2] = rgb[2];
  }
  return colors;
}

const PIECE_VIEWS = {
  "Three-quarter": { yaw: -0.58, lift: 0.24 },
  Front: { yaw: 0, lift: 0.04 },
  Back: { yaw: Math.PI, lift: 0.04 },
  Edge: { yaw: -Math.PI / 2, lift: 0.06 },
} as const;
type PieceView = keyof typeof PIECE_VIEWS;
const PIECE_VIEW_NAMES = Object.keys(PIECE_VIEWS) as PieceView[];

const DRAPE_VIEWS = {
  "Three-quarter": { yaw: -0.68, lift: 0.12 },
  Front: { yaw: 0, lift: 0.06 },
  Side: { yaw: -Math.PI / 2, lift: 0.05 },
  Back: { yaw: Math.PI, lift: 0.08 },
} as const;
type DrapeView = keyof typeof DRAPE_VIEWS;
const DRAPE_VIEW_NAMES = Object.keys(DRAPE_VIEWS) as DrapeView[];

function KnitMeshCanvas({
  surface,
  view,
  showWireframe,
  showBoundary,
  label,
  onRenderMs,
}: {
  surface: KnitSurfaceData;
  view: PieceView;
  showWireframe: boolean;
  showBoundary: boolean;
  label: string;
  onRenderMs?: (ms: number) => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const [webglFailed, setWebglFailed] = useState(false);
  const controlsRef = useRef<{ turn(v: PieceView): void; setOverlays(wire: boolean, bound: boolean): void } | null>(null);
  const viewRef = useRef(view);
  viewRef.current = view;
  const onRenderMsRef = useRef(onRenderMs);
  onRenderMsRef.current = onRenderMs;

  useEffect(() => {
    const container = host.current;
    if (!container) return;
    setWebglFailed(false);
    const t0 = performance.now();
    let renderer: T.WebGLRenderer;
    try {
      renderer = new T.WebGLRenderer({ alpha: true, antialias: true });
    } catch {
      setWebglFailed(true);
      return;
    }
    renderer.setClearColor(0, 0);
    prepareRenderer(renderer);
    const canvas = renderer.domElement;
    canvas.tabIndex = 0;
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", label);
    container.appendChild(canvas);

    const scene = new T.Scene();
    const camera = new T.OrthographicCamera(-0.25, 0.25, 0.25, -0.25, 0.01, 10);
    const orbit = new OrbitControls(camera, canvas);
    orbit.minZoom = 0.5;
    orbit.maxZoom = 8;
    orbit.rotateSpeed = 0.72;
    const light = lightStudio(renderer, scene, "warm");

    const n = surface.positions_m.length;
    const posThree = new Float32Array(n * 3);
    for (let i = 0; i < n; i++) {
      const p = surface.positions_m[i];
      posThree[i * 3] = p[0];
      posThree[i * 3 + 1] = p[2];
      posThree[i * 3 + 2] = -p[1];
    }
    const indices = new Uint32Array(surface.triangles.length * 3);
    for (let i = 0; i < surface.triangles.length; i++) {
      const tri = surface.triangles[i];
      indices[i * 3] = tri[0];
      indices[i * 3 + 1] = tri[1];
      indices[i * 3 + 2] = tri[2];
    }
    const geom = new T.BufferGeometry();
    geom.setAttribute("position", new T.BufferAttribute(posThree, 3));
    geom.setAttribute("color", new T.BufferAttribute(stitchVertexColors(surface.kinds, surface.contrast, n), 3));
    geom.setIndex(new T.BufferAttribute(indices, 1));
    geom.computeVertexNormals();
    geom.computeBoundingBox();

    const mat = new T.MeshPhysicalMaterial({
      vertexColors: true,
      roughness: 0.92,
      metalness: 0,
      sheen: 0.45,
      sheenRoughness: 0.88,
      sheenColor: new T.Color("#f5ece0"),
      side: T.DoubleSide,
      polygonOffset: true,
      polygonOffsetFactor: 2,
      polygonOffsetUnits: 2,
    });
    const mesh = new T.Mesh(geom, mat);
    mesh.castShadow = true;
    mesh.receiveShadow = true;
    scene.add(mesh);

    const wireGeom = new T.WireframeGeometry(geom);
    const wireMat = new T.LineBasicMaterial({ color: 0x3b332b, transparent: true, opacity: 0.28 });
    const wire = new T.LineSegments(wireGeom, wireMat);
    wire.visible = showWireframe;
    scene.add(wire);

    const boundaryGroup = new T.Group();
    const boundaryDisposables: { dispose(): void }[] = [];
    const boundaryMat = new T.LineBasicMaterial({ color: 0x9f3b26 });
    boundaryDisposables.push(boundaryMat);
    for (const loop of surface.boundary_loops) {
      if (loop.length < 2) continue;
      const pts = new Float32Array(loop.length * 3);
      for (let i = 0; i < loop.length; i++) {
        const idx = loop[i];
        pts[i * 3] = posThree[idx * 3];
        pts[i * 3 + 1] = posThree[idx * 3 + 1];
        pts[i * 3 + 2] = posThree[idx * 3 + 2];
      }
      const lineGeom = new T.BufferGeometry();
      lineGeom.setAttribute("position", new T.BufferAttribute(pts, 3));
      boundaryDisposables.push(lineGeom);
      boundaryGroup.add(new T.LineLoop(lineGeom, boundaryMat));
    }
    boundaryGroup.visible = showBoundary;
    scene.add(boundaryGroup);

    const box = geom.boundingBox ?? new T.Box3();
    const centre = box.getCenter(new T.Vector3());
    const size = box.getSize(new T.Vector3());
    const radius = Math.max(size.length() * 0.5, 0.05);
    const floor = shadowFloor(box.min.y - 0.008, 0.2);
    floor.mesh.position.x = centre.x;
    floor.mesh.position.z = centre.z;
    scene.add(floor.mesh);
    light.frame(centre, radius);

    let aspect = 1;
    let lastW = 0;
    let lastH = 0;
    let suppressOrbitDraw = false;
    const draw = () => renderer.render(scene, camera);
    const onOrbitChange = () => {
      if (!suppressOrbitDraw) draw();
    };
    const project = () => {
      const half = Math.max(size.y * 0.6, (Math.max(size.x, size.z) * 0.6) / Math.max(aspect, 0.4), 0.08);
      camera.left = -half * aspect;
      camera.right = half * aspect;
      camera.top = half;
      camera.bottom = -half;
      camera.updateProjectionMatrix();
    };
    const resize = (paint = true) => {
      const w = container.clientWidth;
      const h = container.clientHeight;
      if (!w || !h || (w === lastW && h === lastH)) return;
      lastW = w;
      lastH = h;
      aspect = w / h;
      renderer.setSize(w, h, false);
      project();
      if (paint) draw();
    };
    const turn = (name: PieceView) => {
      const { yaw, lift } = PIECE_VIEWS[name];
      const dist = Math.max(radius * 4, 0.6);
      camera.zoom = 1;
      project();
      orbit.target.copy(centre);
      view3d.retarget(orbit.target);
      camera.position
        .set(dist * Math.sin(yaw) * Math.cos(lift), dist * Math.sin(lift), dist * Math.cos(yaw) * Math.cos(lift))
        .add(centre);
      suppressOrbitDraw = true;
      try {
        orbit.update();
      } finally {
        suppressOrbitDraw = false;
      }
      draw();
    };
    const view3d = fullControls(orbit, canvas, { paint: draw, home: () => turn(viewRef.current) });
    const observer = new ResizeObserver(() => resize(true));
    observer.observe(container);
    orbit.addEventListener("change", onOrbitChange);
    const lost = (e: Event) => {
      e.preventDefault();
      setWebglFailed(true);
    };
    canvas.addEventListener("webglcontextlost", lost);

    resize(false);
    turn(viewRef.current);
    onRenderMsRef.current?.(Math.round((performance.now() - t0) * 10) / 10);

    controlsRef.current = {
      turn,
      setOverlays(w, b) {
        wire.visible = w;
        boundaryGroup.visible = b;
        draw();
      },
    };

    return () => {
      controlsRef.current = null;
      observer.disconnect();
      canvas.removeEventListener("webglcontextlost", lost);
      orbit.removeEventListener("change", onOrbitChange);
      view3d.dispose();
      orbit.dispose();
      light.dispose();
      floor.dispose();
      geom.dispose();
      mat.dispose();
      wireGeom.dispose();
      wireMat.dispose();
      boundaryDisposables.forEach(d => d.dispose());
      renderer.dispose();
      canvas.remove();
    };
  }, [surface, label]);

  useEffect(() => {
    controlsRef.current?.turn(view);
  }, [view]);

  useEffect(() => {
    controlsRef.current?.setOverlays(showWireframe, showBoundary);
  }, [showWireframe, showBoundary]);

  if (webglFailed) {
    return (
      <p className="kn-3d-fallback" role="status">
        WebGL is unavailable in this browser; the stitch-centre mesh counts and intrinsic area remain reported beside this frame.
      </p>
    );
  }
  return <div className="kn-3d-canvas" ref={host} />;
}

/** Interactive 3D continuum surface of whichever knitted piece Shape Studio has on show. */
export function KnitPiece3D({
  baked,
  live,
  edited,
}: {
  baked: KnitSurfaceData | null;
  live: (StudioShape & { key: string }) | null;
  edited: boolean;
}) {
  const [view, setView] = useState<PieceView>("Three-quarter");
  const [showWireframe, setShowWireframe] = useState(false);
  const [showBoundary, setShowBoundary] = useState(true);
  const [renderMs, setRenderMs] = useState<number | null>(null);
  const [liveState, setLiveState] = useState<{
    patternJson: string;
    surface?: KnitSurfaceData;
    ms?: number;
    refusal?: { code: string; message: string };
  } | null>(null);
  const liveStateRef = useRef(liveState);
  liveStateRef.current = liveState;
  const [busyPattern, setBusyPattern] = useState<string | null>(null);
  const askSurface = useMemo(() => studio.latest(), []);

  useEffect(() => {
    if (!live) return;
    if (liveStateRef.current?.patternJson === live.patternJson) {
      setBusyPattern(null);
      return;
    }
    let stale = false;
    setBusyPattern(live.patternJson);
    askSurface("surface", { pattern_json: live.patternJson })
      .then(reply => {
        if (!reply || stale) return;
        setBusyPattern(null);
        if (reply.ok) {
          setLiveState({ patternJson: live.patternJson, surface: reply.result as KnitSurfaceData, ms: reply.ms });
        } else {
          setLiveState({ patternJson: live.patternJson, refusal: { code: reply.code, message: reply.message } });
        }
      })
      .catch(err => {
        if (stale) return;
        setBusyPattern(null);
        setLiveState({
          patternJson: live.patternJson,
          refusal: { code: "worker_error", message: err instanceof Error ? err.message : String(err) },
        });
      });
    return () => {
      stale = true;
    };
  }, [live, askSurface]);

  const activeLive = live && liveState?.patternJson === live.patternJson ? liveState : null;
  const surface = live ? activeLive?.surface ?? null : edited ? null : baked;
  const refusal = live ? activeLive?.refusal ?? null : null;
  const meshing = Boolean(live && busyPattern === live.patternJson);
  const waitingForStudio = edited && !live;
  const name = live?.name ?? (waitingForStudio ? "Current studio shape" : "Sweater front");

  return (
    <div
      className="kn-3d-block"
      data-surface-outcome={refusal ? "refused" : surface ? (live ? "live" : "precomputed") : "pending"}
      data-vertices={surface?.vertex_count}
      data-triangles={surface?.triangle_count}
      data-boundary-loops={surface?.boundary_loop_count}
      data-surface-ms={activeLive?.ms ?? undefined}
    >
      <div className="kn-3d-stage-wrap">
        <div className="kn-3d-toolbar">
          <div className="kn-3d-views" role="group" aria-label="3D piece views">
            {PIECE_VIEW_NAMES.map(v => (
              <button key={v} type="button" aria-pressed={view === v} onClick={() => setView(v)}>
                {v}
              </button>
            ))}
          </div>
          <div className="kn-3d-toggles">
            <label>
              <input type="checkbox" checked={showBoundary} onChange={e => setShowBoundary(e.target.checked)} />
              Boundary loop
            </label>
            <label>
              <input type="checkbox" checked={showWireframe} onChange={e => setShowWireframe(e.target.checked)} />
              Triangles
            </label>
          </div>
        </div>
        {refusal ? (
          <div className="ks-refused kn-3d-refused" role="alert">
            <b>The stitch-centre surface builder refused this shape.</b>
            <p>{refusal.message}</p>
            <small className="ks-mono">{refusal.code}</small>
          </div>
        ) : surface ? (
          <KnitMeshCanvas
            surface={surface}
            view={view}
            showWireframe={showWireframe}
            showBoundary={showBoundary}
            label={`${name} in 3D: ${fmt(surface.vertex_count)} stitch centres, ${fmt(surface.triangle_count)} triangles, ${surface.boundary_loop_count} open boundary ${surface.boundary_loop_count === 1 ? "loop" : "loops"}`}
            onRenderMs={setRenderMs}
          />
        ) : (
          <p className="kn-3d-pending" role="status">
            {meshing
              ? "Building the stitch-centre 3D mesh from the current stitch graph…"
              : waitingForStudio
                ? "Waiting for Shape Studio to accept the current outline."
                : "No knitted surface on show."}
          </p>
        )}
      </div>

      <aside className="kn-3d-facts">
        <h3>{name} — stitch-centre mesh</h3>
        {surface ? (
          <>
            <dl>
              <div>
                <dt>Vertices (source stitches)</dt>
                <dd>{fmt(surface.vertex_count)}</dd>
              </div>
              <div>
                <dt>Manifold triangles</dt>
                <dd>{fmt(surface.triangle_count)}</dd>
              </div>
              <div>
                <dt>Open boundary loops</dt>
                <dd>{fmt(surface.boundary_loop_count)}</dd>
              </div>
              <div>
                <dt>Intrinsic fabric area</dt>
                <dd>{fmt(surface.area_m2 * 1e4, 1)} cm²</dd>
              </div>
              <div>
                <dt>Blocked gauge cell</dt>
                <dd>
                  {fmt(surface.wale_pitch_m * 1000, 2)} × {fmt(surface.course_height_m * 1000, 2)} mm
                </dd>
              </div>
              <div>
                <dt>Browser timing</dt>
                <dd>
                  {activeLive?.ms !== undefined
                    ? `meshed in ${fmt(activeLive.ms)} ms`
                    : "precomputed surface"}
                  {renderMs !== null ? ` · rendered in ${fmt(renderMs, 1)} ms` : ""}
                </dd>
              </div>
            </dl>
            <p className="kn-3d-note">
              Every vertex is one loop centre from <code>ftx-drape::knit::mesh_knit_doc</code>, coloured by stitch type
              and yarn. Open necklines, thumb/prong tops and divided-hem crotches stay true free boundaries (red line);
              no triangle ever spans a gap. This is the piece at rest at its blocked gauge; the drape follows below.
            </p>
          </>
        ) : (
          <p className="kn-3d-note">
            Change a shape in Shape Studio above to mesh its stitch graph live in this tab.
          </p>
        )}
      </aside>
    </div>
  );
}

/** Interactive 3D replay of native `ftx-drape::knit::drape_knit_doc` solver results on the 92 cm reference child. */
export function KnitChildDrape3D({ manifest }: { manifest: ChildKnitDrapeManifest }) {
  const [caseId, setCaseId] = useState(manifest.cases[0]?.id ?? "");
  const active = manifest.cases.find(c => c.id === caseId) ?? manifest.cases[0];
  const [view, setView] = useState<DrapeView>("Three-quarter");
  const [frame, setFrame] = useState(active ? active.frame_count - 1 : 0);
  const [playing, setPlaying] = useState(false);
  const [loadMs, setLoadMs] = useState<number | null>(null);
  const [binaryError, setBinaryError] = useState<string | null>(null);
  const [webglFailed, setWebglFailed] = useState(false);

  const host = useRef<HTMLDivElement>(null);
  const bufferRef = useRef<ArrayBuffer | null>(null);
  const stageRef = useRef<{ show(f: number): void; turn(v: DrapeView): void } | null>(null);
  const viewRef = useRef(view);
  viewRef.current = view;
  const frameRef = useRef(frame);
  frameRef.current = frame;

  useEffect(() => {
    if (active) {
      setPlaying(false);
      setFrame(Math.max(0, active.frame_count - 1));
    }
  }, [active]);

  useEffect(() => {
    if (!playing || !active) return;
    const last = Math.max(0, active.frame_count - 1);
    const id = setInterval(() => {
      setFrame(f => {
        if (f + 1 >= active.frame_count) {
          setPlaying(false);
          return last;
        }
        return f + 1;
      });
    }, 60);
    return () => clearInterval(id);
  }, [playing, active]);

  useEffect(() => {
    if (!active) return;
    const container = host.current;
    if (!container) return;
    setWebglFailed(false);
    setBinaryError(null);
    setLoadMs(null);
    const abort = new AbortController();
    const { signal } = abort;
    let renderer: T.WebGLRenderer;
    try {
      renderer = new T.WebGLRenderer({ alpha: true, antialias: true });
    } catch {
      setWebglFailed(true);
      return;
    }
    renderer.setClearColor(0, 0);
    prepareRenderer(renderer);
    const canvas = renderer.domElement;
    canvas.tabIndex = 0;
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", `${active.label} draped on the 92 cm child body by the solver`);
    container.appendChild(canvas);

    const scene = new T.Scene();
    const camera = new T.OrthographicCamera(-0.4, 0.4, 0.4, -0.4, 0.02, 12);
    const orbit = new OrbitControls(camera, canvas);
    orbit.minZoom = 0.6;
    orbit.maxZoom = 6;
    orbit.rotateSpeed = 0.72;
    const light = lightStudio(renderer, scene, "warm");

    const disposables: { dispose(): void }[] = [];
    let aspect = 1;
    let lastW = 0;
    let lastH = 0;
    let half = 0.48;
    let sceneReady = false;
    let suppressOrbitDraw = false;
    const centre = new T.Vector3(0, 0.55, 0);
    const draw = () => renderer.render(scene, camera);
    const onOrbitChange = () => {
      if (!suppressOrbitDraw && sceneReady) draw();
    };
    const project = () => {
      camera.left = -half * aspect;
      camera.right = half * aspect;
      camera.top = half;
      camera.bottom = -half;
      camera.updateProjectionMatrix();
    };
    const resize = (paint = true) => {
      const w = container.clientWidth;
      const h = container.clientHeight;
      if (!w || !h || (w === lastW && h === lastH)) return;
      lastW = w;
      lastH = h;
      aspect = w / h;
      renderer.setSize(w, h, false);
      project();
      if (paint && sceneReady) draw();
    };
    const turn = (name: DrapeView) => {
      const { yaw, lift } = DRAPE_VIEWS[name];
      camera.zoom = 1;
      project();
      orbit.target.copy(centre);
      view3d.retarget(orbit.target);
      camera.position
        .set(3.2 * Math.sin(yaw) * Math.cos(lift), 3.2 * Math.sin(lift), 3.2 * Math.cos(yaw) * Math.cos(lift))
        .add(centre);
      suppressOrbitDraw = true;
      try {
        orbit.update();
      } finally {
        suppressOrbitDraw = false;
      }
      draw();
    };
    const view3d = fullControls(orbit, canvas, { paint: draw, home: () => turn(viewRef.current) });
    const observer = new ResizeObserver(() => resize(true));
    observer.observe(container);
    orbit.addEventListener("change", onOrbitChange);
    const lost = (e: Event) => {
      e.preventDefault();
      setWebglFailed(true);
    };
    canvas.addEventListener("webglcontextlost", lost);

    const t0 = performance.now();
    const loadData = bufferRef.current
      ? Promise.resolve(bufferRef.current)
      : fetch("/exhibits/knit/drape-child.bin.gz", { signal })
          .then(r => {
            if (!r.ok || !r.body) throw new Error(`HTTP ${r.status}`);
            return new Response(r.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
          })
          .then(buf => {
            bufferRef.current = buf;
            return buf;
          });

    loadData
      .then(buf => {
        if (signal.aborted) return;
        const bodyVertsSrc = new Float32Array(
          buf,
          manifest.arrays.body_vertices_f32.offset,
          manifest.arrays.body_vertices_f32.count,
        );
        const bodyTris = new Uint32Array(
          buf,
          manifest.arrays.body_triangles_u32.offset,
          manifest.arrays.body_triangles_u32.count,
        );
        const bodyGeom = new T.BufferGeometry();
        bodyGeom.setAttribute("position", new T.BufferAttribute(toThree(bodyVertsSrc), 3));
        bodyGeom.setIndex(new T.BufferAttribute(bodyTris, 1));
        bodyGeom.computeVertexNormals();
        bodyGeom.computeBoundingBox();
        const bodyMat = formMaterial("#bfb09a", { inset: 0.002 });
        const bodyMesh = new T.Mesh(bodyGeom, bodyMat);
        bodyMesh.castShadow = true;
        bodyMesh.receiveShadow = true;
        scene.add(bodyMesh);
        disposables.push(bodyGeom, bodyMat);

        const gTris = new Uint32Array(
          buf,
          active.arrays.garment_triangles.offset,
          active.arrays.garment_triangles.count,
        );
        const gKinds = new Uint8Array(buf, active.arrays.garment_kinds.offset, active.arrays.garment_kinds.count);
        const gContrast = new Uint8Array(
          buf,
          active.arrays.garment_contrast.offset,
          active.arrays.garment_contrast.count,
        );
        const gDeltas = new Int16Array(
          buf,
          active.arrays.garment_frames_i16.offset,
          active.arrays.garment_frames_i16.count,
        );

        const n = active.vertices;
        const frameCount = active.frame_count;
        const q = active.quantum_mm / 1000;
        const decoded = new Float32Array(frameCount * n * 3);
        const acc = new Int32Array(n * 3);
        for (let f = 0; f < frameCount; f++) {
          const base = f * n * 3;
          for (let i = 0; i < n * 3; i++) {
            acc[i] += gDeltas[base + i];
            decoded[base + i] = acc[i] * q;
          }
        }

        const clothPos = new Float32Array(n * 3);
        const clothGeom = new T.BufferGeometry();
        clothGeom.setAttribute("position", new T.BufferAttribute(clothPos, 3));
        clothGeom.setAttribute("color", new T.BufferAttribute(stitchVertexColors(gKinds, gContrast, n), 3));
        clothGeom.setIndex(new T.BufferAttribute(gTris, 1));
        const clothMat = new T.MeshPhysicalMaterial({
          vertexColors: true,
          roughness: 0.9,
          metalness: 0,
          sheen: 0.5,
          sheenRoughness: 0.85,
          sheenColor: new T.Color("#f4ead8"),
          side: T.DoubleSide,
        });
        const clothMesh = new T.Mesh(clothGeom, clothMat);
        clothMesh.castShadow = true;
        clothMesh.receiveShadow = true;
        scene.add(clothMesh);
        disposables.push(clothGeom, clothMat);

        const bodyBox = bodyGeom.boundingBox ?? new T.Box3();
        const floor = shadowFloor(bodyBox.min.y - 0.001, 0.24);
        bodyBox.getCenter(centre);
        // Frame torso + garment cleanly while keeping the whole 92 cm child legible.
        const size = bodyBox.getSize(new T.Vector3());
        half = Math.max(size.y * 0.54, 0.32);
        floor.mesh.position.x = centre.x;
        floor.mesh.position.z = centre.z;
        scene.add(floor.mesh);
        disposables.push(floor);
        light.frame(centre, size.length() * 0.5);

        let shownFrame = -1;
        const show = (f: number, paint = true) => {
          const clamped = Math.max(0, Math.min(frameCount - 1, Math.round(f)));
          if (clamped === shownFrame) return;
          shownFrame = clamped;
          toThree(decoded.subarray(clamped * n * 3, (clamped + 1) * n * 3), clothPos);
          (clothGeom.getAttribute("position") as T.BufferAttribute).needsUpdate = true;
          clothGeom.computeVertexNormals();
          if (paint) draw();
        };

        stageRef.current = { show: f => show(f, true), turn };
        sceneReady = true;
        resize(false);
        show(frameRef.current, false);
        turn(viewRef.current);
        setLoadMs(Math.round((performance.now() - t0) * 10) / 10);
      })
      .catch(err => {
        if (!signal.aborted) setBinaryError(err instanceof Error ? err.message : String(err));
      });

    return () => {
      stageRef.current = null;
      abort.abort();
      observer.disconnect();
      canvas.removeEventListener("webglcontextlost", lost);
      orbit.removeEventListener("change", onOrbitChange);
      view3d.dispose();
      orbit.dispose();
      light.dispose();
      disposables.forEach(d => d.dispose());
      renderer.dispose();
      canvas.remove();
    };
  }, [active, manifest]);

  useEffect(() => {
    stageRef.current?.show(frame);
  }, [frame]);

  useEffect(() => {
    stageRef.current?.turn(view);
  }, [view]);

  if (!active) return null;
  const phase = frame === 0 ? "initial placement" : frame <= active.sew_steps_run ? `preparation step ${frame} of ${active.sew_steps_run}` : `gravity step ${frame - active.sew_steps_run} of ${active.drape_steps_run}`;

  return (
    <div
      className="kn-3d-block kn-3d-drape"
      data-drape-case={active.id}
      data-drape-settled={String(active.settled)}
      data-drape-flags={active.gating.join(",")}
      data-drape-load-ms={loadMs ?? undefined}
    >
      <div className="kn-3d-stage-wrap">
        <div className="kn-3d-toolbar">
          <div className="kn-3d-views" role="group" aria-label="Drape garment">
            {manifest.cases.map(c => (
              <button key={c.id} type="button" aria-pressed={c.id === active.id} onClick={() => setCaseId(c.id)}>
                {c.label}
              </button>
            ))}
          </div>
          <div className="kn-3d-views" role="group" aria-label="Drape camera views">
            {DRAPE_VIEW_NAMES.map(v => (
              <button key={v} type="button" aria-pressed={view === v} onClick={() => setView(v)}>
                {v}
              </button>
            ))}
          </div>
        </div>
        {binaryError ? (
          <p className="ks-refused kn-3d-refused" role="alert">
            Could not load the solver drape geometry ({binaryError}).
          </p>
        ) : webglFailed ? (
          <p className="kn-3d-fallback" role="status">
            WebGL is unavailable in this browser; the solver report and drape flags are shown beside this frame.
          </p>
        ) : (
          <div className="kn-3d-canvas kn-3d-canvas-tall" ref={host} />
        )}
        <div className="kn-3d-scrub">
          <button
            type="button"
            onClick={() => {
              if (frame >= active.frame_count - 1) setFrame(0);
              setPlaying(p => !p);
            }}
          >
            {playing ? "Pause" : frame >= active.frame_count - 1 ? "Replay drape" : "Play"}
          </button>
          <input
            type="range"
            min={0}
            max={active.frame_count - 1}
            value={frame}
            aria-label="Solver drape step"
            aria-valuetext={`Frame ${frame} of ${active.frame_count - 1}: ${phase}`}
            onChange={e => {
              setPlaying(false);
              setFrame(Number(e.target.value));
            }}
          />
          <span>
            frame <b>{frame}</b>/{active.frame_count - 1} · {phase}
          </span>
        </div>
      </div>

      <aside className="kn-3d-facts">
        <h3>{active.label} on the {manifest.wearer}</h3>
        <p className="kn-3d-summary">{active.summary}</p>
        <dl>
          <div>
            <dt>Drape gating flags</dt>
            <dd data-flagged={active.gating.length > 0 || undefined}>
              {active.gating.length ? active.gating.join(", ").replaceAll("_", " ") : "none"}
            </dd>
          </div>
          <div>
            <dt>Settled · final speed</dt>
            <dd>
              {active.settled ? "yes" : "no"} · {fmt(active.max_speed_m_s * 1000, 2)} mm/s
            </dd>
          </div>
          <div>
            <dt>Solver steps</dt>
            <dd>
              {active.sew_steps_run} prep + {active.drape_steps_run} gravity ({active.unconverged_steps} unconverged ·{" "}
              {fmt(active.newton_iterations)} Newton iters)
            </dd>
          </div>
          <div>
            <dt>Stitch mesh</dt>
            <dd>
              {fmt(active.vertices)} stitches · {fmt(active.triangles)} triangles · {active.boundary_loops} open{" "}
              {active.boundary_loops === 1 ? "boundary" : "boundaries"}
            </dd>
          </div>
          <div>
            <dt>Material basis</dt>
            <dd>
              {active.material_id} ({active.material_evidence})
            </dd>
          </div>
          <div>
            <dt>Timing</dt>
            <dd>
              solved off-page in {fmt(active.native_wall_seconds, 1)} s
              {loadMs !== null ? ` · browser upload ${fmt(loadMs, 1)} ms` : ""}
            </dd>
          </div>
          <div>
            <dt>Receipt SHA-256</dt>
            <dd className="ks-mono">{active.receipt_sha256.slice(0, 16)}…</dd>
          </div>
        </dl>
        <p className="kn-3d-note">
          Every frame is an accepted state from <code>ftx-drape::knit::drape_knit_doc</code> on the Anny 0.6.1 92 cm
          child ({manifest.arm_abduction_deg}° arms, {active.material_scope}), replayed here at full mesh resolution.
        </p>
      </aside>
    </div>
  );
}
