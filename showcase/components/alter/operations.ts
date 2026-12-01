// The alterations the altering page offers, as the engine's own operation documents (the drafting
// workbench's alteration form sends the same ones), and the pattern geometry it draws them with.

export type Op =
  | { op: "slash-spread"; piece: string; axis: "x" | "y"; at: number; add: number }
  | { op: "move"; piece: string; vertex: string; dx: number; dy: number }
  | { op: "cap-ease"; piece: string; seams: string[]; target: number }
  | { op: "true-seam"; seam: string; end: "start" | "end" };

export type Kind = "lengthen" | "widen" | "tip" | "cap";
interface Param { key: string; label: string; min: number; max: number; step: number; def: number; unit: string }
export interface Tool { kind: Kind; name: string; says: string; params: Param[]; make: (v: Record<string, number>) => Op }

// Positions are the engine's own drafting coordinates (mm), so a slider and the engine's sentence about the
// step give the same number: the back is drafted from the centre back (x = 0), its hem 10 mm below y = 0.
export const TOOLS: Tool[] = [
  { kind: "lengthen", name: "Lengthen the back", says: "Cut straight across the back and spread the two halves apart.",
    params: [{ key: "at", label: "Height of the cut on the draft", min: 10, max: 200, step: 5, def: 120, unit: "mm" },
      { key: "add", label: "Spread by", min: -20, max: 40, step: 1, def: 20, unit: "mm" }],
    make: v => ({ op: "slash-spread", piece: "back", axis: "y", at: v.at, add: v.add }) },
  { kind: "widen", name: "Widen the back", says: "Cut straight down the back and spread the two halves apart.",
    params: [{ key: "from", label: "Cut this far from the centre back", min: 20, max: 140, step: 5, def: 80, unit: "mm" },
      { key: "add", label: "Spread by", min: -10, max: 30, step: 1, def: 10, unit: "mm" }],
    make: v => ({ op: "slash-spread", piece: "back", axis: "x", at: v.from, add: v.add }) },
  { kind: "tip", name: "Move the back’s shoulder tip", says: "Drag one corner of the back: the shoulder and armhole stretch with it.",
    params: [{ key: "dx", label: "Out towards the arm", min: -15, max: 15, step: 1, def: 6, unit: "mm" },
      { key: "dy", label: "Up towards the ear", min: -15, max: 15, step: 1, def: 0, unit: "mm" }],
    make: v => ({ op: "move", piece: "back", vertex: "tip", dx: v.dx, dy: v.dy }) },
  { kind: "cap", name: "Give the sleeve cap more ease", says: "Raise or lower the sleeve cap so it is longer or shorter than the armhole it fills.",
    params: [{ key: "ease", label: "Cap longer than the armhole by", min: -2, max: 12, step: 0.5, def: 5, unit: "%" }],
    make: v => ({ op: "cap-ease", piece: "sleeve", seams: ["armhole_f_R", "armhole_b_R"], target: 1 + v.ease / 100 }) },
];
export const toolOf = (kind: Kind) => TOOLS.find(t => t.kind === kind)!;
export const defaults = (tool: Tool) => Object.fromEntries(tool.params.map(p => [p.key, p.def]));

/** The bolero's seams, by the drafted (right-hand) side the engine trues; the left side mirrors it. */
export const SEAMS: Record<string, string> = {
  side_R: "Side seam", shoulder_R: "Shoulder seam", armhole_f_R: "Front armhole to sleeve cap", armhole_b_R: "Back armhole to sleeve cap",
  underarm_R: "Sleeve underarm",
};

// ---- Geometry (spec 01 §4) -------------------------------------------------------------------------------

type P = [number, number];
export interface Edge { id: string; from: string; to: string; curve?: { type?: string; c?: P[] } | null }
export interface Piece { id: string; name: string; onFold: string | null; vertices: Record<string, P>; edges: Edge[]; notches: { edge: string; s: number; type: string }[]; grain: [P, P] | null }

/** Chord-relative control point to absolute: p0 + t·d + h·perp(d), perp(d) = (-d.y, d.x). */
const relToAbs = (p0: P, p1: P, [t, h]: P): P => {
  const d: P = [p1[0] - p0[0], p1[1] - p0[1]];
  return [p0[0] + t * d[0] - h * d[1], p0[1] + t * d[1] + h * d[0]];
};

/** The edge as a polyline: straight, a quadratic or cubic Bezier sampled at `n` points, or a polyline. */
export function edgePoints(piece: Piece, e: Edge, n = 40): P[] {
  const p0 = piece.vertices[e.from], p1 = piece.vertices[e.to];
  const c = e.curve, type = c?.type ?? "line";
  if (!c || type === "line") return [p0, p1];
  const ctrl = (c.c ?? []).map(q => relToAbs(p0, p1, q));
  if (type === "poly") return [p0, ...ctrl, p1];
  const pts = [p0, ...ctrl, p1];
  const out: P[] = [];
  for (let i = 0; i <= n; i++) {
    // De Casteljau on the control polygon.
    const t = i / n;
    let level = pts;
    while (level.length > 1) level = level.slice(1).map((q, k) => [level[k][0] + (q[0] - level[k][0]) * t, level[k][1] + (q[1] - level[k][1]) * t] as P);
    out.push(level[0]);
  }
  return out;
}

export function bounds(pieces: Piece[]) {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const p of pieces) for (const e of p.edges) for (const [x, y] of edgePoints(p, e, 12)) {
    x0 = Math.min(x0, x); x1 = Math.max(x1, x); y0 = Math.min(y0, y); y1 = Math.max(y1, y);
  }
  return { x0, y0, x1, y1 };
}

/** The drafted piece and edge a seam side names: "back/armhole.R" -> back, armhole; "sleeve.R/cap_b" -> sleeve, cap_b. */
export function seamSide(side: string): { piece: string; edge: string } {
  const [instance, edge] = side.split("/");
  return { piece: instance.replace(/\.[RL]$/, ""), edge: edge.replace(/\.[RL]$/, "") };
}
