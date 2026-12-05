"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import { repo, workbench } from "../site/links";
import { createWorkerEngine, type EngineState } from "../site/workerEngine";
import {
  GATE_DEFAULTS, PHONES, PHOTO_DEFAULTS, PHOTO_SIZE, PHOTO_URL, PROGRAMS, RIG, RIG_DEFAULTS,
  cameraOf, fieldsRequest, gateRequest, landmarkAt, photoRequest, rigRequest,
  type GateSettings, type PhotoSettings, type Program, type RigSettings,
} from "./requests";
import "./measure.css";

const engine = createWorkerEngine("/measuring/worker.js");

const fmt = (n: number, d = 0) => n.toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d });
// A photo or a triangulation answers in milliseconds; "0.00 s" would hide that.
const secs = (ms: number) => (ms < 100 ? `${Math.max(1, Math.round(ms))} ms` : `${(ms / 1000).toFixed(ms < 1000 ? 2 : 1)} s`);

type Refusal = { code: string; message: string };
interface Engine { stamp: string }
interface Field { name: string; role: "must" | "should"; how: string; chart: number | null; unit: "cm" | "deg" }
interface Fused { value_mm?: number; value_deg?: number; sigma_mm?: number; sigma_deg?: number; primary_provenance: string; flags: string[] }
interface Readiness { status: string; blocking: string[]; remeasure_request: string[]; advisories: string[]; checks: { garment: string; status: string; blocking: string[] }[] }
interface Gate { status: string; basis: Record<string, string>; readiness: Readiness; fused: Record<string, Fused> }
interface GateData { engine: Engine; programs: Record<Program, { fields: Field[]; gate: Gate }> }
interface PhotoScale { corners_px: [number, number][]; mm_per_px: number; edge_points: number; edge_fit_rms_px: number; tilt_deg_estimate: number | null; warnings: string[] }
interface PhotoRecord { value_mm: number; sigma_mm: number; sigma_terms_mm: { click: number; depth_offset: number; homography: number }; provenance: string; notes: string }
interface PhotoData { engine: Engine; result: { scale: PhotoScale; record: PhotoRecord } }
interface RigReport {
  status: "ACCEPTED" | "REJECTED" | "UNOBSERVABLE" | string; point_m: [number, number, number] | null; flags: string[]; fitted_max_angle_deg: number | null;
  reprojection: { error_px: number | null; partition: string; frame: { stream: string } }[];
  conditional_click_uncertainty?: { status: string; covariance_m2: { rows: number[][] } | null };
}
interface RigData { engine: Engine; report: RigReport }

/** A chapter's precomputed results; `"failed"` when they could not be fetched. */
function useJson<T>(name: string): T | null | "failed" {
  const [data, setData] = useState<T | null | "failed">(null);
  useEffect(() => {
    const ctl = new AbortController();
    fetch(`/exhibits/measure/${name}.json`, { signal: ctl.signal })
      .then(r => { if (!r.ok) throw new Error(String(r.status)); return r.json(); })
      .then(setData)
      .catch(() => { if (!ctl.signal.aborted) setData("failed"); });
    return () => ctl.abort();
  }, [name]);
  return data;
}

function Loaded<T>({ data, show }: { data: T | null | "failed"; show: (d: T) => React.ReactNode }) {
  if (data === "failed") return <p className="ms-placeholder" data-failed>This part of the page could not be loaded. Reloading the page usually fixes it.</p>;
  if (data === null) return <div className="ms-placeholder" aria-busy="true" />;
  return <>{show(data)}</>;
}

function useEngineState() {
  const [s, setS] = useState<EngineState>(engine.engineState);
  useEffect(() => engine.onEngineState(setS), []);
  return s;
}

function EngineNote({ state, ms, live }: { state: EngineState; ms: number | null; live: boolean }) {
  if (state === "loading") return <p className="ms-engine" data-state="loading">Loading the engine into this tab (about 8 MB, once)…</p>;
  if (state === "failed") return <p className="ms-engine" data-state="failed">The engine could not start in this browser ({engine.engineFailure()}). What is shown was made by the same engine in advance.</p>;
  if (live && ms !== null) return <p className="ms-engine" data-state="ready">Computed in this tab in {secs(ms)} by the project&rsquo;s engine.</p>;
  return <p className="ms-engine" data-state="baked">Made in advance by the same engine. Change anything to run it in this tab.</p>;
}

// ---- 1. The measurement gate -----------------------------------------------------------------------------

const LABELS: Record<string, string> = {
  chest: "Chest", back_neck_to_waist: "Back, neck to waist", neck_base: "Base of the neck", across_back: "Across the back",
  shoulder_length: "Shoulder length", arm_length: "Arm length", upper_arm: "Upper arm", hand_pass: "Round the hand",
  waist: "Waist", shoulder_slope_deg: "Shoulder slope", belly_depth: "Belly depth", wrist: "Wrist", hip: "Hip", outseam: "Outside leg",
  body_rise: "Body rise", total_crotch_length: "Crotch, front to back", calf: "Calf", foot_pass: "Round the foot", thigh: "Thigh",
  inseam: "Inside leg", head: "Head",
};
const label = (name: string) => LABELS[name] ?? name.replaceAll("_", " ").replace(/^./, c => c.toUpperCase());
const PROVENANCE: Record<string, string> = { MEASURED_TAPE: "from your tape", CHART_PRIOR: "the size chart’s guess", PHOTO_ESTIMATED: "from a photo", MODEL_FIT: "a body model’s prediction" };

