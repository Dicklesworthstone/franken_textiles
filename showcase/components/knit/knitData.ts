// Compact, drawable forms of the knitting engine's own results (ftx-wasm `knit_*_json`, `dye_optimize_json`).
// Used both by scripts/bake-knit-exhibits.ts (the precomputed first view) and by the page when the engine
// runs live in the reader's tab, so the two paths draw the same data the same way.

// `LoopKind` in crates/ftx-pattern/src/knit/ir.rs, in a fixed order for the compact index.
export const KINDS = ["knit", "purl", "tuck", "slip", "cast_on", "bind_off", "increase", "decrease", "split", "cable"] as const;
export type Kind = (typeof KINDS)[number];

/** One flat knitted piece in yarn order: stitch `i` is the i-th loop the yarn forms. */
export interface KnitPiece {
  name: string;
  /** Wales and courses per 100 mm (the gauge the piece was drafted at). */
  gauge: [number, number];
  course: number[];
  wale: number[];
  kind: number[];
  /** 0 front bed, 1 back bed (sliders never hold a formed stitch in these drafts). */
  bed: number[];
  /** Index of the yarn run (carrier) that forms the stitch. */
  run: number[];
  /** Machine cam (stitch size) setting of each stitch. */
  cam: number[];
  /** First parent and second parent (decreases), as indices into these arrays; -1 if none. */
  p0: number[];
  p1: number[];
  /** Start index of each pass (a carriage traverse) and its direction (+1 increasing wale). */
  passStart: number[];
  passDir: number[];
  /** Yarn length of each run in metres. */
  runMetres: number[];
  turns: { course: number; wale: number }[];
}

interface RawStitch {
  id: number; course: number; wale: number; bed: string; kind: string; parents: { stitch_id: number; stack_pos: number }[];
  carrier_ids: string[]; cam_stitch_setting?: { setting: number };
}
interface RawDoc {
  name: string;
  gauge: { wales_per_100mm: number; courses_per_100mm: number };
  stitches: RawStitch[];
  passes?: { direction: string; stitch_ids: number[] }[];
  short_row_turns: { course: number; turn_wale: number }[];
  yarn_runs: { carrier_id: string; total_yarn_length_m: number }[];
}

/** Compact a `ftx-knit/1` document (the engine's `pattern_json`) into yarn order. */
export function compactPiece(patternJson: string): KnitPiece {
  const doc = JSON.parse(patternJson) as RawDoc;
  const byId = new Map<number, RawStitch>();
  for (const s of doc.stitches) byId.set(s.id, s);
  const order: RawStitch[] = [];
  const index = new Map<number, number>();
  const passStart: number[] = [];
  const passDir: number[] = [];
  // A document without explicit passes (the calibration swatch) forms each course in id order.
  const coursePasses = () => {
    const byCourse = new Map<number, RawStitch[]>();
    for (const s of doc.stitches) {
      const row = byCourse.get(s.course);
      if (row) row.push(s); else byCourse.set(s.course, [s]);
    }
    return [...byCourse.entries()].sort(([a], [b]) => a - b).map(([, row]) => {
      const ids = row.map(s => s.id).sort((a, b) => a - b);
      const first = byId.get(ids[0])!, last = byId.get(ids[ids.length - 1])!;
      return { direction: last.wale < first.wale ? "minus" : "plus", stitch_ids: ids };
    });
  };
  const passes = doc.passes ?? coursePasses();
  for (const pass of passes) {
    const ids = pass.stitch_ids.filter(id => byId.has(id) && !index.has(id));
    if (!ids.length) continue;
    passStart.push(order.length);
    passDir.push(pass.direction === "minus" ? -1 : 1);
    for (const id of ids) { index.set(id, order.length); order.push(byId.get(id)!); }
  }
  // Stitches outside every pass (none in the engine's drafts today) still belong to the fabric.
  const loose = doc.stitches.filter(s => !index.has(s.id));
  if (loose.length) {
    passStart.push(order.length);
    passDir.push(1);
    for (const s of loose) { index.set(s.id, order.length); order.push(s); }
  }
  const runOf = new Map(doc.yarn_runs.map((r, i) => [r.carrier_id, i]));
  const parent = (s: RawStitch, k: number) => {
    const sorted = [...s.parents].sort((a, b) => a.stack_pos - b.stack_pos);
    const p = sorted[k];
    return p && index.has(p.stitch_id) ? index.get(p.stitch_id)! : -1;
  };
  return {
    name: doc.name,
    gauge: [doc.gauge.wales_per_100mm, doc.gauge.courses_per_100mm],
    course: order.map(s => s.course),
    wale: order.map(s => s.wale),
    kind: order.map(s => Math.max(0, KINDS.indexOf(s.kind as Kind))),
    bed: order.map(s => (s.bed === "back" || s.bed === "back_slider" ? 1 : 0)),
    run: order.map(s => runOf.get(s.carrier_ids[0] ?? "") ?? 0),
    cam: order.map(s => s.cam_stitch_setting?.setting ?? 0),
    p0: order.map(s => parent(s, 0)),
    p1: order.map(s => parent(s, 1)),
    passStart,
    passDir,
    runMetres: doc.yarn_runs.map(r => r.total_yarn_length_m),
    turns: doc.short_row_turns.map(t => ({ course: t.course, wale: t.turn_wale })),
  };
}

