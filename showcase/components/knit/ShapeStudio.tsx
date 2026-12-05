"use client";

// Chapter 02 of the knitting page: draw a shape and see the engine knit exactly that shape. The reader picks a preset
// and drags its handles; the outline goes to the engine's outline drafter (knit_outline_json), which knits it course
// by course and reports, edge by edge, how far the knitting lands from the line; the result then runs through the
// engine's selected machine model. The drawing shows every stitch where the engine put it, the reader's line
// over it, and where the knitting lags the line. A refused shape keeps the reader's line on screen with the engine's
// reason; no other shape is shown in its place.
import { useEffect, useMemo, useRef, useState } from "react";
import { createWorkerEngine, type EngineState } from "../site/workerEngine";
import { CLASSIC_EASE_MM, PRESETS, applyMeasures, bodiceFromTape, compactStitches, knittedMeasure, presetOf, startHandles, strokeOutline, outlineRequest, worstEdgeMidpointMm, type FromTape, type Preset, type Pt, type Stitch } from "./shapes";
import { PREVIEW_GAUGE } from "./requests";
import { readArchive } from "./engine";
import ShapeShare, { type SharedShape } from "./ShapeShare";
import LocalSilhouette from "./LocalSilhouette";
import { DEFAULT_STUDIO_YARN, STUDIO_MACHINES, StudioYarnControls, StudioYarnEstimate, StudioMachineComparison, studioYarnError, type StudioGauge, type StudioYarnOptions, type StudioInspection, type StudioMachine } from "./StudioYarn";
import { DEFAULT_STUDIO_TEXTURE, StudioTextureControls, studioTextureError, studioTextureRequest, studioTextureZone, type StudioTextureState, type StudioTextureReport } from "./StudioTexture";

/** The shape-studio worker (public/knitting/worker.js); chapter 05's set-in pullover knits its pieces with it too. */
export const studio = createWorkerEngine("/knitting/worker.js");
/** What the rest of the page calls the shape: the preset's name, or the reader's own drawing. */
const shapeName = (id: string) => id === "free" ? "Your drawing" : PRESETS.find(p => p.id === id)?.name ?? id;
const fmt = (n: number, d = 0) => n.toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d });

export interface Row { course: number; y_mm: number; target_mm: [number, number][]; knitted_mm: [number, number][]; edge_error_mm: number }
export interface Fidelity {
  origin_x_mm: number; hem_y_mm: number; wale_pitch_mm: number; course_height_mm: number; formed_courses: number; max_wales: number;
  max_narrow_per_course: number; max_widen_per_course: number; max_widen_at_course_start?: number; max_edge_error_mm: number; mean_edge_error_mm: number; worst_course: number;
  height_residual_mm: number; area_overlap: number; tolerance_mm: number; decreases: number; cast_on_increases: number; held_loops: number;
  held_courses: number; rows: Row[];
}
export interface ShapeResult { fidelity: Fidelity; stitches: Stitch[]; count: number; texture?: StudioTextureReport | null; manualFinishing?: string }
export interface Vm { op_count: number; checks_passed: string[] }
export interface BoleroPiece { id: string; name: string; outline: Pt[]; result?: ShapeResult; vm?: Vm | null; refusal?: { code: string; message: string }; vmRefusal?: { code: string; message: string } | null }
export interface ShapeBake { engine: { stamp: string }; preset: string; result: ShapeResult; vm: Vm | null; bolero?: { wearer: string; pieces: BoleroPiece[] } }

/** The bolero the altering page drafts, each piece knitted from its outline: the sewing pattern's line over the
 *  stitches, all at one scale. Precomputed by the same engine (scripts/bake-knit-exhibits.ts). */
export function BoleroKnitted({ bolero }: { bolero: NonNullable<ShapeBake["bolero"]> }) {
  const mm = (n: number) => `${fmt(n, n < 10 ? 1 : 0)} mm`;
  return <div className="ks-bolero">
    {bolero.pieces.map(p => {
      const b = bounds(p.outline), pad = 8;
      return <figure key={p.id} style={{ flex: `${Math.round(b.x1 - b.x0)} 1 0` }}>
        <svg viewBox={`${b.x0 - pad} ${-b.y1 - pad} ${b.x1 - b.x0 + 2 * pad} ${b.y1 - b.y0 + 2 * pad}`} role="img"
          aria-label={`The bolero's ${p.name.toLowerCase()} piece${p.result ? `, knitted in ${fmt(p.result.count)} stitches within ${mm(p.result.fidelity.max_edge_error_mm)} of its line` : ", refused by the engine"}`}>
          <Fabric result={p.result ?? null} outline={p.outline} />
        </svg>
        <figcaption>
          <b>{p.name[0] + p.name.slice(1).toLowerCase()}</b>
          {p.result ? <span>{fmt(p.result.count)} stitches · within {mm(p.result.fidelity.max_edge_error_mm)} of the line · {fmt(p.result.fidelity.area_overlap * 100, 1)}% shared
            {p.result.fidelity.held_loops > 0 && ` · ${fmt(p.result.fidelity.held_loops)} loops to finish by hand${p.result.fidelity.held_courses > 0 ? `, held for ${p.result.fidelity.held_courses} courses` : ", before knitting upper sections"}`}
            {p.vm ? ` · machine model: ${fmt(p.vm.op_count)} instructions, checks passed` : p.vmRefusal ? ` · machine model refuses: ${p.vmRefusal.message}` : ""}</span>
            : <span className="ks-piece-refused">Refused: {p.refusal?.message}</span>}
        </figcaption>
      </figure>;
    })}
  </div>;
}

const CLASSES: [number, string, string][] = [
  [0, "ks-st", "Stitch"], [1, "ks-st-rib", "Rib (back bed)"], [2, "ks-st-dec", "Decrease"], [3, "ks-st-edge", "Cast on · bind off"],
  [4, "ks-st-inc", "Cast-on increase"], [5, "ks-st-held", "Loops to finish by hand"], [6, "ks-st-edge", ""],
  [7, "ks-st-contrast", "Contrast yarn"],
];

