"use client";

import { useEffect, useMemo, useState } from "react";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import { repo, workbench } from "../site/links";
import { createWorkerEngine, type EngineState } from "../site/workerEngine";
import { bounds, defaults, edgePoints, seamSide, SEAMS, toolOf, TOOLS, type Kind, type Op, type Piece } from "./operations";
import "./alter.css";

const engine = createWorkerEngine("/altering/worker.js");

const fmt = (n: number, d = 0) => n.toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d });
const secs = (ms: number) => (ms < 100 ? `${Math.max(1, Math.round(ms))} ms` : `${(ms / 1000).toFixed(ms < 1000 ? 2 : 1)} s`);

interface Seam { seam: string; a: string; b: string; len_a_mm: number; len_b_mm: number; ratio: number; target_ratio: string; residual_mm: number; status: string }
interface Point { id: string; label: string; body_mm: number; finished_mm: number; ease_mm: number; target_mm: [number, number, number]; status: string }
interface Truing { seam: string; at: string; line: string; deviation_deg: number; message: string; status: string }
interface Checks { status: string; basis: Record<string, string>; summary: { points_out_of_band: number; seams_failing: number; truing_failing: number } | null; seams: Seam[]; points: Point[]; truing: Truing[] }
interface Result { pieces: Piece[]; checks: Checks; why: string[] }
interface Opening { engine: { stamp: string }; drafted: { pieces: Piece[]; checks: Checks }; opening: Result & { tool: Kind; values: Record<string, number>; op: Op } }
type Step = { op: Op; label: string };
type Refusal = { key: string; code: string; message: string };

function useOpening() {
  const [data, setData] = useState<Opening | null | "failed">(null);
  useEffect(() => {
    const ctl = new AbortController();
    fetch("/exhibits/alter/opening.json", { signal: ctl.signal })
      .then(r => { if (!r.ok) throw new Error(String(r.status)); return r.json(); })
      .then(setData)
      .catch(() => { if (!ctl.signal.aborted) setData("failed"); });
    return () => ctl.abort();
  }, []);
  return data;
}

function useEngineState() {
  const [s, setS] = useState<EngineState>(engine.engineState);
  useEffect(() => engine.onEngineState(setS), []);
  return s;
}

function EngineNote({ state, ms, live }: { state: EngineState; ms: number | null; live: boolean }) {
  if (state === "loading") return <p className="al-engine" data-state="loading">Loading the engine into this tab (about 8 MB, once)…</p>;
  if (state === "failed") return <p className="al-engine" data-state="failed">The engine could not start in this browser ({engine.engineFailure()}). Only the opening step was worked out in advance.</p>;
  if (live && ms !== null) return <p className="al-engine" data-state="ready">Altered and checked in this tab in {secs(ms)} by the project&rsquo;s engine.</p>;
  return <p className="al-engine" data-state="baked">Made in advance by the same engine. Change anything to run it in this tab.</p>;
}

const describe = (kind: Kind, v: Record<string, number>) => {
  if (kind === "lengthen") return `${v.add >= 0 ? "Lengthened" : "Shortened"} the back ${fmt(Math.abs(v.add))} mm, cut at ${fmt(v.at)} mm`;
  if (kind === "widen") return `${v.add >= 0 ? "Widened" : "Narrowed"} the back ${fmt(Math.abs(v.add))} mm, ${fmt(v.from)} mm from the centre back`;
  if (kind === "tip") return `Moved the back's shoulder tip ${fmt(v.dx)} mm out, ${fmt(v.dy)} mm up`;
  return `Set the sleeve cap ${fmt(v.ease, 1)}% longer than the armhole`;
};

// ---- The drawing -----------------------------------------------------------------------------------------

const ORDER = ["back", "front", "sleeve"];

