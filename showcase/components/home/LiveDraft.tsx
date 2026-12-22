"use client";

import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { createWorkerEngine, type EngineState } from "../site/workerEngine";

// The home page's live demo: the project's own engine (ftx-wasm, the same one every workbench runs) drafts a
// whole pattern for a size-chart child, walks every seam, checks every ease point and writes every export, in
// the reader's tab. It opens on a round the same engine made at build time (public/home/draft-opening.json,
// scripts/bake-home-draft.mjs), then swaps in live rounds once the engine has loaded.

type Program = "zouave_bolero" | "zouave_trousers" | "fez";
type Seam = { seam: string; status: string; a: number; b: number; residual: number };
type Point = { id: string; label: string; status: string; body: number; finished: number; ease: number; target: [number, number, number] | null };
type FileRow = { name: string; label: string; bytes: number };
type Summary = {
  program: Program; stature: number; age_months: number; status: string; title: string;
  pieces: { id: string; name: string; qty: number }[]; seams: Seam[]; points: Point[];
  exports: { pass: boolean; checks: string }; files: FileRow[]; svg: string; engine_ms?: number; extent?: [number, number];
};
type Opening = { engine: string; stature: number; garments: Record<Program, Summary> };

const GARMENTS: { id: Program; name: string; note: string }[] = [
  { id: "zouave_bolero", name: "Jacket", note: "Open bolero, set-in sleeves" },
  { id: "zouave_trousers", name: "Trousers", note: "Elastic waist, gathered cuffs" },
  { id: "fez", name: "Fez", note: "Cone crown, round tip" },
];
const MIN = 80, MAX = 128;
const AGES: [number, number][] = [[80, 12], [86, 18], [92, 30], [98, 36], [104, 48], [110, 60], [116, 72], [122, 84], [128, 96]];
function ageFor(stature: number) {
  for (let i = 1; i < AGES.length; i++) {
    const [s0, a0] = AGES[i - 1], [s1, a1] = AGES[i];
    if (stature <= s1) return Math.round(a0 + (a1 - a0) * (stature - s0) / (s1 - s0));
  }
  return AGES[AGES.length - 1][1];
}
const engine = createWorkerEngine("/home/draft-worker.js");

function ageLabel(months: number) {
  const y = Math.floor(months / 12), m = months % 12;
  if (y === 0) return `${m} months`;
  return m === 0 ? `${y} ${y === 1 ? "year" : "years"}` : `${y} yr ${m} mo`;
}
const seamName = (s: string) => s.replace(/_([RL])$/, " ($1)").replace(/_/g, " ");
const kb = (n: number) => n >= 1e6 ? `${(n / 1e6).toFixed(1)} MB` : `${Math.max(1, Math.round(n / 1024))} KB`;
const kind = (name: string) => (/\.([a-z0-9]+)$/i.exec(name)?.[1] ?? "").toUpperCase();

