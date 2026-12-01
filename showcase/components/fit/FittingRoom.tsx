"use client";

import dynamic from "next/dynamic";
import { useEffect, useState } from "react";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import { repo } from "../site/links";
import type { FitMesh } from "./FitScene";
import "./fit.css";

const FitScene = dynamic(() => import("./FitScene"), { ssr: false, loading: () => <div className="fi-figure"><div className="fi-canvas" /></div> });

const fmt = (n: number, d = 1) => n.toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d });
const signed = (n: number, d = 1) => (n > 0 ? "+" : n < 0 ? "−" : "±") + fmt(Math.abs(n), d);

// ftx-body's 21 tape measurements in plain words. Girths are read the way a tape reads them, bridging hollows.
const NAMES: Record<string, string> = {
  stature: "Height", chest: "Chest", waist: "Waist", hip: "Hip",
  back_neck_to_waist: "Back neck to waist", waist_height: "Waist height", crotch_height: "Inside leg",
  total_crotch_length: "Crotch length", outseam: "Outside leg",
  neck_base: "Neck, at its base", across_back: "Across the back", shoulder_length: "Shoulder", arm_length: "Arm length",
  upper_arm: "Upper arm", wrist: "Wrist", head: "Head", thigh: "Thigh", knee: "Knee", calf: "Calf", ankle: "Ankle",
  knee_height: "Knee height",
};
const HOW: Record<string, string> = {
  waist_height: "floor to waist", crotch_height: "floor to crotch", total_crotch_length: "front waist to back waist, between the legs",
  outseam: "waist to floor, down the side", shoulder_length: "neck to shoulder tip", knee_height: "floor to knee",
};

const GROUPS: Record<string, string> = {
  height: "Height", girths: "Chest, waist and hip", trunk: "The trunk’s lengths", arms: "Neck, shoulders, arms and head", legs: "The legs",
};

interface Row { target_mm: number; body_mm: number; residual_mm: number; sigma_mm: number | null; effective_sigma_mm: number }
interface Report { id: string; given: string[]; iterations: number; mass_kg: number; tape: Record<string, Row>; readings_mm: Record<string, number>;
  model_fit: { name: string; value_mm: number; sigma_mm: number }[] }
interface Stage extends Report { label: string; adds: string[] }
interface FitData {
  made: { engine_commit: string; body_model: string; fixture: string; command: string };
  wearer: { label: string; age_months: number; stature_mm: number };
  chart: Record<string, { value_mm: number; sigma_mm: number; source: string | null }>;
  mesh: { centre: number[]; step: number; faces_offset: number; faces_bytes: number; bodies: { id: string; offset: number; bytes: number }[] };
  stages: Stage[]; as_chart: Report;
}