function Drawing({ drafted, altered, failing }: { drafted: Piece[]; altered: Piece[]; failing: Set<string> }) {
  const gap = 46, pad = 16, label = 30, bar = 28;
  // Each piece in its own drafting frame (mm, y up), side by side and top-aligned; the drawing flips y.
  const layout = useMemo(() => {
    let x = pad;
    const placed = ORDER.map(id => {
      const before = drafted.find(p => p.id === id), after = altered.find(p => p.id === id);
      const b = bounds([before, after].filter(Boolean) as Piece[]);
      const at = { id, before, after, b, dx: x - b.x0, top: b.y1 + pad };
      x += b.x1 - b.x0 + gap;
      return at;
    });
    const tallest = Math.max(...placed.map(p => p.b.y1 - p.b.y0));
    return { placed, width: x - gap + pad, height: tallest + pad * 2 + label + bar };
  }, [drafted, altered]);
  const xy = (x: number, y: number, dx: number, top: number) => `${(x + dx).toFixed(1)},${(top - y).toFixed(1)}`;
  const path = (p: Piece, dx: number, top: number, edges = p.edges) => edges.map(e => edgePoints(p, e).map(([x, y], i) =>
    `${i ? "L" : "M"}${xy(x, y, dx, top)}`).join("")).join("");
  const outline = (p: Piece, dx: number, top: number) => {
    // One closed loop through every edge in order (the edges run counter-clockwise around the piece).
    const pts = p.edges.flatMap((e, k) => edgePoints(p, e).slice(k ? 1 : 0));
    return pts.map(([x, y], i) => `${i ? "L" : "M"}${xy(x, y, dx, top)}`).join("") + "Z";
  };
  const barY = layout.height - pad;
  return <svg className="al-drawing" viewBox={`0 0 ${layout.width.toFixed(0)} ${layout.height.toFixed(0)}`} role="img"
    aria-label="The bolero's back (half, cut on the fold), front and sleeve: dashed as drafted, solid as altered, with any seam that no longer matches in red.">
    {layout.placed.map(({ id, before, after, b, dx, top }) => <g key={id}>
      {before && <path className="al-before" d={outline(before, dx, top)} />}
      {after && <path className="al-after" d={outline(after, dx, top)} />}
      {after && <path className="al-fail" d={path(after, dx, top, after.edges.filter(e => failing.has(`${id}/${e.id}`)))} />}
      {after?.onFold && (() => {
        const e = after.edges.find(x => x.id === after.onFold);
        return e ? <path className="al-fold" d={path(after, dx, top, [e])} /> : null;
      })()}
      {after?.grain && <path className="al-grain" d={`M${xy(after.grain[0][0], after.grain[0][1], dx, top)}L${xy(after.grain[1][0], after.grain[1][1], dx, top)}`} />}
      <text className="al-name" x={b.x0 + dx} y={top - b.y0 + label - 8}>{(after ?? before)?.name}{after?.onFold ? " · half, cut on the fold" : ""}</text>
    </g>)}
    <path className="al-bar" d={`M${pad},${barY - 6}V${barY}H${pad + 100}V${barY - 6}`} />
    <text className="al-name" x={pad + 108} y={barY}>100 mm</text>
  </svg>;
}

// ---- The checks ------------------------------------------------------------------------------------------

function band(target: string): [number, number] {
  const [lo, hi] = target.split(/[–-]/).map(Number);
  return [lo, Number.isFinite(hi) ? hi : lo];
}

function SeamRows({ seams }: { seams: Seam[] }) {
  const rows = seams.filter(s => SEAMS[s.seam]);
  const lo = 0.85, hi = 1.2, at = (r: number) => `${((Math.min(hi, Math.max(lo, r)) - lo) / (hi - lo)) * 100}%`;
  return <table className="al-seams">
    <caption>Seam walk: each pair of edges sewn together <small>right side shown; the left mirrors it</small></caption>
    <thead><tr><th>Seam</th><th>Lengths</th><th>One edge over the other</th><th>Check</th></tr></thead>
    <tbody>{rows.map(s => {
      const [b0, b1] = band(s.target_ratio);
      return <tr key={s.seam} data-fail={s.status !== "PASS" || undefined}>
        <td>{SEAMS[s.seam]}</td>
        <td className="al-mono">{fmt(s.len_a_mm, 1)} · {fmt(s.len_b_mm, 1)} mm</td>
        <td><span className="al-band" role="img" aria-label={`ratio ${fmt(s.ratio, 3)}, allowed ${s.target_ratio}`}>
          <i style={{ left: at(b0), width: `calc(${at(b1)} - ${at(b0)} + 2px)` }} /><b style={{ left: at(s.ratio) }} /></span>
          <small className="al-mono">{fmt(s.ratio, 3)} <span>allowed {s.target_ratio}</span></small></td>
        <td><span className="al-chip" data-ok={s.status === "PASS" || undefined}>{s.status === "PASS" ? "Matches" : "Does not match"}</span></td>
      </tr>;
    })}</tbody>
  </table>;
}

