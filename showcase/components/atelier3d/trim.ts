import * as T from "three";
import type { ClothShell } from "./cloth";

type Cord = { instance?: string; width_mm: number; kind?: string; anchors: number[] };
export interface TrimLayout {
  triangles: number[];
  cords: Cord[];
  buttons: { instance?: string; anchor: [number, number, number] }[];
}
export interface RecordedTrim extends TrimLayout {
  sourcePc2Sha256: string;
  vertices: number;
  panels: Record<string, [number, number]>;
}

// Anchors store a triangle ordinal and weights in corner order. Equal
// vertex counts alone do not establish either of those correspondences.
export function matchesTrim(pack: RecordedTrim, recording: string, triangles: Uint32Array,
  display: { mesh_vertices: number; pieces: { id: string; first: number; end: number }[] }) {
  // A bad face index poisons an entire braid's lighting. Check the marks once,
  // before allocating any geometry. Weights in the package have five decimals.
  const valid = (marks: number[], button: boolean) => {
    if (!Array.isArray(marks) || (button ? marks.length !== 3 : marks.length < 6 || marks.length % 3 !== 0)) return false;
    for (let k = 0; k < marks.length; k += 3) {
      const t = marks[k], a = marks[k+1], b = marks[k+2];
      if (!Number.isInteger(t) || t < 0 || 3*t+2 >= triangles.length ||
          !Number.isFinite(a) || !Number.isFinite(b) || a < 0 || b < 0 || a+b > 1.00001) return false;
    }
    return true;
  };
  return pack.sourcePc2Sha256 === recording && pack.vertices === display.mesh_vertices &&
    Array.isArray(pack.cords) && Array.isArray(pack.buttons) && Array.isArray(pack.triangles) &&
    pack.cords.every(c => Number.isFinite(c?.width_mm) && c.width_mm > 0 && valid(c.anchors, false)) &&
    pack.buttons.every(b => valid(b?.anchor, true)) &&
    triangles.length === pack.triangles.length && triangles.every((v, i) => v === pack.triangles[i]) &&
    pack.panels != null && Object.keys(pack.panels).length === display.pieces.length &&
    display.pieces.every(p => pack.panels[p.id]?.[0] === p.first && pack.panels[p.id]?.[1] === p.end);
}
type ToggleTie = Cord & { toggle: TrimLayout["buttons"][number]["anchor"] };
interface TrimOptions {
  wardrobe?: boolean;
  buttonFront?: "L" | "R";
  buttonDiameterMm?: number;
  pairedToggles?: boolean;
  pipedFront?: "L" | "R";
  ties?: ToggleTie[];
  toggleLift?: number;
}

/** The gold and silver of the costumes' trims (GOLD and SILVER in scripts/outfit-cloth.mjs) are metal thread wound on a
 *  core, so they glint along the braid. Every other trim is dyed worsted. */
const METAL_THREAD = new Set(["#d9b45a", "#d8dcd8"]);
const WORSTED = { roughness: .72, metalness: .12 }, METAL = { roughness: .4, metalness: .62 };

/** Model the short fastening cords between the braid and centre toggles.
 * Each half belongs to one front. Find its row on the cutting table, where
 * the two marks are 28 mm apart on both pelisses, even when worn askew. */
export function pelisseTies(pack: RecordedTrim, flat: Float32Array) {
  const ties: ToggleTie[] = [];
  const triangle = new T.Triangle();
  function load(v: T.Vector3, i: number) {
    const k = 2 * pack.triangles[i];
    v.set(flat[k], flat[k+1], 0);
  }
  function face(t: number) {
    load(triangle.a, 3*t); load(triangle.b, 3*t+1); load(triangle.c, 3*t+2);
    return triangle;
  }
  function mark([t, a, b]: number[]) {
    const f = face(t);
    return f.a.clone().multiplyScalar(a).addScaledVector(f.b, b).addScaledVector(f.c, 1-a-b);
  }
  const buttons = pack.buttons.map(b => ({ ...b, p: mark(b.anchor) }));
  const point = new T.Vector3(), weights = new T.Vector3();
  for (const { instance, anchors } of pack.cords) {
    if (!instance || !/^(pelisse::)?front\.[LR]$/.test(instance)) continue;
    const end = mark(anchors);
    const toggle = buttons.find(b => b.instance === instance && Math.abs(b.p.y - end.y) < .0001 &&
      Math.abs(Math.abs(b.p.x - end.x) - .028) < .0001);
    if (!toggle) continue;
    const [lo, hi] = pack.panels[instance];
    // The row's two cords run on over the fur and part round the toggle.
    const steps = 10;
    for (const side of [-1, 1]) {
      const path: number[] = [...toggle.anchor];
      // Follow the curve of the chest instead of drawing through it.
      for (let j = 1; j < steps; j++) {
        point.lerpVectors(toggle.p, end, j / steps);
        point.y += side * .0019 * Math.sqrt(Math.sin(Math.PI * j / steps));
        for (let i = 0; i < pack.triangles.length; i += 3) {
          if (pack.triangles[i] < lo || pack.triangles[i] >= hi) continue;
          if (!face(i/3).getBarycoord(point, weights) || Math.min(weights.x, weights.y, weights.z) < 0) continue;
          path.push(i/3, weights.x, weights.y);
          break;
        }
      }
      if (path.length === 3 * steps) {
        ties.push({ instance, width_mm: 3.2, toggle: toggle.anchor, anchors: path.concat(anchors.slice(0, 3)) });
      }
    }
  }
  return ties;
}

