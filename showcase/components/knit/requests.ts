// The requests the knitting page sends to the engine, in one place for the page and the bake script.
// Field names follow ftx-wasm's `knit_panel_preview_json`, `knit_swatch_json`, `knit_pullover_json` and
// `dye_optimize_json` request structs (crates/ftx-wasm/src/knit.rs).

export type AgeClass = "infant_under3" | "child3_to14" | "adult";

/** The workbench's preview gauge when no washed swatch is chosen: 22 stitches and 30 rows per 100 mm. */
export const PREVIEW_GAUGE = { wales_per_100mm: 22.0, courses_per_100mm: 30.0, needle_pitch_mm: 25.4 / 7.0, yarn_tex: 200.0, relaxed_after_wash: false };

export interface PanelSettings {
  age: AgeClass;
  hem: number;
  chest: number;
  length: number;
  armhole: number;
  neckWidth: number;
  neckDrop: number;
  rib: number;
  shortRows: number;
  drawstring: boolean;
}

export const DEFAULT_PANEL: PanelSettings = {
  age: "child3_to14", hem: 250, chest: 280, length: 300, armhole: 110, neckWidth: 110, neckDrop: 45, rib: 6, shortRows: 2, drawstring: false,
};

export function panelRequest(p: PanelSettings) {
  return {
    machine: "kniterate-7e",
    gauge: PREVIEW_GAUGE,
    shoulder_short_row_pairs: p.neckWidth > 0 ? p.shortRows : 0,
    connected_increases: true,
    panel: {
      name: "front_panel",
      wearer_age_class: p.age,
      hem_width_mm: p.hem,
      chest_width_mm: p.chest,
      length_mm: p.length,
      armhole_depth_mm: p.armhole,
      armhole_inset_total_mm: 30,
      neck_width_mm: p.neckWidth,
      neck_depth_mm: p.neckWidth > 0 ? p.neckDrop : 0,
      rib_hem_courses: p.rib,
      cam_setting: 7.0,
      yarn_id: "merino-200tex",
      carrier_id: "1",
      has_hood_or_neck_drawstring: p.drawstring,
    },
  };
}

export interface SwatchSettings { machine: string; needles: number; coursesPerZone: number; cams: number[] }
export const DEFAULT_SWATCH: SwatchSettings = { machine: "kniterate-7e", needles: 24, coursesPerZone: 8, cams: [5, 7, 9] };

export function swatchRequest(s: SwatchSettings) {
  return { machine: s.machine, yarn_id: "merino-200tex", needles: s.needles, courses_per_zone: s.coursesPerZone, cam_settings: s.cams };
}

export interface PulloverSettings { chest: number; length: number; sleeve: number }
export const DEFAULT_PULLOVER: PulloverSettings = { chest: 560, length: 320, sleeve: 240 };

export function pulloverRequest(p: PulloverSettings) {
  return {
    machine: "hand-knit",
    spec: {
      name: "pullover",
      wearer_age_class: "child3_to14",
      chest_girth_mm: p.chest,
      hem_girth_mm: Math.round(p.chest * 0.93),
      body_length_mm: p.length,
      armhole_depth_mm: Math.round(p.length * 0.375),
      sleeve_length_mm: p.sleeve,
      cuff_girth_mm: 150,
      neck_width_mm: 120,
      // A front neckline deeper than the back's, as a pullover has (both 0 drew front and back as the same rectangle).
      front_neck_depth_mm: 45.0,
      back_neck_depth_mm: 15.0,
      body_rib_courses: 0,
      cuff_rib_courses: 0,
      cam_setting: 7.0,
      yarn_id: "merino-200tex",
      carrier_id: "1",
      max_seam_length_mismatch_mm: 6.0,
      has_hood_or_neck_drawstring: false,
    },
    gauge: { wales_per_100mm: 20.0, courses_per_100mm: 25.0, needle_pitch_mm: 4.0, yarn_tex: 180.0, thickness_mm: 2.0, relaxed_after_wash: true },
  };
}

export interface DyeSettings { motif: "stripes" | "ombre" | "checks" | "heart"; circular: boolean; rows: number; cols: number; eps: number }
export const DYE_DEFAULTS: DyeSettings = { motif: "stripes", circular: true, rows: 24, cols: 24, eps: 0.002 };

export function dyeRequest(d: DyeSettings, target: [number, number, number][]) {
  return {
    machine: "piezo-cmyk",
    wearer_age_class: "calibration_swatch_only",
    // The workbench's automatic choice for a picture without a stitch map: stripes for banded motifs,
    // planned pooling otherwise.
    regime: d.motif === "stripes" || d.motif === "ombre" ? "regime1_a_stripes" : "regime1_b_circular_pooling",
    width: d.cols,
    height: d.rows,
    srgb_u8: target,
    grid: [d.rows, d.cols],
    is_circular: d.circular,
    drift_eps: d.eps,
    drift_sigma_eta: 0.01,
    wick_mm: 1.5,
    max_iters: 18,
    transport_model: { model: "gaussian_capillary" },
  };
}