function EaseRows({ points }: { points: Point[] }) {
  return <table className="al-ease">
    <caption>Ease: how much bigger the garment is than the body <small>against each point&rsquo;s band (least · usual · most)</small></caption>
    <thead><tr><th>Where</th><th>Body · garment</th><th>Ease</th><th>Check</th></tr></thead>
    <tbody>{points.map(p => {
      const [mn, nom, mx] = p.target_mm;
      const lo = Math.min(mn, p.ease_mm) - 10, hi = Math.max(mx, p.ease_mm) + 10;
      const at = (v: number) => `${((v - lo) / (hi - lo)) * 100}%`;
      return <tr key={p.id} data-fail={p.status !== "IN_BAND" || undefined}>
        <td>{p.label}</td>
        <td className="al-mono">{fmt(p.body_mm)} · {fmt(p.finished_mm)} mm</td>
        <td><span className="al-band" role="img" aria-label={`ease ${fmt(p.ease_mm, 1)} mm, band ${mn} to ${mx} mm`}>
          <i style={{ left: at(mn), width: `calc(${at(mx)} - ${at(mn)})` }} /><s style={{ left: at(nom) }} /><b style={{ left: at(p.ease_mm) }} /></span>
          <small className="al-mono">{fmt(p.ease_mm, 1)} mm <span>{mn} · {nom} · {mx}</span></small></td>
        <td><span className="al-chip" data-ok={p.status === "IN_BAND" || undefined}>{p.status === "IN_BAND" ? "In band" : p.status === "HIGH" ? "Too loose" : p.status === "LOW" ? "Too tight" : p.status}</span></td>
      </tr>;
    })}</tbody>
  </table>;
}

// ---- The workroom: both chapters share one state ---------------------------------------------------------

