"use client";

import dynamic from "next/dynamic";
import { useCallback, useEffect, useRef, useState } from "react";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import type { PoseCommand, PoseStatus } from "./PoseScene";
import { MATERIALS } from "./materials";
import "./pose.css";

const PoseScene = dynamic(() => import("./PoseScene"), {
  ssr: false,
  loading: () => <div className="pose-canvas" />,
});

const repo = "https://github.com/Dicklesworthstone/franken_textiles";
const presets: [string, number, number][] = [
  ["Arms down", 35, 35], ["Arms out", 90, 90], ["Arms up", 135, 135], ["One arm up", 135, 35],
];

// Trunk poses (the form's pose channels, degrees): bend forward, turn and lean to the wearer's left (negative: right).
const TRUNK_PRESETS: [string, Record<string, number>][] = [
  ["Stand straight", {}], ["Bow", { bend: 45 }], ["Turn left", { twist: 22 }], ["Turn right", { twist: -22 }],
  ["Lean left", { side: 25 }], ["Lean back", { bend: -15 }],
];
const TRUNK_LABELS: Record<string, string> = { bend: "Bend forward", twist: "Turn (left +)", side: "Lean sideways (left +)" };

function phaseLine(status: PoseStatus, elapsed: number) {
  switch (status.phase) {
    case "loading": return "Loading the form";
    case "sewing": return status.precomputed
      ? `Shown from a precomputed sew; this tab is sewing its own so you can pose it · ${elapsed.toFixed(0)} s`
      : `Sewing the jacket on in this pose · ${elapsed.toFixed(0)} s`;
    case "replay": return "Replaying what the solver did";
    case "live": return status.live?.settling
      ? "Live: the arms are there; the solver is letting the jacket swing and settle, step by step"
      : "Live: the solver is moving the arms and the jacket, one checked step at a time";
    case "failed": return "The solver could not start";
    default: return "Ready: drag an arm";
  }
}

