"use client";

import { useEffect, useRef, useState, type PointerEvent } from "react";
import { runEngine } from "./engine";
import { outlinePresets, outlineRequest, type Point } from "./outlinePresets";

interface Fidelity {
  origin_x_mm: number; hem_y_mm: number; wale_pitch_mm: number; course_height_mm: number;
  worst_course: number; max_edge_error_mm: number; tolerance_mm: number; area_overlap: number; decreases: number;
  cast_on_increases: number; held_loops: number; rows: { course: number; y_mm: number; knitted_mm: Point[] }[];
}
interface Draft {
  fidelity: Fidelity;
  stitchPath: string;
  stitchCount: number;
}
type Outcome =
  | { points: Point[]; error: string; unavailable: boolean }
  | { points: Point[]; draft: Draft; operations?: number; checkError?: string };

// Project the graph into the outline's coordinate system. Course 0 casts on below the formed rows.
function drawing(result: { fidelity: Fidelity; pattern_json: string; stitch_count: number }): Draft {
  const f = result.fidelity;
  const { stitches } = JSON.parse(result.pattern_json) as { stitches: { course: number; wale: number }[] };
  const path: string[] = [];
  const dx = 0.36 * f.wale_pitch_mm;
  const dy = 0.6 * f.course_height_mm;
  const loop = `l${dx.toFixed(1)},${dy.toFixed(1)} ${dx.toFixed(1)},${(-dy).toFixed(1)}`;
  for (const stitch of stitches) {
    if (stitch.course === 0) continue;
    const x = f.origin_x_mm + (stitch.wale + 0.5) * f.wale_pitch_mm;
    const y = -f.hem_y_mm - (stitch.course - 0.5) * f.course_height_mm;
    path.push(`M${(x - dx).toFixed(1)},${(y - dy / 2).toFixed(1)}${loop}`);
  }
  return { fidelity: f, stitchPath: path.join(""), stitchCount: result.stitch_count };
}

const bounds = { left: -170, right: 170, bottom: -15, top: 270 };

