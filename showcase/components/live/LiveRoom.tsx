"use client";

import dynamic from "next/dynamic";
import { useCallback, useEffect, useRef, useState } from "react";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import type { LiveCloth, LiveCommand, LiveStatus } from "./LiveFigure";
import { playbackRate } from "./playback";
import { DEFAULT_MATERIAL, MATERIALS } from "../doll/materials";
import { finishes } from "../doll/figure";
import "./live.css";

const LiveFigure = dynamic(() => import("./LiveFigure"), { ssr: false, loading: () => <div className="live-stage" /> });

const POSES = ["rest", "arms up", "reach forward", "wave", "hands on hips", "bend and turn"];
const POSE_LABEL: Record<string, string> = { rest: "Stand", "arms up": "Arms up", "reach forward": "Reach forward", wave: "Wave",
  "hands on hips": "Hands on hips", "bend and turn": "Bend and turn" };

// The garments the live figure wears (public/live/<id>/, scripts/bake-live-garment.mjs), each with its pattern.
const GARMENTS = [
  { id: "bolero", defaultCloth: "default", name: "Zouave bolero", form: "a child's form", print: { href: "/patterns/bolero.pdf", label: "Print this pattern · A4 PDF", download: true,
    note: "The bolero on the form is cut from exactly these pieces: tile the pages, cut and sew." } },
  { id: "dolman", defaultCloth: "default", name: "Hussar dolman, 1761", form: "an adult form", print: { href: "/wardrobe/hussar/", label: "The hussar's pattern", download: false,
    note: "The pattern includes the pointed cuffs and facing. The solve omits these pieces and joins the front edges." } },
  { id: "sundress", defaultCloth: "shirting", name: "Garden sundress", form: "a woman's form", print: { href: "/wardrobe/sundress/", label: "The sundress pattern", download: false,
    note: "The bodice and both skirt cuts, compared on the same fitted form, printable at full size." } },
  { id: "trousers", defaultCloth: "default", name: "Gathered trousers", form: "a child's form", print: { href: "/patterns/trousers.pdf", label: "Print this pattern · A4 PDF", download: true,
    note: "The gathered trousers on the form are cut from these seven pieces, with elastic waistband and cuffs." } },
] as const;
type GarmentId = (typeof GARMENTS)[number]["id"];

const clothName = (garment: GarmentId, c: LiveCloth) => garment === "bolero"
  ? (c.id === "default" ? DEFAULT_MATERIAL : MATERIALS.find(m => m.id === c.id))?.name ?? c.id
  : c.name.replace(/^./, l => l.toUpperCase());

function strainLocation({ piece, triangle }: { piece?: string; triangle: number }) {
  const panel = piece?.replace(/_/g, " ").replace(/(.+)\.L$/, "left $1").replace(/(.+)\.R$/, "right $1");
  return panel ? `on the ${panel}` : `at triangle ${triangle}`;
}

function stateLine(s: LiveStatus, garment: string) {
  switch (s.phase) {
    case "checking": return "Looking for a graphics card";
    case "loading": return `Loading the form and the ${garment}`;
    case "live": {
      if (s.refine?.phase === "running") {
        return [`Live on ${s.adapter ?? "your GPU"}`, "refining with production IPC…"].join(" · ");
      }
      if (s.refine?.phase === "done") {
        const diff = s.refine.differenceMm !== undefined ? `Δ ${s.refine.differenceMm.toFixed(1)} mm` : "";
        return [`Live on ${s.adapter ?? "your GPU"}`, "refined (production IPC)", diff].filter(Boolean).join(" · ");
      }
      const speed = s.speed === undefined ? "" : s.speed >= 0.95 && s.speed <= 1.05 ? "real time" : `${playbackRate(s.speed, 2)}× real time`;
      const frames = s.fps === undefined ? "" : `${playbackRate(s.fps, 0)} cloth fps`;
      return [`Live on ${s.adapter ?? "your GPU"}`, speed, frames].filter(Boolean).join(" · ");
    }
    case "unsupported": return "This browser has no WebGPU";
    default: return "The live figure could not start";
  }
}

