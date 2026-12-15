// The posing room's cloths. Each is a measured specimen from a published study: its areal density and its
// bending rigidity per unit width (KES-FB2 "B", or per-width values printed in N·m) come from the same specimen,
// and so does its tensile stiffness where the study gives one. The solver's fabric keys (the pattern's `fabric`:
// areal_g_m2, bending_Nm, tensile_N_m) carry them; nothing else about the jacket changes. What the solver path
// used here does NOT take from the source, and says so on the page:
//   - bending is one isotropic value, the mean of the specimen's warp and weft values;
//   - tensile stiffness is the secant stiffness at KES-FB1's 500 gf/cm (490.3 N/m) load, 490.3 / (EMT / 100), where
//     the study prints EMT; otherwise the pattern's own uncertain 10,000 N/m;
//   - friction against the form and contact thickness are the solver's defaults for every cloth (0.4, 1.5 mm).
// Conversions: 1 gf·cm²/cm = 98.0665 µN·m; 10^-4 cN·m²/m = 1 µN·m.
import { type Fabric } from "../atelier3d/weave";
import { fabrics } from "../atelier3d/weave";

export interface MaterialSource {
  /** What the number is, e.g. "areal density". */
  what: string;
  /** The value as used, with its unit. */
  value: string;
  /** Where it comes from (author, year, specimen, table), or why it is an estimate. */
  from: string;
  evidence: "measured" | "derived" | "estimate";
}

export interface DrapeMaterial {
  id: string;
  name: string;
  /** Additional gravity steps allowed at the base pose, at the same 1 mm/s tolerance. */
  openingSettleLimit?: number;
  /** One or two sentences for the page. */
  says: string;
  /** The values the solver reads (the pattern's fabric keys). */
  fabric: { name: string; areal_g_m2: number; bending_Nm: number; tensile_N_m: number };
  /** How the cloth is drawn: colour, weave and sheen only; the shape is the solver's. */
  look: Fabric;
  edge?: "braid" | "hem";
  sources: MaterialSource[];
}

const LUIBLE = "Luible C., Study of mechanical properties in the simulation of 3D garments, PhD thesis 678, Univ. Geneva, 2008, doi:10.13097/archive-ouverte/unige:688";
const kesTensile = (emtPercent: number) => Math.round(490.33 / (emtPercent / 100));