/** A seam of the four-piece pullover: two piece edges (stitch positions as [course, wale]) and their lengths. */
export interface SeamView {
  /** The engine's construction step name, e.g. `left_shoulder`, `right_back_armhole`, `left_body_side`. */
  name: string;
  a: { piece: string; mm: number; at: [number, number][] };
  b: { piece: string; mm: number; at: [number, number][] };
}

/** One edge of a knitted piece from course `from` to course `to` (inclusive): the outermost stitch of each course on
 *  `side` (lowest wale on the left), and its length from stitch to stitch at the piece's gauge, in mm. With `top`, the
 *  edge goes on along the top course from that outer stitch inwards: across the whole stretch it starts ("stretch",
 *  a shoulder's bound-off top) or to the middle of the course ("half", a sleeve cap's top, half for each armhole). */
export function edgeAlong(piece: KnitPiece, side: "left" | "right", from: number, to: number, top: "none" | "stretch" | "half" = "none"): { mm: number; at: [number, number][] } {
  const pitch = 100 / piece.gauge[0], height = 100 / piece.gauge[1];
  const byCourse = new Map<number, number[]>();
  piece.course.forEach((c, i) => {
    if (c < from || c > to) return;
    const row = byCourse.get(c);
    if (row) row.push(piece.wale[i]); else byCourse.set(c, [piece.wale[i]]);
  });
  const courses = [...byCourse.keys()].sort((a, b) => a - b);
  const at: [number, number][] = courses.map(c => {
    const w = byCourse.get(c)!;
    return [c, side === "left" ? Math.min(...w) : Math.max(...w)];
  });
  if (top !== "none" && courses.length) {
    const c = courses[courses.length - 1];
    const w = [...new Set(byCourse.get(c)!)].sort((a, b) => side === "left" ? a - b : b - a);
    const run = [w[0]];
    for (const x of w.slice(1)) {
      if (Math.abs(x - run[run.length - 1]) !== 1) break;
      run.push(x);
    }
    const mid = (Math.min(...w) + Math.max(...w)) / 2;
    for (const x of run.slice(1)) if (top === "stretch" || (side === "left" ? x <= mid : x >= mid)) at.push([c, x]);
  }
  let mm = 0;
  for (let i = 1; i < at.length; i++) mm += Math.hypot((at[i][1] - at[i - 1][1]) * pitch, (at[i][0] - at[i - 1][0]) * height);
  return { mm, at };
}

/** The kind of seam a construction step joins, for grouping the pairs on the page. */
export function seamKind(name: string) {
  if (name.endsWith("_shoulder")) return "Shoulder";
  if (name.endsWith("_armhole")) return "Sleeve head";
  if (name.endsWith("_body_side")) return "Side";
  if (name.endsWith("_underarm")) return "Underarm";
  return "Seam";
}

interface RawEdge { piece: string; length_mm: number; stitch_ids: number[] }

