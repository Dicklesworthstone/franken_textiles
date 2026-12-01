// The knitting page's shape studio: each preset is a handful of named handles (millimetres, y up from the hem) and
// a function that draws the outline through them. Symmetric presets mirror every handle across x = 0, so the reader
// drags one side and the other follows. The engine (knit_outline_json) knits whatever outline comes out; nothing here
// decides what is knittable.

import { edgePoints, type Piece } from "../alter/operations";

export type Pt = [number, number];
export interface Handle { key: string; label: string; at: Pt; min: Pt; max: Pt }
/** A garment measurement read from and written to the handles (mm); `knittedMeasure` reads it off a knitted result. */
export interface Measure {
  key: string; label: string; min: number; max: number;
  get: (h: Record<string, Pt>) => number;
  set: (h: Record<string, Pt>, v: number) => Record<string, Pt>;
}
/** One course of a knitted result: its height (outline coordinates) and knitted stretches. */
export interface KnitRow { y: number; knitted: [number, number][] }
export interface Preset {
  id: string;
  name: string;
  says: string;
  handles: Handle[];
  outline: (h: Record<string, Pt>) => Pt[];
  rib: number;
  measures?: Measure[];
}

const span = (r?: KnitRow) => r && r.knitted.length ? r.knitted[r.knitted.length - 1][1] - r.knitted[0][0] : null;
const shift = (h: Record<string, Pt>, keys: string[], dy: number) =>
  Object.fromEntries(Object.entries(h).map(([k, p]) => [k, keys.includes(k) ? [p[0], p[1] + dy] as Pt : p]));
/** A wider or narrower shoulder keeps its angle (a pattern-maker's shoulder slope, here the angle `before` had), not
 *  its drop: the shoulder tip moves down or up, and the underarm with it so the armhole depth stays. A flat shoulder
 *  is beyond what decreases can follow, so holding the drop while widening would turn a knittable shape into one the
 *  engine refuses. */
function keepSlope(before: Record<string, Pt>, after: Record<string, Pt>): Record<string, Pt> {
  const run0 = Math.max(1, before.tip[0] - before.neck[0]), drop0 = before.neck[1] - before.tip[1];
  const run = Math.max(1, after.tip[0] - after.neck[0]), tipY = after.neck[1] - drop0 * run / run0;
  const dy = tipY - after.tip[1];
  return { ...after, tip: [after.tip[0], tipY], arm: [after.arm[0], after.arm[1] + dy] };
}

/** The measurements of a set-in-sleeve front (the bodice presets' handles: hem, arm, tip, neck, low). */
const BODICE_MEASURES: Measure[] = [
  { key: "hem", label: "Hem width", min: 120, max: 460, get: h => 2 * h.hem[0], set: (h, v) => ({ ...h, hem: [v / 2, h.hem[1]] }) },
  { key: "chest", label: "Chest width, at the underarm", min: 140, max: 480, get: h => 2 * h.arm[0], set: (h, v) => ({ ...h, arm: [v / 2, h.arm[1]] }) },
  { key: "length", label: "Length, hem to neck point", min: 180, max: 460, get: h => h.neck[1],
    set: (h, v) => shift(h, ["arm", "tip", "neck", "low"], v - h.neck[1]) },
  { key: "armhole", label: "Armhole depth", min: 70, max: 200, get: h => h.tip[1] - h.arm[1], set: (h, v) => ({ ...h, arm: [h.arm[0], h.tip[1] - v] }) },
  { key: "shoulders", label: "Across the shoulders", min: 120, max: 420, get: h => 2 * h.tip[0], set: (h, v) => keepSlope(h, { ...h, tip: [v / 2, h.tip[1]] }) },
  { key: "neck", label: "Neck width", min: 50, max: 240, get: h => 2 * h.neck[0], set: (h, v) => keepSlope(h, { ...h, neck: [v / 2, h.neck[1]] }) },
  { key: "drop", label: "Neck depth", min: 10, max: 220, get: h => h.neck[1] - h.low[1], set: (h, v) => ({ ...h, low: [0, h.neck[1] - v] }) },
];

/** Ease added to the chest and hip girths: the middle of the 50–100 mm the Craft Yarn Council calls a classic fit. */
export const CLASSIC_EASE_MM = 75;

/** One front-panel measurement taken from body tape values, with how it was reached. */
export interface FromTape { key: string; value: number; how: string }

