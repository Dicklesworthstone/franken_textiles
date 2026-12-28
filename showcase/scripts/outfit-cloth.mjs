// The children's costume sheets drawn as cut cloth on paper, for the page (preview.svg) and the outfit cards: each
// piece filled in the colour of its own cloth, read from the cloth its pattern names (cut.material, printed on the
// sheet as "Fabric: ..."; a piece without one is the pattern's fabric), so a red collar on a blue coat, a black band on
// a green shako or the fur on a pelisse show as they are. A look, not a measured fabric.
// Used by scripts/stage-outfit-patterns.mjs; `node scripts/outfit-cloth.mjs SVG OUTFIT WEARER OUT.svg` draws one sheet.
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { isDeepStrictEqual } from "node:util";

/** Rest geometry and seam sampling shared by solo and joint recordings.
 * The recording supplies its own wrap and optional closures. Allow fresh
 * printing, trim, allowances and cloth colours on the same sewn cut. Compared as
 * JSON, so that a coefficient written -0 by the solver and 0 by the site agree. */
function drapeKey(pattern) {
  const pieces = pattern.pieces.filter(p => p.sim !== false && p.placement);
  const instances = new Set(pieces.flatMap(p => p.cut?.qty === 2 ? [p.id + ".R", p.id + ".L"] : [p.id]));
  const sewn = ref => instances.has(ref?.split("/")[0]);
  return JSON.parse(JSON.stringify({
    pieces: pieces.map(p => ({
      id: p.id, cut: p.cut && { ...p.cut, material: undefined }, vertices: p.vertices,
      edges: p.edges.map(({ id, from, to, curve }) => ({ id, from, to, curve })),
      scale: p.sim_scale ?? [1, 1], grain: p.grain,
      creases: (p.internal ?? []).filter(m => m.crease_angle_deg != null && m.crease_angle_deg !== 0)
        .map(m => [m.pts, !!m.closed, m.crease_angle_deg]),
      notches: (p.notches ?? []).map(({ edge, s }) => [edge, s]),
    })),
    seams: (pattern.seams ?? []).filter(s => sewn(s.a) && sewn(s.b)).map(
      ({ a, b, reverse = true, ratio = 1, gather_relief_mm, gather_compression, crease_angle_deg, presew }) =>
        [a, b, reverse, ratio, gather_relief_mm, gather_compression, crease_angle_deg ?? 0, presew]),
  }));
}

/** A legacy cut can be replayed with its frozen outfit material. Check
 * each coefficient the cut specifies, leaving defaults to the solver.
 * A cut specifying a record must retain that record in the replay. */
export function matchesDrape(flat, solved, allowFastening = false) {
  if (!isDeepStrictEqual(drapeKey(flat), drapeKey(solved))) return false;
  if ((!allowFastening || flat.closures?.length) &&
      !isDeepStrictEqual(flat.closures ?? [], solved.closures ?? [])) return false;
  const cut = flat.fabric ?? {}, run = solved.fabric ?? {};
  if (cut.material || cut.material_id) {
    return cut.material_id === run.material_id && isDeepStrictEqual(cut.material, run.material);
  }
  const { areal_g_m2, tensile_N_m, bending_Nm } = cut;
  if (!run.material && !run.material_id) {
    return areal_g_m2 === run.areal_g_m2 && tensile_N_m === run.tensile_N_m && bending_Nm === run.bending_Nm;
  }
  const props = run.material?.record?.properties;
  const same = (name, unit, expected) => props?.[name]?.unit === unit && props[name].value === expected;
  return (areal_g_m2 === undefined || same("areal_density", "kg/m2", areal_g_m2 / 1000))
    && (tensile_N_m === undefined || (same("warp_stiffness", "N/m", tensile_N_m) && same("weft_stiffness", "N/m", tensile_N_m)))
    && (bending_Nm === undefined || same("bending_rigidity", "N*m", bending_Nm));
}

export function admittedDrape(report) {
  return Array.isArray(report?.gating) && !report.gating.length && report.numerical?.settled === true;
}

/** Candidates arrive in preference order. A stale fastening run or a failed retry
 * must not hide an earlier compatible recording. Keep the first refusal if none pass. */
export function selectDrape(flat, candidates) {
  let refusal;
  for (const candidate of candidates) {
    const { closed, round, report, solved } = candidate;
    if (!admittedDrape(report) || (!closed && (round?.basis?.sim !== "no gating flags" || round.sim?.gating?.length))) {
      refusal ??= report?.gating?.length ? report.gating : ["unsettled or incomplete drape"];
    } else if (!solved || !matchesDrape(flat, solved, closed)) {
      refusal ??= ["drape differs in cut, sewing or fabric from the exported round"];
    } else {
      return { ...candidate, gating: [] };
    }
  }
  return { gating: refusal ?? [] };
}