/** Positions of each seam edge's stitches, from the pieces' own documents (`<piece>/pattern.knit.json`). */
export function seamViews(docs: Record<string, string>, seams: { name: string; a: RawEdge; b: RawEdge }[]): SeamView[] {
  const where = new Map<string, Map<number, [number, number]>>();
  for (const [name, text] of Object.entries(docs)) {
    const doc = JSON.parse(text) as RawDoc;
    where.set(name, new Map(doc.stitches.map(s => [s.id, [s.course, s.wale] as [number, number]])));
  }
  const edge = (e: RawEdge) => ({
    piece: e.piece, mm: e.length_mm,
    at: e.stitch_ids.map(id => where.get(e.piece)?.get(id)).filter((p): p is [number, number] => !!p),
  });
  return seams.map(s => ({ name: s.name, a: edge(s.a), b: edge(s.b) }));
}

export function countKinds(piece: KnitPiece): Record<Kind, number> {
  const out = Object.fromEntries(KINDS.map(k => [k, 0])) as Record<Kind, number>;
  for (const k of piece.kind) out[KINDS[k]]++;
  return out;
}

// ---- Knitout ---------------------------------------------------------------------------------------------

/** One machine operation of a Knitout program, as the needle-bed player replays it. */
export interface KnitoutOp {
  line: number;
  op: "in" | "out" | "inhook" | "outhook" | "releasehook" | "knit" | "tuck" | "split" | "xfer" | "rack" | "drop" | "miss" | "pause" | "stitch" | "other";
  dir?: 1 | -1;
  bed?: string;
  needle?: number;
  toBed?: string;
  toNeedle?: number;
  carriers?: string[];
  rack?: number;
  text: string;
}

const needleRe = /^(f|b|fs|bs)(-?\d+)$/;

export function parseKnitout(text: string): KnitoutOp[] {
  const ops: KnitoutOp[] = [];
  const lines = text.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const raw = lines[i].trim();
    if (!raw || raw.startsWith(";") || raw.startsWith("x-")) continue;
    const t = raw.split(/\s+/);
    const at = (s: string | undefined) => {
      const m = s ? needleRe.exec(s) : null;
      return m ? { bed: m[1], needle: Number(m[2]) } : null;
    };
    const base = { line: i, text: raw };
    switch (t[0]) {
      case "knit": case "tuck": case "miss": {
        const n = at(t[2]);
        ops.push({ ...base, op: t[0], dir: t[1] === "-" ? -1 : 1, bed: n?.bed, needle: n?.needle, carriers: t.slice(3) });
        break;
      }
      case "split": {
        const a = at(t[2]), b = at(t[3]);
        ops.push({ ...base, op: "split", dir: t[1] === "-" ? -1 : 1, bed: a?.bed, needle: a?.needle, toBed: b?.bed, toNeedle: b?.needle, carriers: t.slice(4) });
        break;
      }
      case "xfer": {
        const a = at(t[1]), b = at(t[2]);
        ops.push({ ...base, op: "xfer", bed: a?.bed, needle: a?.needle, toBed: b?.bed, toNeedle: b?.needle });
        break;
      }
      case "drop": {
        const a = at(t[1]);
        ops.push({ ...base, op: "drop", bed: a?.bed, needle: a?.needle });
        break;
      }
      case "rack": ops.push({ ...base, op: "rack", rack: Number(t[1]) }); break;
      case "in": case "out": case "inhook": case "outhook": case "releasehook":
        ops.push({ ...base, op: t[0], carriers: t.slice(1) }); break;
      case "pause": ops.push({ ...base, op: "pause" }); break;
      case "stitch": ops.push({ ...base, op: "stitch" }); break;
      default: ops.push({ ...base, op: "other" });
    }
  }
  return ops;
}

// ---- Stored ZIPs (the engine's export archives) -----------------------------------------------------------

/** Entry names and their raw (possibly deflated) bytes; `inflate` is supplied by the caller's platform.
 *  Reads local headers in order, which holds for the engine's archives (crates/ftx-wasm/src/zip.rs writes
 *  every size in the local header); an entry whose sizes follow its data (flag bit 3) ends the walk. */
export function zipEntries(bytes: Uint8Array): { name: string; method: number; data: Uint8Array }[] {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const out: { name: string; method: number; data: Uint8Array }[] = [];
  let off = 0;
  while (off + 30 <= bytes.length && view.getUint32(off, true) === 0x04034b50) {
    if (view.getUint16(off + 6, true) & 0x0008) break;
    const method = view.getUint16(off + 8, true);
    const size = view.getUint32(off + 18, true);
    const nameLen = view.getUint16(off + 26, true);
    const extraLen = view.getUint16(off + 28, true);
    const name = new TextDecoder().decode(bytes.subarray(off + 30, off + 30 + nameLen));
    const start = off + 30 + nameLen + extraLen;
    out.push({ name, method, data: bytes.subarray(start, start + size) });
    off = start + size;
  }
  return out;
}

