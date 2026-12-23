import * as THREE from "three";

// Procedural woven cloth: one tile of interlaced yarns, as a colour map and a matching normal map.
// The tile is laid out in flat-pattern coordinates, so warp and weft follow each piece's grain.

export type WeaveKind = "twill" | "plain";

/** At a grazing angle a triangle can cover only one MSAA sample. Depth
 * extrapolated at the pixel centre can put the lining or the form in
 * front of an opaque sleeve. Interpolate at a covered point instead.
 * Both mounted views use ordinary WebGL depth, with no depth bias. */
export function useCoveredDepth(material: THREE.Material) {
  const compile = material.onBeforeCompile.bind(material);
  const key = material.customProgramCacheKey();
  material.customProgramCacheKey = () => key + "-covered-depth";
  material.onBeforeCompile = (shader, renderer) => {
    compile(shader, renderer);
    // Divide after interpolation so this also works on the perspective live camera.
    shader.vertexShader = "centroid out vec2 coveredZW;\n" + shader.vertexShader.replace(
      "#include <project_vertex>", "#include <project_vertex>\ncoveredZW = gl_Position.zw;");
    shader.fragmentShader = "centroid in vec2 coveredZW;\n" + shader.fragmentShader.replace(
      "#include <opaque_fragment>", "#include <opaque_fragment>\ngl_FragDepth = .5 * (coveredZW.x / coveredZW.y) + .5;");
  };
}

const THREADS = 12;   // divisible by the plain (2) and twill (3) repeats
const SIZE = 384;     // 32 texels per yarn

/** Height of the cloth surface in a tile, 0..1. Warp runs along v, weft along u. */
function height(kind: WeaveKind, x: number, y: number) {
  const cell = SIZE / THREADS;
  const i = Math.floor(x / cell), j = Math.floor(y / cell);
  const fu = x / cell - i - 0.5, fv = y / cell - j - 0.5;
  // Plain weave alternates; a 2/1 twill floats the warp over two wefts, stepping one yarn per row.
  const warpOver = kind === "plain" ? (i + j) % 2 === 0 : ((i - j) % 3 + 3) % 3 !== 0;
  const across = warpOver ? fu : fv, along = warpOver ? fv : fu;
  const profile = Math.sqrt(Math.max(0, 1 - (across / 0.47) ** 2));
  const crown = 0.74 + 0.26 * Math.cos(along * Math.PI);
  return profile * crown;
}

// A stable per-yarn tone, so neighbouring yarns differ slightly the way spun yarn does.
function yarnTone(n: number) {
  const s = Math.sin(n * 127.1 + 311.7) * 43758.5453;
  return (s - Math.floor(s)) - 0.5;
}

interface Tile { size: number; colour: Uint8Array; normal: Uint8Array }

// The two weave tiles and leather grain are deterministic. Cache only their
// source bytes. Each material still owns its pixels, sampler state and disposal.
const tiles: Partial<Record<WeaveKind | "leather", Tile>> = {};

function maps({ size, colour, normal }: Tile, anisotropy: number) {
  function texture(data: Uint8Array, colorSpace: THREE.ColorSpace) {
    const map = new THREE.DataTexture(data.slice(), size, size, THREE.RGBAFormat);
    map.colorSpace = colorSpace;
    map.wrapS = map.wrapT = THREE.RepeatWrapping;
    map.generateMipmaps = true;
    map.minFilter = THREE.LinearMipmapLinearFilter;
    map.magFilter = THREE.LinearFilter;
    map.anisotropy = anisotropy;
    map.needsUpdate = true;
    return map;
  }
  return { colour: texture(colour, THREE.SRGBColorSpace), normal: texture(normal, THREE.NoColorSpace) };
}

export function weaveMaps(kind: WeaveKind, anisotropy = 8) {
  return maps(tiles[kind] ??= weaveTile(kind), anisotropy);
}