function Fabric({ result, outline }: { result: ShapeResult | null; outline: Pt[] }) {
  const f = result?.fidelity;
  const paths = useMemo(() => {
    if (!result || !f) return null;
    const p = f.wale_pitch_mm, h = f.course_height_mm, w = p * 0.36, v = h * 0.42;
    const by: string[] = CLASSES.map(() => "");
    for (const [c, wale, k, contrast] of result.stitches) {
      const x = f.origin_x_mm + (wale + 0.5) * p, y = -(f.hem_y_mm + Math.max(c - 0.5, 0) * h);
      by[contrast ? 7 : k] += k === 3 || k === 6 || k === 5 ? `M${(x - w).toFixed(2)} ${y.toFixed(2)}h${(2 * w).toFixed(2)}` : `M${(x - w).toFixed(2)} ${(y - v).toFixed(2)}L${x.toFixed(2)} ${(y + v).toFixed(2)}L${(x + w).toFixed(2)} ${(y - v).toFixed(2)}`;
    }
    // Where the knitted edge lags the reader's line by more than half a stitch: the gap, in red.
    let lag = "";
    for (const r of f.rows) {
      if (r.edge_error_mm <= p / 2) continue;
      const y = -(f.hem_y_mm + r.y_mm);
      r.knitted_mm.forEach((k, i) => {
        const t = r.target_mm[Math.min(i, r.target_mm.length - 1)];
        if (!t) return;
        if (Math.abs(k[0] - t[0]) > p / 2) lag += `M${t[0].toFixed(2)} ${y.toFixed(2)}H${k[0].toFixed(2)}`;
        if (Math.abs(k[1] - t[1]) > p / 2) lag += `M${t[1].toFixed(2)} ${y.toFixed(2)}H${k[1].toFixed(2)}`;
      });
    }
    return { by, lag };
  }, [result, f]);
  const line = outline.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)} ${(-y).toFixed(1)}`).join("") + "Z";
  const worst = f?.rows.find(r => r.course === f.worst_course);
  const worstMidX = worst ? worstEdgeMidpointMm(worst) : null;
  return <>
    {paths && CLASSES.map(([k, cls]) => paths.by[k] && <path key={k} className={cls} d={paths.by[k]} />)}
    <path className="ks-line" d={line} />
    {paths?.lag && <path className="ks-lag" d={paths.lag} />}
    {f && [...new Set(result?.texture?.float_warnings.map(w => w.course) ?? [])].map(course => {
      const row = f.rows.find(r => r.course === course);
      if (!row) return null;
      const y = -(f.hem_y_mm + row.y_mm);
      return <g key={course} className="ks-float-warning" aria-label={`Float warning at course ${course}`}>
        <title>{result?.texture?.float_warnings.filter(w => w.course === course).map(w => `${w.span_mm.toFixed(1)} mm float on yarn ${w.carrier_id}`).join("; ")}</title>
        {row.knitted_mm.map(([a, b], i) => <line key={i} x1={a} x2={b} y1={y} y2={y} />)}
      </g>;
    })}
    {f && worst && worstMidX !== null && f.max_edge_error_mm > f.wale_pitch_mm / 2 && <g className="ks-worst">
      <circle cx={worstMidX} cy={-(f.hem_y_mm + worst.y_mm)} r={6} />
    </g>}
  </>;
}

function bounds(pts: Pt[]) {
  let x0 = Infinity, x1 = -Infinity, y0 = Infinity, y1 = -Infinity;
  for (const [x, y] of pts) { x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y); }
  return { x0, x1, y0, y1 };
}

function Thumb({ preset }: { preset: Preset }) {
  const pts = preset.outline(startHandles(preset));
  const b = bounds(pts), pad = 12;
  const d = pts.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(0)} ${(-y).toFixed(0)}`).join("") + "Z";
  return <svg viewBox={`${b.x0 - pad} ${-b.y1 - pad} ${b.x1 - b.x0 + 2 * pad} ${b.y1 - b.y0 + 2 * pad}`} aria-hidden="true"><path d={d} /></svg>;
}

/** Drawing by hand: no handles; the outline is whatever the reader drew. */
const FREE: Preset = { id: "free", name: "Draw or trace a picture", says: "Draw a closed shape on the grid and let go, or trace a local picture below. The engine knits the resulting outline at your chosen gauge.",
  rib: 0, handles: [], outline: () => [] };

/** What the studio tells the rest of the page about the shape on show, so chapter 01 knits it and chapter 03 plays
 *  its program. `name` is what the page calls it. */
export interface StudioShape { name: string; patternJson: string }
export interface StudioProgram { name: string; knitout: string; vm: Vm }

const DRAFT_PROFILES = {
  "kniterate-7e": { label: "Kniterate 7E", pitchMm: 25.4 / 7, primaryCarrier: "1", secondaryCarrier: "6", singleBed: false },
  "brother-kh930-ayab": { label: "Brother KH930 (AYAB)", pitchMm: 4.5, primaryCarrier: "A", secondaryCarrier: "B", singleBed: true },
  "brother-kh270-ayab": { label: "Brother KH270 (AYAB)", pitchMm: 9.0, primaryCarrier: "A", secondaryCarrier: "B", singleBed: true },
} as const;
type DraftMachine = keyof typeof DRAFT_PROFILES;

