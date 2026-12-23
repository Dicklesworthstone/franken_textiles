"use client";

import { useEffect, useRef } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { formMaterial, lightStudio, prepareRenderer, shadowFloor } from "../atelier3d/studio";
import { fullControls } from "../atelier3d/viewControls";
import { dressCloth } from "../atelier3d/garment";
import SETTINGS from "./pose-settings.json";
import { DEFAULT_MATERIAL, MATERIALS, type DrapeMaterial } from "./materials";
import { posed, readForm, toThree, type Form } from "./form";

// The posing room. The visitor poses a baked synthetic form by dragging its arms; the page moves the form
// itself, from the same baked arm samples the solver uses. When the pose is set, a worker
// (public/labs/pose-worker.mjs) sews and drapes the bolero onto the form in that pose with the production
// cloth solver compiled to WebAssembly, and the page replays what the solver did, from the flat pieces to
// the hung jacket. Nothing shown on the cloth is animated by hand. While this tab sews a pose, the same sew
// precomputed with the staged engine is shown meanwhile: the opening with its fold-up (OPENING), any later
// sampled pose as its final cloth (SEWN). Each is kept only if this tab's own sew lands identical.

export type PoseStatus = {
  phase: "loading" | "sewing" | "replay" | "live" | "ready" | "failed";
  /** The fabric the jacket on show is sewn in (materials.ts id). */
  fabric?: string;
  /** Live posing: the pose being walked to (arms, and the trunk's channels), and the solver's pace so far. */
  live?: { target: [number, number]; targetExtra?: number[]; steps: number; clothSeconds: number; wallSeconds: number; speedMs: number; selfContactMm?: number; settling: boolean; rested?: boolean; quiet?: boolean };
  /** The trunk's pose channels (bend, twist, side) the form and this tab's engine both have; absent otherwise. */
  channels?: { name: string; values: number[]; base: number }[];
  /** The channels' values on show, in `channels` order. */
  extra?: number[];
  lines: string[];
  message?: string;
  /** The angles the form's arms were sampled at; a pose is sewn with each arm at one of them. */
  angles: number[];
  /** The form's pose now, left then right (degrees from the arm hanging down). */
  shown: [number, number];
  /** The pose the jacket on show was sewn in. */
  sewn?: [number, number];
  /** The jacket on show is the precomputed opening sew (same engine and settings); this tab's own is running. */
  precomputed?: boolean;
  /** How long the last sew took in this tab (s). */
  sewSeconds?: number;
  /** The last sew was the precomputed one, resumed from its checkpoint in `sewSeconds` (same engine and inputs). */
  resumed?: boolean;
  /** When the running sew began (performance.now()). */
  sewingSince?: number;
  clothVertices?: number;
  /** The solver's own warnings about the jacket on show (its gating flags), word for word. */
  flags?: string[];
};

export type PoseCommand = { kind: "arms"; left: number; right: number } | { kind: "fabric"; id: string }
  | { kind: "pose"; left: number; right: number; extra: number[] };

type Sewn = {
  // `resumed`: from the precomputed sew's checkpoint, with no fold-up frames of its own (the opening has them).
  left: number; right: number; seconds: number; resumed?: boolean;
  summary: {
    cloth_vertices: number; frames: { fold: number; zip: number; sew: number; drape: number };
    pieces: { id: string; first: number; end: number }[];
    seams: { side_a: number[]; side_b: number[] }[];
    report?: { gating?: string[] };
  };
  cloth: Float32Array; triangles: Uint32Array; flat: Float32Array; frames: Float32Array;
};

const BODY = "/exhibits/pose/child-520";
const PATTERN = "/exhibits/poses/bolero-start.json";
const FIT = "/exhibits/poses/fit-spec.json";
// The drape room's bolero, at the browser's step budget.
// Settling stops as soon as the cloth is quiet; raised arms need a few more steps than hanging ones.
// A move under the sewn jacket takes substeps of up to 50 ms, each starting with the cloth within 20 mm
// of the body carried along with it (ftx_drape::motion::advance_body_carried). Every substep but a move's
// last stops at a Newton tolerance of 5 mm/s instead of the drape's 1 mm/s (MotionOptions::intermediate_tol);
// the last converges to 1 mm/s. Measured 2026-11-25 in Node on one thread over two sequences of page moves,
// it took 24-27 % less time. Single moves vary (compare like with like, move by move): in Chrome with six
// threads (quiet rounds) a 10° move took 6.7-6.9 s instead of 8.8 s and 5° moves 16-30 % less time, but a 5°
// move straight after a 10° one took 4-8 % longer; in Node single moves took 15-35 % less. Against a run
// whose intermediate substeps were 10x tighter (1e-4 m/s), a move's final cloth was 0.07-0.98 mm away on
// average (0.05-1.23 mm without the setting): within the default's own spread, though on a move where no
// fold flips it was up to 0.2 mm further on average (1.1 mm further at the 95th percentile). The bolero's
// folds can settle either way, 12-18 mm apart at a few vertices, with or without it.
// They live in pose-settings.json, which scripts/bake-pose-opening.mjs also reads.
// The opening sew (both arms at the base angle), precomputed by scripts/bake-pose-opening.mjs with the staged
// engine and these settings: <OPENING>-<l>-<r>.json (summary, counts, settings) and .bin.gz (cloth, flat, frames,
// triangles as the worker posts them).
const OPENING = "/workbench/pose-opening";
// Every sampled pose's final cloth, precomputed the same way by scripts/bake-pose-sewn.mjs: <SEWN>/<l>-<r>.json.
const SEWN = "/exhibits/pose/sewn";
// Once this tab's sew has landed, every pose (arms, trunk) is walked to live by the worker's live mode in checked
// 0.05 s steps; before that (and for another cloth) a pose is sewn in the nearest sampled pose.
const same = (a?: [number, number] | null, b?: [number, number] | null) => !!a && !!b && a[0] === b[0] && a[1] === b[1];

// Settings compared key by key, whatever order the JSON lists them in.
const canonical = (o: Record<string, unknown>) => JSON.stringify(Object.keys(o).sort().map(k => [k, o[k]]));

// Solver samples are [elapsed seconds, xyz...] with unequal intervals after a
// subdivision. The body uses the same fraction of the whole move. Keep the
// endpoint-only path for an older cached worker.
function sampleMove(from: Float32Array, to: Float32Array, samples: Float32Array | undefined, fraction: number, out: Float32Array) {
  if (fraction <= 0) { out.set(from); return; }
  if (fraction >= 1) { out.set(to); return; }
  let a = from, b = to, weight = fraction;
  const stride = from.length + 1;
  if (samples && samples.length > stride) {
    const time = fraction * samples[samples.length - stride];
    let k = 0;
    while (k + stride < samples.length && samples[k] < time) k += stride;
    const start = k ? samples[k - stride] : 0;
    if (k) a = samples.subarray(k - stride + 1, k);
    b = samples.subarray(k + 1, k + stride);
    weight = (time - start) / (samples[k] - start);
  }
  for (let j = 0; j < out.length; j++) out[j] = a[j] * (1 - weight) + b[j] * weight;
}

