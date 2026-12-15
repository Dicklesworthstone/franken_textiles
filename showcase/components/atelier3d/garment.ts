import * as THREE from "three";
import { ClothShell, type ClothTopology, type FormSurface } from "./cloth";
import { clothMaterial, useCoveredDepth, type Fabric } from "./weave";

export interface GarmentTopology extends ClothTopology {
  /** Vertex range of each cut piece, when known. Distances are then measured within a piece. */
  panels?: Record<string, [number, number]>;
}

/** Reflect the drawn half of cut-on-fold trim on the cutting table, once.
 * The two halves need not have matching triangles or a symmetric sewn pose. */
export function unfoldCords<C extends { instance?: string; anchors: number[] }>(
  pack: { cords: C[]; triangles: number[]; panels: Record<string, [number, number]> },
  flat: Float32Array, foldNormals?: Record<string, number[]>, continuousBand?: string,
) {
  if (!foldNormals) return pack.cords;
  const cords = pack.cords.slice();
  const point = (i: number) => new THREE.Vector3(flat[2*i], flat[2*i+1], 0);
  for (const [id, [nx, ny]] of Object.entries(foldNormals)) {
    const [lo, hi] = pack.panels[id];
    // The unfolded outline is symmetric about the fold. The board may
    // translate it, so recover the midpoint in the fold's normal direction.
    let min = Infinity, max = -Infinity;
    for (let i = lo; i < hi; i++) {
      const d = nx*flat[2*i] + ny*flat[2*i+1];
      min = Math.min(min, d); max = Math.max(max, d);
    }
    const faces = new Map<number, THREE.Triangle>();
    const indices = pack.triangles;
    for (let k = 0; k < indices.length; k += 3) {
      if (indices[k] < lo || indices[k] >= hi) continue;
      faces.set(k/3, new THREE.Triangle(point(indices[k]), point(indices[k+1]), point(indices[k+2])));
    }
    const p = new THREE.Vector3(), near = new THREE.Vector3(), weights = new THREE.Vector3();
    for (const [ordinal, cord] of pack.cords.entries()) {
      if (cord.instance !== id) continue;
      const mirrored: number[] = [];
      let onFold = true, first = Infinity, last = Infinity;
      for (let k = 0; k < cord.anchors.length; k += 3) {
        const face = faces.get(cord.anchors[k])!;
        const a = cord.anchors[k+1], b = cord.anchors[k+2];
        p.copy(face.a).multiplyScalar(a).addScaledVector(face.b, b).addScaledVector(face.c, 1-a-b);
        const shift = min+max-2*(nx*p.x+ny*p.y);
        if (k === 0) first = Math.abs(shift);
        last = Math.abs(shift);
        if (Math.abs(shift) > 1e-6) onFold = false;
        p.x += shift*nx; p.y += shift*ny;
        let best = Infinity, index = -1;
        for (const [i, target] of faces) {
          // No triangle farther than the permitted 1 mm can carry the sample.
          const { a, b, c } = target;
          if (p.x < Math.min(a.x,b.x,c.x)-.001 || p.x > Math.max(a.x,b.x,c.x)+.001 ||
              p.y < Math.min(a.y,b.y,c.y)-.001 || p.y > Math.max(a.y,b.y,c.y)+.001) continue;
          const gap = target.closestPointToPoint(p, near).distanceToSquared(p);
          if (gap >= best || !target.getBarycoord(near, weights)) continue;
          best = gap; index = i;
          if (gap < 1e-16) break;
        }
        if (index < 0 || best > 1e-6) throw Error(`Reflected trim misses ${id} by more than 1 mm`);
        mirrored.push(index, weights.x, weights.y);
      }
      if (onFold) continue;
      // A single band can be drawn with the last millimetre trimmed
      // off at the fold. Share one mesh across the join, preserving all
      // original triangle anchors. Separate motifs stay separate.
      if (id === continuousBand && Math.min(first, last) <= .00201) {
        const backwards: number[] = [];
        for (let k = mirrored.length-3; k >= 0; k -= 3) {
          if ((k === 0 && first <= 1e-6) || (k === mirrored.length-3 && last <= 1e-6)) continue;
          backwards.push(mirrored[k], mirrored[k+1], mirrored[k+2]);
        }
        cords[ordinal] = { ...cord, anchors: first < last ? backwards.concat(cord.anchors) : cord.anchors.concat(backwards) };
      } else cords.push({ ...cord, anchors: mirrored });
    }
  }
  return cords;
}