// All braid buffers are tightly packed xyz triples. Accumulate in face order
// with the same area weights and f32 rounding as Three's computeVertexNormals.
function braidNormals(p: Float32Array, index: ArrayLike<number>, n: Float32Array) {
  n.fill(0);
  for (let i = 0; i < index.length; i += 3) {
    const a = index[i]*3, b = index[i+1]*3, c = index[i+2]*3;
    const ux = p[c]-p[b], uy = p[c+1]-p[b+1], uz = p[c+2]-p[b+2];
    const vx = p[a]-p[b], vy = p[a+1]-p[b+1], vz = p[a+2]-p[b+2];
    const x = uy*vz-uz*vy, y = uz*vx-ux*vz, z = ux*vy-uy*vx;
    n[a] += x; n[a+1] += y; n[a+2] += z;
    n[b] += x; n[b+1] += y; n[b+2] += z;
    n[c] += x; n[c+1] += y; n[c+2] += z;
  }
  for (let i = 0; i < n.length; i += 3) {
    const x = n[i], y = n[i+1], z = n[i+2];
    const scale = 1 / (Math.sqrt(x*x + y*y + z*z) || 1);
    n[i] *= scale; n[i+1] *= scale; n[i+2] *= scale;
  }
}

/** One draw per kind of braid. Paths share the buffer but never a triangle.
 * The duplicate endpoint of a loop closes its lighting normal, not its UV. */