export default function PoseRoom() {
  const [status, setStatus] = useState<PoseStatus>({ phase: "loading", lines: [], angles: [], shown: [35, 35] });
  const [elapsed, setElapsed] = useState(0);
  const command = useRef<((c: PoseCommand) => void) | null>(null);
  const onStatus = useCallback((next: PoseStatus) => setStatus(next), []);
  useEffect(() => {
    if (status.phase !== "sewing" || status.sewingSince === undefined) return;
    const since = status.sewingSince;
    // Start from this run's own time at once, not the last run's until the first tick.
    const tick = () => setElapsed((performance.now() - since) / 1000);
    tick();
    const timer = setInterval(tick, 250);
    return () => clearInterval(timer);
  }, [status.phase, status.sewingSince]);
  const { angles } = status;
  const ready = angles.length > 0 && status.phase !== "failed";
  const arms = (left: number, right: number) => command.current?.({ kind: "arms", left, right });

  return <>
    <SiteHeader />
    <main id="main" className="pose-page">
      <Crumbs trail={[["Exhibition", "/"], ["Drape gallery", "/sections/studies/"], ["Pose the figure"]]} />
      <div className="wrap">
        <header className="pose-heading">
          <p className="pose-kicker">Live in your browser</p>
          <h1>Pull an arm, bow, turn. <em>Watch the jacket move, in any cloth.</em></h1>
          <p className="pose-lead">The project&rsquo;s own cloth solver, running in this tab, sews the bolero onto the form.
            Then grab an arm and pull, or make the form bow, turn or lean: a faint figure shows where you are
            pulling, and the solver walks the real one there in short checked steps, the jacket swinging, creasing
            and settling with it. Every step you see is
            the solver&rsquo;s, drawn as soon as it is solved, in slow motion: each second of the cloth&rsquo;s time takes
            tens of seconds to compute here. Change the cloth and the jacket is sewn on in it instead: silk, cotton
            shirting, satin, linen, denim, heavy twill or leather, each a measured specimen from a published study.</p>
        </header>

        <div className="pose-bench">
          <figure className="pose-stage" data-phase={status.phase}>
            <PoseScene onStatus={onStatus} command={command} />
            <figcaption className="pose-state">
              <span className="pose-dot" aria-hidden="true" /><span role="status" aria-live="polite">{phaseLine(status, elapsed)}</span>
            </figcaption>
            {status.phase === "sewing" && <div className="pose-progress" aria-hidden="true">
              {status.lines.slice(-3).map((line, i) => <code key={i + line}>{line}</code>)}
            </div>}
            {status.phase === "failed" && <div className="pose-failed">
              <p>{status.message}</p>
              <p>The recorded drapes in the <a href="/sections/studies/#drape-room">drape room</a> do not need the live solver.</p>
            </div>}
            <p className="pose-help">Drag an arm to pose it · drag elsewhere to turn · scroll to zoom</p>
          </figure>

          <aside className="pose-panel">
            <h2>Pose</h2>
            <div className="pose-presets" role="group" aria-label="Poses">
              {presets.map(([label, left, right]) => <button key={label} type="button" disabled={!ready}
                aria-pressed={status.shown[0] === left && status.shown[1] === right}
                onClick={() => arms(left, right)}>{label}</button>)}
            </div>
            {(["Left", "Right"] as const).map((name, side) => <label className="pose-slider" key={name}>
              <span>{name} arm <b>{Math.round(status.shown[side])}°</b></span>
              <input type="range" min={angles[0] ?? 35} max={angles[angles.length - 1] ?? 135} step={1} disabled={!ready}
                value={Math.round((status.live?.target ?? status.shown)[side])}
                aria-valuetext={`${Math.round((status.live?.target ?? status.shown)[side])} degrees`}
                onChange={e => {
                  const a = Number(e.target.value), from = status.live && status.phase === "live" ? status.live.target : status.shown;
                  if (side === 0) arms(a, from[1]); else arms(from[0], a);
                }} />
            </label>)}
            <p className="pose-note">Angles are measured from the arm hanging straight down, {angles[0] ?? 35}° to
              {" "}{angles[angles.length - 1] ?? 135}°. Once the jacket is sewn, every pose is walked to live.</p>

            {status.channels && <>
              <h2 className="pose-h2">Trunk</h2>
              <div className="pose-presets" role="group" aria-label="Trunk poses">
                {TRUNK_PRESETS.map(([label, values]) => {
                  const extra = status.channels!.map(c => values[c.name] ?? c.base);
                  const at = status.live?.targetExtra ?? status.extra ?? [];
                  return <button key={label} type="button" disabled={!ready}
                    aria-pressed={extra.every((v, k) => Math.round(at[k] ?? NaN) === v) && Math.round(status.shown[0]) === 35 && Math.round(status.shown[1]) === 35}
                    onClick={() => command.current?.({ kind: "pose", left: 35, right: 35, extra })}>{label}</button>;
                })}
              </div>
              {status.channels.map((c, k) => {
                const at = (status.live?.targetExtra ?? status.extra ?? [])[k] ?? c.base;
                const name = TRUNK_LABELS[c.name] ?? c.name;
                return <label className="pose-slider" key={c.name}>
                  <span>{name}<b>{Math.round(at)}°</b></span>
                  <input type="range" min={c.values[0]} max={c.values[c.values.length - 1]} step={1} disabled={!ready} value={Math.round(at)}
                    aria-label={name} aria-valuetext={`${Math.round(at)} degrees`}
                    onChange={e => {
                      const from = status.live?.targetExtra ?? status.extra ?? status.channels!.map(ch => ch.base);
                      const extra = from.map((v, j) => (j === k ? Number(e.target.value) : v));
                      command.current?.({ kind: "pose", left: 35, right: 35, extra });
                    }} />
                </label>;
              })}
              <p className="pose-note">The trunk bends, turns and leans with the arms down: moving an arm stands the form
                up straight first, and a trunk pose first lowers the arms. A turn past {status.channels.find(c => c.name === "twist")?.values.at(-1) ?? 22}°
                would carry the hanging forearms into the hips, which the solver refuses.</p>
            </>}

            <h2 className="pose-h2">Cloth</h2>
            <div className="pose-materials" role="group" aria-label="Cloth">
              {MATERIALS.map(m => <button key={m.id} type="button" disabled={!ready || status.phase === "sewing"}
                aria-pressed={status.fabric === m.id} onClick={() => command.current?.({ kind: "fabric", id: m.id })}>
                <span className="pose-swatch" style={{ background: m.look.colour, borderColor: m.look.sheen }} aria-hidden="true" />
                <b>{m.name}</b><small>{m.fabric.areal_g_m2} g/m²</small>
              </button>)}
            </div>
            {(() => {
              const m = MATERIALS.find(x => x.id === status.fabric);
              return m ? <p className="pose-note pose-material-says">{m.says}</p> : null;
            })()}
            {status.message && status.phase !== "failed" && <p className="pose-refused" role="alert">{status.message}</p>}

            <dl className="pose-readout">
              <div><dt>Last sewn</dt><dd>{status.precomputed
                ? `${status.clothVertices?.toLocaleString("en-GB")} cloth points, precomputed by this solver` +
                  (status.phase === "sewing" ? "; this tab is sewing its own before you can pose" : "")
                : status.sewSeconds === undefined ? "…" : status.resumed
                ? `${status.clothVertices?.toLocaleString("en-GB")} cloth points: the precomputed sew, picked up in this tab in ${status.sewSeconds.toFixed(1)} s ` +
                  "(the same solver and inputs; it continues exactly as if sewn here)"
                : `${status.clothVertices?.toLocaleString("en-GB")} cloth points, sewn and hung in ${status.sewSeconds.toFixed(1)} s in this tab`}</dd></div>
              {status.live && status.live.steps > 0 && <div><dt>Live</dt><dd>
                {`${status.live.clothSeconds.toFixed(2)} s of cloth time in ${status.live.steps} steps, ${status.live.wallSeconds.toFixed(1)} s to solve here ` +
                  `(slow motion, ${(status.live.wallSeconds / status.live.clothSeconds).toFixed(0)}× real time); ` +
                  (status.live.rested ? (status.live.quiet ? `settled: no point moving faster than ${(status.live.speedMs * 1000).toFixed(1)} mm/s`
                    : `stopped after 2 s of settling, fastest point still ${(status.live.speedMs * 1000).toFixed(0)} mm/s`) :
                    `fastest cloth point ${(status.live.speedMs * 1000).toFixed(0)} mm/s`)}</dd></div>}
              <div><dt>Pose of the jacket</dt><dd>{status.sewn ? `left ${Math.round(status.sewn[0])}° · right ${Math.round(status.sewn[1])}°` : "…"}</dd></div>
              <div><dt>Solver warnings</dt><dd>{status.flags === undefined ? "…" : status.flags.length === 0 ? "None for this drape" :
                <ul className="pose-flags">{status.flags.map(f => <li key={f}>{f}</li>)}</ul>}</dd></div>
            </dl>
            {!!status.flags?.length && <p className="pose-note">These are the solver&rsquo;s own words. The
              thickness ramp is short when cloth is pinched somewhere, usually under an arm, so it sits closer
              to the form there than the cloth&rsquo;s full thickness. &ldquo;Not numerically settled&rdquo; means
              some of the cloth was still moving faster than 1 mm a second in the run&rsquo;s last three
              steps; the speed quoted is the fastest of them.</p>}
          </aside>
        </div>

        <section className="pose-notes" aria-labelledby="pose-how">
          <h2 id="pose-how">What you are looking at</h2>
          <ol>
            <li><b>The jacket is a real drape.</b> For every pose, the solver places the five flat pieces round
              the form, closes the seams and lets the jacket hang under gravity, with contact and friction
              against the form. The replay is its own record of that, frame by frame.</li>
            <li><b>The arms move live, a step at a time.</b> Once the jacket is sewn, the solver walks the arms
              toward where you pull them at 50° a second of the cloth&rsquo;s own time, in steps of 0.05 s. Each step
              starts with the cloth near the form carried along with it and is accepted only after the
              solver&rsquo;s collision checks; it is drawn the moment it is solved, blended into the next over about as
              long as that step took, so the jacket moves continuously at the solver&rsquo;s pace. At the pose the steps
              go on with the arms still, the cloth swinging and settling, until no point moves faster than 4 mm a
              second (or after 2 s of cloth time). Every step but the last stops at a looser solver tolerance. In
              our tests (headless Chrome on an 8-core Linux machine busy with other work) a step took 2 to 10 s, so
              the motion ran 50 to 200 times slower than life (slowest when both arms went up); a fresh sew took 20 to
              50 s.</li>
            <li><b>The trunk bends, turns and leans.</b> The form&rsquo;s spine (five bones from the pelvis to the
              neck) takes a forward bend mostly low in the back, a turn mostly high and a side bend evenly: a
              modelling posture, not a measured range of motion. Each is baked every 11° to 15° and the form moves
              smoothly between those samples, exactly as the solver sees it. The trunk poses are baked with the
              arms down, so the arms and the trunk move one after the other, never both away from rest at once.</li>
            <li><b>Each cloth is a measured specimen.</b> Changing the cloth sews the jacket on again with that
              specimen&rsquo;s weight per square metre and bending stiffness; the pattern, the form and the solver
              are the same. With the arms down and the trunk straight that sew was run beforehand by this same solver on the same
              inputs, and the page picks the session up where it ended (it checks the solver&rsquo;s fingerprint and
              every input first, and sews here if anything differs); in any other pose it is sewn in this tab. Silk at 58 g/m² bends about seventy times more easily than the leather at 815 g/m², and
              the jacket shows it: the silk falls in and folds finely, the leather stands off the form in a few
              heavy creases. The sources are listed below.</li>
            <li><b>It runs on your device.</b> The solver is compiled to WebAssembly and works in background
              threads of this tab. Where the browser allows the threads to share memory and the device has
              cores to spare, the per-element and per-contact work and the sparse factorization run on several
              at once, with the same result to the bit; elsewhere it runs on one. How long a pose takes depends
              on your computer.</li>
          </ol>
          <p className="pose-fine">The form is a synthetic child with a 52 cm chest, made from published tape
            measurements and cut below the waist like a tailor&rsquo;s form. Below 35° the form&rsquo;s own
            surface would cross itself, which the solver refuses, so the arms start there. Every sampled pair of arm
            angles sews: the solver scales its contact stiffness to the cloth&rsquo;s weight and stiffness and
            raises it where cloth comes too close to the form, which lets both raised arms close their seams. The
            cloth is a 16 mm mesh. This shows how the pattern sits in each pose and how the cloths differ under the
            same solver, not how a jacket made of them would fit: a sewn sample is still the test of fit.{" "}
            <a href={repo + "/blob/main/crates/ftx-wasm/src/session.rs"}>Read the session code</a> ·
            <a href="/sections/studies/#drape-room"> See the recorded drapes</a></p>
        </section>

        <section className="pose-notes pose-sources" aria-labelledby="pose-cloths">
          <h2 id="pose-cloths">The cloths, and where their numbers come from</h2>
          <p className="pose-fine">The solver reads three numbers per cloth: weight per square metre, bending
            stiffness and tensile stiffness. Bending is one value for every direction here, the mean of the
            specimen&rsquo;s warp and weft. Tensile stiffness is the secant stiffness at the Kawabata tester&rsquo;s
            500 gf/cm load where the study prints the extension at that load. Friction against the form (0.4) and the
            contact thickness (1.5 mm) are the solver&rsquo;s defaults for every cloth; the same studies measure 0.30
            (silk) to 0.59 (leather) against a leather stand-in for skin, which this solver path does not take.</p>
          <table className="pose-table">
            <thead><tr><th scope="col">Cloth</th><th scope="col">Number</th><th scope="col">Value</th><th scope="col">Source</th></tr></thead>
            <tbody>{MATERIALS.flatMap(m => m.sources.map((s, i) => <tr key={m.id + i}>
              {i === 0 && <th scope="row" rowSpan={m.sources.length}>{m.name}</th>}
              <td>{s.what}</td><td className="pose-mono">{s.value}</td>
              <td>{s.from}<small className={`pose-ev pose-ev-${s.evidence}`}> {s.evidence}</small></td>
            </tr>))}</tbody>
          </table>
        </section>
      </div>
    </main>
    <SiteFooter />
  </>;
}