export interface CuffFinish {
  /** Per vertex, fraction around the wrist and distance up the sleeve (m). */
  uv: Float32Array;
  /** Height of the turned edge (m) at uniform wrist fractions including both ends. */
  heights: Float32Array;
  colour: string;
  cord: string;
}

export interface DressOptions {
  cuffs?: CuffFinish;
  /** Carry the cuff cord around the public edges and up a fastened opening. */
  boundOpening?: ClothTopology["seams"][number];
  /** A pose with the seams closed, in any axes. */
  sewn?: ArrayLike<number>;
  /** How the unsewn edges are finished: a bound edge with two cords, or a turned and stitched hem. */
  edge?: "braid" | "hem";
  /** Displayed shell thickness in metres (0 draws the exact mid-surface; positive extrudes face, reverse and rim). */
  thickness?: number;
  /** Add display midpoints where the solver surface leaves room for a rounded outline. */
  roundOutline?: boolean;
  /** Swatch for both sides and displayed thickness of individual panels. The cloth
   *  still shares a single shell, seam graph and solver recording. */
  panelFabrics?: Map<string, Fabric>;
  /** The displayed form in the same pose as the cloth, including its visual inset. */
  form?: () => FormSurface | undefined;
}

/** For every vertex, the flat-pattern distance in metres to the nearest of the given edges, capped at 8 cm. */
function distanceTo(edges: number[], flat: ArrayLike<number>, topology: GarmentTopology) {
  const result = new Float32Array(topology.vertices).fill(0.08);
  const ranges = topology.panels ? Object.values(topology.panels) : [[0, topology.vertices] as [number, number]];
  for (const [start, end] of ranges) {
    const own: number[] = [];
    for (let e = 0; e < edges.length; e += 2) if (edges[e] >= start && edges[e] < end && edges[e + 1] >= start && edges[e + 1] < end) own.push(edges[e], edges[e + 1]);
    for (let v = start; v < end; v++) {
      let best = 0.08 * 0.08;
      const px = flat[v * 2], py = flat[v * 2 + 1];
      for (let e = 0; e < own.length; e += 2) {
        const ax = flat[own[e] * 2], ay = flat[own[e] * 2 + 1];
        const dx = flat[own[e + 1] * 2] - ax, dy = flat[own[e + 1] * 2 + 1] - ay;
        const t = Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy || 1)));
        best = Math.min(best, (px - ax - t * dx) ** 2 + (py - ay - t * dy) ** 2);
      }
      result[v] = Math.sqrt(best);
    }
  }
  return result;
}

