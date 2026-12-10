"use client";

import { useEffect, useRef } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { formMaterial, lightStudio, prepareRenderer, shadowFloor } from "../atelier3d/studio";
import { fullControls } from "../atelier3d/viewControls";
import { dressCloth } from "../atelier3d/garment";
import { DEFAULT_MATERIAL, MATERIALS } from "../doll/materials";
import { fabrics } from "../atelier3d/weave";
import { toThree } from "../doll/form";

// The live figure: the posing room's child form wearing the bolero (or the adult form in the dolman), posed by dragging
// any limb, the trunk or the neck (the form is shown headless, capped at the neck), with the garment solved every frame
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
interface Engine {
  rig: Rig; poser: Poser; substeps: number; dt: number; clothTime: number; frame: number;
  model: { n: number; weld: Uint32Array | null };
  latest: { positions: Float32Array; frame: number; time: number };
  lost: false | { message: string };
  transforms(): Affine[];
  canStep(): boolean;
  step(): boolean;
  settle(frames?: number): Promise<Float32Array>;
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
  message?: string;
  solver?: "vbd" | "nedo";
  /** Cloth seconds per wall-clock second over the last second (1 = real time). */
  speed?: number;
  fps?: number;
  vertices?: number;
  /** Smallest distance from the cloth to the form (mm) in the last diagnostic; negative inside. */
  clearanceMm?: number;
  adapter?: string;
  grabbing?: string;
  /** The production solver's check of a frozen live pose. */
  check?: { phase: "running" | "done" | "refused" | "error"; line?: string; settled?: boolean; residualN?: number;
    steps?: number; newton?: number; seconds?: number; differenceMm?: number; offending?: number; message?: string;
    /** certify's repair moved this many vertices (by up to maxMm) before settling */
    repaired?: { vertices: number; maxMm: number } };
  /** Automatic background refinement of a stationary live GPU pose using the production IPC solver (ftx-wasm). */
  refine?: { phase: "running" | "done" | "skipped"; settled?: boolean; steps?: number; newton?: number;
    seconds?: number; differenceMm?: number; reason?: string };
  /** Which cloth is on show: the live one, or the production solver's checked state of the frozen pose. */
  showing?: "live" | "checked";
};
export type LiveCommand = { kind: "preset"; name: string } | { kind: "cloth"; id: string } | { kind: "reset" }
  | { kind: "check" } | { kind: "resume" } | { kind: "show"; which: "live" | "checked" };

/** Garments the live figure can wear: their baked directory under /live/, and the look of a cloth not in the posing
 *  room's presets (materials.ts, by cloth id). */