/** The sweater front's measurements from a body's tape values (mm, keyed as the fitting page's chart): half of each
 *  girth plus ease, since a front is half the sweater's width. In the order they are applied to the handles (length
 *  first: it moves everything above the hem). Every addition other than the ease is a stated choice, not a body
 *  measurement. */
export function bodiceFromTape(t: Record<string, number>): FromTape[] {
  const r = (n: number) => Math.round(n), neckW = t.neck_base / Math.PI, girth = Math.max(t.chest, t.hip);
  const widest = t.hip > t.chest ? "hip" : "chest";
  return [
    { key: "length", value: t.back_neck_to_waist + 100, how: `back neck to waist ${r(t.back_neck_to_waist)} + 100 below the waist` },
    { key: "hem", value: (girth + CLASSIC_EASE_MM) / 2, how: `(${widest} ${r(girth)} + ${CLASSIC_EASE_MM} ease) / 2` },
    { key: "chest", value: (t.chest + CLASSIC_EASE_MM) / 2, how: `(chest ${r(t.chest)} + ${CLASSIC_EASE_MM} ease) / 2` },
    { key: "shoulders", value: neckW + 2 * t.shoulder_length, how: `neck base ${r(t.neck_base)} / π + 2 × shoulder ${r(t.shoulder_length)}` },
    { key: "neck", value: neckW + 30, how: `neck base ${r(t.neck_base)} / π + 30` },
    { key: "armhole", value: (t.upper_arm + 50) / 2, how: `(upper arm ${r(t.upper_arm)} + 50) / 2` },
    { key: "drop", value: 45, how: "a choice, as the pullover below" },
  ];
}

/** Apply measurements to a preset's opening handles, in order. A value outside a slider's range is not applied
 *  (never pulled to the range's end) and is returned in `outside`. */
export function applyMeasures(p: Preset, values: FromTape[]): { handles: Record<string, Pt>; outside: string[] } {
  let h = startHandles(p);
  const outside: string[] = [];
  for (const v of values) {
    const m = p.measures?.find(x => x.key === v.key);
    if (!m) continue;
    if (v.value < m.min || v.value > m.max) { outside.push(m.label); continue; }
    h = m.set(h, v.value);
  }
  return { handles: h, outside };
}

/** A measurement read off a knitted result. Widths are the knitted stretches' outer span at the course whose middle is
 *  nearest the asked height; the length is the knitting's top; the neck depth runs from the course where the
 *  knitting divides into two shoulders up to that top; the neck width is the gap between the shoulders at the top. */
export function knittedMeasure(key: string, h: Record<string, Pt>, rows: KnitRow[], top: number, pitch: number, courseH: number): number | null {
  const at = (y: number) => rows.reduce<KnitRow | undefined>((best, r) => !best || Math.abs(r.y - y) < Math.abs(best.y - y) ? r : best, undefined);
  switch (key) {
    case "hem": return span(rows[0]);
    case "chest": return span(at(h.arm[1]));
    case "length": return top;
    case "shoulders": return span(at(h.tip[1] - courseH));
    case "armhole": {
      // From the top of the last course still as wide as the chest (within a stitch) to the shoulder tip's height.
      const chest = span(at(h.arm[1])) ?? 0;
      const under = rows.filter(r => r.y <= h.tip[1] && (span(r) ?? 0) >= chest - pitch).pop();
      return under ? h.tip[1] - (under.y + courseH / 2) : null;
    }
    case "neck": { const r = rows[rows.length - 1]; return r && r.knitted.length === 2 ? r.knitted[1][0] - r.knitted[0][1] : null; }
    case "drop": { const split = rows.find(r => r.knitted.length === 2); return split ? top - (split.y - courseH / 2) : null; }
    default: return null;
  }
}