/** Refresh the trim from the flat round, keeping the actual wrap of each
 * simulated panel. The caller checks that the cuts match before packing. */
export function recordedPieces(flat, solved) {
  const original = new Map(solved.pieces.map(p => [p.id, p]));
  return flat.pieces.map(p => {
    const cut = { ...p.cut, material: p.cut?.material ?? flat.fabric?.name ?? "cloth" };
    if (p.sim === false || !p.placement) return { ...p, cut };
    const panel = original.get(p.id);
    if (!panel?.placement || panel.sim === false) throw new Error(`Missing recorded panel ${p.id}`);
    return { ...p, cut, placement: panel.placement };
  });
}

// Every cloth named on a costume sheet. A sheet naming any other refuses to draw: add it here.
// The stage shows a dye at its own value (studio.ts, dyeToneMapping), so one colour serves the sheet and the figure.
export const CLOTH_COLOURS = {
  // blues
  "dark blue wool": "#151c36", "dark blue wool, lined": "#18203a", "royal blue wool": "#27436f", "blue wool": "#182e66",
  "light blue wool": "#3f6fc0", "mid blue wool": "#223156", "black velvet": "#141214",
  "navy black wool": "#11131f",
  // reds
  "madder red wool": "#781416", "red wool": "#8e121d", "scarlet wool": "#a3141d", "crimson wool": "#5b121c",
  "red felt": "#a81e1b", "rust felt": "#8a3b22",
  // greens
  "dark green wool": "#1c2c21", "green wool": "#1c5842", "bottle green wool": "#24503a",
  // others
  "black wool": "#1b1b1f", "black felt": "#1b1b1f", "teal wool": "#14697a", "teal felt": "#14697a",
  "yellow wool": "#dca21c", "pink wool": "#dc6682", "white wool": "#e6dccb", "white linen": "#ece6d6",
  "white cotton": "#f3efe6", "natural linen": "#d9ceb4", "buckram": "#e6dcc4",
  // leather, fur, metal-look
  "brown leather": "#6b4226", "red leather": "#8e1d22", "dark brown leather": "#3e2a1c", "tan leather": "#a8835a", "rust-brown leather": "#6e4428", "black leather": "#232121", "suede": "#4a3520",
  "dark brown suede": "#4a3628", "brown fur": "#8a745c", "dark brown fur": "#21160f", "black fur": "#1d1a18",
  "grey wolf fur": "#9a8f80", "pewter vinyl": "#6e6c68", "bronze vinyl": "#8a6a3c", "horn-coloured felt": "#d8ccb0",
  // lace and braid as cloth (a lace belt, a lace-covered collar, a sabretache face)
  "gold lace": "#d9b45a", "silver lace": "#d4d8d4", "gold brocade": "#a8823a", "red velvet": "#9a1f24",
  "dark brown wool": "#4a3628", "brown wool": "#6b5a45",
  "yellow satin": "#e2ac2a", "white satin": "#f2ead8", "red satin": "#c8322e", "gold cord": "#d9b45a",
};
// A cloth name that covers a different dye in one costume.
const DYES = { "dress-tunic": { "dark green wool": "#1a4034" },
  "prussian-tunic": { "dark green wool": "#192c25" },
  viking: { "tan leather": "#5f3a22", suede: "#463524", "dark brown wool": "#2c2119" },
  landsknecht: { "red wool": "#74101a" },
  "hussar-pelisse": { "dark blue wool": "#0b1023" },
  "generals-tunic": { "silver lace": "#dcd0b8", "dark blue wool": "#141f40" } };