// The precomputed opening sew for both arms at `base`, or null when it is missing, made for another pose or other
// settings, or malformed: the page then simply waits for this tab's sew, as it always did.
async function readOpening(base: number): Promise<Sewn | null> {
  try {
    const stem = `${OPENING}-${base}-${base}`;
    const [record, packed] = await Promise.all([
      fetch(stem + ".json").then(r => (r.ok ? r.json() : null)),
      fetch(stem + ".bin.gz").then(r => (r.ok && r.body ? r.body : null)),
    ]);
    if (!record || !packed) return null;
    const { metadata_sha256, ...head } = record;
    const sha = async (data: BufferSource) => Array.from(new Uint8Array(await crypto.subtle.digest("SHA-256", data)),
      b => b.toString(16).padStart(2, "0")).join("");
    if (head.schema !== "ftx-pose-opening/1" || head.cloth !== undefined ||
        await sha(new TextEncoder().encode(JSON.stringify(head))) !== metadata_sha256 ||
        head.left !== base || head.right !== base || canonical(head.settings) !== canonical(SETTINGS)) return null;
    const bytes = await new Response(packed.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
    if (await sha(bytes) !== head.replay_sha256) return null;
    const { cloth, flat, frames, triangles } = head.counts as Record<string, number>;
    if ((cloth + flat + frames + triangles) * 4 !== bytes.byteLength || cloth !== head.summary.cloth_vertices * 3 ||
        flat !== head.summary.cloth_vertices * 2 || frames !== head.summary.frames.count * cloth ||
        triangles !== head.summary.cloth_triangles * 3) return null;
    let at = 0;
    const take = (n: number) => { const a = new Float32Array(bytes, at, n); at += n * 4; return a; };
    const out = { cloth: take(cloth), flat: take(flat), frames: take(frames) };
    return { left: base, right: base, seconds: 0, summary: head.summary, ...out, triangles: new Uint32Array(bytes, at, triangles) };
  } catch {
    return null;
  }
}

type StandIn = { left: number; right: number; cloth: Float32Array; flags: string[] };
// A sampled pose the same engine refused when it was precomputed (the refusal's code, e.g. "not_converged").
type Refusal = { left: number; right: number; refused: string };

// A sampled pose's precomputed final cloth or refusal, or null when it is missing, made for another pose or other
// settings, or malformed (the page then waits for this tab's sew, as it always did).
async function readStandIn(pose: [number, number]): Promise<StandIn | Refusal | null> {
  try {
    const r = await fetch(`${SEWN}/${pose[0]}-${pose[1]}.json`);
    if (!r.ok) return null;
    const s = await r.json();
    if (s.schema !== "ftx-pose-sewn/1" || s.left !== pose[0] || s.right !== pose[1] ||
      canonical(s.settings) !== canonical(SETTINGS)) return null;
    if (typeof s.refused === "string") {
      return { left: s.left, right: s.right, refused: /^refused \(([a-z_]+)\)/.exec(s.refused)?.[1] ?? "refused" };
    }
    if (typeof s.cloth_f32_base64 !== "string") return null;
    const bytes = Uint8Array.from(atob(s.cloth_f32_base64), c => c.charCodeAt(0));
    if (bytes.length !== s.cloth_vertices * 12) return null;
    return { left: s.left, right: s.right, cloth: new Float32Array(bytes.buffer), flags: s.flags ?? [] };
  } catch {
    return null;
  }
}

/** An orthonormal frame (as a rotation matrix's columns) from three points: along a→b, then toward c. */
function neckBasis([a, b, c]: [THREE.Vector3, THREE.Vector3, THREE.Vector3]) {
  const e1 = b.clone().sub(a).normalize();
  const t = c.clone().sub(a);
  const e2 = t.sub(e1.clone().multiplyScalar(e1.dot(t))).normalize();
  const e3 = new THREE.Vector3().crossVectors(e1, e2);
  return new THREE.Matrix4().makeBasis(e1, e2, e3);
}

const nearest = (angles: number[], a: number) => angles.reduce((best, x) => Math.abs(x - a) < Math.abs(best - a) ? x : best, angles[0]);

export default function PoseScene({ onStatus, command }: {
  onStatus: (status: PoseStatus) => void;
  command: React.MutableRefObject<((c: PoseCommand) => void) | null>;
}) {
  const host = useRef<HTMLDivElement>(null);
  const report = useRef(onStatus);
  useEffect(() => { report.current = onStatus; }, [onStatus]);

  useEffect(() => {
    const surface = host.current;
    if (!surface) return;
    const status: PoseStatus = { phase: "loading", lines: [], angles: [], shown: [35, 35] };
    const publish = () => report.current({ ...status, lines: [...status.lines], shown: [...status.shown] });
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "high-performance" });
    } catch {
      Object.assign(status, { phase: "failed", message: "This browser could not start WebGL, which the 3D view needs." });
      publish();
      return;
    }
    const canvas = renderer.domElement;
    canvas.style.cssText = "width:100%;height:100%;display:block";
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", "A child's form wearing a bolero. Drag an arm up or down to pose it; when you let go, the solver walks the form and the jacket to that pose live, in short checked steps, and lets the cloth settle. Drag elsewhere to turn the view, right-drag to move it, pinch or hold Control or Command while scrolling to zoom.");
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
    orbit.maxDistance = 4;
    orbit.minPolarAngle = 0.25;
    orbit.maxPolarAngle = 1.75;
    let dirty = true, alive = true;
    const paint = () => { dirty = true; };
    const homeTarget = new THREE.Vector3(0, 0.75, 0);
    const home = () => {
      orbit.target.copy(homeTarget);
      camera.position.copy(homeTarget).add(new THREE.Vector3(0.55, 0.1, 1.75));
      orbit.update();
      paint();
    };
    home();
    const look = fullControls(orbit, canvas, { paint, home, turnKeys: true });
    // An arm is dragged with one finger, so the view keeps every touch on the canvas.
    canvas.style.touchAction = "none";
    const resize = () => {
      const w = surface.clientWidth, h = surface.clientHeight;
      if (!w || !h) return;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      paint();
    };
    const observer = new ResizeObserver(resize);
    observer.observe(surface);
    resize();

    const disposables: { dispose(): void }[] = [];
    let form: Form | null = null;
    let bodyGeometry: THREE.BufferGeometry | null = null, bodyMesh: THREE.Mesh | null = null;
    const formInset = 0.0025;
    let insetPoints = new Float32Array(0), posePoints = new Float32Array(0), insetVersion = -1;
    function displayedForm() {
      if (!bodyGeometry?.index) return;
      const p = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
      if (insetVersion !== p.version) {
        const normal = bodyGeometry.getAttribute("normal");
        if (insetPoints.length !== p.array.length) insetPoints = new Float32Array(p.array.length);
        for (let i = 0; i < insetPoints.length; i++) insetPoints[i] = p.array[i] - formInset * normal.array[i];
        insetVersion = p.version;
      }
      return { points: insetPoints, triangles: bodyGeometry.index.array };
    }
    let armOf = Uint8Array.from([]);
    let garment: ReturnType<typeof dressCloth> | null = null;
    let sewn: Sewn | null = null;
    // The precomputed opening sew while it stands in for this tab's own (see dressOpening); then null.
    let opening: Sewn | null = null;
    // A later sew's precomputed final cloth while it stands in for this tab's (see dressStandIn); then null.
    let standIn: StandIn | null = null;
    const standIns = new Map<string, Promise<StandIn | Refusal | null>>();
    // Actual worker refusals survive replacement workers, but are rechecked against current engine
    // and input bytes before reuse. Bounded to 128 poses, with no persistent user-data cache.
    const refusals = new Map<string, unknown>();
    // The note `noteRefusal` put up, so a sew of that pose that lands after all takes that note (only) down.
    let refusalNote: string | null = null;
    let replay: { began: number } | null = null;
    let worker: Worker | null = null, sewing: [number, number] | null = null;
    // The jacket's present positions (solver frame), where a live walk starts from; null while no worker holds a
    // sewn session (from the start of a sew until it is dressed).
    let clothNow: Float32Array | null = null;
    let raf = 0;
    // The fabric the jacket is (being) sewn in. Precomputed sews exist only for the pattern's own fabric.
    let fabric: DrapeMaterial = DEFAULT_MATERIAL;
    status.fabric = fabric.id;
    // Live posing (worker "live" mode): `target` is the pose being walked to; each solver step that lands is
    // drawn between the cloth on show and the new one over about as long as that step took to solve (`tween`),
    // so the jacket moves continuously at the solver's own pace instead of jumping a step at a time.
    let target: [number, number] | null = null;
    // Accepted steps are continuous across retargets. Only the latest target may end the walk.
    let liveId = 0;
    // The trunk channels' values on show and being walked to (empty where the form or engine has none).
    let shownExtra: number[] = [], targetExtra: number[] | null = null;
    let tween: { from: Float32Array; to: Float32Array; samples?: Float32Array; fromPose: [number, number]; toPose: [number, number]; fromExtra: number[]; toExtra: number[]; began: number; span: number } | null = null;
    let lastTarget = 0;
    let ghost: { geometry: THREE.BufferGeometry; mesh: THREE.Mesh; arms: THREE.BufferAttribute; all: THREE.BufferAttribute } | null = null;
    // The neck cap and the neck-ring vertices it follows (see readForm's handler).
    let capRig: { cap: THREE.Mesh; ring: number[]; idx: [number, number, number]; restBasis: THREE.Matrix4; restCentroid: THREE.Vector3; restPosition: THREE.Vector3 } | null = null;

    function setBody(left: number, right: number, extra: number[] = shownExtra) {
      if (!form || !bodyGeometry) return;
      const attribute = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
      toThree(posed(form, left, right, extra, posePoints), attribute.array as Float32Array);
      attribute.needsUpdate = true;
      bodyGeometry.computeVertexNormals();
      bodyGeometry.computeBoundingSphere();
      status.shown = [left, right];
      shownExtra = extra;
      status.extra = extra;
      if (capRig) {
        const p = (v: number) => new THREE.Vector3(attribute.getX(v), attribute.getY(v), attribute.getZ(v));
        const now = neckBasis(capRig.idx.map(p) as [THREE.Vector3, THREE.Vector3, THREE.Vector3]);
        const turn = new THREE.Matrix4().multiplyMatrices(now, capRig.restBasis.clone().transpose());
        const centroid = capRig.ring.reduce((s, v) => s.add(p(v)), new THREE.Vector3()).multiplyScalar(1 / capRig.ring.length);
        capRig.cap.position.copy(capRig.restPosition).sub(capRig.restCentroid).applyMatrix4(turn).add(centroid);
        capRig.cap.quaternion.setFromRotationMatrix(turn);
      }
      // The jacket on show belongs to one pose; in any other it would cut through the arms, a sew's replay
      // included (an arm dragged during it). During a live walk the jacket is the solver's own state at the form's
      // shown pose, so it stays.
      if (garment) garment.mesh.visible = same(status.shown, status.sewn ?? null) || !!tween || !!target;
      paint();
    }

    // The ghost: where the visitor is pulling the arms, drawn faintly until the solver has walked them there.
    function showGhost() {
      if (!form || !ghost) return;
      const extra = targetExtra ?? shownExtra;
      const trunk = extra.some((v, k) => Math.abs(v - (shownExtra[k] ?? v)) > 0.75);
      const away = !!target && (trunk || Math.max(Math.abs(target[0] - status.shown[0]), Math.abs(target[1] - status.shown[1])) > 0.75);
      ghost.mesh.visible = away;
      if (away) {
        // A trunk move ghosts the whole upper body; an arm move only the arms.
        ghost.geometry.setIndex(trunk ? ghost.all : ghost.arms);
        const attribute = ghost.geometry.getAttribute("position") as THREE.BufferAttribute;
        toThree(posed(form, target![0], target![1], extra, posePoints), attribute.array as Float32Array);
        attribute.needsUpdate = true;
        ghost.geometry.computeVertexNormals();
      }
      paint();
    }

    // Live posing is possible once this tab's own sew has landed (the worker holds the session).
    const liveReady = () => !!worker && !!clothNow && !sewing;

    function goLive(pose: [number, number], extra?: number[]) {
      if (!form || !worker) return;
      const angles = form.angles;
      const want: [number, number] = [THREE.MathUtils.clamp(pose[0], angles[0], angles[angles.length - 1]), THREE.MathUtils.clamp(pose[1], angles[0], angles[angles.length - 1])];
      // The trunk's target: as asked, or where it is going or stands now; each clamped to its sampled range.
      const live = status.channels ?? [];
      const wantExtra = live.map((c, k) => THREE.MathUtils.clamp((extra ?? targetExtra ?? shownExtra)[k] ?? c.base, c.values[0], c.values[c.values.length - 1]));
      // A sew's fold-up still replaying ends on the sewn jacket the walk starts from.
      if (replay && garment && clothNow) { replay = null; garment.update(toThree(clothNow)); }
      if (!tween && status.sewn && !same(status.shown, status.sewn)) setBody(...status.sewn);
      const fresh = !target;
      target = want;
      targetExtra = wantExtra;
      worker.postMessage({ type: "live", id: ++liveId, left: want[0], right: want[1], extra: wantExtra });
      if (fresh || !status.live) status.live = { target: want, targetExtra: wantExtra, steps: 0, clothSeconds: 0, wallSeconds: 0, speedMs: 0, settling: false };
      else status.live = { ...status.live, target: want, targetExtra: wantExtra, settling: false, rested: undefined, quiet: undefined };
      Object.assign(status, { phase: "live", message: undefined });
      showGhost();
      publish();
    }

    // `force`: sew again even in the pose already sewn or being sewn (another fabric).
    function sew(pose: [number, number], force = false) {
      if (!force && same(pose, sewing)) return;
      if (!force && same(pose, status.sewn ?? null) && !sewing && clothNow) {
        // The worker has already accepted this endpoint; finish any replay before reporting it ready.
        replay = null;
        setBody(pose[0], pose[1]);
        if (garment) {
          garment.update(toThree(clothNow));
          garment.mesh.visible = true;
        }
        status.phase = "ready";
        publish();
        return;
      }
      // A sew in progress is for a pose the visitor has left: drop it and start this one. The old worker takes
      // the session a walk would start from with it. The jacket stays on show only if it has settled in the pose
      // shown (one caught in a walk or a sew's replay would hang over the new pose while it sews), and never when
      // the cloth changes (`force`): the old cloth would stand in for the new one while it sews.
      const settled = same(status.shown, status.sewn ?? null) && !replay && !tween && !force;
      clothNow = null;
      target = null;
      targetExtra = null;
      tween = null;
      status.live = undefined;
      if (ghost) ghost.mesh.visible = false;
      if (garment) garment.mesh.visible = settled;
      worker?.terminate();
      worker = new Worker("/labs/pose-worker.mjs?v=2", { type: "module" });
      const activeWorker = worker;
      worker.onmessage = event => { if (worker === activeWorker) onWorker(event); };
      worker.onerror = (e) => {
        if (!alive || worker !== activeWorker) return;
        Object.assign(status, { phase: "failed", message: e.message || "The solver worker stopped." }); publish();
      };
      sewing = pose;
      replay = null;
      // A precomputed jacket left behind for another pose is off the form: its pose and warnings go with it, so
      // the readout does not describe a jacket nobody can see (the last live sew's time stays, which is true).
      if (status.precomputed && !settled) Object.assign(status, { sewn: undefined, precomputed: undefined, flags: undefined });
      // A cloth switch invalidates the previous sew, including its replay and readout.
      if (force) {
        opening = null;
        Object.assign(status, { sewn: undefined, flags: undefined, sewSeconds: undefined, resumed: undefined });
      }
      status.fabric = fabric.id;
      Object.assign(status, { phase: "sewing", sewingSince: performance.now(), lines: [], message: undefined });
      publish();
      const own = fabric.id === DEFAULT_MATERIAL.id;
      const key = `${pose[0]}-${pose[1]}${own ? "" : `@${fabric.id}`}`;
      const atBase = form && pose[0] === form.baseDeg && pose[1] === form.baseDeg;
      const settings = atBase && fabric.openingSettleLimit
        ? { ...SETTINGS, max_settle_steps: fabric.openingSettleLimit } : SETTINGS;
      worker.postMessage({ type: "sew", body: BODY, pattern: PATTERN, fit: FIT, settings, left: pose[0], right: pose[1],
        recorded: own ? `${SEWN}/${pose[0]}-${pose[1]}.json` : undefined, previousRefusal: refusals.get(key),
        fabric: own ? undefined : fabric.fabric,
        // The opening's checkpoint in this cloth: the worker resumes that very sew when its engine and inputs match,
        // else sews.
        state: atBase ? `${OPENING}-${key}` : undefined });
      // After the first sew the garment exists: a precomputed final cloth for this pose can go on at once (only
      // in the pattern's own fabric: no other is precomputed).
      standIn = null;
      if (sewn && own) {
        if (!standIns.has(key)) standIns.set(key, readStandIn(pose));
        standIns.get(key)!.then(s => {
          if (!alive || worker !== activeWorker || !s) return;
          if ("refused" in s) noteRefusal(s); else dressStandIn(s);
        });
      }
    }

    command.current = (c) => {
      if (!form) return;
      if (c.kind === "fabric") {
        const next = MATERIALS.find(m => m.id === c.id);
        if (!next || next.id === fabric.id) return;
        fabric = next;
        // Sew it on again in the sampled pose nearest the arms, the trunk straight (a sew starts in a sampled pose).
        const pose: [number, number] = [nearest(form.angles, status.shown[0]), nearest(form.angles, status.shown[1])];
        setBody(pose[0], pose[1], form.channels.map(ch => ch.base));
        sew(pose, true);
        return;
      }
      const straight = form.channels.map(ch => ch.base);
      if (c.kind === "pose") {
        if (liveReady()) goLive([c.left, c.right], c.extra);
        return;
      }
      // Once this tab's sew has landed, a pose is walked to live (moving the arms stands the trunk straight
      // first); before that it is sewn in the nearest sampled pose.
      if (liveReady()) { goLive([c.left, c.right], straight); return; }
      const pose: [number, number] = [nearest(form.angles, c.left), nearest(form.angles, c.right)];
      setBody(pose[0], pose[1]);
      sew(pose);
    };

    function onWorker(event: MessageEvent) {
      if (!alive) return;
      const reply = event.data;
      if (reply.type === "progress") {
        status.lines = [...status.lines.slice(-4), reply.line];
        publish();
      } else if (reply.type === "state") {
        if (!target || !clothNow) return;
        // A fast reply can arrive before the last display tween finished.
        // Every solver path begins at the last accepted cloth and body together.
        const toExtra: number[] = Array.isArray(reply.extra) ? reply.extra : shownExtra;
        tween = { from: clothNow, to: reply.cloth, samples: reply.samples,
          fromPose: tween?.toPose ?? [...status.shown], toPose: [reply.left, reply.right],
          fromExtra: tween?.toExtra ?? shownExtra, toExtra, began: performance.now(), span: Math.max(120, Math.min(2500, reply.wall * 1000)) };
        if (reply.selfContactMm == null) status.message = "This older solver cannot verify cloth self-contact during motion.";
        clothNow = reply.cloth as Float32Array;
        status.sewn = [reply.left, reply.right];
        const l = status.live!;
        status.live = { ...l, steps: l.steps + 1, clothSeconds: l.clothSeconds + 0.05, wallSeconds: l.wallSeconds + reply.wall,
          speedMs: reply.speed, selfContactMm: reply.selfContactMm, settling: reply.settling && reply.id === liveId };
        publish();
      } else if (reply.type === "rest") {
        if (!target || reply.id !== liveId) return;
        target = null;
        targetExtra = null;
        if (status.live) status.live = { ...status.live, rested: true, quiet: reply.quiet, speedMs: reply.speed, settling: false };
        Object.assign(status, { phase: "ready", sewn: [reply.left, reply.right] });
        showGhost();
        publish();
      } else if (reply.type === "live-failed") {
        if (!target || reply.id !== liveId) return;
        target = null;
        targetExtra = null;
        showGhost();
        if (status.live) status.live = { ...status.live, target: status.sewn ?? status.shown,
          targetExtra: tween?.toExtra ?? shownExtra, settling: false };
        Object.assign(status, { phase: "ready", message: `The solver kept the last accepted pose. It refused the next step. ${reply.message}` });
        publish();
      } else if (reply.type === "failed") {
        if (!same([reply.left, reply.right], sewing)) return;
        if (reply.refusal) {
          const key = `${reply.left}-${reply.right}${fabric.id === DEFAULT_MATERIAL.id ? "" : `@${fabric.id}`}`;
          refusals.delete(key);
          refusals.set(key, reply.refusal);
          if (refusals.size > 128) refusals.delete(refusals.keys().next().value!);
        }
        sewing = null;
        // This tab's engine refused the pose the precomputed opening shows: take that jacket off the form too.
        if (opening && same([opening.left, opening.right], [reply.left, reply.right])) {
          opening = null;
          sewn = null;
          replay = null;
          Object.assign(status, { sewn: undefined, precomputed: undefined, flags: undefined });
          if (garment) garment.mesh.visible = false;
        }
        // The same for a later pose's stand-in (the garment and the last live sew stay as they were).
        if (standIn && same([standIn.left, standIn.right], [reply.left, reply.right])) {
          standIn = null;
          Object.assign(status, { sewn: undefined, precomputed: undefined, flags: undefined });
          if (garment) garment.mesh.visible = false;
        }
        Object.assign(status, { phase: "ready", sewingSince: undefined, message: reply.reused
          ? `The solver already refused this pose with these exact inputs; the recorded result was reused without repeating the solve: ${reply.message}`
          : `The solver refused to sew the jacket on in this pose: ${reply.message}` });
        publish();
      } else if (reply.type === "sewn") {
        if (!same([reply.left, reply.right], sewing)) return;
        refusals.delete(`${reply.left}-${reply.right}${fabric.id === DEFAULT_MATERIAL.id ? "" : `@${fabric.id}`}`);
        sewing = null;
        // A sew starts with the trunk straight; its channels are live only where the engine reports them too.
        const engineChannels = (reply as Sewn & { summary: { channels?: { name: string }[] } }).summary.channels ?? [];
        status.channels = form && engineChannels.length && form.channels.length === engineChannels.length
          && form.channels.every((c, k) => c.name === engineChannels[k].name)
          ? form.channels.map(c => ({ name: c.name, values: c.values, base: c.base })) : undefined;
        shownExtra = form ? form.channels.map(c => c.base) : [];
        dress(reply as Sewn);
      }
    }

    // dress invalidates the mesh on a change of cut, panel assignment or topology.
    // The look the garment on show was made with: another fabric makes the garment again in its look.
    let wornLook: DrapeMaterial["look"] | null = null;
    function wear(next: Sewn) {
      const n = next.summary.cloth_vertices;
      if (garment && sewn && sewn.summary.cloth_vertices === n && wornLook === fabric.look) return garment;
      if (garment) { scene.remove(garment.mesh); garment.dispose(); }
      wornLook = fabric.look;
      garment = dressCloth({
        vertices: n, triangles: next.triangles,
        seams: next.summary.seams.map(s => ({ side_a: s.side_a, side_b: s.side_b })),
        panels: Object.fromEntries(next.summary.pieces.map(p => [p.id, [p.first, p.end] as [number, number]])),
      }, Float32Array.from(next.flat, v => v / 1000), fabric.look, {
        sewn: toThree(next.cloth), edge: fabric.edge ?? "braid", roundOutline: true, form: () => displayedForm(),
      });
      garment.tintAmount.value = 0;
      scene.add(garment.mesh);
      return garment;
    }

    function dress(arrived: Sewn) {
      const n = arrived.summary.cloth_vertices;
      // The precomputed opening on show is this very sew when the pose and every cloth coordinate agree: its
      // replay (running or done) stands, and this tab's sew only unlocks posing. Otherwise it is replaced.
      const shown = opening;
      opening = null;
      const stood = standIn;
      standIn = null;
      const samePose = !!shown && same([shown.left, shown.right], [arrived.left, arrived.right]);
      const equal = (a: ArrayLike<number>, b: ArrayLike<number>) => a.length === b.length && Array.prototype.every.call(a, (v: number, i: number) => v === b[i]);
      const cut = arrived.summary;
      const sameMesh = sewn && sewn.summary.cloth_vertices === n &&
        equal(sewn.triangles, arrived.triangles) && equal(sewn.flat, arrived.flat) &&
        sewn.summary.pieces.length === cut.pieces.length && sewn.summary.pieces.every((piece, i) =>
          piece.id === cut.pieces[i].id && piece.first === cut.pieces[i].first && piece.end === cut.pieces[i].end) &&
        sewn.summary.seams.length === cut.seams.length && sewn.summary.seams.every((seam, i) =>
          equal(seam.side_a, cut.seams[i].side_a) && equal(seam.side_b, cut.seams[i].side_b));
      const openingMatched = samePose && sameMesh && equal(shown!.cloth, arrived.cloth);
      // A sew resumed from the opening's checkpoint brings no fold-up of its own: the opening's is this very sew's.
      const next = openingMatched && arrived.frames.length === 0 ? { ...arrived, frames: shown!.frames } : arrived;
      if (samePose && !openingMatched) {
        console.warn("The posing room's precomputed opening differs from this engine's sew: run scripts/bake-pose-opening.mjs.");
      }
      // A later pose's stand-in on show is this sew under the same test; its garment is the last live sew's.
      const standPose = !!stood && same([stood.left, stood.right], [next.left, next.right]);
      const standMatched = standPose && sameMesh && equal(stood!.cloth, next.cloth);
      if (standPose && !standMatched) {
        console.warn("The posing room's precomputed pose differs from this engine's sew: run scripts/bake-pose-sewn.mjs.");
      }
      const matched = openingMatched || standMatched;
      // A garment made from an opening that is not this sew carries that package's topology: make it again.
      if (!sameMesh || (shown && !openingMatched)) sewn = null;
      const worn = wear(next);
      sewn = next;
      clothNow = next.cloth;
      Object.assign(status, {
        sewn: [next.left, next.right], sewSeconds: next.seconds, resumed: !!next.resumed, clothVertices: n,
        sewingSince: undefined, flags: next.summary.report?.gating ?? [], precomputed: undefined,
      });
      if (refusalNote !== null && status.message === refusalNote) status.message = undefined;
      refusalNote = null;
      // An arm still held away when the sew lands: the jacket stays off the form (as in setBody) until the arm
      // is back in the sewn pose; letting go elsewhere moves it there or sews it on again (`up`).
      worn.mesh.visible = same(status.shown, status.sewn ?? null);
      if (matched) {
        if (!replay) worn.update(toThree(next.cloth));
        status.phase = replay ? "replay" : "ready";
      } else if (next.frames.length > 0 && !matchMedia("(prefers-reduced-motion: reduce)").matches) {
        replay = { began: -1 };
        status.phase = "replay";
      } else {
        worn.update(toThree(next.cloth));
        status.phase = "ready";
      }
      publish();
      paint();
    }

    // The opening sew, precomputed with the staged engine and these settings, stands in while this tab sews the
    // same pose: the form is dressed and the fold-up plays at once, instead of a bare form until the sew lands.
    // It is used only while that very sew runs, nothing has landed and the arms have not moved. Nothing can be
    // walked live before this tab's sew lands (`clothNow` stays null, so `liveReady` and `sew`'s no-op refuse),
    // and `dress` keeps it only if every coordinate agrees.
    function dressOpening(next: Sewn) {
      if (sewn || !same(sewing, [next.left, next.right]) || !same(status.shown, [next.left, next.right])) return;
      const worn = wear(next);
      opening = next;
      sewn = next;
      Object.assign(status, {
        sewn: [next.left, next.right], clothVertices: next.summary.cloth_vertices, precomputed: true,
        flags: next.summary.report?.gating ?? [],
      });
      worn.mesh.visible = true;
      if (!matchMedia("(prefers-reduced-motion: reduce)").matches) replay = { began: -1 };
      else worn.update(toThree(next.cloth));
      publish();
      paint();
    }

    // A later sew's precomputed final cloth (no fold-up: the opening told that story) goes on the form at once
    // while this tab sews the same pose, on the garment an earlier live sew made. Same rules as the opening: only
    // while that sew runs with the arms in its pose, nothing movable until it lands, kept only if equal.
    function dressStandIn(next: StandIn) {
      if (!garment || !sewn || clothNow || !same(sewing, [next.left, next.right]) || !same(status.shown, [next.left, next.right])) return;
      if (next.cloth.length !== sewn.summary.cloth_vertices * 3) return;
      standIn = next;
      replay = null;
      Object.assign(status, { sewn: [next.left, next.right], precomputed: true, flags: next.flags });
      // The garment an earlier sew made may wear another cloth's look (a switch back to the pattern's own cloth):
      // make it again in this cloth's (same topology: the same pattern and mesh).
      const worn = wear(sewn);
      worn.update(toThree(next.cloth));
      worn.mesh.visible = true;
      publish();
      paint();
    }

    // A prior refusal is a hint until the worker checks every source hash. Old records without hashes
    // never prevent a fresh solve; choosing another pose cancels the check or the running solver.
    function noteRefusal(next: Refusal) {
      if (!same(sewing, [next.left, next.right]) || status.message) return;
      refusalNote = `A previous sew refused this pose when it was precomputed (${next.refused}). This tab reuses ` +
        "that result only if the solver and all inputs still match; otherwise it retries. Choose another pose to stop.";
      status.message = refusalNote;
      publish();
    }

    // The opening downloads alongside the form (its name needs only the header's base angle, 11 KB), so the
    // jacket can go on as soon as the form is drawn.
    const openingRead = fetch(BODY + ".json").then(r => (r.ok ? r.json() : null))
      .then(h => (h ? readOpening(h.base_arm_deg) : null)).catch(() => null);
    readForm(BODY).then(f => {
      if (!alive) return;
      form = f;
      posePoints = new Float32Array(f.base.length);
      status.angles = f.angles;
      // The form: a plain tailor's form, cut below the waist, on a turned stand.
      bodyGeometry = new THREE.BufferGeometry();
      bodyGeometry.setAttribute("position", new THREE.BufferAttribute(new Float32Array(f.base.length), 3));
      bodyGeometry.setIndex(new THREE.BufferAttribute(f.triangles, 1));
      const plaster = formMaterial(undefined, { inset: formInset });
      bodyMesh = new THREE.Mesh(bodyGeometry, plaster);
      bodyMesh.castShadow = bodyMesh.receiveShadow = true;
      scene.add(bodyMesh);
      disposables.push(bodyGeometry, plaster);
      armOf = new Uint8Array(f.base.length / 3);
      f.arms.forEach((arm, side) => arm.indices.forEach(v => { armOf[v] = side + 1; }));
      setBody(f.baseDeg, f.baseDeg);
      // A tailor's form has no head: it ends a little above the side-neck point under a turned cap. The head's
      // triangles are left out (not clipped by a plane, which would also cut off a raised arm); the cap
      // covers the stepped edge they leave.
      const floorY = f.floorMm / 1000, neckY = floorY + (f.neckMm + 30) / 1000;
      {
        const at = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
        const head = (v: number) => !armOf[v] && at.getY(v) > neckY + 0.006;
        const kept: number[] = [];
        for (let t = 0; t < f.triangles.length; t += 3) {
          const [a, b, c] = [f.triangles[t], f.triangles[t + 1], f.triangles[t + 2]];
          if (!(head(a) || head(b) || head(c))) kept.push(a, b, c);
        }
        bodyGeometry.setIndex(kept);
        bodyGeometry.computeVertexNormals();
        // The ghost arms: the arms' own triangles, drawn faintly where the visitor is pulling them.
        const armTriangles: number[] = [];
        for (let t = 0; t < kept.length; t += 3) if (armOf[kept[t]] || armOf[kept[t + 1]] || armOf[kept[t + 2]]) armTriangles.push(kept[t], kept[t + 1], kept[t + 2]);
        const ghostGeometry = new THREE.BufferGeometry();
        ghostGeometry.setAttribute("position", new THREE.BufferAttribute(new Float32Array(f.base.length), 3));
        const ghostArms = new THREE.Uint32BufferAttribute(armTriangles, 1), ghostAll = new THREE.Uint32BufferAttribute(kept, 1);
        ghostGeometry.setIndex(ghostArms);
        const ghostMaterial = new THREE.MeshBasicMaterial({ color: "#b5532f", transparent: true, opacity: 0.28, depthWrite: false });
        const ghostMesh = new THREE.Mesh(ghostGeometry, ghostMaterial);
        ghostMesh.visible = false;
        ghostMesh.renderOrder = 2;
        scene.add(ghostMesh);
        disposables.push(ghostGeometry, ghostMaterial);
        ghost = { geometry: ghostGeometry, mesh: ghostMesh, arms: ghostArms, all: ghostAll };
      }
      const positions = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
      const box = new THREE.Box3().setFromBufferAttribute(positions);
      box.max.y = Math.min(box.max.y, neckY);
      const neck = new THREE.Box3();
      const ring: number[] = [];
      for (let v = 0; v < positions.count; v++) {
        if (Math.abs(positions.getY(v) - neckY) < 0.006 && !armOf[v]) { neck.expandByPoint(new THREE.Vector3().fromBufferAttribute(positions, v)); ring.push(v); }
      }
      const walnut = new THREE.MeshStandardMaterial({ color: "#4a3a31", roughness: 0.5 });
      if (!neck.isEmpty()) {
        const cap = new THREE.Mesh(new THREE.CylinderGeometry(1, 1.04, 0.017, 64), walnut);
        const size = neck.getSize(new THREE.Vector3()), mid = neck.getCenter(new THREE.Vector3());
        cap.scale.set(size.x / 2 * 1.05, 1, size.z / 2 * 1.05);
        cap.position.set(mid.x, neckY + 0.0045, mid.z);
        cap.castShadow = cap.receiveShadow = true;
        scene.add(cap);
        disposables.push(cap.geometry);
        // The cap rides on the neck when the trunk bends, turns or leans: the ring's left-, right- and front-most
        // points give the neck's frame, and the cap takes the rotation that carries the rest frame to the posed one.
        const at = (v: number) => new THREE.Vector3().fromBufferAttribute(positions, v);
        const pick = (score: (p: THREE.Vector3) => number) => ring.reduce((best, v) => (score(at(v)) > score(at(best)) ? v : best), ring[0]);
        const idx: [number, number, number] = [pick(p => -p.x), pick(p => p.x), pick(p => p.z)];
        const centroid = ring.reduce((s, v) => s.add(at(v)), new THREE.Vector3()).multiplyScalar(1 / ring.length);
        capRig = { cap, ring, idx, restBasis: neckBasis(idx.map(at) as [THREE.Vector3, THREE.Vector3, THREE.Vector3]),
          restCentroid: centroid, restPosition: cap.position.clone() };
      }
      disposables.push(walnut);
      const cutY = f.cutMm === null ? box.min.y : floorY + f.cutMm / 1000;
      const centre = box.getCenter(new THREE.Vector3());
      const brass = new THREE.MeshStandardMaterial({ color: "#a08255", metalness: 0.5, roughness: 0.42 });
      const lacquer = new THREE.MeshStandardMaterial({ color: "#423b34", roughness: 0.52 });
      const pole = new THREE.Mesh(new THREE.CylinderGeometry(0.014, 0.016, cutY - floorY, 48), brass);
      pole.position.set(centre.x, (cutY + floorY) / 2, centre.z);
      const foot = new THREE.Mesh(new THREE.CylinderGeometry(0.1, 0.11, 0.014, 80), lacquer);
      foot.position.set(centre.x, floorY + 0.007, centre.z);
      for (const mesh of [pole, foot]) { mesh.castShadow = mesh.receiveShadow = true; scene.add(mesh); disposables.push(mesh.geometry); }
      disposables.push(brass, lacquer);
      const floor = shadowFloor(floorY, 0.22);
      scene.add(floor.mesh);
      disposables.push(floor);
      homeTarget.set(centre.x, (box.max.y + cutY) / 2 + 0.02, centre.z);
      look.retarget(homeTarget);
      home();
      look.setHome();
      studio.frame(new THREE.Vector3(centre.x, (box.max.y + floorY) / 2, centre.z), Math.max(0.5, (box.max.y - floorY) * 0.7));
      sew([f.baseDeg, f.baseDeg]);
      const openingWorker = worker;
      openingRead.then(pkg => { if (alive && worker === openingWorker && pkg) dressOpening(pkg); });
    }).catch(error => {
      Object.assign(status, { phase: "failed", message: String(error?.message ?? error) });
      publish();
    });

    // Dragging an arm moves the form at once; letting go moves the jacket there or sews it on again (`up`).
    const pointer = new THREE.Vector2(), ray = new THREE.Raycaster(), plane = new THREE.Plane(), hit = new THREE.Vector3();
    let dragging = 0, dragFrom = { y: 0, angle: 0 }, hover = 0;
    const aim = (event: PointerEvent) => {
      const rect = canvas.getBoundingClientRect();
      if (!rect.width || !rect.height) return false;
      pointer.set(((event.clientX - rect.left) / rect.width) * 2 - 1, -((event.clientY - rect.top) / rect.height) * 2 + 1);
      ray.setFromCamera(pointer, camera);
      return true;
    };
    // An arm is picked by a direct hit, or else by the arm point nearest the pointer's ray within 3.5 cm:
    // a child's arm is thin, and a visitor aims at the sleeve over it as often as at the arm itself.
    const point = new THREE.Vector3();
    const armAt = (event: PointerEvent) => {
      if (!form || !bodyMesh || !bodyGeometry || !aim(event)) return 0;
      const found = ray.intersectObject(bodyMesh, false)[0];
      if (found && found.faceIndex != null) {
        const arm = armOf[bodyGeometry.getIndex()!.getX(found.faceIndex * 3)];
        if (arm) return arm;
      }
      const positions = bodyGeometry.getAttribute("position") as THREE.BufferAttribute;
      let best = 0, nearest = 0.035 * 0.035;
      for (const [side, arm] of form.arms.entries()) {
        for (let k = 0; k < arm.indices.length; k += 2) {
          point.fromBufferAttribute(positions, arm.indices[k]);
          const d = ray.ray.distanceSqToPoint(point);
          // Not an arm seen through the torso.
          if (d < nearest && (!found || ray.ray.origin.distanceTo(point) < found.distance + 0.03)) { nearest = d; best = side + 1; }
        }
      }
      return best;
    };
    const angleAt = (event: PointerEvent, side: number) => {
      if (!form || !aim(event)) return status.shown[side];
      const s = form.shoulders[side];
      // The arms swing in the body's frontal plane. Seen nearly edge-on, follow the pointer's height instead.
      if (Math.abs(ray.ray.direction.z) < 0.3) return dragFrom.angle + (dragFrom.y - event.clientY) * 0.45;
      plane.set(new THREE.Vector3(0, 0, 1), -s.z);
      if (!ray.ray.intersectPlane(plane, hit)) return status.shown[side];
      const outward = (hit.x - s.x) * (Math.sign(s.x) || 1), down = s.y - hit.y;
      return THREE.MathUtils.radToDeg(Math.atan2(outward, down));
    };
    const down = (event: PointerEvent) => {
      if (event.button !== 0 || !event.isPrimary || !form) return;
      const arm = armAt(event);
      if (!arm) return;
      dragging = arm;
      dragFrom = { y: event.clientY, angle: (target ?? status.shown)[arm - 1] };
      orbit.enabled = false;
      canvas.setPointerCapture(event.pointerId);
      canvas.style.cursor = "grabbing";
      event.stopImmediatePropagation();
      event.preventDefault();
    };
    const move = (event: PointerEvent) => {
      if (!dragging) {
        if (event.pointerType === "mouse" && !event.buttons) {
          const arm = armAt(event);
          // Over an arm the cursor is a pointing hand ready to lift it; elsewhere the view's own grab cursor.
          if (arm !== hover) { hover = arm; canvas.style.cursor = arm ? "pointer" : "grab"; canvas.dataset.arm = String(arm); }
        }
        return;
      }
      if (!form) return;
      const side = dragging - 1, angles = form.angles;
      const angle = THREE.MathUtils.clamp(angleAt(event, side), angles[0], angles[angles.length - 1]);
      // Live: the pointer pulls a ghost arm; the solver walks the form's arm (and the jacket) after it.
      if (liveReady()) {
        const pose: [number, number] = [...(target ?? status.shown)];
        pose[side] = angle;
        const now = performance.now();
        if (now - lastTarget > 60) { lastTarget = now; goLive(pose, form.channels.map(ch => ch.base)); }
        else {
          // A delayed stop must not discard this pending pointer-up target.
          liveId++;
          target = pose;
          targetExtra = form.channels.map(ch => ch.base);
          showGhost();
        }
        event.preventDefault();
        return;
      }
      const pose: [number, number] = [...status.shown];
      pose[side] = angle;
      setBody(pose[0], pose[1]);
      publish();
      event.preventDefault();
    };
    function up(event: PointerEvent) {
      if (!dragging || !form) return;
      dragging = 0;
      orbit.enabled = true;
      if (canvas.hasPointerCapture(event.pointerId)) canvas.releasePointerCapture(event.pointerId);
      canvas.style.cursor = "pointer";
      // Live: the last pull is the target; the solver keeps walking there and lets the jacket settle.
      if (liveReady()) {
        // A sew may have finished while the user held the bare arm away from its sewn pose.
        const held = !tween && status.sewn && !same(status.shown, status.sewn);
        if (target || held) goLive(target ?? status.shown, form.channels.map(ch => ch.base));
        return;
      }
      // Before this tab's sew lands: let go (within half a degree) where the jacket already is, as a click does,
      // and the arm goes back under it; anywhere else the jacket is sewn on again in the nearest sampled pose.
      const released: [number, number] = [status.shown[0], status.shown[1]];
      const at = status.sewn;
      if (at && !sewing && Math.max(Math.abs(released[0] - at[0]), Math.abs(released[1] - at[1])) < 0.5) {
        setBody(at[0], at[1]);
        sew([at[0], at[1]]);
        return;
      }
      const pose: [number, number] = [nearest(form.angles, released[0]), nearest(form.angles, released[1])];
      setBody(pose[0], pose[1]);
      sew(pose);
    }
    canvas.addEventListener("pointerdown", down, true);
    canvas.addEventListener("pointermove", move);
    canvas.addEventListener("pointerup", up);
    canvas.addEventListener("pointercancel", up);
    const lost = (event: Event) => {
      event.preventDefault();
      Object.assign(status, { phase: "failed", message: "The 3D view lost its graphics context." });
      publish();
    };
    canvas.addEventListener("webglcontextlost", lost);

    // The replay: the solver's own frames, the flat pieces' journey to the form quickly, the sewing and the
    // hang at a pace the eye can follow.
    let blend = new Float32Array(0), renderCloth = new Float32Array(0);
    function prepareBlend(n: number) {
      if (blend.length !== n) {
        blend = new Float32Array(n);
        renderCloth = new Float32Array(n);
      }
    }
    function frame(now: number) {
      raf = requestAnimationFrame(frame);
      if (orbit.update()) dirty = true;
      // Draw the accepted trajectory and its form at the same instant.
      if (garment && tween) {
        // A worker reply can land after the browser stamped this animation frame.
        const f = Math.max(0, Math.min(1, (now - tween.began) / tween.span));
        const n = tween.to.length;
        prepareBlend(n);
        sampleMove(tween.from, tween.to, tween.samples, f, blend);
        // Cloth keeps moving during a still hold. Leave the form's positions,
        // normals and inset valid until an arm or a trunk channel actually moves.
        const left = tween.fromPose[0] + (tween.toPose[0] - tween.fromPose[0]) * f;
        const right = tween.fromPose[1] + (tween.toPose[1] - tween.fromPose[1]) * f;
        const extra = tween.toExtra.map((v, k) => (tween!.fromExtra[k] ?? v) + (v - (tween!.fromExtra[k] ?? v)) * f);
        if (left !== status.shown[0] || right !== status.shown[1] || extra.length !== shownExtra.length ||
            extra.some((v, k) => v !== shownExtra[k])) setBody(left, right, extra);
        garment.update(toThree(blend, renderCloth));
        if (f >= 1) {
          tween = null;
          if (target) showGhost();
          else if (ghost) ghost.mesh.visible = false;
          // A refusal or rest can arrive before the last displayed step reaches its endpoint.
          publish();
        }
        dirty = true;
      }
      if (sewn && garment && replay) {
        if (replay.began < 0) replay.began = now;
        const n = sewn.summary.cloth_vertices * 3, count = sewn.frames.length / n;
        const { fold, zip, sew: sewing_ } = sewn.summary.frames;
        const seconds = (now - replay.began) / 1000;
        const keys: [number, number][] = [[0, 0], [1.6, fold + zip - 1], [3.0, fold + zip + sewing_ - 1], [4.6, count - 1]];
        let k = 1;
        while (k < keys.length - 1 && seconds > keys[k][0]) k++;
        const [t0, f0] = keys[k - 1], [t1, f1] = keys[k];
        const at = Math.min(count - 1, f0 + (f1 - f0) * Math.min(1, Math.max(0, (seconds - t0) / (t1 - t0))));
        const i = Math.min(count - 2, Math.floor(at)), f = at - i;
        prepareBlend(n);
        for (let j = 0; j < n; j++) blend[j] = sewn.frames[i * n + j] * (1 - f) + sewn.frames[(i + 1) * n + j] * f;
        garment.update(toThree(blend, renderCloth));
        dirty = true;
        if (seconds >= keys[keys.length - 1][0]) {
          replay = null;
          garment.update(toThree(sewn.cloth));
          if (status.phase === "replay") { status.phase = "ready"; publish(); }
        }
      }
      if (dirty && alive) {
        studio.key.shadow.needsUpdate = true;
        renderer.render(scene, camera);
        dirty = false;
      }
    }
    raf = requestAnimationFrame(frame);

    return () => {
      alive = false;
      command.current = null;
      cancelAnimationFrame(raf);
      worker?.terminate();
      observer.disconnect();
      look.dispose();
      orbit.dispose();
      canvas.removeEventListener("pointerdown", down, true);
      canvas.removeEventListener("pointermove", move);
      canvas.removeEventListener("pointerup", up);
      canvas.removeEventListener("pointercancel", up);
      canvas.removeEventListener("webglcontextlost", lost);
      garment?.dispose();
      for (const item of disposables) item.dispose();
      studio.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
      canvas.remove();
    };
  }, [command]);

  return <div ref={host} className="pose-canvas" />;
}