function useFitData() {
  const [data, setData] = useState<{ fit: FitData; mesh: FitMesh } | null | "failed">(null);
  useEffect(() => {
    const ctl = new AbortController();
    (async () => {
      const fit: FitData = await fetch("/exhibits/fit/fit.json", { signal: ctl.signal }).then(r => { if (!r.ok) throw Error(String(r.status)); return r.json(); });
      const r = await fetch("/exhibits/fit/bodies.bin.gz", { signal: ctl.signal });
      if (!r.ok || !r.body) throw Error(String(r.status));
      const bytes = await new Response(r.body.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer();
      const m = fit.mesh;
      const faces = new Uint16Array(bytes.slice(m.faces_offset, m.faces_offset + m.faces_bytes));
      const bodies = m.bodies.map(b => {
        const q = new Int16Array(bytes.slice(b.offset, b.offset + b.bytes)), v = new Float32Array(q.length);
        for (let i = 0; i < q.length; i++) v[i] = m.centre[i % 3] + q[i] * m.step;
        return v;
      });
      setData({ fit, mesh: { faces, bodies } });
    })().catch(() => { if (!ctl.signal.aborted) setData("failed"); });
    return () => ctl.abort();
  }, []);
  return data;
}

// ---- 01 -----------------------------------------------------------------------------------------------------

/** Three tape loops laid out as circles: the chart's tape and this body's reading, each a circle of that length. */
function Loops({ stage, chart }: { stage: Stage; chart: FitData["chart"] }) {
  return <div className="fi-loops">
    {["chest", "waist", "hip"].map(n => {
      const tape = chart[n].value_mm, body = stage.readings_mm[n], r = (c: number) => c / (2 * Math.PI), d = body - tape;
      return <figure key={n}>
        <svg viewBox="-100 -100 200 200" role="img" aria-label={`${NAMES[n]}: the tape ${fmt(tape)} mm, this body ${fmt(body)} mm`}>
          <circle r={r(tape)} className="fi-loop-tape" />
          <circle r={r(body)} className="fi-loop-body" />
        </svg>
        <figcaption><b>{NAMES[n]}</b><span>{Math.abs(d) < 0.95 ? "matches the tape" : `${signed(d)} mm`}</span></figcaption>
      </figure>;
    })}
  </div>;
}

function TapeTable({ stage, chart, stages }: { stage: Stage; chart: FitData["chart"]; stages: Stage[] }) {
  return <table className="fi-table">
    <caption>All 21 measurements<small>The chart&rsquo;s values, and what this body reads. A measurement the fit was not given
      is read off the body it found: the model&rsquo;s guess.</small></caption>
    <thead><tr><th scope="col">Measurement</th><th scope="col">The tape</th><th scope="col">This body</th><th scope="col">Difference</th></tr></thead>
    {stages.map(group => <tbody key={group.id}>
      {group.adds.length > 1 && <tr className="fi-group"><th colSpan={4} scope="rowgroup">{GROUPS[group.id] ?? group.label}</th></tr>}
      {group.adds.map(n => {
        const given = n in stage.tape, body = stage.readings_mm[n], tape = chart[n].value_mm, d = body - tape;
        const tol = given ? stage.tape[n].effective_sigma_mm : null;
        return <tr key={n} data-given={given || undefined}>
          <th scope="row">{NAMES[n]}{HOW[n] && <small>{HOW[n]}</small>}</th>
          <td>{fmt(tape)}</td>
          <td>{fmt(body)}{!given && <span className="fi-guess">model&rsquo;s guess</span>}</td>
          <td data-far={!given && Math.abs(d) >= 15 || undefined}>{signed(d)}{given && tol !== null &&
            <small>{Math.abs(d) <= tol ? `within its ${fmt(tol, 0)} mm` : `outside its ${fmt(tol, 0)} mm`}</small>}</td>
        </tr>;
      })}
    </tbody>)}
  </table>;
}

function Workroom({ fit, mesh }: { fit: FitData; mesh: FitMesh }) {
  const { stages, chart } = fit;
  const [at, setAt] = useState(0);
  const [shell, setShell] = useState(true);
  const stage = stages[at], whole = stages.length - 1;
  const given = stage.given.length, guessed = stage.model_fit.length;
  const girth = (n: string) => stage.readings_mm[n] - chart[n].value_mm;
  const misses = Object.entries(stage.tape).filter(([, t]) => Math.abs(t.residual_mm) > t.effective_sigma_mm)
    .map(([n, t]) => `the ${NAMES[n].toLowerCase()} (${fmt(Math.abs(t.residual_mm))} mm ${t.residual_mm < 0 ? "short" : "long"})`);
  const list = (xs: string[]) => xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs[xs.length - 1]}`;

  return <>
    <section className="fi-chapter" aria-labelledby="fi-tell">
      <div className="fi-chapter-head"><span>01</span><h2 id="fi-tell">Tell it more, and watch the body change</h2>
        <p>Each step gives the fit a few more of the chart&rsquo;s measurements, held to the accuracy of a tape. The form is the body it
          found; the loops are three of its tapes laid out as circles; the table reads all 21.</p></div>
      <div className="fi-room">
        <figure className="fi-stage">
          <FitScene mesh={mesh} shown={at} shell={shell && at !== whole ? whole : null}
            label={`The body fitted to ${given} of 21 measurements${shell && at !== whole ? ", with the outline of the body fitted to the whole tape in green where it is larger" : ""}. Drag or use the arrow keys to turn it.`} />
          <figcaption>
            <span className="fi-key">Fitted to {given === 1 ? "the height alone" : `${given} measurements`}</span>
            {at !== whole && <label className="fi-check"><input type="checkbox" checked={shell} onChange={e => setShell(e.target.checked)} />
              <span className="fi-key" data-k="shell">Outline of the whole-tape body, where it is larger</span></label>}
          </figcaption>
        </figure>
        <div className="fi-panel">
          <ol className="fi-steps" aria-label="How much the fit is told">
            {stages.map((s, i) => <li key={s.id}><button type="button" aria-pressed={i === at} onClick={() => setAt(i)}>
              <b>{s.label}</b><small>{s.given.length} of 21</small></button></li>)}
          </ol>
          <div className="fi-verdict" aria-live="polite">
            <b>{given === 1 ? "Told only the height" : `Told ${given} of 21`}</b>
            <p>{guessed ? `The other ${guessed} are read off the body it found: the model’s guess, labelled MODEL_FIT in its report.` : "Nothing is left to guess."}</p>
            {at === 0 && <p>It gives the model&rsquo;s average build for a child this tall and this age: {fmt(-girth("chest"), 0)} mm less round the
              chest than the chart&rsquo;s child, {fmt(-girth("waist"), 0)} at the waist and {fmt(-girth("hip"), 0)} at the hip.</p>}
            {at > 0 && <p>{misses.length ? `It matches ${given - misses.length} of them within a tape’s tolerance. It misses ${list(misses)}: see chapter 03.`
              : `It matches every one within a tape’s tolerance.`}</p>}
            <dl>
              <div><dt>Body mass</dt><dd>{fmt(stage.mass_kg, 2)} kg</dd></div>
              <div><dt>Fitting steps</dt><dd>{stage.iterations}</dd></div>
            </dl>
            <p className="fi-fine">The mass is the model&rsquo;s volume at 980 kg per cubic metre: no child was weighed.</p>
          </div>
          <Loops stage={stage} chart={chart} />
          <p className="fi-fine"><span className="fi-key" data-k="tape">the chart&rsquo;s tape</span> <span className="fi-key" data-k="body">this body</span></p>
        </div>
      </div>
      <TapeTable stage={stage} chart={chart} stages={stages} />
    </section>

    <Trust fit={fit} />
    <Unreached fit={fit} />
  </>;
}

// ---- 02 -----------------------------------------------------------------------------------------------------

function Trust({ fit }: { fit: FitData }) {
  const taped = fit.stages[fit.stages.length - 1], loose = fit.as_chart, span = 25;
  const at = (mm: number) => `${50 + Math.max(-span, Math.min(span, mm)) / span * 50}%`;
  const names = fit.stages.flatMap(s => s.adds);
  const c = loose.tape.chest;
  return <section className="fi-chapter" aria-labelledby="fi-trust">
    <div className="fi-chapter-head"><span>02</span><h2 id="fi-trust">It believes a number as much as you say</h2>
      <p>Every measurement carries how sure it is. Given as a tape reading, a chest is held to {fmt(taped.tape.chest.effective_sigma_mm, 0)} mm;
        taken from a size chart, it is only good to {fmt(fit.chart.chest.sigma_mm, 0)} mm either way, because children of one height
        differ. Given the same 21 values both ways, the fit treats them differently: as tape readings it matches nearly all of them; trusted
        only as far as the chart, it keeps the body closer to the model&rsquo;s average child and leaves the chest {fmt(Math.abs(c.residual_mm))} mm
        short. Both reports say so.</p></div>
    <div className="fi-trust" role="table" aria-label="Difference from the tape, measurement by measurement, given as tape readings and as chart values">
      <div className="fi-trust-head" role="row"><span role="columnheader">Measurement</span>
        <span role="columnheader" className="fi-axis"><i>−{span} mm</i><i>the tape</i><i>+{span} mm</i></span></div>
      {names.map(n => {
        const a = taped.tape[n], b = loose.tape[n];
        return <div key={n} role="row" className="fi-trust-row">
          <span role="rowheader">{NAMES[n]}</span>
          <span role="cell" className="fi-track" aria-label={`as a tape reading ${signed(a.residual_mm)} mm; as a chart value ${signed(b.residual_mm)} mm`}>
            <s style={{ left: at(-b.effective_sigma_mm), right: `calc(100% - ${at(b.effective_sigma_mm)})` }} />
            <u style={{ left: at(-a.effective_sigma_mm), right: `calc(100% - ${at(a.effective_sigma_mm)})` }} />
            <b data-k="chart" style={{ left: at(b.residual_mm) }} />
            <b data-k="taped" style={{ left: at(a.residual_mm) }} />
          </span>
        </div>;
      })}
    </div>
    <p className="fi-fine fi-legend"><span className="fi-key" data-k="taped">given as a tape reading</span>
      <span className="fi-key" data-k="chart">given as a chart value</span>
      <span className="fi-key" data-k="band">each one&rsquo;s tolerance (wider: the chart&rsquo;s)</span></p>
  </section>;
}

// ---- 03 -----------------------------------------------------------------------------------------------------

function Unreached({ fit }: { fit: FitData }) {
  const s = fit.stages[fit.stages.length - 1], t = s.tape, r = s.readings_mm, ch = fit.chart;
  const out = Object.entries(t).filter(([, x]) => Math.abs(x.residual_mm) > x.effective_sigma_mm).map(([n]) => n);
  const why: Record<string, string> = {
    shoulder_length: `With the neck, the back and the arms held to their tapes, the nearest the fit comes to the chart’s ${fmt(ch.shoulder_length.value_mm, 0)} mm shoulder is ${fmt(r.shoulder_length)} mm.`,
    outseam: `On the chart, the outside leg (${fmt(ch.outseam.value_mm, 0)} mm) is ${fmt(ch.outseam.value_mm - ch.waist_height.value_mm, 0)} mm longer than the waist’s height from the floor (${fmt(ch.waist_height.value_mm, 0)}). On the body the fit finds, a tape down the side of the leg is only ${fmt(r.outseam - r.waist_height)} mm longer than the waist height, and the waist height is held to 2 mm, so the outside leg gives way.`,
    total_crotch_length: `The chart’s crotch length is not a measurement but a rule of thumb (${ch.total_crotch_length.source ?? "a formula"}). The body that meets the rest is ${fmt(Math.abs(t.total_crotch_length.residual_mm))} mm ${t.total_crotch_length.residual_mm > 0 ? "longer" : "shorter"} there.`,
    crotch_height: `The chart’s inside leg is a proportion of the height (${ch.crotch_height.source ?? "a ratio"}), not a measurement. Held to 2 mm, it lands ${fmt(Math.abs(t.crotch_height.residual_mm))} mm ${t.crotch_height.residual_mm > 0 ? "long" : "short"}: close, but outside the tape’s tolerance, so it is reported.`,
  };
  return <section className="fi-chapter" aria-labelledby="fi-unreached">
    <div className="fi-chapter-head"><span>03</span><h2 id="fi-unreached">What it cannot match, it reports</h2>
      <p>Given all 21, the fit matches {21 - out.length} within a tape&rsquo;s tolerance. The closest body it finds misses the
        other {out.length}, and it does not pretend otherwise: its report gives each miss, and the page shows them as it gives them.</p></div>
    <div className="fi-misses">
      {out.map(n => <div key={n}>
        <p className="fi-miss-num">{signed(t[n].residual_mm)} <small>mm</small></p>
        <h3>{NAMES[n]}{HOW[n] && <small>{HOW[n]}</small>}</h3>
        <p>{why[n] ?? `The tape says ${fmt(t[n].target_mm)} mm; the body reads ${fmt(t[n].body_mm)} mm.`}</p>
        <p className="fi-fine">The tape {fmt(t[n].target_mm)} mm · the body {fmt(t[n].body_mm)} mm · tolerance {fmt(t[n].effective_sigma_mm, 0)} mm</p>
      </div>)}
    </div>
  </section>;
}

// ---- The page ---------------------------------------------------------------------------------------------

const CHAPTERS: [string, string][] = [
  ["fi-tell", "Tell it more, and watch the body change"],
  ["fi-trust", "It believes a number as much as you say"],
  ["fi-unreached", "What it cannot match, it reports"],
  ["fi-claims", "What is, and is not, claimed"],
];

export default function FittingRoom() {
  const data = useFitData();
  const made = data && data !== "failed" ? data.fit.made : null;
  return <>
    <SiteHeader />
    <main id="main" className="fi-page">
      <Crumbs trail={[["Exhibition", "/"], ["Fitting the body"]]} />
      <div className="wrap">
        <header className="fi-heading">
          <p className="fi-kicker">The body · fitted in advance</p>
          <h1>A body from <em>a tape measure.</em></h1>
          <p className="fi-lead">A pattern is drafted for one child, and the drape needs that child&rsquo;s body. FrankenTextiles fits a body
            model that covers newborn to adult to whatever measurements there are, holds each to the accuracy it comes with, and labels
            everything it was not told as its own guess.</p>
          <p className="fi-note">No child is measured on this site. The tape here belongs to a size chart&rsquo;s child, 92 cm tall and two and
            a half years old: values from a children&rsquo;s sewing-pattern size chart, a 1977 survey of American children, the WHO&rsquo;s
            growth medians and a few rules of thumb, all read at that height. The body model is 145 MB, too much to send to a browser, so
            these fits were made in advance with the project&rsquo;s command line.</p>
          <nav className="fi-index" aria-label="Chapters">
            <ol>{CHAPTERS.map(([id, text], i) => <li key={id}><a href={`#${id}`}><b>{String(i + 1).padStart(2, "0")}</b>{text}</a></li>)}</ol>
          </nav>
        </header>

        {data === "failed" ? <p className="fi-placeholder" data-failed>This part of the page could not be loaded. Reloading the page usually fixes it.</p>
          : data === null ? <div className="fi-placeholder" aria-busy="true" />
          : <Workroom fit={data.fit} mesh={data.mesh} />}

        <section className="fi-chapter" aria-labelledby="fi-claims">
          <div className="fi-chapter-head"><span>04</span><h2 id="fi-claims">What is, and is not, claimed</h2></div>
          <div className="fi-claims-grid">
            <div><h3>The model is the original&rsquo;s</h3><p>The Rust body model reproduces the published one (Anny 0.6.1, from NAVER LABS
              Europe) on 16 reference bodies, newborn to adult, to within a hundred-billionth of a millimetre.</p></div>
            <div><h3>A guess is labelled a guess</h3><p>Every value the fit was not given comes back marked as the model&rsquo;s, with the
              spread of children of that height and age as its uncertainty. Nothing it read off the body is ever called measured.</p></div>
            <div><h3>A good fit is not a fitting</h3><p>A body that matches a tape tests a pattern against the measurements it was drafted
              to. Whether the garment fits the child is settled by a muslin on the child.</p></div>
            <div><h3>Shape, not a person</h3><p>The forms are the model&rsquo;s shape, shown as a tailor&rsquo;s linen form: no skin, hair or
              likeness, because none of those come from the model, and no real child&rsquo;s numbers.</p></div>
          </div>
          {made && <p className="fi-fine fi-made">Made with <code>{made.command}</code> from commit {made.engine_commit.slice(0, 8)}, body
            model {made.body_model}, on the chart child of the project&rsquo;s reference fixtures (<code>{made.fixture}</code>).</p>}
          <div className="fi-links">
            <a href="/measuring/">Measure: which measurements a pattern needs, and when they are enough →</a>
            <a href="/how-it-works/#body">How the body model works →</a>
            <a href={`${repo}/blob/main/crates/ftx-body/src/fit.rs`}>Read the fitting code (source) →</a>
          </div>
        </section>
      </div>
    </main>
    <SiteFooter />
  </>;
}