// ---- Dye ------------------------------------------------------------------------------------------------

export interface DyeView {
  grid: [number, number];
  circular: boolean;
  target: [number, number, number][];
  predicted: [number, number, number][];
  p50: number;
  p95: number;
  gamutFloor: number;
  horizonCircular: number;
  horizonFlat: number;
  stitches: number;
  flags: string[];
  minFeatureMm: number;
  yarnMetres: number;
  segments: number;
  regimes: { regime: string; feasible: boolean; p95: number; rank: number; why: string; refusal: string | null }[];
}

interface RawDye {
  grid: [number, number];
  is_circular: boolean;
  predicted_stitch_srgb: [number, number, number][];
  delta_e00_p50: number;
  delta_e00_p95: number;
  gamut_floor_delta_e00: number;
  coherent_horizon_circular_stitches: number;
  coherent_horizon_flatbed_stitches: number;
  mapped_stitches: number;
  program: { segments: { s_end_m: number }[] };
  uncertainty_receipt: { gating_flags: string[]; feature_floor: { min_reproducible_feature_mm: number } };
  pareto_regimes: { regime: string; feasible: boolean; expected_delta_e00_p95: number; complexity_rank: number; rationale: string; refusal_reason: string | null }[];
}

export function dyeView(result: unknown, target: [number, number, number][]): DyeView {
  const r = result as RawDye;
  const segs = r.program.segments;
  return {
    grid: r.grid,
    circular: r.is_circular,
    target,
    predicted: r.predicted_stitch_srgb,
    p50: r.delta_e00_p50,
    p95: r.delta_e00_p95,
    gamutFloor: r.gamut_floor_delta_e00,
    horizonCircular: r.coherent_horizon_circular_stitches,
    horizonFlat: r.coherent_horizon_flatbed_stitches,
    stitches: r.mapped_stitches,
    flags: r.uncertainty_receipt.gating_flags,
    minFeatureMm: r.uncertainty_receipt.feature_floor.min_reproducible_feature_mm,
    yarnMetres: segs.length ? segs[segs.length - 1].s_end_m : 0,
    segments: segs.length,
    regimes: r.pareto_regimes.map(p => ({
      regime: p.regime, feasible: p.feasible, p95: p.expected_delta_e00_p95, rank: p.complexity_rank, why: p.rationale, refusal: p.refusal_reason,
    })),
  };
}

/** Target motifs for the dye chapter, as an image: row 0 is the top row (`dye_optimize_json`'s `srgb_u8`). */
export const MOTIFS = {
  stripes: "Stripes",
  ombre: "Ombré",
  checks: "Blocks",
  heart: "Heart",
} as const;
export type Motif = keyof typeof MOTIFS;

export function motifPixels(motif: Motif, rows: number, cols: number): [number, number, number][] {
  const out: [number, number, number][] = [];
  const cream: [number, number, number] = [236, 228, 208];
  const rust: [number, number, number] = [170, 62, 40];
  const teal: [number, number, number] = [40, 110, 120];
  const gold: [number, number, number] = [214, 164, 60];
  for (let y = 0; y < rows; y++) for (let x = 0; x < cols; x++) {
    if (motif === "stripes") {
      const band = Math.floor(y / Math.max(1, Math.round(rows / 6))) % 3;
      out.push(band === 0 ? rust : band === 1 ? cream : teal);
    } else if (motif === "ombre") {
      const t = y / Math.max(1, rows - 1);
      out.push([0, 1, 2].map(i => Math.round(gold[i] * (1 - t) + rust[i] * t)) as [number, number, number]);
    } else if (motif === "checks") {
      const on = (Math.floor(y / (rows / 2)) + Math.floor(x / (cols / 2))) % 2 === 0;
      out.push(on ? teal : cream);
    } else {
      const u = ((x + 0.5) / cols) * 2.6 - 1.3;
      const v = 1.25 - ((y + 0.5) / rows) * 2.6;
      const inside = Math.pow(u * u + v * v - 1, 3) - u * u * v * v * v < 0;
      out.push(inside ? rust : cream);
    }
  }
  return out;
}