// Three vertices on a seam need not bound a sewn triangle. Interpolating
// their three zero distances paints the entire corner as a ditch. Sample
// the actual contours instead, once on the cutting table, before playback.
// RG are distances to cut and sewn edges, BA the corresponding thread runs.
// Allow for the antialiasing footprint beyond the last hem and seam rows.
const cutReach = .018, seamReach = .012;
function patternBorders(topology: GarmentTopology, flat: ArrayLike<number>, cut: number[], seam: number[]) {
  const ranges = topology.panels ? Object.values(topology.panels) : [[0, topology.vertices]];
  const panels = ranges.filter(([lo, hi]) => hi > lo).map(([lo, hi]) => {
    let left = Infinity, bottom = Infinity, right = -Infinity, top = -Infinity;
    for (let v = lo; v < hi; v++) {
      const x = flat[2*v], y = flat[2*v+1];
      if (!Number.isFinite(x) || !Number.isFinite(y)) throw new RangeError("Non-finite cloth pattern coordinate");
      left = Math.min(left, x); bottom = Math.min(bottom, y);
      right = Math.max(right, x); top = Math.max(top, y);
    }
    return { lo, hi, left, bottom, w: right-left, h: top-bottom, x: 0, y: 0 };
  }).sort((a, b) => b.h - a.h);
  // Independent tiles even when two pieces have identical local UVs.
  // Two guard texels on each side keep bilinear taps on their own piece.
  let width = 1, height = 1, scale = 1200;
  for (;;) {
    let x = 0, y = 0, row = 0;
    width = height = 1;
    for (const panel of panels) {
      const w = Math.ceil(panel.w * scale) + 5, h = Math.ceil(panel.h * scale) + 5;
      if (x + w > 2048) { y += row; x = row = 0; }
      panel.x = x + 2; panel.y = y + 2;
      x += w; row = Math.max(row, h);
      width = Math.max(width, x); height = Math.max(height, y + row);
    }
    if (width <= 2048 && height <= 2048) break;
    scale *= .8;
    if (scale < 1) throw new RangeError("Invalid or oversized flat cloth layout");
  }
  const uv = new Float32Array(2 * topology.vertices);
  const data = new Uint8Array(4 * width * height).fill(255);
  for (const p of panels) {
    for (let i = p.lo; i < p.hi; i++) {
      uv[2*i] = ((flat[2*i]-p.left)*scale + p.x + .5) / width;
      uv[2*i+1] = ((flat[2*i+1]-p.bottom)*scale + p.y + .5) / height;
    }
    for (const [channel, edges] of [cut, seam].entries()) {
      const reach = (channel ? seamReach : cutReach) * scale;
      const toByte = 255 / reach;
      for (let i = 0; i < edges.length; i += 2) {
        const a = edges[i], b = edges[i+1];
        if (a < p.lo || a >= p.hi || b < p.lo || b >= p.hi) continue;
        const ax = p.x + (flat[2*a]-p.left)*scale, ay = p.y + (flat[2*a+1]-p.bottom)*scale;
        const dx = (flat[2*b]-flat[2*a])*scale, dy = (flat[2*b+1]-flat[2*a+1])*scale;
        const length2 = dx*dx + dy*dy;
        if (length2 === 0) continue;
        // Whole stitches per segment make the punctures agree at joins,
        // including segments traversed in reverse. Display detail only.
        const stitches = Math.max(1, Math.round(Math.sqrt(length2) / (.0035 * scale)));
        const x0 = Math.max(p.x-2, Math.ceil(ax+Math.min(dx,0)-reach));
        const y0 = Math.max(p.y-2, Math.ceil(ay+Math.min(dy,0)-reach));
        const x1 = Math.min(p.x+Math.ceil(p.w*scale)+2, Math.floor(ax+Math.max(dx,0)+reach));
        const y1 = Math.min(p.y+Math.ceil(p.h*scale)+2, Math.floor(ay+Math.max(dy,0)+reach));
        const inverse = 1 / length2;
        for (let y = y0; y <= y1; y++) for (let x = x0; x <= x1; x++) {
          const u = Math.max(0, Math.min(1, ((x-ax)*dx + (y-ay)*dy) * inverse));
          const rx = x-ax-u*dx, ry = y-ay-u*dy;
          const offset = 4*(width*y+x) + channel;
          const d = Math.round(Math.sqrt(rx*rx + ry*ry) * toByte);
          if (d >= data[offset]) continue;
          const phase = u * stitches;
          data[offset] = d;
          data[offset+2] = Math.min(255, Math.round(1250 * Math.abs(phase - Math.round(phase))));
        }
      }
    }
  }
  const map = new THREE.DataTexture(data, width, height);
  map.minFilter = map.magFilter = THREE.LinearFilter;
  map.needsUpdate = true;
  return { uv, map };
}

function cuffUniforms(cuff: CuffFinish) {
  const tex = new THREE.DataTexture(cuff.heights, cuff.heights.length, 1, THREE.RedFormat, THREE.FloatType);
  tex.needsUpdate = true;
  return { cuffHeight: { value: tex }, cuffDye: { value: new THREE.Color(cuff.colour) },
    cuffCord: { value: new THREE.Color(cuff.cord) } };
}

