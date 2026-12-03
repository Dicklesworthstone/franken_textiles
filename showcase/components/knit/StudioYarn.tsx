"use client";

import { PREVIEW_GAUGE } from "./requests";

export type StudioGauge = typeof PREVIEW_GAUGE;
export interface StudioYarnOptions { skein_length_m: number; skein_weight_g: number; waste_factor_pct: number }
export const DEFAULT_STUDIO_YARN: StudioYarnOptions = { skein_length_m: 250, skein_weight_g: 50, waste_factor_pct: 10 };
export const STUDIO_MACHINES = [
  { id: "hand-knit", name: "Hand knitting" },
  { id: "kniterate-7e", name: "Kniterate 7E" },
  { id: "brother-kh930-ayab", name: "Brother KH930 (AYAB)" },
  { id: "brother-kh270-ayab", name: "Brother KH270 (AYAB)" },
  { id: "generic-vbed-12e", name: "Generic V-bed 12E" },
  { id: "generic-slider-12e", name: "Generic slider-bed 12E" },
] as const;
export type StudioMachine = typeof STUDIO_MACHINES[number]["id"];

/** Local input checks only; drafting and every estimate remain the Rust engine's responsibility. */
export function studioYarnError(gauge: StudioGauge, yarn: StudioYarnOptions): string | null {
  for (const [label, value] of [["Stitches per 10 cm", gauge.wales_per_100mm], ["Rows per 10 cm", gauge.courses_per_100mm],
    ["Metres per skein", yarn.skein_length_m], ["Grams per skein", yarn.skein_weight_g]] as const) {
    if (!Number.isFinite(value) || value <= 0) return `${label} must be a finite number greater than zero.`;
  }
  if (!Number.isFinite(gauge.yarn_tex) || gauge.yarn_tex <= 0) return "The yarn label gives an unsupported linear density.";
  if (!Number.isFinite(yarn.waste_factor_pct) || yarn.waste_factor_pct < 0 || yarn.waste_factor_pct > 100) {
    return "The extra yarn allowance must be between 0 and 100 percent.";
  }
  return null;
}

export function StudioYarnControls({ gauge, yarn, onChange, onKnit }: {
  gauge: StudioGauge; yarn: StudioYarnOptions;
  onChange: (gauge: StudioGauge, yarn: StudioYarnOptions) => void; onKnit: () => void;
}) {
  const number = (label: string, value: number, update: (value: number) => void, min: number, max?: number) =>
    <label>{label}<input type="number" aria-label={label} min={min} max={max} step="any"
      value={Number.isFinite(value) ? value : ""} onChange={e => update(e.target.valueAsNumber)} /></label>;
  const changeYarn = (next: StudioYarnOptions) => onChange({ ...gauge, yarn_tex: 1000 * next.skein_weight_g / next.skein_length_m }, next);
  return <fieldset className="ks-measures ks-yarn-controls">
    <legend>Your gauge and yarn</legend>
    <p>The starting values are an example. Enter your swatch gauge and the length and weight on your yarn label.
      The outline keeps its dimensions while the engine chooses whole stitches and rows.</p>
    <div className="ks-number-grid">
      {number("Stitches per 10 cm", gauge.wales_per_100mm, n => onChange({ ...gauge, wales_per_100mm: n }, yarn), 0)}
      {number("Rows per 10 cm", gauge.courses_per_100mm, n => onChange({ ...gauge, courses_per_100mm: n }, yarn), 0)}
      {number("Metres per skein", yarn.skein_length_m, n => changeYarn({ ...yarn, skein_length_m: n }), 0)}
      {number("Grams per skein", yarn.skein_weight_g, n => changeYarn({ ...yarn, skein_weight_g: n }), 0)}
      {number("Extra yarn allowance (%)", yarn.waste_factor_pct, n => changeYarn({ ...yarn, waste_factor_pct: n }), 0, 100)}
    </div>
    <label className="ks-washed"><input type="checkbox" checked={gauge.relaxed_after_wash}
      onChange={e => onChange({ ...gauge, relaxed_after_wash: e.target.checked }, yarn)} /> I measured this gauge after washing and blocking.</label>
    <button type="button" onClick={onKnit} disabled={!!studioYarnError(gauge, yarn)}>Knit with this gauge</button>
  </fieldset>;
}

