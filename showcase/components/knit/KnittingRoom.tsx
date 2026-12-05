"use client";

import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import { repo, workbench } from "../site/links";
import KnitFabric, { CAM_COLOURS, drawFabric, fabricBox, innerWidth } from "./KnitFabric";
import NeedleBed from "./NeedleBed";
import OutlineStudio from "./OutlineStudio";
import DyeYarn, { MotifSwatch } from "./DyeYarn";
import { compactPiece, countKinds, dyeView, motifPixels, MOTIFS, parseKnitout, seamKind, seamViews, type DyeView, type KnitPiece, type Motif, type SeamView } from "./knitData";
import { DEFAULT_PANEL, DEFAULT_PULLOVER, DYE_DEFAULTS, PREVIEW_GAUGE, dyeRequest, pulloverRequest, type DyeSettings, type PulloverSettings } from "./requests";
import { latest, onEngineState, readArchive, engineFailure, engineState, type EngineState } from "./engine";
import ShapeStudio, { BoleroKnitted, studio, type ShapeBake, type StudioProgram, type StudioShape } from "./ShapeStudio";
import { KnitChildDrape3D, KnitPiece3D, type ChildKnitDrapeManifest, type KnitSurfaceData } from "./KnitSurface3D";
import DrawnSeamWorkbench from "./DrawnSeamWorkbench";
import { SET_IN, knitSetIn, type PieceFit } from "./shapes";
import "./knit.css";

type Refusal = { code: string; message: string };
interface Engine { stamp: string }
/** The page's front panel: the shape studio's opening shape, knitted in advance (chapter 01's first view), and the
 *  refusals chapter 04 quotes. */
interface PanelData { engine: Engine; name: string; piece: KnitPiece; kinds: Record<string, number>; stitches: number; refusals: Record<string, Refusal> }
interface ProgramData { knitout: string; vm: { op_count: number; total_transfers: number; max_loops_on_hook: number; max_abs_rack_quarter_pitches: number; checks_passed: string[]; estimated_courses: number } }
/** One machine's swatch files, or (any machine but the Kniterate, which the bake requires) the engine's refusal. */
interface SwatchMachine { refusal?: Refusal; knitout: string; kc: string | null; kcodeCheck: { passes: number; needleOps: number } | null; ayabPng: string | null; ayabChecklist: { operator_steps: { detail: string }[] } | null; chartSvg: string | null; instructions: string; checks: string[]; limitations: string[]; handoff: { operator_handoff_steps: string[] } | null; piece?: KnitPiece }
interface SwatchData { machines: Record<string, SwatchMachine> }
/** The set-in pullover as baked (and as the page re-knits it): pieces, fidelity, seams measured on the knitting. */
interface SetInBake {
  pieces: Record<"front" | "back" | "sleeve", KnitPiece>; fits: Record<"front" | "back" | "sleeve", PieceFit>; seams: SeamView[];
  armholeMm: number; capHalfMm: number; sleeve: { widthMm: number; capHeightMm: number; narrowed: boolean };
}
interface PulloverData { request: PulloverSettings; pieces: Record<string, KnitPiece>; seams: SeamView[]; residuals: Record<string, number>; seamCount: number; setIn: SetInBake }
interface DyeData { request: DyeSettings; results: Record<string, DyeView | { refusal: Refusal; target: [number, number, number][] }> }

const fmt = (n: number, d = 0) => n.toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d });
const secs = (ms: number) => `${(ms / 1000).toFixed(ms < 1000 ? 2 : 1)} s`;

/** A chapter's precomputed results; `"failed"` when they could not be fetched. */
function useJson<T>(name: string): T | null | "failed" {
  const [data, setData] = useState<T | null | "failed">(null);
  useEffect(() => {
    const ctl = new AbortController();
    fetch(`/exhibits/knit/${name}.json`, { signal: ctl.signal })
      .then(r => { if (!r.ok) throw new Error(String(r.status)); return r.json(); })
      .then(setData)
      .catch(() => { if (!ctl.signal.aborted) setData("failed"); });
    return () => ctl.abort();
  }, [name]);
  return data;
}

/** Renders `show` once every input has loaded; a placeholder until then, and a plain notice if one failed. */
function Loaded<T extends unknown[]>({ data, show }: { data: { [K in keyof T]: T[K] | null | "failed" }; show: (...d: T) => React.ReactNode }) {
  if (data.some(d => d === "failed")) return <p className="kn-placeholder" data-failed>This part of the page could not be
    loaded. Reloading the page usually fixes it.</p>;
  if (data.some(d => d === null)) return <div className="kn-placeholder" aria-busy="true" />;
  return <>{show(...(data as T))}</>;
}

function useInView<T extends Element>(threshold = 0): [React.RefObject<T | null>, boolean] {
  const ref = useRef<T>(null);
  const [seen, setSeen] = useState(false);
  useEffect(() => {
    const el = ref.current;
    if (!el || seen) return;
    const io = new IntersectionObserver(([e]) => { if (e.isIntersecting) { setSeen(true); io.disconnect(); } }, { rootMargin: "0px 0px -20% 0px", threshold });
    io.observe(el);
    return () => io.disconnect();
  }, [seen]);
  return [ref, seen];
}

function useEngineState() {
  const [s, setS] = useState<EngineState>(engineState);
  useEffect(() => onEngineState(setS), []);
  return s;
}

function EngineNote({ state, ms, live }: { state: EngineState; ms: number | null; live: boolean }) {
  if (state === "loading") return <p className="kn-engine" data-state="loading">Loading the engine into this tab (about 8 MB, once)…</p>;
  if (state === "failed") return <p className="kn-engine" data-state="failed">The engine could not start in this browser ({engineFailure()}). The results shown were made by the same engine in advance.</p>;
  if (live && ms !== null) return <p className="kn-engine" data-state="ready">Computed in this tab in {secs(ms)} by the project&rsquo;s engine.</p>;
  return <p className="kn-engine" data-state="baked">Made in advance by the same engine. Change anything to run it in this tab.</p>;
}

// ---- 1. The yarn's path ----------------------------------------------------------------------------------

/** Chapter 01 knits whatever the studio (chapter 02) has on show: a new shape remounts it (keyed by the page), and
 *  it plays from the first stitch when it comes into view, or at once when the reader asks to watch (`replay`). */