function braidMesh(cords: Cord[], ribbed: boolean, sewnPoint: (t: number, a: number, b: number, out: T.Vector3) => T.Vector3,
  toggleLift = 0) {
  const material = new T.MeshStandardMaterial({ ...WORSTED, vertexColors: true });
  if (ribbed) {
    material.onBeforeCompile = shader => {
      shader.vertexShader = "varying vec2 braidAt;\n" + shader.vertexShader.replace("#include <begin_vertex>",
        "#include <begin_vertex>\nbraidAt = uv;");
      shader.fragmentShader = "varying vec2 braidAt;\n" + shader.fragmentShader.replace("#include <color_fragment>", `#include <color_fragment>
        float turns = (braidAt.y + .68*abs(braidAt.x)) / .00145;
        float ribs = cos(6.283185 * turns) * (1. - smoothstep(.24, .68, fwidth(turns)));
        diffuseColor.rgb *= 1. + .29 * ribs;`).replace("#include <roughnessmap_fragment>",
        "#include <roughnessmap_fragment>\nroughnessFactor -= .14 * ribs;");
    };
  }
  const indices: number[] = [], shades: number[] = [], yarn: number[] = [];
  const prior = new T.Vector3(), sample = new T.Vector3();
  const paths = cords.map(({ anchors, width_mm }) => {
    const count = anchors.length / 3, start = shades.length / 3;
    const loop = count > 3 && anchors.slice(0, 3).every((x, k) => x === anchors[3*count-3+k]);
    const width = width_mm / 1000, braid = width >= .003;
    // Two raised lobes and a central stitching channel, or one round piping.
    // The underside lies on the public surface of the shell.
    const profile = braid
      ? [[-1,0],[-.86,.72],[-.54,1],[-.22,.75],[0,.32],[.22,.75],[.54,1],[.86,.72],[1,0],[.8,-.48],[-.8,-.48]]
      : [[-1,0],[-.7,.7],[0,1],[.7,.7],[1,0],[.7,-.7],[0,-1],[-.7,-.7]];
    const sides = profile.length;
    const section = profile.map(([x,y]) => new T.Vector2(x*width*.5,
      braid ? .0011 * (y < 0 ? 0 : 1.15+y) : width*.5*(1+y)));
    let length = 0;
    for (let i = 0; i < count; i++) {
      if (ribbed) {
        sewnPoint(anchors[3*i], anchors[3*i+1], anchors[3*i+2], sample);
        if (i) length += sample.distanceTo(prior);
        prior.copy(sample);
      }
      for (let j = 0; j < sides; j++) {
        const at = start+i*sides+j, next = start+i*sides+(j+1)%sides;
        if (ribbed) yarn.push(section[j].x, length);
        if (i) indices.push(at-sides, next-sides, at, at, next-sides, next);
        const shade = braid ? .48 + .6*Math.max(0, profile[j][1]) : 1;
        shades.push(shade, shade, shade);
      }
    }
    const end = start+(count-1)*sides;
    if (!loop && count >= 2) {
      for (const [i,j,k] of T.ShapeUtils.triangulateShape(section, [])) {
        indices.push(start+i,start+j,start+k, end+k,end+j,end+i);
      }
    }
    const path = Array.from({ length: count }, () => new T.Vector3());
    return { anchors, path, normals: path.map(() => new T.Vector3()), section, sides, start, end, loop };
  });
  const xyz = new Float32Array(shades.length), lighting = new Float32Array(shades.length);
  const vertices = new T.BufferAttribute(xyz, 3).setUsage(T.DynamicDrawUsage);
  const attr = new T.BufferAttribute(lighting, 3).setUsage(T.DynamicDrawUsage);
  const geometry = new T.BufferGeometry().setIndex(indices).setAttribute("position", vertices)
    .setAttribute("normal", attr).setAttribute("color", new T.Float32BufferAttribute(shades, 3));
  if (ribbed) geometry.setAttribute("uv", new T.Float32BufferAttribute(yarn, 2));
  const mesh = new T.Mesh(geometry, material);
  mesh.castShadow = mesh.receiveShadow = true;
  mesh.frustumCulled = false;
  const tangent = new T.Vector3(), across = new T.Vector3(), face = new T.Vector3(), q = new T.Vector3();
  function update(shell: ClothShell) {
    for (const { path, anchors, normals, section, sides, start, loop } of paths) {
      const count = path.length;
      for (let i = 0; i < count; i++) {
        shell.facePoint(anchors[3*i], anchors[3*i+1], anchors[3*i+2], path[i], normals[i]);
        // Clear the fur placket, returning to the coat at the braid.
        if (toggleLift) path[i].z += toggleLift * (1 - T.MathUtils.smoothstep(i/(count-1), .48, 1));
      }
      for (let i = 0; i < count; i++) {
        const prev = i ? i-1 : loop ? count-2 : 0;
        const next = i < count-1 ? i+1 : loop ? 1 : i;
        tangent.subVectors(path[next], path[prev]);
        face.copy(normals[i]).multiplyScalar(2).add(normals[prev]).add(normals[next]).normalize();
        across.crossVectors(tangent, face).normalize();
        for (let j = 0; j < sides; j++) {
          q.copy(path[i]).addScaledVector(across, section[j].x).addScaledVector(face, section[j].y);
          vertices.setXYZ(start+i*sides+j, q.x, q.y, q.z);
        }
      }
    }
    vertices.needsUpdate = true;
    braidNormals(xyz, geometry.index!.array, lighting);
    for (const { loop, start, end, sides } of paths) if (loop) {
      for (let i = 0; i < sides; i++) {
        q.fromBufferAttribute(attr, start+i).add(face.fromBufferAttribute(attr, end+i)).normalize();
        attr.setXYZ(start+i, q.x, q.y, q.z);
        attr.setXYZ(end+i, q.x, q.y, q.z);
      }
    }
    attr.needsUpdate = true;
  }
  return { mesh, update, dispose() { geometry.dispose(); material.dispose(); } };
}

/** The recording and live solver can share marks only on the identical
 * un-welded display mesh. The shell supplies every posed attachment. */
