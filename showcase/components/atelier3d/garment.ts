import * as THREE from "three";
import { ClothShell, type ClothTopology, type FormSurface } from "./cloth";
import { clothMaterial, type Fabric } from "./weave";

export interface GarmentTopology extends ClothTopology {
  /** Vertex range of each cut piece, when known. Distances are then measured within a piece. */
  panels?: Record<string, [number, number]>;
}

export interface DressOptions {
  /** A pose with the seams closed, in any axes. */
  sewn?: ArrayLike<number>;
  /** How the unsewn edges are finished: a bound edge with two cords, or a turned and stitched hem. */
  edge?: "braid" | "hem";
  /** Displayed shell thickness in metres (0 draws the exact mid-surface; positive extrudes face, reverse and rim). */
  thickness?: number;
  /** Add display midpoints where the solver surface leaves room for a rounded outline. */
  roundOutline?: boolean;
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

const hook = (edge: DressOptions["edge"], tintAmount: { value: number }) => ({
  key: "garment-" + edge,
  uniforms: { tintAmount },
  vertexHead: "attribute float cutDistance; attribute float seamDistance; attribute vec3 tint; varying float edgeMetres; varying float seamMetres; varying vec3 pieceTint;\n",
  vertexBody: "edgeMetres = cutDistance; seamMetres = seamDistance; pieceTint = tint;\n",
  fragmentHead: `varying float edgeMetres; varying float seamMetres; varying vec3 pieceTint; uniform float tintAmount;
  // Slope of 1 - smoothstep(lo, hi, d) at a fixed filter width.
  // Differentiate the distance alone, never the screen-space filter.
  vec2 reliefSlope(float lo, float hi, float d) {
    float u = clamp((d - lo) / (hi - lo), 0., 1.);
    return vec2(dFdx(d), dFdy(d)) * (6. * u * (u - 1.) / (hi - lo));
  }
  `,
  // Whole costumes set tintAmount to one. Replacing the final shaded colour
  // there would erase the yarn tones and all the darkening inside a fold.
  dye: "diffuseColor.rgb = mix(diffuseColor.rgb, pieceTint, tintAmount);",
  // The look's sheen colour is one per garment mesh. Where the panels are dyed per piece (a whole costume: red trousers
  // under a blue jacket) each panel's sheen follows its own dye instead; otherwise the jacket's blue sheen turns the
  // trousers magenta and a red pelisse's sheen turns navy trousers plum.
  sheen: "material.sheenColor = mix(material.sheenColor, clamp(diffuseColor.rgb * 1.6 + 0.03, 0., 1.), tintAmount);",
  colour: `
  // A sewn seam is a shallow ditch with a row of topstitching beside it.
  float seamWidth = max(fwidth(seamMetres), 0.00012);
  float ditch = 1. - smoothstep(0., .0012 + seamWidth, seamMetres);
  float seamResolved = 1. - smoothstep(.001, .004, seamWidth);
  diffuseColor.rgb *= 1. - .40 * ditch * seamResolved;
  // Modulate the existing bump field in metres. Relief is shaded in pattern
  // space and fades below a pixel without moving the contact surface.
  wrinkleDelta -= .00028 * reliefSlope(0., .0012 + seamWidth, seamMetres) * seamResolved;
  float topstitch = 1. - smoothstep(.0004, .0004 + seamWidth, abs(seamMetres - .0052));
  diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * 1.28 + .015, topstitch * .5 * seamResolved);
  float edgeWidth = max(fwidth(edgeMetres), 0.00012);
  float edgeResolved = 1. - smoothstep(.001, .004, edgeWidth);
  ${edge === "braid" ? `
  // A bound edge, with two rows of couched cord.
  float binding = 1. - smoothstep(.0062 - edgeWidth, .0062 + edgeWidth, edgeMetres);
  diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * .46, binding);
  float cordDistance = min(abs(edgeMetres - .0016), abs(edgeMetres - .0046));
  float cord = 1. - smoothstep(.0007, .0007 + edgeWidth, cordDistance);
  wrinkleDelta += .00045 * reliefSlope(.0007, .0007 + edgeWidth, cordDistance) * edgeResolved;
  diffuseColor.rgb = mix(diffuseColor.rgb, vec3(.62, .40, .16), cord * .95 * edgeResolved);` : `
  // A turned hem: the fold is slightly proud and a single row of stitching holds it.
  float hem = 1. - smoothstep(.0118 - edgeWidth, .0118 + edgeWidth, edgeMetres);
  diffuseColor.rgb *= 1. + .05 * hem;
  float hemStitch = 1. - smoothstep(.0004, .0004 + edgeWidth, abs(edgeMetres - .0105));
  wrinkleDelta += (.00023 * reliefSlope(.0118 - edgeWidth, .0118 + edgeWidth, edgeMetres)
    - .00012 * reliefSlope(.0004, .0004 + edgeWidth, abs(edgeMetres - .0105))) * edgeResolved;
  diffuseColor.rgb = mix(diffuseColor.rgb, diffuseColor.rgb * 1.3 + .015, hemStitch * .5 * edgeResolved);`}`,
});