export const dyeOf = (outfit, cloth) => DYES[outfit]?.[cloth] ?? CLOTH_COLOURS[cloth];
// A pair cut in two cloths, one per side ("red wool / yellow wool": the wearer's right, then left), is filled half and
// half; a striped cloth (two colours and the stripe width in mm) in vertical stripes.
export const STRIPES = { "blue and yellow striped knit": ["#223f86", "#d2a03a", 18] };
// The braid and embroidery lines (decor kinds soutache and embroidery) of each costume, per size where they differ.
const GOLD = "#d9b45a", SILVER = "#d8dcd8", RED = "#c8322e";
export const TRIM = {
  zouave: { soutache: RED, embroidery: GOLD },
  "zouave-turban": { soutache: "#bd2a33", embroidery: GOLD },
  "hussar-dolman": { "child-5y": { soutache: GOLD, embroidery: GOLD }, "toddler-2y": { soutache: SILVER, embroidery: SILVER } },
  "hussar-pelisse": { soutache: GOLD, embroidery: GOLD },
  "prussian-tunic": { soutache: RED, embroidery: GOLD },
  "generals-tunic": { soutache: RED, embroidery: GOLD },
  "dress-tunic": { "child-5y": { soutache: RED, embroidery: GOLD }, "toddler-2y": { soutache: "#2f4636", embroidery: GOLD } },
  landsknecht: { soutache: GOLD, embroidery: GOLD },
  "renaissance-dress": { soutache: "#e58fb0", embroidery: GOLD },
  viking: { soutache: "#3a2a1e", embroidery: "#3a2a1e" },
};
export const trimOf = (outfit, wearer) => { const t = TRIM[outfit] ?? {}; return t[wearer] ?? t; };
const lightness = hex => { const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16)); return 0.299 * r + 0.587 * g + 0.114 * b; };
const attr = s => s.replace(/\\/g, "\\\\").replace(/"/g, '\\"');
const unescapeXml = s => s.replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");

/** The master pattern SVG of a costume garment with each piece filled in its cloth's colour; stitching, grain, fold and
 *  the marks (buttons, buttonholes, slits, the places of bought fittings) in a thread that shows on it; braid and
 *  embroidery in the costume's trim colours; the small print (labels, notches, drill holes) hidden. The full-size files
 *  keep everything. Refuses a cloth missing from CLOTH_COLOURS. */
export function clothSheet(svg, outfit, wearer) {
  const cloths = [...new Set([...svg.matchAll(/data-material="([^"]*)"/g)].map(m => unescapeXml(m[1])))];
  const parts = c => c in STRIPES ? [] : c.split(" / ");
  const missing = cloths.flatMap(parts).filter(c => !(c in CLOTH_COLOURS));
  if (missing.length) throw new Error(`${outfit} ${wearer}: no colour for cloth ${missing.map(c => JSON.stringify(c)).join(", ")} (scripts/outfit-cloth.mjs)`);
  const { soutache = GOLD, embroidery = GOLD } = trimOf(outfit, wearer);
  const defs = [];
  const rules = cloths.map((c, i) => {
    let fill, base;
    if (c in STRIPES) {
      const [a, b, w] = STRIPES[c];
      defs.push(`<pattern id="cloth-${i}" patternUnits="userSpaceOnUse" width="${2 * w}" height="${w}"><rect width="${w}" height="${w}" fill="${a}"/><rect x="${w}" width="${w}" height="${w}" fill="${b}"/></pattern>`);
      fill = `url(#cloth-${i})`; base = a;
    } else if (c.includes(" / ")) {
      const [a, b] = c.split(" / ").map(x => dyeOf(outfit, x));
      defs.push(`<linearGradient id="cloth-${i}" x1="0" y1="0" x2="1" y2="1"><stop offset="0.5" stop-color="${a}"/><stop offset="0.5" stop-color="${b}"/></linearGradient>`);
      fill = `url(#cloth-${i})`; base = a;
    } else fill = base = dyeOf(outfit, c);
    const thread = lightness(base) > 160 ? "#6b6457" : "#fffdf8", g = `g[data-material="${attr(c)}"]`;
    return `${g}>.cut path{fill:${fill}}${g}>.sew path,${g}>.grain *,${g}>.fold *,${g}>.internal-draw *,${g}>.internal-cut *` +
      `{stroke:${thread}}`;
  }).join("");
  return svg.replace(/(<svg[^>]*>)/, `$1<defs>${defs.join("")}</defs><style>svg>rect{fill:#fffdf8}.cut path{stroke:#202c33;stroke-width:1.6}` +
    `.sew path{stroke-opacity:.7}.internal-draw *,.internal-cut *{stroke-width:.6}.labels,.notches,.drills{display:none}${rules}` +
    `.decor-soutache *{stroke:${soutache};stroke-opacity:.92}.decor-embroidery *{stroke:${embroidery};stroke-opacity:.92}</style>`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [svgPath, outfit, wearer, out] = process.argv.slice(2);
  if (!out) throw new Error("usage: node scripts/outfit-cloth.mjs SVG OUTFIT WEARER OUT.svg");
  writeFileSync(out, clothSheet(readFileSync(svgPath, "utf8"), outfit, wearer));
}