/** The engine's own master SVG, nested at true scale on a cutting mat sized for the largest child. */
function Mat({ summary, extent, plotKey }: { summary: Summary; extent: [number, number]; plotKey: number }) {
  const inner = useMemo(() => {
    const svg = summary.svg.replace(/<\?xml[^>]*>\s*/, "");
    const m = /viewBox="0 0 ([\d.]+) ([\d.]+)"/.exec(svg);
    const w = m ? Number(m[1]) : extent[0], h = m ? Number(m[2]) : extent[1];
    // Size the nested drawing in the mat's millimetres; its own width/height say "…mm", which nesting would misread.
    return svg.replace(/<svg([^>]*?)\swidth="[^"]*"\s+height="[^"]*"/, `<svg$1 x="${(extent[0] - w) / 2}" y="${(extent[1] - h) / 2}" width="${w}" height="${h}"`);
  }, [summary.svg, extent]);
  const host = useRef<SVGGElement>(null);
  useLayoutEffect(() => {
    // Plot the solid cut lines in, as a plotter would, each time a new round lands (the group is remounted).
    // Only the cut lines: the seam lines carry the engine's own dash pattern, which pathLength would rescale.
    host.current?.querySelectorAll<SVGPathElement>(".cut path").forEach(p => p.setAttribute("pathLength", "1"));
  }, [inner, plotKey]);
  const [W, H] = extent;
  return <svg className="ld-mat" viewBox={`-10 -10 ${W + 20} ${H + 20}`} role="img" aria-label={`${summary.title}: the pattern pieces drawn by the engine, at true relative scale on a 10 mm grid`}>
    <defs>
      {/* pattern paper: a faint 10 mm square and a firmer 50 mm one */}
      <pattern id="ld-grid10" width="10" height="10" patternUnits="userSpaceOnUse"><path d="M10 0H0V10" fill="none" stroke="#e2dacb" strokeWidth=".4"/></pattern>
      <pattern id="ld-grid50" width="50" height="50" patternUnits="userSpaceOnUse"><rect width="50" height="50" fill="url(#ld-grid10)"/><path d="M50 0H0V50" fill="none" stroke="#c9bea9" strokeWidth=".7"/></pattern>
    </defs>
    {/* far past the view box on every side: the mat is wider than the pattern, and its grid should be too */}
    <rect x="-3000" y="-3000" width={W + 6000} height={H + 6000} fill="url(#ld-grid50)"/>
    <g ref={host} key={plotKey} className="ld-plot" dangerouslySetInnerHTML={{ __html: inner }}/>
    <g className="ld-ruler" aria-hidden="true"><path d={`M0 ${H + 4}h100`}/><path d={`M0 ${H + 1}v6M100 ${H + 1}v6M50 ${H + 2.5}v3`}/></g>
  </svg>;
}

function EaseBar({ p }: { p: Point }) {
  if (!p.target) return null;
  const [lo, nom, hi] = p.target;
  const pad = (hi - lo) * 0.35, a = lo - pad, b = hi + pad, span = b - a;
  const at = (v: number) => span > 0 ? `${Math.min(100, Math.max(0, ((v - a) / span) * 100))}%` : "50%";
  return <span className="ld-bar" aria-hidden="true">
    <span className="ld-band" style={{ left: at(lo), right: `calc(100% - ${at(hi)})` }}/>
    <span className="ld-nom" style={{ left: at(nom) }}/>
    <span className="ld-dot" data-ok={p.status === "IN_BAND" || undefined} style={{ left: at(p.ease) }}/>
  </span>;
}

