import { MathUtils } from "three";

// The chart forms have straight arms at recording time. Fade out the
// under-cloth inset from wrist to knuckles, before changing the pose.
// A full 2.5 mm inset removes 5 mm from the diameter of each finger.
export function wardrobeInset(floor: number, height: number, inset: number) {
  const shoulder = height < 1 ? .742 : .755;
  return (x: number, y: number) => {
    const lateral = Math.abs(x) / height;
    if (lateral <= .2) return inset;
    const reach = Math.hypot(lateral - .112, shoulder - (y - floor) / height);
    return inset * (1 - MathUtils.smoothstep(lateral, .2, .24) * MathUtils.smoothstep(reach, .315, .355));
  };
}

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
  const zouave = outfit.startsWith("zouave");
  const full = zouave || outfit === "landsknecht";
  const skirt = outfit === "renaissance-dress";
  const seated = outfit === "generals-tunic";
  const angle = (degrees: number) => {
    const r = MathUtils.degToRad(degrees);
    return { sin: Math.sin(r), cos: Math.cos(r) };
  };
  const straight = { sin: 0, cos: 1 };
  // Keep the inside radius larger than the trouser back's .075 offset
  // from the younger knee. A tighter turn folds the cloth over itself.
  const hip = .563, hipRadius = .128, kneeRadius = toddler ? .088 : .072, thigh = toddler ? .025 : .065;
  const knee = hip - (hipRadius + kneeRadius) * Math.PI / 2 - thigh;
  const lower = seated ? hip - hipRadius - kneeRadius - knee : 0;
  const axis = toddler ? .077 : .062;

  // The recordings hold the arms out, which lifts the outer end of each shoulder. With the arms down that end stood up
  // as a corner over the sleeve. Let the line fall ever more steeply from the neck into the sleeve. The arm goes with
  // it, and the fall fades out by the hand; on the chest it fades out sooner, or rows of braid would droop at their
  // ends. Form, cloth and trims share the field, so it cannot open or cross them.
  const shoulderFall = seated ? .024 : .032;
  function slope(p: Float32Array, i: number) {
    if (skirt) return;
    const y = (p[i+1] - floor) / height + lower;
    const x = Math.abs(p[i]) / height, out = MathUtils.clamp((x - .055) / .11, 0, 1);
    const reach = MathUtils.lerp(MathUtils.smoothstep(y, .64, .80), MathUtils.smoothstep(y, .42, .74),
      MathUtils.smoothstep(x, .10, .15));
    p[i+1] -= height * shoulderFall * out ** 1.6 * reach;
  }

  // Art direction in fractions of the chart form. Fit the outline by
  // station, leaving the crown, soles and camera scale alone.
  // The coat waist and the fullness below it vary independently. In
  // particular the gathered hose should fall down from the hips. The
  // dress has its own drape below the sash and an unaltered bodice.
  const waist = seated ? .09 : outfit === "viking" ? .10 : .14;
  // The younger Zouave in the fez stands with the legs close together.
  const hipTake = outfit === "zouave" && toddler ? .19 : seated ? .09 : .105;
  const belted = outfit === "dress-tunic" || outfit.startsWith("prussian-") || outfit === "hussar-pelisse";
  function silhouette(p: Float32Array, i: number) {
    if (skirt) return;
    const y = (p[i+1] - floor) / height + lower;
    if (y >= .806) return;
    const x = p[i] / height;
    const upper = 1 - MathUtils.smoothstep(y, .585, .806);
    const belt = MathUtils.smoothstep(y, .41, .585);
    const leg = MathUtils.smoothstep(y, .07, .31);
    const taper = upper * (waist * belt + hipTake * (1 - belt) * leg);
    // Carry the cuffs inward without flattening the hands. The same
    // continuous field moves the form, cloth and applied decoration.
    const lateral = Math.min(Math.abs(x), zouave ? .21 : .17);
    const stance = seated ? 0 : .019 * (1 - MathUtils.smoothstep(y, .07, .43)) * MathUtils.smoothstep(Math.abs(x), 0, .055);
    p[i] -= Math.sign(x) * height * (lateral * taper + stance);
    if (!seated) {
      p[i+2] -= (p[i+2] - axis * height) * taper * .63;
      // Lower the belt relative to the collar, easing into the legs.
      p[i+1] -= height * .016 * upper * MathUtils.smoothstep(y, .31, .55);
      if (belted) {
        // A worn belt hangs lower at the buckle than at the side seams.
        const front = MathUtils.smoothstep(p[i+2] / height, axis, axis + .095);
        p[i+1] -= height * .013 * front * (1 - MathUtils.smoothstep(Math.abs(y - .59), .035, .145));
      }
    }
  }
  const arm = (side: number) => {
    const drum = skirt && side > 0;
    const sash = outfit === "zouave-turban" && side > 0;
    const raised = outfit === "dress-tunic" && !toddler && side < 0;
    const bent = outfit === "viking" && !toddler && side < 0;
    // Keep room under the younger form's arms and clear the Zouaves'
    // balloon trousers with the inside cuff. The turbaned one's are the fullest.
    const balloon = outfit === "zouave-turban" && !sash;
    // The dress's free arm rests over the full skirt, the hand in front of its side.
    const resting = skirt && !drum;
    const target = drum ? 31 : resting ? 30 : balloon ? 33 : zouave ? (toddler ? 28 : 24) : full ? 21
      : seated || raised || toddler || outfit === "viking" ? 20 : 15;
    const upper = angle(opening - target);
    // The younger seated form has a shorter lap. Lift the palms above the trousers.
    const lap = (side > 0 ? 82 : 79) + (toddler ? 5 : 0);
    const flex = drum ? 130 : raised ? 115 : bent ? 88 : sash ? 84 : seated ? lap : resting ? 34 : side > 0 ? 10 : 15;
    const cross = raised ? 35 : bent ? 43 : sash ? 46 : seated ? (side > 0 ? 48 : 34) : 0;
    const bend = angle(flex);
    const turn = angle(cross);
    const elbow = angle(target);
    const ex = .112 + .21 * elbow.sin, ey = shoulder - .21 * elbow.cos;
    const inward = angle(drum ? 5 : cross ? target : full || skirt ? 5 : 8);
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
      // The deeper bends need room for both sides of the sleeve at the elbow.
      const reachOfBend = drum ? .11 : raised || sash ? .09 : .055;
      const f = MathUtils.smoothstep(ey - v, -reachOfBend, reachOfBend);
      const down = inward.cos * (ey - v) + inward.sin * (u - ex);
      const handX = ex + inward.cos * (u - ex) - inward.sin * (ey - v);
      // Interpolating the end positions collapses the inside of a deep bend.
      const joint = f === 1 ? bend : f === 0 ? straight : angle(flex * f);
      const reach = ey - v + f * (down - (ey - v));
      let spread = z - depth, length = reach, outward = u - ex + f * (handX - u);
      if (seated && hand && reach > .11) {
        // Turn the palm down from the wrist. Close the spread as the
        // fingers curl around the knuckles in the palm frame.
        const wrist = MathUtils.smoothstep(reach, .11, .17);
        const roll = angle((side > 0 ? 22 : 10) * wrist);
        const arc = Math.max(0, reach - .176);
        const radius = .018, theta = arc / radius;
        const offset = handX - ex + .006 + .27 * arc;
        const normal = (radius + offset) * Math.cos(theta) - radius - .006;
        const width = (z - depth) * (1 - .29 * wrist - .23 * MathUtils.smoothstep(reach, .17, .215));
        outward = roll.cos * normal - roll.sin * width;
        spread = roll.sin * normal + roll.cos * width - .003 * wrist;
        length = reach - arc + (radius + offset) * Math.sin(theta) - .008 * wrist;
      } else if (hand) {
        const curl = raised || bent || drum || sash;
        const fingers = MathUtils.smoothstep(reach, curl ? .153 : .17, curl ? .222 : .235);
        spread *= 1 - (curl ? .59 : .47) * fingers;
        length -= (curl ? .024 : .01) * fingers;
        outward = outward * (1 - .22 * fingers) - .019 * fingers;
      }
      const handY = ey - joint.cos * length + joint.sin * spread;
      const handZ = depth + joint.sin * length + joint.cos * spread;
      // Swing the forearm across the lap after flexion, keeping the elbow
      // fixed. Forearm trim and the hand share the same local frame.
      const across = !cross || f === 0 ? straight : f === 1 ? turn : angle(cross * f);
      // Bring the elbows forward to clear the tunic over the seated thighs.
      const forward = (sash ? .098 : seated ? (toddler ? .067 : .054) : drum ? .024 : bent ? .057 : 0)
        * MathUtils.smoothstep(shoulder - v, .02, .22);
      p[i] += side * height * w * (ex - x + across.cos * outward - across.sin * (handZ - depth));
      p[i+1] += height * w * (handY - y);
      p[i+2] += height * w * (forward + depth - z + across.sin * outward + across.cos * (handZ - depth));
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
    slope(p, 0);
    silhouette(p, 0);
    return p.map((v, i) => v - origin[i]);
  };
  const near = grip(-1), far = grip(1);
  const carried = angle(25);
  const planted = /^(musket_|bayonet$|bayonet_blade$|halberd_)/;
  // Bringing the hand in translates the bottom of a long prop into the shoe.
  // Swing the whole assembly about the palm and re-seat its lowest point.
  // Accessory files still use solver Z for height at this point.
  const tilt = angle(outfit.startsWith("prussian-") ? (toddler ? 10 : 7) : outfit === "zouave" ? 2 : 0);
  const pivotX = -(opening === 45 ? .38 : .32) * height;
  const pivotY = floor + (toddler ? .42 : .435) * height;
  let base = Infinity;
  if (tilt.sin) for (const { id, positions } of accessories) {
    if (!planted.test(id)) continue;
    for (let i = 0; i < positions.length; i += 3) {
      base = Math.min(base, (positions[i+2] - pivotY) * tilt.cos - (positions[i] - pivotX) * tilt.sin);
    }
  }

  // A seated leg follows two circular arcs joined by a straight thigh.
  // Integrating the tangent keeps the centre line at its original length
  // and the two soles flat, even at the transition through the knee.
  function sit(p: Float32Array, i: number, y: number, z: number, cloth: boolean) {
    let d = hip - y;
    const offset = z - axis;
    if (d <= 0) return;
    // A shorter inside arc gathers the cloth, with no surplus on the
    // outside. Taper the ridges at the tangents and leave the form alone.
    // Close to the bend's centre, ease the arc off: a tunic front in the
    // crook of the lap would otherwise be pressed through its own folds.
    const tight = .03;
    function inside(radius: number, inset: number, a: number) {
      let r = radius - inset;
      if (cloth && r < tight) r = tight * Math.exp(r / tight - 1);
      if (!cloth || inset <= 0 || r <= 0) return r;
      const relief = Math.min(.2 * r, .009 * MathUtils.smoothstep(inset / radius, 0, .65));
      return r - relief * Math.sin(2 * a) ** 2 * Math.sin(9 * a + 12 * p[i] / height) ** 2;
    }
    if (d < hipRadius * Math.PI / 2) {
      const a = d / hipRadius;
      const r = inside(hipRadius, offset, a);
      y = hip - r * Math.sin(a);
      z = axis + hipRadius - r * Math.cos(a);
    } else if ((d -= hipRadius * Math.PI / 2) < thigh) {
      y = hip - hipRadius + offset;
      z = axis + hipRadius + d;
    } else if (y > knee) {
      const a = (y - knee) / kneeRadius;
      const r = inside(kneeRadius, -offset, a);
      y = hip - hipRadius - kneeRadius + r * Math.sin(a);
      z = axis + hipRadius + thigh + r * Math.cos(a);
    } else {
      y += lower;
      z += hipRadius + thigh + kneeRadius;
    }
    p[i+1] = floor + y * height;
    p[i+2] = z * height;
  }

  // An epaulette rides on the shoulder. Its field and ropes stay whole and
  // level while the arm comes down; only the fringe follows the sleeve.
  const riding = /^epaulette_(field|emblem|crescent|fringe)$/;
  const seats = [-1, 1].map(side => {
    const field = accessories.find(({ id }) => id === "epaulette_field")?.positions ?? [];
    const p = new Float32Array(3);
    let n = 0;
    for (let i = 0; i < field.length; i += 3) {
      if (field[i] * side <= 0) continue;
      p[0] += field[i]; p[1] += field[i+2]; p[2] -= field[i+1];
      n++;
    }
    if (!n) return null;
    const from = p.map((v, i) => p[i] = v / n);
    (side < 0 ? left : right)(p, 0, Math.abs(p[0]) / height, (p[1] - floor) / height);
    slope(p, 0);
    silhouette(p, 0);
    return { from, move: p.map((v, i) => v - from[i]) };
  });

  const place = (points: Float32Array, part = "form", panels?: Record<string, [number, number]>) => {
    const standing = planted.test(part);
    const prop = part.startsWith("shield_") ? far : standing || part.startsWith("tool_") ? near : null;
    const sleeves = /^(form$|cloth$|applied_|embroidery_|epaulette_|shoulder_strap|bracer|fur_|gathered_frill|frill_edge|shirt_|cuff_flap|slashes_|sleeve_(?:panes|puffs))/.test(part);
    const trousers = !skirt && outfit !== "viking";
    const legs = part === "form" || (trousers && (part === "cloth" || part.startsWith("applied_"))) ||
      /^(sole|shoe|gaiter|boot|stocking|hose|garter|vamp_|quarter_binding|welt|heel_|instep|latchet_edge)/.test(part);
    const draped = part === "cloth" || part.startsWith("applied_");
    const ribbon = part === "bow" || part === "bow_selvedge";
    if (skirt && !sleeves && !legs && !ribbon) return;
    const shako = part.startsWith("shako_") || part === "peak" || part === "peak_binding";
    const fez = outfit === "zouave" && part.startsWith("fez");
    const bonnet = outfit === "landsknecht" && part.startsWith("bonnet_");
    if (outfit === "prussian-tunic" && !toddler && part === "cloth" && panels) {
      // Below the last fastening the older cut splays out by about 9° on
      // each side. Swing the fronts in under the belt, fading to zero at
      // the side seams. The trousers underneath retain their own shape.
      for (const id of ["tunic::front.L", "tunic::front.R"]) {
        const front = panels[id];
        if (!front) continue;
        for (let i = 3 * front[0]; i < 3 * front[1]; i += 3) {
          const x = points[i] / height, y = (points[i+1] - floor) / height;
          const hem = Math.max(0, .561 - y);
          const weight = 1 - MathUtils.smoothstep(Math.abs(x), .029, .118);
          const take = Math.min(.155 * hem, Math.max(0, Math.abs(x) - .001)) * weight;
          points[i] -= Math.sign(x) * height * take;
          points[i+2] += height * take * .32;
        }
      }
    }
    // Balloon trousers and a gathered skirt reach out as far as the cuffs. They hang from the hips or the waist, so the
    // arm leaves them where they are.
    const hanging = part === "cloth" && panels
      ? Object.entries(panels).filter(([id]) => /^((trousers|breeches|hose)::|skirt_)/.test(id)).map(([, range]) => range) : [];
    const hangs = (i: number) => hanging.some(([from, to]) => i >= 3 * from && i < 3 * to);
    for (let i = 0; i < points.length; i += 3) {
      if (prop) {
        if (outfit === "viking" && !toddler && part.startsWith("tool_")) {
          // The older portrait carries the costume prop diagonally across
          // the chest. Turn all its pieces in the same rigid palm frame.
          const a = points[i] + .326 * height, b = points[i+1] - floor - .416 * height;
          const c = points[i+2] - .04 * height;
          points[i] = -.326 * height - carried.sin * b + carried.cos * c;
          points[i+1] = floor + .431 * height - carried.cos * b - carried.sin * c;
          points[i+2] = .04 * height + a;
        }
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
      const x = points[i] / height, y = (points[i+1] - floor) / height, z = points[i+2] / height;
      const seat = riding.test(part) ? seats[x < 0 ? 0 : 1] : null;
      const carriedTo = seat && [points[i] + seat.move[0], points[i+1] + seat.move[1], points[i+2] + seat.move[2]];
      const hung = seat && part === "epaulette_fringe"
        ? MathUtils.smoothstep((seat.from[1] - points[i+1]) / height, .008, .034) : 0;
      // Shape the hat, binding, plume and insignia in the same local frame.
      // The arched shako front rises above the peak; the hussar's crown is
      // already cut that way. Leave the hatband's fit over the form intact.
      if (shako) {
        const bell = outfit === "hussar-dolman";
        const rise = MathUtils.smoothstep(y, .935, bell ? 1.08 : 1.03);
        const arch = 1 - Math.min(1, (x / .09) ** 2);
        const front = MathUtils.smoothstep(z, .065, .155);
        points[i] += height * x * (bell ? .1 : .045);
        // Carry the crown's arc through to the back, tapering just the visor.
        points[i+1] += height * (.011 * arch * front - .003 * (1 - arch) + (bell ? 0 : rise * (.018 * arch - .008)));
        continue;
      }
      if (fez) {
        const crown = Math.max(0, y - .935);
        points[i] += height * (.085 * x + .105 * crown);
        points[i+1] -= height * (.155 * crown + .055 * x);
        continue;
      }
      if (bonnet) {
        points[i+1] -= height * .095 * x;
        continue;
      }
      if (sleeves && y > .34 && y < .86 && Math.abs(x) > .085 && !hangs(i)) {
        (x < 0 ? left : right)(points, i, Math.abs(x), y, part === "form");
      }
      if (legs && y < .40 && Math.abs(x) < .23) {
        // Bring the feet under the hips. Keep each sole level and avoid
        // folding the inner thighs across the centre plane.
        const step = (full || toddler ? .036 : .045) * Math.min(1, (.40 - y) / .35);
        points[i] -= Math.sign(x) * height * Math.min(step, .65 * Math.abs(x));
      }
      if (seated) {
        if (legs && Math.abs(x) < .18) sit(points, i, y, z, draped);
        points[i+1] -= height * lower;
      }
      let tail = 1;
      if (skirt && ribbon) {
        const wing = MathUtils.smoothstep(Math.abs(x), .008, .079);
        tail = 1 - MathUtils.smoothstep(y, .54, .59);
        points[i] += height * (.17 * x * wing + .012 * tail);
        points[i+1] += height * ((y - .608) * (1.05 * wing * (1 - tail) + .41 * tail));
        points[i+2] += height * (.008 * wing + .004 * tail);
      }
      if (skirt && (ribbon || draped && y < .594 && (part !== "cloth" || hangs(i)))) {
        // Release the gathers below the sash. Use a continuous angular
        // coordinate so the hem braid follows the folds across side seams.
        const px = points[i] / height, py = (points[i+1] - floor) / height, dz = points[i+2] / height - .092;
        // A band lies 2.6 mm out from the skirt (outfit-accessories.py), the bow's tails about 8. They take the fold of
        // the cloth under them: folded by their own radius they would sink into the skirt where the folds begin.
        const a = Math.atan2(px, dz), out = Math.hypot(px, dz);
        const r = part === "cloth" ? out : out - (ribbon ? .008 : .0026) / height;
        const waist = 1 - MathUtils.smoothstep(py, .50, .594);
        const wave = 14 * a + .8 * Math.sin(3 * a) + (py - .59) * Math.sin(4 * a);
        // From this axis the seat and the thighs reach .125 of stature behind and at the sides, the front only .083.
        // Folds start where the cloth stands clear of that.
        const room = r - MathUtils.lerp(.131, .090, MathUtils.smoothstep(Math.cos(a), .2, .8));
        if (room > 0) {
          // Spend circumference on the folds. The mean radial contraction offsets the leading arc-length increase of
          // the two harmonics; the deepest valley that leaves room for the body bounds the fold.
          const spend = 14 * 14 * 1.13 / 4 / r;
          const deep = (Math.sqrt(1.18 * 1.18 + 4 * spend * room) - 1.18) / (2 * spend);
          const full = .0145 + .003 * Math.sin(5 * a + 1);
          const amp = waist * full * deep / (full ** 4 + deep ** 4) ** .25;
          const relief = tail * (amp * (Math.cos(wave) - .18 * Math.cos(2 * wave)) - spend * amp * amp);
          points[i] += height * relief * px / out;
          points[i+2] += height * relief * dz / out;
        }
      }
      slope(points, i);
      silhouette(points, i);
      if (carriedTo) for (let k = 0; k < 3; k++) points[i+k] = MathUtils.lerp(carriedTo[k], points[i+k], hung);
    }
  };
  return Object.assign(place, { seatDrop: lower * height });
}