function YarnPath({ piece, name, replay }: { piece: KnitPiece; name: string; replay: number }) {
  const total = piece.kind.length;
  // The finished panel shows until most of the stage is in view; then the yarn knits it from the first stitch.
  const [ref, seen] = useInView<HTMLDivElement>(0.55);
  const [upto, setUpto] = useState(total);
  const [playing, setPlaying] = useState(false);
  useEffect(() => {
    if (!seen) return;
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    setUpto(0);
    setPlaying(true);
  }, [seen]);
  useEffect(() => {
    if (!replay) return;
    setUpto(0);
    setPlaying(!window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  }, [replay]);
  useEffect(() => {
    if (!playing) return;
    let raf = 0, last = performance.now();
    const tick = (now: number) => {
      const add = Math.max(1, Math.round(((now - last) / 1000) * 420));
      last = now;
      setUpto(u => Math.min(total, u + add));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing, total]);
  useEffect(() => { if (playing && upto >= total) setPlaying(false); }, [playing, upto, total]);
  const at = Math.max(0, upto - 1);
  const pass = piece.passStart.findLastIndex(s => s <= at);
  const metres = piece.runMetres.reduce((a, b) => a + b, 0);
  const k = useMemo(() => countKinds(piece), [piece]);
  const twoYarns = piece.runMetres.length > 1;
  return <div className="kn-hero" ref={ref} data-shape={name} data-stitches={total}>
    <figure className="kn-hero-stage">
      <KnitFabric piece={piece} upto={upto} thread={upto < total} maxHeight={620}
        label={`${name}, drawn from the engine's stitch graph: ${fmt(total)} stitches, ${upto < total ? `${fmt(upto)} formed so far` : "complete"}`} />
      <figcaption className="kn-hero-cap">
        <span><b className="kn-hero-name">{name}</b> · stitch <b>{fmt(upto)}</b> of {fmt(total)} · course {piece.course[at] ?? 0} · pass {pass + 1} of {piece.passStart.length}
          {piece.run[at] === 1 ? " · second yarn" : ""}</span>
        <span className="kn-hero-buttons">
          <button type="button" onClick={() => { if (upto >= total) setUpto(0); setPlaying(p => !p); }}>{playing ? "Pause" : upto >= total ? "Knit it again" : "Continue"}</button>
          <button type="button" disabled={upto >= total} onClick={() => { setPlaying(false); setUpto(total); }}>Show all</button>
        </span>
        <input type="range" min={0} max={total} value={upto} aria-label="Stitches formed" aria-valuetext={`${fmt(upto)} of ${fmt(total)} stitches`}
          onChange={e => { setPlaying(false); setUpto(Number(e.target.value)); }} />
      </figcaption>
    </figure>
    <aside className="kn-hero-facts">
      <dl>
        <div><dt>Stitches</dt><dd>{fmt(total)}</dd></div>
        <div><dt>Yarn</dt><dd>{fmt(metres, 1)} m in {piece.runMetres.length} lengths</dd></div>
        <div><dt>Increases · decreases</dt><dd>{k.increase + k.split} · {k.decrease}</dd></div>
        <div><dt>Short-row turns</dt><dd>{piece.turns.length}</dd></div>
        <div><dt>Rib stitches (back bed)</dt><dd>{fmt(k.purl)}</dd></div>
      </dl>
      <p>Each mark is one stitch of the engine&rsquo;s stitch graph, drawn where it sits and by what it is: a knit
        stitch is a <i>V</i>, a rib stitch worked on the back bed a bump, a cast-on or bound-off loop a ring.
        The red line is the yarn: it runs one course at a time, turning at the edge.{twoYarns ? <> Where the
        knitting divides (a neckline, the top of a heart), one side gets a second yarn, so the opening between them
        stays open.</> : null} Change the shape in the studio below and the yarn knits that one here.</p>
    </aside>
  </div>;
}

// ---- 2. Shape studio (ShapeStudio.tsx) and the point-by-point editor (OutlineStudio.tsx) --------------------
// The measured-panel shaper (draft_shaped_panel: fixed armhole inset, rectangular neck) was retired from the page
// on 2026-12-01: garment measurements now drive the studio's outline (shapes.ts BODICE_MEASURES).

// ---- 3. The program on the machine -----------------------------------------------------------------------

const CHECKS: Record<string, [string, string]> = {
  "1_carrier_lifecycle_and_hooks": ["Yarn in and out", "Every yarn carrier is brought in before it knits and taken out at the end."],
  "2_needle_bed_bounds_and_slider_ban": ["Needles exist", "Every needle the program uses is on this machine's beds, and no transfer slider is used on a machine without them."],
  "3_hook_stack_and_tuck_caps": ["Hooks not overloaded", "No needle ever holds more loops, or more stacked tucks, than the machine allows."],
  "4_racking_and_transfer_alignment": ["Transfers line up", "Every loop moved between beds meets a needle on the other bed at the racking of the moment."],
  "5_roller_balance_and_float_bounds": ["Even take-down, short floats", "Short rows never pull the fabric unevenly past a limit, and no strand of yarn floats too far."],
  "6_wearer_age_and_child_safety": ["Child safety", "The wearer's age is stated; children's knitwear may not have hood or neck drawstrings (EN 14682)."],
  "7_material_cam_and_swatch_caps": ["Yarn and settings", "Stitch-size settings and yarn suit the machine; a calibration swatch stays within its caps."],
};

function MachineRoom({ program, name, swatches }: { program: ProgramData; name: string; swatches: SwatchData }) {
  const [which, setWhich] = useState<"panel" | "swatch">("panel");
  const ops = useMemo(() => parseKnitout(which === "panel" ? program.knitout : swatches.machines["kniterate-7e"].knitout), [which, program, swatches]);
  const vm = program.vm;
  const rack = vm.max_abs_rack_quarter_pitches / 4;
  return <div className="kn-machine" data-shape={name}>
    <div className="kn-seg kn-programs" role="group" aria-label="Program">
      <button type="button" aria-pressed={which === "panel"} onClick={() => setWhich("panel")}>{name} (from the studio)</button>
      <button type="button" aria-pressed={which === "swatch"} onClick={() => setWhich("swatch")}>Calibration swatch (Kniterate)</button>
    </div>
    <NeedleBed key={`${which}:${program.knitout.length}:${name}`} ops={ops} title={which === "panel" ? `${name}: program` : "Calibration swatch program"} />
    <div className="kn-checks">
      <h3>Checked before any machine sees it</h3>
      {which === "panel" ? <p>The engine compiled this program from the stitch graph of the shape on show in the studio
        ({name}) and ran it on its own model of a two-bed machine: {fmt(ops.length)} instructions, {fmt(vm.total_transfers)} loop transfers, at most
        {" "}{vm.max_loops_on_hook} loops on one hook, the back bed racked by up to {rack.toLocaleString("en-GB", { maximumFractionDigits: 2 })} {rack === 1 ? "needle" : "needles"}.
        It passed all {vm.checks_passed.length} checks. A program that fails one is refused, not quietly repaired. (Until a washed swatch
        exists, the engine writes a garment&rsquo;s program for checking and for hand-knitting only; see <a href="#kn-swatch">04</a>.)</p>
        : <p>The swatch program passed the same seven checks, within the swatch&rsquo;s caps, and its KCode for the
        Kniterate was read back against it: {swatches.machines["kniterate-7e"].kcodeCheck?.passes} carriage passes,
        {" "}{fmt(swatches.machines["kniterate-7e"].kcodeCheck?.needleOps ?? 0)} needle operations.</p>}
      <ol>{(which === "panel" ? vm.checks_passed : swatches.machines["kniterate-7e"].checks).map(c =>
        <li key={c}><b>{CHECKS[c]?.[0] ?? c}</b>{CHECKS[c]?.[1] ?? ""}</li>)}</ol>
    </div>
  </div>;
}

// ---- 4. The swatch, for every machine --------------------------------------------------------------------

const MACHINES: [string, string, string][] = [
  ["kniterate-7e", "Kniterate 7E", "A Knitout program, and KCode for the Kniterate's own software. The engine reads its KCode back and checks it does the same as the program."],
  ["generic-vbed-12e", "Any V-bed (Knitout)", "Knitout v2, the open text format for two-bed machines, for any machine whose software reads it."],
  ["brother-kh930-ayab", "Brother KH-930 + AYAB", "A one-bit image for AYAB to select needles, and a pass-by-pass sheet for the person working the carriage."],
  ["hand-knit", "By hand", "A printable chart and written instructions, from the same stitch graph."],
  ["shima-seiki-12e-handoff", "Shima Seiki (handoff)", "The checked Knitout and a list of what the machine's own software must still set. Not a finished machine file."],
];

function Machines({ swatches, refusals }: { swatches: SwatchData; refusals: Record<string, Refusal> }) {
  const [id, setId] = useState(MACHINES[0][0]);
  const m = swatches.machines[id];
  const chart = useMemo(() => m?.chartSvg ? `data:image/svg+xml;charset=utf-8,${encodeURIComponent(m.chartSvg)}` : null, [m]);
  const piece = swatches.machines["kniterate-7e"]?.piece;
  if (!m) return null;
  const excerpt = (t: string, n: number) => t.split("\n").slice(0, n).join("\n");
  // Arrow keys, Home and End move between the tabs (WAI-ARIA tabs pattern, automatic activation).
  const onTabKey = (e: React.KeyboardEvent<HTMLDivElement>) => {
    const at = MACHINES.findIndex(x => x[0] === id);
    const to = e.key === "ArrowRight" || e.key === "ArrowDown" ? (at + 1) % MACHINES.length
      : e.key === "ArrowLeft" || e.key === "ArrowUp" ? (at - 1 + MACHINES.length) % MACHINES.length
      : e.key === "Home" ? 0 : e.key === "End" ? MACHINES.length - 1 : -1;
    if (to < 0) return;
    e.preventDefault();
    setId(MACHINES[to][0]);
    (e.currentTarget.children[to] as HTMLElement | undefined)?.focus();
  };
  return <div className="kn-machines">
    <div className="kn-swatch">
      {piece && <KnitFabric piece={piece} look="cam" maxHeight={300} label="The calibration swatch drawn from its stitch graph: three bands knitted at three stitch sizes" />}
      <ul className="kn-legend">{[...new Set(piece?.cam ?? [])].sort((a, b) => a - b).map((c, i) =>
        <li key={c} style={{ "--k": CAM_COLOURS[i % CAM_COLOURS.length] } as React.CSSProperties}>Stitch size {c}</li>)}</ul>
      <p className="kn-fine">The swatch: 24 stitches wide, three bands of 8 rows, each band at a different
        stitch-size setting. Knit it, wash it, measure it: those numbers, not a guess, size every garment after it.</p>
    </div>
    <div className="kn-machine-tabs">
      <div className="kn-tabs" role="tablist" aria-label="Machine" onKeyDown={onTabKey}>
        {MACHINES.map(([key, label]) => <button key={key} id={`kn-tab-${key}`} role="tab" type="button" aria-selected={id === key}
          aria-controls="kn-tabpanel" tabIndex={id === key ? 0 : -1} onClick={() => setId(key)}>{label}</button>)}
      </div>
      <div className="kn-tab" role="tabpanel" id="kn-tabpanel" aria-labelledby={`kn-tab-${id}`} tabIndex={0}>
        <p>{MACHINES.find(x => x[0] === id)?.[2]}</p>
        {m.refusal ? <p className="kn-refused"><b>The engine refuses this machine&rsquo;s swatch.</b> {m.refusal.message}
          <small>{m.refusal.code}</small></p> : <>
        {id === "kniterate-7e" && m.kcodeCheck && <p className="kn-ok">KCode read back: {m.kcodeCheck.passes} carriage passes, {fmt(m.kcodeCheck.needleOps)} needle operations, the same as the program.</p>}
        {id === "brother-kh930-ayab" && m.ayabPng && <div className="kn-ayab">
          <img src={`data:image/png;base64,${m.ayabPng}`} alt="The AYAB needle-selection image of the swatch, one pixel per needle and row" />
          <ol>{m.ayabChecklist?.operator_steps.slice(0, 4).map((s, i) => <li key={i}>{s.detail}</li>)}</ol>
        </div>}
        {id === "hand-knit" && chart && <div className="kn-chart" role="region" aria-label="Hand-knitting chart (scrolls)" tabIndex={0}><img src={chart} alt="Hand-knitting chart of the swatch, as the engine writes it" /></div>}
        {id === "shima-seiki-12e-handoff" && m.handoff && <ol className="kn-handoff">{m.handoff.operator_handoff_steps.map((s, i) => <li key={i}>{s}</li>)}</ol>}
        {(id === "kniterate-7e" || id === "generic-vbed-12e") && <div className="kn-code-pair">
          <pre role="region" aria-label="Knitout program (first lines)" tabIndex={0}>{excerpt(m.knitout, 22)}</pre>
          {id === "kniterate-7e" && m.kc && <pre role="region" aria-label="KCode (first lines)" tabIndex={0}>{excerpt(m.kc, 22)}</pre>}
        </div>}
        </>}
      </div>
      <div className="kn-caps">
        <h3>What the engine will not do</h3>
        <ul>
          <li><b>Write a garment for a machine before a washed swatch exists.</b> “{refusals.unwashed?.message}”</li>
          <li><b>Let the swatch grow past its caps</b> (80 needles, 200 rows, half speed, 60% take-down, 40 m of yarn). Ask for 120 needles: “{refusals.swatchWide?.message}”</li>
          <li><b>Put a drawstring on a child&rsquo;s neckline.</b> “{refusals.drawstring?.message}”</li>
        </ul>
      </div>
    </div>
  </div>;
}

// ---- 5. Four pieces whose seams agree --------------------------------------------------------------------

const SEAM_COLOURS = ["#a24628", "#2f5d62", "#b5822a", "#7a4f8a", "#3f7f3a"];
const PIECE_LABEL: Record<string, string> = { back: "Back", front: "Front", left_sleeve: "Left sleeve", right_sleeve: "Right sleeve" };

function PulloverBoard({ pieces, seams }: { pieces: Record<string, KnitPiece>; seams: SeamView[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  // The picked kind of seam, by name, so a redrafted pullover keeps the same seam picked.
  const [picked, setPicked] = useState<string | null>(null);
  const [width, setWidth] = useState(0);
  // Seams come in sets of the same kind (two shoulders, four sleeve-head halves, two sides, two underarms),
  // named by the engine's construction steps. Both edges of every seam in a set are measured; a set whose
  // edges differ (the engine allows a few millimetres) shows the range, not one edge's length.
  const groups = useMemo(() => {
    const g: { label: string; lo: number; hi: number; seams: number[] }[] = [];
    seams.forEach((s, i) => {
      const label = seamKind(s.name ?? "");
      const lo = Math.min(s.a.mm, s.b.mm), hi = Math.max(s.a.mm, s.b.mm);
      const found = g.find(x => x.label === label);
      if (found) { found.seams.push(i); found.lo = Math.min(found.lo, lo); found.hi = Math.max(found.hi, hi); }
      else g.push({ label, lo, hi, seams: [i] });
    });
    return g;
  }, [seams]);
  const pickedAt = groups.findIndex(g => g.label === picked);
  const active = pickedAt < 0 ? null : pickedAt;
  useEffect(() => {
    const parent = canvas.current?.parentElement;
    if (!parent) return;
    const ro = new ResizeObserver(() => setWidth(innerWidth(parent, 800)));
    ro.observe(parent);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const names = ["back", "front", "left_sleeve", "right_sleeve"].filter(n => pieces[n]);
    const boxes = names.map(n => fabricBox(pieces[n]));
    const mm = names.map((n, i) => ({
      w: (boxes[i].maxW - boxes[i].minW + 1) * (100 / pieces[n].gauge[0]),
      h: (boxes[i].maxC + 1) * (100 / pieces[n].gauge[1]),
    }));
    const gapMm = 30;
    const totalMm = mm.reduce((a, b) => a + b.w, 0) + gapMm * (names.length - 1);
    const tallMm = Math.max(...mm.map(b => b.h));
    const w = width || innerWidth(el.parentElement, 800);
    const scale = Math.min(w / totalMm, 460 / tallMm);
    const h = tallMm * scale + 34;
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    el.width = Math.round(w * dpr); el.height = Math.round(h * dpr); el.style.width = `${w}px`; el.style.height = `${h}px`;
    const ctx = el.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    let x = (w - totalMm * scale) / 2;
    const origin: Record<string, { x: number; y: number; box: ReturnType<typeof fabricBox> }> = {};
    // Piece names under each piece; if any does not fit its piece, every sleeve is named the short way, so the
    // two sleeves never read differently.
    ctx.font = "500 11px 'IBM Plex Mono', monospace";
    const roomOf = (i: number) => mm[i].w * scale + gapMm * scale * 0.8;
    const long = names.every((n, i) => ctx.measureText(PIECE_LABEL[n].toUpperCase()).width <= roomOf(i));
    names.forEach((n, i) => {
      const y = 4 + (tallMm - mm[i].h) * scale;
      // Plain fabric, so the coloured seam edges are the only colour on the board.
      drawFabric(ctx, pieces[n], { x, y, scale, box: boxes[i], look: "plain", dim: active !== null });
      origin[n] = { x, y, box: boxes[i] };
      ctx.fillStyle = "#6b6457";
      ctx.font = "500 11px 'IBM Plex Mono', monospace";
      const label = PIECE_LABEL[n].toUpperCase();
      ctx.fillText(long ? label : label.replace(" SLEEVE", ""), x, h - 10);
      x += (mm[i].w + gapMm) * scale;
    });
    const point = (piece: string, [course, wale]: [number, number]) => {
      const o = origin[piece], p = pieces[piece];
      return [o.x + (wale - o.box.minW + 0.5) * (100 / p.gauge[0]) * scale, o.y + (o.box.maxC - course + 0.5) * (100 / p.gauge[1]) * scale];
    };
    groups.forEach((g, gi) => g.seams.forEach(si => {
      if (active !== null && active !== gi) return;
      const s = seams[si];
      ctx.strokeStyle = SEAM_COLOURS[gi % SEAM_COLOURS.length];
      ctx.lineWidth = active === gi ? 5 : 3.5;
      for (const side of [s.a, s.b]) {
        if (!side.at.length) continue;
        ctx.beginPath();
        side.at.forEach((pt, k) => { const [px, py] = point(side.piece, pt); if (k) ctx.lineTo(px, py); else ctx.moveTo(px, py); });
        ctx.stroke();
      }
    }));
  }, [pieces, seams, groups, active, width]);
  return <div className="kn-pullover-board">
    <canvas ref={canvas} role="img" aria-label="The four pullover pieces drawn from their stitch graphs, with each pair of seam edges in one colour" />
    <ul className="kn-seams">{groups.map((g, gi) => <li key={g.label}>
      <button type="button" aria-pressed={active === gi} onClick={() => setPicked(p => (p === g.label ? null : g.label))}
        style={{ "--seam": SEAM_COLOURS[gi % SEAM_COLOURS.length] } as React.CSSProperties}>
        <b>{g.label} <i>× {g.seams.length}</i></b>
        <span>{fmt(g.lo, 1) === fmt(g.hi, 1) ? `${fmt(g.lo, 1)} mm each side` : `${fmt(g.lo, 1)}–${fmt(g.hi, 1)} mm`}</span>
      </button></li>)}</ul>
  </div>;
}

type Construction = "setin" | "drop";

/** Chapter 05's set-in pullover: each piece knitted from its outline by the studio's drafter (shapes.ts knitSetIn),
 *  the seams measured along the knitted edges. */
function setInShown(b: SetInBake) {
  return { pieces: { front: b.pieces.front, back: b.pieces.back, left_sleeve: b.pieces.sleeve, right_sleeve: b.pieces.sleeve }, seams: b.seams };
}

function SetInFacts({ b }: { b: SetInBake }) {
  const worst = Math.max(...b.seams.map(s => Math.abs(s.a.mm - s.b.mm)));
  const fit = (n: "front" | "back" | "sleeve") => `${fmt(b.fits[n].max_edge_error_mm, 1)} mm`;
  return <div className="kn-setin" data-worst-seam={worst.toFixed(1)}>
    <p>Each piece is knitted from its outline, as in the studio: the knitting stays within {fit("front")} of the
      front&rsquo;s line, {fit("back")} of the back&rsquo;s and {fit("sleeve")} of the sleeve&rsquo;s. The sleeve is
      {" "}{fmt(b.sleeve.widthMm)} mm wide at the underarm{b.sleeve.narrowed ? <> (narrowed, so its cap fits the armhole)</> : null}, with a
      cap {fmt(b.sleeve.capHeightMm)} mm high: half the cap is {fmt(b.capHalfMm, 1)} mm along its knitted edge, the
      armhole it is sewn to {fmt(b.armholeMm, 1)} mm.</p>
    <p className={worst <= 6 ? "kn-agree" : "kn-disagree"}><b>{worst <= 6 ? "Every seam agrees" : "A seam disagrees"}</b>: the two edges of each
      differ by at most {fmt(worst, 1)} mm, measured stitch by stitch along the knitted edges as the engine&rsquo;s own seam
      check measures them{worst <= 6 ? " (it allows 6 mm)" : "; the engine's seamed pullover would refuse more than 6 mm"}.</p>
    <p className="kn-fine">Choices, not measurements: hem {SET_IN.hemOfChest} of the chest; armhole {SET_IN.armholeOfLength} of the
      length deep; shoulders {SET_IN.shouldersOfChestWidth} of the front&rsquo;s width, sloping about 22&deg;; neck {SET_IN.neckWidth} mm
      wide, {SET_IN.frontNeck} mm deep in front and {SET_IN.backNeck} at the back; cuff {SET_IN.cuff} mm; sleeve
      {" "}{SET_IN.sleeveWidthOfChest} of the chest wide unless its cap would not fit. At the preview gauge of 22 stitches and
      30 courses per 100 mm.</p>
  </div>;
}

const samePullover = (a: PulloverSettings, b: PulloverSettings) =>
  a.chest === b.chest && a.length === b.length && a.sleeve === b.sleeve;

function Pullover({ data, engine }: { data: PulloverData; engine: EngineState }) {
  const [construction, setConstruction] = useState<Construction>("setin");
  const [settings, setSettings] = useState<PulloverSettings>(data.request);
  const [shown, setShown] = useState({ pieces: data.pieces, seams: data.seams, ms: null as number | null, live: false, for: data.request });
  const [setIn, setSetIn] = useState<{ bake: SetInBake; ms: number | null; live: boolean; for: PulloverSettings }>({ bake: data.setIn, ms: null, live: false, for: data.request });
  const [refusal, setRefusal] = useState<(Refusal & { construction: Construction; settings: PulloverSettings }) | null>(null);
  const [busy, setBusy] = useState(false);
  const ask = useMemo(() => latest(), []);
  const askPieces = useMemo(() => studio.latest(), []);
  useEffect(() => {
    // The opening settings are the baked pullovers': nothing to run until the reader changes one.
    if (construction !== "setin") return;
    if (samePullover(settings, data.request)) {
      if (!samePullover(setIn.for, data.request) || setIn.live) setSetIn({ bake: data.setIn, ms: null, live: false, for: data.request });
      setBusy(false); setRefusal(null); return;
    }
    if (samePullover(settings, setIn.for)) { setBusy(false); setRefusal(null); return; }
    let stale = false;
    const timer = setTimeout(async () => {
      setBusy(true);
      const t0 = performance.now();
      try {
        const k = await knitSetIn(settings, PREVIEW_GAUGE, async requests => {
          const reply = await askPieces("pieces", requests);
          if (stale || !reply) throw Object.assign(new Error("superseded"), { code: "superseded" });
          if (!reply.ok) throw Object.assign(new Error(reply.message), { code: reply.code });
          return reply.result;
        }, compactPiece);
        if (stale) return;
        setRefusal(null);
        setSetIn({ bake: { pieces: k.pieces, fits: k.fits, seams: k.seams, armholeMm: k.armholeMm, capHalfMm: k.capHalfMm,
          sleeve: { widthMm: 2 * k.d.sleeveHandles.arm[0], capHeightMm: k.d.sleeveHandles.cap[1] - k.d.sleeveHandles.arm[1], narrowed: k.d.narrowed } },
          ms: performance.now() - t0, live: true, for: settings });
      } catch (e) {
        const code = (e as { code?: string }).code ?? "refused";
        if (!stale && code !== "superseded" && code !== "engine_unavailable") setRefusal({ construction: "setin", settings, code, message: (e as Error).message });
      } finally {
        if (!stale) setBusy(false);
      }
    }, 260);
    return () => { stale = true; clearTimeout(timer); };
    // `setIn.for`/`setIn.live` only avoid re-knitting what is already shown; `settings` and `construction` trigger runs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, construction, askPieces, data]);
  useEffect(() => {
    // The opening settings are the baked pullover's: nothing to run until the reader changes one.
    if (construction !== "drop") return;
    if (samePullover(settings, data.request)) {
      if (!samePullover(shown.for, data.request) || shown.live) setShown({ pieces: data.pieces, seams: data.seams, ms: null, live: false, for: data.request });
      setBusy(false); setRefusal(null); return;
    }
    if (samePullover(settings, shown.for)) { setBusy(false); setRefusal(null); return; }
    let stale = false;
    const timer = setTimeout(async () => {
      setBusy(true);
      const reply = await ask("pullover", pulloverRequest(settings));
      if (!reply || stale) return;
      if (!reply.ok) {
        setBusy(false);
        if (reply.code !== "engine_unavailable") setRefusal({ construction: "drop", settings, code: reply.code, message: reply.message });
        return;
      }
      const names = ["back", "front", "left_sleeve", "right_sleeve"];
      try {
        const docs: Record<string, string> = {};
        for (const n of names) {
          const text = await readArchive(reply.result.archive_base64, `${n}/pattern.knit.json`);
          if (!text) throw new Error(`the archive has no ${n}/pattern.knit.json`);
          docs[n] = text;
        }
        const assembly = JSON.parse((await readArchive(reply.result.archive_base64, "assembly.json")) ?? "{}");
        if (stale) return;
        setRefusal(null);
        setShown({ pieces: Object.fromEntries(names.map(n => [n, compactPiece(docs[n])])), seams: seamViews(docs, assembly.seams ?? []), ms: reply.ms, live: true, for: settings });
      } catch (e) {
        // The engine answered, but this browser could not unpack its archive (no DecompressionStream).
        if (!stale) setRefusal({ construction: "drop", settings, code: "archive_unreadable", message: `This browser could not unpack the engine's files: ${(e as Error).message}` });
      } finally {
        if (!stale) setBusy(false);
      }
    }, 260);
    return () => { stale = true; clearTimeout(timer); };
    // `shown.for`/`shown.live` only avoid re-knitting what is already shown; `settings` and `construction` trigger runs.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [settings, construction, ask, data]);
  const set = (k: keyof PulloverSettings, v: number) => setSettings(s => ({ ...s, [k]: v }));
  const pick = (c: Construction) => { setBusy(false); setRefusal(null); setConstruction(c); };
  const activeRefusal = refusal && refusal.construction === construction && samePullover(refusal.settings, settings) ? refusal : null;
  const isBusy = busy && !activeRefusal && engine !== "failed";
  const board = construction === "setin" ? setInShown(setIn.bake) : shown;
  const sleeveLabel = construction === "setin" ? "Sleeve, cuff to underarm" : "Sleeve length";
  return <div className="kn-pullover" data-busy={isBusy || undefined} data-construction={construction}>
    <PulloverBoard key={construction} pieces={board.pieces} seams={board.seams} />
    <div className="kn-pullover-controls">
      <div className="kn-seg kn-construction" role="group" aria-label="Construction">
        <button type="button" aria-pressed={construction === "setin"} onClick={() => pick("setin")}>Set-in sleeves</button>
        <button type="button" aria-pressed={construction === "drop"} onClick={() => pick("drop")}>Drop shoulders</button>
      </div>
      {([["chest", "Chest girth", 440, 760], ["length", "Length, hem to neck point", 240, 420], ["sleeve", sleeveLabel, 160, 340]] as const).map(([k, label, min, max]) =>
        <label className="kn-slider" key={k}><span>{label}<b>{settings[k]} mm</b></span>
          <input type="range" min={min} max={max} step={10} value={settings[k]} aria-label={label} aria-valuetext={`${settings[k]} mm`}
            onChange={e => set(k, Number(e.target.value))} /></label>)}
      {activeRefusal && <p className="kn-refused" role="alert"><b>The engine refuses this pullover.</b> {activeRefusal.message}
        <small>{activeRefusal.code} · the drawing is the last pullover it accepted</small></p>}
      {construction === "setin" ? <SetInFacts b={setIn.bake} />
        : <p className="kn-fine">The engine&rsquo;s seamed-pullover drafter: straight armholes and a sleeve whose head is as wide
          as the front and back armholes together, necklines held on the needles. It checks every seam itself, stitch by
          stitch, and refuses a pullover whose seams differ by more than 6 mm.</p>}
      <EngineNote state={engine} ms={construction === "setin" ? setIn.ms : shown.ms} live={construction === "setin" ? setIn.live : shown.live} />
    </div>
  </div>;
}

// ---- 6. Dyed yarn -----------------------------------------------------------------------------------------

const REGIME_NAMES: Record<string, string> = {
  regime1_a_stripes: "Dye stripes along the yarn",
  regime1_b_circular_pooling: "Dye a planned picture along the yarn",
  regime2_fiducial_synced: "Dye a picture, re-synchronised by marks on the yarn",
  regime3_inline_dancer: "Dye the yarn at the machine, as it is knitted",
  regime4_multi_carrier_jacquard: "Knit several plain colours (jacquard), no dyeing",
};

// The picture buttons' thumbnails, made once (the chapter re-renders on every frame of its animation).
const MOTIF_THUMBS = Object.fromEntries((Object.keys(MOTIFS) as Motif[]).map(m => [m, motifPixels(m, 24, 24)])) as Record<Motif, [number, number, number][]>;

type DyeShown = { view?: DyeView; refusal?: Refusal; ms: number | null; live: boolean };

function Dye({ data, engine }: { data: DyeData; engine: EngineState }) {
  const [settings, setSettings] = useState<DyeSettings>(data.request);
  const key = `${settings.motif}-${settings.circular ? "tube" : "flat"}`;
  const baked = settings.eps === data.request.eps ? data.results[key] : undefined;
  const [live, setLive] = useState<{ key: string; view?: DyeView; refusal?: Refusal; ms: number } | null>(null);
  const [progress, setProgress] = useState(1);
  const [ref, seen] = useInView<HTMLDivElement>();
  const ask = useMemo(() => latest(), []);
  const target = useMemo(() => motifPixels(settings.motif, settings.rows, settings.cols), [settings.motif, settings.rows, settings.cols]);
  const liveKey = `${key}-${settings.eps}`;

  useEffect(() => {
    if (baked) { setLive(null); return; }
    const timer = setTimeout(async () => {
      const reply = await ask("dye", dyeRequest(settings, target));
      if (!reply || (!reply.ok && reply.code === "engine_unavailable")) return;
      setLive(reply.ok ? { key: liveKey, view: dyeView(reply.result, target), ms: reply.ms } : { key: liveKey, refusal: { code: reply.code, message: reply.message }, ms: reply.ms });
    }, 200);
    return () => clearTimeout(timer);
  }, [baked, settings, target, ask, liveKey]);

  // What these settings show: the live plan for them, or the baked one; null while a live plan is on its way.
  const current = live?.key === liveKey ? live : null;
  const fresh = useMemo<DyeShown | null>(() => current ? { view: current.view, refusal: current.refusal, ms: current.ms, live: true }
    : baked ? { view: "predicted" in baked ? baked : undefined, refusal: "refusal" in baked ? baked.refusal : undefined, ms: null, live: false }
    : null, [current, baked]);
  // Meanwhile the last plan stays, dimmed, so the chapter does not collapse and jump on every slider step.
  const [last, setLast] = useState<DyeShown | null>(fresh);
  useEffect(() => { if (fresh) setLast(fresh); }, [fresh]);
  const waiting = !fresh;
  const shown = fresh ?? (engine === "failed" ? null : last);
  const view = shown?.view;
  const refusal = shown?.refusal;

  // One knitting animation at a time: a new one (or leaving the page) cancels the one running.
  const raf = useRef(0);
  const play = useCallback(() => {
    cancelAnimationFrame(raf.current);
    if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) { setProgress(1); return; }
    setProgress(0);
    const t0 = performance.now();
    const tick = (now: number) => {
      const p = Math.min(1, (now - t0) / 6000);
      setProgress(p);
      if (p < 1) raf.current = requestAnimationFrame(tick);
    };
    raf.current = requestAnimationFrame(tick);
  }, []);
  useEffect(() => () => cancelAnimationFrame(raf.current), []);
  // Knit again when the stage first comes into view, and when the picture or the way it is knitted changes
  // (not while the drift slider moves: that only re-plans the same picture).
  useEffect(() => { if (seen) play(); }, [seen, play, settings.motif, settings.circular]);

  const stitches = settings.rows * settings.cols;
  // The read-out describes the plan on show, which lags the settings while a new one is planned.
  const horizon = view ? (view.circular ? view.horizonCircular : view.horizonFlat) : null;
  return <div className="kn-dye" ref={ref} data-busy={(waiting && !!shown) || undefined}>
    <div className="kn-dye-controls">
      <div className="kn-field"><span>Picture</span>
        <div className="kn-motifs" role="group" aria-label="Picture to knit">
          {(Object.keys(MOTIFS) as Motif[]).map(m => <button key={m} type="button" aria-pressed={settings.motif === m}
            onClick={() => setSettings(s => ({ ...s, motif: m }))}>
            <MotifSwatch pixels={MOTIF_THUMBS[m]} rows={24} cols={24} size={40} />{MOTIFS[m]}</button>)}
        </div>
      </div>
      <div className="kn-field"><span>Knitted as</span>
        <div className="kn-seg" role="group" aria-label="Knitted as">
          <button type="button" aria-pressed={settings.circular} onClick={() => setSettings(s => ({ ...s, circular: true }))}>A tube, round and round</button>
          <button type="button" aria-pressed={!settings.circular} onClick={() => setSettings(s => ({ ...s, circular: false }))}>A flat piece, back and forth</button>
        </div>
      </div>
      <label className="kn-slider"><span>How much each stitch&rsquo;s yarn use drifts<b>{(settings.eps * 100).toFixed(2)}%</b></span>
        <input type="range" min={0.0005} max={0.02} step={0.0005} value={settings.eps} aria-label="How much each stitch's yarn use drifts"
          aria-valuetext={`${(settings.eps * 100).toFixed(2)} percent`}
          onChange={e => setSettings(s => ({ ...s, eps: Number(e.target.value) }))} /></label>
      <EngineNote state={engine} ms={shown?.ms ?? null} live={!!shown?.live} />
    </div>
    <div className="kn-dye-stage">
      <div className="kn-dye-target"><MotifSwatch pixels={target} rows={settings.rows} cols={settings.cols} size={120} /><span>The picture asked for</span></div>
      <div className="kn-dye-fabric">
        {view ? <>
          <DyeYarn view={view} progress={progress} />
          <button type="button" className="kn-play" onClick={play}>Knit the yarn again</button>
        </> : refusal ? <p className="kn-refused" role="alert"><b>The engine refuses to plan this.</b> {refusal.message}<small>{refusal.code}</small></p>
          : engine === "failed" ? <p className="kn-engine" data-state="failed">Only the opening drift setting was planned in
            advance; other settings need the engine, which could not start in this browser.</p>
          : <p className="kn-engine" data-state="loading">Planning…</p>}
      </div>
    </div>
    {view && <div className="kn-dye-read">
      <dl>
        <div><dt>Stitches in the picture</dt><dd>{fmt(stitches)}</dd></div>
        <div><dt>Stitches before the colours slip half a stitch</dt><dd>{fmt(horizon ?? 0)} {view.circular ? "(as a tube)" : "(flat: back and forth doubles the drift)"}</dd></div>
        <div><dt>Colour error, typical · worst 5%</dt><dd>ΔE {fmt(view.p50, 1)} · {fmt(view.p95, 1)} <small>(this dye rig can get no closer than {fmt(view.gamutFloor, 1)})</small></dd></div>
        <div><dt>Yarn to dye</dt><dd>{fmt(view.yarnMetres, 2)} m in {view.segments} doses</dd></div>
        <div><dt>Engine&rsquo;s warnings</dt><dd>{view.flags.length ? view.flags.join(", ").replaceAll("_", " ") : "none"}</dd></div>
      </dl>
      <table className="kn-regimes">
        <caption>Every way the engine knows to make this picture<small>The score is how far drift, wicking or a short
          palette moves the picture&rsquo;s own colours, worst 5% of stitches; the dye&rsquo;s colour limit is left out.</small></caption>
        <thead><tr><th>Method</th><th>Misplacement (ΔE)</th><th>Complexity <small>(1 is simplest)</small></th></tr></thead>
        <tbody>{[...view.regimes].sort((a, b) => a.rank - b.rank).map(r => <tr key={r.regime} data-feasible={r.feasible}>
          <td>{REGIME_NAMES[r.regime] ?? r.regime}{!r.feasible && r.refusal && <small>Not possible here: {r.refusal}</small>}</td>
          <td>{r.feasible ? fmt(r.p95, 1) : "—"}</td><td>{r.rank} of {view.regimes.length}</td></tr>)}</tbody>
      </table>
    </div>}
  </div>;
}

// ---- The page ---------------------------------------------------------------------------------------------

const CHAPTERS: [string, string][] = [
  ["kn-yarn", "The yarn’s path, stitch by stitch"],
  ["kn-shape", "Draw a shape, or knit an outline"],
  ["kn-machine", "The machine, run in software"],
  ["kn-swatch", "A swatch for every machine"],
  ["kn-pullover", "A whole pullover, seams checked"],
  ["kn-dye", "Dye a yarn into a picture"],
  ["kn-3d", "In 3D, and draped on the 92 cm child"],
  ["kn-claims", "What is, and is not, claimed"],
];

export default function KnittingRoom() {
  const [outlineChapter, outlineVisible] = useInView<HTMLElement>();
  const panel = useJson<PanelData>("panel");
  const shape = useJson<ShapeBake>("shape");
  const program = useJson<ProgramData>("program");
  const swatches = useJson<SwatchData>("swatches");
  const pullover = useJson<PulloverData>("pullover");
  const dye = useJson<DyeData>("dye");
  const surfaceBaked = useJson<KnitSurfaceData>("surface");
  const childDrape = useJson<ChildKnitDrapeManifest>("drape-child");
  const engine = useEngineState();
  // The studio's shape on show, for chapter 01 (its stitches), chapter 03 (its program), and chapter 07 (its 3D
  // stitch-centre surface); the baked opening shape until the reader changes it.
  const [yarnPiece, setYarnPiece] = useState<{ key: string; name: string; piece: KnitPiece } | null>(null);
  const [studioShape, setStudioShape] = useState<(StudioShape & { key: string }) | null>(null);
  const [studioProgram, setStudioProgram] = useState<StudioProgram | null>(null);
  const [studioEdited, setStudioEdited] = useState(false);
  const pieceRevision = useRef(0);
  const [replay, setReplay] = useState(0);
  const yarnChapter = useRef<HTMLDivElement>(null);
  const onKnit = useCallback((s: StudioShape) => {
    const key = String(++pieceRevision.current);
    setYarnPiece({ key, name: s.name, piece: compactPiece(s.patternJson) });
    setStudioShape({ key, name: s.name, patternJson: s.patternJson });
  }, []);
  const invalidateStudio = useCallback(() => {
    setStudioEdited(true);
    setYarnPiece(null);
    setStudioShape(null);
    setStudioProgram(null);
  }, []);
  const watch = useCallback(() => {
    yarnChapter.current?.scrollIntoView({ behavior: window.matchMedia("(prefers-reduced-motion: reduce)").matches ? "auto" : "smooth", block: "center" });
    setReplay(n => n + 1);
  }, []);

  return <>
    <SiteHeader />
    <main id="main" className="kn-page">
      <Crumbs trail={[["Exhibition", "/"], ["Knitting"]]} />
      <div className="wrap">
        <header className="kn-heading">
          <p className="kn-kicker">Knitting · runs in your browser</p>
          <h1>One yarn, <em>shaped stitch by stitch.</em></h1>
          <p className="kn-lead">Woven clothes are cut out of cloth. Knitted ones are made: a single yarn is looped into
            every stitch, and the shape comes from adding and dropping stitches as the fabric grows. FrankenTextiles
            drafts that shape from measurements, writes the program a knitting machine runs, checks the program on a
            model of the machine before any real one sees it, and plans how to dye a yarn so that a picture appears once
            it is knitted. Everything on this page is the project&rsquo;s own engine at work; change a setting and it runs
            again, here, in this tab.</p>
          <nav className="kn-index" aria-label="Chapters">
            <ol>{CHAPTERS.map(([id, label], i) => <li key={id}><a href={`#${id}`}><b>{String(i + 1).padStart(2, "0")}</b>{label}</a></li>)}</ol>
          </nav>
        </header>

        <section className="kn-chapter" aria-labelledby="kn-yarn">
          <div className="kn-chapter-head"><span>01</span><h2 id="kn-yarn">Every stitch, in the order the yarn makes it</h2>
            <p>The shape on show in the studio below, knitted by the engine: to begin with a child&rsquo;s sweater
              front, with a ribbed hem, curved armholes, sloped shoulders and a scoop neck. Draw or pick another and
              the yarn knits that one here.</p></div>
          <div ref={yarnChapter}>
            {studioEdited && !yarnPiece ? <p role="status">Waiting for the studio to knit the current outline.</p>
              : <Loaded<[PanelData]> data={[panel]} show={p => <YarnPath key={yarnPiece ? yarnPiece.key : "baked"} piece={yarnPiece?.piece ?? p.piece}
                name={yarnPiece?.name ?? p.name} replay={replay} />} />}
          </div>
        </section>

        <section className="kn-chapter" ref={outlineChapter} aria-labelledby="kn-shape">
          <div className="kn-chapter-head"><span>02</span><h2 id="kn-shape">Draw a shape, or knit an outline</h2>
            <p>Pick a garment piece, or a heart, and drag its corners and curves. Or choose an outline and move its
              edges. The engine knits that line course by course: where to cast on, where to knit two or three
              together, where to split for a neckline. It measures how far whole stitches land from the drawing, at
              your chosen gauge (starting with 22 stitches and 30 courses per 100 mm), and runs the result on its model of a
              knitting machine.</p></div>
          <Loaded<[ShapeBake]> data={[shape]} show={s => <ShapeStudio baked={s} onKnit={onKnit} onProgram={setStudioProgram} onWatch={watch} onInvalidate={invalidateStudio} />} />
          {shape && shape !== "failed" && shape.bolero && <div className="ks-bolero-block">
            <h3>The bolero from the altering page, knitted piece by piece</h3>
            <p>The engine drafts this bolero to sew for {shape.bolero.wearer}: back (cut on the fold, shown whole), front and
              sleeve. Here each piece&rsquo;s sewing line is knitted instead, by the same outline drafter. The knitting
              follows the piece&rsquo;s grain, upwards; no seam allowance or knit ease is added, so these are the woven
              pieces&rsquo; shapes, not a knitted garment&rsquo;s pattern.</p>
            <BoleroKnitted bolero={shape.bolero} />
          </div>}
          <details className="kn-measured-panel"><summary>Edit an outline point by point</summary>
            <OutlineStudio active={outlineVisible} />
          </details>
        </section>

        <section className="kn-chapter" aria-labelledby="kn-machine">
          <div className="kn-chapter-head"><span>03</span><h2 id="kn-machine">The machine runs it in software first</h2>
            <p>A knitting machine has two beds of hooked needles facing each other. The program says, needle by
              needle, which loops to knit, which to move to the other bed and how far to slide the back bed. Here is
              the program of the shape on show in the studio, played back on a drawing of the beds.</p></div>
          {studioEdited && !studioProgram ? <p role="status">The current shape has no accepted machine program yet. Check the selected target&rsquo;s result in Shape Studio.</p>
            : <Loaded<[ProgramData, SwatchData, PanelData]> data={[program, swatches, panel]} show={(p, s, pn) =>
            <MachineRoom program={studioProgram ? { knitout: studioProgram.knitout, vm: studioProgram.vm as ProgramData["vm"] } : p}
              name={studioProgram?.name ?? pn.name} swatches={s} />} />}
        </section>

        <section className="kn-chapter" aria-labelledby="kn-swatch">
          <div className="kn-chapter-head"><span>04</span><h2 id="kn-swatch">Measure the yarn first, then write for your machine</h2>
            <p>The same yarn knits differently on every machine and at every stitch size, and shrinks when washed.
              So the first thing the engine writes is a small calibration swatch, and it writes it for the machine you
              have.</p></div>
          <Loaded<[SwatchData, PanelData]> data={[swatches, panel]} show={(s, p) => <Machines swatches={s} refusals={p.refusals} />} />
        </section>

        <section className="kn-chapter" aria-labelledby="kn-pullover">
          <div className="kn-chapter-head"><span>05</span><h2 id="kn-pullover">A whole pullover, in four pieces whose seams agree</h2>
            <p>Front, back and two sleeves. With set-in sleeves each piece is knitted from its outline, as in the
              studio: curved armholes, sloped shoulders, a scoop neck in front and a shallow one at the back, and a
              sleeve cap sized to the knitted armhole it is sewn into. Every seam&rsquo;s two edges are measured along
              the knitted stitches. Drop shoulders is the engine&rsquo;s seamed-pullover drafter, which checks each seam
              itself. Pick a seam to see both of its edges.</p></div>
          <Loaded<[PulloverData]> data={[pullover]} show={p => <>
            <Pullover data={p} engine={engine} />
            <DrawnSeamWorkbench
              initialA={{ name: "Pullover front", piece: p.setIn.pieces.front }}
              initialB={{ name: "Pullover back", piece: p.setIn.pieces.back }}
              studioPiece={
                yarnPiece
                  ? { name: yarnPiece.name, piece: yarnPiece.piece }
                  : panel && panel !== "failed"
                    ? { name: panel.name, piece: panel.piece }
                    : null
              }
              studioPendingOrRefused={studioEdited && !yarnPiece}
            />
          </>} />
        </section>

        <section className="kn-chapter" aria-labelledby="kn-dye">
          <div className="kn-chapter-head"><span>06</span><h2 id="kn-dye">Dye the yarn so the picture appears when it is knitted</h2>
            <p>A picture can be knitted from a single yarn if the yarn is dyed first, each stretch the colour of the
              stitch it will become. The catch is drift: every stitch uses a slightly different length of yarn, so the
              colours slowly slide out of place. Knitting a flat piece back and forth doubles the error on alternate
              rows. The engine works out how many stitches stay in register, plans the dye along the yarn, and refuses
              when the picture cannot hold.</p></div>
          <Loaded<[DyeData]> data={[dye]} show={d => <Dye data={d} engine={engine} />} />
          <p className="kn-more"><a href="/experiments/dye-regimes/">Compare the dyeing methods in the dyeing lab →</a></p>
        </section>

        <section className="kn-chapter" aria-labelledby="kn-3d">
          <div className="kn-chapter-head"><span>07</span><h2 id="kn-3d">In 3D, and draped on the 92 cm child</h2>
            <p>Every admitted stitch graph builds a stitch-centre continuum mesh directly from its loop parents: change
              any shape in Chapter 02 and orbit its 3D mesh live here. Below it, the coupled knit solver drapes actual
              knitted panels on the pinned Anny 0.6.1 92 cm public-prior child (precomputed off-page because contact
              draping takes tens of seconds per run; every frame shown is an accepted solver state, with all drape flags
              reported).</p></div>
          <div className="kn-3d-stack">
            <Loaded<[KnitSurfaceData]>
              data={[surfaceBaked]}
              show={s => <KnitPiece3D baked={s} live={studioShape} edited={studioEdited} />}
            />
            <Loaded<[ChildKnitDrapeManifest]>
              data={[childDrape]}
              show={m => <KnitChildDrape3D manifest={m} />}
            />
          </div>
        </section>

        <section className="kn-chapter kn-claims" aria-labelledby="kn-claims">
          <div className="kn-chapter-head"><span>08</span><h2 id="kn-claims">What this does, and what it does not claim</h2></div>
          <div className="kn-claims-grid">
            <div><h3>Checked in software</h3><p>Every program is replayed on a model of the machine and passes the
              seven checks above, and the Kniterate&rsquo;s KCode is read back against it. That is a check of the
              program, not permission to run it: every file the engine writes says the hardware is not authorised.</p></div>
            <div><h3>Not knitted yet</h3><p>None of these programs has been knitted on a machine for this page. A
              washed swatch of your yarn comes first; the panel and pullover above use the preview gauge, not a
              measured one.</p></div>
            <div><h3>No fit claim</h3><p>A drafted stitch count matches a measurement to within a stitch. Whether the
              sweater fits a child is settled by knitting it and trying it on. Chapter 07 drapes individual knitted
              panels on the 92 cm child model using an estimated constitutive fixture; a whole seamed
              four-piece pullover is not yet draped as one assembly.</p></div>
            <div><h3>Dye colours are a model</h3><p>The predicted colours come from an uncalibrated model of a
              four-ink dye rig, and the engine flags them so. No yarn was dyed for this page.</p></div>
          </div>
          <div className="kn-links">
            <a href={workbench("knit")}>Open the knitting &amp; dyeing workbench: your own swatch, machine and files →</a>
            <a href="/experiments/multiscale-knit/">How knit fabric is modelled as a material →</a>
            <a href={`${repo}/tree/main/crates/ftx-pattern/src/knit`}>Read the stitch graph and machine checks (source) →</a>
          </div>
        </section>
      </div>
    </main>
    <SiteFooter />
  </>;
}