export default function LiveDraft() {
  const [opening, setOpening] = useState<Opening | null>(null);
  const [program, setProgram] = useState<Program>("zouave_bolero");
  const [stature, setStature] = useState(92);
  const [live, setLive] = useState<Partial<Record<Program, Summary>>>({});
  const liveRef = useRef(live);
  liveRef.current = live;
  const [state, setState] = useState<EngineState>(engine.engineState());
  const [loaded, setLoaded] = useState<[number, number] | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [plotKey, setPlotKey] = useState(0);
  const [stamp, setStamp] = useState(0); // bumps the pipeline lights on each landed round
  const want = useRef({ program, stature });
  const inflight = useRef(false), dirty = useRef(false);
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    const ctl = new AbortController();
    void fetch("/home/draft-opening.json", { signal: ctl.signal })
      .then(r => { if (!r.ok) throw new Error(String(r.status)); return r.json(); })
      .then(setOpening)
      .catch(() => { if (!ctl.signal.aborted) setError("The first view could not load."); });
    return () => ctl.abort();
  }, []);
  useEffect(() => engine.onEngineState(setState), []);
  useEffect(() => engine.onProgress((l, t) => setLoaded([l, t])), []);

  const pump = useCallback(() => {
    if (inflight.current) { dirty.current = true; return; }
    inflight.current = true; setBusy(true);
    const job = { ...want.current };
    void engine.runEngine("draft", job).then(reply => {
      inflight.current = false;
      if (reply.ok) {
        const s = reply.result as Summary;
        setLive(prev => ({ ...prev, [s.program]: s }));
        setError(null);
        setStamp(n => n + 1);
      } else setError(reply.message);
      if (dirty.current) { dirty.current = false; pump(); } else setBusy(false);
    });
  }, []);

  const request = useCallback((next: { program?: Program; stature?: number }) => {
    want.current = { ...want.current, ...next };
    const { program: p, stature: s } = want.current;
    if ((next.program !== undefined || next.stature !== undefined) && !inflight.current && liveRef.current[p]?.stature === s) {
      setError(null);
      return;
    }
    pump();
  }, [pump]);

  // Start the engine once the demo has been on screen for a moment (not on a data-saver connection): the
  // opening round is replaced by the same round made live, and every control after that is live.
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const save = (navigator as Navigator & { connection?: { saveData?: boolean } }).connection?.saveData;
    if (save) return;
    let timer = 0;
    const io = new IntersectionObserver(([e]) => {
      clearTimeout(timer);
      if (e.isIntersecting && engine.engineState() === "idle") timer = window.setTimeout(() => request({}), 900);
    }, { threshold: 0.3 });
    io.observe(el);
    return () => { io.disconnect(); clearTimeout(timer); };
  }, [request]);

  const shown: Summary | undefined = (() => {
    const l = live[program];
    if (l && l.stature === stature) return l;
    if (l && busy) return l; // keep the last live round on the mat while the next one is drafted
    if (opening && stature === opening.stature) return opening.garments[program];
    return l ?? opening?.garments[program];
  })();
  const extent = opening?.garments[program].extent ?? [500, 700];
  const isLive = !!live[program] && live[program]!.stature === stature;
  useEffect(() => { setPlotKey(k => k + 1); }, [shown?.svg]);

  async function download(f: FileRow) {
    if (!shown) return;
    const reply = await engine.runEngine("file", { program: shown.program, stature: shown.stature, name: f.name });
    if (!reply.ok) { setError(reply.message); return; }
    setError(null);
    const url = URL.createObjectURL(new Blob([reply.result.bytes]));
    const a = Object.assign(document.createElement("a"), { href: url, download: f.name });
    document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 4000);
  }

  const seamsOk = shown ? shown.seams.filter(s => s.status === "PASS").length : 0;
  const pointsOk = shown ? shown.points.filter(p => p.status === "IN_BAND").length : 0;
  const checks = shown ? /(\d+)\/(\d+)/.exec(shown.exports.checks) : null;
  const engineLine = state === "ready" ? "Drafting live in this tab"
    : state === "loading" ? (loaded
      ? (loaded[0] > loaded[1]
        ? `Getting ready: ${(loaded[0] / 1e6).toFixed(1)} MB loaded`
        : `Getting ready: ${(loaded[0] / 1e6).toFixed(1)} of ${(loaded[1] / 1e6).toFixed(1)} MB`)
      : "Getting ready…")
    : state === "failed" ? "The live version could not start here. This pattern was drafted earlier." : "Pick a garment or a height to start";
  const age = shown?.stature === stature ? Math.round(shown.age_months) : ageFor(stature);

  const stale = !!shown && shown.stature !== stature;
  const staleMessage = !stale ? null
    : busy ? `Drafting ${stature} cm…`
    : state === "failed" ? `${stature} cm cannot be drafted here`
    : error ? `Could not draft ${stature} cm`
    : `Drafting ${stature} cm…`;
  return <div className="ld" ref={box} data-state={state} data-busy={busy || undefined}>
    <div className="ld-top">
      <span className="ld-led" aria-hidden="true"/>
      <span className="ld-engine" role="status">{engineLine}</span>
      <span className="ld-ms micro">{isLive && shown?.engine_ms ? `Drafted, checked and exported in ${Math.round(shown.engine_ms)} ms` : busy ? "Drafting…" : ""}</span>
    </div>

    <div className="ld-body">
      <div className="ld-controls">
        <div className="ld-group" role="group" aria-label="Garment">
          <span className="micro ld-label">01 · Garment</span>
          {GARMENTS.map(g => <button key={g.id} type="button" aria-pressed={program === g.id}
            onClick={() => { setProgram(g.id); request({ program: g.id }); }}>
            <strong>{g.name}</strong><small>{g.note}</small></button>)}
        </div>
        <label className="ld-group ld-slider">
          <span className="micro ld-label">02 · Child&rsquo;s height</span>
          <span className="ld-readout"><strong>{stature}</strong> cm <small>≈ {ageLabel(age)}</small></span>
          <input type="range" min={MIN} max={MAX} step={1} value={stature} aria-valuetext={`${stature} centimetres`}
            onChange={e => { const v = Number(e.target.value); setStature(v); request({ stature: v }); }}/>
          <span className="ld-scale micro" aria-hidden="true"><span>{MIN}</span><span>{MAX} cm</span></span>
        </label>
        <div className="ld-group ld-pieces">
          <span className="micro ld-label">03 · Pieces</span>
          <ul>{shown?.pieces.map(p => <li key={p.id}><span>{p.name.toLowerCase()}</span><em>×{p.qty}</em></li>)}</ul>
        </div>
      </div>

      <div className="ld-stage">
        <div className="ld-matbox" data-stale={stale || undefined}>
          {shown ? <Mat summary={shown} extent={extent} plotKey={plotKey}/> : <div className="ld-mat ld-empty"/>}
          <span className="ld-tag micro">{shown ? `${shown.stature} cm · ${isLive ? "drafted just now" : "drafted earlier"}` : ""}</span>
          {staleMessage && <span className="ld-wait micro" role="status">{staleMessage}</span>}
        </div>
        <ol className="ld-pipe" key={stamp} aria-label="What the engine just did">
          <li><b>Draft</b>{shown?.pieces.length ?? "–"} pieces</li>
          <li><b>Walk seams</b>{seamsOk}/{shown?.seams.length ?? "–"} match</li>
          <li><b>Check ease</b>{pointsOk}/{shown?.points.length ?? "–"} in band</li>
          <li><b>Export</b>{shown?.files.length ?? "–"} files</li>
          <li><b>Verify</b>{checks ? `${checks[1]}/${checks[2]}` : "–"} checks</li>
        </ol>
        {error && <p className="ld-error" role="alert">{error}</p>}
      </div>

      <div className="ld-panels">
        <section aria-label="Seams">
          <header><span className="micro">Seams</span><b data-ok={seamsOk === shown?.seams.length || undefined}>{seamsOk}/{shown?.seams.length ?? 0} match</b></header>
          <ul className="ld-seams">{shown?.seams.slice(0, 8).map(s => <li key={s.seam}>
            <span>{seamName(s.seam)}</span><span className="ld-num">{s.a.toFixed(1)}<i>↔</i>{s.b.toFixed(1)}{s.status === "PASS" && Math.abs(s.a - s.b) > 0.05 && <span className="ld-eased" title="One side is eased onto the other by design">eased</span>}</span>
            <span className="ld-ok" data-ok={s.status === "PASS" || undefined}>{s.status === "PASS" ? "✓" : "✕"}</span></li>)}
            {shown && shown.seams.length > 8 && <li className="ld-more">+ {shown.seams.length - 8} more, all walked</li>}</ul>
        </section>
        <section aria-label="Ease">
          <header><span className="micro">Ease on the body</span><b data-ok={pointsOk === shown?.points.length || undefined}>{pointsOk}/{shown?.points.length ?? 0} in band</b></header>
          <ul className="ld-ease">{shown?.points.slice(0, 5).map(p => <li key={p.id} title={p.label}>
            <span className="ld-ease-name">{p.label.replace(/\s*\(.*\)$/, "")}</span>
            <span className="ld-num">{p.ease > 0 ? "+" : ""}{p.ease.toFixed(0)} mm</span>
            <EaseBar p={p}/></li>)}</ul>
        </section>
        <section aria-label="Files written">
          <header><span className="micro">Files written</span><b data-ok={shown?.exports.pass || undefined}>{checks ? `${checks[1]}/${checks[2]} checks` : ""}</b></header>
          <ul className="ld-files">{shown?.files.map(f => <li key={f.name}>
            <button type="button" onClick={() => void download(f)} title={`Download ${f.name}, made in your browser`}>
              <span className="ld-kind">{kind(f.name)}</span><span className="ld-file-label">{f.label.startsWith("Soutache") ? "Embroidery guide (DST files in zip)" : f.label.replace(/ \(.*\)$/, "").replace(/:.*$/, "")}</span>
              <span className="ld-num">{kb(f.bytes)}</span><span aria-hidden="true" className="ld-dl">↓</span></button></li>)}</ul>
        </section>
      </div>
    </div>
  </div>;
}
