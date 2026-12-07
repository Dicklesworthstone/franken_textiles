"use client";

import dynamic from "next/dynamic";
import { useCallback, useEffect, useRef, useState } from "react";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import type { LiveCloth, LiveCommand, LiveStatus } from "./LiveFigure";
import { DEFAULT_MATERIAL, MATERIALS } from "../doll/materials";
import "./live.css";

const LiveFigure = dynamic(() => import("./LiveFigure"), { ssr: false, loading: () => <div className="live-stage" /> });

const POSES = ["rest", "arms up", "reach forward", "wave", "hands on hips", "bend and turn"];
const POSE_LABEL: Record<string, string> = { rest: "Stand", "arms up": "Arms up", "reach forward": "Reach forward", wave: "Wave",
  "hands on hips": "Hands on hips", "bend and turn": "Bend and turn" };

const clothName = (id: string) => (id === "default" ? DEFAULT_MATERIAL : MATERIALS.find(m => m.id === id))?.name ?? id;

function stateLine(s: LiveStatus) {
  switch (s.phase) {
    case "checking": return "Looking for a graphics card";
    case "loading": return "Loading the form, the bolero and the neural optimizer";
    case "live": {
      const speed = s.speed === undefined ? "" : s.speed >= 0.95 ? "real time" : `${s.speed.toFixed(2)}× real time`;
      return [`Live on ${s.adapter ?? "your GPU"}`, speed, s.fps ? `${s.fps} fps` : ""].filter(Boolean).join(" · ");
    }
    case "unsupported": return "This browser has no WebGPU";
    default: return "The live figure could not start";
  }
}

export default function LiveRoom() {
  const [status, setStatus] = useState<LiveStatus>({ phase: "checking" });
  const [cloths, setCloths] = useState<LiveCloth[]>([]);
  const [cloth, setCloth] = useState("default");
  const [pose, setPose] = useState("rest");
  const command = useRef<((c: LiveCommand) => void) | null>(null);
  const onStatus = useCallback((next: LiveStatus) => setStatus(next), []);
  useEffect(() => {
    fetch("/live/bolero/manifest.json").then(r => (r.ok ? r.json() : null)).then(m => m && setCloths(m.cloths)).catch(() => {});
  }, []);
  const live = status.phase === "live";

  return <>
    <SiteHeader />
    <main id="main" className="live-page">
      <Crumbs trail={[["Exhibition", "/"], ["Drape gallery", "/sections/studies/"], ["Live cloth"]]} />
      <div className="wrap">
        <header className="live-heading">
          <p className="live-kicker">Live on your graphics card</p>
          <h1>Pose it. <em>The cloth follows.</em></h1>
          <p className="live-lead">Grab a hand, an elbow, the head or the chest and move it. Every frame, a neural optimizer
            running on your own GPU solves the bolero again on the production solver&rsquo;s cloth model: the same
            stretch, shear and bending, the same lumped masses, the jacket pushed along by the form it hangs on.
            Nothing leaves your computer.</p>
        </header>

        <div className="live-bench">
          <figure className="live-figure" data-phase={status.phase}>
            <LiveFigure onStatus={onStatus} command={command} clothId={cloth} />
            <figcaption className="live-state">
              <span className="live-dot" aria-hidden="true" /><span role="status" aria-live="polite">{stateLine(status)}</span>
            </figcaption>
            {(status.phase === "unsupported" || status.phase === "failed") && <div className="live-fallback">
              <p>{status.message}</p>
              <p>Current Chrome and Edge, Safari 26 and Firefox on Windows have WebGPU. Meanwhile the{" "}
                <a href="/studies/pose/">posing room</a> moves the same bolero with the production solver in WebAssembly, and the{" "}
                <a href="/sections/studies/">drape gallery</a> plays the recorded drapes.</p>
            </div>}
            <p className="live-help">{status.grabbing ? `Moving the ${status.grabbing}` : "Drag the form to pose it · drag the background to turn · pinch or ctrl-scroll to zoom"}</p>
          </figure>

          <aside className="live-panel">
            <h2>Pose</h2>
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
                  onClick={() => { setCloth(c.id); setPose("rest"); }}>{clothName(c.id)}</button>)}
              </div>
              <p className="live-note">Each cloth is a measured specimen, sewn on by the production solver in the posing room.</p>
            </>}

            <h2 className="live-h2">Check</h2>
            <p className="live-note">Freeze the pose and let the production solver, the one that drafts and drapes every
              garment on this site, settle it to its own tolerance in your browser.</p>
            {!status.check && <button type="button" className="live-check" disabled={!live}
              onClick={() => command.current?.({ kind: "check" })}>Check this pose</button>}
            {status.check?.phase === "running" && <p className="live-checking" role="status">{status.check.line ?? "Checking"}&hellip;</p>}
            {status.check?.phase === "done" && <div className="live-verdict">
              <p><b>{status.check.settled ? "Settled." : "Not yet settled."}</b> The production solver took {status.check.steps} steps
                and {status.check.newton} Newton iterations ({status.check.seconds?.toFixed(1)} s). Its drape is within{" "}
                {status.check.differenceMm?.toFixed(1)} mm of the live one; residual force {status.check.residualN?.toExponential(1)} N.</p>
              <div className="live-chips" role="group" aria-label="Cloth on show">
                <button type="button" aria-pressed={status.showing !== "checked"} onClick={() => command.current?.({ kind: "show", which: "live" })}>Live</button>
                <button type="button" aria-pressed={status.showing === "checked"} onClick={() => command.current?.({ kind: "show", which: "checked" })}>Checked</button>
              </div>
            </div>}
            {(status.check?.phase === "refused" || status.check?.phase === "error") && <div className="live-verdict">
              <p><b>{status.check.phase === "refused" ? "Refused." : "Could not check."}</b> {status.check.message}
                {status.check.offending ? ` (${status.check.offending} cloth vertices)` : ""}</p>
            </div>}
            {status.check && status.check.phase !== "running" && <button type="button" className="live-check live-check-back"
              onClick={() => command.current?.({ kind: "resume" })}>Back to posing</button>}

            <a className="live-check live-print" href="/patterns/bolero.pdf" download>Print this pattern &middot; A4 PDF</a>
            <p className="live-note">The bolero on the form is cut from exactly these pieces: tile the pages, cut and sew.</p>

            <dl className="live-readout">
              <div><dt>Solver</dt><dd>NeDO on WebGPU</dd></div>
              <div><dt>Cloth vertices</dt><dd>{status.vertices?.toLocaleString("en") ?? "–"}</dd></div>
              <div><dt>Time step</dt><dd>1/300 s × 5 per frame</dd></div>
              <div><dt>Clearance</dt><dd>{status.clearanceMm === undefined ? "–" : `${status.clearanceMm.toFixed(1)} mm`}</dd></div>
            </dl>
            <p className="live-credit">NeDO: Zhou, Zhou, Cao, Macklin &amp; Chen, <i>Neural Deformable Optimizer</i>, 2026, Apache-2.0
              (<a href="/live/NOTICE.txt">notice</a>). The network runs in WebGPU compute shaders checked against the authors&rsquo;
              PyTorch outputs.</p>
          </aside>
        </div>
      </div>
    </main>
    <SiteFooter />
  </>;
}