export interface StudioInspection {
  pattern_sha256: string;
  total_stitches: number;
  yarn_bom: {
    total_yarn_m?: number; total_with_waste_m?: number; total_weight_g?: number; total_skeins?: number; waste_factor_pct: number;
    entries: { carrier_id: string; yarn_id: string; estimate_basis: string }[];
  };
  machine_compatibility: {
    machine_id: string; machine_name: string; backend_kind: string; blockers: string[]; advisories: string[];
    hardware_compatible: boolean; bed_utilization_pct: number;
    estimated_time?: { software_estimate_only: boolean; total_min: number };
  }[];
}

/** All rows describe the same unmodified document; passing these checks is not permission to run hardware. */
export function StudioMachineComparison({ report }: { report: StudioInspection }) {
  return <section className="ks-verdict ks-machine-comparison" aria-label="This shape across machines" data-pattern={report.pattern_sha256}>
    <b>The same shape across machines</b>
    <p>Each target checks this exact stitch graph and its existing evidence. Your gauge, yarn and stitches stay as drawn.</p>
    {report.machine_compatibility.map(row => <details key={row.machine_id} data-machine={row.machine_id}
      data-compatible={row.hardware_compatible}>
      <summary><span>{row.machine_name}</span><strong>{row.hardware_compatible ? "Software checks passed" : "Blocked"}</strong></summary>
      <p>Bed use: {fmtMachine(row.bed_utilization_pct)}%. {row.estimated_time
        ? `Scheduled machine time: ${fmtMachine(row.estimated_time.total_min)} minutes (software estimate).`
        : row.backend_kind === "hand_knit_chart" ? "Hand knitting time is unavailable; it depends on the knitter."
          : "Scheduled machine time is unavailable because this source did not complete target compilation."}</p>
      {!!row.blockers.length && <ul aria-label={`${row.machine_name} blockers`}>{row.blockers.map((reason, i) => <li key={i}>{reason}</li>)}</ul>}
      {row.advisories.map((note, i) => <p key={i}>{note}</p>)}
    </details>)}
    <p>Software checks do not authorize hardware execution or establish physical knitting or wearer fit.
      Production targets require their measured swatch and material evidence in the <a href="/workbench/knit.html">knitting workbench</a>.</p>
  </section>;
}
const fmtMachine = (n: number) => n.toLocaleString("en-GB", { maximumFractionDigits: 1 });

/** Displays the canonical inspection receipt without recomputing yarn, weight, skeins or timing in JavaScript. */
export function StudioYarnEstimate({ report }: { report: StudioInspection }) {
  const bom = report.yarn_bom;
  const hand = report.machine_compatibility.find(row => row.backend_kind === "hand_knit_chart");
  const amount = (n: number | undefined, unit: string) => n === undefined ? "Unavailable" : `${n.toLocaleString("en-GB", { maximumFractionDigits: 1 })}${unit}`;
  return <section className="ks-verdict ks-yarn-estimate" aria-label="Yarn and time estimates" data-pattern={report.pattern_sha256}>
    <b>Yarn estimates for this shape</b>
    <dl>
      <div><dt>Yarn in stitches</dt><dd>{amount(bom.total_yarn_m, " m")}</dd></div>
      <div><dt>With {bom.waste_factor_pct}% allowance</dt><dd>{amount(bom.total_with_waste_m, " m")}</dd></div>
      <div><dt>Weight with allowance</dt><dd>{amount(bom.total_weight_g, " g")}</dd></div>
      <div><dt>Whole skeins</dt><dd>{amount(bom.total_skeins, "")}<small>rounded separately for each yarn supply</small></dd></div>
      <div><dt>Hand knitting time</dt><dd>Unavailable<small>depends on the knitter and finishing work</small></dd></div>
    </dl>
    <p>Length basis: {[...new Set(bom.entries.map(entry => entry.estimate_basis.replaceAll("_", " ")))].join("; ") || "unavailable"}.
      Weight uses the yarn label you entered. The engine does not infer human hand-knitting time from machine carriage motion.</p>
    {!!hand?.blockers.length && <p>{hand.blockers.join(" ")}</p>}
    {!!hand?.advisories.length && <p>{hand.advisories.join(" ")}</p>}
    {!hand && <p>The engine did not supply a hand-knitting inspection for this document.</p>}
  </section>;
}
