"use client";

import { useEffect, useRef } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { formMaterial, lightStudio, prepareRenderer, shadowFloor } from "../atelier3d/studio";
import { fullControls } from "../atelier3d/viewControls";
import { dressCloth } from "../atelier3d/garment";
import { makeTrim, matchesTrim, type RecordedTrim } from "../atelier3d/trim";
import { publishedGeometry, publishedIntegrity, replayAsset } from "../replayAsset";
import dolman from "../../public/exhibits/hussar/dolman-summary.json";
import { dolmanCuffs } from "../hussar/cuff";
import { extendFormNeck, insetDisplayForm, type FormSurface } from "../atelier3d/cloth";
import { DEFAULT_MATERIAL, MATERIALS } from "../doll/materials";
import { fabrics, useCoveredDepth, type Fabric } from "../atelier3d/weave";
import { fullFigure, skinMaterial, toThree } from "../doll/form";
import { skinColours, type Finish } from "../doll/figure";
import { dressDetails } from "../sundress/styling";
import { LivePlayback } from "./playback";

const FORM_INSET = 0.0025;

// The live figure: the posing room's child form wearing the bolero (or the adult form in the dolman), posed by dragging
// any limb, the trunk or the neck (the default form ends at the neck), with the garment solved every frame
// on this machine's GPU by vertex block descent on the production cloth energy. The engine (public/live/engine/*.mjs) is plain ES
// modules loaded at run time: WebGPU compute for the cloth (the production solver's membrane and bending
// discretisation, exported by the wasm engine), the form's skeleton and IK in JavaScript, three.js (WebGL) for the
// picture, with the same studio, cloth and form as every other 3D view.

type Vec = [number, number, number];
interface Affine { m: Float64Array; t: Vec }
interface RigSurface { vertices: number; rows: number; k: number; base: Float32Array; tris: Uint32Array; bones: Uint32Array; weights: Float32Array }
interface Rig { bones: { name: string; parent: number; rest: { t: Vec } }[]; surfaces: { collision: RigSurface; display: RigSurface } }
interface Dof { group: string; kind: string; value: number; lo: number; hi: number; index: number }
interface Poser {
  dofs: Dof[];
  grab(bone: number, p: Vec): string[];
  release(): void;
  solve(target: Vec, dt: number): number;
  approach(goal: number[], dt: number): boolean;
  preset(name: string): number[];
  chainFor(bone: number): Dof[];
}
interface Diagnostics { minDistance: number; maxSpeed: number; nonFinite: number; logScale: number[] | null; time: number }
type StrainLocation = { triangle: number; piece?: string };
type Stretch = { max: number; areaP95: number; peak: StrainLocation & { warp: number; weft: number };
  minimum: StrainLocation & { change: number; areaRatio: number } };
type Comparison = { live: Stretch; checked: Stretch };
interface Engine {
  rig: Rig; poser: Poser; substeps: number; dt: number; clothTime: number; frame: number;
  readonly layerOffsetMm: number | null;
  model: { n: number; weld: Uint32Array | null; tris: Uint32Array };
  latest: { positions: Float32Array; frame: number; time: number };
  lost: false | { message: string };
  failure: string | null;
  transforms(): Affine[];
  canStep(): boolean;
  readbacksComplete(): boolean;
  nextFrame(): { positions: Float32Array; frame: number; time: number };
  strain(positions: Float32Array): Stretch;
  crossesHand(positions: Float32Array, transforms: Affine[]): boolean;
  step(transforms: Affine[]): boolean;
  settle(frames?: number, freeFrames?: number, checked?: () => boolean): Promise<Float32Array>;
  syncPositions(x3: Float32Array): void;
  diagnostics(): Promise<Diagnostics>;
  destroy(): void;
}
// WebGPU objects pass through untouched (the site has no @webgpu/types).
type Adapter = { info?: { vendor?: string; architecture?: string } };
interface EngineModule {
  webGpuAdapter(): Promise<Adapter | null>;
  LiveEngine: { create(adapter: Adapter, o: object): Promise<Engine> };
}
interface RigModule { skin(surface: RigSurface, transforms: Affine[]): Float32Array }

export type LiveCloth = { id: string; name: string; header: string; data: string };
export type LiveStatus = {
  phase: "checking" | "loading" | "live" | "unsupported" | "failed";
  finish?: Finish;
  cloths?: LiveCloth[];
  message?: string;
  solver?: "vbd" | "nedo";
  /** Cloth seconds per wall-clock second over the last second (1 = real time). */
  speed?: number;
  /** Distinct simulated frames shown per wall-clock second. */
  fps?: number;
  vertices?: number;
  /** Minimum sampled signed gap to active GPU body planes (mm). */
  clearanceMm?: number;
  layerOffsetMm?: number | null;
  trim?: { cords: number; buttons: number } | null;
  trimError?: string;
  cuffs?: boolean;
  shell?: { reducedVertices: number; collapsedVertices: number; unresolvedPairs: number; unresolvedFormPairs: number; formChecked: boolean };
  adapter?: string;
  grabbing?: string;
  /** The production solver's check of a frozen live pose. */
  check?: { phase: "running" | "done" | "refused" | "error"; line?: string; settled?: boolean; residualN?: number;
    steps?: number; newton?: number; seconds?: number; differenceMm?: number; offending?: number; message?: string;
    unconverged?: number; selfContactMm?: number; flags?: string[]; stretch?: Comparison;
    /** certify's repair moved this many vertices (by up to maxMm) before settling */
    repaired?: { vertices: number; maxMm: number } };
  /** Automatic background refinement of a stationary live GPU pose using the production IPC solver (ftx-wasm). */
  refine?: { phase: "running" | "done" | "skipped"; settled?: boolean; steps?: number; newton?: number;
    seconds?: number; differenceMm?: number; reason?: string; stretch?: Comparison; fromBake?: boolean };
  /** Which cloth is on show: the live one, or the production solver's checked state of the frozen pose. */
  showing?: "live" | "checked";
};
export type LiveCommand = { kind: "preset"; name: string } | { kind: "cloth"; id: string } | { kind: "reset" }
  | { kind: "finish"; finish: Finish }
  | { kind: "check" } | { kind: "resume" } | { kind: "show"; which: "live" | "checked" };

// Both display paths use exactly the same acceptance rule. Test the conversion
// too, since a finite JSON coordinate can overflow the GPU's f32 buffer.
function checkedPose(r: { schema: string; admitted: boolean; settled: boolean; converged: boolean; flags: string[];
  residual_n: number; self_contact_mm: number; cloth: number[] }, live: Float32Array) {
  if (r?.schema !== "ftx-live-certify/1" || r.admitted !== true || !Number.isFinite(r.residual_n) ||
      !Number.isFinite(r.self_contact_mm) || !(r.self_contact_mm > 0) || !Array.isArray(r.flags) ||
      !Array.isArray(r.cloth) || r.cloth.length !== live.length || !r.cloth.every(Number.isFinite)) return null;
  const positions = Float32Array.from(r.cloth);
  if (!positions.every(Number.isFinite)) return null;
  let worst = 0;
  for (let i = 0; i < positions.length; i += 3) {
    worst = Math.max(worst, Math.hypot(positions[i] - live[i], positions[i + 1] - live[i + 1], positions[i + 2] - live[i + 2]));
  }
  return { positions: r.settled === true && r.converged === true && !r.flags.length ? positions : null, differenceMm: 1000 * worst };
}

/** Garments the live figure can wear: their baked directory under /live/, and the look of a cloth not in the posing
 *  room's presets (materials.ts, by cloth id). */