/** One field's verdict and every gate line about it (spec 02 A.7: each line starts `<name>:`, optional ones
 *  `optional — <name>:`), so no advisory is dropped, including ones this page has no words for. */
function fieldStatus(name: string, r: Readiness, measured: boolean): { tone: "block" | "soft" | "ok" | "none"; words: string; lines: string[] } {
  const mine = (l: string) => l.startsWith(`${name}:`) || l.startsWith(`optional — ${name}:`);
  const lines = [...r.remeasure_request.filter(mine), ...r.advisories.filter(mine)].map(l => l.replace(/^optional — /, ""));
  const has = (text: string) => lines.some(l => l.includes(text));
  if (r.blocking.includes(name)) {
    const words = has("not measured yet") ? "Not measured" : has("size-chart guess") ? "Only the chart’s guess"
      : has("disagree") ? "Readings disagree" : "Not precise enough";
    return { tone: "block", words, lines };
  }
  if (r.advisories.some(l => l.startsWith(`optional — ${name}:`))) return { tone: "soft", words: "Helpful, not measured", lines };
  if (has("the tape's limit") || has("the tape’s limit")) return { tone: "ok", words: "Good, at the tape’s limit", lines };
  if (has("size-chart prior outweighs")) return { tone: "ok", words: "Good, the chart weighs in", lines };
  return measured ? { tone: "ok", words: "Good enough", lines } : { tone: "none", words: "—", lines };
}

function fusedText(f: Fused | undefined, unit: "cm" | "deg") {
  if (!f) return null;
  const v = unit === "deg" ? f.value_deg : (f.value_mm ?? 0) / 10;
  const s = unit === "deg" ? f.sigma_deg : (f.sigma_mm ?? 0) / 10;
  if (v === undefined || s === undefined) return null;
  return `${fmt(v, 1)} ± ${fmt(s, unit === "deg" ? 1 : 2)} ${unit === "deg" ? "°" : "cm"}`;
}

const WEEKS = [0, 2, 4, 6, 7, 8, 12, 16];

