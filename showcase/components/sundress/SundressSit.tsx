"use client";

import dynamic from "next/dynamic";
import { useEffect, useRef, useState } from "react";
import type { SitRecording, SitView } from "./SitStage";
import { cuts, FigureFinishes, looks, lookOf, type DressCut, type DressChoice } from "./SundressSewn";
import { MATERIALS } from "../doll/materials";
import dressShirting from "../../public/exhibits/sundress/sit/dress-shirting.json";
import dressLeather from "../../public/exhibits/sundress/sit/dress-leather.json";
import dressDenim from "../../public/exhibits/sundress/sit/dress-denim.json";
import lightSilk from "../../public/exhibits/sundress/sit/light-silk.json";
import lightLinen from "../../public/exhibits/sundress/sit/light-linen.json";
import lightShirting from "../../public/exhibits/sundress/sit/light-shirting.json";
import lightDenim from "../../public/exhibits/sundress/sit/light-denim.json";
import DragHint from "../atelier3d/DragHint";

const Stage = dynamic(() => import("./SitStage"), { ssr: false });

// Each published sundress drape sitting down, one recorded solver trajectory per cut and cloth (see SitStage), keyed
// by the drape's stem. The headers are read here so that every number below comes from the recording itself.
const recordings: Record<string, SitRecording> = {
  "dress-shirting": dressShirting as SitRecording, "dress-denim": dressDenim as SitRecording,
  "dress-leather": dressLeather as SitRecording,
  "light-silk": lightSilk as SitRecording, "light-shirting": lightShirting as SitRecording,
  "light-linen": lightLinen as SitRecording, "light-denim": lightDenim as SitRecording,
};
/** The cloths a cut was recorded in, lightest first (the materials list's order). */
const clothsOf = (cut: DressCut) => MATERIALS.map(m => m.id).filter(id => `${cut}-${id}` in recordings);
/** The cuts with at least one recording. */
const CUTS = (["dress", "light"] as DressCut[]).filter(cut => clothsOf(cut).length > 0);
const VIEWS: SitView[] = ["Three-quarter", "Side", "Front"];
const startsFinished = () => matchMedia("(prefers-reduced-motion: reduce)").matches || new URLSearchParams(location.search).has("capture");
type Segment = { from: number; to: number } | { at: number };
const settled = (w: SitRecording["walks"][number], what: string) => w.settledUnder4MmS
  ? `${what}, no point of the cloth moved faster than 4 mm a second.`
  : `${what}, the steps stopped after 2 s of the cloth’s time with a point still moving at ${w.finalMmS} mm a second.`;

/** What the form is doing at a frame of a recording. */
function phase(r: SitRecording, frame: number) {
  const seated = r.walks[0].steps, sit = Math.round(r.frames[frame].sit);
  if (frame === 0) return "Draped, standing";
  const quiet = (w: SitRecording["walks"][number] | undefined) => w?.settledUnder4MmS ? "the cloth has settled" : "the cloth is still moving";
  if (frame <= seated) return sit < 45 ? `Sitting down · hips and knees at ${sit}°` : frame === seated ? `Seated · ${quiet(r.walks[0])}` : "Seated · the cloth settles";
  if (frame === r.frames.length - 1) return `Standing again · ${quiet(r.walks[1])}`;
  return sit > 0 ? `Standing up · hips and knees at ${sit}°` : "Standing · the cloth settles";
}