function weaveTile(kind: WeaveKind): Tile {
  const heights = new Float32Array(SIZE * SIZE);
  for (let y = 0; y < SIZE; y++) for (let x = 0; x < SIZE; x++) heights[y * SIZE + x] = height(kind, x + 0.5, y + 0.5);
  const colour = new Uint8Array(SIZE * SIZE * 4), normal = new Uint8Array(SIZE * SIZE * 4);
  const cell = SIZE / THREADS;
  const at = (x: number, y: number) => heights[((y + SIZE) % SIZE) * SIZE + (x + SIZE) % SIZE];
  for (let y = 0; y < SIZE; y++) for (let x = 0; x < SIZE; x++) {
    const k = 4 * (y * SIZE + x), h = heights[y * SIZE + x];
    const i = Math.floor(x / cell), j = Math.floor(y / cell);
    const warpOver = kind === "plain" ? (i + j) % 2 === 0 : ((i - j) % 3 + 3) % 3 !== 0;
    // Shade the valleys between yarns and vary each yarn a little.
    const tone = (0.80 + 0.20 * h) * (1 + 0.07 * yarnTone(warpOver ? i : 100 + j));
    const value = Math.max(0, Math.min(255, Math.round(255 * tone)));
    colour.set([value, value, value, 255], k);
    const dx = (at(x + 1, y) - at(x - 1, y)) * 2.2, dy = (at(x, y + 1) - at(x, y - 1)) * 2.2;
    const inv = 1 / Math.hypot(dx, dy, 1);
    normal.set([Math.round(127.5 * (1 - dx * inv)), Math.round(127.5 * (1 - dy * inv)), Math.round(127.5 * (1 + inv)), 255], k);
  }
  return { size: SIZE, colour, normal };
}

/** Texture repeats per metre of cloth for a given yarn pitch. */
export const weaveRepeat = (yarnPitchMm: number) => 1000 / (THREADS * yarnPitchMm);

/** Side of one repeat of [`sprigPrint`] on the cloth, in metres. */
export const PRINT_TILE_M = 0.33;

/** A printed cotton: flower sprigs scattered on a teal ground, as one tile that repeats without an edge. */
export function sprigPrint() {
  const tau = Math.PI * 2;
  const canvas = document.createElement("canvas"); canvas.width = canvas.height = 512;
  const c = canvas.getContext("2d")!;
  c.fillStyle = "#0e6766"; c.fillRect(0, 0, 512, 512);
  for (let i = 0; i < 512; i += 3) {
    c.fillStyle = i % 2 ? "rgba(244,250,213,.10)" : "rgba(22,43,55,.10)"; c.fillRect(i, 0, 1, 512);
    c.fillStyle = "rgba(243,240,211,.07)"; c.fillRect(0, i, 512, 1);
  }
  function leaf(x: number, y: number, angle: number, length: number, color: string) {
    c.save(); c.translate(x, y); c.rotate(angle); c.fillStyle = color; c.beginPath();
    c.ellipse(0, -length * .5, length * .20, length * .57, 0, 0, tau); c.fill(); c.restore();
  }
  // Tile the same sprig across each margin so the fabric repeats without a hard edge.
  for (const [x, y, s, angle] of [[49, 29, .78, .48], [178, 174, .85, -.55], [375, 94, .95, .18], [245, 384, .83, .46], [477, 349, .72, -.73], [50, 481, .65, -.3]]) {
    for (const dx of [-512, 0, 512]) for (const dy of [-512, 0, 512]) {
      c.save(); c.translate(x + dx, y + dy); c.rotate(angle); c.scale(s * 1.43, s * 1.43);
      c.strokeStyle = "#cfbc81"; c.lineWidth = 2; c.beginPath(); c.moveTo(0, 36); c.quadraticCurveTo(-10, 8, 0, -21); c.stroke();
      leaf(-3, 21, -.88, 19, "#a4b785"); leaf(-3, 8, .75, 17, "#9dba97"); leaf(-4, 1, -.73, 15, "#b0c394");
      for (let p = 0; p < 6; p++) leaf(0, -21, p * tau / 6, 13, p % 2 ? "#f8c49c" : "#fff0c5");
      c.strokeStyle = "#b4b08a"; c.lineWidth = 1.65; c.beginPath(); c.moveTo(-4, 11); c.quadraticCurveTo(5, 1, 13, -2); c.stroke();
      for (let p = 0; p < 5; p++) leaf(14, -3, p * tau / 5 + .7, 6.8, "#e79271");
      c.fillStyle = "#cf714c"; c.beginPath(); c.arc(0, -21, 3.6, 0, tau); c.fill(); c.restore();
    }
  }
  const map = new THREE.CanvasTexture(canvas);
  map.colorSpace = THREE.SRGBColorSpace; map.wrapS = map.wrapT = THREE.RepeatWrapping; map.anisotropy = 4;
  return map;
}