export const LIVE_GARMENTS: Record<string, { dir: string; look?: { look: Fabric; edge: "braid" | "hem" }; mount?: boolean }> = {
  bolero: { dir: "/live/bolero/" },
  // A jacket on a whole form is drawn on a torso mount, like the bolero: the form cut 6 cm below the hem.
  dolman: { dir: "/live/dolman/", look: { look: fabrics.dolmanBlue, edge: "hem" }, mount: true },
  // A dress on the whole woman's form, legs and all, standing on its own feet; its cloths' looks are materials.ts's.
  sundress: { dir: "/live/sundress/" },
  // Gathered trousers with elastic waistband on the whole child form (6° standing hip abduction, standing on its feet).
  trousers: { dir: "/live/trousers/", look: { look: fabrics.navyTwill, edge: "hem" } },
};
const FORM_WORDS: Record<string, string> = {
  bolero: "A child's tailor's form wearing a bolero",
  dolman: "An adult tailor's form wearing a hussar's dolman",
  sundress: "A woman's tailor's form wearing a sundress",
  trousers: "A child's tailor's form wearing gathered trousers",
};
const load = <T,>(url: string): Promise<T> => import(/* webpackIgnore: true */ /* turbopackIgnore: true */ url) as Promise<T>;
// Static engine modules outlive a deployment in the browser cache. A new
// viewer must not call the hand check on an older, wrist-only engine.
const engineUrl = (path: string) => path + "?v=" + encodeURIComponent(publishedIntegrity(path));
const gunzip = async (response: Response) => {
  // SRI admits either the stored gzip or the bytes already decoded by HTTP.
  const bytes = new Uint8Array(await response.arrayBuffer());
  if (bytes[0] !== 31 || bytes[1] !== 139) return bytes;
  return new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
};

// The help line's word for a grabbed bone. The rig's bones are MakeHuman's (finger3-1.L, upperarm02.R, spine03,
// breast.L, oris01, ...); the band of neck under the cap is skinned partly to jaw and face bones, so those read "neck".
function partName(bone: string) {
  const limb: [RegExp, string][] = [[/^(finger|thumb|metacarpal)/, "hand"], [/^wrist/, "wrist"], [/^lowerarm/, "forearm"],
    [/^upperarm/, "upper arm"], [/^(clavicle|shoulder)/, "shoulder"], [/^upperleg/, "thigh"], [/^lowerleg/, "lower leg"], [/^(foot|toe)/, "foot"]];
  const part = limb.find(([re]) => re.test(bone))?.[1];
  if (part) return `${/\.L$/.test(bone) ? "left " : /\.R$/.test(bone) ? "right " : ""}${part}`;
  return /^(spine|breast|pelvis|root)/.test(bone) ? "trunk" : "neck";
}

function neckBasis([a, b, c]: [THREE.Vector3, THREE.Vector3, THREE.Vector3]) {
  const e1 = b.clone().sub(a).normalize();
  const t = c.clone().sub(a);
  const e2 = t.sub(e1.clone().multiplyScalar(e1.dot(t))).normalize();
  const e3 = new THREE.Vector3().crossVectors(e1, e2);
  return new THREE.Matrix4().makeBasis(e1, e2, e3);
}

