"use client";

import { useEffect, useRef, useState } from "react";
import * as T from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { formMaterial, lightStudio, prepareRenderer, shadowFloor } from "../atelier3d/studio";
import { fullControls } from "../atelier3d/viewControls";
import { dressCloth } from "../atelier3d/garment";
import type { DrapeLook } from "../atelier3d/SolverDrape";
import { posed, readForm, recordedSundress, skinMaterial, toThree, type Form } from "../doll/form";
import { skinColours, type Finish } from "../doll/figure";
import { insetDisplayForm } from "../atelier3d/cloth";
import { dressDetails } from "./styling";

// A sundress drape sitting down and standing up again on the whole reference form, replayed from a recorded solver
// trajectory. The published drape's last solver state was resumed in the browser engine on the posable form, then
// the form's sit channel (hip and knee flexion) was walked exactly as the posing room's live mode walks a pose: 40°
// a second in checked 0.05 s steps, then held until the cloth settled. Every later frame is the cloth after one
// accepted step; nothing between steps is drawn by hand. The recordings are made off the page (one browser-engine
// thread took tens of minutes per cloth).

const DIR = "/exhibits/sundress/sit/";
/** The baked whole form the dress was sewn onto (ftx-posable-body/1, with a `sit` channel). */
const FORM = DIR + "woman";

/** A packaged recording (`<stem>.json`); its arrays are in `<stem>.bin.gz`: u32 triangles, f32 flat pattern (mm),
 *  then the frames as i16 in `quantumMm` steps, the first absolute and each later one its change from the last. */
export interface SitRecording {
  schema: "ftx-sit-recording/1";
  fabric: { id: string; name: string; areal_g_m2: number; bending_Nm: number };
  /** Frame 0: the published drape (by its stem) whose last solver state was resumed, and that drape's arguments. */
  start: { kind: "resumed"; drape: string; frame: number; pc2Sha256: string; solverArguments: string[] };
  baseArmDeg: number; speedDegS: number; stepSeconds: number; quantumMm: number;
  /** The posing session's settings the cloth was moved with (the mesh and cloth model are the drape's). */
  settings: { spacing_mm: number; self_contact_mm: number; compression: number; motion_carry_mm: number };
  walks: { move: string; steps: number; wallSeconds: number; worstStepSeconds: number; finalMmS: number; settledUnder4MmS: boolean }[];
  /** The sit angle (degrees of hip and knee flexion) and the solver's wall time for each frame's step. */
  frames: { sit: number; wallSeconds: number }[];
  counts: { clothVertices: number; frames: number; triangles: number };
  pieces: { id: string; first: number; end: number }[];
  seams: { side_a: number[]; side_b: number[] }[];
  gating: string[];
}

const VIEWS = { "Three-quarter": { yaw: -0.75, lift: 0.1 }, Side: { yaw: -Math.PI / 2, lift: 0.04 }, Front: { yaw: 0, lift: 0.06 } } as const;
export type SitView = keyof typeof VIEWS;
export const SIT_VIEWS = Object.keys(VIEWS) as SitView[];