export const MATERIALS: DrapeMaterial[] = [
  {
    id: "wool-lined", name: "Lined wool",
    says: "The pattern's own cloth: a wool flannel jacket with its lining, as one heavy composite. Its numbers are the pattern's estimates, not a measured specimen.",
    fabric: { name: "wool flannel, lined", areal_g_m2: 380, bending_Nm: 1.2e-4, tensile_N_m: 10000 },
    look: fabrics.greenWool, edge: "braid",
    sources: [
      { what: "areal density", value: "380 g/m²", from: "the bolero pattern's lined-jacket composite (UNCERTAIN)", evidence: "estimate" },
      { what: "bending", value: "120 µN·m", from: "the bolero pattern's lined-jacket composite (UNCERTAIN)", evidence: "estimate" },
      { what: "tensile", value: "10,000 N/m", from: "the bolero pattern's estimate", evidence: "estimate" },
    ],
  },
  {
    id: "silk", name: "Silk", openingSettleLimit: 80,
    says: "A standard plain silk, 58 g/m²: light and about thirty times more flexible than the lined wool, so it falls close to the form in fine folds.",
    fabric: { name: "silk (JIS L 0803 standard)", areal_g_m2: 58.25, bending_Nm: 4.11e-6, tensile_N_m: kesTensile(3.17) },
    look: { colour: "#2e6f8e", lining: "#245a74", sheen: "#bfe6f6", weave: "plain", yarnPitchMm: 0.6, thickness: 0.0008, nap: 0.55, wrinkleMm: 8, finish: "silk", roughness: 0.48, specular: 0.42, normalDepth: 0.25, wrinkleScale: 0.34 }, edge: "hem",
    sources: [
      { what: "areal density", value: "58.25 g/m²", from: "Nakajima & Miura, JARQ 47(2):175-183, 2013, Table 6, JIS L 0803 standard silk", evidence: "measured" },
      { what: "bending", value: "4.11 µN·m (B 0.0419 gf·cm²/cm)", from: "same specimen, KES-FB2", evidence: "measured" },
      { what: "tensile", value: "15,470 N/m", from: "same specimen, EM 3.17 % at 500 gf/cm (secant)", evidence: "derived" },
    ],
  },
  {
    id: "shirting", name: "Cotton shirting",
    says: "A light cotton shirting, 120 g/m²: crisp but thin, with soft creases at the elbows.",
    fabric: { name: "cotton shirting (Luible #2)", areal_g_m2: 120, bending_Nm: 4.42e-6, tensile_N_m: kesTensile((5.87 + 5.61) / 2) },
    // The available twill is a visual approximation of the combined twill in Annex B.
    look: { colour: "#a9bfd8", lining: "#94aac4", sheen: "#e1ebf6", weave: "twill", yarnPitchMm: 0.8, thickness: 0.001, nap: 0.3, wrinkleMm: 10, roughness: 0.94, normalDepth: 0.55, wrinkleScale: 0.4 }, edge: "hem",
    sources: [
      { what: "areal density", value: "120 g/m²", from: `${LUIBLE}, Annex B, fabric #2 (shirting, combined twill)`, evidence: "measured" },
      { what: "bending", value: "4.42 µN·m (B 0.057/0.033 gf·cm²/cm warp/weft)", from: "same specimen, Annex C (KES-FB2)", evidence: "measured" },
      { what: "tensile", value: "8,540 N/m", from: "same specimen, EMT 5.87/5.61 % (KES-FB1), secant", evidence: "derived" },
    ],
  },
  {
    id: "satin", name: "Polyester satin", openingSettleLimit: 80,
    says: "A polyester satin, 125 g/m²: about four times stiffer in bending than the shirting at nearly the same weight, so it stands away from the form in rounder folds.",
    fabric: { name: "polyester satin (Luible #24)", areal_g_m2: 125, bending_Nm: 1.71e-5, tensile_N_m: kesTensile((1.39 + 1.05) / 2) },
    look: { colour: "#5d2b55", lining: "#47203f", sheen: "#e4b8dc", weave: "plain", yarnPitchMm: 0.45, thickness: 0.0009, nap: 0.65, wrinkleMm: 16, finish: "silk", roughness: 0.36, specular: 0.52, normalDepth: 0.2, wrinkleScale: 0.3 }, edge: "hem",
    sources: [
      { what: "areal density", value: "125 g/m²", from: `${LUIBLE}, Annex B, fabric #24 (polyester satin)`, evidence: "measured" },
      { what: "bending", value: "17.1 µN·m (B 0.134/0.215 gf·cm²/cm)", from: "same specimen, Annex C", evidence: "measured" },
      { what: "tensile", value: "40,190 N/m", from: "same specimen, EMT 1.39/1.05 %, secant", evidence: "derived" },
    ],
  },
  {
    id: "linen", name: "Linen",
    says: "A plain linen, 250 g/m²: twice the shirting's weight and five times its bending stiffness; it hangs in broad, firm folds.",
    fabric: { name: "linen (Luible #4)", areal_g_m2: 250, bending_Nm: 2.26e-5, tensile_N_m: kesTensile((4.38 + 9.63) / 2) },
    look: { colour: "#7d8c5f", lining: "#6a774f", sheen: "#d6dfbd", weave: "plain", yarnPitchMm: 1.6, thickness: 0.0015, nap: 0.35, wrinkleMm: 22, roughness: 0.97, normalDepth: 0.78, wrinkleScale: 0.36 }, edge: "hem",
    sources: [
      { what: "areal density", value: "250 g/m²", from: `${LUIBLE}, Annex B, fabric #4 (100 % linen, plain)`, evidence: "measured" },
      { what: "bending", value: "22.6 µN·m (B 0.279/0.181 gf·cm²/cm)", from: "same specimen, Annex C", evidence: "measured" },
      { what: "tensile", value: "7,000 N/m", from: "same specimen, EMT 4.38/9.63 %, secant", evidence: "derived" },
    ],
  },
  {
    id: "denim", name: "Denim",
    says: "A cotton denim twill, 380 g/m²: as heavy as the lined wool but a quarter as stiff in bending, so it slumps more under its own weight.",
    fabric: { name: "denim (Luible #1)", areal_g_m2: 380, bending_Nm: 2.78e-5, tensile_N_m: kesTensile((11.7 + 5.95) / 2) },
    look: { colour: "#2d4a72", lining: "#8a9bb4", sheen: "#7d97c0", weave: "twill", yarnPitchMm: 1.4, thickness: 0.002, nap: 0.4, wrinkleMm: 20 }, edge: "hem",
    sources: [
      { what: "areal density", value: "380 g/m²", from: `${LUIBLE}, Annex B, fabric #1 (100 % cotton twill)`, evidence: "measured" },
      { what: "bending", value: "27.8 µN·m (B 0.395/0.171 gf·cm²/cm)", from: "same specimen, Annex C", evidence: "measured" },
      { what: "tensile", value: "5,560 N/m", from: "same specimen, EMT 11.7/5.95 %, secant", evidence: "derived" },
    ],
  },
  {
    id: "drill", name: "Heavy cotton twill",
    says: "A heavy 3/1 cotton twill, 427 g/m²: the stiffest single woven cloth here, about 3.5 times the denim's bending; it holds its shape off the form.",
    fabric: { name: "heavy cotton twill (Wang 2016, W12)", areal_g_m2: 426.7, bending_Nm: 9.75e-5, tensile_N_m: 10000 },
    look: { colour: "#a38c5e", lining: "#8f7a50", sheen: "#d8c49a", weave: "twill", yarnPitchMm: 1.6, thickness: 0.0025, nap: 0.35, wrinkleMm: 28 }, edge: "hem",
    sources: [
      { what: "areal density", value: "426.7 g/m²", from: "Wang Y., PhD thesis, Univ. Leeds, 2016 (etheses.whiterose.ac.uk/16070), Table 3.1, fabric W12 (3/1 twill)", evidence: "measured" },
      { what: "bending", value: "97.5 µN·m (1.29e-4/6.59e-5 N·m)", from: "same specimen, Table 6.1 (KES; the thesis converts with 1e-4, 2 % above 9.807e-5)", evidence: "measured" },
      { what: "tensile", value: "10,000 N/m", from: "not given for this specimen: the pattern's estimate", evidence: "estimate" },
    ],
  },
  {
    id: "leather", name: "Leather",
    says: "A garment leather 1.68 mm thick, 815 g/m²: more than twice the wool's weight and bending stiffness; the jacket stands stiff and creases in a few heavy folds.",
    fabric: { name: "leather (Luible #32)", areal_g_m2: 815, bending_Nm: 3.0e-4, tensile_N_m: 10000 },
    look: { colour: "#5b3524", lining: "#3f2418", sheen: "#a87656", weave: "plain", yarnPitchMm: 0.25, thickness: 0.0017, nap: 0.08, wrinkleMm: 34, finish: "leather", roughness: 0.52, specular: 0.48, normalDepth: 0.45, wrinkleScale: 0.14 }, edge: "hem",
    sources: [
      { what: "areal density", value: "815 g/m²", from: `${LUIBLE}, Annex B, fabric #32 (leather, 1.68 mm)`, evidence: "measured" },
      { what: "bending", value: "300 µN·m (B 3.964/2.154 gf·cm²/cm)", from: "same specimen, Annex C", evidence: "measured" },
      { what: "tensile", value: "10,000 N/m", from: "not given for this specimen: the pattern's estimate", evidence: "estimate" },
    ],
  },
];

export const DEFAULT_MATERIAL = MATERIALS[0];