const hook = (edge: DressOptions["edge"], borders: THREE.DataTexture, tintAmount: { value: number }, nap: number, fleck: boolean,
  cuff?: ReturnType<typeof cuffUniforms>, bound = false) => ({
  key: "garment-" + edge + (fleck ? "-nap" : "") + (cuff ? "-cuff" : "") + (bound ? "-bound" : ""),
  uniforms: { patternBorder: { value: borders }, tintAmount, panelNap: { value: nap }, ...cuff },
  vertexHead: "attribute vec2 borderUv; attribute vec3 tint; centroid out vec2 cutUv; varying vec3 pieceTint;\n"
    + (cuff ? "attribute vec2 cuffUv; varying vec2 wrist;\n" : "")
    + (bound ? "attribute float openingDistance; varying float openingMetres;\n" : ""),
  vertexBody: "cutUv = borderUv; pieceTint = tint;\n" + (cuff ? "wrist = cuffUv;\n" : "")
    + (bound ? "openingMetres = openingDistance;\n" : ""),
  fragmentHead: `${cuff ? "varying vec2 wrist; uniform sampler2D cuffHeight; uniform vec3 cuffDye; uniform vec3 cuffCord;" : ""}
  ${bound ? "varying float openingMetres;" : ""}
  centroid in vec2 cutUv; uniform sampler2D patternBorder;
  varying vec3 pieceTint; uniform float tintAmount; uniform float panelNap;
  // Slope of 1 - smoothstep(lo, hi, d) at a fixed filter width.
  // Differentiate the distance alone, never the screen-space filter.
  vec2 reliefSlope(float lo, float hi, float d) {
    float u = clamp((d - lo) / (hi - lo), 0., 1.);
    return vec2(dFdx(d), dFdy(d)) * (6. * u * (u - 1.) / (hi - lo));
  }
  `,
  // Whole costumes set tintAmount to one. Replacing the final shaded colour
  // there would erase the yarn tones and all the darkening inside a fold.
  dye: `${cuff ? `
  // A turned cuff lies on the public face. Interpolate the float samples
  // explicitly so the sampler needs no optional float filtering extension.
  int lastCuff = textureSize(cuffHeight, 0).x - 1;
  float station = clamp(wrist.x, 0., 1.) * float(lastCuff);
  int k = min(int(station), lastCuff-1);
  float drop = mix(texelFetch(cuffHeight, ivec2(k,0), 0).r,
                   texelFetch(cuffHeight, ivec2(k+1,0), 0).r, station-float(k)) - wrist.y;
  float cuffAA = clamp(fwidth(drop), .0001, .008);
  float turn = smoothstep(-.5*cuffAA, .5*cuffAA, drop);
  diffuseColor.rgb = mix(diffuseColor.rgb, cuffDye, turn);
  float piping = min(abs(drop-.003), abs(wrist.y-.003));
  float pipeAA = clamp(fwidth(piping), .0001, .008);
  float cordCover = 1. - smoothstep(.00125-.5*pipeAA, .00125+.5*pipeAA, piping);
  diffuseColor.rgb = mix(diffuseColor.rgb, cuffCord, turn*cordCover*min(1., .0025/pipeAA));
  ` : ""}
  diffuseColor.rgb = mix(diffuseColor.rgb, pieceTint, tintAmount);`,
  // The look's sheen colour is one per garment mesh. Where the panels are dyed per piece (a whole costume: red trousers
  // under a blue jacket) each panel's sheen follows its own dye instead; otherwise the jacket's blue sheen turns the
  // trousers magenta and a red pelisse's sheen turns navy trousers plum.
  sheen: "material.sheenColor = mix(material.sheenColor, panelNap * clamp(diffuseColor.rgb * 1.6 + 0.03, 0., 1.), tintAmount);",
  colour: `${cuff ? `
  float cuffDetail = (1.-tintAmount) * (1.-smoothstep(.001, .005, cuffAA));
  diffuseColor.rgb *= 1. - .46 * (1.-smoothstep(0., .002, abs(drop))) * cuffDetail;
  wrinkleDelta += cuffDetail * (.00048 * reliefSlope(0., .0016, piping)
    - .00065 * reliefSlope(-.0008, .0008, drop));` : ""}${fleck ? `
  // Flecks in the nap stay with the cut, fading as their footprint drops
  // below a pixel. Break up the uninterrupted sheen across dark broadcloth.
  vec2 fibre = mat2(.8, .6, -.6, .8) * clothMetres * vec2(590., 370.);
  float tuft = clothNoise(fibre) - .5;
  float visibleNap = 1. - smoothstep(.42, 1.1, length(fwidth(fibre)));
  diffuseColor.rgb *= 1. + .34 * visibleNap * tuft;
  wrinkleDelta += .000055 * visibleNap * vec2(dFdx(tuft), dFdy(tuft));` : ""}
  // A sewn seam is a shallow ditch with a row of topstitching beside it.
  vec4 stitch = textureLod(patternBorder, cutUv, 0.);
  float edgeMetres = stitch.r * ${cutReach};
  float seamMetres = stitch.g * ${seamReach};
  // Distance gradients alone miss foreshortening along the stitch line.
  float threadDetail = 1. - smoothstep(.0006, .0018, length(fwidth(clothMetres)));
  float seamWidth = max(fwidth(seamMetres), 0.00012);
  float ditch = 1. - smoothstep(0., .0012 + seamWidth, seamMetres);
  float seamResolved = 1. - smoothstep(.001, .004, seamWidth);
  diffuseColor.rgb *= 1. - .40 * ditch * seamResolved;
  // Modulate the existing bump field in metres. Relief is shaded in pattern
  // space and fades below a pixel without moving the contact surface.
  wrinkleDelta -= .00028 * reliefSlope(0., .0012 + seamWidth, seamMetres) * seamResolved;
  float topstitch = 1. - smoothstep(.0004, .0004 + seamWidth, abs(seamMetres - .0052));
  float seamThread = mix(.5, stitch.a, threadDetail);
  diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * 1.28 + .015, topstitch * seamThread * seamResolved);
  wrinkleDelta += .00015 * threadDetail * seamThread * reliefSlope(.0004, .0004 + seamWidth, abs(seamMetres - .0052));
  // Keep the two distance fields separate until after interpolation. At
  // a front corner all three vertices can lie on one border or the other.
  float border = ${bound ? "min(edgeMetres, openingMetres)" : "edgeMetres"};
  float edgeWidth = max(fwidth(border), 0.00012);
  float edgeResolved = 1. - smoothstep(.001, .004, edgeWidth);
  ${edge === "braid" || bound ? `
  // A bound edge, with two rows of couched cord.
  float binding = 1. - smoothstep(.0062 - edgeWidth, .0062 + edgeWidth, border);
  float trimWeight = ${bound ? "(1. - turn) * (1. - tintAmount)" : "1."};
  diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * .46, binding * trimWeight);
  float cordDistance = min(abs(border - .0016), abs(border - .0046));
  // Centre the filter on the cord edge. Expanding it only outwards
  // joins the four strands into a solid stripe at jacket distance.
  float cordStart = .0007 - .5 * edgeWidth;
  float cord = 1. - smoothstep(cordStart, cordStart + edgeWidth, cordDistance);
  wrinkleDelta += .00045 * reliefSlope(cordStart, cordStart + edgeWidth, cordDistance) * edgeResolved * trimWeight;
  diffuseColor.rgb = mix(diffuseColor.rgb, ${bound ? "cuffCord" : "vec3(.62, .40, .16)"}, cord * .95 * edgeResolved * trimWeight);` : `
  // A turned hem: the fold is slightly proud and a single row of stitching holds it.
  float hem = 1. - smoothstep(.0118 - edgeWidth, .0118 + edgeWidth, edgeMetres);
  diffuseColor.rgb *= 1. + .05 * hem;
  float hemStitch = 1. - smoothstep(.0004, .0004 + edgeWidth, abs(edgeMetres - .0105));
  wrinkleDelta += (.00023 * reliefSlope(.0118 - edgeWidth, .0118 + edgeWidth, edgeMetres)
    - .00012 * reliefSlope(.0004, .0004 + edgeWidth, abs(edgeMetres - .0105))) * edgeResolved;
  diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * 1.3 + .015, hemStitch * mix(.5, stitch.b, threadDetail) * edgeResolved);`}`,
});