const N = 14;
/** Height (mm) the hem rises straight before the sides turn: above an 8-course rib at the page's 30 courses per 100 mm. */
const RIB_RISE = 30;
/** Quadratic Bezier from a through control c to b, `n` points after a. */
function quad(a: Pt, c: Pt, b: Pt, n = N): Pt[] {
  const out: Pt[] = [];
  for (let i = 1; i <= n; i++) {
    const t = i / n, u = 1 - t;
    out.push([u * u * a[0] + 2 * u * t * c[0] + t * t * b[0], u * u * a[1] + 2 * u * t * c[1] + t * t * b[1]]);
  }
  return out;
}
/** Half an ellipse from (x, y) down through (0, y - depth) to (-x, y). */
function scoop(x: number, y: number, depth: number, n = 18): Pt[] {
  const out: Pt[] = [];
  for (let i = 1; i < n; i++) {
    const t = (i / n) * Math.PI;
    out.push([x * Math.cos(t), y - depth * Math.sin(t)]);
  }
  return out;
}
/** The right half (from the hem's right corner up, ending on x = 0 or at the right neck point), mirrored. */
function mirrored(right: Pt[], middle: Pt[] = []): Pt[] {
  const left = right.slice().reverse().map(([x, y]) => [-x, y] as Pt);
  return [...right, ...middle, ...left];
}
const handle = (key: string, label: string, at: Pt, min: Pt, max: Pt): Handle => ({ key, label, at, min, max });

/** A set-in-sleeve front: hem, sides to the underarm, a curved armhole, a sloped shoulder, then the neckline. */
function bodice(h: Record<string, Pt>, neck: (n: Pt, d: Pt) => Pt[]): Pt[] {
  const [hem, arm, tip, nk, low] = [h.hem, h.arm, h.tip, h.neck, h.low];
  // The hem rises straight for a rib's height (a rib is knitted straight) before the side turns.
  const right: Pt[] = [hem, [hem[0], RIB_RISE], arm, ...quad(arm, [tip[0] + 4, arm[1] + (tip[1] - arm[1]) * 0.35], tip), nk];
  return mirrored(right, neck(nk, low));
}

