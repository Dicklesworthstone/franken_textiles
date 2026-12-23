"use client";

import { type ReactNode, useEffect, useRef, useState } from "react";
import * as T from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { RoundedBoxGeometry } from "three/addons/geometries/RoundedBoxGeometry.js";
import { mergeGeometries, mergeVertices } from "three/addons/utils/BufferGeometryUtils.js";
import { fullControls } from "./viewControls";
import { PlaybackMark } from "../InlineFilm";
import { replayAsset } from "../replayAsset";
import {cuttingTable,sampleIndex} from "../construction/replay";
import { dressCloth, unfoldCords, type CuffFinish } from "./garment";
import { makeTrim, pelisseTies, type RecordedTrim } from "./trim";
import { insetDisplayForm } from "./cloth";
import { portraitPose, wardrobeInset } from "./portrait";
import { MATERIALS } from "../doll/materials";
import { recordedSundress, skinMaterial } from "../doll/form";
import { skinColours, type Finish } from "../doll/figure";
import { dressDetails } from "../sundress/styling";
import { useCoveredDepth, type Fabric } from "./weave";
import { costumeShadows, dyeToneMapping, formMaterial, lightStudio, prepareRenderer, shadowFloor } from "./studio";
import "./solver-drape.css";

// From flat pattern to sewn article: a replay of one packaged `ftx drape` run (scripts/prepare-hussar-drape.py).
// Panels bend independently on the cutting table before the cut to the recorded sewing states.
// The flat pattern stays in view underneath, in the same colours.
//
// What this file adds is display only, and each exhibit's method note says so: cloth thickness and weave,
// smoothing between solver points, the piece colours and threads, cord drawn along the pattern's decoration
// lines, an optional jacket mount, and the form drawn slightly inside its solved surface.

export interface DrapeInfo { frames: number; phases: { fold: number; zip: number; sew: number; drape: number }; sourceFrames: number[] }
/** Where the camera looks (metres above the floor), half the height it shows, and its angle round the form. */
export interface DrapeView { target: number; span: number; yaw: number; fitWidth?: boolean; reach?: number; headwear?: boolean; footwear?: boolean; elevation?: number; cuffPanel?: string }
export interface DrapeLook {
  fabric: Fabric; edge?: "braid" | "hem"; cord?: string; button?: string;
  /** A front opening joined in the solver but still bound on both sides. */
  boundOpening?: string;
  cuffs?: (flat: Float32Array, panels: Package["panels"], seams: Package["seams"]) => CuffFinish | undefined;
}
type Pose = (yaw: number, targetCm: number, spanCm: number) => void;
declare global { interface Window { ftxHussarFrame?: Pose; ftxDressFrameDrape?: Pose; ftxMakingFrame?: Pose } }

export interface SolverDrapeProps {
  /** The packaged drape without its extension: `<source>.json` and `<source>.gz`. */
  source: string;
  recording: { sourcePc2Sha256: string; layoutIntegrity: string; geometryIntegrity: string };
  looks: Record<string, DrapeLook>; look: string;
  views: Record<string, DrapeView>; view: { preset: string };
  /** Show the form as a jacket mount, ending it this far above the floor (metres) with a plate and a pole. */
  mountAt?: number;
  /** End the form at the narrowest section of its neck under a turned cap, as a tailor's form (the drape room's
   *  rule, with its search window scaled to the form's height): for the child forms, whose own face reads badly. */
  headless?: boolean;
  /** With `headless`: keep the head but smooth it into a plain mannequin head with no face (for a figure that
   *  wears a hat or helmet), instead of ending the form at the neck. */
  head?: "smooth";
  /** Only for the adult standing sundress. A new selection returns to the dressed frame. */
  sundressFigure?: { finish: Finish };
  /** Modelled, not draped, pieces worn with the outfit (hats, helmets, belts, boots, braid ornaments, fur): a
   *  `ftx-outfit-accessories/1` file built from the settled drape (scripts/outfit-accessories.py), shown on the
   *  settled garment only. */
  accessories?: string;
  /** Outfit id for a display-only stance on the settled frame. */
  portrait?: string;
  onRecorded?: () => void;
  /** Wardrobe lighting, sewn-edge refinement and braid shading also apply to garments worn alone. */
  wardrobe?: boolean;
  /** What the canvas is, for a screen reader. */
  label: string;
  /** A readable name for a packaged panel, such as "Front, right" for `dolman_front.R`. */
  pieceName?: (panel: string) => string;
  /** With `?capture=1` in the address, the window function that poses the camera for a film script. */
  captureHook?: "ftxHussarFrame" | "ftxDressFrameDrape" | "ftxMakingFrame";
  className?: string;
  /** Open on the settled endpoint without playing the making, as for a visitor who prefers no motion (for a
   *  stage that swaps one drape for another in place); Play still replays it. */
  opensFinished?: boolean;
  /** Mirrored patterns may carry the complete button layout on both fronts.
   *  When fastened, only the overlapping panel wears those buttons. */
  buttonFront?: "L" | "R";
  buttonDiameterMm?: number;
  /** The two short marks at centre front close on a single pelisse toggle. */
  pairedToggles?: boolean;
  /** Only the exposed facing of a double-breasted coat carries piping. */
  pipedFront?: "L" | "R";
  /** Each piece in its own cloth once sewn, as on its pattern sheet: the colour of each cloth the package names (a
   *  piece's `cloth`, and the applied pieces drawn on a draped one, its `patches`; "A / B" is cut A on the wearer's
   *  right and B on the left), and the colour of each kind of braid (soutache, embroidery). A look, not a fabric. */
  cloths?: { colours: Record<string, string>; trims?: Record<string, string>; finishes?: Record<string, Fabric>;
    foldNormals?: Record<string, number[]>; continuousBand?: string };
  /** Captions laid over the stage. */
  children?: ReactNode;
  onFailure?: () => void;
}

interface Package extends RecordedTrim {
  seams: Record<string, { side_a: number[]; side_b: number[] }>;
  frames: number[]; phases: DrapeInfo["phases"];
  /** The cloth of each draped piece (by instance), and applied pieces as outlines on the board (x, z pairs, metres). */
  cloth?: Record<string, string>; patches?: { instance: string; cloth: string; outline: number[] }[];
}
interface Outline { panel: string; path: string; colour: string; at: [number, number] }
interface Sheet { box: [number, number, number, number]; pieces: Outline[] }

// How far from the axis counts as trunk and legs, not arms and hands, when the form is cut for a mount; and how
// far inside the solver's surface the form is drawn, so flat cloth facets over a curved arm do not show it through.
const TRUNK_HALF_WIDTH = 0.27, FORM_INSET = 0.0025;

// The costume finishes borrow wool as a colour and lighting base. Use
// the posing room's visual gauges for the named inserts, never its
// mechanical presets. The recording still owns all solver coordinates.
const insertGauge = new Map([
  ["yellow satin", MATERIALS.find(m => m.id === "satin")!.look.thickness],
  ["white linen", MATERIALS.find(m => m.id === "linen")!.look.thickness],
  ["tan leather", MATERIALS.find(m => m.id === "leather")!.look.thickness],
]);
// One colour per cut piece while it is being assembled; a mirrored pair shares its colour.
const PIECE_COLOURS = ["#c9785c", "#d9b25f", "#7fa6a0", "#8c8fb8", "#b98fb0", "#9cb37a", "#6f9bc0", "#c2a878", "#d08f6b", "#a8a59c"];
const STAGES = ["Cut flat", "Shape the panels", "Seams sewn", "Hung under gravity"] as const;
const stem = (panel: string) => panel.replace(/\.[RLC]$/, "");
/** A visitor who prefers no motion, and a film capture, start on the finished garment and not on the flat cut. */
const startsFinished = () => matchMedia("(prefers-reduced-motion: reduce)").matches || new URLSearchParams(location.search).has("capture");