export default function ShapeStudio({ baked, onKnit, onProgram, onWatch, onInvalidate }: {
  baked: ShapeBake; onKnit?: (s: StudioShape) => void; onProgram?: (p: StudioProgram) => void; onWatch?: () => void; onInvalidate?: () => void;
}) {
  const [presetId, setPresetId] = useState(baked.preset);
  const preset = presetId === FREE.id ? FREE : presetOf(presetId);
  const [handles, setHandles] = useState<Record<string, Pt>>(() => startHandles(presetOf(baked.preset)));
  const [free, setFree] = useState<Pt[] | null>(null);
  const [stroke, setStroke] = useState<Pt[] | null>(null);
  const drag = useRef<string | null>(null);
  const [traceGeneration, setTraceGeneration] = useState(0);
  const traceGenerationRef = useRef(0);
  // Invalidate synchronously as well as remounting the image controls: a decoded image must not replace a later
  // manual drawing, preset, reset or restored link before React has run the old component's cleanup.
  const cancelImageTrace = () => { traceGenerationRef.current++; setTraceGeneration(traceGenerationRef.current); drag.current = null; setStroke(null); };
  const [gauge, setGauge] = useState<StudioGauge>({ ...PREVIEW_GAUGE });
  const [yarn, setYarn] = useState<StudioYarnOptions>({ ...DEFAULT_STUDIO_YARN });
  const [texture, setTexture] = useState<StudioTextureState>({ ...DEFAULT_STUDIO_TEXTURE });
  const [machine, setMachine] = useState<StudioMachine>("hand-knit");
  const [draftMachine, setDraftMachine] = useState<DraftMachine>("kniterate-7e");
  const draftProfile = DRAFT_PROFILES[draftMachine];
  const draftRib = draftProfile.singleBed ? 0 : preset.rib;
  const inputError = studioYarnError(gauge, yarn) ?? studioTextureError(texture);
  const outline = useMemo(() => presetId === FREE.id ? (free ?? []) : preset.outline(handles), [presetId, preset, handles, free]);
  // Every stage belongs to the complete source, including edits within the same preset. A previous result is
  // unusable as soon as the input changes, before either debounce or an in-flight worker request finishes.
  const source = JSON.stringify([presetId, outline, draftRib, gauge, yarn, texture, draftMachine]);
  const sourceRef = useRef(source);
  sourceRef.current = source;
  // Export ownership includes the target without making target changes redraft the source graph.
  const machineSource = JSON.stringify([source, machine]);
  const machineSourceRef = useRef(machineSource);
  machineSourceRef.current = machineSource;
  const [shown, setShown] = useState<{ source: string; result: ShapeResult; ms: number | null; live: boolean; handles: Record<string, Pt>; preset: string; patternJson?: string;
    turn?: number; knitOutline?: Pt[]; uprightRefusal?: string | null } | null>(
    { source, result: baked.result, ms: null, live: false, handles: startHandles(presetOf(baked.preset)), preset: baked.preset });
  const [failed, setFailed] = useState<{ source: string; code: string; message: string } | null>(null);
  const [checked, setChecked] = useState<{ source: string; vm: Vm | null; archive: string | null;
    backendRefusal?: { code: string; message: string } | null } | null>({ source: machineSource, vm: baked.vm, archive: null });
  const [exportFailure, setExportFailure] = useState<{ source: string; code: string; message: string } | null>(null);
  const [machinePending, setMachinePending] = useState<string | null>(null);
  const [shapePending, setShapePending] = useState<string | null>(null);
  const [inspection, setInspection] = useState<{ source: string; report?: StudioInspection; error?: string } | null>(null);
  const [inspectionPending, setInspectionPending] = useState<string | null>(null);
  const current = !inputError && shown?.source === source && outline.length >= 3 ? shown : null;
  const refusal = inputError ? { code: "InvalidGauge", message: inputError } : failed?.source === source ? failed : null;
  const vm = current && checked?.source === machineSource ? checked.vm : null;
  const archive = current && checked?.source === machineSource ? checked.archive : null;
  const backendRefusal = current && checked?.source === machineSource ? checked.backendRefusal : null;
  const exportRefusal = current && exportFailure?.source === machineSource ? exportFailure : null;
  const vmBusy = !!current && machinePending === machineSource;
  const machineName = STUDIO_MACHINES.find(row => row.id === machine)!.name;
  const busy = shapePending === source;
  const [seq, setSeq] = useState(0);
  const [state, setState] = useState<EngineState>(studio.engineState());
  const askShape = useMemo(() => studio.latest(), []);
  const askMachine = useMemo(() => studio.latest(), []);
  const askInspection = useMemo(() => studio.latest(), []);
  const touched = useRef(false);
  // The page's callbacks, read when an answer arrives (not effect dependencies: a new callback is not a new shape).
  const onKnitRef = useRef(onKnit), onProgramRef = useRef(onProgram), onInvalidateRef = useRef(onInvalidate);
  useEffect(() => { onKnitRef.current = onKnit; onProgramRef.current = onProgram; onInvalidateRef.current = onInvalidate; }, [onKnit, onProgram, onInvalidate]);
  const lastGood = useRef<{ preset: string; handles: Record<string, Pt>; free?: Pt[]; gauge: StudioGauge; yarn: StudioYarnOptions; texture: StudioTextureState; draftMachine: DraftMachine }>({ preset: baked.preset, handles: startHandles(presetOf(baked.preset)), gauge, yarn, texture, draftMachine: "kniterate-7e" });
  useEffect(() => studio.onEngineState(setState), []);

  // Knit the outline on show (the opening preset's result is precomputed until the reader changes something).
  useEffect(() => {
    if (touched.current) onInvalidateRef.current?.();
    if (!touched.current || inputError || outline.length < 3) return;
    let stale = false;
    setShapePending(source);
    const timer = setTimeout(async () => {
      const overlay = studioTextureRequest(texture, draftProfile.secondaryCarrier);
      const zone = studioTextureZone(texture);
      const request = { ...outlineRequest(outline, draftRib, `shape_${preset.id}`, gauge, "studio-yarn", draftMachine, draftProfile.primaryCarrier),
        ...(overlay ? { texture: overlay } : {}), ...(zone ? { texture_zone: zone } : {}) };
      // A hand-drawn shape may be knitted turned (the worker tries each quarter-turn); a preset is knitted as drawn.
      const reply = await askShape("outline", presetId === FREE.id ? { auto: true, request } : request);
      if (!reply || stale || sourceRef.current !== source) return;
      setShapePending(null);
      setSeq(n => n + 1);
      if (reply.ok) {
        setFailed(null);
        const result = { fidelity: reply.result.fidelity, stitches: compactStitches(reply.result.pattern_json), count: reply.result.stitch_count,
          texture: reply.result.texture_report, manualFinishing: reply.result.metadata?.manual_finishing };
        setShown({ source, result, ms: reply.ms, live: true, handles, preset: preset.id, patternJson: reply.result.pattern_json,
          turn: reply.result.turn ?? 0, knitOutline: reply.result.outline ?? outline, uprightRefusal: reply.result.upright_refusal ?? null });
        lastGood.current = { preset: preset.id, handles, free: presetId === FREE.id ? outline : undefined, gauge, yarn, texture, draftMachine };
        onKnitRef.current?.({ name: shapeName(preset.id), patternJson: reply.result.pattern_json });
      } else {
        setShown(null);
        setChecked(null);
        setMachinePending(null);
        setFailed({ source, code: reply.code, message: reply.message });
      }
    }, 90);
    return () => { stale = true; clearTimeout(timer); };
  }, [outline, preset, handles, askShape, presetId, source, gauge, yarn, texture, inputError, draftMachine, draftProfile, draftRib]);

  // The machine model runs once the shape has stayed still for a moment, so a drag is never queued behind it.
  useEffect(() => {
    if (!current?.live || !current.patternJson) return;
    let stale = false;
    setChecked(null);
    setExportFailure(null);
    setMachinePending(machineSource);
    const timer = setTimeout(async () => {
      const m = await askMachine("machine", { machine, pattern_json: current.patternJson });
      if (!m || stale || machineSourceRef.current !== machineSource) return;
      setMachinePending(null);
      setChecked(m.ok ? { source: machineSource, vm: m.result.vm, archive: m.result.archive_base64 ?? null,
        backendRefusal: m.result.backend_export_refusal ?? null } : null);
      if (!m.ok) setExportFailure({ source: machineSource, code: m.code, message: m.message });
      if (m.ok && !m.result.backend_export_refusal && m.result.archive_base64 && onProgramRef.current) {
        const knitout = await readArchive(m.result.archive_base64, "program.k").catch(() => null);
        if (knitout && !stale && machineSourceRef.current === machineSource) onProgramRef.current?.({ name: shapeName(current.preset), knitout, vm: m.result.vm });
      }
    }, 700);
    return () => { stale = true; clearTimeout(timer); };
  }, [current, machineSource, machine, askMachine]);

  useEffect(() => {
    if (!current?.live || !current.patternJson) return;
    let stale = false;
    setInspectionPending(source);
    const timer = setTimeout(async () => {
      const reply = await askInspection("inspect", { pattern_json: current.patternJson, options: { ...yarn, machines: STUDIO_MACHINES.map(row => row.id) } });
      if (!reply || stale || sourceRef.current !== source) return;
      setInspectionPending(null);
      setInspection(reply.ok ? { source, report: reply.result.report } : { source, error: reply.message });
    }, 700);
    return () => { stale = true; clearTimeout(timer); };
  }, [current, source, yarn, askInspection]);

  const redraftFor = (next: DraftMachine) => {
    const profile = DRAFT_PROFILES[next];
    touched.current = true;
    setDraftMachine(next);
    setGauge(g => ({ ...g, needle_pitch_mm: profile.pitchMm }));
    setFailed(null);
    setChecked(null);
    setExportFailure(null);
  };

  const selectMachine = (next: StudioMachine) => {
    if (next === machine) return;
    setMachine(next);
    setChecked(null);
    setExportFailure(null);
    onInvalidateRef.current?.();
    if (current?.live && current.patternJson) {
      onKnitRef.current?.({ name: shapeName(current.preset), patternJson: current.patternJson });
    } else if (current) {
      touched.current = true;
      setGauge(g => ({ ...g }));
    }
  };

  const pick = (id: string) => {
    cancelImageTrace();
    touched.current = true;
    setPresetId(id);
    // Nothing of the shape on show before carries over: not its refusal, not its download.
    setFailed(null);
    setChecked(null);
    if (id === FREE.id) { setFree(null); setStroke(null); } else setHandles(startHandles(presetOf(id)));
  };
  const restoreShape = (saved: SharedShape) => {
    cancelImageTrace();
    touched.current = true;
    setShown(null);
    setFailed(null);
    setChecked(null);
    setInspection(null);
    setShapePending(null);
    setMachinePending(null);
    setInspectionPending(null);
    setPresetId(saved.preset);
    setDraftMachine("kniterate-7e");
    setGauge(saved.gauge);
    setYarn(saved.yarn);
    setTexture(saved.texture ?? { ...DEFAULT_STUDIO_TEXTURE });
    setFree(saved.outline ?? null);
    if (saved.handles) setHandles(saved.handles);
  };
  // The fitting page's child: its chart tape values, turned into this front's measurements (shapes.ts bodiceFromTape).
  const [tape, setTape] = useState<{ values: FromTape[]; outside: string[]; head: number; handles: Record<string, Pt> } | null>(null);
  const [tapeError, setTapeError] = useState<string | null>(null);
  const fillFromChild = async () => {
    setTapeError(null);
    try {
      const fit = await fetch("/exhibits/fit/fit.json").then(r => { if (!r.ok) throw Error(`HTTP ${r.status}`); return r.json(); }) as { chart: Record<string, { value_mm: number }> };
      if (sourceRef.current !== source) return;
      const t = Object.fromEntries(Object.entries(fit.chart).map(([k, v]) => [k, v.value_mm]));
      const values = bodiceFromTape(t);
      const { handles: h, outside } = applyMeasures(preset, values);
      touched.current = true;
      setFailed(null);
      setChecked(null);
      setHandles(h);
      setTape({ values, outside, head: t.head, handles: h });
    } catch (e) {
      if (sourceRef.current !== source) return;
      setTapeError(`The fitting page's measurements did not load (${e instanceof Error ? e.message : String(e)}).`);
    }
  };
  const back = () => {
    cancelImageTrace();
    touched.current = true;
    setPresetId(lastGood.current.preset);
    setDraftMachine(lastGood.current.draftMachine);
    setGauge(lastGood.current.gauge);
    setYarn(lastGood.current.yarn);
    setTexture(lastGood.current.texture);
    if (lastGood.current.preset === FREE.id) setFree(lastGood.current.free ?? null); else setHandles(lastGood.current.handles);
  };

  // Keep the usual 40 cm drawing sheet, expanding it for a traced or restored physical outline. The frame stays
  // fixed during a stroke so clearing the previous source cannot change pointer coordinates halfway through it.
  const svg = useRef<SVGSVGElement>(null);
  const drawingFrame = useRef<{ x: number; y: number; w: number; h: number } | null>(null);
  // A turned hand-drawn shape is shown as it is knitted: turned, in its own frame.
  const turned = current?.turn ? current : null;
  const drawn = turned?.knitOutline ?? outline;
  const frame = useMemo(() => {
    const pad = 26;
    if (presetId === FREE.id && stroke && drawingFrame.current) return drawingFrame.current;
    if (presetId === FREE.id && !turned) {
      if (drawn.length < 3) return { x: -210, y: -410, w: 420, h: 420 };
      const b = bounds(drawn), x = Math.min(-210, b.x0 - pad), y = Math.min(-410, -b.y1 - pad);
      return { x, y, w: Math.max(210, b.x1 + pad) - x, h: Math.max(10, -b.y0 + pad) - y };
    }
    const b = bounds([...drawn, ...preset.handles.map(h => h.at)]);
    return { x: b.x0 - pad, y: -b.y1 - pad, w: b.x1 - b.x0 + 2 * pad, h: b.y1 - b.y0 + 2 * pad };
  }, [drawn, presetId, preset, turned, stroke]);
  const grid = useMemo(() => {
    const target = Math.max(frame.w, frame.h) / 10, decade = 10 ** Math.floor(Math.log10(target));
    const fraction = target / decade;
    const step = Math.max(100, decade * (fraction <= 1 ? 1 : fraction <= 2 ? 2 : fraction <= 5 ? 5 : 10));
    const x0 = Math.ceil(frame.x / step), x1 = Math.floor((frame.x + frame.w) / step);
    const y0 = Math.ceil(frame.y / step), y1 = Math.floor((frame.y + frame.h) / step);
    return { step, xs: Array.from({ length: x1 - x0 + 1 }, (_, i) => (x0 + i) * step),
      ys: Array.from({ length: y1 - y0 + 1 }, (_, i) => (y0 + i) * step) };
  }, [frame]);
  const strokeAt = (e: React.PointerEvent): Pt | null => {
    const m = svg.current?.getScreenCTM();
    if (!m) return null;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(m.inverse());
    return [p.x, -p.y];
  };
  const finishStroke = () => {
    if (!stroke) return;
    const o = strokeOutline(stroke);
    setStroke(null);
    if (!o) return;
    touched.current = true;
    setFree(o);
  };
  const download = () => {
    if (!archive) return;
    const bytes = Uint8Array.from(atob(archive), c => c.charCodeAt(0));
    const url = URL.createObjectURL(new Blob([bytes], { type: "application/zip" }));
    const a = Object.assign(document.createElement("a"), { href: url, download: `knitted-${presetId}-${machine}.zip` });
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  };
  const downloadPattern = () => {
    if (!current?.live || !current.patternJson) return;
    const url = URL.createObjectURL(new Blob([current.patternJson], { type: "application/json" }));
    const a = Object.assign(document.createElement("a"), { href: url, download: `knitted-${presetId}.json` });
    document.body.append(a); a.click(); a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 2000);
  };
  const move = (key: string, to: Pt) => {
    const hd = preset.handles.find(h => h.key === key)!;
    const at: Pt = [Math.min(hd.max[0], Math.max(hd.min[0], to[0])), Math.min(hd.max[1], Math.max(hd.min[1], to[1]))];
    touched.current = true;
    setHandles(h => ({ ...h, [key]: [Math.round(at[0]), Math.round(at[1])] }));
  };
  const toModel = (e: React.PointerEvent): Pt | null => {
    const m = svg.current?.getScreenCTM();
    if (!m) return null;
    const p = new DOMPoint(e.clientX, e.clientY).matrixTransform(m.inverse());
    return [Math.abs(p.x), -p.y];
  };

  const f = current?.result.fidelity;
  // The knitting on show belongs to the shape on show: none while a hand-drawn sheet is blank.
  const result = current?.result ?? null;
  // Where a refusal names a height ("at 131.7 mm above the hem"), the drawing marks that course.
  const refusedAt = refusal ? Number(/at ([\d.]+) mm above the hem/.exec(refusal.message)?.[1]) : NaN;
  const refusedY = Number.isFinite(refusedAt) && outline.length ? Math.min(...outline.map(p => p[1])) + refusedAt : null;
  const mm = (n: number) => `${fmt(n, n < 10 ? 1 : 0)} mm`;
  return <div className="ks-studio" data-busy={busy || undefined} data-refused={!!refusal || undefined} data-preset={presetId}
    data-outcome={refusal ? "refused" : result ? (current?.live ? "knitted" : "precomputed") : "pending"}
    data-export-outcome={exportRefusal ? "refused" : backendRefusal ? "review-only" : archive ? "ready" : vmBusy ? "pending" : "idle"}
    data-worst={result ? result.fidelity.max_edge_error_mm.toFixed(3) : undefined}
    data-overlap={result ? result.fidelity.area_overlap.toFixed(4) : undefined}
    data-tolerance={result ? result.fidelity.tolerance_mm.toFixed(3) : undefined}
    data-stitches={result ? result.count : undefined} data-turn={turned?.turn ?? 0} data-seq={seq}>
    <figure className="ks-stage">
      <svg ref={svg} className="ks-drawing" viewBox={`${frame.x} ${frame.y} ${frame.w} ${frame.h}`} role="group"
        aria-label={`${preset.name}: your outline${result ? `, knitted in ${fmt(result.count)} stitches, worst edge ${mm(result.fidelity.max_edge_error_mm)} from the line` : refusal ? ", refused by the engine" : ""}`}
        data-mode={presetId === FREE.id ? "draw" : "handles"}
        onPointerDown={e => {
          if (presetId !== FREE.id) return;
          const p = strokeAt(e);
          if (!p) return;
          (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
          cancelImageTrace();
          drawingFrame.current = frame;
          touched.current = true;
          setFree(null);
          setStroke([p]);
        }}
        onPointerMove={e => {
          if (presetId === FREE.id && stroke) {
            const p = strokeAt(e), last = stroke[stroke.length - 1];
            if (p && Math.hypot(p[0] - last[0], p[1] - last[1]) >= 1) setStroke(s => s ? [...s, p] : s);
            return;
          }
          if (drag.current) { const p = toModel(e); if (p) move(drag.current, p); }
        }}
        onPointerUp={() => { drag.current = null; if (presetId === FREE.id) finishStroke(); }}
        onPointerCancel={() => { drag.current = null; setStroke(null); }}>
        {presetId === FREE.id && <g className="ks-grid" aria-hidden="true">
          {grid.xs.map(x => <line key={`x${x}`} x1={x} y1={frame.y} x2={x} y2={frame.y + frame.h} />)}
          {grid.ys.map(y => <line key={`y${y}`} x1={frame.x} y1={y} x2={frame.x + frame.w} y2={y} />)}
          <text x={frame.x + frame.w * 0.03} y={frame.y + frame.h * 0.06}
            style={{ fontSize: Math.max(11, frame.h / 34) }}>{fmt(grid.step / 10)} cm grid</text>
        </g>}
        {drawn.length >= 3 && <Fabric result={result} outline={drawn} />}
        {refusedY !== null && <g className="ks-refused-at" aria-hidden="true">
          <line x1={frame.x + 6} x2={frame.x + frame.w - 6} y1={-refusedY} y2={-refusedY} />
          <text x={frame.x + 10} y={-refusedY - 6}>refused here</text>
        </g>}
        {stroke && <path className="ks-ink" d={stroke.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)} ${(-y).toFixed(1)}`).join("")} />}
        {presetId === FREE.id && !free && !stroke && <text className="ks-hint" x={0} y={-200} textAnchor="middle">Draw a closed shape here</text>}
        {preset.handles.map(hd => {
          const [x, y] = handles[hd.key];
          return <g key={hd.key} className="ks-handle" tabIndex={0} role="slider" aria-roledescription="draggable point"
            aria-label={hd.label} aria-valuetext={`${fmt(x)} mm out, ${fmt(y)} mm up`} aria-valuenow={y} aria-valuemin={hd.min[1]} aria-valuemax={hd.max[1]}
            onPointerDown={e => { drag.current = hd.key; (e.currentTarget as Element).setPointerCapture?.(e.pointerId); e.preventDefault(); }}
            onPointerMove={e => { if (drag.current === hd.key) { const p = toModel(e); if (p) move(hd.key, p); } }}
            onPointerUp={() => { drag.current = null; }}
            onKeyDown={e => {
              const step = e.shiftKey ? 1 : 5;
              const d: Record<string, Pt> = { ArrowUp: [0, step], ArrowDown: [0, -step], ArrowLeft: [-step, 0], ArrowRight: [step, 0] };
              if (d[e.key]) { e.preventDefault(); move(hd.key, [x + d[e.key][0], y + d[e.key][1]]); }
            }}>
            {x !== 0 && <circle className="ks-mirror" cx={-x} cy={-y} r={5} />}
            <circle className="ks-hit" cx={x} cy={-y} r={16} />
            <circle className="ks-dot" cx={x} cy={-y} r={6.5} />
          </g>;
        })}
      </svg>
      <figcaption>
        <span className="ks-key" data-k="line">Your line</span>
        <span className="ks-key" data-k="st">Stitch</span>
        <span className="ks-key" data-k="dec">Decrease</span>
        <span className="ks-key" data-k="inc">Cast-on increase</span>
        <span className="ks-key" data-k="held">Loops to finish by hand</span>
        {(["stranded_fair_isle", "horizontal_stripes"].includes(result?.texture?.texture_name ?? "") || Boolean(result?.stitches.some(s => s[3]))) && <span className="ks-key" data-k="contrast">Contrast yarn</span>}
        {!!result?.texture?.float_warnings.length && <span className="ks-key" data-k="float">Float warning</span>}
        <span className="ks-key" data-k="lag">Knitting lags the line</span>
      </figcaption>
    </figure>
    <div className="ks-panel">
      <div className="ks-presets" role="group" aria-label="Shapes">
        <button type="button" aria-pressed={presetId === FREE.id} onClick={() => pick(FREE.id)} className="ks-free">
          <svg viewBox="0 0 48 48" aria-hidden="true"><path d="M8 34c6-18 14-24 20-18s-2 14 6 14 8-12 6-18" /></svg><span>{FREE.name}</span></button>
        {PRESETS.map(p => <button key={p.id} type="button" aria-pressed={p.id === presetId} onClick={() => pick(p.id)}>
          <Thumb preset={p} /><span>{p.name}</span></button>)}
      </div>
      <p className="ks-says">{preset.says}{presetId === FREE.id ? "" : " Drag the round handles, or focus one and use the arrow keys."}</p>
      {presetId === FREE.id && <LocalSilhouette key={traceGeneration}
        onStart={() => {
          if (traceGenerationRef.current !== traceGeneration) return;
          touched.current = true;
          setFree(null);
          setStroke(null);
          setFailed(null);
          setChecked(null);
        }}
        onTrace={points => {
          if (traceGenerationRef.current !== traceGeneration) return;
          touched.current = true;
          setFree(points);
          setStroke(null);
          setFailed(null);
        }} />}
      <StudioYarnControls gauge={gauge} yarn={yarn} onChange={(g, y) => { touched.current = true; setGauge(g); setYarn(y); }}
        onKnit={() => { touched.current = true; setGauge(g => ({ ...g })); }} />
      <StudioTextureControls value={texture} onChange={next => { touched.current = true; setTexture(next); }} />
      <ShapeShare identity={source} disabled={!!inputError || outline.length < 3}
        state={{ v: 1, preset: presetId, ...(presetId === FREE.id ? { outline } : { handles }), gauge, yarn, texture }}
        onRestore={restoreShape} onInvalid={() => pick(FREE.id)} />
      {preset.measures && <fieldset className="ks-measures">
        <legend>Or knit it to measurements</legend>
        <div className="ks-tape">
          <button type="button" onClick={fillFromChild}>Use the 92 cm child&rsquo;s measurements</button>
          <small>The child on the <a href="/fitting/">fitting page</a>: chart values for a 92 cm toddler, not a measured child.</small>
        </div>
        {tape && tape.handles === handles && <div className="ks-from" data-from="chart-child">
          <table>
            <caption>From the tape to the front</caption>
            <tbody>{tape.values.map(v => {
              const m = preset.measures!.find(x => x.key === v.key)!;
              return <tr key={v.key}><th scope="row">{m.label}</th><td>{v.how}</td><td>{tape.outside.includes(m.label) ? "outside the slider" : `${fmt(v.value)} mm`}</td></tr>;
            })}</tbody>
          </table>
          <p>Ease: {CLASSIC_EASE_MM} mm on chest and hip, the middle of the 50&ndash;100 mm the Craft Yarn Council calls a classic
            fit. The other additions are choices. The head is {fmt(tape.head)} mm round: the neck opening, front and back
            together, has to stretch over it, which is why toddler pullovers often button at a shoulder. Whether it fits is
            for a muslin or the child to say, not this page.</p>
        </div>}
        {tapeError && <p className="ks-tape-error" role="alert">{tapeError}</p>}
        {preset.measures.map(m => {
          const v = Math.round(m.get(handles));
          return <label key={m.key} className="kn-slider">
            <span>{m.label}<b>{v} mm</b></span>
            <input type="range" min={m.min} max={m.max} step={5} value={v} aria-label={m.label} aria-valuetext={`${v} millimetres`}
              onChange={e => { touched.current = true; const n = Number(e.target.value); setHandles(h => m.set(h, n)); }} />
          </label>;
        })}
      </fieldset>}
      {presetId === FREE.id && free && <button type="button" className="ks-clear" onClick={() => {
        cancelImageTrace(); touched.current = true; setFree(null); setStroke(null); setFailed(null);
      }}>Clear and draw again</button>}
      {refusal ? <div className="ks-refused" role="alert">
        <b>{inputError ? "Check the gauge and yarn." : refusal.code === "engine_unavailable" ? "The engine is unavailable." : "The engine will not knit this shape."}</b>
        <p>{refusal.message}</p>
        <small className="ks-mono">{refusal.code}</small>
        {!current && <button type="button" onClick={back}>Back to the last shape it knitted</button>}
      </div> : result && f && <div className="ks-verdict" aria-live="polite">
        <b>{f.max_edge_error_mm <= f.wale_pitch_mm / 2 ? "Knitted to your line" : `Within ${mm(f.max_edge_error_mm)} of your line`}</b>
        {turned && <p className="ks-turned">Knitted turned {turned.turn === 2 ? "upside down" : "a quarter"}, so the courses run
          {turned.turn === 2 ? " the other way up" : " across your drawing"}: upright, the engine refused it. {turned.uprightRefusal}</p>}
        <dl>
          <div><dt>Worst edge</dt><dd>{mm(f.max_edge_error_mm)}<small>half a stitch is {mm(f.wale_pitch_mm / 2)}</small></dd></div>
          <div><dt>Shape shared</dt><dd>{fmt(f.area_overlap * 100, 1)}%<small>of the drawn and knitted area</small></dd></div>
          <div><dt>Stitches</dt><dd>{fmt(result.count)}<small>{f.formed_courses} courses, widest {f.max_wales}</small></dd></div>
          <div><dt>Shaping</dt><dd>{fmt(f.decreases)} · {fmt(f.cast_on_increases)}<small>decreases · cast-on increases</small></dd></div>
          {f.held_loops > 0 && <div><dt>Loops to finish by hand</dt><dd>{f.held_loops}<small>{f.held_courses > 0
            ? `held for ${f.held_courses} courses; upper sections use separate yarns`
            : "finish gap loops before knitting the separate upper sections"}</small></dd></div>}
        </dl>
        {result.manualFinishing && <p className="ks-finishing">{result.manualFinishing}</p>}
        {preset.measures && current?.handles && <table className="ks-asked">
          <caption>Asked, and knitted in whole stitches and courses</caption>
          <thead><tr><th scope="col">Measurement</th><th scope="col">Asked</th><th scope="col">Knitted</th></tr></thead>
          <tbody>{preset.measures.map(m => {
            const rows = f.rows.map(r => ({ y: f.hem_y_mm + r.y_mm, knitted: r.knitted_mm }));
            const top = f.hem_y_mm + f.formed_courses * f.course_height_mm;
            const asked = m.get(current.handles), got = knittedMeasure(m.key, current.handles, rows, top, f.wale_pitch_mm, f.course_height_mm);
            return <tr key={m.key}><th scope="row">{m.label}</th><td>{fmt(asked)} mm</td>
              <td>{got === null ? "—" : `${fmt(got)} mm`}{got !== null && <small>{got - asked >= 0.5 ? "+" : got - asked <= -0.5 ? "−" : "±"}{fmt(Math.abs(got - asked))}</small>}</td></tr>;
          })}</tbody>
        </table>}
      </div>}
      {result?.texture && <section className="ks-verdict ks-texture-report" aria-label="Texture and float report">
        <b>{result.texture.texture_name.replaceAll("_", " ")}</b>
        <p>{fmt(result.texture.modified_stitches)} stitches changed. Longest float: {fmt(result.texture.max_float_mm, 1)} mm.
          {result.texture.trapped_float_cells > 0 && ` The engine changed ${fmt(result.texture.trapped_float_cells)} motif cells to trap floats.`}</p>
        {!!result.texture.float_warnings.length && <p role="status">{result.texture.float_warnings.length} float warnings; marked courses need review before export.</p>}
        {result.texture.notes.map((note, i) => <p key={i}>{note}</p>)}
        <p>The stitch map uses your stated gauge. Swatch the chosen texture to check its dimensions.</p>
      </section>}
      <label className="ks-machine-target">Export target
        <select aria-label="Export target" value={machine} onChange={e => selectMachine(e.target.value as StudioMachine)}>
          {STUDIO_MACHINES.map(row => <option key={row.id} value={row.id}>{row.name}</option>)}
        </select>
      </label>
      {(machine === "brother-kh930-ayab" || machine === "brother-kh270-ayab") && draftMachine !== machine && <button type="button" className="ks-redraft-target" onClick={() => redraftFor(machine)}>
        Redraft outline for {machineName} (single bed, Feeder A/B)</button>}
      {draftMachine !== "kniterate-7e" && <p className="ks-note ks-draft-profile" role="status">
        Drafted for {draftProfile.label}: single-bed (0 rib courses), {draftProfile.pitchMm} mm needle pitch, Feeders A and B.
        Download the stitch graph JSON to export the 1-bit AYAB PNG and manual-carriage checklist with your washed swatch qualification in the <a href="/workbench/knit.html">knitting workbench</a>.{" "}
        <button type="button" className="ks-redraft-reset" onClick={() => redraftFor("kniterate-7e")}>Back to default 7E draft</button>
      </p>}
      <p className="ks-machine" data-state={vmBusy ? "loading" : vm ? "ready" : "idle"}>
        {vmBusy ? `Checking the unchanged shape for ${machineName}…`
          : vm ? `The ${machineName} software model ran it: ${fmt(vm.op_count)} instructions, ${vm.checks_passed.length} checks passed.`
          : refusal ? "Not run on the machine model: there is nothing to knit." : ""}
      </p>
      {(exportRefusal || backendRefusal) && <div className="ks-refused ks-export-refused" role="alert">
        <b>{machineName}: {exportRefusal ? "export refused" : "backend output unavailable"}</b>
        <p>{(exportRefusal ?? backendRefusal)?.message}</p>
        <small className="ks-mono">{(exportRefusal ?? backendRefusal)?.code}</small>
        <p>Your knitted shape remains available. Production qualification can be supplied in the <a href="/workbench/knit.html">knitting workbench</a>.</p>
      </div>}
      {current && inspection?.source === source && inspection.report && <>
        <StudioYarnEstimate report={inspection.report} /><StudioMachineComparison report={inspection.report} />
      </>}
      {current && inspection?.source === source && inspection.error && <p className="ks-tape-error" role="status">Yarn inspection unavailable: {inspection.error}</p>}
      {current && inspectionPending === source && <p className="ks-note" role="status">Inspecting yarn requirements and machine compatibility…</p>}
      {archive && !refusal && <button type="button" className="ks-download" onClick={download}>
        {backendRefusal ? `Download ${machineName} review archive (ZIP)` : `Download ${machineName} chart, instructions and program (ZIP)`}</button>}
      {current?.live && current.patternJson && <button type="button" className="ks-pattern-download" onClick={downloadPattern}>
        Download stitch graph (JSON)</button>}
      {onWatch && current && !refusal && <button type="button" className="ks-watch" onClick={onWatch}>
        Watch the yarn knit it, stitch by stitch <span aria-hidden="true">↑</span></button>}
      {!inputError && <p className="ks-note">The engine knits whole stitches, {fmt(f?.wale_pitch_mm ?? 100 / gauge.wales_per_100mm, 1)} mm wide and {fmt(f?.course_height_mm ?? 100 / gauge.courses_per_100mm, 1)} mm tall at
        this gauge. Each course an edge can move in by {f?.max_narrow_per_course ?? 2} stitches (a decrease), or out by
        casting on: {f?.max_widen_per_course ?? 2} where the course ends, since the yarn is already there,
        {f?.max_widen_at_course_start !== undefined ? <> and {f.max_widen_at_course_start} where it starts, as far as the yarn may float to reach the first new stitch</> : null}.
        A line that turns faster is followed a few courses early or late, keeping inside it, the red marks show where, and past {mm(f?.tolerance_mm ?? 200 / gauge.wales_per_100mm)} from
        the line the shape is refused rather than bent.</p>}
      <p className="ks-engine" data-state={state}>{state === "loading" ? "Loading the engine…" : current?.live ? `Knitted in this tab in ${current.ms !== null ? (current.ms < 1000 ? `${fmt(current.ms)} ms` : `${fmt(current.ms / 1000, 1)} s`) : "…"} by the project’s engine.` : state === "failed" ? "The engine could not check the current shape. No previous result is used for it." : current ? "Made in advance by the same engine. Drag a handle to knit it again in this tab." : "Your outline is waiting to be knitted."}</p>
    </div>
  </div>;
}