function Workroom({ data, state }: { data: Opening; state: EngineState }) {
  const first = data.opening;
  const [steps, setSteps] = useState<Step[]>([]);
  const [kind, setKind] = useState<Kind>(first.tool);
  const [values, setValues] = useState<Record<string, number>>(first.values);
  const [trying, setTrying] = useState(true);
  const [pendingFix, setPendingFix] = useState<Step | null>(null);
  const tool = toolOf(kind);
  const ops = useMemo(() => [...steps.map(s => s.op), ...(pendingFix ? [pendingFix.op] : trying ? [tool.make(values)] : [])],
    [steps, pendingFix, trying, tool, values]);
  const key = JSON.stringify(ops);
  const draftedKey = "[]", openingKey = JSON.stringify([first.op]);
  const [shown, setShown] = useState<Result & { key: string; ms: number | null; live: boolean }>({ ...first, key: openingKey, ms: null, live: false });
  const [why, setWhy] = useState<Record<string, string>>({ [openingKey]: first.why[0] });
  const [refusal, setRefusal] = useState<Refusal | null>(null);
  const ask = useMemo(() => engine.latest(), []);

  useEffect(() => {
    // The drafted bolero and the opening step are baked; anything else is replayed by the engine.
    if (key === draftedKey) { setShown({ ...data.drafted, why: [], key, ms: null, live: false }); setRefusal(null); return; }
    if (key === openingKey && !shown.live) { setShown({ ...first, key, ms: null, live: false }); setRefusal(null); return; }
    if (key === shown.key) { setRefusal(null); return; }
    let stale = false;
    const timer = setTimeout(async () => {
      const reply = await ask("replay", { ops });
      if (!reply || stale) return;
      if (!reply.ok) { if (reply.code !== "engine_unavailable") setRefusal({ key, code: reply.code, message: reply.message }); return; }
      setRefusal(null);
      const r = reply.result as Result;
      setShown({ ...r, key, ms: reply.ms, live: true });
      setWhy(w => ({ ...w, ...Object.fromEntries(r.why.map((text, i) => [JSON.stringify(ops.slice(0, i + 1)), text])) }));
      if (pendingFix) {
        const accepted = pendingFix;
        setSteps(s => [...s, accepted]);
        setPendingFix(null);
      }
    }, 300);
    return () => { stale = true; clearTimeout(timer); };
    // `shown.live`/`shown.key`/`pendingFix` only decide caching or promotion for this `key`; `key` already encodes every op.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key, ask, data]);

  const activeRefusal = refusal?.key === key ? refusal : null;
  const synced = shown.key === key && !activeRefusal;
  const busy = !synced && !activeRefusal && state !== "failed";
  const c = shown.checks;
  const failingSeams = c.seams.filter(s => s.status !== "PASS");
  const failing = new Set(failingSeams.flatMap(s => [s.a, s.b].map(seamSide).map(x => `${x.piece}/${x.edge}`)));
  const fixable = failingSeams.filter(s => SEAMS[s.seam]);
  const choose = (k: Kind) => { setPendingFix(null); setKind(k); setValues(defaults(toolOf(k))); setTrying(true); };
  const keep = () => { if (!synced) return; if (trying) setSteps(s => [...s, { op: tool.make(values), label: describe(kind, values) }]); setTrying(false); };
  const fix = (seam: string) => {
    if (!synced) return;
    if (trying) {
      setSteps(s => [...s, { op: tool.make(values), label: describe(kind, values) }]);
      setTrying(false);
    }
    setPendingFix({ op: { op: "true-seam", seam, end: "end" }, label: `Trued the ${SEAMS[seam].toLowerCase()}` });
  };
  const undo = () => { if (pendingFix) setPendingFix(null); else if (trying) setTrying(false); else setSteps(s => s.slice(0, -1)); };
  const verdict = c.status === "CONVERGED" ? "Every flat check passes"
    : [c.summary?.seams_failing ? `${c.summary.seams_failing} seam${c.summary.seams_failing === 1 ? "" : "s"} no longer match` : null,
      c.summary?.points_out_of_band ? `${c.summary.points_out_of_band} ease${c.summary.points_out_of_band === 1 ? "" : "s"} out of band` : null,
      c.summary?.truing_failing ? `${c.summary.truing_failing} corner${c.summary.truing_failing === 1 ? "" : "s"} to true` : null].filter(Boolean).join(" · ") || c.status;
  return <>
    <section className="al-chapter" aria-labelledby="al-alter">
      <div className="al-chapter-head"><span>01</span><h2 id="al-alter">Change one thing, and see what it breaks</h2>
        <p>A child&rsquo;s bolero, drafted by the engine for the 92 cm reference wearer: back, front and sleeve. Choose a change a
          pattern-maker would make and move its sliders. The engine alters the pattern and checks it again. When a seam stops
          matching, it can true the seam for you, and then it checks again.</p></div>
      <div className="al-room" data-busy={busy || undefined}>
        <figure className="al-stage">
          <Drawing drafted={data.drafted.pieces} altered={shown.pieces} failing={failing} />
          <figcaption><span className="al-key" data-k="before">as drafted</span><span className="al-key" data-k="after">altered</span>
            <span className="al-key" data-k="fail">a seam edge that no longer matches its partner</span></figcaption>
          <div className="al-verdict" data-ok={c.status === "CONVERGED" || undefined} role="status" aria-live="polite">
            <b>{verdict}</b><span className="al-mono">{c.status}</span>
          </div>
        </figure>
        <div className="al-panel">
          <div className="al-tools" role="group" aria-label="Alteration">
            {TOOLS.map(t => <button key={t.kind} type="button" aria-pressed={trying && kind === t.kind} onClick={() => choose(t.kind)}>{t.name}</button>)}
          </div>
          {trying ? <div className="al-trying">
            <p>{tool.says}</p>
            {tool.params.map(p => <label key={p.key} className="al-slider"><span>{p.label}<b>{fmt(values[p.key], p.step < 1 ? 1 : 0)} {p.unit}</b></span>
              <input type="range" min={p.min} max={p.max} step={p.step} value={values[p.key]} aria-label={p.label}
                aria-valuetext={`${values[p.key]} ${p.unit === "%" ? "percent" : "millimetres"}`}
                onChange={e => { const v = Number(e.target.value); setValues(s => ({ ...s, [p.key]: v })); }} /></label>)}
            <div className="al-actions"><button type="button" className="al-primary" onClick={keep} disabled={!synced}>Keep this change</button>
              <button type="button" onClick={undo}>Don&rsquo;t</button></div>
          </div> : <p className="al-hint">Choose a change above{steps.length ? ", or undo the last step" : ""}.</p>}
          {fixable.length > 0 && synced && <div className="al-fixes">
            <p>The engine can true a seam: move the end of one edge along the seam until the two edges match again.</p>
            {fixable.map(s => <button key={s.seam} type="button" onClick={() => fix(s.seam)}>True the {SEAMS[s.seam].toLowerCase()}</button>)}
          </div>}
          {activeRefusal && <p className="al-refused" role="alert"><b>The engine refuses {activeRefusal.code.startsWith("step") ? activeRefusal.code : "this"}.</b> {activeRefusal.message}
            <small>the drawing and checks are the last ones it accepted</small></p>}
          <ol className="al-steps" aria-label="Steps kept">
            <li data-done>Drafted the bolero for the 92 cm reference wearer</li>
            {steps.map((s, i) => <li key={i} data-done><b>{s.label}</b><small>{why[JSON.stringify(steps.slice(0, i + 1).map(x => x.op))] ?? "…"}</small></li>)}
            {pendingFix ? <li data-trying><b>Trying: {pendingFix.label}</b><small>{why[key] ?? (busy ? "…" : "")}</small></li>
              : trying && <li data-trying><b>Trying: {describe(kind, values)}</b><small>{why[key] ?? (busy ? "…" : "")}</small></li>}
          </ol>
          <div className="al-actions">
            <button type="button" onClick={undo} disabled={!steps.length && !trying && !pendingFix}>Undo</button>
            <button type="button" onClick={() => { setSteps([]); setPendingFix(null); setTrying(false); }} disabled={!steps.length && !trying && !pendingFix}>Back to the draft</button>
          </div>
          <EngineNote state={state} ms={shown.ms} live={shown.live} />
        </div>
      </div>
    </section>

    <section className="al-chapter" aria-labelledby="al-checks">
      <div className="al-chapter-head"><span>02</span><h2 id="al-checks">What the checks read, after every step</h2>
        <p>The same flat checks run after every change: do the edges that are sewn together have the right lengths, is the garment
          the right amount bigger than the body at each point that matters, and do lines that cross a seam run straight through
          it. They read the pattern on show above.</p></div>
      <div className="al-checks" data-busy={busy || undefined}>
        <SeamRows seams={c.seams} />
        <EaseRows points={c.points} />
        <div className="al-corners">
          <h3>Corners where two pieces meet</h3>
          {c.truing.length ? <ul>{c.truing.filter(t => t.seam.endsWith("_R") || !t.seam.includes("_")).map((t, i) =>
            <li key={i}><b>{t.message || `${t.line}: ${fmt(t.deviation_deg, 1)}°`}</b><small className="al-mono">{t.at}</small></li>)}</ul>
            : <p>Every line that crosses a seam runs straight through it.</p>}
          {c.truing.length > 0 && <p className="al-fine">The engine names the corner and the angle; redrawing the curve through it is a
            pattern-maker&rsquo;s call, so no button does it here.</p>}
        </div>
      </div>
    </section>
  </>;
}

// ---- The page ---------------------------------------------------------------------------------------------

const CHAPTERS: [string, string][] = [
  ["al-alter", "Change one thing, see what it breaks"],
  ["al-checks", "What the checks read"],
  ["al-parity", "The same answers as the tool it replaces"],
  ["al-claims", "What is, and is not, claimed"],
];

export default function AlterRoom() {
  const data = useOpening();
  const state = useEngineState();
  return <>
    <SiteHeader />
    <main id="main" className="al-page">
      <Crumbs trail={[["Exhibition", "/"], ["Altering"]]} />
      <div className="wrap">
        <header className="al-heading">
          <p className="al-kicker">Altering · runs in your browser</p>
          <h1>Alter one piece, <em>check them all.</em></h1>
          <p className="al-lead">A pattern is a set of agreements. A back&rsquo;s armhole must match the sleeve sewn into it, a side seam
            its partner, the ease at the chest its band. Change one piece and an agreement breaks somewhere else. FrankenTextiles alters
            a pattern the way a pattern-maker does (slash and spread, move a corner, ease a sleeve cap, true a seam), checks every
            agreement again after each step, and says in plain words what broke.</p>
          <nav className="al-index" aria-label="Chapters">
            <ol>{CHAPTERS.map(([id, text], i) => <li key={id}><a href={`#${id}`}><b>{String(i + 1).padStart(2, "0")}</b>{text}</a></li>)}</ol>
          </nav>
        </header>

        {data === "failed" ? <p className="al-placeholder" data-failed>This part of the page could not be loaded. Reloading the page usually fixes it.</p>
          : data === null ? <div className="al-placeholder" aria-busy="true" />
          : <Workroom data={data} state={state} />}

        <section className="al-chapter" aria-labelledby="al-parity">
          <div className="al-chapter-head"><span>03</span><h2 id="al-parity">The same answers as the tool it replaces</h2>
            <p>These operations were first written in Python, in the pattern-making skill this project rebuilds. The Rust port is tested
              against that original case by case, on fixtures captured from it and never regenerated from the port.</p></div>
          <dl className="al-proof">
            <div><dt>21</dt><dd>alteration cases: the drafted bolero and trousers at 80, 92 and 116 cm, a deliberately broken bolero, and
              the error paths</dd></div>
            <div><dt>27,437</dt><dd>numbers in their results, every one identical to the original&rsquo;s to the last bit, with the same
              history sentences and the same error messages</dd></div>
            <div><dt>Byte for byte</dt><dd>the altered pattern file the command line writes, against the original tool&rsquo;s, for all
              17 documents compared</dd></div>
            <div><dt>48</dt><dd>validation reports, seam walks and points of measure included, identical to the original&rsquo;s, on nine
              drafted garments</dd></div>
          </dl>
          <p className="al-fine">Source: the project&rsquo;s <a href={`${repo}/blob/main/FEATURE_PARITY.md`}>feature parity table</a>
            (rows &ldquo;Alteration&rdquo; and &ldquo;Validation&rdquo;) and the tests it names.</p>
        </section>

        <section className="al-chapter al-claims" aria-labelledby="al-claims">
          <div className="al-chapter-head"><span>04</span><h2 id="al-claims">What this does, and what it does not claim</h2></div>
          <div className="al-claims-grid">
            <div><h3>Flat checks, not fit</h3><p>A seam that matches can be sewn; an ease in its band is the usual allowance. Whether
              the altered bolero fits a child is settled by sewing it and trying it on.</p></div>
            <div><h3>A fictional wearer</h3><p>The bolero is drafted for the reference wearer: public size-chart values for a child
              92 cm tall, not a real person.</p></div>
            <div><h3>Refused, not repaired</h3><p>An alteration the engine cannot carry out (a seam it cannot true, a cut outside the
              piece) is refused in its own words, and the pattern stays as it was.</p></div>
            <div><h3>Your own pattern</h3><p>The drafting workbench offers the same operations on any pattern it drafts or opens,
              with every export and an undo.</p></div>
          </div>
          <div className="al-links">
            <a href={workbench("index")}>Open the drafting workbench: alter your own pattern →</a>
            <a href="/measuring/">Measure the wearer the pattern is drafted for →</a>
            <a href={`${repo}/blob/main/crates/ftx-pattern/src/alter.rs`}>Read the alteration code (source) →</a>
          </div>
        </section>
      </div>
    </main>
    <SiteFooter />
  </>;
}