/** Seamless pebbled grain maps for garment leather (organic cellular grain, not woven yarns). */
export function leatherMaps(anisotropy = 8) {
  return maps(tiles.leather ??= leatherTile(), anisotropy);
}

function leatherTile(): Tile {
  const N = 256;
  const cells = 18;
  // Deterministic periodic Voronoi pebble sites in [0, cells)^2.
  const pts: [number, number][] = [];
  let s = 1337;
  const rnd = () => ((s = (s * 1103515245 + 12345) % 2147483648) / 2147483648);
  for (let cy = 0; cy < cells; cy++) for (let cx = 0; cx < cells; cx++) {
    pts.push([cx + 0.18 + 0.64 * rnd(), cy + 0.18 + 0.64 * rnd()]);
  }
  const heights = new Float32Array(N * N);
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    const gx = (x + 0.5) * cells / N, gy = (y + 0.5) * cells / N;
    const ix = Math.floor(gx), iy = Math.floor(gy);
    let d1 = 1e9, d2 = 1e9;
    for (let oy = -1; oy <= 1; oy++) for (let ox = -1; ox <= 1; ox++) {
      const cx = ((ix + ox) % cells + cells) % cells, cy = ((iy + oy) % cells + cells) % cells;
      const [px, py] = pts[cy * cells + cx];
      const dx = (ix + ox - cx + px) - gx, dy = (iy + oy - cy + py) - gy;
      const d = Math.hypot(dx, dy);
      if (d < d1) { d2 = d1; d1 = d; } else if (d < d2) { d2 = d; }
    }
    const crease = Math.min(1, (d2 - d1) * 2.8);
    const dome = Math.sqrt(Math.max(0, 1 - Math.min(1, d1 * 1.15) ** 2));
    heights[y * N + x] = 0.25 + 0.55 * crease + 0.20 * dome;
  }
  const colour = new Uint8Array(N * N * 4), normal = new Uint8Array(N * N * 4);
  const at = (x: number, y: number) => heights[((y + N) % N) * N + (x + N) % N];
  for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) {
    const k = 4 * (y * N + x), h = heights[y * N + x];
    const value = Math.max(0, Math.min(255, Math.round(255 * (0.88 + 0.12 * h))));
    colour.set([value, value, value, 255], k);
    const dx = (at(x + 1, y) - at(x - 1, y)) * 1.6, dy = (at(x, y + 1) - at(x, y - 1)) * 1.6;
    const inv = 1 / Math.hypot(dx, dy, 1);
    normal.set([Math.round(127.5 * (1 - dx * inv)), Math.round(127.5 * (1 - dy * inv)), Math.round(127.5 * (1 + inv)), 255], k);
  }
  return { size: N, colour, normal };
}

export interface Fabric {
  /** Face colour of the cloth. */
  colour: string;
  /** Colour of the reverse side. */
  lining: string;
  /** Tint of the soft highlight that fibres give at grazing angles. */
  sheen: string;
  weave: WeaveKind;
  /** Centre-to-centre yarn spacing. Drawn larger than life so the weave reads at figure scale. */
  yarnPitchMm: number;
  /** Displayed cloth thickness in metres. */
  thickness: number;
  /** How strongly the fibres return soft light at grazing angles: about 0.3 for a smooth cotton, 0.9 for a napped wool. */
  nap?: number;
  /** Characteristic spacing in mm of the fine wrinkles drawn where the cloth is compressed. */
  wrinkleMm?: number;
  /** Surface optical finish: matte woven yarn (default), lustrous silk/satin, or pebbled semi-gloss leather. */
  finish?: "woven" | "silk" | "leather";
  /** Override surface roughness (0..1); defaults by finish (woven 0.96, silk 0.45, leather 0.52). */
  roughness?: number;
  /** Override specular intensity (0..1); defaults by finish. */
  specular?: number;
  /** Override micro-texture normal map depth; defaults by finish. */
  normalDepth?: number;
  /** Override procedural micro-wrinkle gain (0..1); keeps leather smooth and woven folds crisp. */
  wrinkleScale?: number;
  /**
   * A print on the face, in place of the plain colour. It is laid out in flat-pattern coordinates, so it runs with
   * each piece's grain, breaks at the seams as a cut print does, and follows the cloth as it drapes.
   */
  print?: "sprig";
  /** How deep the stains of worn hide go (0..1): broad uneven patches a few centimetres across, over the plain colour. */
  stain?: number;
}