/**
 * Dress a solver cloth surface as a garment: a shell with thickness, a woven face and a plainer
 * reverse, seams shown as seams and edges finished. `flat` holds each vertex's position on the
 * flat pattern in metres (two numbers per vertex), which is what lays the weave along the grain.
 */
export function dressCloth(topology: GarmentTopology, flat: ArrayLike<number>, fabric: Fabric, options: DressOptions = {}) {
  // The visual allowance for face, reverse and hem is independent of IPC thickness.
  const shell = new ClothShell(topology, options.thickness ?? Math.min(fabric.thickness * 0.55, 0.0011),
    options.sewn, options.roundOutline ? 1 : 0);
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
  shell.attribute("seamDistance", distanceTo(seamEdges, flat, topology), 1);
  shell.attribute("cutDistance", distanceTo(cutEdges, flat, topology), 1);
  const tintAmount = { value: 0 };
  const face = clothMaterial(fabric, false, hook(options.edge ?? "hem", tintAmount));
  // The reverse carries the same seams, hems and piece colours: a piece seen from behind is still that piece.
  const reverse = clothMaterial(fabric, true, hook(options.edge ?? "hem", tintAmount));
  // Lines drawn on the cloth must not fight with it for depth.
  for (const { material } of [face, reverse]) { material.polygonOffset = true; material.polygonOffsetFactor = 1; material.polygonOffsetUnits = 1; }
  // Across a cut edge the front and back UVs coincide. A tangent-space
  // normal map or silk highlight there has no well-defined tangent frame.
  const rim = new THREE.MeshStandardMaterial({ color: fabric.colour, roughness: 1 });
  const materials: THREE.Material[] = [face.material, reverse.material, rim];
  const mesh = new THREE.Mesh<THREE.BufferGeometry, THREE.Material | THREE.Material[]>(shell.geometry, materials);
  mesh.castShadow = mesh.receiveShadow = true;
  mesh.frustumCulled = false;   // the cloth moves every frame; the camera always frames the whole exhibit
  return {
    mesh, shell, materials,
    /** How much of each piece's own colour shows over the cloth's (0 none, 1 all). Set the colours with `tints`. */
    tintAmount,
    /** One colour per solver vertex (r, g, b in 0..1), usually constant over a cut piece. */
    tints: (colours: ArrayLike<number>) => { shell.attribute("tint", colours, 3); },
    /** Scales the fine wrinkles drawn where the cloth is compressed. */
    wrinkleGain: face.uniforms.wrinkleGain,
    /** Move the garment to the solver's vertex positions (y up). */
    update: (points: ArrayLike<number>) => shell.update(points, options.form?.()),
    dispose() { shell.dispose(); face.dispose(); reverse.dispose(); rim.dispose(); },
  };
}
