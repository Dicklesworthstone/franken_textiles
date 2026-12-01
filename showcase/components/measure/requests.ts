// The requests the measuring page sends to the engine, in one place for the page and its bake script
// (scripts/bake-measuring-exhibits.ts). Every input here is synthetic: a made-up wearer, the workbench's
// synthetic sleeve photograph, and invented cameras.

export type Program = "zouave_bolero" | "zouave_trousers" | "fez";
export const PROGRAMS: [Program, string][] = [["zouave_bolero", "Bolero"], ["zouave_trousers", "Trousers"], ["fez", "Fez"]];

/** The gate chapter's settings: the wearer, the garment, what the tape read, and how long ago. */
export interface GateSettings {
  program: Program;
  heightCm: number;
  ageMonths: number;
  /** Tape readings in the field's own unit (cm, or degrees for `_deg` fields); absent = not measured. */
  tape: Record<string, number>;
  weeksAgo: number;
}
export const GATE_DEFAULTS: GateSettings = { program: "zouave_bolero", heightCm: 92, ageMonths: 30, tape: {}, weeksAgo: 0 };

/** The date the page treats as today, so a baked view and a live one agree. */
export const TODAY = "2026-12-01";

export function daysBefore(day: string, days: number) {
  const t = new Date(`${day}T00:00:00Z`).getTime() - days * 86400000;
  return new Date(t).toISOString().slice(0, 10);
}

export const fieldsRequest = (s: GateSettings) => ({ program: s.program, stature_cm: s.heightCm, age_months: s.ageMonths, nappies: false });

/** The drafting page's tape body; the engine turns it into a dated `fabric-measurements/1` file. */
export const gateBody = (s: GateSettings) => ({ mode: "tape", stature_cm: s.heightCm, age_months: s.ageMonths, nappies: false, tape: s.tape });

export const gateRequest = (s: GateSettings) => ({ body: gateBody(s), program: s.program, today: TODAY, measuredOn: daysBefore(TODAY, s.weeksAgo * 7) });

// ---- Photo ---------------------------------------------------------------------------------------------

/** The workbench's synthetic photograph: a cut sleeve beside a plain A4 sheet, 1200 x 800 px. */
export const PHOTO_URL = "/workbench/atelier-assets/photo-example-sleeve.jpg";
export const PHOTO_SIZE: [number, number] = [1200, 800];

export interface PhotoSettings { a: [number, number]; b: [number, number]; clickPx: number; depthMm: number }
/** The two chalk crosses on the sleeve. */
export const PHOTO_DEFAULTS: PhotoSettings = { a: [878, 245], b: [878, 525], clickPx: 1, depthMm: 0 };

export const photoRequest = (s: PhotoSettings) => ({
  points: { arm_length: [s.a, s.b] },
  options: { depth_offset_mm: s.depthMm, camera_distance_mm: 1500, click_px: s.clickPx, sheet_level_sigma_deg: 0.5, bootstrap: 200, seed: 0 },
});

// ---- Triangulation -------------------------------------------------------------------------------------

/** Three phones on a 2 m circle around the child, at 0.9 m, each aimed at the landmark. Angles in degrees,
 *  0 = straight in front of the child, positive to the child's left. */
export interface RigSettings { angles: [number, number, number]; moveMm: number; clickPx: number }
export const RIG_DEFAULTS: RigSettings = { angles: [-40, 40, 0], moveMm: 0, clickPx: 1 };
export const RIG = { radiusM: 2, cameraZ: 0.9, landmark: [0, 0, 0.75] as [number, number, number], focalPx: 1400, principal: [960, 540] as [number, number],
  /** When each phone takes its picture: the three photos take one second. */
  timesUs: [0, 500000, 1000000] };
export const PHONES = ["A", "B", "C"] as const;

/** Where the landmark is at time `us` if the child drifts sideways by `moveMm` over the second. */
export function landmarkAt(s: RigSettings, us: number): [number, number, number] {
  const [x, y, z] = RIG.landmark;
  return [x + (s.moveMm / 1000) * (us / 1e6), y, z];
}

export function cameraOf(angleDeg: number) {
  const a = (angleDeg * Math.PI) / 180;
  // The wearer faces -y, so the child's left is +x.
  const center: [number, number, number] = [Math.sin(a) * RIG.radiusM, -Math.cos(a) * RIG.radiusM, RIG.cameraZ];
  // Aimed horizontally at the landmark's vertical line: right, down, forward rows (z up, wearer facing -y).
  const fwd = [-center[0], -center[1], 0], n = Math.hypot(fwd[0], fwd[1]);
  const f: [number, number, number] = [fwd[0] / n, fwd[1] / n, 0];
  const right: [number, number, number] = [f[1], -f[0], 0];
  const down: [number, number, number] = [0, 0, -1];
  return { center, rows: [right, down, f] as [number, number, number][] };
}

export function project(angleDeg: number, p: [number, number, number]): [number, number] {
  const { center, rows } = cameraOf(angleDeg);
  const d = [p[0] - center[0], p[1] - center[1], p[2] - center[2]];
  const c = rows.map(r => r[0] * d[0] + r[1] * d[1] + r[2] * d[2]);
  return [RIG.principal[0] + (RIG.focalPx * c[0]) / c[2], RIG.principal[1] + (RIG.focalPx * c[1]) / c[2]];
}

/** The `ftx-triangulation-input/1` document and its `ftx-click-noise/1` companion. Pixels are exact
 *  projections of where the landmark was when each phone fired; nothing else is perturbed. */
export function rigRequest(s: RigSettings) {
  const observations = s.angles.map((angle, i) => {
    const { center, rows } = cameraOf(angle);
    return {
      frame: { stream: `phone-${PHONES[i]}`, timestamp_us: RIG.timesUs[i] },
      camera: { intrinsics: { focal_px: [RIG.focalPx, RIG.focalPx], principal_px: RIG.principal }, world_to_camera: { rows }, center_m: center },
      pixel_px: project(angle, landmarkAt(s, RIG.timesUs[i])),
      partition: i < 2 ? "fit" : "held_out",
    };
  });
  const input = {
    schema: "ftx-triangulation-input/1",
    metric_scale_source: "Synthetic cameras on a 2 m circle; no real wearer",
    capture: { kind: "synchronized", max_skew_us: 1000000, evidence: "Assumed: the child stays still for the one second the three photos take" },
    observations,
  };
  const noise = {
    schema: "ftx-click-noise/1",
    evidence: "Synthetic: how precisely a person clicks the landmark in each fitting photo; not camera accuracy",
    observations: observations.filter(o => o.partition === "fit").map(o => ({ frame: o.frame, sigma_px: s.clickPx })),
  };
  return { input: JSON.stringify(input), noise: JSON.stringify(noise) };
}