/** Which of the four stages a kept frame belongs to. */
function stageOf(info: DrapeInfo, index: number) {
  const f = info.sourceFrames[index], { fold, zip, sew } = info.phases;
  return f === 0 ? 0 : f < fold + zip - 1 ? 1 : f < fold + zip + sew ? 2 : 3;
}
/** The first kept frame of a stage; the last stage is entered at its end, the settled garment. */
function stageStart(info: DrapeInfo, stage: number) {
  if (stage >= 3) return info.frames - 1;
  if (stage === 1) return sampleIndex(info.sourceFrames,info.phases,info.phases.fold-1);
  for (let i = 0; i < info.frames; i++) if (stageOf(info, i) >= stage) return i;
  return info.frames - 1;
}
/** The outline of each cut piece on the flat pattern, as SVG paths in millimetres (y down). */
function patternSheet(pack: Package, flat: Float32Array, colours: Map<string, string>): Sheet {
  const box: [number, number, number, number] = [Infinity, Infinity, -Infinity, -Infinity], pieces: Outline[] = [];
  for (const [panel, [lo, hi]] of Object.entries(pack.panels)) {
    // An edge used by one triangle lies on the piece's outline; follow them head to tail.
    const next = new Map<number, number>(), twin = new Set<string>();
    for (let t = 0; t < pack.triangles.length; t += 3) {
      if (pack.triangles[t] < lo || pack.triangles[t] >= hi) continue;
      for (let k = 0; k < 3; k++) twin.add(pack.triangles[t + k] + ">" + pack.triangles[t + (k + 1) % 3]);
    }
    for (const edge of twin) { const [a, b] = edge.split(">").map(Number); if (!twin.has(b + ">" + a)) next.set(a, b); }
    let path = "", sx = 0, sy = 0, count = 0;
    while (next.size) {
      const first = next.keys().next().value as number;
      let v = first;
      do {
        const x = flat[v * 2] * 1000, y = -flat[v * 2 + 1] * 1000;
        path += (v === first ? "M" : "L") + x.toFixed(1) + " " + y.toFixed(1);
        box[0] = Math.min(box[0], x); box[1] = Math.min(box[1], y); box[2] = Math.max(box[2], x); box[3] = Math.max(box[3], y);
        sx += x; sy += y; count++;
        const to = next.get(v); next.delete(v); v = to ?? first;
      } while (v !== first && next.has(v));
      path += "Z";
    }
    if (count) pieces.push({ panel, path, colour: colours.get(stem(panel))!, at: [sx / count, sy / count] });
  }
  return { box, pieces };
}

/** A `ftx-outfit-accessories/1` file: modelled parts in the solver's frame (metres, z up, the wearer facing -y). */
interface Accessories { schema: string; coveredPatches?: number[]; parts: { id: string; material: string; colour: string; positions: number[]; indices: number[]; pile?: number; grizzle?: number }[] }

/** Surface finish by material kind: a look, as the cloth colours are. */
function accessoryMaterial(kind: string, colour: string) {
  const c = new T.Color(colour), side = T.DoubleSide;
  switch (kind) {
    case "brass": case "gold": return new T.MeshStandardMaterial({ color: c, metalness: 1, roughness: 0.3, side });
    case "silver": case "iron": return new T.MeshStandardMaterial({ color: c, metalness: 1, roughness: 0.34, side });
    case "forged": return new T.MeshStandardMaterial({ color: c, metalness: .7, roughness: .6, side });
    case "bullion": return new T.MeshStandardMaterial({ color: c, metalness: 0.85, roughness: 0.42, side });
    case "leather": return new T.MeshPhysicalMaterial({ color: c, roughness: .72, specularIntensity: .36, sheen: .12, sheenColor: c, side });
    case "patent": return new T.MeshPhysicalMaterial({ color: c, roughness: .3, clearcoat: .5, clearcoatRoughness: .16, envMapIntensity: .55, side });
    case "horn": case "enamel": return new T.MeshPhysicalMaterial({ color: c, roughness: 0.3, clearcoat: 0.6, side });
    case "bone": return new T.MeshPhysicalMaterial({ color: c, roughness: .5, clearcoat: .14, clearcoatRoughness: .4, side });
    case "fur": return new T.MeshStandardMaterial({ color: c, roughness: 1, side });
    default: return new T.MeshPhysicalMaterial({ color: c, roughness: .97, specularIntensity: .09, sheen: .27, sheenColor: c, side });
  }
}

// The static trims have no flat-pattern UVs. Blend three projections in
// metres so the grain wraps a rolled brim without a seam or camera shimmer.
function trimGrain() {
  const grain = new Uint8Array(128 * 128);
  let seed = 19;
  for (let i = 0; i < grain.length; i++) {
    seed = seed * 16807 % 2147483647;
    grain[i] = seed & 255;
  }
  const map = new T.DataTexture(grain, 128, 128, T.RedFormat);
  map.wrapS = map.wrapT = T.RepeatWrapping;
  map.generateMipmaps = true;
  map.minFilter = T.LinearMipmapLinearFilter;
  map.magFilter = T.LinearFilter;
  map.needsUpdate = true;
  return map;
}

function dressSurface(m: T.MeshStandardMaterial, kind: string, grain: T.Texture) {
  const felt = kind === "felt", leather = kind === "leather";
  m.onBeforeCompile = shader => {
    shader.uniforms.grain = { value: grain };
    shader.uniforms.fibre = { value: new T.Vector2(felt ? 9 : 6, leather ? .19 : felt ? .56 : .34) };
    const coords = "varying vec3 trimAt, trimFacing;\n";
    shader.vertexShader = coords + shader.vertexShader.replace("#include <begin_vertex>",
      "#include <begin_vertex>\ntrimAt = position; trimFacing = normal;");
    shader.fragmentShader = coords + "uniform sampler2D grain; uniform vec2 fibre;\n" +
      shader.fragmentShader.replace("#include <color_fragment>", `#include <color_fragment>
  vec3 weight = trimFacing * trimFacing;
  weight /= max(dot(weight, vec3(1.)), .0001);
  vec3 p = trimAt * fibre.x;
  float nap = dot(weight, vec3(texture2D(grain, p.yz).r, texture2D(grain, p.zx).r,
                               texture2D(grain, p.xy).r)) - .5;
  diffuseColor.rgb *= 1. + nap * fibre.y;`)
      .replace("#include <roughnessmap_fragment>", `#include <roughnessmap_fragment>
  roughnessFactor = clamp(roughnessFactor + .18 * nap, .04, 1.);`);
  };
}

/** Cut the form at an actual horizontal section, leaving out what lies on the side `depth` points to. Returns the
 * rim, two points a segment, moved `inset` inward. */