export default function LiveFigure({ onStatus, command, clothId, garmentId = "bolero", solverMode, autoRefine = true }: {
  onStatus: (s: LiveStatus) => void;
  command: React.MutableRefObject<((c: LiveCommand) => void) | null>;
  clothId: string;
  garmentId?: string;
  solverMode?: "vbd" | "nedo";
  autoRefine?: boolean;
}) {
  const host = useRef<HTMLDivElement>(null);
  const report = useRef(onStatus);
  const autoRefineRef = useRef(autoRefine);
  const onAutoRefineChange = useRef<((enabled: boolean) => void) | null>(null);
  useEffect(() => { report.current = onStatus; }, [onStatus]);
  useEffect(() => {
    autoRefineRef.current = autoRefine;
    onAutoRefineChange.current?.(autoRefine);
  }, [autoRefine]);

  useEffect(() => {
    const surface = host.current;
    if (!surface) return;
    let alive = true;
    const BASE = LIVE_GARMENTS[garmentId]?.dir;
    const downloads = new AbortController();
    const bytes = async (path: string) => {
      try { return await publishedGeometry(path, downloads.signal); }
      catch { throw Error(`Could not load and verify ${path}. Reload to get a matching set of garment files.`); }
    };
    const status: LiveStatus = { phase: "checking" };
    const publish = () => report.current({ ...status });
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "high-performance" });
    } catch {
      Object.assign(status, { phase: "failed", message: "This browser could not start WebGL, which the 3D view needs." });
      publish();
      return;
    }
    const canvas = renderer.domElement;
    canvas.style.cssText = "width:100%;height:100%;display:block;touch-action:none";
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", `${FORM_WORDS[garmentId] ?? FORM_WORDS.bolero}. Drag a hand, an arm, the neck or the chest to pose the form; the garment follows, solved on this computer's graphics card. Drag the background to turn the view.`);
    surface.appendChild(canvas);
    prepareRenderer(renderer);
    renderer.setClearColor(0, 0);
    const scene = new THREE.Scene();
    const studio = lightStudio(renderer, scene, "warm");
    // The key is fixed in world space. Orbiting a held pose can reuse its depth map.
    studio.key.shadow.autoUpdate = false;
    if (garmentId === "dolman") {
      // Match the wardrobe close-up. The ordinary 2.2 mm bias lifts a whole braid off the jacket.
      studio.key.shadow.normalBias = .00055;
      studio.key.shadow.radius = 2;
    }
    const camera = new THREE.PerspectiveCamera(26, 1, 0.05, 20);
    const orbit = new OrbitControls(camera, canvas);
    let redraw = true;
    const invalidateView = () => { redraw = true; };
    const invalidateSurface = () => {
      studio.key.shadow.needsUpdate = true;
      invalidateView();
    };
    orbit.addEventListener("change", invalidateView);
    canvas.addEventListener("webglcontextrestored", invalidateSurface);
    orbit.enableDamping = true;
    orbit.dampingFactor = 0.12;
    orbit.minDistance = 0.45;
    orbit.maxDistance = 9;
    orbit.minPolarAngle = 0.25;
    orbit.maxPolarAngle = 1.75;
    const homeTarget = new THREE.Vector3(0, 0.75, 0);
    // From the target: the posing room's three-quarter view, scaled to the garment (see build).
    const homeOffset = new THREE.Vector3(0.55, 0.1, 1.75);
    const home = () => {
      orbit.target.copy(homeTarget);
      camera.position.copy(homeTarget).add(homeOffset);
      orbit.update();
    };
    home();
    const look = fullControls(orbit, canvas, { home, turnKeys: true });
    // A limb is dragged with one finger, so the figure keeps every touch on the canvas (as in the posing room;
    // fullControls sets pan-y so a finger scrolls the page past ordinary 3D views).
    canvas.style.touchAction = "none";
    // The garment's box (three.js frame) once dressed: the home view fits it across and down the canvas.
    let fitBox: THREE.Box3 | null = null;
    let fullForm: { centreY: number; height: number; width: number } | undefined;
    let viewMoved = false;
    orbit.addEventListener("start", () => { viewMoved = true; });
    const fitHome = () => {
      if (!fitBox) return;
      const size = fitBox.getSize(new THREE.Vector3());
      const tanV = Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)), tanH = tanV * camera.aspect;
      const tall = Math.max(size.y * 1.9, (fullForm?.height ?? 0) * 1.25, 0.55) / 2 / tanV;
      const wide = Math.max(size.x * 1.25, (fullForm?.width ?? 0) * 1.12) / 2 / tanH;
      homeOffset.set(0.55, 0.1, 1.75).normalize().multiplyScalar(Math.max(tall, wide));
      homeTarget.copy(fitBox.getCenter(new THREE.Vector3()));
      homeTarget.y = fullForm?.centreY ?? homeTarget.y - size.y * 0.15;
      look.retarget(homeTarget);
      // A view the visitor has moved stays put, and keeps measuring its reach from the garment, not from where it is.
      if (!viewMoved) { home(); look.setHome(); }
    };
    const resize = () => {
      const w = surface.clientWidth, h = surface.clientHeight;
      if (!w || !h) return;
      renderer.setSize(w, h, false);
      invalidateView();
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      fitHome();
    };
    // Nothing is solved or drawn while the figure is off screen or the tab is hidden (a page can hold it below the fold).
    let onScreen = true;
    const playback = new LivePlayback();
    function pausePlayback() {
      playback.reset();
      if (status.speed !== undefined) {
        status.speed = status.fps = undefined;
        publish();
      }
    }
    const seen = new IntersectionObserver(([entry]) => { onScreen = entry.isIntersecting; wake(); });
    seen.observe(surface);
    const wake = () => {
      if (!alive) return;
      if (!onScreen || document.hidden) return pausePlayback();
      if (engine && raf === 0 && status.phase === "live") raf = requestAnimationFrame(tick);
    };
    document.addEventListener("visibilitychange", wake);
    const observer = new ResizeObserver(resize);
    observer.observe(surface);
    resize();
    const disposables: { dispose(): void }[] = [];

    let engine: Engine | null = null;
    let rigModule: RigModule | null = null;
    let stateHash: string | undefined;
    let sessionUrl = "";
    let integrity: Record<string, string> | undefined;
    let initialChecked: Float32Array | null = null;
    let idleRefined = false;
    let goal: number[] | null = null;
    const history = new Map<number, Affine[]>();  // GPU frame -> bone transforms it was solved with
    let raf = 0;

    (async () => {
      const { webGpuAdapter, LiveEngine } = await load<EngineModule>(engineUrl("/live/engine/live-engine.mjs"));
      rigModule = await load<RigModule>("/live/engine/rig.mjs");
      const adapter = await webGpuAdapter();
      if (!alive) return;
      if (!adapter) {
        Object.assign(status, { phase: "unsupported", message: "This browser has no WebGPU, which the live figure runs on." });
        publish();
        return;
      }
      // Safari gives "apple" for both
      status.adapter = [...new Set([adapter.info?.vendor, adapter.info?.architecture])].filter(Boolean).join(" ") || "WebGPU";
      Object.assign(status, { phase: "loading" });
      publish();
      if (!BASE) throw Error("Unknown live garment.");
      const manifest = await (await bytes(BASE + "manifest.json")).json();
      if (!alive) return;
      if (manifest.garment !== garmentId) throw Error("The saved garment does not match the selection.");
      status.cloths = manifest.cloths;
      publish();
      const cloth = manifest.cloths.find((c: LiveCloth) => c.id === clothId);
      if (!cloth) throw Error("The selected fabric is unavailable for this garment.");
      // The optional recording of button and braid positions must never delay the solver.
      const marks = garmentId === "dolman" ? replayAsset("/exhibits/hussar/dolman.json", dolman.layoutIntegrity)
        .then(r => r.json() as Promise<RecordedTrim>).catch(() => null) : null;
      const [formHeader, formBin, garmentHeader, garmentBin] = await Promise.all([
        bytes(BASE + manifest.form.header).then(r => r.json()),
        bytes(BASE + manifest.form.data).then(gunzip),
        bytes(BASE + cloth.header).then(r => r.json()),
        bytes(BASE + cloth.data).then(async r => new Uint8Array(await r.arrayBuffer())),
      ]);
      if (!alive) return;
      // Explicit solverMode prop takes precedence; otherwise ?solver=nedo runs the neural optimizer
      const nedo = solverMode ? solverMode === "nedo" : new URLSearchParams(location.search).get("solver") === "nedo";
      const weights = nedo ? await (await bytes("/live/nedo-2026-12-05.ftxnedo")).arrayBuffer() : undefined;
      if (!alive) return;
      engine = await LiveEngine.create(adapter, { solver: nedo ? "nedo" : "vbd", weights,
        body: { header: formHeader, bin: formBin }, garment: { header: garmentHeader, bin: garmentBin } });
      if (!alive) { engine.destroy(); return; }
      stateHash = garmentHeader.source?.session?.state_sha256;
      const session = garmentHeader.source?.session;
      if (session) {
        sessionUrl = BASE + cloth.header;
        integrity = Object.fromEntries([cloth.header, session.form_header, session.form_data, session.pattern, session.state]
          .map(name => {
            const path = new URL(name, location.origin + sessionUrl).pathname;
            return [path, publishedIntegrity(path)];
          }));
      }
      // Both solvers start at the saved pose. On a slow GPU the worker can
      // finish first. Don't write to buffers still used by the warm-up.
      if (sessionUrl && autoRefineRef.current) requestRefinement(true);
      let interrupted = false;
      let settled = await engine.settle(undefined, undefined, () => (interrupted = initialChecked !== null));
      if (!alive) return;  // the effect's cleanup destroyed it
      if (interrupted && !initialChecked) {
        // Refinement was switched off during the final readback.
        settled = await engine.settle();
        if (!alive) return;
      }
      if (initialChecked) {
        engine.syncPositions(initialChecked);
        idleRefined = true;
      }
      history.set(engine.latest.frame, engine.transforms());
      build(formHeader, garmentHeader, garmentBin, cloth.id, initialChecked ?? settled, marks);
      initialChecked = null;
      Object.assign(status, { phase: "live", solver: nedo ? "nedo" : "vbd", vertices: engine.model.n,
        layerOffsetMm: engine.layerOffsetMm });
      publish();
      // End-to-end tests (?debug): where a bone's head is on the canvas, in CSS pixels.
      if (new URLSearchParams(location.search).has("debug")) {
        (window as unknown as { __ftxLive: object }).__ftxLive = {
          screenOf: (name: string) => {
            if (!engine || !rigModule) return null;
            const j = engine.rig.bones.findIndex(b => b.name === name);
            if (j < 0) return null;
            const t = (drawnTransforms ?? engine.transforms())[j];
            // the bone's head in the posed world: T_j applied to its rest head (rest translation)
            const rest = engine.rig.bones[j].rest.t;
            const m = t.m;
            const w = [m[0] * rest[0] + m[1] * rest[1] + m[2] * rest[2] + t.t[0], m[3] * rest[0] + m[4] * rest[1] + m[5] * rest[2] + t.t[1],
              m[6] * rest[0] + m[7] * rest[1] + m[8] * rest[2] + t.t[2]];
            const v = new THREE.Vector3(w[0], w[2], -w[1]).project(camera);
            const r = canvas.getBoundingClientRect();
            return { x: r.left + (v.x + 1) / 2 * r.width, y: r.top + (1 - v.y) / 2 * r.height };
          },
          values: () => engine?.poser.dofs.map(d => [`${d.group}.${d.kind}`, d.value]),
          display: () => ({ frame: drawnFrame, cloth: drawnCloth?.slice(), clothId, alive, draws: renderer.info.render.frame,
            figureTriangles: ((figure?.visible ? figure : bodyMesh)?.geometry.index?.count ?? 0) / 3,
            formChecked: garment?.shell.clearance.formChecked }),
        };
      }
      raf = requestAnimationFrame(tick);
    })().catch(error => {
      if (!alive) return;
      Object.assign(status, { phase: "failed", message: String(error?.message ?? error) });
      publish();
    });

    // ---- the form, its cap and stand, and the garment -------------------------------------------------------------
    let bodyGeometry: THREE.BufferGeometry | null = null, bodyMesh: THREE.Mesh | null = null;
    let figure: THREE.Mesh<THREE.BufferGeometry, THREE.MeshPhysicalMaterial> | undefined;
    let finishFigure: ((finish: Finish) => void) | undefined;
    let poseFigure: (() => void) | undefined;
    let displayRows: Float32Array = new Float32Array(0);
    let dominant = new Uint32Array(0);
    let garment: ReturnType<typeof dressCloth> | null = null;
    let trim: ReturnType<typeof makeTrim> | undefined;
    let meshOf: Uint32Array | null = null;       // display mesh vertex -> solver vertex
    let meshPoints = new Float32Array(0);
    let capRig: { cap: THREE.Mesh; ring: number[]; top: Float32Array; idx: [number, number, number]; restBasis: THREE.Matrix4; restCentroid: THREE.Vector3; restPosition: THREE.Vector3 } | null = null;
    // The pose frozen for a check; `id` matches the worker's replies to this check (an older one's are ignored).
    let frozen: { id: number; frame: number; live: Float32Array; transforms: Affine[]; checked: Float32Array | null;
      previousRefine?: LiveStatus["refine"] } | null = null;
    let checks = 0;
    let checker: Worker | null = null;
    let clothColour = "#2f5d3a";
    // The worker checks an endpoint. Interpolating between two clear states can push a
    // fold through the next layer, especially when a drag interrupts the transition.
    let refineEpoch = 0;
    let refinePending = false;
    let refineDirty = true;
    let idleSince = performance.now();
    let lastPoseFrame = -1;
    let refineStartCloth: Float32Array | null = null;
    let refineTransforms: Affine[] | null = null;
    let hasPosed = false;
    let drawnTransforms: Affine[] | undefined;
    let drawnSource: Float32Array | undefined;
    let drawnCloth: Float32Array | undefined;
    let displayedForm: FormSurface | undefined;
    let figureSurface: FormSurface | undefined;
    let drawnFrame = -2;
    let pieceAt = (_triangle: number): string | undefined => undefined;

    function locateStrain(s: Stretch) {
      s.peak.piece = pieceAt(s.peak.triangle);
      s.minimum.piece = pieceAt(s.minimum.triangle);
    }

    function compare(live: Float32Array, checked: Float32Array): Comparison | undefined {
      if (!engine) return;
      try {
        const before = engine.strain(live), after = engine.strain(checked);
        locateStrain(before);
        locateStrain(after);
        return { live: before, checked: after };
      } catch {
        // A collapsed face cannot have a finite pair of principal log strains.
        return;
      }
    }

    // certify() runs synchronously in WASM. Dropping the eventual message
    // alone would block the next pose check behind an obsolete solve.
    function stopChecker() {
      checker?.terminate();
      checker = null;
    }

    function invalidateRefine(markDirty = true) {
      if (refinePending) stopChecker();
      initialChecked = null;
      refineEpoch++;
      refinePending = false;
      refineStartCloth = null;
      refineTransforms = null;
      if (markDirty) refineDirty = true;
      idleRefined = false;
      idleSince = performance.now();
      if (status.refine) {
        status.refine = undefined;
        publish();
      }
    }

    onAutoRefineChange.current = (enabled: boolean) => {
      if (!alive) return;
      if (!enabled) {
        invalidateRefine(false);
      } else {
        refineDirty = true;
        idleRefined = false;
        idleSince = performance.now();
        if (sessionUrl) ensureWorker().postMessage({ type: "warmup", header: sessionUrl, integrity });
      }
    };

    function writeClothPoints(x: Float32Array) {
      if (!garment) return;
      if (meshOf) {
        for (let i = 0; i < meshOf.length; i++) {
          const s = meshOf[i];
          meshPoints[3 * i] = x[3 * s];
          meshPoints[3 * i + 1] = x[3 * s + 2];
          meshPoints[3 * i + 2] = -x[3 * s + 1];
        }
      } else {
        toThree(x, meshPoints);
      }
      garment.update(meshPoints);
      trim?.update(garment.shell);
      const { reducedVertices, collapsedVertices, unresolvedPairs, unresolvedFormPairs, formChecked } = garment.shell.clearance;
      const old = status.shell;
      if (!old || old.reducedVertices !== reducedVertices || old.collapsedVertices !== collapsedVertices || old.unresolvedPairs !== unresolvedPairs ||
          old.unresolvedFormPairs !== unresolvedFormPairs || old.formChecked !== formChecked) {
        status.shell = { reducedVertices, collapsedVertices, unresolvedPairs, unresolvedFormPairs, formChecked };
        if (status.phase === "live") publish();
      }
    }

    function build(formHeader: { floor_mm: number; trunk_cut_above_floor_mm?: number; landmarks: { torso: { snp: number } } },
      garmentHeader: { arrays: Record<string, { offset: number; count: number }>; display: { pieces: { id: string; first: number; end: number }[]; seams: { id: string; side_a: number[]; side_b: number[] }[]; mesh_vertices: number }; source?: { pc2_sha256?: string } },
      garmentBin: Uint8Array, clothIdNow: string, settled: Float32Array, marks: Promise<RecordedTrim | null> | null) {
      if (!engine) return;
      idleSince = performance.now();
      const display = engine.rig.surfaces.display;
      // each display vertex's dominant bone: what a pointer on it grabs
      dominant = new Uint32Array(display.vertices);
      let jawY = Infinity;
      for (let v = 0; v < display.vertices; v++) {
        let best = 0;
        for (let s = 1; s < display.k; s++) if (display.weights[v * display.k + s] > display.weights[v * display.k + best]) best = s;
        dominant[v] = display.bones[v * display.k + best];
        if (engine.rig.bones[dominant[v]].name === "jaw") jawY = Math.min(jawY, display.base[3*v+2]);
      }
      const isArm = (v: number) => /arm|wrist|metacarpal|finger|thumb|hand|clavicle|shoulder/.test(engine!.rig.bones[dominant[v]].name);
      bodyGeometry = new THREE.BufferGeometry();
      const floorY = formHeader.floor_mm / 1000, neckY = floorY + (formHeader.landmarks.torso.snp + 30) / 1000;
      const base = toThree(display.base), at = new THREE.BufferAttribute(base, 3);
      const neckCut = Math.min(neckY, jawY);
      const head = (v: number) => !isArm(v) && at.getY(v) >= neckCut;
      // Torso mount for an upper garment on a whole form: the hem's lowest point (three.js y) less 6 cm.
      let mountY = -Infinity;
      if (LIVE_GARMENTS[garmentId]?.mount) {
        const g = garmentHeader.arrays.mesh_xyz;
        const xyz = new Float32Array(garmentBin.buffer as ArrayBuffer, garmentBin.byteOffset + g.offset, g.count);
        let low = Infinity;
        for (let i = 2; i < xyz.length; i += 3) low = Math.min(low, xyz[i]);
        mountY = low - 0.06;
      }
      const below = (v: number) => !isArm(v) && at.getY(v) < mountY;
      const kept: number[] = [];
      for (let t = 0; t < display.tris.length; t += 3) {
        const [a, b, c] = [display.tris[t], display.tris[t + 1], display.tris[t + 2]];
        if (!(head(a) || head(b) || head(c) || below(a) || below(b) || below(c))) kept.push(a, b, c);
      }
      const bodyIndexCount = kept.length;
      const { neck, ring, rest } = extendFormNeck(base, kept, neckCut, neckY, garmentId === "dolman");
      bodyGeometry.setAttribute("position", new THREE.BufferAttribute(rest, 3));
      bodyGeometry.setIndex(kept);
      bodyGeometry.computeVertexNormals();
      const plaster = formMaterial();
      useCoveredDepth(plaster);
      bodyMesh = new THREE.Mesh(bodyGeometry, plaster);
      bodyMesh.castShadow = bodyMesh.receiveShadow = true;
      scene.add(bodyMesh);
      disposables.push(bodyGeometry, plaster);
      // The neck cap, riding on the neck ring as the trunk and neck move.
      const box = new THREE.Box3().setFromBufferAttribute(at);
      box.max.y = Math.min(box.max.y, neckY);
      const walnut = new THREE.MeshStandardMaterial({ color: "#4a3a31", roughness: 0.5 });
      disposables.push(walnut);
      if (!neck.isEmpty()) {
        const cap = new THREE.Mesh(new THREE.CylinderGeometry(1, 1.04, 0.017, 64), walnut);
        const size = neck.getSize(new THREE.Vector3()), mid = neck.getCenter(new THREE.Vector3());
        cap.scale.set(size.x / 2 * 1.05, 1, size.z / 2 * 1.05);
        cap.position.set(mid.x, neckY + 0.0045, mid.z);
        cap.castShadow = cap.receiveShadow = true;
        scene.add(cap);
        disposables.push(cap.geometry);
        const p = (v: number) => new THREE.Vector3().fromBufferAttribute(at, v);
        const pick = (score: (q: THREE.Vector3) => number) => ring.reduce((best, v) => (score(p(v)) > score(p(best)) ? v : best), ring[0]);
        const idx: [number, number, number] = [pick(q => -q.x), pick(q => q.x), pick(q => q.z)];
        const centroid = ring.reduce((s, v) => s.add(p(v)), new THREE.Vector3()).multiplyScalar(1 / ring.length);
        capRig = { cap, ring, top: rest.slice(base.length), idx, restBasis: neckBasis(idx.map(p) as [THREE.Vector3, THREE.Vector3, THREE.Vector3]), restCentroid: centroid, restPosition: cap.position.clone() };
      }
      // Save the unmodified cap ring first. Each skin update writes both
      // the original vertices and that ring before applying the inset.
      displayedForm = insetDisplayForm(bodyGeometry, FORM_INSET, ring);
      const cutMm = formHeader.trunk_cut_above_floor_mm;
      const cutY = Number.isFinite(mountY) ? mountY : cutMm == null ? box.min.y : floorY + cutMm / 1000;
      if (Number.isFinite(mountY)) {
        // close the cut with a turned plate, as the baked upper forms are closed
        // the open edge: edges of the kept triangles used once, on the trunk, near the cut
        const uses = new Map<number, number>();
        const n = at.count;
        for (let t = 0; t < bodyIndexCount; t += 3) for (let k = 0; k < 3; k++) {
          const a = kept[t + k], b = kept[t + (k + 1) % 3], key = Math.min(a, b) * n + Math.max(a, b);
          uses.set(key, (uses.get(key) ?? 0) + 1);
        }
        const ring = new THREE.Box3();
        for (const [key, count] of uses) {
          if (count !== 1) continue;
          for (const v of [Math.floor(key / n), key % n]) {
            if (!isArm(v) && at.getY(v) < mountY + 0.08) ring.expandByPoint(new THREE.Vector3().fromBufferAttribute(at, v));
          }
        }
        if (!ring.isEmpty()) {
          const rs = ring.getSize(new THREE.Vector3()), rc = ring.getCenter(new THREE.Vector3());
          const height = rs.y + 0.012;
          const plate = new THREE.Mesh(new THREE.CylinderGeometry(1, 0.97, height, 64), walnut);
          plate.scale.set(rs.x / 2 * 1.1, 1, rs.z / 2 * 1.1);
          plate.position.set(rc.x, ring.min.y - 0.006 + height / 2, rc.z);
          plate.castShadow = plate.receiveShadow = true;
          scene.add(plate);
          disposables.push(plate.geometry);
        }
      }
      const centre = box.getCenter(new THREE.Vector3());
      const brass = new THREE.MeshStandardMaterial({ color: "#a08255", metalness: 0.5, roughness: 0.42 });
      const lacquer = new THREE.MeshStandardMaterial({ color: "#423b34", roughness: 0.52 });
      // A cut form stands on a pole and foot; a whole form (the sundress's) stands on its own feet.
      if (cutY - floorY > 0.05) {
        const pole = new THREE.Mesh(new THREE.CylinderGeometry(0.014, 0.016, cutY - floorY, 48), brass);
        pole.position.set(centre.x, (cutY + floorY) / 2, centre.z);
        const foot = new THREE.Mesh(new THREE.CylinderGeometry(0.1, 0.11, 0.014, 80), lacquer);
        foot.position.set(centre.x, floorY + 0.007, centre.z);
        for (const mesh of [pole, foot]) { mesh.castShadow = mesh.receiveShadow = true; scene.add(mesh); disposables.push(mesh.geometry); }
      }
      disposables.push(brass, lacquer);
      const floor = shadowFloor(floorY, 0.22);
      scene.add(floor.mesh);
      disposables.push(floor);
      studio.frame(new THREE.Vector3(centre.x, (box.max.y + floorY) / 2, centre.z), Math.max(0.5, (box.max.y - floorY) * 0.7));

      // The garment, dressed as in the posing room: the session's mesh, its flat pattern and seams.
      const arr = (name: string, T: Float32ArrayConstructor | Uint32ArrayConstructor) => {
        const a = garmentHeader.arrays[name];
        return new T(garmentBin.buffer as ArrayBuffer, garmentBin.byteOffset + a.offset, a.count);
      };
      const meshXyz = arr("mesh_xyz", Float32Array) as Float32Array;
      const meshTris = arr("mesh_triangles", Uint32Array) as Uint32Array;
      const flat = arr("mesh_pattern_mm", Float32Array) as Float32Array;
      const m = garmentHeader.display.mesh_vertices;
      meshOf = engine.model.weld && engine.model.weld.length === m ? engine.model.weld : null;
      if (!meshOf && m !== engine.model.n) throw new Error(`garment mesh (${m}) and solver (${engine.model.n}) vertices do not correspond`);
      // The panel ranges index the display mesh, before welding. Only name
      // a panel when the face order agrees with the solver's export.
      const solverTris = engine.model.tris;
      if (meshTris.length === solverTris.length && meshTris.every((v, i) => (meshOf?.[v] ?? v) === solverTris[i])) {
        pieceAt = triangle => {
          const v = meshTris[3 * triangle];
          return garmentHeader.display.pieces.find(p => v >= p.first && v < p.end)?.id;
        };
        if (status.refine?.stretch) for (const s of Object.values(status.refine.stretch)) locateStrain(s);
      }
      meshPoints = new Float32Array(3 * m);
      const material = garmentId === "sundress" && clothIdNow === "shirting"
        ? { look: fabrics.sprigCotton, edge: "hem" as const }
        : LIVE_GARMENTS[garmentId]?.look ?? MATERIALS.find(x => x.id === clothIdNow) ?? DEFAULT_MATERIAL;
      clothColour = material.look.colour;
      const sewn = toThree(meshXyz);
      const pattern = Float32Array.from(flat, v => v / 1000);
      const { pieces, seams } = garmentHeader.display;
      const panels = Object.fromEntries(pieces.map(p => [p.id, [p.first, p.end] as [number, number]]));
      const matchingDolman = garmentId === "dolman" && garmentHeader.source?.pc2_sha256 === dolman.sourcePc2Sha256;
      const cuffs = matchingDolman ? dolmanCuffs(pattern, panels, Object.fromEntries(seams.map(s => [s.id,s]))) : undefined;
      garment = dressCloth({
        vertices: m, triangles: meshTris,
        weld: meshOf ?? undefined, seams, panels,
      }, pattern, material.look, {
        sewn,
        cuffs,
        boundOpening: matchingDolman ? seams.find(s => s.id === "dolman_front_closure") : undefined,
        edge: material.edge ?? "braid",
        roundOutline: true,
        form: () => figure?.visible ? figureSurface : displayedForm,
      });
      garment.tintAmount.value = 0;
      if (marks) {
        status.cuffs = !!cuffs;
        void marks.then(pack => {
          if (!alive || !garment || status.phase !== "live") return;
          if (pack && matchingDolman &&
              matchesTrim(pack, dolman.sourcePc2Sha256, meshTris, garmentHeader.display)) {
            const attached = makeTrim(pack, sewn, { wardrobe: true });
            disposables.push(attached);
            attached.colour();
            // A pose change or IPC refinement may already have replaced the opening.
            attached.update(garment.shell);
            scene.add(attached.group);
            trim = attached;
            invalidateSurface();
            status.trim = { cords: pack.cords.length, buttons: pack.buttons.length };
          } else status.trim = null;
          publish();
        }).catch(error => {
          if (!alive) return;
          status.trim = null;
          status.trimError = String(error?.message ?? error);
          publish();
        });
      }
      writeClothPoints(settled);
      // Frame the settled garment, with room for raised arms, across and down whatever shape the canvas has (fitHome).
      fitBox = new THREE.Box3().setFromArray(meshPoints);
      // The waist is a poor centre for a full figure. Keep the neck cap,
      // feet and hands inside the stage and clear of its controls.
      if (garmentId === "sundress" || garmentId === "trousers") {
        fullForm = { centreY: (floorY + neckY) / 2, height: neckY - floorY, width: box.max.x - box.min.x };
      }
      if (garmentId === "sundress") {
        // Only the display shell checks clearance against the selected finish.
        // The GPU and production solver keep their original contact surface.
        const { geometry: surface, pose } = fullFigure(display, engine.rig.bones, neckCut);
        figureSurface = { points: surface.attributes.position.array as Float32Array, triangles: display.tris };
        const skin = skinMaterial();
        useCoveredDepth(skin);
        figure = new THREE.Mesh(surface, skin);
        figure.castShadow = figure.receiveShadow = true;
        figure.visible = false;
        scene.add(figure);
        disposables.push(surface, skin);
        const top = new THREE.Box3().setFromBufferAttribute(at).max.y;
        let details: ReturnType<typeof dressDetails> | undefined;
        poseFigure = () => {
          if (!figure?.visible || !displayedForm) return;
          pose(displayRows.length ? displayRows : display.base, displayedForm.points);
          if (!details) {
            details = dressDetails(figure, invalidateSurface);
            disposables.push(details);
          }
          details.pose();
        };
        status.finish = "Linen";
        finishFigure = finish => {
          if (!figure || !bodyMesh || status.finish === finish) return;
          status.finish = finish;
          const changedSurface = figure.visible !== (finish !== "Linen");
          figure.visible = finish !== "Linen";
          bodyMesh.visible = !figure.visible;
          if (capRig) capRig.cap.visible = bodyMesh.visible;
          if (finish !== "Linen") skin.color.set(skinColours[finish]);
          const high = figure.visible ? top : neckY;
          fullForm = { centreY: (floorY + high) / 2, height: high - floorY, width: box.max.x - box.min.x };
          if (changedSurface) {
            poseFigure?.();
            writeClothPoints(drawnCloth ?? settled);
            fitHome();
          }
          invalidateSurface();
          publish();
        };
      }
      fitHome();
      scene.add(garment.mesh);
    }

    // ---- posing -------------------------------------------------------------------------------------------------
    const pointer = new THREE.Vector2(), ray = new THREE.Raycaster(), plane = new THREE.Plane();
    let drag: { id: number; x: number; y: number; target: Vec; pending: boolean; released: boolean } | null = null;
    const toFtx = (p: THREE.Vector3): Vec => [p.x, -p.z, p.y];
    const aim = (event: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      pointer.set(((event.clientX - rect.left) / rect.width) * 2 - 1, -((event.clientY - rect.top) / rect.height) * 2 + 1);
      ray.setFromCamera(pointer, camera);
    };
    // A frozen pose (being checked) is not posed: a press on it turns the view like one on the background.
    const grabbable = (event: PointerEvent) => {
      if (!engine || !bodyMesh || !bodyGeometry || frozen) return null;
      aim(event);
      const target = figure?.visible ? figure : bodyMesh;
      const hit = ray.intersectObject(target, false)[0];
      if (!hit || hit.faceIndex == null || !hit.face) return null;
      const { a, b, c } = hit.face;
      const pos = target.geometry.getAttribute("position") as THREE.BufferAttribute;
      const near = [a, b, c].reduce((best, v) => (hit.point.distanceToSquared(new THREE.Vector3().fromBufferAttribute(pos, v))
        < hit.point.distanceToSquared(new THREE.Vector3().fromBufferAttribute(pos, best)) ? v : best), a);
      const bone = dominant[near < dominant.length ? near : capRig!.ring[near - dominant.length]];
      const name = engine.rig.bones[bone].name;
      if (/^(root|pelvis)/.test(name) || engine.poser.chainFor(bone).length === 0) return null;
      return { bone, name, point: hit.point.clone() };
    };
    const down = (event: PointerEvent) => {
      if (event.button !== 0 || !event.isPrimary || !engine || (drag && !drag.released)) return;
      const g = grabbable(event);
      if (!g) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      canvas.setPointerCapture(event.pointerId);
      orbit.enabled = false;
      goal = null;
      hasPosed = true;
      invalidateRefine(true);
      plane.setFromNormalAndCoplanarPoint(camera.getWorldDirection(new THREE.Vector3()).negate(), g.point);
      engine.poser.grab(g.bone, toFtx(g.point));
      drag = { id: event.pointerId, x: event.clientX, y: event.clientY, target: toFtx(g.point), pending: false, released: false };
      status.grabbing = partName(g.name);
      publish();
    };
    const move = (event: PointerEvent) => {
      if (!drag || drag.released) {
        canvas.style.cursor = grabbable(event) ? "grab" : "";
        return;
      }
      if (drag.id !== event.pointerId || (drag.x === event.clientX && drag.y === event.clientY)) return;
      aim(event);
      const p = ray.ray.intersectPlane(plane, new THREE.Vector3());
      if (p) {
        drag.x = event.clientX;
        drag.y = event.clientY;
        drag.target = toFtx(p);
        drag.pending = true;
      }
      canvas.style.cursor = "grabbing";
    };
    function finishDrag(keepPending = false) {
      if (!drag) return;
      const { id, released } = drag;
      if (keepPending && drag.pending) drag.released = true;
      else {
        drag = null;
        engine?.poser.release();
      }
      if (released) return;
      orbit.enabled = true;
      idleSince = performance.now();
      if (canvas.hasPointerCapture(id)) canvas.releasePointerCapture(id);
      canvas.style.cursor = "";
      status.grabbing = undefined;
      publish();
    }
    const up = (event: PointerEvent) => {
      if (!drag || drag.released || drag.id !== event.pointerId) return;
      // A whole flick can land between two free GPU slots. Keep only the
      // last unsolved point for one speed-limited step, never a cancelled grab.
      if (event.type === "pointerup") move(event);
      finishDrag(event.type === "pointerup");
    };
    canvas.addEventListener("pointerdown", down, { capture: true });
    canvas.addEventListener("pointermove", move);
    canvas.addEventListener("pointerup", up);
    canvas.addEventListener("pointercancel", up);
    canvas.addEventListener("lostpointercapture", up);

    command.current = (c: LiveCommand) => {
      if (!engine) return;
      if (c.kind === "finish") finishFigure?.(c.finish);
      if (c.kind === "preset" || c.kind === "reset") {
        finishDrag();
        resume();
        hasPosed = true;
        invalidateRefine(true);
        goal = engine.poser.preset(c.kind === "reset" ? "rest" : c.name);
      }
      if (c.kind === "check") check();
      if (c.kind === "resume") resume();
      if (c.kind === "show" && frozen?.checked) { status.showing = c.which; publish(); }
    };

    // The production solver's refusal (certify's `refusal.check`), in words.
    function refusalWords(r: { refusal: { check?: string; message?: string }; counts?: Record<string, number> }) {
      const n = r.counts ?? {};
      switch (r.refusal.check) {
        case "body_crossing": return `the cloth crosses the form (${(n.crossing_cloth_edges ?? 0) + (n.pierced_cloth_triangles ?? 0) + (n.inside_body ?? 0)} places, shown in rust).`;
        case "body_offset": return `the cloth comes closer to the form than the solver's clearance at ${n.within_offset ?? "some"} places, shown in rust.`;
        case "self_contact": return "the cloth layers cross or lack the required clearance.";
        case "body_surface": return "the form's surface crosses itself in this pose.";
        default: return (r.refusal.message ?? "the state was not admitted.").replace(/\s*\([A-Za-z]+ \{[^)]*\}\)/g, "");
      }
    }
    // Colour the offending solver vertices' mesh vertices rust on the frozen cloth (the rest keep their cloth colour).
    function showOffending(vertices: number[]) {
      if (!garment || !engine || vertices.length === 0) return;
      const bad = new Set(vertices);
      const m = meshPoints.length / 3;
      const base = new THREE.Color(clothColour), rust = new THREE.Color("#c0441f");
      const colours = new Float32Array(3 * m);
      for (let i = 0; i < m; i++) {
        const c = bad.has(meshOf ? meshOf[i] : i) ? rust : base;
        colours[3 * i] = c.r; colours[3 * i + 1] = c.g; colours[3 * i + 2] = c.b;
      }
      garment.tints(colours);
      garment.tintAmount.value = 0.9;
      invalidateView();
    }

    function requestRefinement(fromBake: boolean) {
      if (!engine || !rigModule) return;
      refineTransforms = history.get(engine.latest.frame) ?? engine.transforms();
      refineStartCloth = engine.latest.positions.slice();
      refinePending = true;
      status.refine = { phase: "running", fromBake };
      publish();
      ensureWorker().postMessage({
        type: "refine", id: ++refineEpoch, header: sessionUrl, integrity, tris: engine.model.tris, stateHash,
        collision: rigModule.skin(engine.rig.surfaces.collision, refineTransforms), cloth: refineStartCloth,
        settings: { max_steps: 24, settle_speed_m_s: 0.004, quiet_steps: 2, repair: { max_displacement_m: 0.015 } },
      });
    }

    function ensureWorker() {
      if (checker) return checker;
      const worker = new Worker(engineUrl("/live/engine/check-worker.mjs"), { type: "module" });
      checker = worker;
      worker.onmessage = (event: MessageEvent) => {
        const reply = event.data;
        if (!alive || worker !== checker || !reply || !engine || engine.failure || engine.lost || status.phase === "failed") return;
        if (reply.type === "warmed") return;
        if (reply.type === "refined" || reply.type === "refine_error") {
          if (!refinePending || frozen || drag || goal || reply.id !== refineEpoch || !autoRefineRef.current) return;
          const baseline = refineStartCloth;
          const xforms = refineTransforms;
          const fromBake = status.refine?.fromBake;
          refineStartCloth = refineTransforms = null;
          refinePending = false;
          // A saved checkpoint that cannot settle under the new laws may
          // still admit a check after the complete GPU warm-up.
          refineDirty = !!fromBake;
          if (reply.type === "refine_error") {
            status.refine = { phase: "skipped", reason: reply.message };
            publish();
            return;
          }
          const r = reply.report;
          if (r?.refusal) {
            status.refine = { phase: "skipped", reason: refusalWords(r), seconds: reply.seconds };
            publish();
            return;
          }
          const pose = baseline && checkedPose(r, baseline);
          if (!baseline || !pose?.positions || !xforms) {
            status.refine = { phase: "skipped", reason: "The solver could not confirm a settled, contact-checked pose.", seconds: reply.seconds };
            publish();
            return;
          }
          if (engine.crossesHand(pose.positions, xforms)) {
            status.refine = { phase: "skipped", reason: "The production result crossed a hand.", seconds: reply.seconds };
            publish();
            return;
          }
          const stretch = compare(baseline, pose.positions);
          if (!stretch) {
            status.refine = { phase: "skipped", reason: "A collapsed cloth triangle prevented the stretch comparison." };
            publish();
            return;
          }
          refineDirty = false;
          if (status.phase === "loading") initialChecked = pose.positions;
          else {
            engine.syncPositions(pose.positions);
            history.set(engine.latest.frame, xforms);
            idleRefined = true;
          }
          status.clearanceMm = undefined;
          status.refine = { phase: "done", settled: r.settled, steps: r.steps, newton: r.newton_iterations,
            seconds: reply.seconds, differenceMm: pose.differenceMm, stretch, fromBake };
          publish();
          return;
        }
        if (!frozen || reply.id !== frozen.id || status.check?.phase !== "running") return;
        if (reply.type === "progress") status.check = { phase: "running", line: reply.line };
        else if (reply.type === "error") status.check = { phase: "error", message: reply.message };
        else if (reply.type === "certified") {
          const r = reply.report;
          if (r?.refusal) {
            status.check = { phase: "refused", message: refusalWords(r), offending: r.offending_vertices?.length ?? 0, seconds: reply.seconds };
            showOffending(r.offending_vertices ?? []);
          } else {
            const pose = checkedPose(r, frozen.live);
            if (!pose) {
              status.check = { phase: "error", message: "The solver returned an invalid pose or could not confirm self-contact." };
              publish();
              return;
            }
            if (pose.positions && engine.crossesHand(pose.positions, frozen.transforms)) {
              status.check = { phase: "error", message: "The production result crossed a hand. Keeping the live cloth." };
              publish();
              return;
            }
            const stretch = pose.positions ? compare(frozen.live, pose.positions) : undefined;
            if (pose.positions && !stretch) {
              status.check = { phase: "error", message: "A collapsed cloth triangle prevented the stretch comparison." };
              publish();
              return;
            }
            frozen.checked = pose.positions;
            status.check = { phase: "done", settled: !!pose.positions, flags: r.flags,
              stretch,
              unconverged: r.unconverged_steps, selfContactMm: r.self_contact_mm,
              residualN: r.residual_n, steps: r.steps, newton: r.newton_iterations,
              seconds: reply.seconds, differenceMm: pose.differenceMm,
              repaired: r.repaired?.vertices ? { vertices: r.repaired.vertices, maxMm: 1000 * r.repaired.max_displacement_m } : undefined };
            status.showing = pose.positions ? "checked" : "live";
          }
        }
        publish();
      };
      // a worker that could not load (or died) never replies: say so instead of "starting" for ever
      worker.onerror = () => {
        if (!alive || worker !== checker) return;
        stopChecker();
        if (refinePending) {
          refinePending = false;
          refineDirty = false;
          status.refine = { phase: "skipped", reason: "The production solver could not start in this browser." };
          publish();
        }
        if (!frozen || status.check?.phase !== "running") return;
        status.check = { phase: "error", message: "The production solver could not start in this browser." };
        publish();
      };
      return checker;
    }

    // Freeze the pose on show and hand it to the production solver (public/live/engine/check-worker.mjs).
    function check() {
      if (!engine || !rigModule || !sessionUrl || frozen || engine.failure || engine.lost) return;
      finishDrag();
      const liveNow = (drawnCloth ?? engine.latest.positions).slice();
      const transforms = drawnTransforms ?? history.get(engine.latest.frame) ?? engine.transforms();
      // A comparison runs on a copy. Keep an already synchronized endpoint
      // asleep, but hide its earlier stretch comparison during this check.
      const previousRefine = status.refine;
      if (idleRefined) status.refine = undefined;
      else invalidateRefine(false);
      frozen = { id: ++checks, frame: drawnCloth ? drawnFrame : engine.latest.frame, live: liveNow, transforms,
        checked: null, previousRefine };
      status.clearanceMm = undefined;
      const collision = rigModule.skin(engine.rig.surfaces.collision, transforms);
      status.check = { phase: "running", line: "starting the production solver" };
      status.showing = "live";
      publish();
      // repair: the production solver may lift cloth that sits within its 1.5 mm clearance by up to 1 cm (and says so)
      ensureWorker().postMessage({ type: "certify", id: frozen.id, header: sessionUrl, integrity, collision, cloth: frozen.live,
        tris: engine.model.tris, stateHash,
        settings: { repair: { max_displacement_m: 0.01 } } });
    }
    function resume() {
      if (!frozen) return;
      if (status.check?.phase === "running") stopChecker();
      // Switching to GPU only while frozen also clears idleRefined.
      if (idleRefined) status.refine = frozen.previousRefine;
      frozen = null;
      if (garment) garment.tintAmount.value = 0;
      invalidateView();
      status.check = undefined;
      status.showing = undefined;
      refineDirty = !idleRefined;
      idleSince = performance.now();
      publish();
    }

    // ---- the frame loop -----------------------------------------------------------------------------------------
    let diagBusy = false;
    function tick(now: number) {
      raf = 0;
      // A failed figure (device lost, or the cloth went unstable) stops: nothing is solved or drawn after it.
      if (!alive || !engine || !onScreen || document.hidden || status.phase !== "live") return;
      if (engine.failure || engine.lost) {
        stopChecker();
        Object.assign(status, { phase: "failed", message: engine.failure ?? "The graphics card stopped the simulation (device lost). Reload the page to start again." });
        publish();
        return;
      }
      raf = requestAnimationFrame(tick);
      // The form moves in cloth time: one submitted frame is `substeps` steps of `dt`, whatever the wall clock does,
      // so a slow GPU slows the posing down with it instead of letting the form outrun the cloth.
      // Don't advance past the stationary sample that IPC is checking. Resume
      // immediately on a drag or refusal, or stay at the checked endpoint.
      const settleWaitMs = hasPosed ? 750 : 1400;
      const stepping = !frozen && !idleRefined && !refinePending;
      const refining = stepping && !drag && !goal && autoRefineRef.current && sessionUrl && rigModule
        && engine.latest.frame >= lastPoseFrame && refineDirty && now - idleSince >= settleWaitMs;
      const active = stepping && !refining;
      const clothDt = engine.substeps * engine.dt;
      if (active && engine.canStep() && playback.take(now, clothDt)) {
        if (drag || goal) lastPoseFrame = engine.frame;
        if (drag) {
          engine.poser.solve(drag.target, clothDt);
          drag.pending = false;
          if (drag.released) finishDrag();
          idleSince = now;
        } else if (goal) {
          if (engine.poser.approach(goal, clothDt)) { goal = null; idleSince = now; }
        }
        const unchanged = engine.frame !== lastPoseFrame && history.get(engine.frame - 1);
        // Use the very same bone matrices for collision and delayed display.
        const pose = unchanged || engine.transforms();
        history.set(engine.frame, pose);
        engine.step(pose);
      }
      // After the pose sits still for a short beat, ask the production IPC worker to refine the live approximation.
      if (refining && rigModule && engine.readbacksComplete()) {
        requestRefinement(false);
      }
      const frame = engine.frame - 1;
      // Draw the form in the pose the cloth on show was solved with (the readback lags a frame or two).
      const next = engine.nextFrame();
      const shown = frozen?.frame ?? next.frame;
      const transforms = frozen ? frozen.transforms : history.get(shown) ?? history.get(frame) ?? engine.transforms();
      if (!frozen) for (const k of history.keys()) if (k < shown) history.delete(k);
      const poseChanged = transforms !== drawnTransforms;
      if (bodyGeometry && rigModule && poseChanged) {
        invalidateSurface();
        drawnTransforms = transforms;
        displayRows = rigModule.skin(engine.rig.surfaces.display, transforms);
        const pos = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
        toThree(displayRows, pos.array as Float32Array);
        if (capRig) {
          const p = (v: number) => new THREE.Vector3().fromBufferAttribute(pos, v);
          const centroid = capRig.ring.reduce((s, v) => s.add(p(v)), new THREE.Vector3()).multiplyScalar(1 / capRig.ring.length);
          const turn = neckBasis(capRig.idx.map(p) as [THREE.Vector3, THREE.Vector3, THREE.Vector3]).multiply(capRig.restBasis.clone().transpose());
          capRig.cap.position.copy(capRig.restPosition).sub(capRig.restCentroid).applyMatrix4(turn).add(centroid);
          capRig.cap.quaternion.setFromRotationMatrix(turn);
          const q = new THREE.Vector3();
          for (let i = 0; i < capRig.ring.length; i++) {
            q.fromArray(capRig.top, 3*i).sub(capRig.restCentroid).applyMatrix4(turn).add(centroid);
            pos.setXYZ(dominant.length+i, q.x, q.y, q.z);
          }
        }
        bodyGeometry.computeVertexNormals();
        displayedForm = insetDisplayForm(bodyGeometry, FORM_INSET, capRig?.ring);
        poseFigure?.();
      }
      // Readbacks reuse the same typed array. A new frame or a comparison toggle
      // changes the surface. Turning the camera and waiting on the GPU do not.
      const cloth = frozen ? (status.showing === "checked" && frozen.checked ? frozen.checked : frozen.live)
        : next.positions;
      if (garment && (poseChanged || cloth !== drawnSource || shown !== drawnFrame)) {
        invalidateSurface();
        // A readback mutates its buffer between draws. Keep the cloth that
        // actually reached the canvas paired with its bone transforms.
        drawnSource = cloth;
        drawnCloth ??= new Float32Array(cloth.length);
        drawnCloth.set(cloth);
        drawnFrame = shown;
        writeClothPoints(drawnCloth);
      }
      orbit.update();
      // No new readback or camera movement means the cloth, shadows and
      // lighting are unchanged, even if the browser ticks at 120 Hz.
      if (redraw) {
        renderer.render(scene, camera);
        redraw = false;
      }
      if (!active) {
        pausePlayback();
        return;
      }
      const delivery = playback.present(now, next.time);
      if (delivery) {
        Object.assign(status, delivery);
        if (!diagBusy) {
          diagBusy = true;
          const epoch = refineEpoch;
          engine.diagnostics().then(d => {
            diagBusy = false;
            if (!alive || idleRefined || frozen || epoch !== refineEpoch) return;
            status.clearanceMm = Number.isFinite(d.minDistance) ? d.minDistance * 1000 : undefined;
            if (d.nonFinite) Object.assign(status, { phase: "failed", message: "The cloth simulation went unstable; reload to start again." });
            publish();
          }, () => { diagBusy = false; });
        }
        publish();
      }
    }

    return () => {
      alive = false;
      downloads.abort();
      onAutoRefineChange.current = null;
      cancelAnimationFrame(raf);
      command.current = null;
      stopChecker();
      canvas.removeEventListener("webglcontextrestored", invalidateSurface);
      orbit.removeEventListener("change", invalidateView);
      canvas.removeEventListener("pointerdown", down, { capture: true });
      canvas.removeEventListener("pointermove", move);
      canvas.removeEventListener("pointerup", up);
      canvas.removeEventListener("pointercancel", up);
      canvas.removeEventListener("lostpointercapture", up);
      observer.disconnect();
      seen.disconnect();
      document.removeEventListener("visibilitychange", wake);
      look.dispose();
      orbit.dispose();
      garment?.dispose();
      for (const d of disposables) d.dispose();
      engine?.destroy();
      studio.dispose();
      renderer.dispose();
      canvas.remove();
    };
  }, [clothId, garmentId, solverMode, command]);

  return <div ref={host} className="live-stage" />;
}
