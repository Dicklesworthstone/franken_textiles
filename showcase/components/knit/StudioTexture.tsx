"use client";

import { useRef, type Dispatch, type SetStateAction } from "react";
import { SHAPE_TEXTURE_KINDS, type ShapeTexture } from "./shapeSession.mjs";

export type StudioTextureState = ShapeTexture;
export const DEFAULT_STUDIO_TEXTURE: StudioTextureState = {
  kind: "stockinette",
  motif_rows: [".#...#..", "#.#.#.#.", ".#...#..", "...#...#", "..#.#.#.", "...#...#", ".#...#..", "#.#.#.#."],
  trap_long_floats: false,
};
const LABELS: Record<string, string> = {
  stockinette: "Plain stockinette", garter: "Garter", seed: "Seed stitch", double_moss: "Double moss",
  rib_1x1: "1 × 1 rib", rib_2x2: "2 × 2 rib", basketweave: "Basketweave", horizontal_stripes: "Two-row colour stripes",
  stranded_fair_isle: "Paint two-colour Fair Isle",
};

/** Only authored inputs; the shared Rust overlay decides which stitches and floats are possible. */
export function studioTextureRequest(state: StudioTextureState, secondaryCarrier = "6") {
  if (state.kind === "stockinette") return null;
  if (state.kind === "basketweave") return { kind: state.kind, block_wales: 4, block_courses: 4 };
  if (state.kind === "horizontal_stripes") return {
    kind: state.kind, secondary_carrier: secondaryCarrier, secondary_yarn_id: "studio-contrast-yarn",
    primary_courses: 2, secondary_courses: 2,
  };
  if (state.kind === "stranded_fair_isle") return {
    kind: state.kind, secondary_carrier: secondaryCarrier, secondary_yarn_id: "studio-contrast-yarn",
    motif_rows: state.motif_rows, tile_wales: true, tile_courses: true, trap_long_floats: state.trap_long_floats,
  };
  return { kind: state.kind };
}

/** Keep omitted course limits absent so the Rust engine chooses its structural defaults. */
export function studioTextureZone(state: StudioTextureState) {
  if (state.kind === "stockinette" || (state.start_course === undefined && state.end_course === undefined)) return undefined;
  return {
    ...(state.start_course === undefined ? {} : { start_course: state.start_course }),
    ...(state.end_course === undefined ? {} : { end_course: state.end_course }),
  };
}

/** Invalid authored ranges must clear old results before any request is sent. */
export function studioTextureError(state: StudioTextureState): string | null {
  for (const [key, label] of [["start_course", "First textured course"], ["end_course", "Last textured course"]] as const) {
    const course = state[key];
    if (course !== undefined && (!Number.isInteger(course) || course < 1 || course > 4294967295)) {
      return `${label} must be a whole number between 1 and 4294967295, or left blank.`;
    }
  }
  if (state.start_course !== undefined && state.end_course !== undefined && state.start_course > state.end_course) {
    return "First textured course cannot be after the last textured course.";
  }
  return null;
}

export interface StudioTextureReport {
  texture_name: string; modified_stitches: number; preserved_structural_stitches: number;
  trapped_float_cells: number; max_float_mm: number;
  float_warnings: { course: number; carrier_id: string; span_stitches: number; span_mm: number; exceeds_child_cap: boolean }[];
  notes: string[];
}

export function StudioTextureControls({ value, onChange }: {
  value: StudioTextureState; onChange: Dispatch<SetStateAction<StudioTextureState>>;
}) {
  const brush = useRef<string | null>(null);
  const paint = (row: number, col: number, color: string) => onChange(current => ({ ...current,
    motif_rows: current.motif_rows.map((line, r) => r === row ? line.slice(0, col) + color + line.slice(col + 1) : line),
  }));
  const courseLimit = (key: "start_course" | "end_course", raw: string, course: number) => onChange(current => {
    const next = { ...current };
    if (raw === "") delete next[key]; else next[key] = course;
    return next;
  });
  return <fieldset className="ks-measures ks-texture-controls">
    <legend>Stitch texture and colour</legend>
    <label>Texture<select aria-label="Shape stitch texture" value={value.kind}
      onChange={e => { const kind = e.target.value; onChange(current => ({ ...current, kind })); }}>
      {SHAPE_TEXTURE_KINDS.map(kind => <option key={kind} value={kind}>{LABELS[kind]}</option>)}
    </select></label>
    <p>The engine keeps the outline and gauge. Its default range preserves the rib hem; shaping stitches and separately knitted shoulders retain their structural roles.</p>
    {(value.kind !== "stockinette" || value.start_course !== undefined || value.end_course !== undefined) && <>
      <div className="ks-number-grid ks-course-range">
        <label>First textured course<input type="number" aria-label="First textured course" min="1" max="4294967295" step="1"
          placeholder="Automatic" value={Number.isFinite(value.start_course) ? value.start_course : ""}
          onChange={e => courseLimit("start_course", e.target.value, e.target.valueAsNumber)} /></label>
        <label>Last textured course<input type="number" aria-label="Last textured course" min="1" max="4294967295" step="1"
          placeholder="Automatic" value={Number.isFinite(value.end_course) ? value.end_course : ""}
          onChange={e => courseLimit("end_course", e.target.value, e.target.valueAsNumber)} /></label>
      </div>
      <p>Limit the texture to these courses. Leave either box empty for the engine’s default range.</p>
    </>}
    {value.kind === "horizontal_stripes" && <p>Alternate two rows of each colour. Both yarns use the gauge above.
      On a divided hem, stripes begin after the two lower sections join; those sections keep their original yarn.
      If the machine check refuses a yarn return between stripes, shorten the textured range.</p>}
    {value.kind === "stranded_fair_isle" && <>
      <p>Paint this repeating 8 × 8 motif. Row 1 is at the bottom. Both colours use the gauge and yarn label above.
        The contrast colour ends before split shoulders.</p>
      <div className="ks-motif-grid" role="group" aria-label="Paint repeating motif"
        onPointerUp={() => { brush.current = null; }} onPointerCancel={() => { brush.current = null; }}
        onPointerLeave={() => { brush.current = null; }}>
        {[...value.motif_rows].reverse().flatMap((line, top) => [...line].map((cell, col) => {
          const row = 7 - top;
          return <button type="button" key={`${row}-${col}`} aria-label={`Motif row ${row + 1}, stitch ${col + 1}`}
            aria-pressed={cell === "#"} title={`Row ${row + 1}, stitch ${col + 1}: ${cell === "#" ? "contrast" : "main"} yarn`}
            onPointerDown={e => { if (e.button !== 0) return; brush.current = cell === "#" ? "." : "#"; paint(row, col, brush.current); }}
            onPointerEnter={e => { if (e.buttons === 1 && brush.current !== null) paint(row, col, brush.current); }}
            onClick={e => { if (e.detail === 0) paint(row, col, cell === "#" ? "." : "#"); }} />;
        }))}
      </div>
      <button type="button" className="ks-motif-reset" onClick={() => onChange(current => ({ ...current, motif_rows: [...DEFAULT_STUDIO_TEXTURE.motif_rows] }))}>Reset motif</button>
      <label className="ks-washed"><input type="checkbox" aria-label="Trap long motif floats" checked={value.trap_long_floats}
        onChange={e => { const trap_long_floats = e.target.checked; onChange(current => ({ ...current, trap_long_floats })); }} /> Let the engine add contrast dots to trap long floats.</label>
      <p>Untrapped floats are shown on the shape. The machine check can refuse the export; trapping changes the painted motif and reports every changed cell.</p>
    </>}
  </fieldset>;
}