function GateRoom({ data, state }: { data: GateData; state: EngineState }) {
  const [settings, setSettings] = useState<GateSettings>(GATE_DEFAULTS);
  // What is on show: the baked list and gate until the reader changes something, then the engine's.
  const [shown, setShown] = useState<{ fields: Field[]; gate: Gate; ms: number | null; live: boolean; key: string }>(
    { ...data.programs[GATE_DEFAULTS.program], ms: null, live: false, key: "" });
  const [refusal, setRefusal] = useState<(Refusal & { for: GateSettings }) | null>(null);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState<Record<string, string>>({});
  const ask = useMemo(() => engine.latest(), []);
  const wearerKey = `${settings.program}|${settings.heightCm}|${settings.ageMonths}`;

  useEffect(() => {
    // The opening settings are baked (for every garment); nothing to run until the reader changes one.
    const opening = settings.heightCm === GATE_DEFAULTS.heightCm && settings.ageMonths === GATE_DEFAULTS.ageMonths
      && !Object.keys(settings.tape).length && settings.weeksAgo === 0;
    if (opening) {
      // Back at the opening settings: a request still in flight is now stale and will not clear `busy`.
      setShown({ ...data.programs[settings.program], ms: null, live: false, key: wearerKey });
      setRefusal(null);
      setBusy(false);
      return;
    }
    let stale = false;
    const timer = setTimeout(async () => {
      setBusy(true);
      const reply = await ask("gate", { ...gateRequest(settings), fields: shown.key === wearerKey ? null : fieldsRequest(settings) });
      if (!reply || stale) return;
      setBusy(false);
      if (!reply.ok) { if (reply.code !== "engine_unavailable") setRefusal({ for: settings, code: reply.code, message: reply.message }); return; }
      setRefusal(null);
      setShown(s => ({ fields: reply.result.fields ?? s.fields, gate: reply.result, ms: reply.ms, live: true, key: wearerKey }));
    }, 380);
    return () => { stale = true; clearTimeout(timer); };
    // `shown.key` is read to decide whether the list needs redrafting; it must not re-trigger a run.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, ask, data, wearerKey]);

  const setTape = (name: string, text: string) => {
    setDraft(d => ({ ...d, [name]: text }));
    const v = Number(text);
    setSettings(s => {
      const tape = { ...s.tape };
      if (text.trim() === "" || !Number.isFinite(v) || v <= 0) delete tape[name]; else tape[name] = v;
      return { ...s, tape };
    });
  };
  const fillChart = () => {
    const tape: Record<string, number> = {};
    for (const f of shown.fields) if (f.chart !== null) tape[f.name] = f.chart;
    setDraft(Object.fromEntries(Object.entries(tape).map(([k, v]) => [k, String(v)])));
    setSettings(s => ({ ...s, tape }));
  };
  const clear = () => { setDraft({}); setSettings(s => ({ ...s, tape: {} })); };
  const pick = (program: Program) => { setDraft({}); setSettings(s => ({ ...s, program, tape: {} })); };

  const r = shown.gate.readiness;
  const must = shown.fields.filter(f => f.role === "must");
  const blocking = r.blocking.length;
  const ready = r.status === "READY";
  const stale = r.advisories.find(a => a.startsWith("STALE"));
  const others = r.advisories.filter(a => !a.startsWith("STALE") && !shown.fields.some(f => a.startsWith(`${f.name}:`) || a.startsWith(`optional — ${f.name}:`)));
  const activeRefusal = refusal?.for === settings ? refusal : null;
  const isBusy = busy && !activeRefusal && state !== "failed";
  return <div className="ms-gate" data-busy={isBusy || undefined}>
    <div className="ms-gate-controls">
      <div className="ms-field"><span>Garment</span>
        <div className="ms-seg" role="group" aria-label="Garment">
          {PROGRAMS.map(([p, name]) => <button key={p} type="button" aria-pressed={settings.program === p} onClick={() => pick(p)}>{name}</button>)}
        </div></div>
      <label className="ms-slider"><span>Child&rsquo;s height<b>{settings.heightCm} cm</b></span>
        <input type="range" min={70} max={130} step={1} value={settings.heightCm} aria-label="Child's height" aria-valuetext={`${settings.heightCm} cm`}
          onChange={e => { const v = Number(e.target.value); setSettings(s => ({ ...s, heightCm: v })); }} /></label>
      <label className="ms-slider"><span>Age<b>{fmt(settings.ageMonths / 12, 1)} years</b></span>
        <input type="range" min={12} max={96} step={6} value={settings.ageMonths} aria-label="Age" aria-valuetext={`${fmt(settings.ageMonths / 12, 1)} years`}
          onChange={e => { const v = Number(e.target.value); setSettings(s => ({ ...s, ageMonths: v })); }} /></label>
      <label className="ms-slider"><span>Measured<b>{settings.weeksAgo === 0 ? "today" : `${settings.weeksAgo} weeks ago`}</b></span>
        <input type="range" min={0} max={WEEKS.length - 1} step={1} value={WEEKS.indexOf(settings.weeksAgo)} aria-label="When the measurements were taken"
          aria-valuetext={settings.weeksAgo === 0 ? "today" : `${settings.weeksAgo} weeks ago`}
          onChange={e => { const v = WEEKS[Number(e.target.value)]; setSettings(s => ({ ...s, weeksAgo: v })); }} /></label>
      <div className="ms-actions">
        <button type="button" onClick={fillChart}>Type in the chart&rsquo;s values</button>
        <button type="button" onClick={clear} disabled={!Object.keys(settings.tape).length}>Clear the tape</button>
      </div>
      <EngineNote state={state} ms={shown.ms} live={shown.live} />
    </div>
    <div className="ms-gate-main">
      <div className="ms-verdict" data-ready={ready || undefined} role="status" aria-live="polite">
        <p className="ms-verdict-word">{ready ? "Ready to draft" : "Not ready to draft"}</p>
        <p>{ready ? `Every measurement this ${PROGRAMS.find(p => p[0] === settings.program)?.[1].toLowerCase()} needs is good enough to draft from.`
          : `${blocking} of the ${must.length} measurements it needs ${blocking === 1 ? "is" : "are"} missing or not precise enough. The pattern is still drafted from the chart, but the round says so.`}</p>
        <dl className="ms-basis">
          <div><dt>Pattern geometry</dt><dd>{shown.gate.basis.flat?.toLowerCase().replaceAll("_", " ")}</dd></div>
          <div><dt>Files</dt><dd>{shown.gate.basis.exports?.replace("PASS: ", "")}</dd></div>
          <div><dt>Measurements</dt><dd data-ready={ready || undefined}>{ready ? "ready" : "not ready"}</dd></div>
        </dl>
        {stale && <p className="ms-stale"><b>Taken too long ago.</b> {stale.replace(/^STALE: m/, "M")}</p>}
      </div>
      {activeRefusal && <p className="ms-refused" role="alert"><b>The engine refuses this wearer.</b> {activeRefusal.message}<small>{activeRefusal.code} · the list shown is the last one it accepted</small></p>}
      {/* On a narrow screen the verdict above scrolls away while readings are typed; this line stays pinned. */}
      <p className="ms-pin" data-ready={ready || undefined} aria-hidden="true">
        <b>{ready ? "Ready to draft" : "Not ready"}</b>{ready ? "every needed measurement is good enough" : `${blocking} of ${must.length} needed still missing or imprecise`}</p>
      <ol className="ms-rows" aria-label="Measurements">
        {shown.fields.map(f => {
          const measured = settings.tape[f.name] !== undefined;
          const st = fieldStatus(f.name, r, measured);
          const fused = fusedText(shown.gate.fused[f.name], f.unit);
          const prov = shown.gate.fused[f.name]?.primary_provenance;
          return <li key={f.name} data-tone={st.tone}>
            <div className="ms-row-name">
              <h3>{label(f.name)} <span data-role={f.role}>{f.role === "must" ? "needed" : "helpful"}</span></h3>
              <p>{f.how}</p>
            </div>
            <label className="ms-row-tape"><span>Tape</span>
              <input type="number" inputMode="decimal" step={0.1} min={0} value={draft[f.name] ?? ""} onChange={e => setTape(f.name, e.target.value)}
                aria-label={`${label(f.name)}, tape reading in ${f.unit === "deg" ? "degrees" : "centimetres"}`} />
              <i>{f.unit === "deg" ? "°" : "cm"}</i></label>
            <div className="ms-row-fused">{fused ? <><b>{fused}</b><small>{prov ? PROVENANCE[prov] ?? prov : ""}</small></> : <small>—</small>}</div>
            <span className="ms-chip" data-tone={st.tone}>{st.words}</span>
            {st.lines.length > 0 && <div className="ms-row-lines">{st.lines.map(l => {
              // A blocking line repeats the how-to text shown above it; keep only what the gate adds.
              const said = l.slice(l.indexOf(":") + 1).trim();
              return <p key={l}>{said.startsWith(f.how) ? said.slice(f.how.length).trim() : said}</p>;
            })}</div>}
          </li>;
        })}
      </ol>
      {others.length > 0 && <ul className="ms-others">{others.map(a => <li key={a}>{a}</li>)}</ul>}
    </div>
  </div>;
}

// ---- 2. A photo with a sheet of paper --------------------------------------------------------------------

const samePhoto = (a: PhotoSettings, b: PhotoSettings) =>
  a.a[0] === b.a[0] && a.a[1] === b.a[1] && a.b[0] === b.b[0] && a.b[1] === b.b[1] && a.clickPx === b.clickPx && a.depthMm === b.depthMm;

function PhotoRoom({ data, state }: { data: PhotoData; state: EngineState }) {
  const [settings, setSettings] = useState<PhotoSettings>(PHOTO_DEFAULTS);
  // `for` is the settings the shown answer belongs to; until the engine answers newer ones, it is dimmed.
  const [shown, setShown] = useState({ ...data.result, ms: null as number | null, live: false, for: PHOTO_DEFAULTS });
  const [refusal, setRefusal] = useState<(Refusal & { for: PhotoSettings }) | null>(null);
  const ask = useMemo(() => engine.latest(), []);
  const stage = useRef<HTMLDivElement>(null);
  const [W, H] = PHOTO_SIZE;

  useEffect(() => {
    if (samePhoto(settings, PHOTO_DEFAULTS)) {
      if (!samePhoto(shown.for, PHOTO_DEFAULTS) || shown.live) setShown({ ...data.result, ms: null, live: false, for: PHOTO_DEFAULTS });
      setRefusal(null);
      return;
    }
    if (samePhoto(settings, shown.for)) { setRefusal(null); return; }
    let stale = false;
    const timer = setTimeout(async () => {
      const reply = await ask("photo", { url: PHOTO_URL, ...photoRequest(settings) });
      if (!reply || stale) return;
      if (!reply.ok) { if (reply.code !== "engine_unavailable") setRefusal({ for: settings, code: reply.code, message: reply.message }); return; }
      setRefusal(null);
      setShown({ ...reply.result, ms: reply.ms, live: true, for: settings });
    }, 16);
    return () => { stale = true; clearTimeout(timer); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, ask]);

  // Dragging an end: pointer position to image pixels (the photo is drawn at its own aspect).
  const toPx = (e: { clientX: number; clientY: number }): [number, number] => {
    const box = stage.current!.getBoundingClientRect();
    const x = Math.round(((e.clientX - box.left) / box.width) * W), y = Math.round(((e.clientY - box.top) / box.height) * H);
    return [Math.min(W - 1, Math.max(0, x)), Math.min(H - 1, Math.max(0, y))];
  };
  const drag = (end: "a" | "b") => (e: React.PointerEvent<HTMLButtonElement>) => {
    e.preventDefault();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => setSettings(s => ({ ...s, [end]: toPx(ev) }));
    const up = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", up); el.removeEventListener("pointercancel", up); };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };
  const nudge = (end: "a" | "b") => (e: React.KeyboardEvent) => {
    const step = e.shiftKey ? 10 : 1;
    const d = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
    if (!d) return;
    e.preventDefault();
    setSettings(s => ({ ...s, [end]: [Math.min(W - 1, Math.max(0, s[end][0] + d[0])), Math.min(H - 1, Math.max(0, s[end][1] + d[1]))] }));
  };

  const rec = shown.record, scale = shown.scale;
  const activeRefusal = refusal && samePhoto(refusal.for, settings) ? refusal : null;
  const pending = !samePhoto(shown.for, settings) && !activeRefusal && state !== "failed";
  const [a, b] = [settings.a, settings.b];
  const mid = [(a[0] + b[0]) / 2, (a[1] + b[1]) / 2];
  const terms = [["Placing the two points", rec.sigma_terms_mm.click], ["Fitting the sheet’s edges", rec.sigma_terms_mm.homography],
    ["Height above the sheet", rec.sigma_terms_mm.depth_offset]] as const;
  const worst = Math.max(...terms.map(t => t[1]), 0.5);
  return <div className="ms-photo">
    <figure className="ms-photo-stage">
      <div className="ms-photo-frame" ref={stage}>
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img src={PHOTO_URL} width={W} height={H} alt="A synthetic photograph: a cut navy sleeve with two chalk crosses lies on a dark table beside a plain sheet of A4 paper." />
        <svg viewBox={`0 0 ${W} ${H}`} preserveAspectRatio="none" aria-hidden="true">
          <polygon className="ms-sheet" points={scale.corners_px.map(p => p.join(",")).join(" ")} />
          {scale.corners_px.map((p, i) => <circle key={i} className="ms-corner" cx={p[0]} cy={p[1]} r={7} />)}
          <line className="ms-measure" x1={a[0]} y1={a[1]} x2={b[0]} y2={b[1]} />
        </svg>
        <span className="ms-sheet-tag" style={{ left: `${(scale.corners_px[0][0] / W) * 100}%`, top: `${(scale.corners_px[0][1] / H) * 100}%` }}>A4 · found by its edges</span>
        {/* Beside the line, on whichever side has room. */}
        <span className="ms-length-tag" data-side={mid[0] > W * 0.6 ? "left" : undefined} data-busy={pending || undefined}
          style={{ left: `${(mid[0] / W) * 100}%`, top: `${(mid[1] / H) * 100}%` }}>{fmt(rec.value_mm, 1)} ± {fmt(rec.sigma_mm, 1)} mm</span>
        {(["a", "b"] as const).map((end, i) => <button key={end} type="button" className="ms-handle"
          style={{ left: `${(settings[end][0] / W) * 100}%`, top: `${(settings[end][1] / H) * 100}%` }}
          aria-label={`${i ? "Second" : "First"} end of the measurement, at ${settings[end][0]}, ${settings[end][1]} pixels. Drag, or use the arrow keys.`}
          onPointerDown={drag(end)} onKeyDown={nudge(end)} />)}
      </div>
      <figcaption>Drag either end. The photograph is synthetic; so is the sleeve.</figcaption>
    </figure>
    <div className="ms-photo-panel" data-busy={pending || undefined}>
      <p className="ms-big">{fmt(rec.value_mm, 1)} <small>mm</small></p>
      <p className="ms-big-sub">± {fmt(rec.sigma_mm, 1)} mm, one standard deviation · {rec.provenance === "PHOTO_ESTIMATED" ? "a photo estimate" : rec.provenance}</p>
      <p className="ms-photo-scale">The sheet sets the scale: <b>{fmt(scale.mm_per_px, 3)} mm a pixel</b>, from {scale.edge_points} points along its
        edges, which fit straight lines to within {fmt(scale.edge_fit_rms_px, 3)} px.{scale.tilt_deg_estimate !== null ? ` The sheet sits about ${fmt(scale.tilt_deg_estimate, 1)}° off square to the camera.` : ""}</p>
      <ul className="ms-terms" aria-label="Where the uncertainty comes from">
        {terms.map(([name, v]) => <li key={name}><span>{name}</span><i style={{ width: `${(v / worst) * 100}%` }} /><b>{fmt(v, 2)} mm</b></li>)}
      </ul>
      <label className="ms-slider"><span>How precisely you place a point<b>{fmt(settings.clickPx, 1)} px</b></span>
        <input type="range" min={0.5} max={5} step={0.5} value={settings.clickPx} aria-label="How precisely you place a point" aria-valuetext={`${settings.clickPx} pixels`}
          onChange={e => { const v = Number(e.target.value); setSettings(s => ({ ...s, clickPx: v })); }} /></label>
      <label className="ms-slider"><span>How far the piece sits above the paper&rsquo;s plane<b>{settings.depthMm} mm</b></span>
        <input type="range" min={0} max={60} step={5} value={settings.depthMm} aria-label="How far the piece sits above the paper's plane" aria-valuetext={`${settings.depthMm} millimetres`}
          onChange={e => { const v = Number(e.target.value); setSettings(s => ({ ...s, depthMm: v })); }} /></label>
      {activeRefusal && <p className="ms-refused" role="alert"><b>The engine refuses this measurement.</b> {activeRefusal.message}<small>{activeRefusal.code}</small></p>}
      <EngineNote state={state} ms={shown.ms} live={shown.live} />
      <p className="ms-fine">A photo measures a straight length on the sheet&rsquo;s plane. Two points cannot measure a girth, and the
        result joins the tape readings as a photo estimate with its own uncertainty, never as a tape measurement.</p>
    </div>
  </div>;
}

// ---- 3. Three phones around a child ----------------------------------------------------------------------

// The diagram is drawn in centimetres (whole-number font sizes; sub-pixel SVG text renders poorly), seen from
// above with the child facing the bottom of the drawing.
const U = 100;
const VIEW = 275; // half the diagram's width, cm
const sx = (x: number) => x * U, sy = (y: number) => -y * U;

/** 2-sigma ellipse of the top-down (x, y) block of a 3x3 covariance, in metres. */
function ellipse(rows: number[][]) {
  const a = rows[0][0], b = rows[0][1], c = rows[1][1];
  const t = (a + c) / 2, d = Math.sqrt(Math.max(0, ((a - c) / 2) ** 2 + b * b));
  const l1 = t + d, l2 = Math.max(0, t - d);
  const angle = Math.atan2(l1 - a, b || 1e-30);
  return { rx: 2 * Math.sqrt(l1), ry: 2 * Math.sqrt(l2), angleDeg: (b === 0 && a >= c ? 0 : (angle * 180) / Math.PI), sx: Math.sqrt(a), sy: Math.sqrt(c) };
}

const sameRig = (a: RigSettings, b: RigSettings) =>
  a.moveMm === b.moveMm && a.clickPx === b.clickPx && a.angles[0] === b.angles[0] && a.angles[1] === b.angles[1] && a.angles[2] === b.angles[2];

function RigRoom({ data, state }: { data: RigData; state: EngineState }) {
  const [settings, setSettings] = useState<RigSettings>(RIG_DEFAULTS);
  const [shown, setShown] = useState({ report: data.report, ms: null as number | null, live: false, for: RIG_DEFAULTS });
  const [refusal, setRefusal] = useState<(Refusal & { for: RigSettings }) | null>(null);
  const ask = useMemo(() => engine.latest(), []);
  const svg = useRef<SVGSVGElement>(null);

  useEffect(() => {
    if (sameRig(settings, RIG_DEFAULTS)) {
      if (!sameRig(shown.for, RIG_DEFAULTS) || shown.live) setShown({ report: data.report, ms: null, live: false, for: RIG_DEFAULTS });
      setRefusal(null);
      return;
    }
    if (sameRig(settings, shown.for)) { setRefusal(null); return; }
    let stale = false;
    const timer = setTimeout(async () => {
      const reply = await ask("triangulate", rigRequest(settings));
      if (!reply || stale) return;
      if (!reply.ok) { if (reply.code !== "engine_unavailable") setRefusal({ for: settings, code: reply.code, message: reply.message }); return; }
      setRefusal(null);
      setShown({ report: reply.result, ms: reply.ms, live: true, for: settings });
    }, 16);
    return () => { stale = true; clearTimeout(timer); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, ask]);

  const setAngle = (i: number, deg: number) => setSettings(s => {
    const angles = [...s.angles] as RigSettings["angles"];
    angles[i] = Math.round(Math.max(-170, Math.min(170, deg)));
    return { ...s, angles };
  });
  const drag = (i: number) => (e: React.PointerEvent<SVGGElement>) => {
    e.preventDefault();
    const el = e.currentTarget;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const m = svg.current?.getScreenCTM();
      if (!m) return;
      const p = new DOMPoint(ev.clientX, ev.clientY).matrixTransform(m.inverse());
      // Drawing (x, -y) back to the world, then the angle round the child (0 = in front, + to its left).
      setAngle(i, (Math.atan2(p.x, p.y) * 180) / Math.PI);
    };
    const up = () => { el.removeEventListener("pointermove", move); el.removeEventListener("pointerup", up); el.removeEventListener("pointercancel", up); };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  };

  const rep = shown.report;
  const cov = rep.conditional_click_uncertainty?.covariance_m2?.rows;
  const e = rep.status === "ACCEPTED" && cov ? ellipse(cov) : null;
  // The inset magnifies the uncertainty as much as fits: 40 times, or less for a large one.
  const MAG = e ? [40, 20, 10, 5].find(m => e.rx * m * U <= 60) ?? 5 : 40;
  const flag = rep.flags[0];
  const verdict = rep.status === "ACCEPTED" ? "Found" : rep.status === "UNOBSERVABLE" ? "Cannot tell" : "Refused";
  // The plain reason first, then the engine's own words.
  const worst = rep.reprojection.reduce<{ i: number; err: number } | null>((w, v, i) =>
    v.error_px !== null && v.error_px > 3 && (!w || v.error_px > w.err) ? { i, err: v.error_px } : w, null);
  const plain = rep.status === "ACCEPTED" ? null
    : worst ? (worst.i === 2
      ? `Photo C sees the landmark ${fmt(worst.err, 0)} px away from where A and B put it; the limit is 3 px. The child moved, or a camera is wrong.`
      : `Photo ${PHONES[worst.i]} is ${fmt(worst.err, 0)} px off the point found from it; the limit is 3 px.`)
    : rep.status === "UNOBSERVABLE" ? "The lines of sight from A and B are too nearly parallel to cross at a definite point. Move the phones apart."
    : null;
  const activeRefusal = refusal && sameRig(refusal.for, settings) ? refusal : null;
  const pending = !sameRig(shown.for, settings) && !activeRefusal && state !== "failed";
  return <div className="ms-rig" data-status={rep.status} data-busy={pending || undefined}>
    <figure className="ms-rig-stage">
      <svg ref={svg} viewBox={`${-VIEW} ${-VIEW} ${2 * VIEW} ${2 * VIEW}`} role="img"
        aria-label={`Seen from above: the child in the middle, three phones on a 2 m circle at ${settings.angles.map((a, i) => `${PHONES[i]} ${a}°`).join(", ")}. ${verdict}.`}>
        <circle className="ms-floor" r={RIG.radiusM * U} />
        <text className="ms-floor-tag" x={0} y={-(RIG.radiusM + 0.5) * U} textAnchor="middle">BEHIND THE CHILD</text>
        {settings.angles.map((angle, i) => {
          const { center } = cameraOf(angle);
          const at = landmarkAt(settings, RIG.timesUs[i]);
          const err = rep.reprojection[i]?.error_px;
          return <line key={`ray${i}`} className="ms-ray" data-check={i === 2 || undefined} data-bad={err !== null && err !== undefined && err > 3 || undefined}
            x1={sx(center[0])} y1={sy(center[1])} x2={sx(at[0])} y2={sy(at[1])} />;
        })}
        <g className="ms-child" aria-hidden="true">
          <ellipse rx={20} ry={12} />
          <circle cy={2} r={8.5} />
          <path d="M -6 10 L 0 20 L 6 10" />
        </g>
        {settings.angles.map((angle, i) => {
          const { center } = cameraOf(angle);
          const px = sx(center[0]), py = sy(center[1]);
          // Seen from above a phone is a thin bar across its line of sight; its label sits further out.
          const facing = (Math.atan2(-py, -px) * 180) / Math.PI - 90;
          return <g key={`phone${i}`} className="ms-phone" data-check={i === 2 || undefined} transform={`translate(${px} ${py})`}
            onPointerDown={drag(i)} aria-hidden="true">
            <circle className="ms-phone-hit" r={36} />
            <g transform={`rotate(${facing})`}><rect x={-17} y={-5} width={34} height={10} rx={3} /><circle className="ms-lens" cy={5} r={3} /></g>
            <text x={px * 0.14} y={py * 0.14 + 6} textAnchor="middle">{PHONES[i]}</text>
          </g>;
        })}
        {/* The found point's click uncertainty (2 standard deviations), drawn 40 times larger. */}
        <g className="ms-inset" transform={`translate(${VIEW - 78} ${-VIEW + 78})`}>
          <circle r={66} />
          <line x1={-60} x2={60} className="ms-inset-axis" /><line y1={-60} y2={60} className="ms-inset-axis" />
          {e ? <ellipse rx={Math.max(1.5, Math.min(62, e.rx * MAG * U))} ry={Math.max(1.5, Math.min(62, e.ry * MAG * U))} transform={`rotate(${-e.angleDeg})`} />
            : <path className="ms-inset-none" d="M -20 -20 L 20 20 M 20 -20 L -20 20" />}
          <line className="ms-inset-bar" x1={-20} x2={-20 + 0.01 * MAG * U} y1={50} y2={50} />
          <text className="ms-inset-tag" x={-20} y={44}>10 mm</text>
          <text className="ms-inset-tag" y={-44} textAnchor="middle">×{MAG}</text>
        </g>
      </svg>
      <figcaption>Seen from above, the child facing the bottom. Drag a phone round the circle. A and B are used to find the point; C is kept
        back to check it.</figcaption>
    </figure>
    <div className="ms-rig-panel">
      <div className="ms-verdict" data-ready={rep.status === "ACCEPTED" || undefined} role="status" aria-live="polite">
        <p className="ms-verdict-word">{verdict}</p>
        {rep.status === "ACCEPTED" && e ? <p>The landmark is where A and B agree, within ±{fmt(e.sx * 1000, 1)} mm side to side and
          ±{fmt(e.sy * 1000, 1)} mm towards the front, from clicking alone. Photo C, which the fit never saw, lands within 3 pixels.</p>
          : <>{plain && <p>{plain}</p>}
            <p>{flag ? <>In the engine&rsquo;s words: <q>{flag}</q>.</> : "No point is published."} It publishes no point rather than a plausible-looking one.</p></>}
      </div>
      <ul className="ms-reproj" aria-label="How far each photo is from the found point, in pixels">
        {rep.reprojection.map((v, i) => {
          const err = v.error_px;
          return <li key={i} data-bad={err !== null && err > 3 || undefined}>
            <span>{PHONES[i]} {v.partition === "fit" ? "(used)" : "(check)"}</span>
            <i><em style={{ width: `${Math.min(100, ((err ?? 0) / 12) * 100)}%` }} /><s aria-hidden="true" /></i>
            <b>{err === null ? "—" : `${fmt(err, err < 10 ? 1 : 0)} px`}</b>
          </li>;
        })}
      </ul>
      <p className="ms-fine ms-reproj-key">The line at 3 px is the engine&rsquo;s limit for every photo, used or not.</p>
      <label className="ms-slider"><span>The child drifts sideways during the second the photos take<b>{settings.moveMm} mm</b></span>
        <input type="range" min={0} max={60} step={2} value={settings.moveMm} aria-label="How far the child drifts during the photos" aria-valuetext={`${settings.moveMm} millimetres`}
          onChange={ev => { const v = Number(ev.target.value); setSettings(s => ({ ...s, moveMm: v })); }} /></label>
      <label className="ms-slider"><span>How precisely the landmark is clicked in A and B<b>{fmt(settings.clickPx, 1)} px</b></span>
        <input type="range" min={0.5} max={5} step={0.5} value={settings.clickPx} aria-label="Click precision in photos A and B" aria-valuetext={`${settings.clickPx} pixels`}
          onChange={ev => { const v = Number(ev.target.value); setSettings(s => ({ ...s, clickPx: v })); }} /></label>
      <details className="ms-angles"><summary>Place the phones with sliders</summary>
        {settings.angles.map((a, i) => <label key={i} className="ms-slider"><span>Phone {PHONES[i]}<b>{a}°</b></span>
          <input type="range" min={-170} max={170} step={1} value={a} aria-label={`Phone ${PHONES[i]} position around the child`} aria-valuetext={`${a} degrees`}
            onChange={ev => setAngle(i, Number(ev.target.value))} /></label>)}
      </details>
      {activeRefusal && <p className="ms-refused" role="alert"><b>The engine refuses this input.</b> {activeRefusal.message}<small>{activeRefusal.code}</small></p>}
      <EngineNote state={state} ms={shown.ms} live={shown.live} />
    </div>
  </div>;
}

// ---- The page ---------------------------------------------------------------------------------------------

const CHAPTERS: [string, string][] = [
  ["ms-gate", "What to measure, and when it is enough"],
  ["ms-photo", "Measure from a photo"],
  ["ms-rig", "A child who will not stand still"],
  ["ms-claims", "What is, and is not, claimed"],
];

export default function MeasuringRoom() {
  const gate = useJson<GateData>("gate");
  const photo = useJson<PhotoData>("photo");
  const rig = useJson<RigData>("rig");
  const state = useEngineState();
  return <>
    <SiteHeader />
    <main id="main" className="ms-page">
      <Crumbs trail={[["Exhibition", "/"], ["Measuring"]]} />
      <div className="wrap">
        <header className="ms-heading">
          <p className="ms-kicker">Measuring · runs in your browser</p>
          <h1>Measure the child, <em>not the chart.</em></h1>
          <p className="ms-lead">A pattern is only as good as the numbers it is drafted from, and the usual wearer here is a small child who
            grows a centimetre in six weeks and will not stand still. FrankenTextiles says which measurements a garment needs and how to take
            each one. It lets a size chart fill the gaps without passing for a measurement, reads lengths off a phone photo with a sheet of
            paper for scale, finds a point on the child from several photos and notices when the child moved between them, and refuses to
            call the numbers good enough until they are.
            Everything on this page is the project&rsquo;s own engine at work, in this tab.</p>
          <nav className="ms-index" aria-label="Chapters">
            <ol>{CHAPTERS.map(([id, text], i) => <li key={id}><a href={`#${id}`}><b>{String(i + 1).padStart(2, "0")}</b>{text}</a></li>)}</ol>
          </nav>
        </header>

        <section className="ms-chapter" aria-labelledby="ms-gate">
          <div className="ms-chapter-head"><span>01</span><h2 id="ms-gate">Which measurements, and when they are good enough</h2>
            <p>Pick a garment and a child. The engine lists what to measure and how, and uses a size chart for anything not yet measured.
              Type a reading in and watch the gate: a pattern is only &ldquo;ready&rdquo; when every needed measurement is precise enough, and
              a chart&rsquo;s guess never counts, however close it is. Measurements over six weeks old are flagged for taking again.</p></div>
          <Loaded data={gate} show={d => <GateRoom data={d} state={state} />} />
        </section>

        <section className="ms-chapter" aria-labelledby="ms-photo">
          <div className="ms-chapter-head"><span>02</span><h2 id="ms-photo">A phone photo, with a sheet of paper for scale</h2>
            <p>Lay an ordinary sheet of A4 beside the piece and take a photo. The engine finds the sheet by its edges, works out how many
              millimetres each pixel covers, and measures between two points. It also says how far to trust the answer, and why.</p></div>
          <Loaded data={photo} show={d => <PhotoRoom data={d} state={state} />} />
        </section>

        <section className="ms-chapter" aria-labelledby="ms-rig">
          <div className="ms-chapter-head"><span>03</span><h2 id="ms-rig">Finding a point on a child who will not stand still</h2>
            <p>Some measurements need a point in space: a shoulder tip, the back of the neck. Two photos from different places pin it down,
              where the lines of sight cross. A third photo checks the answer. Move the phones too close together and the lines barely
              cross; let the child drift between photos and the check fails. Either way, the engine refuses.</p></div>
          <Loaded data={rig} show={d => <RigRoom data={d} state={state} />} />
        </section>

        <section className="ms-chapter ms-claims" aria-labelledby="ms-claims">
          <div className="ms-chapter-head"><span>04</span><h2 id="ms-claims">What this does, and what it does not claim</h2></div>
          <div className="ms-claims-grid">
            <div><h3>Synthetic, start to finish</h3><p>The child, the photo and the phones on this page are made up. No real person was measured
              or photographed, and nothing you type or drag leaves this tab.</p></div>
            <div><h3>Precision, not accuracy</h3><p>Each &plusmn; is how much the answer moves with the stated sources of error: the tape, the
              clicks, the sheet&rsquo;s edges, the height above the paper. A misprinted sheet or a wrong camera can still be wrong with a
              small &plusmn;.</p></div>
            <div><h3>A gate, not a fit</h3><p>&ldquo;Ready to draft&rdquo; means the numbers are precise enough to draft from. Whether the
              garment fits is settled by sewing it and trying it on.</p></div>
            <div><h3>The chart stays a guess</h3><p>Values from the size chart are labelled as the chart&rsquo;s, with the spread of children
              that height, and never count as a measurement, however close they come.</p></div>
          </div>
          <div className="ms-links">
            <a href={workbench("photo")}>Open the photo workbench: your own photos, sheets and cameras →</a>
            <a href={workbench("index")}>Draft a pattern from your own tape measurements →</a>
            <a href="/how-it-works/#body">How the body is fitted to the measurements →</a>
            <a href={`${repo}/tree/main/crates/ftx-measure`}>Read the measurement code (source) →</a>
          </div>
        </section>
      </div>
    </main>
    <SiteFooter />
  </>;
}
