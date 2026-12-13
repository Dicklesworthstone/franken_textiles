import { CubicBezierCurve, Vector2 } from "three";
import pattern from "../../public/exhibits/hussar/dolman-pattern.json";
import type { CuffFinish } from "../atelier3d/garment";

// Both regiments use this cut. The cuff turns up over the outside of the
// sleeve. Its wrist_top runs from forearm to elbow, wrist_under back to
// forearm, in the opposite direction to the two sleeve hem edges.
const cuff = pattern.pieces.find(p => p.id === "dolman_cuff")!;
const vertex = (id: string) => new Vector2().fromArray((cuff.vertices as Record<string, number[]>)[id]);
const split = vertex("v1").x, width = vertex("v2").x; // pattern mm

// Sample the actual upper edge by distance around the wrist. Reading the
// profile per fragment keeps the point between coarse solver stations.
function profile() {
  const points: Vector2[] = [];
  for (const edge of cuff.edges) {
    if (!["upper_rear", "point", "upper_front"].includes(edge.id)) continue;
    const a = vertex(edge.from), b = vertex(edge.to);
    if ("curve" in edge && edge.curve) {
      const d = b.clone().sub(a);
      const control = ([t,h]: number[]) => a.clone().addScaledVector(d, t).addScaledVector(new Vector2(-d.y,d.x), h);
      const [c1,c2] = edge.curve.c.map(control);
      points.push(...new CubicBezierCurve(a,c1,c2,b).getPoints(128).slice(0,-1));
    } else points.push(a);
  }
  points.push(vertex("v6"));
  points.reverse();
  const height = new Float32Array(1024);
  for (let i = 0, j = 1; i < height.length; i++) {
    const x = width * i / (height.length - 1);
    while (points[j].x < x) j++;
    const a = points[j-1], b = points[j];
    height[i] = (a.y + (b.y-a.y)*(x-a.x)/(b.x-a.x)) / 1000;
  }
  return height;
}
const heights = profile();

type Seam = { side_a: number[]; side_b: number[] };

/** Use only the rest charts. The replay translates them onto a board,
 * the live solver keeps local coordinates, and the left cut is mirrored. */
export function dolmanCuffs(flat: ArrayLike<number>, panels: Record<string, [number, number]>,
  seams: Record<string, Seam>, regiment: "Blue" | "Yellow" = "Blue"): CuffFinish | undefined {
  const uv = new Float32Array(flat.length);
  for (let i = 1; i < uv.length; i += 2) uv[i] = 1; // outside the sleeve
  const point = (i: number) => new Vector2(flat[2*i], flat[2*i+1]);
  const stations = (ids: number[]) => {
    const path = ids.map(point);
    if (path[0].y > path[path.length-1].y) path.reverse();
    return path;
  };
  for (const side of ["L","R"]) {
    const ranges = { top: panels[`dolman_topsleeve.${side}`], under: panels[`dolman_undersleeve.${side}`] };
    for (const span of [ranges.top, ranges.under]) {
      if (!span || !Number.isInteger(span[0]) || !Number.isInteger(span[1]) ||
          span[0] < 0 || span[1] <= span[0] || 2*span[1] > flat.length) return;
    }
    const guide = (name: string) => {
      const seam = seams[`dolman_${name}_${side}`];
      if (!Array.isArray(seam?.side_a) || !Array.isArray(seam.side_b) ||
          seam.side_a.length < 2 || seam.side_a.length !== seam.side_b.length) return;
      // The seam's first bank need not be the top sleeve.
      const inside = (ids: number[], [lo, hi]: [number, number]) =>
        ids.every(i => Number.isInteger(i) && i >= lo && i < hi);
      const [a,b] = inside(seam.side_a, ranges.top) ? [seam.side_a, seam.side_b] : [seam.side_b, seam.side_a];
      if (!inside(a, ranges.top) || !inside(b, ranges.under)) return;
      const top = stations(a), under = stations(b);
      // One rise per paired station, even where the two flat chords differ.
      const rise = [0];
      for (let i = 1; i < top.length; i++) rise.push(rise[i-1] +
        .5 * (top[i].distanceTo(top[i-1]) + under[i].distanceTo(under[i-1])));
      return { top, under, rise };
    };
    const fore = guide("forearm"), elbow = guide("elbow");
    if (!fore || !elbow) return;
    for (const panel of ["top","under"] as const) {
      const [lo,hi] = ranges[panel];
      const origin = fore[panel][0], axis = elbow[panel][0].clone().sub(origin).normalize();
      const up = new Vector2(-axis.y,axis.x).multiplyScalar(Math.sign(axis.x));
      const project = (p: Vector2) => {
        const d = p.clone().sub(origin);
        return new Vector2(d.dot(axis),d.dot(up));
      };
      const edge = (g: NonNullable<typeof fore>) => {
        const path = g[panel].map(project);
        return (y: number) => {
          let j = 1;
          while (j < path.length && path[j].y < y) j++;
          if (j === path.length || !(path[j].y > path[j-1].y)) return;
          const a = path[j-1], b = path[j], t = (y-a.y)/(b.y-a.y);
          return { x: a.x+t*(b.x-a.x), h: g.rise[j-1]+t*(g.rise[j]-g.rise[j-1]) };
        };
      };
      const start = edge(fore), end = edge(elbow);
      for (let i = lo; i < hi; i++) {
        const p = project(point(i));
        if (p.y > .15) continue; // well above the 91 mm point
        const a = start(p.y), b = end(p.y);
        if (!a || !b || !(b.x > a.x)) return;
        const t = (p.x-a.x)/(b.x-a.x);
        uv[2*i] = panel === "top" ? t*split/width : 1-t*(width-split)/width;
        uv[2*i+1] = a.h+t*(b.h-a.h);
        if (!Number.isFinite(uv[2*i]) || !Number.isFinite(uv[2*i+1])) return;
      }
    }
  }
  // Visual palette from the regimental study, independent of cloth mechanics.
  return { uv, heights, colour: regiment === "Blue" ? "#203d57" : "#bc934a",
    cord: regiment === "Blue" ? "#cfa648" : "#dedacb" };
}