export const PRESETS: Preset[] = [
  {
    id: "scoop", name: "Sweater front", says: "Set-in armholes, sloped shoulders and a scoop neck: a child's sweater front.",
    measures: BODICE_MEASURES,
    rib: 6,
    handles: [
      handle("hem", "Hem corner", [150, 0], [60, 0], [230, 0]),
      handle("arm", "Underarm", [160, 210], [70, 90], [240, 300]),
      handle("tip", "Shoulder tip", [125, 307], [60, 150], [210, 420]),
      handle("neck", "Neck point", [55, 335], [25, 160], [120, 440]),
      handle("low", "Neck depth", [0, 280], [0, 120], [0, 430]),
    ],
    outline: h => bodice(h, (nk, low) => scoop(nk[0], nk[1], nk[1] - low[1])),
  },
  {
    id: "vneck", name: "V-neck", says: "The same front with the neckline cut straight down to a point.",
    measures: BODICE_MEASURES,
    rib: 6,
    handles: [
      handle("hem", "Hem corner", [150, 0], [60, 0], [230, 0]),
      handle("arm", "Underarm", [160, 210], [70, 90], [240, 300]),
      handle("tip", "Shoulder tip", [125, 307], [60, 150], [210, 420]),
      handle("neck", "Neck point", [55, 335], [25, 160], [120, 440]),
      handle("low", "Point of the V", [0, 240], [0, 120], [0, 430]),
    ],
    outline: h => bodice(h, (nk, low) => [...quad(nk, [(nk[0] + low[0]) / 2, (nk[1] + low[1]) / 2], [0, low[1]], 8), ...quad([0, low[1]], [-(nk[0] + low[0]) / 2, (nk[1] + low[1]) / 2], [-nk[0], nk[1]], 8).slice(0, -1)]),
  },
  {
    id: "aline", name: "A-line", says: "Wide at the hem, narrowing to the chest.",
    measures: BODICE_MEASURES,
    rib: 0,
    handles: [
      handle("hem", "Hem corner", [220, 0], [80, 0], [260, 0]),
      handle("arm", "Underarm", [130, 260], [60, 120], [240, 330]),
      handle("tip", "Shoulder tip", [105, 350], [50, 180], [200, 440]),
      handle("neck", "Neck point", [50, 372], [25, 190], [110, 450]),
      handle("low", "Neck depth", [0, 330], [0, 150], [0, 440]),
    ],
    outline: h => bodice(h, (nk, low) => scoop(nk[0], nk[1], nk[1] - low[1])),
  },
  {
    id: "raglan", name: "Raglan front", says: "No shoulder seam: straight raglan lines run from the underarm to the neck.",
    rib: 6,
    handles: [
      handle("hem", "Hem corner", [150, 0], [60, 0], [230, 0]),
      handle("arm", "Underarm", [158, 200], [70, 90], [240, 300]),
      handle("neck", "Neck point", [60, 330], [25, 160], [130, 440]),
      handle("low", "Neck depth", [0, 290], [0, 120], [0, 430]),
    ],
    outline: h => mirrored([h.hem, [h.hem[0], RIB_RISE], h.arm, h.neck], scoop(h.neck[0], h.neck[1], h.neck[1] - h.low[1])),
  },
  {
    id: "sleeve", name: "Sleeve", says: "Cuff, a widening underarm seam and a rounded cap to set into the armhole.",
    rib: 8,
    handles: [
      handle("cuff", "Cuff", [70, 0], [35, 0], [130, 0]),
      handle("arm", "Underarm", [125, 250], [60, 120], [200, 360]),
      handle("cap", "Cap height", [0, 340], [0, 180], [0, 460]),
    ],
    outline: h => {
      const { cuff, arm, cap } = h;
      const right: Pt[] = [cuff, [cuff[0], RIB_RISE], arm, ...quad(arm, [arm[0] * 0.75, arm[1] + (cap[1] - arm[1]) * 0.9], [arm[0] * 0.28, cap[1] - 3])];
      return mirrored(right);
    },
  },
  {
    id: "heart", name: "Heart", says: "Two lobes are two stretches of fabric: the engine knits them as two shoulders, each on its own yarn.",
    rib: 0,
    handles: [
      handle("tip", "Point (cut one stitch wide)", [6, 0], [4, 0], [30, 0]),
      handle("side", "Widest point", [150, 190], [80, 80], [220, 300]),
      handle("top", "Lobe top", [80, 300], [40, 160], [170, 420]),
      handle("cleft", "Cleft", [0, 245], [0, 120], [0, 400]),
    ],
    outline: h => {
      const { tip, side, top, cleft } = h;
      const right: Pt[] = [tip, ...quad(tip, [side[0] * 0.9, side[1] * 0.35], side),
        ...quad(side, [side[0] * 1.02, top[1] - 10], top), ...quad(top, [Math.max(12, top[0] * 0.25), top[1] + 4], [3, cleft[1]], 10)];
      return mirrored(right);
    },
  },
  {
    id: "crown", name: "Crown", says: "Three points are three stretches in one course. A flat panel has two yarns for its two shoulders, so the engine refuses it, and says why.",
    rib: 0,
    handles: [
      handle("base", "Base corner", [150, 0], [80, 0], [220, 0]),
      handle("band", "Band top", [150, 120], [80, 60], [220, 200]),
      handle("point", "Side point", [140, 220], [70, 140], [220, 320]),
      handle("mid", "Middle point", [0, 240], [0, 140], [0, 340]),
    ],
    outline: h => {
      const { base, band, point, mid } = h;
      const v = band[1] + 10;
      const right: Pt[] = [base, band, point, [point[0] * 0.55, v], [16, mid[1]]];
      return mirrored(right);
    },
  },
];

export const presetOf = (id: string) => PRESETS.find(p => p.id === id)!;

/** Ramer-Douglas-Peucker: the fewest points within `eps` mm of a hand-drawn stroke. */
export function simplify(pts: Pt[], eps: number): Pt[] {
  if (pts.length < 3) return pts.slice();
  const [a, b] = [pts[0], pts[pts.length - 1]];
  const dx = b[0] - a[0], dy = b[1] - a[1], len = Math.hypot(dx, dy) || 1;
  let far = 0, at = 0;
  for (let i = 1; i < pts.length - 1; i++) {
    const d = Math.abs((pts[i][0] - a[0]) * dy - (pts[i][1] - a[1]) * dx) / len;
    if (d > far) { far = d; at = i; }
  }
  if (far <= eps) return [a, b];
  return [...simplify(pts.slice(0, at + 1), eps).slice(0, -1), ...simplify(pts.slice(at), eps)];
}