/** The recorded sit of one cloth. `onFrame` reports the frame on show; `segment` plays a stretch of frames. */
export default function SitStage({ stem, recording, look, view, segment, label, finish, onFrame, onFailure }: {
  stem: string; recording: SitRecording; look: DrapeLook; view: SitView;
  finish: Finish;
  /** Play from frame `from` to `to` at the cloth's own pace (one frame per 0.05 s); a new object restarts it. */
  segment: { from: number; to: number } | { at: number } | null;
  /** The canvas's accessible name. */
  label: string;
  onFrame: (frame: number) => void; onFailure: () => void;
}) {
  const host = useRef<HTMLDivElement>(null);
  const apply = useRef<{ show(frame: number): void; turn(view: SitView): void; refresh(): void } | null>(null);
  const callbacks = useRef({ onFrame, onFailure });
  const latest = useRef({ view, segment, label, finish });
  useEffect(() => { callbacks.current = { onFrame, onFailure }; latest.current = { view, segment, label, finish }; });

  useEffect(() => {
    const surface = host.current!, abort = new AbortController(), { signal } = abort;
    let renderer: T.WebGLRenderer;
    try { renderer = new T.WebGLRenderer({ alpha: true, antialias: true }); } catch { callbacks.current.onFailure(); return; }
    renderer.setClearColor(0, 0); prepareRenderer(renderer);
    const el = renderer.domElement; el.tabIndex = 0; el.setAttribute("role", "img");
    el.setAttribute("aria-label", latest.current.label);
    surface.appendChild(el);
    const scene = new T.Scene(), camera = new T.OrthographicCamera(-1, 1, 1, -1, 0.05, 12);
    const orbit = new OrbitControls(camera, el);
    orbit.minZoom = 0.6; orbit.maxZoom = 5; orbit.rotateSpeed = 0.72; orbit.minPolarAngle = 0.3; orbit.maxPolarAngle = 1.85;
    const studio = lightStudio(renderer, scene, "warm");
    const plaster = formMaterial(undefined, { inset: 0.0025 }), body = new T.BufferGeometry();
    const disposables: { dispose(): void }[] = [body, plaster];
    let aspect = 1, half = 0.6;
    const draw = () => renderer.render(scene, camera);
    const project = () => { Object.assign(camera, { left: -half * aspect, right: half * aspect, top: half, bottom: -half }); camera.updateProjectionMatrix(); };
    const resize = () => { const w = surface.clientWidth, h = surface.clientHeight; if (!w || !h) return; aspect = w / h; renderer.setSize(w, h, false); project(); draw(); };
    const observer = new ResizeObserver(resize); observer.observe(surface); resize();
    orbit.addEventListener("change", draw);
    const centre = new T.Vector3();
    const turn = (name: SitView) => {
      const { yaw, lift } = VIEWS[name];
      camera.zoom = 1; project(); orbit.target.copy(centre); view3d.retarget(orbit.target);
      camera.position.set(4 * Math.sin(yaw) * Math.cos(lift), 4 * Math.sin(lift), 4 * Math.cos(yaw) * Math.cos(lift)).add(centre);
      orbit.update(); draw();
    };
    const view3d = fullControls(orbit, el, { paint: draw, home: () => turn(latest.current.view), dark: true });
    const lost = (e: Event) => { e.preventDefault(); callbacks.current.onFailure(); };
    el.addEventListener("webglcontextlost", lost);

    const cloth = fetch(DIR + stem + ".bin.gz", { signal }).then(r => {
      if (!r.ok || !r.body) throw Error("Could not load the recording");
      return new Response(r.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
    });
    Promise.all([readForm(FORM), cloth]).then(([form, data]: [Form, ArrayBuffer]) => {
      if (signal.aborted) return;
      const { clothVertices: n, frames: frameCount, triangles: triangleCount } = recording.counts;
      const sitChannel = form.channels.findIndex(c => c.name === "sit");
      if (sitChannel < 0 || recording.frames.length !== frameCount) throw Error("Mismatched recording");
      let at = 0;
      const triangles = new Uint32Array(data, at, triangleCount); at += triangleCount * 4;
      const flat = new Float32Array(data, at, n * 2); at += n * 8;
      const steps = new Int16Array(data, at, frameCount * n * 3);
      if (at + steps.byteLength !== data.byteLength) throw Error("Mismatched recording");
      // Every frame decoded once: running sums of whole quanta, so no rounding accumulates.
      const frames = new Float32Array(frameCount * n * 3), sum = new Int32Array(n * 3), q = recording.quantumMm / 1000;
      for (let f = 0; f < frameCount; f++) {
        for (let i = 0; i < n * 3; i++) { sum[i] += steps[f * n * 3 + i]; frames[f * n * 3 + i] = sum[i] * q; }
      }
      const extra = (frame: number) => form.channels.map((c, k) => (k === sitChannel ? recording.frames[frame].sit : c.base));

      body.setAttribute("position", new T.BufferAttribute(new Float32Array(form.base.length), 3));
      body.setIndex(new T.BufferAttribute(form.triangles, 1));
      const figure = new T.Mesh(body, plaster); figure.castShadow = figure.receiveShadow = true; scene.add(figure);
      const floorY = form.floorMm / 1000;
      const floor = shadowFloor(floorY - 0.0005, 0.26); scene.add(floor.mesh); disposables.push(floor);
      const garment = dressCloth({
        vertices: n, triangles,
        seams: recording.seams.map(s => ({ side_a: s.side_a, side_b: s.side_b })),
        panels: Object.fromEntries(recording.pieces.map(p => [p.id, [p.first, p.end] as [number, number]])),
      }, Float32Array.from(flat, v => v / 1000), look.fabric, { sewn: toThree(frames.subarray(0, n * 3)), edge: look.edge ?? "hem" });
      garment.tintAmount.value = 0; garment.shell.detail = 1; scene.add(garment.mesh);
      disposables.push({ dispose() { garment.dispose(); } });

      // Frame the standing and the seated form together, so the camera never moves while the form sits.
      const seated = recording.walks[0]?.steps ?? 0;
      const bounds = new T.Box3();
      for (const frame of [0, seated]) bounds.union(new T.Box3().setFromArray(toThree(posed(form, recording.baseArmDeg, recording.baseArmDeg, extra(frame)))));
      bounds.getCenter(centre); const size = bounds.getSize(new T.Vector3());
      half = Math.max(size.y * 0.56, 0.3); floor.mesh.position.x = centre.x; floor.mesh.position.z = centre.z;
      studio.frame(centre, size.length() / 2);

      const cloth3 = new Float32Array(n * 3);
      let full: ReturnType<typeof recordedSundress> | undefined;
      let human: T.Mesh<T.BufferGeometry, T.MeshPhysicalMaterial> | undefined;
      let details: ReturnType<typeof dressDetails> | undefined;
      let shown = -1;
      const show = (frame: number) => {
        const f = Math.max(0, Math.min(frameCount - 1, Math.round(frame)));
        const finish = latest.current.finish;
        if (f === shown && el.dataset.finish === finish) return;
        const raw = posed(form, recording.baseArmDeg, recording.baseArmDeg, extra(f));
        toThree(raw, body.getAttribute("position").array as Float32Array);
        body.getAttribute("position").needsUpdate = true; body.computeVertexNormals();
        figure.visible = finish === "Linen";
        if (finish !== "Linen") {
          full ??= recordedSundress(form.base, form.triangles);
          // Linen is inset in its vertex shader. Use the same inset on the
          // freshly posed, hidden mesh for the skin under the dress.
          full.pose(raw, insetDisplayForm(body, .0025).points);
          if (!human) {
            human = new T.Mesh(full.geometry, skinMaterial());
            human.castShadow = human.receiveShadow = true;
            scene.add(human);
            details = dressDetails(human, draw);
            disposables.push(human.geometry, human.material, details);
          }
          details?.pose();
          human.material.color.set(skinColours[finish]);
        }
        if (human) human.visible = !figure.visible;
        el.dataset.finish = finish;
        if (f !== shown) garment.update(toThree(frames.subarray(f * n * 3, (f + 1) * n * 3), cloth3));
        studio.key.shadow.needsUpdate = true; shown = f; el.dataset.frame = String(f);
        draw(); callbacks.current.onFrame(f);
      };
      apply.current = { show, turn, refresh: () => show(shown) };
      el.dataset.ready = stem;
      const segment = latest.current.segment;
      show(segment && "at" in segment ? segment.at : 0); turn(latest.current.view);
    }).catch(() => { if (!signal.aborted) callbacks.current.onFailure(); });

    return () => {
      abort.abort(); apply.current = null;
      observer.disconnect(); view3d.dispose(); orbit.removeEventListener("change", draw); orbit.dispose();
      el.removeEventListener("webglcontextlost", lost);
      for (const item of disposables) item.dispose();
      studio.dispose(); renderer.dispose(); renderer.forceContextLoss(); el.remove();
    };
  }, [stem, recording, look]);

  useEffect(() => { apply.current?.turn(view); }, [view]);
  useEffect(() => { apply.current?.refresh(); }, [finish]);

  // A segment plays at the cloth's own pace: each recorded step is 0.05 s of cloth time.
  useEffect(() => {
    if (!segment) return;
    if ("at" in segment) { apply.current?.show(segment.at); return; }
    let raf = 0;
    const began = performance.now(), { from, to } = segment, sign = Math.sign(to - from) || 1;
    const tick = (now: number) => {
      const passed = Math.floor((now - began) / (recording.stepSeconds * 1000));
      const frame = from + sign * Math.min(Math.abs(to - from), passed);
      apply.current?.show(frame);
      if (frame !== to) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [segment, recording]);

  return <div className="sd-sewn-scene" ref={host} />;
}