export const fabrics = {
  // The Garden sundress's face print follows the flat pattern through the gathers.
  sprigCotton: { colour: "#0e6766", lining: "#0b5352", sheen: "#7fc4b4", weave: "plain", yarnPitchMm: 0.7,
    thickness: 0.0012, nap: 0.3, wrinkleMm: 14, print: "sprig" },
  // The blue 1761 exhibit, including its pale linen reverse. Appearance only.
  dolmanBlue: { colour: "#111a31", lining: "#b7aa90", sheen: "#46587f", weave: "plain", yarnPitchMm: 0.9, thickness: 0.0022, nap: 0.8, wrinkleMm: 16 },
  greenWool: { colour: "#124038", lining: "#0f2a27", sheen: "#4f8f7c", weave: "twill", yarnPitchMm: 1.5, thickness: 0.002 },
  rustTwill: { colour: "#8a4a26", lining: "#55301c", sheen: "#c98554", weave: "twill", yarnPitchMm: 1.3, thickness: 0.002 },
  navyTwill: { colour: "#1f3156", lining: "#16223c", sheen: "#6f81b3", weave: "twill", yarnPitchMm: 1.3, thickness: 0.002 },
  madderWool: { colour: "#b9441f", lining: "#672a18", sheen: "#e39368", weave: "twill", yarnPitchMm: 1.5, thickness: 0.002 },
} satisfies Record<string, Fabric>;

/**
 * A woven-cloth material. `inject` lets a scene add its own colour logic (a braid, a strain map)
 * after the cloth's own mottling, in the same shader.
 */
export interface ClothShaderHook {
  vertexHead?: string; vertexBody?: string; fragmentHead?: string; colour?: string; key?: string;
  /** Set the dye before the weave, nap, creases and contact shading are applied. */
  dye?: string;
  /** Adjust `material.sheenColor` after the physical material is set up (a dyed panel's sheen follows its dye). */
  sheen?: string;
  /** Uniforms the hook's code declares; the same objects stay live, so a scene can change their values. */
  uniforms?: Record<string, { value: unknown }>;
}