/**
 * Dress a solver cloth surface as a garment: a shell with thickness, a woven face and a plainer
 * reverse, seams shown as seams and edges finished. `flat` holds each vertex's position on the
 * flat pattern in metres (two numbers per vertex), which is what lays the weave along the grain.
 */
export function dressCloth(topology: GarmentTopology, flat: ArrayLike<number>, fabric: Fabric, options: DressOptions = {}) {
  // The visual allowance for face, reverse and hem is independent of IPC thickness.
  const gauge = (swatch: Fabric) => Math.min(swatch.thickness * 0.55, 0.0011);
  let thickness = options.thickness ?? gauge(fabric);
  let scale: Float32Array | undefined;
  if (options.thickness === undefined && options.panelFabrics?.size && topology.panels) {
    // The largest gauge bounds the clearance search, including when the
    // default swatch belongs to a lighter garment than the outer layer.
    for (const swatch of options.panelFabrics.values()) thickness = Math.max(thickness, gauge(swatch));
    for (const [panel, swatch] of options.panelFabrics) {
      if (gauge(swatch) === gauge(fabric)) continue;
      scale ??= new Float32Array(topology.vertices).fill(gauge(fabric) / thickness);
      const [lo, hi] = topology.panels[panel];
      scale.fill(gauge(swatch) / thickness, lo, hi);
    }
  }
  const shell = new ClothShell(topology, thickness, options.sewn, options.roundOutline ? 1 : 0, scale);
  shell.attribute("uv", flat, 2);
  shell.rest(flat);
  const n = topology.vertices, count = new Map<number, number>();
  const key = (a: number, b: number) => Math.min(a, b) * n + Math.max(a, b);
  const triangles = topology.triangles;
  for (let t = 0; t < triangles.length; t += 3) for (let k = 0; k < 3; k++) {
    const e = key(triangles[t + k], triangles[t + (k + 1) % 3]);
    count.set(e, (count.get(e) ?? 0) + 1);
  }
  const sewn = new Set<number>(), seamEdges: number[] = [], cutEdges: number[] = [];
  for (const seam of topology.seams) for (const side of [seam.side_a, seam.side_b]) {
    for (let i = 1; i < side.length; i++) { sewn.add(key(side[i - 1], side[i])); seamEdges.push(side[i - 1], side[i]); }
  }
  if (topology.weld && topology.weld.length === n) {
    const w = topology.weld;
    const weldUse = new Map<string, number>();
    const openEdges: [number, number][] = [];
    for (const [e, uses] of count) if (uses === 1) {
      const a = Math.floor(e / n), b = e % n;
      openEdges.push([a, b]);
      const wa = w[a], wb = w[b];
      const wk = wa < wb ? `${wa}:${wb}` : `${wb}:${wa}`;
      weldUse.set(wk, (weldUse.get(wk) ?? 0) + 1);
    }
    for (const [a, b] of openEdges) {
      const wa = w[a], wb = w[b];
      const wk = wa < wb ? `${wa}:${wb}` : `${wb}:${wa}`;
      if ((weldUse.get(wk) ?? 0) >= 2 && !sewn.has(key(a, b))) { sewn.add(key(a, b)); seamEdges.push(a, b); }
    }
  }
  for (const [e, uses] of count) if (uses === 1 && !sewn.has(e)) cutEdges.push(Math.floor(e / n), e % n);
  const borders = patternBorders(topology, flat, cutEdges, seamEdges);
  shell.attribute("borderUv", borders.uv, 2);
  const tintAmount = { value: 0 };
  const cuff = options.cuffs && cuffUniforms(options.cuffs);
  if (options.cuffs) shell.attribute("cuffUv", options.cuffs.uv, 2);
  const opening = options.cuffs && options.boundOpening;
  if (opening) {
    const paths: number[] = [];
    for (const side of [opening.side_a, opening.side_b]) {
      for (let i = 1; i < side.length; i++) paths.push(side[i - 1], side[i]);
    }
    shell.attribute("openingDistance", distanceTo(paths, flat, topology), 1);
  }
  const finish = (swatch: Fabric, back: boolean) => clothMaterial(swatch, back,
    hook(options.edge ?? "hem", borders.map, tintAmount, back ? .2 : swatch.nap ?? .6,
      !!options.panelFabrics && !back && (swatch.finish ?? "woven") === "woven" && swatch.weave === "twill",
      back ? undefined : cuff, !back && !!opening));
  const face = finish(fabric, false);
  // The reverse carries the same seams, hems and piece colours: a piece seen from behind is still that piece.
  const reverse = finish(fabric, true);
  const surfaces = [face, reverse];
  // Across a cut edge the front and back UVs coincide. A tangent-space
  // normal map or silk highlight there has no well-defined tangent frame.
  const rim = new THREE.MeshStandardMaterial({ color: options.panelFabrics ? "#ffffff" : fabric.colour,
    vertexColors: !!options.panelFabrics, roughness: 1 });
  const materials: THREE.Material[] = [face.material, reverse.material, rim];
  if (options.panelFabrics?.size && topology.panels) {
    // Store the front slot. Every swatch's plainer reverse immediately
    // follows it, including the default pair at slots zero and one.
    const byFabric = new Map<Fabric, number>([[fabric, 0]]), byVertex = new Uint32Array(n);
    for (const [panel, swatch] of options.panelFabrics) {
      const [lo, hi] = topology.panels[panel];
      if (!byFabric.has(swatch)) {
        const outer = finish(swatch, false), inner = finish(swatch, true);
        byFabric.set(swatch, materials.length);
        materials.push(outer.material, inner.material);
        surfaces.push(outer, inner);
      }
      byVertex.fill(byFabric.get(swatch)!, lo, hi);
    }
    // Refinement leaves the children of every coarse triangle consecutive
    // on both sides, with only the winding reversed on the inside.
    const [front, back, edge] = shell.geometry.groups;
    const stride = front.count / triangles.length;
    shell.geometry.clearGroups();
    for (const [side, group] of [front, back].entries()) {
      for (let start = 0, end; start < triangles.length; start = end) {
        const slot = byVertex[triangles[start]];
        end = start + 3;
        while (end < triangles.length && byVertex[triangles[end]] === slot) end += 3;
        shell.geometry.addGroup(group.start + start * stride, (end - start) * stride, slot + side);
      }
    }
    shell.geometry.addGroup(edge.start, edge.count, edge.materialIndex);
  }
  // The diagrams need room for lines on the cloth. Dressed outfits carry
  // raised trim already. A slope-dependent depth offset there can push a
  // steep facet behind the lining and leave a false crease in the depth map.
  if (options.roundOutline) {
    for (const material of materials) useCoveredDepth(material);
  } else {
    for (const { material } of surfaces) { material.polygonOffset = true; material.polygonOffsetFactor = 1; material.polygonOffsetUnits = 1; }
  }
  const mesh = new THREE.Mesh<THREE.BufferGeometry, THREE.Material | THREE.Material[]>(shell.geometry, materials);
  mesh.castShadow = mesh.receiveShadow = true;
  mesh.frustumCulled = false;   // the cloth moves every frame; the camera always frames the whole exhibit
  return {
    mesh, shell, materials,
    /** How much of each piece's own colour shows over the cloth's (0 none, 1 all). Set the colours with `tints`. */
    tintAmount,
    /** One colour per solver vertex (r, g, b in 0..1), usually constant over a cut piece. */
    tints: (colours: ArrayLike<number>) => {
      const tint = shell.attribute("tint", colours, 3);
      if (options.panelFabrics) shell.geometry.setAttribute("color", tint);
    },
    /** Scales the fine wrinkles drawn where the cloth is compressed. */
    wrinkleGain: face.uniforms.wrinkleGain,
    /** Move the garment to the solver's vertex positions (y up). */
    update: (points: ArrayLike<number>, recorded?: ArrayLike<number>) => shell.update(points, options.form?.(), recorded),
    dispose() { shell.dispose(); borders.map.dispose(); for (const surface of surfaces) surface.dispose(); cuff?.cuffHeight.value.dispose(); rim.dispose(); },
  };
}