export default function LiveRoom() {
  const [ready, setReady] = useState(false);
  const [status, setStatus] = useState<LiveStatus>({ phase: "checking" });
  const [garment, setGarment] = useState<GarmentId>("bolero");
  const [solver, setSolver] = useState<"vbd" | "nedo">("vbd");
  const [autoRefine, setAutoRefine] = useState(true);
  const [cloths, setCloths] = useState<LiveCloth[]>([]);
  const [cloth, setCloth] = useState("default");
  const [pose, setPose] = useState("rest");
  const command = useRef<((c: LiveCommand) => void) | null>(null);
  const onStatus = useCallback((next: LiveStatus) => {
    setStatus(next);
    if (next.cloths) setCloths(next.cloths);
    if (next.grabbing) setPose("");
  }, []);
  // /live/?garment=dolman opens on that garment without first starting the bolero; ?solver=nedo runs NeDO
  useEffect(() => {
    const params = new URLSearchParams(location.search);
    const asked = params.get("garment");
    const initial = GARMENTS.find(x => x.id === asked);
    if (initial) {
      setGarment(initial.id);
      setCloth(initial.defaultCloth);
    }
    setSolver(params.get("solver") === "nedo" ? "nedo" : "vbd");
    if (params.get("refine") === "0") setAutoRefine(false);
    setReady(true);
  }, []);
  const selectSolver = (next: "vbd" | "nedo") => {
    if (next === solver) return;
    setStatus({ phase: "checking" });
    setSolver(next);
    setPose("rest");
    const url = new URL(location.href);
    if (next === "nedo") url.searchParams.set("solver", "nedo");
    else url.searchParams.delete("solver");
    history.replaceState(null, "", url.pathname + url.search);
  };
  const live = status.phase === "live";
  const unavailable = status.phase === "unsupported" || status.phase === "failed";
  const stretch = status.check?.stretch ?? status.refine?.stretch;
  const g = GARMENTS.find(x => x.id === garment)!;
  const garmentWord = g.name.split(",")[0].toLowerCase().replace("zouave ", "");
  const nedo = solver === "nedo";

  return <>
    <SiteHeader />
    <main id="main" className="live-page">
      <Crumbs trail={[["Exhibition", "/"], ["Drape gallery", "/sections/studies/"], ["Live cloth"]]} />
      <div className="wrap">
        <header className="live-heading">
          <p className="live-kicker">Live on your graphics card</p>
          <h1>Pose it. <em>The cloth follows.</em></h1>
          <p className="live-lead">Grab a hand, an elbow, the neck or the chest and move it. Your GPU calculates how
            the cloth bends, stretches and slides over the moving form. Nothing leaves your computer.</p>
        </header>

        <div className="live-bench">
          <figure className="live-figure" data-phase={status.phase} data-refine={status.refine?.phase ?? ""}>
            {ready ? <LiveFigure key={garment} onStatus={onStatus} command={command} clothId={cloth} garmentId={garment} solverMode={solver} autoRefine={autoRefine} /> : <div className="live-stage" />}
            <figcaption className="live-state">
              <span className="live-dot" aria-hidden="true" /><span role="status" aria-live="polite">{stateLine(status, garmentWord)}</span>
            </figcaption>
            {unavailable && (garment === "sundress" ? <div className="live-dress-still" aria-hidden="true" /> :
              <img className="live-still" src={`/media/live/still-${garment}.webp`} alt={`${g.name} on ${g.form}: a picture of the live figure at rest.`} />)}
            {unavailable && <div className="live-fallback">
              <p>{status.message}</p>
              {garment === "sundress" ? <p>Turn the full figure and compare fabrics and skirt cuts in WebGL.{" "}
                <a href="/wardrobe/sundress/#try-on">Try on the recorded sundress →</a></p> :
              <p>The{" "}
                <a href="/studies/pose/">posing room</a> moves the bolero with the production solver in WebAssembly, and the{" "}
                <a href="/sections/studies/">drape gallery</a> plays the recorded drapes.</p>}
            </div>}
            {!unavailable && <p className="live-help">{status.grabbing ? `Moving the ${status.grabbing}` : "Drag the form to pose it · drag the background to turn · pinch or ctrl-scroll to zoom"}</p>}
          </figure>

          <aside className="live-panel">
            <h2>Garment</h2>
            <div className="live-chips" role="group" aria-label="Garment">
              {GARMENTS.map(x => <button key={x.id} type="button" aria-pressed={garment === x.id}
                onClick={() => { if (x.id !== garment) { setStatus({ phase: "checking" }); setGarment(x.id); setPose("rest"); setCloths([]); setCloth(x.defaultCloth); } }}>{x.name}</button>)}
            </div>
            <p className="live-note">Each preview starts from a sewn garment on {g.form}. With refinement on, the production solver checks that starting pose while the GPU warms up.</p>

            {garment === "sundress" && status.finish && <>
              <h2 className="live-h2">Figure</h2>
              <div className="live-chips" role="group" aria-label="Figure finish">
                {finishes.map(finish =>
                  <button key={finish} type="button" aria-pressed={status.finish === finish}
                    onClick={() => command.current?.({ kind: "finish", finish })}>{finish}</button>)}
              </div>
              <p className="live-note">Linen shows the dress form. The three skin tones show the full figure with illustrative eyes and hair. All use the same body, pose and cloth simulation.</p>
            </>}

            <h2 className="live-h2">Pose</h2>
            <div className="live-chips" role="group" aria-label="Poses">
              {POSES.map(p => <button key={p} type="button" disabled={!live} aria-pressed={pose === p}
                onClick={() => { setPose(p); command.current?.({ kind: "preset", name: p }); }}>{POSE_LABEL[p]}</button>)}
            </div>
            <p className="live-note">Or drag any part of the form. Joints stay within a body&rsquo;s range and move no faster than
              the cloth can follow.</p>

            {cloths.length > 1 && <>
              <h2 className="live-h2">Cloth</h2>
              <div className="live-chips" role="group" aria-label="Cloth">
                {cloths.map(c => <button key={c.id} type="button" aria-pressed={cloth === c.id}
                  onClick={() => { if (c.id !== cloth) { setStatus({ phase: "checking" }); setCloth(c.id); setPose("rest"); } }}>{clothName(garment, c)}</button>)}
              </div>
              <p className="live-note">Mass and bending vary by cloth. The preview uses estimates for some properties, including friction and layer clearance.</p>
            </>}

            <h2 className="live-h2">Solver</h2>
            <div className="live-chips" role="group" aria-label="Solver">
              <button type="button" aria-pressed={!nedo} onClick={() => selectSolver("vbd")}>VBD</button>
              <button type="button" aria-pressed={nedo} onClick={() => selectSolver("nedo")}>NeDO + VBD</button>
            </div>
            <div className="live-chips" role="group" aria-label="Physics refinement">
              <button type="button" aria-pressed={autoRefine} onClick={() => setAutoRefine(true)}>Refine (IPC)</button>
              <button type="button" aria-pressed={!autoRefine} onClick={() => setAutoRefine(false)}>GPU only</button>
            </div>
            <p className="live-note">During motion, your GPU runs {nedo ? "the guarded NeDO learned optimizer polished by block descent" : "vertex block descent"} with compression softening and Discrete Shells bending.
              {(garment === "bolero" || garment === "dolman") && " The preview adds resistance where a panel stretches or shortens sharply. The production check omits that extra resistance."}
              {autoRefine ? " At rest, the preview switches to the production result only if the cloth settles and passes contact checks." : " Background production IPC refinement is paused."}</p>
            {status.refine?.phase === "skipped" && <p className="live-note">Keeping the GPU preview. {status.refine.reason}</p>}

            <h2 className="live-h2">Check</h2>
            <p className="live-note">Freeze the pose and let the production solver, the one that drafts and drapes every
              garment on this site, settle it to its own tolerance in your browser.</p>
            {!status.check && <button type="button" className="live-check" disabled={!live}
              onClick={() => command.current?.({ kind: "check" })}>Check this pose</button>}
            {status.check?.phase === "running" && <p className="live-checking" role="status">{status.check.line ?? "Checking"}&hellip;</p>}
            {status.check?.phase === "done" && <div className="live-verdict">
              <p><b>{status.check.settled ? "Settled." : "Not yet settled."}</b> The production solver took {status.check.steps} steps
                and {status.check.newton} Newton iterations ({status.check.seconds?.toFixed(1)} s). Its drape is within{" "}
                {status.check.differenceMm?.toFixed(1)} mm of the live one. Residual force was {status.check.residualN?.toExponential(1)} N.
                {" "}The nominal cloth-to-cloth offset was {status.check.selfContactMm?.toFixed(2)} mm.
                {status.check.unconverged ? ` The solver missed its tolerance on ${status.check.unconverged} of those steps.` : ""}
                {status.check.repaired ? ` To admit the pose it first moved the cloth clear of the form by up to ${status.check.repaired.maxMm.toFixed(1)} mm.` : ""}
                {!status.check.settled && <> Keeping the live preview. {status.check.flags?.includes("step_limit") && "The solver ran out of steps. "}Let the cloth come to rest before checking again.</>}</p>
              {status.check.settled && <div className="live-chips" role="group" aria-label="Cloth on show">
                <button type="button" aria-pressed={status.showing !== "checked"} onClick={() => command.current?.({ kind: "show", which: "live" })}>Live</button>
                <button type="button" aria-pressed={status.showing === "checked"} onClick={() => command.current?.({ kind: "show", which: "checked" })}>Checked</button>
              </div>}
            </div>}
            {(status.check?.phase === "refused" || status.check?.phase === "error") && <div className="live-verdict">
              <p><b>{status.check.phase === "refused" ? "Not admitted." : "Could not check."}</b>{" "}
                {status.check.phase === "refused" ? `The production solver found that ${status.check.message}` : status.check.message}</p>
            </div>}
            {status.check && <button type="button" className="live-check live-check-back"
              onClick={() => command.current?.({ kind: "resume" })}>Back to posing</button>}
            {stretch && <details className="live-note">
              <summary>Stretch from the flat pattern</summary>
              {(["live", "checked"] as const).map(which => {
                const s = stretch[which];
                return <p key={which}><b>{which === "checked" ? "Checked" : status.refine?.fromBake ? "Saved pose" : "Live"}</b> · 95% of the cloth area stretched
                  by {s.areaP95.toFixed(2)}% or less. The peak was {s.max.toFixed(2)}% {strainLocation(s.peak)}.
                  {" "}At that point the warp changed by {s.peak.warp.toFixed(2)}% and the weft by {s.peak.weft.toFixed(2)}%.
                  {s.minimum.change < 0 && <> The largest local shortening was {(-s.minimum.change).toFixed(2)}% {strainLocation(s.minimum)}.
                    {" "}That triangle covers {(100 * s.minimum.areaRatio).toFixed(2)}% of its flat area.</>}</p>;
              })}
              <p>The peak can run diagonally across the yarns. These are simulated changes in length. Fabric limits and fit need separate measurements.</p>
            </details>}

            <a className="live-check live-print" href={g.print.href} download={g.print.download || undefined}>{g.print.label}</a>
            <p className="live-note">{g.print.note}</p>
            {live && status.cuffs && <p className="live-note">The preview shows the edge cord, cuffs and pale lining as surface finishes.</p>}
            {live && status.trim !== undefined && <p className="live-note">{status.trim
              ? `The pattern’s ${status.trim.cords} rows of braid and ${status.trim.buttons} buttons follow the cloth. Their weight and contact are outside the solve.`
              : status.trimError ? <span title={status.trimError}>Braid and buttons could not be attached to this jacket.</span>
                : "Braid and buttons are hidden because matching pattern marks were unavailable."}</p>}

            <dl className="live-readout">
              <div><dt>Solver</dt><dd>{nedo ? "NeDO + VBD, WebGPU" : "VBD, WebGPU"}{autoRefine ? " → IPC" : ""}</dd></div>
              <div><dt>Refinement</dt><dd>{!autoRefine ? "Off (GPU only)"
                : status.refine?.phase === "running" ? "Refining (IPC)…"
                : status.refine?.phase === "done" ? `IPC · Δ ${status.refine.differenceMm?.toFixed(1) ?? "0.0"} mm (${status.refine.seconds?.toFixed(1) ?? "0"} s)`
                : status.refine?.phase === "skipped" ? "GPU preview"
                : "Ready on pause"}</dd></div>
              <div><dt>Cloth vertices</dt><dd>{status.vertices?.toLocaleString("en") ?? "–"}</dd></div>
              <div><dt>Time step</dt><dd>1/300 s × 5 per frame</dd></div>
              <div><dt>GPU layer target</dt><dd>{status.layerOffsetMm === undefined ? "–"
                : status.layerOffsetMm === null ? "Off" : `≥ ${status.layerOffsetMm.toFixed(2)} mm`}</dd></div>
              <div><dt>Body plane gap</dt><dd>{status.clearanceMm === undefined ? "–" : `${status.clearanceMm.toFixed(1)} mm`}</dd></div>
            </dl>
            {live && <p className="live-note">The GPU samples the gap to the form’s contact planes at cloth vertices
              and edge midpoints. Folds can come closer than the layer target.
              {(garment === "bolero" || garment === "dolman") && <> The GPU includes the hands. The production solver stops
                at the wrists, so the viewer checks its result for crossings at the hands before showing it.</>}</p>}
            {live && status.shell && (status.shell.reducedVertices > 0 || status.shell.collapsedVertices > 0 || status.shell.unresolvedPairs > 0 || status.shell.unresolvedFormPairs > 0) &&
              <p className="live-note">
                {status.shell.reducedVertices > 0 && <>The preview narrowed the drawn thickness at {status.shell.reducedVertices} vertices.</>}
                {status.shell.collapsedVertices > 0 && <> The two sides meet at {status.shell.collapsedVertices} vertices.</>}
                {status.shell.unresolvedPairs > 0 && <> Possible overlap between cloth layers in {status.shell.unresolvedPairs} triangle pairs.</>}
                {status.shell.unresolvedFormPairs > 0 && <> Possible overlap with the form in {status.shell.unresolvedFormPairs} triangle pairs.</>}
                {!status.shell.formChecked && <> The drawn form hasn’t been checked for this frame.</>}
              </p>}
            <p className="live-credit">WebGPU updates groups of independent vertices using Newton steps with Rayleigh
              internal damping (Chen, Liu, Yang &amp; Yuksel, <i>Vertex Block Descent</i>, SIGGRAPH 2024). The neural
              optimizer NeDO (Zhou et al., 2026, Apache-2.0, <a href="/live/NOTICE.txt">notice</a>) runs guarded by the
              same monotone energy check and polished by block descent. The production IPC solver checks stationary poses
              in WebAssembly when refinement is enabled.</p>
          </aside>
        </div>
      </div>
    </main>
    <SiteFooter />
  </>;
}
