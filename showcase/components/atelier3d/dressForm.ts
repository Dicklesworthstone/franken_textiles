import * as T from "three";

// A fitted body shown as a tailor's form: cut at the neck, and at the hip for a jacket, each end under a turned plate.
// Metres, y up, the wearer facing +z.

/** How far inside its solved surface the form is drawn, so that cloth resting on it never flickers through. */
export const FORM_INSET = 0.0025;

/** The height of the narrowest section of the neck within 80 mm of the axis, searched 10-21 % of the form's height
 * below its top (the drape room's 110-200 mm on its own form). */
export function neckline(body: T.BufferGeometry, floor: number, top: number, axis: number) {
  const at = body.getAttribute("position"), tall = top - floor;
  let neckY = top - 0.15 * tall, narrowest = Infinity;
  for (let y = top - 0.21 * tall; y < top - 0.10 * tall; y += 0.002) {
    let half = 0;
    for (let i = 0; i < at.count; i++) if (Math.abs(at.getY(i) - y) < 0.002 && Math.abs(at.getX(i) - axis) < 0.08) half = Math.max(half, Math.abs(at.getX(i) - axis));
    if (half > 0 && half < narrowest) { narrowest = half; neckY = y; }
  }
  return neckY;
}

/** Cut the form at an actual horizontal section, leaving out what lies on the side `depth` points to. Returns the
 * rim, two points a segment, moved `inset` inward. */
export function clipForm(body: T.BufferGeometry, y: number, depth: number, axis: number, reach: number, inset: number) {
  const pos = body.getAttribute("position"), normal = body.getAttribute("normal"), faces = body.getIndex()!;
  const xyz = Array.from(pos.array), ns = Array.from(normal.array), keep: number[] = [];
  const inside = (i: number) => (pos.getY(i)-y)*depth <= 0;
  const rim: T.Vector3[] = [];
  for (let t = 0; t < faces.count; t += 3) {
    const a = faces.getX(t), b = faces.getX(t+1), c = faces.getX(t+2);
    // The gap between the arms and the trunk separates whole triangles.
    const arm = Math.abs((pos.getX(a)+pos.getX(b)+pos.getX(c))/3-axis) >= reach;
    if (arm || (inside(a) && inside(b) && inside(c))) { keep.push(a,b,c); continue; }
    if (!inside(a) && !inside(b) && !inside(c)) continue;
    const polygon: number[] = [];
    const cut: T.Vector3[] = [];
    for (const [i,j] of [[a,b],[b,c],[c,a]]) {
      if (inside(i)) polygon.push(i);
      if (inside(i) === inside(j)) continue;
      const u = (y-pos.getY(i))/(pos.getY(j)-pos.getY(i));
      const p = new T.Vector3().fromBufferAttribute(pos, i).lerp(new T.Vector3().fromBufferAttribute(pos, j), u);
      const n = new T.Vector3().fromBufferAttribute(normal, i).lerp(new T.Vector3().fromBufferAttribute(normal, j), u);
      if (u > 0 && u < 1) {
        polygon.push(xyz.length/3);
        xyz.push(p.x,p.y,p.z); ns.push(n.x,n.y,n.z);
      }
      cut[inside(i) ? 1 : 0] = p.addScaledVector(n, -inset);
    }
    if (!cut[0].equals(cut[1])) rim.push(cut[0], cut[1]);
    for (let i=2; i<polygon.length; i++) keep.push(polygon[0], polygon[i-1], polygon[i]);
  }
  body.setAttribute("position", new T.Float32BufferAttribute(xyz, 3));
  body.setAttribute("normal", new T.Float32BufferAttribute(ns, 3));
  body.setIndex(keep);
  return rim;
}

/** Close the form over its own section. A bounding ellipse around the hips or neck can project right through a
 * close-fitting shirt. The plate is seated on the form after its display inset. */
export function endPlate(body: T.BufferGeometry, y: number, depth: number, axis: number, reach = Infinity) {
  const rim = clipForm(body, y, depth, axis, reach, FORM_INSET);
  const centre = new T.Box3().setFromPoints(rim).getCenter(new T.Vector3());
  centre.y = y + depth;
  const end = (v: T.Vector3) => v.clone().lerp(centre, .08).setY(centre.y);
  const points: T.Vector3[] = [];
  for (let i=0; i+1<rim.length; i+=2) {
    const a = rim[i], b = rim[i+1], l = end(a), r = end(b);
    points.push(a, b, l, l, b, r, l, r, centre);
  }
  const geometry = new T.BufferGeometry().setFromPoints(points);
  geometry.computeVertexNormals();
  return { geometry, centre };
}