export function clothMaterial(fabric: Fabric, reverse = false, inject?: ClothShaderHook) {
  const finish = fabric.finish ?? "woven";
  const isLeather = finish === "leather" && !reverse;
  const isSilk = finish === "silk";
  const maps = isLeather ? leatherMaps() : weaveMaps(fabric.weave);
  const repeat = isLeather ? 14 : weaveRepeat(fabric.yarnPitchMm);
  maps.colour.repeat.set(repeat, repeat);
  maps.normal.repeat.set(repeat, repeat);
  const normalDepth = fabric.normalDepth ?? (isLeather ? 0.45 : isSilk ? 0.28 : 0.65);
  const roughness = reverse ? (isLeather ? 0.95 : 0.96) : fabric.roughness ?? (isLeather ? 0.52 : isSilk ? 0.46 : 0.96);
  const specularIntensity = reverse ? 0.12 : fabric.specular ?? (isLeather ? 0.48 : isSilk ? 0.44 : 0.14);
  const sheen = reverse ? 0.2 : fabric.nap ?? (isLeather ? 0.08 : isSilk ? 0.55 : 0.6);
  const sheenRoughness = isSilk ? 0.38 : isLeather ? 0.6 : 0.85;
  const print = fabric.print && !reverse ? sprigPrint() : null;
  const stain = reverse ? 0 : fabric.stain ?? 0;
  const material = new THREE.MeshPhysicalMaterial({
    color: reverse ? fabric.lining : print ? "#ffffff" : fabric.colour,
    map: maps.colour, normalMap: maps.normal, normalScale: new THREE.Vector2(normalDepth, normalDepth),
    roughness, metalness: 0, specularIntensity,
    // The highlight of a filament yarn follows the grain even as the sleeve
    // turns. Use the pattern UV frame. This is an appearance control only.
    anisotropy: isSilk && !reverse ? sheen : 0,
    anisotropyRotation: Math.PI / 2,
    clearcoat: isLeather ? 0.12 : 0, clearcoatRoughness: 0.48,
    sheen, sheenRoughness, sheenColor: fabric.sheen,
    side: THREE.FrontSide, envMapIntensity: isLeather || isSilk ? 1.05 : 0.9,
  });
  // The scene may change these while it runs (the gain is zero while pieces are still being assembled).
  const defaultWrinkle = fabric.wrinkleScale ?? (isLeather ? 0.16 : isSilk ? 0.36 : 0.42);
  const uniforms = { wrinkleLength: { value: (fabric.wrinkleMm ?? 11) / 1000 }, wrinkleGain: { value: defaultWrinkle } };
  material.onBeforeCompile = shader => {
    Object.assign(shader.uniforms, uniforms, inject?.uniforms, { yarnsPerMetre: { value: 1000 / fabric.yarnPitchMm } },
      print ? { clothPrint: { value: print } } : null);
    shader.vertexShader = "attribute float fold; attribute vec3 press; varying vec2 clothMetres; varying float clothFold; varying vec3 clothPress;\n"
      + (inject?.vertexHead ?? "") + shader.vertexShader.replace(
      "#include <begin_vertex>", "#include <begin_vertex>\nclothMetres = uv; clothFold = fold; clothPress = press;\n" + (inject?.vertexBody ?? ""));
    shader.fragmentShader = `varying vec2 clothMetres; varying float clothFold; varying vec3 clothPress;
uniform float wrinkleLength; uniform float wrinkleGain; uniform float yarnsPerMetre;${print ? " uniform sampler2D clothPrint;" : ""}
${inject?.fragmentHead ?? ""}
float clothHash(vec2 p){ return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453); }
float clothNoise(vec2 p){
  vec2 i = floor(p), f = fract(p); f = f * f * (3. - 2. * f);
  return mix(mix(clothHash(i), clothHash(i + vec2(1., 0.)), f.x), mix(clothHash(i + vec2(0., 1.)), clothHash(i + vec2(1., 1.)), f.x), f.y);
}
// Screen-space height differences in metres, evaluated before filtering.
// Differentiating a height which already uses fwidth is undefined in GLSL.
vec3 clothBump(vec3 at, vec3 n, vec2 dh){
  vec3 sx = dFdx(at), sy = dFdy(at), r1 = cross(sy, n), r2 = cross(n, sx);
  float det = dot(sx, r1);
  vec3 bumped = abs(det) * n - sign(det) * (dh.x * r1 + dh.y * r2);
  return dot(bumped, bumped) > 1e-30 ? normalize(bumped) : n;
}
// Two elongated fields in the pattern frame. A periodic carrier makes a
// long compressed patch look pleated even when the solver found no pleats.
// Skew the two grids in opposite directions so short crests can taper and
// branch without lining up along grid rows or sliding as the sleeve turns.
vec3 clothWrinkle(vec2 at, vec2 across){
  vec2 uv = vec2(dot(at, across), dot(at, vec2(-across.y, across.x))) / wrinkleLength;
  vec2 broad = vec2(1.37 * uv.x + .18 * uv.y, .32 * uv.y - .08 * uv.x);
  vec2 fine = vec2(2.11 * uv.x - .23 * uv.y, .48 * uv.y + .11 * uv.x);
  vec2 relief = 2. * vec2(clothNoise(broad), clothNoise(fine + 13.5)) - 1.;
  vec2 footprint = vec2(length(fwidth(broad)), length(fwidth(fine)));
  vec2 weights = vec2(.85, .52) * (1. - smoothstep(vec2(.32), vec2(.82), footprint));
  vec2 gradient = vec2(dot(weights, dFdx(relief)), dot(weights, dFdy(relief)));
  return vec3(gradient, max(0., -dot(weights, relief)));
}
` + shader.fragmentShader.replace("#include <map_fragment>", `${inject?.dye ?? ""}
  #include <map_fragment>`).replace("#include <color_fragment>", `#include <color_fragment>${print ? `
  diffuseColor.rgb *= texture2D(clothPrint, clothMetres * ${(1 / PRINT_TILE_M).toFixed(4)}).rgb;` : ""}
  // Uneven dye take-up and nap at a few centimetres, not a flat fill.
  float mottle = clothNoise(clothMetres * 38.) * .62 + clothNoise(clothMetres * 131.) * .38;
  diffuseColor.rgb *= .93 + .14 * mottle;${stain ? `
  float worn = clothNoise(clothMetres * 11. + 3.7) * .5 + clothNoise(clothMetres * 27.) * .3 + clothNoise(clothMetres * 74. + 8.1) * .2;
  diffuseColor.rgb *= 1. + ${(2 * stain).toFixed(3)} * (worn - .5);` : ""}${isLeather ? "" : `
  // Yarn-to-yarn unevenness: faint streaks along warp and weft, faded out before they alias.
  vec2 yarn = clothMetres * yarnsPerMetre;
  vec2 streaks = vec2(clothNoise(vec2(yarn.x, clothMetres.y * 9.)), clothNoise(vec2(clothMetres.x * 9., yarn.y))) - .5;
  // Filter warp and weft separately. At a grazing angle one can still be resolved.
  vec2 resolved = 1. - smoothstep(vec2(.35), vec2(1.1), fwidth(yarn));
  diffuseColor.rgb *= 1. + .11 * dot(streaks, resolved);`}
  // The bottom of a fold sees less of the room than a ridge does. Curvature is in 1/m: a body's own roundness
  // (a radius of 10 cm or more) is left alone, and a fold 2 to 3 cm in radius is fully shaded.
  float bend = ${reverse ? "-" : ""}clothFold;
  diffuseColor.rgb *= 1. - .34 * smoothstep(9., 42., bend) + .07 * smoothstep(9., 42., -bend);
  // Blend fixed pattern directions by local shortening. Rotating the sampling
  // grid with the strain eigenvectors would drag the texture across a crease.
  // Recover the greatest shortening after interpolation. Give the common
  // shortening equal weight in all four directions so ties cannot flip the grain.
  float difference = length(clothPress.xy);
  // A partly covered MSAA pixel can extrapolate outside the triangle.
  // A compression tensor has trace >= difference, even on a free edge.
  float pressed = .5 * (max(clothPress.z, difference) + difference);
  vec2 lean = clothPress.xy / max(difference, 1e-6);
  vec4 axes = max(vec4(lean.x, lean.y, -lean.x, -lean.y), 0.);
  vec4 share = mix(vec4(.25), axes * axes, min(1., difference / max(pressed, 1e-6)));
  // The decoded-cloth inspection view disables synthetic relief. Branch
  // on the uniform only: clothWrinkle uses derivatives across pixels.
  vec3 ripple = vec3(0.);
  if (wrinkleGain != 0.) {
    ripple = share.x * clothWrinkle(clothMetres, vec2(1., 0.)) + share.y * clothWrinkle(clothMetres, vec2(.7071, .7071))
      + share.z * clothWrinkle(clothMetres, vec2(0., 1.)) + share.w * clothWrinkle(clothMetres, vec2(-.7071, .7071));
  }
  // Use a reference sinusoid of slope 2√e for the amplitude scale only.
  // Fade in as its amplitude approaches half a drawn yarn pitch. A fixed
  // 2% strain cutoff erased nearly all the shortening in the sewn bolero.
  // This changes the lighting only, never the contact surface.
  float slope = 2. * sqrt(min(pressed, .3));
  float onset = ${finish === "leather" ? "smoothstep(.02, .09, pressed)" : "smoothstep(0., .5, slope * wrinkleLength * yarnsPerMetre / 6.2832)"};
  float wrinkleSlope = slope * onset * wrinkleGain;
  vec2 wrinkleDelta = ${reverse ? "-" : ""}wrinkleLength / 6.2832 * wrinkleSlope * ripple.xy;
  diffuseColor.rgb *= 1. - .34 * wrinkleSlope * ripple.z;
  ${inject?.colour ?? ""}`).replace("#include <normal_fragment_maps>", `#include <normal_fragment_maps>
  normal = clothBump(-vViewPosition, normal, wrinkleDelta);`).replace("#include <lights_physical_fragment>", `#include <lights_physical_fragment>
  #ifdef USE_SHEEN
  ${inject?.sheen ?? ""}
  #endif`);
  };
  material.customProgramCacheKey = () => "atelier-cloth-9-" + finish + "-" + (reverse ? "reverse-" : "face-") + (print ? "print-" : "") + (stain ? `stain${stain}-` : "") + (inject?.key ?? "plain");
  return { material, uniforms, dispose() { material.dispose(); maps.colour.dispose(); maps.normal.dispose(); print?.dispose(); } };
}