/** A finished hand-drawn stroke as an outline: smoothed, simplified, without the closing repeat. */
export function strokeOutline(stroke: Pt[]): Pt[] | null {
  if (stroke.length < 6) return null;
  // A hand wobbles, but a drawn corner is meant. Resample the closed stroke every millimetre, average each point over
  // the 2 mm either side of it (so a tremor goes and a star keeps its points), then keep the fewest points within
  // 1.5 mm. A window counted in points instead of millimetres rounded a sparsely sampled star into a blob.
  const loop = [...stroke, stroke[0]];
  const even: Pt[] = [];
  for (let i = 1; i < loop.length; i++) {
    const [a, b] = [loop[i - 1], loop[i]], len = Math.hypot(b[0] - a[0], b[1] - a[1]);
    for (let s = 0; s < len; s += 1) even.push([a[0] + (b[0] - a[0]) * s / len, a[1] + (b[1] - a[1]) * s / len]);
  }
  const n = even.length, k = 2;
  if (n < 6) return null;
  const smooth = even.map((_, i) => {
    let x = 0, y = 0;
    for (let j = -k; j <= k; j++) { const p = even[(i + j + n) % n]; x += p[0]; y += p[1]; }
    return [x / (2 * k + 1), y / (2 * k + 1)] as Pt;
  });
  const s = simplify(smooth, 1.5);
  if (s.length > 3 && Math.hypot(s[0][0] - s[s.length - 1][0], s[0][1] - s[s.length - 1][1]) < 1e-6) s.pop();
  if (s.length < 3) return null;
  // Kept where it was drawn: the engine takes the lowest point as the hem wherever it is.
  return s.map(([x, y]) => [Math.round(x * 10) / 10, Math.round(y * 10) / 10] as Pt);
}
export const startHandles = (p: Preset) => Object.fromEntries(p.handles.map(h => [h.key, h.at])) as Record<string, Pt>;

/** A drafted sewing-pattern piece (spec 01, mm, y up) as the outline the knitting follows: its edges walked in
 *  order and flattened (the altering page's own `edgePoints`); a piece cut on the fold is mirrored across its fold
 *  edge into the whole piece. The knitting runs up the piece's y axis (its grain on these drafts). */
export function pieceOutline(piece: Piece): Pt[] {
  const edges = piece.edges;
  const fold = piece.onFold ? edges.findIndex(e => e.id === piece.onFold) : -1;
  const start = fold >= 0 ? (fold + 1) % edges.length : 0;
  const count = fold >= 0 ? edges.length - 1 : edges.length;
  const pts: Pt[] = [];
  for (let k = 0; k < count; k++) {
    const p = edgePoints(piece, edges[(start + k) % edges.length], 24) as Pt[];
    pts.push(...(k === 0 ? p : p.slice(1)));
  }
  if (fold < 0) return pts.slice(0, -1);
  const a = piece.vertices[edges[fold].from], b = piece.vertices[edges[fold].to];
  const len = Math.hypot(b[0] - a[0], b[1] - a[1]), d: Pt = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
  const reflect = ([x, y]: Pt): Pt => {
    const v: Pt = [x - a[0], y - a[1]], t = v[0] * d[0] + v[1] * d[1];
    return [a[0] + 2 * t * d[0] - v[0], a[1] + 2 * t * d[1] - v[1]];
  };
  return [...pts, ...pts.slice(1, -1).map(reflect).reverse()];
}

/** Each stitch as [course, wale, class]: 0 plain, 1 rib (back bed), 2 decrease, 3 cast on (hem), 4 cast-on increase, 5 held at the neck, 6 bound off. */
export type Stitch = [number, number, number];

/** Compacts the engine's knit document into what the drawing needs. */
export function compactStitches(patternJson: string): Stitch[] {
  const doc = JSON.parse(patternJson) as { stitches: { id: number; course: number; wale: number; bed: string; kind: string }[]; metadata: Record<string, string> };
  const held = new Set((doc.metadata.held_neck_stitch_ids ?? "").split(",").filter(Boolean).map(Number));
  return doc.stitches.map(s => {
    const k = held.has(s.id) ? 5 : s.kind === "bind_off" ? 6 : s.kind === "decrease" ? 2 : s.kind === "cast_on" ? (s.course === 0 ? 3 : 4)
      : s.bed === "back" ? 1 : 0;
    return [s.course, s.wale, k];
  });
}

/** The knitting page's request for an outline (the same gauge, machine and yarn as the rest of the page). */
export function outlineRequest(outline: Pt[], rib: number, name: string, gauge: object) {
  return {
    machine: "kniterate-7e",
    gauge,
    panel: {
      name, wearer_age_class: "child3_to14", outline_mm: outline.map(([x, y]) => [Math.round(x * 100) / 100, Math.round(y * 100) / 100]),
      rib_hem_courses: rib, cam_setting: 7.0, yarn_id: "merino-200tex", carrier_id: "1",
    },
  };
}