function clipForm(body: T.BufferGeometry, y: number, depth: number, axis: number, reach: number, inset: number) {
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
function endPlate(body: T.BufferGeometry, y: number, depth: number, axis: number, reach = Infinity) {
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

/** Soft contact below the two soles supplements the long directional shadow.
 * Coordinates here are already rotated into the studio's y-up frame. */
function shoeShadows(group: T.Group, soles: T.BufferGeometry, disposables: { dispose(): void }[]) {
  const xyz = soles.getAttribute("position"), point = new T.Vector3();
  soles.computeBoundingBox();
  const floor = soles.boundingBox!.min.y, middle = soles.boundingBox!.getCenter(point).x;
  const feet = [new T.Box3(), new T.Box3()];
  for (let i = 0; i < xyz.count; i++) {
    point.fromBufferAttribute(xyz, i);
    if (point.y < floor + .001) feet[Number(point.x > middle)].expandByPoint(point);
  }
  const shape = new T.PlaneGeometry(2, 2, 24, 32), positions = shape.getAttribute("position");
  const rgba = new T.BufferAttribute(new Float32Array(4 * positions.count), 4);
  for (let i = 0; i < positions.count; i++) {
    const r = Math.hypot(positions.getX(i), positions.getY(i));
    rgba.setXYZW(i, 1, 1, 1, 1 - T.MathUtils.smoothstep(r, .34, 1));
  }
  shape.setAttribute("color", rgba);
  const shade = new T.MeshBasicMaterial({ color: 0x0b0704, vertexColors: true, transparent: true,
    opacity: .55, depthWrite: false, toneMapped: false });
  disposables.push(shape, shade);
  for (const foot of feet) {
    if (foot.isEmpty()) continue;
    const size = foot.getSize(point), patch = new T.Mesh(shape, shade);
    foot.getCenter(patch.position);
    patch.position.y = floor - .00025;
    patch.rotation.x = -Math.PI / 2;
    patch.scale.set(size.x/2 + .035, size.z/2 + .042, 1);
    group.add(patch);
  }
}

/** Turn the modelled pieces upright with the body. */
function wornPieces(worn: Accessories, disposables: { dispose(): void }[], pose?: ReturnType<typeof portraitPose>) {
  const group = new T.Group(), grain = trimGrain();
  disposables.push(grain);
  for (const part of worn.parts) {
    if (!part.indices.length) continue;
    const g = new T.BufferGeometry();
    g.setAttribute("position", new T.Float32BufferAttribute(part.positions, 3)); g.setIndex(part.indices);
    g.rotateX(-Math.PI / 2);
    pose?.(g.attributes.position.array as Float32Array, part.id);
    g.computeVertexNormals();
    const m = accessoryMaterial(part.material, part.colour), mesh = new T.Mesh(g, m);
    if (["cloth", "felt", "leather", "forged"].includes(part.material)) dressSurface(m, part.material, grain);
    mesh.castShadow = mesh.receiveShadow = true; mesh.name = part.id; group.add(mesh);
    disposables.push(g, m);
    if (part.id === "sole") shoeShadows(group, g, disposables);
    if (part.material === "fur") group.add(furPile(g, part.colour, disposables, part.pile, part.grizzle));
  }
  return group;
}

/** Tapered tufts rooted in the trim triangles. Sample by area so the density stays
 *  even around a bend and over the top of a collar, without planar UV seams. `grizzle`
 *  (0-1) bands the hairs as on a wild pelt: pale at the base, dark tips in drifts, white
 *  guard hairs. */
function furPile(base: T.BufferGeometry, colour: string, disposables: { dispose(): void }[], pile = 0.02, grizzle = 0) {
  const pos = base.getAttribute("position"), norm = base.getAttribute("normal"), ids = base.getIndex()!;
  const a = new T.Vector3(), b = new T.Vector3(), c = new T.Vector3(), tmp = new T.Vector3();
  const area = new Float64Array(ids.count / 3);
  let total = 0;
  for (let i = 0; i < ids.count; i += 3) {
    a.fromBufferAttribute(pos, ids.getX(i));
    b.fromBufferAttribute(pos, ids.getX(i + 1)).sub(a);
    c.fromBufferAttribute(pos, ids.getX(i + 2)).sub(a);
    total += b.cross(c).length() * .5;
    area[i / 3] = total;
  }
  // Groom the fibres in locks instead of radiating straight bristles from a shell.
  // One triangle per tuft. The normal and colour must agree on both faces of a fibre.
  const count = Math.min(85000, Math.ceil(total * 680000));
  const xyz = new Float32Array(count * 9), normals = new Float32Array(xyz.length), colours = new Float32Array(xyz.length);
  const lay = new T.Vector3(), tip = new T.Vector3();
  let seed = 7;
  const random = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  for (let i = 0, f = 0; i < count; i++) {
    const at = (i + random()) * total / count;
    while (area[f] <= at && f < area.length - 1) f++;
    const s = Math.sqrt(random()), t = s * random();
    const sample = (attribute: typeof pos, out: T.Vector3) => out.fromBufferAttribute(attribute, ids.getX(3*f)).multiplyScalar(1-s)
      .addScaledVector(tmp.fromBufferAttribute(attribute, ids.getX(3*f+1)), s-t)
      .addScaledVector(tmp.fromBufferAttribute(attribute, ids.getX(3*f+2)), t);
    const root = sample(pos, a), normal = sample(norm, b).normalize(), k = i * 9;
    const wave = Math.sin(83*root.x + 19*root.y + 45*root.z + 1.6*Math.sin(58*root.z - 12*root.y));
    const lock = Math.sin(310*root.x + 57*root.y + 174*root.z + 2.8*wave);
    lay.set(.22*wave + .08*lock + .12*(random()-.5), -1, .19*wave + .12*(random()-.5));
    lay.addScaledVector(normal, -lay.dot(normal));
    const length = pile * (.48 + .46*random() + .09*lock);
    tip.copy(root).addScaledVector(normal, length*(.52 + .18*random())).addScaledVector(lay, length*.78);
    const width = c.set(random()-.5, random()-.5, random()-.5).cross(tmp.subVectors(tip, root))
      .normalize().multiplyScalar(.0006 + .00072*random());
    tmp.copy(root).sub(width).toArray(xyz, k);
    tmp.copy(root).add(width).toArray(xyz, k+3);
    tip.toArray(xyz, k+6);
    // Dark underfur, paler tips, and a guard hair here and there that catches the light.
    let shade = .78 + .34*random() + .15*wave + .12*lock, tipShade = random() < .14 ? 2.3 : 1.5, rootShade = .5;
    if (grizzle) {
      const drift = Math.sin(37*root.x + 5*wave) * Math.sin(29*root.y - 17*root.z + 1.3);
      const tone = random() < .42 + .34*drift ? .3 : random() < .22 ? 2.5 : 1.55;
      shade = T.MathUtils.lerp(shade, .92 + .2*random() - .22*drift, grizzle);
      tipShade = T.MathUtils.lerp(tipShade, tone, grizzle);
      rootShade = T.MathUtils.lerp(rootShade, .95, grizzle);
    }
    for (let j = 0; j < 9; j += 3) {
      normal.toArray(normals, k+j);
      colours.fill(shade * (j === 6 ? tipShade : rootShade), k+j, k+j+3);
    }
  }
  const g = new T.BufferGeometry();
  for (const [name, data] of Object.entries({ position: xyz, normal: normals, color: colours })) g.setAttribute(name, new T.BufferAttribute(data, 3));
  const m = new T.MeshPhysicalMaterial({ color: colour, vertexColors: true, roughness: 1, side: T.DoubleSide,
    sheen: .45, sheenRoughness: .8, sheenColor: new T.Color(colour), specularIntensity: .07 });
  m.onBeforeCompile = shader => {
    // Each vertex carries the coat normal, independent of the random winding
    // of its strand. Undo Three's back-face flip for this material only.
    shader.fragmentShader = shader.fragmentShader.replace("#include <normal_fragment_begin>",
      "#include <normal_fragment_begin>\nnormal *= faceDirection;\n");
  };
  disposables.push(g, m);
  return new T.Mesh(g, m);
}

/** A linen milliner's block sized from the form, with a tapered jaw below the hat band. */
function smoothHead(body: T.BufferGeometry) {
  const pos = body.getAttribute("position"), bb = body.boundingBox!, height = bb.max.y - bb.min.y;
  let neckY = bb.max.y - 0.15 * height, narrowest = Infinity;
  const cx = (bb.min.x + bb.max.x) / 2;
  for (let y = bb.max.y - 0.21 * height; y < bb.max.y - 0.10 * height; y += 0.002) {
    let half = 0;
    for (let i = 0; i < pos.count; i++) if (Math.abs(pos.getY(i) - y) < 0.002 && Math.abs(pos.getX(i) - cx) < 0.08) half = Math.max(half, Math.abs(pos.getX(i) - cx));
    if (half > 0 && half < narrowest) { narrowest = half; neckY = y; }
  }
  const head = new T.Box3(), v = new T.Vector3();
  for (let i = 0; i < pos.count; i++) if (pos.getY(i) > neckY + 0.025 && Math.abs(pos.getX(i) - cx) < 0.12) head.expandByPoint(v.fromBufferAttribute(pos, i));
  const c = head.getCenter(new T.Vector3()), size = head.getSize(new T.Vector3());
  const bottom = neckY - 0.01, heightToCrown = head.max.y + 0.004 - bottom;
  // The millinery is cut over this same elliptical crown (items.py stage_egg).
  // A fuller spline here used to show a strip of the form through fitted hats.
  // A narrow chin set back over the neck: a stand collar shows all round below it, as on a child, instead of
  // disappearing behind a broad jaw. Only the lower half changes; the crown the hats are cut over is the same.
  // The last control point gives the join a vertical tangent. Sample the
  // crown itself from the exact hat ellipse.
  const jaw = [[0, 0], [.24, .025], [.48, .105], [.77, .25], [.965, .398], [1, .5], [.965, .602]];
  const curve = new T.SplineCurve(jaw.map(([r,y]) => new T.Vector2(r,y)));
  const profile = Array.from({ length: 21 }, (_, i) => curve.getPoint(i / 24));
  for (let i = 1; i <= 24; i++) {
    const a = i * Math.PI / 48;
    profile.push(new T.Vector2(Math.cos(a), .5 + .5 * Math.sin(a)));
  }
  const block = new T.LatheGeometry(profile, 56);
  const points = block.getAttribute("position");
  for (let i = 0; i < points.count; i++) {
    const y = points.getY(i), chin = 1 - T.MathUtils.smoothstep(y, 0, .56);
    points.setXYZ(i, c.x + size.x * .46 * points.getX(i), bottom + heightToCrown * y,
      c.z + size.z * (points.getZ(i) * .45 + .09 * chin - .02));
  }
  block.computeVertexNormals();
  // LatheGeometry splits the first and last meridians for UVs. The chin
  // reshaping above must still shade continuously across centre front.
  const normals = block.getAttribute("normal"), average = new T.Vector3(), other = new T.Vector3();
  for (let j = 0; j < profile.length; j++) {
    const end = points.count - profile.length + j;
    average.fromBufferAttribute(normals, j).add(other.fromBufferAttribute(normals, end)).normalize();
    for (const index of [j, end]) normals.setXYZ(index, average.x, average.y, average.z);
  }
  // End the solved neck in one clean section just under a small child's jaw, and carry it up inside the head as a
  // plain column, or an open collar shows where the body stops. As wide as the narrowest section and standing on
  // its nape, the column lies within the solved body, so it cannot meet the cloth.
  let nape = Infinity;
  for (let i = 0; i < pos.count; i++) if (Math.abs(pos.getY(i) - neckY) < 0.005 && Math.abs(pos.getX(i) - cx) < 0.02) nape = Math.min(nape, pos.getZ(i));
  const middle = nape + narrowest, rim = clipForm(body, neckY - 0.012, 1, cx, 0.12, 0), neck: T.Vector3[] = [];
  const above = (p: T.Vector3, y: number) => {
    const angle = Math.atan2(p.x - cx, p.z - middle);
    return new T.Vector3(cx + narrowest * Math.sin(angle), y, middle + narrowest * Math.cos(angle));
  };
  for (let i = 0; i + 1 < rim.length; i += 2) {
    // It starts a little inside the neck, whose own display inset would otherwise open a slit at the join.
    let a = rim[i].clone().setY(rim[i].y - 0.004), b = rim[i + 1].clone().setY(rim[i + 1].y - 0.004);
    for (const y of [null, neckY + 0.004, bottom + heightToCrown * .3]) {
      const l = y === null ? rim[i] : above(a, y), r = y === null ? rim[i + 1] : above(b, y);
      neck.push(a, b, l, l, b, r); a = l; b = r;
    }
  }
  const column = mergeVertices(new T.BufferGeometry().setFromPoints(neck), 1e-5);
  column.computeVertexNormals();
  block.deleteAttribute("uv");
  return mergeGeometries([block, column]);
}

export default function SolverDrape(props: SolverDrapeProps) {
  const { source, recording, mountAt, headless, head: headMode, accessories, buttonFront, buttonDiameterMm, pairedToggles, pipedFront, label, captureHook, className, pieceName } = props;
  const wardrobe = props.wardrobe || !!accessories;
  const root = useRef<HTMLDivElement>(null), host = useRef<HTMLDivElement>(null), apply = useRef<(() => void) | null>(null);
  const [info, setInfo] = useState<DrapeInfo | null>(null), [sheet, setSheet] = useState<Sheet | null>(null);
  const [frame, setFrame] = useState(-1), [playing, play] = useState(false), [failed, setFailed] = useState(false), [tinted, keepTint] = useState(false);
  const latest = useRef({ ...props, frame, tinted }), began = useRef(0), offered = useRef(false), ticking = useRef(0);
  const fail = useRef(() => { setFailed(true); play(false); latest.current.onFailure?.(); });
  // Fits the camera to the frame on show again; set once the recording has loaded.
  const refit = useRef(() => {});

  // Applied trim and accessories are inspected on the dressed frame. Selecting one during a
  // replay should take the visitor there, even on a second click. Apply
  // the frame and camera together to avoid drawing the old cut in between.
  useEffect(() => {
    const selected = props.view !== latest.current.view;
    const view = props.views[props.view.preset];
    // A queued playback tick can still arrive after a switch to Portrait.
    // Keep the display pinned to the endpoint until playback takes ownership.
    const pickedFigure = props.sundressFigure && props.sundressFigure !== latest.current.sundressFigure;
    if (pickedFigure) offered.current = true;
    const finish = info && (props.portrait || pickedFigure || (selected && (view?.headwear || view?.footwear || view?.cuffPanel)));
    const index = finish ? info.frames - 1 : frame;
    latest.current = { ...props, frame: index, tinted };
    // Without the cancel, the next tick would queue its own frame after this one and stop the replay part-way.
    if (finish && (playing || frame !== index)) { cancelAnimationFrame(ticking.current); play(false); setFrame(index); }
    apply.current?.();
  });

  // Play the making once, the first time most of the stage is on screen. A visitor who prefers no motion
  // starts on the finished garment and can play or scrub. (The opening frame itself is set when the drape loads.)
  useEffect(() => {
    if (failed || !info || offered.current) return;
    if (startsFinished() || latest.current.opensFinished) { offered.current = true; return; }
    const threshold = 0.55;
    const watch = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting || entry.intersectionRatio < threshold || offered.current) return;
      offered.current = true; began.current = performance.now(); play(true); watch.disconnect();
    }, { threshold });
    watch.observe(host.current!);
    return () => watch.disconnect();
  }, [failed, info]);
  useEffect(() => {
    if (!playing || !info) return;
    // The flat cut is held long enough to be read, and each new stage a moment, before the frames run on.
    const due: number[] = []; let clock = 0;
    for (let i = 0; i < info.frames; i++) { due.push(clock); clock += i === 0 ? 1500 : stageOf(info, i) !== stageOf(info, i - 1) ? 620 : 150; }
    const tick = (now: number) => {
      const elapsed = now - began.current; let next = info.frames - 1;
      for (let i = 0; i < info.frames; i++) if (due[i] > elapsed) { next = Math.max(0, i - 1); break; }
      setFrame(next);
      if (next < info.frames - 1) ticking.current = requestAnimationFrame(tick); else play(false);
    };
    const hidden = () => { if (document.hidden) play(false); };
    document.addEventListener("visibilitychange", hidden);
    ticking.current = requestAnimationFrame(tick);
    return () => { cancelAnimationFrame(ticking.current); document.removeEventListener("visibilitychange", hidden); };
  }, [playing, info]);
  function replay() {
    if (!info) return;
    if (playing) { play(false); return; }
    props.onRecorded?.();
    offered.current = true; setFrame(0); began.current = performance.now(); play(true);
  }
  function jump(stage: number) {
    if (!info) return;
    props.onRecorded?.(); offered.current = true; play(false);
    const to = stageStart(info, stage);
    // Choosing the flat or the shaped pieces again, after turning or zooming them, fits them to the view again.
    if (stage < 2 && to === frame) refit.current(); else setFrame(to);
  }

  useEffect(() => {
    // The error message replaces the canvas without unmounting the wardrobe.
    // On failure run the previous cleanup and leave the detached stage alone.
    const surface = host.current;
    if (failed || !surface) return;
    const abort = new AbortController(), { signal } = abort;
    let renderer: T.WebGLRenderer;
    try { renderer = new T.WebGLRenderer({ alpha: true, antialias: true }); } catch { fail.current(); return; }
    renderer.setClearColor(0, 0); prepareRenderer(renderer);
    const el = renderer.domElement; el.tabIndex = 0; el.setAttribute("role", "img"); el.setAttribute("aria-label", label);
    surface.appendChild(el);
    const scene = new T.Scene(), camera = new T.OrthographicCamera(-1, 1, 1, -1, 0.05, 12);
    const orbit = new OrbitControls(camera, el);
    orbit.minZoom = 0.6; orbit.maxZoom = 5; orbit.rotateSpeed = 0.72;
    orbit.minPolarAngle = 0.3; orbit.maxPolarAngle = 1.85;
    // A film script poses the camera itself, on every frame.
    const filming = !!captureHook && new URLSearchParams(location.search).has("capture");
    // Hands the camera back to the film, or with `turned` only fits the view again the way it now faces; set once
    // the recording has loaded.
    let followAgain: (turned?: boolean) => void = () => {};
    const studio = lightStudio(renderer, scene, "warm");
    if (wardrobe) {
      // Hold each dye at its own depth, so navy, bottle green and crimson stay dark and the gold stays gold.
      renderer.toneMapping = dyeToneMapping();
      renderer.toneMappingExposure = 1;
      scene.environmentIntensity = .30;
      studio.key.intensity = 4.4;
      // Keep the shadows of buttons and braid attached at millimetre scale.
      studio.key.shadow.normalBias = .00055;
      studio.key.shadow.radius = 2;
      studio.key.shadow.autoUpdate = false;
    }
    const form = formMaterial(), body = new T.BufferGeometry();
    if (wardrobe) useCoveredDepth(form);
    const disposables: { dispose(): void }[] = [];
    // The camera shows `span` either side of its target vertically and at least `reach` either side horizontally.
    let span = 0.5, reach = 0.34, aspect = 1, steered = false;
    // The pieces are on the cutting table, laid out and framed for the shape of the view.
    let onTable = false;
    // Where the form stands in the solver's frame: its floor height and the middle of its footprint.
    const stand = new T.Vector3();
    const shadows = wardrobe && costumeShadows(renderer);
    if (shadows) disposables.push(shadows);
    let dressed = false, orienting = false;
    const draw = () => dressed && shadows ? shadows.draw(scene, camera) : renderer.render(scene, camera);
    const orbitChanged = () => { if (!orienting) draw(); };
    const project = () => {
      const half = Math.max(span, reach / aspect);
      Object.assign(camera, { left: -half * aspect, right: half * aspect, top: half, bottom: -half });
      camera.updateProjectionMatrix();
    };
    function orient(yaw: number, target: number, half: number, wide = 0.34, elevation = 0.07, x=stand.x, z=stand.z) {
      span = half; reach = wide; camera.zoom = 1; project(); orbit.target.set(x, stand.y + target, z); view3d.retarget(orbit.target);
      camera.position.set(4 * Math.sin(yaw) * Math.cos(elevation), 4 * Math.sin(elevation), 4 * Math.cos(yaw) * Math.cos(elevation)).add(orbit.target);
      // A preset also changes garment tint and trim visibility. Let the
      // caller draw once after those changes, including on the opening frame.
      orienting = true;
      try { orbit.update(); } finally { orienting = false; }
    }
    let width = 0, height = 0;
    const resize = () => {
      const w = surface.clientWidth, h = surface.clientHeight;
      if (!w || !h || (width === w && height === h)) return;
      width = w; height = h;
      aspect = w / h; renderer.setSize(w, h, false); project();
      if (!apply.current) return;
      if (onTable && !filming) followAgain(true); else draw();
    };
    const keydown = (e: KeyboardEvent) => {
      if (e.altKey || e.ctrlKey || e.metaKey) return;
      let yaw = orbit.getAzimuthalAngle(), lift = Math.PI / 2 - orbit.getPolarAngle();
      switch (e.key) {
        case "ArrowLeft": yaw -= 0.14; break; case "ArrowRight": yaw += 0.14; break;
        case "ArrowUp": lift += 0.1; break; case "ArrowDown": lift -= 0.1; break;
        case "+": case "=": camera.zoom = Math.min(orbit.maxZoom, camera.zoom * 1.15); camera.updateProjectionMatrix(); draw(); e.preventDefault(); steered = true; return;
        case "-": camera.zoom = Math.max(orbit.minZoom, camera.zoom / 1.15); camera.updateProjectionMatrix(); draw(); e.preventDefault(); steered = true; return;
        default: return;
      }
      e.preventDefault(); steered = true;
      const zoom = camera.zoom; orient(yaw, orbit.target.y - stand.y, span, reach, T.MathUtils.clamp(lift, -0.28, 0.66), orbit.target.x, orbit.target.z);
      camera.zoom = zoom; camera.updateProjectionMatrix(); draw();
    };
    const lost = (e: Event) => { e.preventDefault(); fail.current(); };
    const took = () => { steered = true; };
    const observer = new ResizeObserver(resize); observer.observe(surface); resize();
    orbit.addEventListener("change", orbitChanged); orbit.addEventListener("start", took);
    el.addEventListener("keydown", keydown); el.addEventListener("webglcontextlost", lost);
    const view3d = fullControls(orbit, el, { paint: draw, home: () => followAgain() });
    const pose: Pose = (yaw, targetCm, spanCm) => { steered = true; orient(yaw, targetCm / 100, spanCm / 100); draw(); };
    if (filming) window[captureHook] = pose;

    Promise.all([
      replayAsset(source + ".json", recording.layoutIntegrity, signal).then(r => r.json() as Promise<Package>),
      replayAsset(source + ".gz", recording.geometryIntegrity, signal).then(r => new Response(r.body!.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer()),
      accessories ? fetch(accessories, { signal }).then(r => { if (!r.ok) throw Error("accessories " + r.status); return r.json() as Promise<Accessories>; }) : Promise.resolve(null),
    ]).then(([pack, data, worn]) => {
      if (pack.sourcePc2Sha256 !== recording.sourcePc2Sha256) throw Error("The garment recording differs from its displayed report");
      if (signal.aborted) return;
      const head = new DataView(data), bodyCount = head.getUint32(0, true), indexCount = head.getUint32(4, true);
      const n = head.getUint32(8, true), frameCount = head.getUint32(12, true);
      if (n !== pack.vertices || frameCount !== pack.frames.length) throw Error("Mismatched packaged drape");
      let at = 16;
      const bodyXYZ = new Float32Array(data, at, bodyCount * 3); at += bodyCount * 12;
      const bodyIndex = new Uint32Array(data, at, indexCount); at += indexCount * 4;
      const flat = new Float32Array(data, at, n * 2); at += n * 8;
      const frames = new Float32Array(data, at, frameCount * n * 3);
      const drape: DrapeInfo = { frames: frameCount, phases: pack.phases, sourceFrames: pack.frames };
      body.setAttribute("position", new T.Float32BufferAttribute(bodyXYZ, 3)); body.setIndex(new T.BufferAttribute(bodyIndex, 1));
      // The solver's frame is z up with the wearer facing −y; the page's is y up, facing +z.
      body.rotateX(-Math.PI / 2); body.computeVertexNormals(); body.computeBoundingBox(); body.computeBoundingSphere();
      studio.frame(body.boundingSphere!.center, body.boundingSphere!.radius);
      const box = body.boundingBox!.clone();
      stand.set((box.min.x + box.max.x) / 2, box.min.y, (box.min.z + box.max.z) / 2);
      const floor = shadowFloor(box.min.y - 0.0005, 0.26); floor.mesh.position.x = stand.x; floor.mesh.position.z = stand.z;
      const mount = new T.Group(); scene.add(mount); mount.add(floor.mesh); disposables.push(floor);
      let headEgg: T.BufferGeometry | null = null;
      if (headless && headMode === "smooth") {
        // Keep a continuous milliner's form whether or not the costume includes a hat.
        headEgg = smoothHead(body);
      } else if (headless) {
        // DrapeRoomScene's tailor's form: the narrowest section within 80 mm of the axis, searched 10-21 % of the
        // form's height below its top (the drape room's 110-200 mm on its own form), ends the form under a cap.
        const at3 = body.getAttribute("position"), top = box.max.y, tall = top - stand.y;
        let neckY = top - 0.15 * tall, narrowest = Infinity;
        for (let y = top - 0.21 * tall; y < top - 0.10 * tall; y += 0.002) {
          let half = 0;
          for (let i = 0; i < at3.count; i++) if (Math.abs(at3.getY(i) - y) < 0.002 && Math.abs(at3.getX(i) - stand.x) < 0.08) half = Math.max(half, Math.abs(at3.getX(i) - stand.x));
          if (half > 0 && half < narrowest) { narrowest = half; neckY = y; }
        }
        const walnut = new T.MeshStandardMaterial({ color: "#4a3a31", roughness: 0.5, side: T.DoubleSide });
        const cap = new T.Mesh(endPlate(body, neckY, .013, stand.x).geometry, walnut);
        cap.castShadow = cap.receiveShadow = true; mount.add(cap); disposables.push(cap.geometry, walnut);
      }
      if (mountAt !== undefined) {
        // The solver draped the garment on the whole body. Below the line the pelvis and legs are left out
        // and a plate, a pole and a base are drawn, as on a museum jacket form.
        const hip = stand.y + mountAt, at3 = body.getAttribute("position");
        const inBand = (i: number) => at3.getY(i) > hip - 0.02 && at3.getY(i) < hip + 0.06;
        // The trunk's half-width at the line: the central run of offsets from the axis up to the first gap over 40 mm.
        // On a child's form the hanging arms cross the line beside the hip (the 870 mm form's trunk ends at 0.10 m and
        // its arms start at 0.19 m, inside TRUNK_HALF_WIDTH). The mesh's own spacing leaves gaps up to about 11 mm
        // (the adult hussar form), so without a wider gap the trunk is taken as TRUNK_HALF_WIDTH, as before.
        const offsets: number[] = [];
        for (let i = 0; i < at3.count; i++) { const off = Math.abs(at3.getX(i) - stand.x); if (inBand(i) && off < TRUNK_HALF_WIDTH) offsets.push(off); }
        offsets.sort((a, b) => a - b);
        let trunk = TRUNK_HALF_WIDTH;
        for (let k = 1; k < offsets.length; k++) if (offsets[k] - offsets[k - 1] > 0.04) { trunk = offsets[k - 1] + 0.01; break; }
        const wood = new T.MeshStandardMaterial({ color: "#4f4133", roughness: 0.58, side: T.DoubleSide }), iron = new T.MeshStandardMaterial({ color: "#2a2d2b", roughness: 0.46, metalness: 0.62 });
        const { geometry, centre } = endPlate(body, hip, -.018, stand.x, trunk);
        const plate = new T.Mesh(geometry, wood);
        const pole = new T.Mesh(new T.CylinderGeometry(0.014, 0.014, centre.y - stand.y, 24), iron); pole.position.set(centre.x, (centre.y + stand.y) / 2, centre.z);
        const foot = new T.Mesh(new T.CylinderGeometry(0.17, 0.19, 0.02, 56), iron); foot.position.set(centre.x, stand.y + 0.01, centre.z);
        for (const part of [plate, pole, foot]) { part.castShadow = part.receiveShadow = true; mount.add(part); disposables.push(part.geometry); }
        disposables.push(wood, iron);
      }
      const figure = new T.Mesh(body, form); figure.castShadow = figure.receiveShadow = true; mount.add(figure);
      const egg = headEgg && new T.Mesh(headEgg, form);
      if (egg) {
        egg.castShadow = egg.receiveShadow = true; mount.add(egg);
        disposables.push(egg.geometry);
      }
      const wardrobeParts: { dispose(): void }[] = [];
      const undress = () => { for (const part of wardrobeParts) part.dispose(); wardrobeParts.length = 0; };
      disposables.push({ dispose: undress });
      let extras: T.Group | undefined;

      const points = new Float32Array(n * 3);
      const upright = (index: number) => {
        const from = index * n * 3;
        for (let i = 0; i < n * 3; i += 3) { points[i] = frames[from + i]; points[i + 1] = frames[from + i + 2]; points[i + 2] = -frames[from + i + 1]; }
        return points;
      };
      const topology = { vertices: n, triangles: pack.triangles, seams: Object.values(pack.seams), panels: pack.panels };
      const sewn = Float32Array.from(upright(frameCount - 1));
      const dressedBounds = new T.Box3().setFromArray(sewn).union(box);
      const extent = dressedBounds.getSize(new T.Vector3());
      // Frame the visible millinery, including off-centre plumes. The
      // crown height alone misses their projection from a raised camera.
      const headForm = headEgg ? new T.Box3().setFromBufferAttribute(
        headEgg.getAttribute("position") as T.BufferAttribute) : null;
      let headBounds = headForm, footBounds: T.Box3 | null = null;
      function dressForm(pose?: ReturnType<typeof portraitPose>) {
        if (!worn) return;
        if (extras) { mount.remove(extras); undress(); }
        extras = wornPieces(worn, wardrobeParts, pose);
        if (egg) egg.position.y = -(pose?.seatDrop ?? 0);
        if (pose?.seatDrop) {
          // Place the stool just below the lowest part of the seated coat.
          const h = box.max.y - stand.y;
          let top = Infinity;
          for (let i = 0; i < points.length; i += 3) {
            if (points[i+2] < .15*h) top = Math.min(top, points[i+1] - stand.y);
          }
          const pad = new RoundedBoxGeometry(.43*h, .05*h, .32*h, 4, .017*h);
          const linen = new T.MeshStandardMaterial({ color: "#b69f7a", roughness: .95 });
          const seat = new T.Mesh(pad, linen);
          seat.position.set(0, stand.y + top - .025*h, .038*h);
          seat.castShadow = seat.receiveShadow = true;
          extras.add(seat);
          const wood = new T.MeshStandardMaterial({ color: "#67422c", roughness: .72 });
          const legHeight = top - .05*h;
          const leg = new T.CylinderGeometry(.016*h, .011*h, legHeight, 20);
          for (const x of [-.17, .17]) for (const z of [-.07, .15]) {
            const support = new T.Mesh(leg, wood);
            support.position.set(x*h, stand.y + legHeight/2, z*h);
            support.receiveShadow = support.castShadow = true;
            extras.add(support);
          }
          wardrobeParts.push(pad, linen, leg, wood);
        }
        mount.add(extras);
        dressedBounds.setFromArray(pose ? points : sewn).union(body.boundingBox!).expandByObject(extras, true);
        dressedBounds.getSize(extent);
        headBounds = headForm?.clone() ?? null;
        if (headBounds) {
          if (egg) headBounds.translate(egg.position);
          const neck = headBounds.min.y, temple = headBounds.max.y - .08;
          for (const piece of extras.children) {
            const bounds = new T.Box3().setFromObject(piece);
            if (bounds.min.y > neck-.035 && bounds.max.y > temple) headBounds.union(bounds);
          }
        }
        const feet = extras.children.filter(p => ["sole", "boots", "shoes", "gaiters"].includes(p.name));
        footBounds = feet.length ? feet.reduce((bounds, p) => bounds.expandByObject(p), new T.Box3()) : null;
      }
      const frameForm = (view:DrapeView) => {
        const sleeve = view.cuffPanel && pack.panels[view.cuffPanel];
        if (sleeve && dressed && garment) {
          const uv = garment.shell.geometry.getAttribute("cuffUv");
          const bounds = new T.Box3(), point = new T.Vector3();
          // Applied cuffs use the sleeve's wrist coordinates. A separate
          // sewn band is already the complete viewing region.
          for (let i = sleeve[0]; i < sleeve[1]; i++) {
            if (!uv || uv.getY(i) < .11) bounds.expandByPoint(point.fromArray(sewn, 3*i));
          }
          if (!bounds.isEmpty()) {
            const centre = bounds.getCenter(point);
            orient(view.yaw, centre.y-stand.y, view.span, view.span, view.elevation, centre.x, centre.z);
            return;
          }
        }
        if (view.footwear && footBounds && extras?.visible) {
          const centre = footBounds.getCenter(new T.Vector3()), size = footBounds.getSize(new T.Vector3());
          const tilt = view.elevation ?? .32, c = Math.abs(Math.cos(view.yaw)), s = Math.abs(Math.sin(view.yaw));
          const half = .56 * (size.y * Math.cos(tilt) + (size.x*s + size.z*c)*Math.sin(tilt));
          orient(view.yaw, centre.y-stand.y+.01, half+.015, .55*(size.x*c+size.z*s), tilt, centre.x, centre.z);
          return;
        }
        if (view.headwear && headBounds && extras?.visible) {
          const centre = headBounds.getCenter(new T.Vector3()), size = headBounds.getSize(new T.Vector3());
          const s = Math.abs(Math.sin(view.yaw)), c = Math.abs(Math.cos(view.yaw)), tilt = view.elevation ?? .12;
          const h = size.y*Math.cos(tilt) + (size.x*s + size.z*c)*Math.sin(tilt);
          orient(view.yaw, centre.y-stand.y, h*.54, (size.x*c+size.z*s)*.54, tilt, centre.x, centre.z);
          return;
        }
        const halfWidth = view.fitWidth ? 0.53*(extent.x*Math.abs(Math.cos(view.yaw))+extent.z*Math.abs(Math.sin(view.yaw))) : view.reach;
        // Plumes can extend well past a nominal crown. Reserve that space throughout sewing too.
        if (extras && mountAt === undefined && view.fitWidth) {
          const centre = dressedBounds.getCenter(new T.Vector3());
          const margin = egg?.position.y ? .58 : .548;
          orient(view.yaw, centre.y - stand.y, extent.y * margin, halfWidth, view.elevation, centre.x, centre.z);
        } else orient(view.yaw, view.target + (egg?.position.y ?? 0), view.span, halfWidth, view.elevation);
      };

      // One colour per cut piece, on the cloth while it is assembled and on the flat pattern under the stage.
      const colours = new Map<string, string>(), tints = new Float32Array(n * 3), tone = new T.Color();
      for (const [panel, [lo, hi]] of Object.entries(pack.panels)) {
        if (!colours.has(stem(panel))) colours.set(stem(panel), PIECE_COLOURS[colours.size % PIECE_COLOURS.length]);
        tone.set(colours.get(stem(panel))!);
        for (let v = lo; v < hi; v++) tone.toArray(tints, v * 3);
      }
      setSheet(patternSheet(pack, flat, colours));
      // Each piece's own cloth once sewn (cloths), else the look's one fabric: a piece of a cloth with no colour keeps it.
      const cloths = latest.current.cloths;
      const panelFabrics = cloths?.finishes && pack.cloth ? new Map<string, Fabric>() : undefined;
      let clothTints: Float32Array | null = null;
      if (cloths && pack.cloth) {
        const ct = clothTints = new Float32Array(n * 3), fabric = new T.Color(latest.current.looks[latest.current.look].fabric.colour);
        const finishes = new Map(Object.entries(cloths.finishes ?? {}));
        for (const [name, thickness] of insertGauge) {
          const swatch = finishes.get(name);
          if (swatch) finishes.set(name, { ...swatch, thickness });
        }
        const clothName = (label: string, panel: string) => {
          const [right, left = right] = label.split(" / ");
          return panel.endsWith(".L") ? left : right;
        };
        const colourOf = (label: string, panel: string) => {
          const hex = cloths.colours[clothName(label, panel)];
          return hex ? tone.set(hex) : tone.copy(fabric);
        };
        for (const [panel, [lo, hi]] of Object.entries(pack.panels)) {
          const label = pack.cloth[panel] ?? "";
          const swatch = finishes.get(clothName(label, panel));
          if (swatch) panelFabrics?.set(panel, swatch);
          colourOf(label, panel);
          for (let v = lo; v < hi; v++) tone.toArray(ct, v * 3);
        }
        // The mesh's own spacing on the board (median triangle edge), the smallest patch the colours can show.
        const edges: number[] = [];
        for (let t = 0; t < pack.triangles.length; t += 3 * 7) {
          const a = pack.triangles[t], b = pack.triangles[t + 1];
          edges.push(Math.hypot(flat[a * 2] - flat[b * 2], flat[a * 2 + 1] - flat[b * 2 + 1]));
        }
        edges.sort((p, q) => p - q);
        const spacing = edges[edges.length >> 1] ?? 0;
        const applied = new Set(worn?.coveredPatches);
        for (const [index, patch] of (pack.patches ?? []).entries()) {
          const range = pack.panels[patch.instance], ring = patch.outline;
          if (!range) continue;
          // A raised, pattern-mapped stripe already has both edges. Painting its coarse
          // host vertices too leaves sawteeth sticking out beyond the strip.
          if (applied.has(index)) continue;
          colourOf(patch.cloth, patch.instance);
          // A patch narrower than the mesh (a 10 mm stripe on a 20 mm mesh) would catch only scattered vertices: it
          // also takes the vertices within half a spacing of its outline, so it shows as an even band.
          let area = 0, perimeter = 0;
          for (let i = 0, j = ring.length - 2; i < ring.length; j = i, i += 2) {
            area += ring[j] * ring[i + 1] - ring[i] * ring[j + 1];
            perimeter += Math.hypot(ring[i] - ring[j], ring[i + 1] - ring[j + 1]);
          }
          // the shoelace sum is twice the area; a strip's width is twice its area over its perimeter
          const width = perimeter > 0 ? Math.abs(area) / perimeter : 0;
          const reach = width < 1.5 * spacing ? 0.5 * spacing : 0;
          for (let v = range[0]; v < range[1]; v++) {
            const x = flat[v * 2], y = flat[v * 2 + 1];
            let hit = false, near = Infinity;
            for (let i = 0, j = ring.length - 2; i < ring.length; j = i, i += 2) {
              const xi = ring[i], yi = ring[i + 1], xj = ring[j], yj = ring[j + 1];
              if ((yi > y) !== (yj > y) && x < xi + (y - yi) * (xj - xi) / (yj - yi)) hit = !hit;
              if (reach > 0) {
                const dx = xj - xi, dy = yj - yi, len2 = dx * dx + dy * dy;
                const u = len2 > 0 ? Math.max(0, Math.min(1, ((x - xi) * dx + (y - yi) * dy) / len2)) : 0;
                near = Math.min(near, Math.hypot(x - xi - u * dx, y - yi - u * dy));
              }
            }
            if (hit || near <= reach) tone.toArray(ct, v * 3);
          }
        }
      }
      // With cloths, the pieces turn from their assembly colours to their cloths' as the garment hangs (one tint array,
      // mixed again only when the mix changes); without, the tint fades out to the look's fabric.
      const mixed = clothTints ? new Float32Array(n * 3) : null;
      let mixedAt = -1;
      const tintTo = (pieceShare: number) => {
        if (!mixed || !clothTints) return pieceShare;
        if (pieceShare !== mixedAt) {
          for (let i = 0; i < mixed.length; i++) mixed[i] = tints[i] * pieceShare + clothTints[i] * (1 - pieceShare);
          garment!.tints(mixed); mixedAt = pieceShare;
        }
        return 1;
      };

      // The flat cut fills the opening view: the pieces lie on a board in front of the form.
      const cut = Float32Array.from(upright(0));
      const arrange = cuttingTable(cut, Object.values(pack.panels), upright(sampleIndex(pack.frames, pack.phases, pack.phases.fold - 1)));
      const boardBounds = new T.Box3(), boardCentre = new T.Vector3();
      const frameBoard = (turned: boolean) => {
        const yaw = turned ? orbit.getAzimuthalAngle() : 0, lift = turned ? Math.PI / 2 - orbit.getPolarAngle() : 0;
        boardBounds.setFromArray(points); boardBounds.getCenter(boardCentre);
        orient(yaw, boardCentre.y - stand.y, 0.5, 0, lift, boardCentre.x, boardCentre.z);
        const { half, aim } = view3d.extents(boardBounds, width, height);
        orient(yaw, aim.y - stand.y, half, 0, lift, aim.x, aim.z);
      };

      // Threads: each seam's two edges, point to matching point, until the seam has closed.
      const ends: number[] = [];
      const apart = (i: number, j: number) => Math.hypot(sewn[i * 3] - sewn[j * 3], sewn[i * 3 + 1] - sewn[j * 3 + 1], sewn[i * 3 + 2] - sewn[j * 3 + 2]);
      for (const seam of topology.seams) {
        const length = Math.min(seam.side_a.length, seam.side_b.length);
        if (!length) continue;
        const flipped = apart(seam.side_a[0], seam.side_b[0]) > apart(seam.side_a[0], seam.side_b[length - 1]);
        const i = Math.floor((length-1)/2);
        ends.push(seam.side_a[i], seam.side_b[flipped ? length - 1 - i : i]);
      }
      const threadXYZ = new T.BufferAttribute(new Float32Array(ends.length * 3), 3).setUsage(T.DynamicDrawUsage);
      const threadShape = new T.BufferGeometry().setAttribute("position", threadXYZ);
      const threadMaterial = new T.LineBasicMaterial({ color: "#f6ecd2", transparent: true, opacity: 0.62 });
      const threads = new T.LineSegments(threadShape, threadMaterial); threads.frustumCulled = false; scene.add(threads);
      disposables.push(threadShape, threadMaterial);
      function carryThreads() {
        const xyz = threadXYZ.array as Float32Array;
        for (let e = 0; e < ends.length; e += 2) {
          const a = ends[e] * 3, b = ends[e + 1] * 3;
          // A thread shorter than 2 mm has done its work.
          const closed = Math.hypot(points[a] - points[b], points[a + 1] - points[b + 1], points[a + 2] - points[b + 2]) < 0.002;
          for (let k = 0; k < 3; k++) { xyz[e * 3 + k] = points[a + k]; xyz[e * 3 + 3 + k] = points[(closed ? a : b) + k]; }
        }
        threadXYZ.needsUpdate = true;
      }

      const cords = unfoldCords(pack, flat, cloths?.foldNormals, cloths?.continuousBand);
      const trim = makeTrim({ triangles: pack.triangles, buttons: pack.buttons, cords }, sewn,
        { wardrobe, buttonFront, buttonDiameterMm, pairedToggles, pipedFront,
          ties: pairedToggles && worn ? pelisseTies(pack, flat) : undefined,
          toggleLift: worn?.parts.some(part => part.id === "fur_dark_brown_fur") ? .018 : 0 });
      scene.add(trim.group);
      disposables.push(trim);
      // `shownView` is the page's view object, not its name: choosing the same preset again is a new object, and
      // brings the camera back after the visitor has turned it.
      let garment: ReturnType<typeof dressCloth> | undefined, shownLook: string | undefined, shownFrame = -1, shownView: SolverDrapeProps["view"] | undefined;
      // Kept-frame indices: the first frame of sewing, the first under gravity, and the settled endpoint.
      const wrapped = stageStart(drape, 2), hung = frameCount - 1;
      let firstHung = frameCount - 1;
      for (let i = 0; i < frameCount; i++) if (stageOf(drape, i) === 3) { firstHung = i; break; }
      const surface = insetDisplayForm(body, worn
        ? wardrobeInset(box.min.y, box.max.y - box.min.y, FORM_INSET) : FORM_INSET);
      const rest = worn ? { points: surface.points.slice(), normals: body.attributes.normal.array.slice() } : null;
      let stance: string | undefined;
      if (headEgg) insetDisplayForm(headEgg, FORM_INSET);
      let shownTint: boolean | undefined;
      let shownFinish: Finish = "Linen";
      let human: T.Mesh<T.BufferGeometry, T.MeshPhysicalMaterial> | undefined;
      function change() {
        const next = latest.current, look = next.looks[next.look];
        const index = Math.max(0, Math.min(frameCount - 1, Math.round(next.frame < 0 ? frameCount - 1 : next.frame)));
        // Loading the sheet and updating playback controls do not alter the
        // 3D scene. A new view object still resets a manually steered camera.
        const portrait = index === hung ? next.portrait : undefined;
        const finish = index === hung ? next.sundressFigure?.finish ?? "Linen" : "Linen";
        if (index === shownFrame && portrait === stance && next.look === shownLook && next.view === shownView && next.tinted === shownTint && finish === shownFinish) return;
        // Another cloth on the same frame leaves the view as the visitor has set it.
        const moved = index !== shownFrame;
        if (finish !== shownFinish) {
          if (finish !== "Linen") {
            if (!human) {
              const full = recordedSundress(bodyXYZ, bodyIndex);
              full.pose(bodyXYZ, surface.points);
              human = new T.Mesh(full.geometry, skinMaterial());
              human.castShadow = human.receiveShadow = true;
              mount.add(human);
              disposables.push(human.geometry, human.material);
              disposables.push(dressDetails(human, () => {
                studio.key.shadow.needsUpdate = true;
                draw();
              }));
            }
            human.material.color.set(skinColours[finish]);
          }
          figure.visible = finish === "Linen";
          if (human) human.visible = !figure.visible;
          shownFinish = finish;
          studio.key.shadow.needsUpdate = true;
        }
        if (next.sundressFigure) el.dataset.finish = finish;
        shownTint = next.tinted;
        if (next.look !== shownLook) {
          if (garment) { scene.remove(garment.mesh); garment.dispose(); }
          garment = dressCloth(topology, flat, look.fabric, { sewn, panelFabrics, edge: look.edge ?? "hem",
            boundOpening: look.boundOpening ? pack.seams[look.boundOpening] : undefined,
            cuffs: look.cuffs?.(flat, pack.panels, pack.seams),
            roundOutline: wardrobe, form: () => wardrobe && mount.visible ? surface : undefined });
          garment.tints(tints); scene.add(garment.mesh); mixedAt = -1;
          trim.colour(look.cord, look.button, next.cloths?.trims);
          shownLook = next.look; shownFrame = -1;
        }
        const stage = stageOf(drape, index);
        const sourceIndex=sampleIndex(pack.frames,pack.phases,pack.frames[index]);
        const onBoard=pack.frames[sourceIndex]<pack.phases.fold;
        if (index !== shownFrame || portrait !== stance) {
          // Wrinkles are read off the settled cloth only: while pieces are still travelling they mean nothing.
          garment!.shell.detail = stage === 3 ? 1 : 0;
          upright(sourceIndex);
          const pose = portrait ? portraitPose(portrait, box.min.y, box.max.y - box.min.y, (box.max.x - box.min.x) / 2, worn?.parts) : undefined;
          pose?.(points, "cloth", pack.panels);
          if (rest && (portrait !== stance || !extras)) {
            if (portrait !== stance) {
              surface.points.set(rest.points);
              pose?.(surface.points);
              body.attributes.position.needsUpdate = true;
              if (pose) body.computeVertexNormals();
              else {
                body.attributes.normal.array.set(rest.normals);
                body.attributes.normal.needsUpdate = true;
              }
              body.computeBoundingBox(); body.computeBoundingSphere();
            }
            dressForm(pose);
            stance = portrait;
            el.dataset.pose = portrait ? "portrait" : "recorded";
          }
          if(onBoard)arrange(points, view3d.shape(width, height));
          mount.visible=!onBoard;
          dressed = wardrobe && index === frameCount - 1;
          if (extras) extras.visible = dressed;
          garment!.update(points, pose ? sewn : undefined);
          trim.update(garment!.shell, !!pose);
          threads.visible = stage === 1; if (threads.visible) carryThreads();
          studio.key.shadow.needsUpdate = true; shownFrame = index; el.dataset.frame = String(pack.frames[sourceIndex]);
          // The pieces on the table always fill the view, turned as the visitor has turned them. A camera set for them
          // means nothing on the form, nor the other way round. On the form, follow the making unless the visitor has
          // taken the camera.
          if (onBoard !== onTable && !filming) steered = false;
          onTable = onBoard;
          if (!steered || (onBoard && moved && !filming)) {
            const view = next.views[next.view.preset];
            if(onBoard) frameBoard(steered); else frameForm(view);
            shownView = next.view;
          }
        }
        // Pieces keep their own colours until the seams are sewn, then take the cloth's as the garment hangs.
        const fade = stage < 2 ? 1 : stage === 2 ? 1 - 0.5 * (index - wrapped) / Math.max(1, firstHung - wrapped) : Math.max(0, 0.5 - 0.5 * (index - firstHung) / Math.max(1, Math.min(4, hung - firstHung)));
        garment!.tintAmount.value = tintTo(next.tinted ? 1 : fade);
        if (next.view !== shownView) {
          steered = false;
          if(onBoard) frameBoard(false); else frameForm(next.views[next.view.preset]);
          shownView = next.view;
        }
        draw(); el.dataset.ready = next.look;
      }
      disposables.push({ dispose() { garment?.dispose(); } });
      // Draw the opening frame straight away, so the finished garment does not flash before the flat cut.
      const opening = startsFinished() || latest.current.opensFinished ? frameCount - 1 : 0;
      latest.current = { ...latest.current, frame: opening };
      followAgain = turned => { if (!turned) steered = false; shownFrame = -1; change(); };
      refit.current = () => followAgain();
      apply.current = change; change(); setFrame(opening); setInfo(drape);
    }).catch(() => { if (!signal.aborted) fail.current(); });
    return () => {
      abort.abort(); apply.current = null; refit.current = () => {}; if (captureHook && window[captureHook] === pose) delete window[captureHook];
      observer.disconnect(); view3d.dispose(); orbit.removeEventListener("change", orbitChanged); orbit.removeEventListener("start", took); orbit.dispose();
      el.removeEventListener("keydown", keydown); el.removeEventListener("webglcontextlost", lost);
      for (const item of disposables) item.dispose();
      body.dispose(); form.dispose(); studio.dispose(); renderer.dispose(); renderer.forceContextLoss(); el.remove();
    };
  }, [failed, source, recording, mountAt, headless, headMode, wardrobe, accessories, buttonFront, buttonDiameterMm, pairedToggles, pipedFront, label, captureHook]);

  const shown = info ? Math.max(0, frame < 0 ? info.frames - 1 : frame) : 0, stage = info ? stageOf(info, shown) : 3;
  const name = pieceName ?? ((panel: string) => panel.replace(/_/g, " "));
  return <div className={"mk" + (className ? " " + className : "")} ref={root}>
    <div className="mk-stage">
      {failed ? <p className="mk-failed" role="status">The 3D replay is unavailable. The solver readings and full-size sewing pattern are below.</p> : <div className="mk-canvas" ref={host} />}
      {!failed && <ol className="mk-steps" aria-label="From flat pattern to sewn article">{STAGES.map((title, k) =>
        <li key={title} className={k === stage ? "is-now" : k < stage ? "is-done" : ""}>
          <button type="button" disabled={!info} aria-current={k === stage ? "step" : undefined} onClick={() => jump(k)}><b>{k + 1}</b>{title}</button></li>)}</ol>}
      {!failed && props.children}
    </div>
    {!failed && <div className="mk-bar">
      <button type="button" className="mk-play" onClick={replay} disabled={!info} aria-label={playing ? "Pause the making" : "Play the making from the flat pattern"}><PlaybackMark playing={playing} /></button>
      <input type="range" min="0" max={info ? info.frames - 1 : 1} value={shown} disabled={!info} aria-label="Sewing replay frame" aria-valuetext={info ? STAGES[stage] : "Loading"}
        onChange={event => { props.onRecorded?.(); offered.current = true; play(false); setFrame(Number(event.target.value)); }} />
      <span>{info ? (shown === info.frames - 1 ? props.portrait ? "Portrait" : "Final frame" : STAGES[stage]) : "Loading the drape…"}</span>
    </div>}
    {sheet && <figure className="mk-pattern">
      <svg viewBox={`${sheet.box[0] - 30} ${sheet.box[1] - 30} ${sheet.box[2] - sheet.box[0] + 60} ${sheet.box[3] - sheet.box[1] + 130}`} role="img"
        aria-label={`The flat pattern: ${sheet.pieces.length} cut pieces`}>
        {sheet.pieces.map((piece, k) => <g key={piece.panel}><path d={piece.path} fill={piece.colour} fillOpacity=".86" stroke="#2c2a25" strokeWidth="3.2" strokeLinejoin="round" />
          {/* Names sit on two lines in turn, so neighbouring narrow pieces do not print over each other. */}
          <text x={piece.at[0]} y={sheet.box[3] + (k % 2 ? 96 : 52)} textAnchor="middle" fontSize="34">{name(piece.panel)}</text></g>)}
      </svg>
      <figcaption><span><b>The flat pattern</b> · {sheet.pieces.length} cut pieces, each in the colour it carries on the form until it is sewn</span>
        {!failed && <label><input type="checkbox" checked={tinted} onChange={event => keepTint(event.target.checked)} /> Keep the pieces coloured</label>}</figcaption>
    </figure>}
  </div>;
}