export default function SundressSit({ cut: pageCut, setCut, figure, tryOn, cloth: chosen, setCloth }: DressChoice) {
  // The page's cut, or a recorded one when the page's cut has no recording.
  const cut = CUTS.includes(pageCut) ? pageCut : CUTS[0];
  const cloths = clothsOf(cut);
  // Match the standing stage's fallback on a cut change.
  const cloth = chosen && cloths.includes(chosen) ? chosen : "shirting";
  const stem = `${cut}-${cloth}`, r = recordings[stem], seated = r.walks[0].steps, last = r.frames.length - 1;
  const [segment, setSegment] = useState<Segment>({ at: 0 });
  const [frame, setFrame] = useState(0);
  const [view, setView] = useState<SitView>("Three-quarter");
  const [failed, setFailed] = useState(false);
  const stage = useRef<HTMLDivElement>(null), offered = useRef(false), seatedNow = useRef(seated);
  useEffect(() => { seatedNow.current = seated; }, [seated]);
  const material = MATERIALS.find(m => m.id === cloth)!;
  const playing = "from" in segment && frame !== segment.to;
  // Another recording (a cloth or cut picked here or on the stage above) opens at its seated frame.
  const [shownStem, setShownStem] = useState(stem);
  if (shownStem !== stem) { setShownStem(stem); setFrame(seated); setSegment({ at: seated }); }

  // Offer the sit once, when most of the stage is in view; a visitor who prefers no motion sees the seated frame.
  useEffect(() => {
    if (startsFinished()) { offered.current = true; setSegment({ at: seatedNow.current }); return; }
    const watch = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting && !offered.current) { offered.current = true; setSegment({ from: 0, to: seatedNow.current }); }
    }, { threshold: 0.55 });
    if (stage.current) watch.observe(stage.current);
    return () => watch.disconnect();
  }, []);

  // A button pauses its own segment while it plays; otherwise it plays its segment from the start.
  const playingFrom = playing && "from" in segment ? segment.from : null;
  const play = (from: number, to: number) => { offered.current = true; setSegment(playingFrom === from ? { at: frame } : { from, to }); };
  const sit = r.walks[0], stand = r.walks[1];
  return <section className="sd-sewn sd-sit" id="sitting" aria-labelledby="sit-title">
    <div className="sd-sewn-board">
      {!failed && <FigureFinishes figure={figure} tryOn={tryOn}/>}
      <div className="sd-sewn-stage" ref={stage}>
        {failed ? <p className="sd-sewn-failed" role="status">3D unavailable: the recording could not be drawn here.</p> :
          <Stage stem={stem} recording={r} look={looks[lookOf(cloth)]} view={view} segment={segment} finish={figure?.finish ?? "Linen"}
            label={`The sundress, ${cuts[cut].name.toLowerCase()}, in ${material.name.toLowerCase()}, sitting down and standing up on the reference form, replayed from the solver's recorded steps`}
            onFrame={setFrame} onFailure={() => setFailed(true)} />}
        <p className="sd-sit-readout" aria-live="polite">{phase(r, Math.min(frame, last))}</p>
      </div>
      <div className="sd-sit-bar">
        <button type="button" onClick={() => play(0, seated)} disabled={failed} aria-pressed={playingFrom === 0}>{playingFrom === 0 ? "Pause" : "Sit down"}</button>
        <button type="button" onClick={() => play(seated, last)} disabled={failed} aria-pressed={playingFrom === seated}>{playingFrom === seated ? "Pause" : "Stand up"}</button>
        <input type="range" min={0} max={last} value={Math.min(frame, last)} disabled={failed} aria-label="Recorded step" aria-valuetext={phase(r, Math.min(frame, last))}
          onChange={e => { offered.current = true; setSegment({ at: Number(e.currentTarget.value) }); }} />
        <span>Step {Math.min(frame, last)} of {last}</span>
      </div>
      <div className="sd-cloths" role="group" aria-label="Skirt cut of the sitting dress">{CUTS.map(id =>
        <button type="button" key={id} aria-pressed={cut === id} disabled={failed}
          onClick={() => setCut(id)}>{cuts[id].name}</button>)}</div>
      <div className="sd-cloths" role="group" aria-label="Cloth the sitting dress is sewn in">{cloths.map(id =>
        <button type="button" key={id} aria-pressed={cloth === id} disabled={failed}
          onClick={() => setCloth(id)}>{MATERIALS.find(m => m.id === id)!.name}</button>)}</div>
      <div className="sd-viewbar"><div>{VIEWS.map(v => <button type="button" key={v} aria-pressed={view === v} disabled={failed} onClick={() => setView(v)}>{v}</button>)}</div>
        <p><DragHint/></p></div>
    </div>
    <div className="sd-sewn-text">
      <p className="kicker">Recorded solver steps</p>
      <h3 id="sit-title">Sitting down · {cuts[cut].name.toLowerCase()} · {material.name.toLowerCase()}</h3>
      <p>{chosen === "unsourced"
        ? "The solver default has no sitting recording. This comparison uses cotton shirting in the same cut."
        : "The recording starts with the settled dress in the same cut and cloth as the standing view."}{" "}
        The hips and knees bend from 0° to 45° at {r.speedDegS}° a second, hold while the cloth settles, then straighten
        again. Each frame is one solver step of {r.stepSeconds * 1000} ms.</p>
      <p>Every frame is the browser engine’s own solver step, recorded and replayed here at the cloth’s pace. For a live
        solve, the posing room moves a lighter jacket as you pose it.</p>
      <dl className="sd-readings">
        <div><dt>Steps sitting down</dt><dd>{sit.steps}</dd></div>
        <div><dt>Steps standing up</dt><dd>{stand ? stand.steps : "–"}</dd></div>
        <div><dt>Cloth’s time</dt><dd>{((sit.steps + (stand?.steps ?? 0)) * r.stepSeconds).toFixed(2)} s</dd></div>
      </dl>
      <p>{settled(sit, "Seated")} {stand && settled(stand, "Standing again")} The cloth is {r.fabric.name}: {r.fabric.areal_g_m2} g/m²
        {" "}and {(r.fabric.bending_Nm * 1e6).toLocaleString("en", { maximumSignificantDigits: 3 })} µN·m bending stiffness.</p>
      {r.gating.map(flag => <p className="sd-flag" key={flag}>Solver note · {flag}</p>)}
      <details className="sd-sewn-method"><summary>What was recorded</summary>
        <p>The mesh, the cloth and the solver’s model are those of the drape above: a {r.settings.spacing_mm} mm mesh,
          discrete-shell bending, shortening resisted at {Math.round(r.settings.compression * 100)} % of the tensile
          stiffness, the construction weighting of hems and seams and a {r.settings.self_contact_mm} mm cloth-contact
          barrier. The first frame is that drape’s own last solver state (frame {r.start.frame}), at rest; the engine
          checks it is clear of the form and free of cloth crossings before the first step. Each step carries the cloth
          within {r.settings.motion_carry_mm} mm of the form along with it and is accepted only after the solver’s
          collision checks pass.</p>
        <p>The form sits without a chair, bending at the hips and knees where it stood, so the back of the skirt hangs
          free. Positions are stored to {r.quantumMm} mm.</p>
      </details>
    </div>
  </section>;
}
