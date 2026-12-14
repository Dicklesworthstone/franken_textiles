import { MathUtils } from "three";

// Display rig for the two wardrobe chart forms in studio coordinates (+Y up, +Z front).
// Apply only to copies of the last frame. The solver and all sewing frames retain the
// original arm clearance. Joint centres are fractions of the uncut chart stature.
export function portraitPose(outfit: string, floor: number, height: number, halfSpan: number,
  accessories: { id: string; positions: number[] }[] = []) {
  const toddler = height < 1;
  const shoulder = toddler ? .742 : .755;
  const depth = toddler ? .056 : .046;
  // Three different shoulder openings occur in the packaged recordings.
  const opening = halfSpan / height > .42 ? 50 : halfSpan / height > .38 ? 45 : 35;
  const full = outfit.startsWith("zouave") || outfit === "landsknecht";
  const skirt = outfit === "renaissance-dress";
  const angle = (degrees: number) => {
    const r = MathUtils.degToRad(degrees);
    return { sin: Math.sin(r), cos: Math.cos(r) };
  };
  const arm = (side: number) => {
    const drum = skirt && side > 0;
    const target = drum ? 24 : full || skirt ? 21 : outfit === "viking" ? 20 : 15;
    const upper = angle(opening - target);
    const flex = drum ? 114 : outfit === "generals-tunic" ? 30 : 13;
    const bend = angle(flex);
    const elbow = angle(target);
    const ex = .112 + .21 * elbow.sin, ey = shoulder - .21 * elbow.cos;
    const inward = angle(drum ? 13 : full || skirt ? 5 : 8);
    return (p: Float32Array, i: number, x: number, y: number, hand = false) => {
      // Follow the sleeve past the underarm, fading to zero across the sleeve cap.
      // Points on a welded edge receive the same transform on both sides.
      const drop = Math.max(0, .72 - y);
      const inner = .085 + Math.min(.14, drop * .42);
      const outer = opening === 35 ? .152 + Math.min(.13, drop * .33) : .17 + Math.min(.12, drop * .57);
      const w = MathUtils.smoothstep(x, inner, outer) * (1 - MathUtils.smoothstep(y, .81, .86));
      if (!w) return;
      const z = p[i+2] / height, dx = x - .112, dy = shoulder - y;
      const u = .112 + upper.cos * dx - upper.sin * dy;
      const v = shoulder - upper.cos * dy - upper.sin * dx;
      const f = MathUtils.smoothstep(ey - v, -.055, .055);
      const down = inward.cos * (ey - v) + inward.sin * (u - ex);
      const handX = ex + inward.cos * (u - ex) - inward.sin * (ey - v);
      // Interpolating the end positions collapses the inside of a deep bend.
      const joint = f === 1 ? bend : angle(flex * f);
      const reach = ey - v + f * (down - (ey - v));
      // Beyond the knuckles, let the fingers curve towards the palm. The
      // wrist, thumb and end of the cuff stay with the forearm.
      const fingers = hand ? MathUtils.smoothstep(reach, .17, .235) : 0;
      const spread = (z - depth) * (1 - .26 * fingers);
      const handY = ey - joint.cos * (reach - .01 * fingers) + joint.sin * spread;
      const handZ = depth + joint.sin * (reach - .01 * fingers) + joint.cos * spread;
      p[i] += side * height * w * (u - x + f * (handX - u) - .016 * fingers);
      p[i+1] += height * w * (handY - y);
      p[i+2] += height * w * (handZ - z);
    };
  };
  const left = arm(-1), right = arm(1);
  // Translate rigid props with the palm. A standing prop keeps its foot on the floor.
  const grip = (side: number) => {
    const x = opening === 50 ? .407 : opening === 45 ? .38 : .32;
    const y = (toddler ? .42 : .435) + (opening - 35) * .004;
    const p = new Float32Array([side*x*height, floor+y*height, depth*height]);
    const origin = p.slice();
    (side < 0 ? left : right)(p, 0, x, y);
    return p.map((v, i) => v - origin[i]);
  };
  const near = grip(-1), far = grip(1);
  const planted = /^(musket_|bayonet$|bayonet_blade$|halberd_)/;
  // Bringing the hand in translates the bottom of a long prop into the shoe.
  // Swing the whole assembly about the palm and re-seat its lowest point.
  // Accessory files still use solver Z for height at this point.
  const tilt = angle(outfit === "prussian-tunic" ? (toddler ? 10 : 7) : outfit === "zouave" ? 2 : 0);
  const pivotX = -(opening === 45 ? .38 : .32) * height;
  const pivotY = floor + (toddler ? .42 : .435) * height;
  let base = Infinity;
  if (tilt.sin) for (const { id, positions } of accessories) {
    if (!planted.test(id)) continue;
    for (let i = 0; i < positions.length; i += 3) {
      base = Math.min(base, (positions[i+2] - pivotY) * tilt.cos - (positions[i] - pivotX) * tilt.sin);
    }
  }

  return (points: Float32Array, part = "form") => {
    const standing = planted.test(part);
    const prop = part.startsWith("shield_") ? far : standing || part.startsWith("tool_") ? near : null;
    const sleeves = /^(form$|cloth$|applied_|embroidery_|epaulette_|shoulder_strap|bracer|fur_|gathered_frill|frill_edge|shirt_|cuff_flap|slashes_|sleeve_panes)/.test(part);
    const trousers = !skirt && outfit !== "viking";
    const legs = part === "form" || (trousers && (part === "cloth" || part.startsWith("applied_"))) ||
      /^(sole|shoe|gaiter|boot|stocking|hose|garter|vamp_|quarter_binding|welt|heel_|instep|latchet_edge)/.test(part);
    if (!sleeves && !legs && !prop) return;
    for (let i = 0; i < points.length; i += 3) {
      if (prop) {
        if (standing && Number.isFinite(base)) {
          const dx = points[i] - pivotX, dy = points[i+1] - pivotY;
          points[i] = pivotX + tilt.cos * dx + tilt.sin * dy;
          points[i+1] = floor + tilt.cos * dy - tilt.sin * dx - base;
        }
        points[i] += prop[0];
        if (!standing) points[i+1] += prop[1];
        points[i+2] += prop[2];
        continue;
      }
      const x = points[i] / height, y = (points[i+1] - floor) / height;
      if (sleeves && y > .34 && y < .86 && Math.abs(x) > .085) {
        (x < 0 ? left : right)(points, i, Math.abs(x), y, part === "form");
      }
      if (legs && y < .40 && Math.abs(x) < .23) {
        // Bring the feet under the hips. Keep each sole level and avoid
        // folding the inner thighs across the centre plane.
        const step = (full || toddler ? .036 : .045) * Math.min(1, (.40 - y) / .35);
        points[i] -= Math.sign(x) * height * Math.min(step, .65 * Math.abs(x));
      }
    }
  };
}