export const LIVE_GARMENTS: Record<string, { dir: string; look?: { look: typeof fabrics.greenWool; edge: "braid" | "hem" }; mount?: boolean }> = {
  bolero: { dir: "/live/bolero/" },
  // A jacket on a whole form is drawn on a torso mount, like the bolero: the form cut 6 cm below the hem.
  dolman: { dir: "/live/dolman/", look: { look: fabrics.navyTwill, edge: "braid" }, mount: true },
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
const gunzip = async (response: Response) => new Uint8Array(await new Response(response.body!.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
const bytes = async (url: string) => {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`could not load ${url}`);
  return r;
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
    const BASE = LIVE_GARMENTS[garmentId]?.dir ?? LIVE_GARMENTS.bolero.dir;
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
    const camera = new THREE.PerspectiveCamera(26, 1, 0.05, 20);
    const orbit = new OrbitControls(camera, canvas);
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
    let viewMoved = false;
    orbit.addEventListener("start", () => { viewMoved = true; });
    const fitHome = () => {
      if (!fitBox) return;
      const size = fitBox.getSize(new THREE.Vector3());
      const tanV = Math.tan(THREE.MathUtils.degToRad(camera.fov / 2)), tanH = tanV * camera.aspect;
      const tall = Math.max(size.y * 1.9, 0.55) / 2 / tanV, wide = (size.x * 1.25) / 2 / tanH;
      homeOffset.set(0.55, 0.1, 1.75).normalize().multiplyScalar(Math.max(tall, wide));
      homeTarget.copy(fitBox.getCenter(new THREE.Vector3()));
      homeTarget.y -= size.y * 0.15;
      look.retarget(homeTarget);
      // A view the visitor has moved stays put, and keeps measuring its reach from the garment, not from where it is.
      if (!viewMoved) { home(); look.setHome(); }
    };
    const resize = () => {
      const w = surface.clientWidth, h = surface.clientHeight;
      if (!w || !h) return;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      fitHome();
    };
    // Nothing is solved or drawn while the figure is off screen or the tab is hidden (a page can hold it below the fold).
    let onScreen = true;
    const seen = new IntersectionObserver(([entry]) => { onScreen = entry.isIntersecting; wake(); });
    seen.observe(surface);
    const wake = () => {
      if (alive && engine && raf === 0 && onScreen && !document.hidden && status.phase === "live") raf = requestAnimationFrame(tick);
    };
    document.addEventListener("visibilitychange", wake);
    const observer = new ResizeObserver(resize);
    observer.observe(surface);
    resize();
    const disposables: { dispose(): void }[] = [];

    let engine: Engine | null = null;
    let rigModule: RigModule | null = null;
    let goal: number[] | null = null;
    let raf = 0;

    (async () => {
      const { webGpuAdapter, LiveEngine } = await load<EngineModule>("/live/engine/live-engine.mjs");
      rigModule = await load<RigModule>("/live/engine/rig.mjs");
      const adapter = await webGpuAdapter();
      if (!alive) return;
      if (!adapter) {
        Object.assign(status, { phase: "unsupported", message: "This browser has no WebGPU, which the live figure runs on." });
        publish();
        return;
      }
      status.adapter = [adapter.info?.vendor, adapter.info?.architecture].filter(Boolean).join(" ") || "WebGPU";
      Object.assign(status, { phase: "loading" });
      publish();
      const manifest = await (await bytes(BASE + "manifest.json")).json();
      const cloth = manifest.cloths.find((c: LiveCloth) => c.id === clothId) ?? manifest.cloths[0];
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
      // the exported drape comes to rest on the live contact model before it is shown (live-engine.mjs settle)
      const settled = await engine.settle();
      if (!alive) return;  // the effect's cleanup destroyed it
      build(formHeader, garmentHeader, garmentBin, cloth.id, cloth.header, settled);
      idleSince = performance.now();
      refineDirty = true;
      if (sessionUrl && autoRefineRef.current) {
        ensureWorker().postMessage({ type: "warmup", header: sessionUrl });
      }
      Object.assign(status, { phase: "live", solver: nedo ? "nedo" : "vbd", vertices: engine.model.n });
      publish();
      // End-to-end tests (?debug): where a bone's head is on the canvas, in CSS pixels.
      if (new URLSearchParams(location.search).has("debug")) {
        (window as unknown as { __ftxLive: object }).__ftxLive = {
          screenOf: (name: string) => {
            if (!engine || !rigModule) return null;
            const j = engine.rig.bones.findIndex(b => b.name === name);
            if (j < 0) return null;
            const t = engine.transforms()[j];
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
    let displayRows: Float32Array = new Float32Array(0);
    let dominant = new Uint32Array(0);
    let garment: ReturnType<typeof dressCloth> | null = null;
    let meshOf: Uint32Array | null = null;       // display mesh vertex -> solver vertex
    let meshPoints = new Float32Array(0);
    let capRig: { cap: THREE.Mesh; ring: number[]; idx: [number, number, number]; restBasis: THREE.Matrix4; restCentroid: THREE.Vector3; restPosition: THREE.Vector3 } | null = null;
    const history = new Map<number, Affine[]>();  // GPU frame -> bone transforms it was solved with
    let sessionUrl = "";                           // the garment header whose source.session the check resumes
    // The pose frozen for a check; `id` matches the worker's replies to this check (an older one's are ignored).
    let frozen: { id: number; live: Float32Array; transforms: Affine[]; checked: Float32Array | null } | null = null;
    let checks = 0;
    let checker: Worker | null = null;
    let clothColour = "#2f5d3a";
    // Background production-physics refinement state: after a pose settles on the GPU, refine with ftx-wasm IPC
    // without blocking interaction, smoothly cross-fade into the refined cloth, and sync it back into the GPU engine.
    let refineEpoch = 0;
    let refinePending = false;
    let refineDirty = true;
    let idleRefined = false;
    let idleSince = performance.now();
    let refineStartCloth: Float32Array | null = null;
    let refineTransforms: Affine[] | null = null;
    let blend: { from: Float32Array; to: Float32Array; start: number; durationMs: number; transforms: Affine[] } | null = null;
    let blendScratch = new Float32Array(0);
    let hasPosed = false;

    function currentBlendedCloth(now: number): Float32Array | null {
      if (!blend) return null;
      const u = Math.min(1, Math.max(0, (now - blend.start) / blend.durationMs));
      const t = 1 - (1 - u) * (1 - u) * (1 - u);
      if (blendScratch.length !== blend.to.length) blendScratch = new Float32Array(blend.to.length);
      for (let i = 0; i < blend.to.length; i++) {
        blendScratch[i] = blend.from[i] + (blend.to[i] - blend.from[i]) * t;
      }
      return blendScratch;
    }

    function invalidateRefine(markDirty = true) {
      if (blend && engine) {
        const mid = currentBlendedCloth(performance.now());
        if (mid) engine.syncPositions(mid);
      }
      refineEpoch++;
      refinePending = false;
      refineStartCloth = null;
      refineTransforms = null;
      if (markDirty) refineDirty = true;
      idleRefined = false;
      blend = null;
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
        if (sessionUrl) ensureWorker().postMessage({ type: "warmup", header: sessionUrl });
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
        garment.update(meshPoints);
      } else {
        garment.update(toThree(x, meshPoints));
      }
    }

    function build(formHeader: { floor_mm: number; trunk_cut_above_floor_mm?: number; landmarks: { torso: { snp: number } } },
      garmentHeader: { arrays: Record<string, { offset: number; count: number }>; display: { pieces: { id: string; first: number; end: number }[]; seams: { side_a: number[]; side_b: number[] }[]; mesh_vertices: number } },
      garmentBin: Uint8Array, clothIdNow: string, headerFile: string, settled: Float32Array) {
      if (!engine) return;
      sessionUrl = (garmentHeader as unknown as { source?: { session?: object } }).source?.session ? BASE + headerFile : "";
      const display = engine.rig.surfaces.display;
      // each display vertex's dominant bone: what a pointer on it grabs
      dominant = new Uint32Array(display.vertices);
      for (let v = 0; v < display.vertices; v++) {
        let best = 0;
        for (let s = 1; s < display.k; s++) if (display.weights[v * display.k + s] > display.weights[v * display.k + best]) best = s;
        dominant[v] = display.bones[v * display.k + best];
      }
      const isArm = (v: number) => /arm|wrist|metacarpal|finger|thumb|hand|clavicle|shoulder/.test(engine!.rig.bones[dominant[v]].name);
      bodyGeometry = new THREE.BufferGeometry();
      displayRows = new Float32Array(3 * display.vertices);
      bodyGeometry.setAttribute("position", new THREE.BufferAttribute(toThree(display.base), 3));
      const floorY = formHeader.floor_mm / 1000, neckY = floorY + (formHeader.landmarks.torso.snp + 30) / 1000;
      const at = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
      const head = (v: number) => !isArm(v) && at.getY(v) > neckY + 0.006;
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
      bodyGeometry.setIndex(kept);
      bodyGeometry.computeVertexNormals();
      const plaster = formMaterial(undefined, { inset: 0.0025 });
      bodyMesh = new THREE.Mesh(bodyGeometry, plaster);
      bodyMesh.castShadow = bodyMesh.receiveShadow = true;
      scene.add(bodyMesh);
      disposables.push(bodyGeometry, plaster);
      // The neck cap, riding on the neck ring as the trunk and neck move.
      const box = new THREE.Box3().setFromBufferAttribute(at);
      box.max.y = Math.min(box.max.y, neckY);
      const neck = new THREE.Box3();
      const ring: number[] = [];
      for (let v = 0; v < at.count; v++) if (Math.abs(at.getY(v) - neckY) < 0.006 && !isArm(v)) { neck.expandByPoint(new THREE.Vector3().fromBufferAttribute(at, v)); ring.push(v); }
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
        capRig = { cap, ring, idx, restBasis: neckBasis(idx.map(p) as [THREE.Vector3, THREE.Vector3, THREE.Vector3]), restCentroid: centroid, restPosition: cap.position.clone() };
      }
      const cutMm = formHeader.trunk_cut_above_floor_mm;
      const cutY = Number.isFinite(mountY) ? mountY : cutMm == null ? box.min.y : floorY + cutMm / 1000;
      if (Number.isFinite(mountY)) {
        // close the cut with a turned plate, as the baked upper forms are closed
        // the open edge: edges of the kept triangles used once, on the trunk, near the cut
        const uses = new Map<number, number>();
        const n = at.count;
        for (let t = 0; t < kept.length; t += 3) for (let k = 0; k < 3; k++) {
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
      meshPoints = new Float32Array(3 * m);
      const material = LIVE_GARMENTS[garmentId]?.look ?? MATERIALS.find(x => x.id === clothIdNow) ?? DEFAULT_MATERIAL;
      clothColour = material.look.colour;
      garment = dressCloth({
        vertices: m, triangles: meshTris,
        weld: meshOf ?? undefined,
        seams: garmentHeader.display.seams.map(s => ({ side_a: s.side_a, side_b: s.side_b })),
        panels: Object.fromEntries(garmentHeader.display.pieces.map(p => [p.id, [p.first, p.end] as [number, number]])),
      }, Float32Array.from(flat, v => v / 1000), material.look, {
        sewn: toThree(meshXyz),
        edge: material.edge ?? "braid",
        // Physical cloth thickness (face + reverse + cut-edge hem/braid rim, excluding sewn seams via weld)
        // scaled safely below body contact + plaster inset (4.5 mm) and self-contact barrier (3.0 mm).
        thickness: Math.min(material.look.thickness * 0.55, 0.0011),
      });
      garment.tintAmount.value = 0;
      writeClothPoints(settled);
      // Frame the settled garment, with room for raised arms, across and down whatever shape the canvas has (fitHome).
      fitBox = new THREE.Box3().setFromArray(meshPoints);
      fitHome();
      scene.add(garment.mesh);
    }

    // ---- posing -------------------------------------------------------------------------------------------------
    const pointer = new THREE.Vector2(), ray = new THREE.Raycaster(), plane = new THREE.Plane();
    let drag: { target: Vec } | null = null;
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
      const hit = ray.intersectObject(bodyMesh, false)[0];
      if (!hit || hit.faceIndex == null || !hit.face) return null;
      const { a, b, c } = hit.face;
      const pos = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
      const near = [a, b, c].reduce((best, v) => (hit.point.distanceToSquared(new THREE.Vector3().fromBufferAttribute(pos, v))
        < hit.point.distanceToSquared(new THREE.Vector3().fromBufferAttribute(pos, best)) ? v : best), a);
      const bone = dominant[near];
      const name = engine.rig.bones[bone].name;
      if (/^(root|pelvis)/.test(name) || engine.poser.chainFor(bone).length === 0) return null;
      return { bone, name, point: hit.point.clone() };
    };
    const down = (event: PointerEvent) => {
      if (event.button !== 0 || !engine) return;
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
      drag = { target: toFtx(g.point) };
      status.grabbing = partName(g.name);
      publish();
    };
    const move = (event: PointerEvent) => {
      if (!drag) {
        canvas.style.cursor = grabbable(event) ? "grab" : "";
        return;
      }
      aim(event);
      const p = ray.ray.intersectPlane(plane, new THREE.Vector3());
      if (p) drag.target = toFtx(p);
      canvas.style.cursor = "grabbing";
    };
    const up = (event: PointerEvent) => {
      if (!drag) return;
      drag = null;
      engine?.poser.release();
      orbit.enabled = true;
      idleSince = performance.now();
      if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId);
      status.grabbing = undefined;
      publish();
    };
    canvas.addEventListener("pointerdown", down, { capture: true });
    canvas.addEventListener("pointermove", move);
    canvas.addEventListener("pointerup", up);
    canvas.addEventListener("pointercancel", up);

    command.current = (c: LiveCommand) => {
      if (!engine) return;
      if (c.kind === "preset" || c.kind === "reset") {
        resume();
        hasPosed = true;
        invalidateRefine(true);
        goal = engine.poser.preset(c.kind === "reset" ? "rest" : c.name);
      }
      if (c.kind === "check") check();
      if (c.kind === "resume") resume();
      if (c.kind === "show" && frozen) { status.showing = c.which; publish(); }
    };

    // The production solver's refusal (certify's `refusal.check`), in words.
    function refusalWords(r: { refusal: { check?: string; message?: string }; counts?: Record<string, number> }) {
      const n = r.counts ?? {};
      switch (r.refusal.check) {
        case "body_crossing": return `the cloth crosses the form (${(n.crossing_cloth_edges ?? 0) + (n.pierced_cloth_triangles ?? 0) + (n.inside_body ?? 0)} places, shown in rust).`;
        case "body_offset": return `the cloth comes closer to the form than the solver's clearance at ${n.within_offset ?? "some"} places, shown in rust.`;
        case "self_contact": return "the cloth passes through itself.";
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
    }

    function ensureWorker() {
      if (checker) return checker;
      checker = new Worker("/live/engine/check-worker.mjs", { type: "module" });
      checker.onmessage = (event: MessageEvent) => {
        const reply = event.data;
        if (!alive || !reply) return;
        if (reply.type === "warmed") return;
        if (reply.type === "refined" || reply.type === "refine_error") {
          if (frozen || drag || goal || reply.id !== refineEpoch || !autoRefineRef.current || !engine) return;
          refinePending = false;
          refineDirty = false;
          if (reply.type === "refine_error") {
            status.refine = { phase: "skipped", reason: reply.message };
            publish();
            return;
          }
          const r = reply.report;
          if (r.refusal) {
            status.refine = { phase: "skipped", reason: refusalWords(r), seconds: reply.seconds };
            publish();
            return;
          }
          const refined = Float32Array.from(r.cloth);
          const baseline = refineStartCloth ?? engine.latest.positions;
          let worst = 0;
          for (let i = 0; i < refined.length; i += 3) {
            worst = Math.max(worst, Math.hypot(refined[i] - baseline[i], refined[i + 1] - baseline[i + 1], refined[i + 2] - baseline[i + 2]));
          }
          const xforms = refineTransforms ?? history.get(engine.latest.frame) ?? engine.transforms();
          blend = { from: engine.latest.positions.slice(), to: refined, start: performance.now(), durationMs: 320, transforms: xforms };
          status.refine = { phase: "done", settled: r.settled, steps: r.steps, newton: r.newton_iterations,
            seconds: reply.seconds, differenceMm: worst * 1000 };
          publish();
          return;
        }
        if (!frozen || reply.id !== frozen.id) return;
        if (reply.type === "progress") status.check = { phase: "running", line: reply.line };
        else if (reply.type === "error") status.check = { phase: "error", message: reply.message };
        else if (reply.type === "certified") {
          const r = reply.report;
          if (r.refusal) {
            status.check = { phase: "refused", message: refusalWords(r), offending: r.offending_vertices?.length ?? 0, seconds: reply.seconds };
            showOffending(r.offending_vertices ?? []);
          } else {
            const checked = Float32Array.from(r.cloth);
            let worst = 0;
            for (let i = 0; i < checked.length; i += 3) {
              worst = Math.max(worst, Math.hypot(checked[i] - frozen.live[i], checked[i + 1] - frozen.live[i + 1], checked[i + 2] - frozen.live[i + 2]));
            }
            frozen.checked = checked;
            status.check = { phase: "done", settled: r.settled, residualN: r.residual_n, steps: r.steps, newton: r.newton_iterations,
              seconds: reply.seconds, differenceMm: worst * 1000,
              repaired: r.repaired?.vertices ? { vertices: r.repaired.vertices, maxMm: 1000 * r.repaired.max_displacement_m } : undefined };
            status.showing = "checked";
          }
        }
        publish();
      };
      // a worker that could not load (or died) never replies: say so instead of "starting" for ever
      checker.onerror = () => {
        checker?.terminate();
        checker = null;
        if (refinePending) {
          refinePending = false;
          refineDirty = false;
          status.refine = { phase: "skipped", reason: "The production solver could not start in this browser." };
          publish();
        }
        if (!frozen) return;
        status.check = { phase: "error", message: "The production solver could not start in this browser." };
        publish();
      };
      return checker;
    }

    // Freeze the pose on show and hand it to the production solver (public/live/engine/check-worker.mjs).
    function check() {
      if (!engine || !rigModule || !sessionUrl) return;
      const liveNow = blend ? blend.to.slice() : engine.latest.positions.slice();
      const transforms = blend ? blend.transforms : (history.get(engine.latest.frame) ?? engine.transforms());
      invalidateRefine(false);
      frozen = { id: ++checks, live: liveNow, transforms, checked: null };
      const collision = rigModule.skin(engine.rig.surfaces.collision, transforms);
      status.check = { phase: "running", line: "starting the production solver" };
      status.showing = "live";
      publish();
      // repair: the production solver may lift cloth that sits within its 1.5 mm clearance by up to 1 cm (and says so)
      ensureWorker().postMessage({ type: "certify", id: frozen.id, header: sessionUrl, collision, cloth: frozen.live,
        settings: { repair: { max_displacement_m: 0.01 } } });
    }
    function resume() {
      if (!frozen) return;
      frozen = null;
      if (garment) garment.tintAmount.value = 0;
      status.check = undefined;
      status.showing = undefined;
      idleSince = performance.now();
      publish();
    }

    // ---- the frame loop -----------------------------------------------------------------------------------------
    let statsFrom = performance.now(), framesSince = 0, clothFrom = 0, diagBusy = false;
    function tick(now: number) {
      raf = 0;
      // A failed figure (device lost, or the cloth went unstable) stops: nothing is solved or drawn after it.
      if (!alive || !engine || !onScreen || document.hidden || status.phase !== "live") return;
      if (engine.lost) {
        Object.assign(status, { phase: "failed", message: "The graphics card stopped the simulation (device lost). Reload the page to start again." });
        publish();
        return;
      }
      raf = requestAnimationFrame(tick);
      // The form moves in cloth time: one submitted frame is `substeps` steps of `dt`, whatever the wall clock does,
      // so a slow GPU slows the posing down with it instead of letting the form outrun the cloth.
      // Once background production IPC refinement settles a stationary pose, pause redundant idle GPU steps until
      // the user drags or selects another pose (zero resting drift or energy pumping).
      const stepping = !frozen && !idleRefined && !blend;
      if (stepping && engine.canStep()) {
        const clothDt = engine.substeps * engine.dt;
        if (drag) {
          engine.poser.solve(drag.target, clothDt);
          idleSince = now;
        } else if (goal) {
          if (engine.poser.approach(goal, clothDt)) { goal = null; idleSince = now; }
        }
        history.set(engine.frame, engine.transforms());
        engine.step();
      }
      // After the pose sits still for a short beat, ask the production IPC worker to refine the live approximation.
      const settleWaitMs = hasPosed ? 750 : 1400;
      if (stepping && !drag && !goal && autoRefineRef.current && sessionUrl && rigModule
          && refineDirty && !refinePending && now - idleSince >= settleWaitMs) {
        const transforms = history.get(engine.latest.frame) ?? engine.transforms();
        const collision = rigModule.skin(engine.rig.surfaces.collision, transforms);
        const liveCloth = engine.latest.positions.slice();
        refineStartCloth = liveCloth;
        refineTransforms = transforms;
        refinePending = true;
        status.refine = { phase: "running" };
        publish();
        ensureWorker().postMessage({
          type: "refine",
          id: refineEpoch,
          header: sessionUrl,
          collision,
          cloth: liveCloth,
          settings: { max_steps: 24, settle_speed_m_s: 0.004, quiet_steps: 2, repair: { max_displacement_m: 0.015 } },
        });
      }
      const frame = engine.frame - 1;
      // Draw the form in the pose the cloth on show was solved with (the readback lags a frame or two).
      const shown = engine.latest.frame;
      const transforms = frozen ? frozen.transforms
        : blend ? blend.transforms
        : history.get(shown) ?? history.get(frame) ?? engine.transforms();
      if (!frozen && !blend) for (const k of history.keys()) if (k < shown) history.delete(k);
      if (bodyGeometry && rigModule) {
        displayRows = rigModule.skin(engine.rig.surfaces.display, transforms);
        const pos = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
        toThree(displayRows, pos.array as Float32Array);
        pos.needsUpdate = true;
        bodyGeometry.computeVertexNormals();
        bodyGeometry.computeBoundingSphere();
        if (capRig) {
          const p = (v: number) => new THREE.Vector3().fromBufferAttribute(pos, v);
          const centroid = capRig.ring.reduce((s, v) => s.add(p(v)), new THREE.Vector3()).multiplyScalar(1 / capRig.ring.length);
          const turn = neckBasis(capRig.idx.map(p) as [THREE.Vector3, THREE.Vector3, THREE.Vector3]).multiply(capRig.restBasis.clone().transpose());
          capRig.cap.position.copy(capRig.restPosition).sub(capRig.restCentroid).applyMatrix4(turn).add(centroid);
          capRig.cap.quaternion.setFromRotationMatrix(turn);
        }
      }
      if (garment) {
        if (frozen) {
          const x = status.showing === "checked" && frozen.checked ? frozen.checked : frozen.live;
          writeClothPoints(x);
        } else if (blend) {
          const elapsed = now - blend.start;
          if (elapsed >= blend.durationMs) {
            const settledRefined = blend.to;
            engine.syncPositions(settledRefined);
            history.set(engine.latest.frame, blend.transforms);
            writeClothPoints(settledRefined);
            blend = null;
            idleRefined = true;
          } else {
            const mid = currentBlendedCloth(now);
            if (mid) writeClothPoints(mid);
          }
        } else if (shown >= 0) {
          writeClothPoints(engine.latest.positions);
        }
      }
      orbit.update();
      renderer.render(scene, camera);
      framesSince++;
      if (now - statsFrom > 1000) {
        const cloth = engine.latest.time;
        status.fps = Math.round((framesSince * 1000) / (now - statsFrom));
        status.speed = idleRefined ? undefined : (cloth - clothFrom) / ((now - statsFrom) / 1000);
        clothFrom = cloth;
        statsFrom = now;
        framesSince = 0;
        if (!diagBusy && !idleRefined) {
          diagBusy = true;
          engine.diagnostics().then(d => {
            diagBusy = false;
            if (!alive) return;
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
      onAutoRefineChange.current = null;
      cancelAnimationFrame(raf);
      command.current = null;
      checker?.terminate();
      canvas.removeEventListener("pointerdown", down, { capture: true });
      canvas.removeEventListener("pointermove", move);
      canvas.removeEventListener("pointerup", up);
      canvas.removeEventListener("pointercancel", up);
      observer.disconnect();
      seen.disconnect();
      document.removeEventListener("visibilitychange", wake);
      look.dispose();
      orbit.dispose();
      garment?.dispose();
      for (const d of disposables) d.dispose();
      engine?.destroy();
      renderer.dispose();
      canvas.remove();
    };
  }, [clothId, garmentId, solverMode, command]);

  return <div ref={host} className="live-stage" />;
}