export function makeTrim(pack: TrimLayout, sewn: Float32Array, options: TrimOptions) {
  const { buttonDiameterMm, buttonFront, pairedToggles, pipedFront, wardrobe } = options;
  const group = new T.Group();
  const a = new T.Vector3(), b = new T.Vector3(), c = new T.Vector3();
  const sewnPoint = (t: number, w0: number, w1: number, out: T.Vector3) => {
    const tri = pack.triangles;
    a.fromArray(sewn, tri[t*3]*3); b.fromArray(sewn, tri[t*3+1]*3); c.fromArray(sewn, tri[t*3+2]*3);
    return out.copy(a).multiplyScalar(w0).addScaledVector(b, w1).addScaledVector(c, 1-w0-w1);
  };
  const rows = new Map<string, Cord[]>();
  for (const cord of pack.cords) {
    if (pipedFront && cord.kind === "soutache" &&
        cord.instance?.split("::").at(-1) === (pipedFront === "L" ? "front.R" : "front.L")) continue;
    const kind = cord.kind ?? "soutache";
    if (!rows.has(kind)) rows.set(kind, []);
    rows.get(kind)!.push(cord);
  }
  const braids = Array.from(rows, ([kind, cords]) => {
    const braid = braidMesh(cords, !!wardrobe, sewnPoint);
    group.add(braid.mesh);
    return { kind, ...braid };
  });
  const ties = options.ties?.length ? braidMesh(options.ties, !!wardrobe, sewnPoint, options.toggleLift) : null;
  const tied = new Set(options.ties?.map(tie => tie.toggle));
  if (ties) group.add(ties.mesh);
  const buttonMaterial = new T.MeshStandardMaterial({ roughness: .32, metalness: .83 });
  const radius = buttonDiameterMm ? buttonDiameterMm / 2000 : buttonFront ? .0056 : .0042;
  const domed = buttonDiameterMm && buttonFront;
  const buttonShape = domed ? new T.LatheGeometry([
    [0, -.13], [.88, -.13], [.99, -.04], [1, .10], [.94, .18], [.87, .17],
    [.82, .08], [.78, .15], [.68, .23], [.46, .32], [.23, .37], [0, .39],
  ].map(([r, z]) => new T.Vector2(radius*r, radius*z)), 24).rotateX(Math.PI / 2)
    : new T.SphereGeometry(radius, 16, 12);
  const fasteners = buttonFront ? pack.buttons.filter(mark =>
    mark.instance?.split("::").at(-1) !== (buttonFront === "L" ? "front.R" : "front.L")) : pack.buttons;
  // Pair the 6 mm toggle marks on the final sewn mid-surface only.
  const partners = new Map<number, number>();
  if (pairedToggles) {
    const final = fasteners.map(mark => sewnPoint(...mark.anchor, new T.Vector3()));
    fasteners.forEach((button, k) => {
      if (!button.instance?.endsWith("front.R")) return;
      const mate = fasteners.findIndex((other, i) => other.instance?.endsWith("front.L") &&
        !partners.has(i) && final[k].distanceToSquared(final[i]) < .006 ** 2);
      if (mate >= 0) { partners.set(k, mate); partners.set(mate, k); }
    });
  }
  const buttons = new T.InstancedMesh(buttonShape, buttonMaterial, fasteners.length);
  buttons.castShadow = true;
  buttons.frustumCulled = false;
  group.add(buttons);
  const place = new T.Matrix4(), spot = new T.Vector3(), up = new T.Vector3(0, 0, 1), turn = new T.Quaternion();
  const squash = new T.Vector3(1, 1, domed ? 1 : buttonDiameterMm ? .84 : .55);
  const mate = new T.Vector3(), toggle = new T.Vector3(1, 1, .9);
  const normal = new T.Vector3(), mateNormal = new T.Vector3();
  buttonShape.computeBoundingBox();
  const underside = -buttonShape.boundingBox!.min.z;
  function update(shell: ClothShell, portrait = false) {
    if (ties) {
      ties.mesh.visible = portrait;
      if (portrait) ties.update(shell);
    }
    for (const braid of braids) braid.update(shell);
    let count = 0;
    fasteners.forEach((button, k) => {
      const partner = partners.get(k);
      // The final rows of the shorter coat hang open. Each end still has
      // its own toggle at the height of the fastening cord above the fur.
      const onTie = portrait && tied.has(button.anchor);
      const scale = partner !== undefined || onTie ? toggle : squash;
      shell.facePoint(...button.anchor, spot, normal);
      if (partner !== undefined) {
        shell.facePoint(...fasteners[partner].anchor, mate, mateNormal);
        if (spot.distanceToSquared(mate) < .007 ** 2) {
          if (k > partner) return;
          spot.lerp(mate, .5);
          if (normal.dot(mateNormal) > 0) normal.add(mateNormal).normalize();
        }
      }
      spot.addScaledVector(normal, underside * scale.z);
      if (onTie) spot.z += options.toggleLift ?? 0;
      buttons.setMatrixAt(count++, place.compose(spot, turn.setFromUnitVectors(up, normal), scale));
    });
    buttons.count = count;
    buttons.instanceMatrix.needsUpdate = true;
  }
  return {
    group, update,
    colour(cord = "#cfa648", button = "#a98a43", trims?: Record<string, string>) {
      const thread = (material: T.MeshStandardMaterial, shade: string) => {
        material.color.set(shade);
        Object.assign(material, wardrobe && METAL_THREAD.has(shade) ? METAL : WORSTED);
      };
      for (const { kind, mesh } of braids) thread(mesh.material, trims?.[kind] ?? cord);
      if (ties) thread(ties.mesh.material, trims?.soutache ?? cord);
      buttonMaterial.color.set(button);
    },
    dispose() {
      for (const braid of braids) braid.dispose();
      ties?.dispose();
      buttons.dispose(); buttonShape.dispose(); buttonMaterial.dispose();
    },
  };
}