export default function OutlineStudio({ active }: { active: boolean }) {
  const [preset, setPreset] = useState(0);
  const [points, setPoints] = useState(outlinePresets[0].points);
  const [selected, select] = useState(0);
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const drag = useRef<{ id: number; vertex: number } | null>(null);
  const name = outlinePresets[preset].name;
  const fresh = outcome?.points === points ? outcome : null;
  const draft = fresh && "draft" in fresh ? fresh.draft : null;
  const f = draft?.fidelity;
  const worst = f?.rows.find(row => row.course === f.worst_course);

  useEffect(() => {
    if (!active) return;
    let stale = false;
    const timer = setTimeout(async () => {
      const reply = await runEngine("outline", outlineRequest(name, points));
      if (stale) return;
      if (!reply.ok) {
        setOutcome({ points, error: reply.message, unavailable: ["engine_unavailable", "error"].includes(reply.code) });
        return;
      }
      const draft = drawing(reply.result);
      setOutcome({ points, draft });
      const check = await runEngine("export", { machine: "hand-knit", pattern_json: reply.result.pattern_json });
      if (stale) return;
      setOutcome(check.ok ? { points, draft, operations: check.result.vm_report.op_count }
        : { points, draft, checkError: check.message });
    }, 180);
    return () => { stale = true; clearTimeout(timer); };
  }, [active, name, points]);

  function choose(i: number) {
    setPreset(i);
    setPoints(outlinePresets[i].points);
    select(0);
    drag.current = null;
  }
  function move(i: number, x: number, y: number) {
    setPoints(prev => prev.map((p, j) => j === i ? [x, y] : p));
  }
  function onMove(event: PointerEvent<SVGSVGElement>) {
    const held = drag.current;
    const matrix = event.currentTarget.getScreenCTM();
    if (!held || held.id !== event.pointerId || !matrix) return;
    const p = new DOMPoint(event.clientX, event.clientY).matrixTransform(matrix.inverse());
    const x = Math.max(bounds.left, Math.min(bounds.right, Math.round(p.x)));
    const y = Math.max(bounds.bottom, Math.min(bounds.top, Math.round(-p.y)));
    move(held.vertex, x, y);
  }

  return <div className="kn-shaper kn-outline-studio">
    <figure className="kn-outline-stage">
      <svg viewBox="-182 -282 364 309" role="img" aria-label={`${name} outline${draft ? " over its knitted stitches" : ""}`}
        onPointerMove={onMove} onLostPointerCapture={() => { drag.current = null; }}>
        <defs><pattern id="kn-mm-grid" width="20" height="20" patternUnits="userSpaceOnUse">
          <path d="M0 20V0H20" fill="none" stroke="#d5d2c6" strokeWidth=".6" />
        </pattern></defs>
        <rect x="-182" y="-282" width="364" height="309" fill="url(#kn-mm-grid)" />
        {draft && <path className="kn-outline-stitches" d={draft.stitchPath} />}
        {worst && f && <g className="kn-worst-course">{worst.knitted_mm.map(([l, r]) =>
          <line key={l} x1={l} x2={r} y1={-f.hem_y_mm - worst.y_mm} y2={-f.hem_y_mm - worst.y_mm} />)}</g>}
        <polygon className="kn-picked-outline" points={points.map(([x, y]) => `${x},${-y}`).join(" ")} />
        {points.map(([x, y], i) => <g key={i} className="kn-outline-handle" data-selected={i === selected || undefined}
          onPointerDown={e => {
            if (e.button !== 0 || drag.current) return;
            e.preventDefault();
            e.currentTarget.ownerSVGElement!.setPointerCapture(e.pointerId);
            drag.current = { id: e.pointerId, vertex: i };
            select(i);
          }}>
          <circle cx={x} cy={-y} r="9" fill="transparent" />
          <circle className="kn-visible-handle" cx={x} cy={-y} r={i === selected ? 3.5 : 2.6} />
        </g>)}
      </svg>
      <figcaption>The dashed line follows your outline. {draft && f && <>Each V is a formed stitch. The red line marks course {f.worst_course}.</>}</figcaption>
    </figure>
    <div className="kn-panel">
      <label className="kn-select">Starting shape
        <select value={preset} onChange={e => choose(Number(e.target.value))}>{outlinePresets.map((p, i) =>
          <option key={p.name} value={i}>{p.name}</option>)}</select>
      </label>
      <p className="kn-outline-help">Drag a point, or choose its number and adjust its coordinates. The grid is 20 mm.</p>
      <label className="kn-select">Outline point
        <select value={selected} onChange={e => select(Number(e.target.value))}>{points.map(([x, y], i) =>
          <option key={i} value={i}>{i + 1} ({Number(x.toFixed(1))}, {Number(y.toFixed(1))})</option>)}</select>
      </label>
      {(["Horizontal", "Vertical"] as const).map((label, axis) =>
        <label key={label} className="kn-slider"><span>{label}<b>{Number(points[selected][axis].toFixed(1))} mm</b></span>
          <input type="range" aria-label={`${label} coordinate`} aria-valuetext={`${points[selected][axis]} millimetres`}
            value={points[selected][axis]} min={axis === 0 ? bounds.left : bounds.bottom}
            max={axis === 0 ? bounds.right : bounds.top} onChange={e => {
              const [x, y] = points[selected];
              const v = Number(e.target.value);
              move(selected, axis === 0 ? v : x, axis === 1 ? v : y);
            }} />
        </label>)}
      <button type="button" disabled={points === outlinePresets[preset].points} onClick={() => choose(preset)}>Reset shape</button>
      <div role="status">
        {!fresh && <p className="kn-engine">{active ? "Drafting this outline…" : "Waiting to draft this outline."}</p>}
        {fresh && "error" in fresh && <p className="kn-refused"><b>{fresh.unavailable ? "Outline engine unavailable." : "Outline refused."}</b> {fresh.error}</p>}
        {draft && f && <dl className="kn-outline-metrics">
          <div><dt>Worst edge error</dt><dd>{f.max_edge_error_mm.toFixed(2)} mm</dd></div>
          <div><dt>Edge tolerance</dt><dd>{f.tolerance_mm.toFixed(2)} mm</dd></div>
          <div><dt>Area overlap</dt><dd>{(100 * f.area_overlap).toFixed(1)}%</dd></div>
          <div><dt>Stitches</dt><dd>{draft.stitchCount.toLocaleString("en-GB")}</dd></div>
          <div><dt>Decreases</dt><dd>{f.decreases}</dd></div>
          <div><dt>Edge cast-ons</dt><dd>{f.cast_on_increases}</dd></div>
          <div><dt>Loops to finish by hand</dt><dd>{f.held_loops}</dd></div>
        </dl>}
        {fresh && "draft" in fresh && (fresh.checkError ? <p className="kn-refused"><b>Machine check failed.</b> {fresh.checkError}</p>
          : <p className="kn-engine">{fresh.operations === undefined ? "Checking the stitch graph…" :
            `Hand-knit VM checked ${fresh.operations.toLocaleString("en-GB")} operations.`}</p>)}
      </div>
    </div>
  </div>;
}
