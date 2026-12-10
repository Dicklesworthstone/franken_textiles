// Stage the children's costume outfits (components/wardrobe/outfits.ts) from their ftx workspaces into the site.
// For each outfit garment and chart wearer: the newest round with exports gives the A4 and Letter PDFs and the master
// SVG; an admitted drape (no gating flag) is packed for the 3D stage, a refused one is left out (never replaced by a
// picture). Writes public/exhibits/outfits/..., the cards public/media/cards/outfit-*.webp and
// components/wardrobe/outfit-data.json (program, round status, basis, files incl. the redraft style and fit targets, drape
// package).
// Usage: node scripts/stage-outfit-patterns.mjs WORKSPACE_ROOT   (e.g. ~/fittings/outfits)
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import sharp from "sharp";

const root = process.argv[2];
if (!root || !existsSync(root)) throw new Error("usage: node scripts/stage-outfit-patterns.mjs WORKSPACE_ROOT");
const SITE = new URL("..", import.meta.url).pathname;
const PUBLIC = path.join(SITE, "public/exhibits/outfits");

// outfit id -> workspace prefix and garment ids (as in outfits.ts); the Zouave workspaces are named by program
const OUTFITS = {
  zouave: { prefix: "zouave", garments: ["zouave_bolero", "zouave_trousers", "fez"] },
  "hussar-dolman": { prefix: "hussar", garments: ["dolman", "breeches"] },
  "prussian-tunic": { prefix: "prussian-tunic", garments: ["tunic", "trousers"] },
  "generals-tunic": { prefix: "generals-tunic", garments: ["tunic", "trousers"] },
  "dress-tunic": { prefix: "dress-tunic", garments: ["tunic", "trousers"] },
  landsknecht: { prefix: "landsknecht", garments: ["doublet", "pluderhose"] },
  viking: { prefix: "viking", garments: ["tunic"] },
};
const WEARERS = ["toddler-2y", "child-5y"];
const CARD = { width: 840, height: 560 };
const json = p => JSON.parse(readFileSync(p, "utf8"));
// Each garment's cloth colour on the page's pattern pictures and the pattern cards: the costume's usual cloth, a look
// (the 3D stage's colours are in components/wardrobe/OutfitDrape.tsx).
const CLOTH = {
  zouave: { zouave_bolero: "#1b2440", zouave_trousers: "#8c1f1c", fez: "#8c1f1c" },
  "hussar-dolman": { dolman: "#1d4c52", breeches: "#e6e0d2" },
  "prussian-tunic": { tunic: "#4b5a3c", trousers: "#2b2f36" },
  "generals-tunic": { tunic: "#1f2a44", trousers: "#1f2a44" },
  "dress-tunic": { tunic: "#7a1f24", trousers: "#2b2f36" },
  landsknecht: { doublet: "#7b1f1f", pluderhose: "#b8892e" },
  viking: { tunic: "#6b5a45" },
};
// A master pattern SVG drawn as cut cloth on paper: pieces filled, stitching and grain in a light thread, the small
// print (labels, notches, drill holes) hidden. A light cloth keeps dark stitching.
const BRAID = { "hussar-dolman": "#d8dcd8" };
function clothSheet(svg, colour = "#3d4a52", braid = "#d9b45a") {
  const [r, g, b] = [1, 3, 5].map(i => parseInt(colour.slice(i, i + 2), 16)), light = 0.299 * r + 0.587 * g + 0.114 * b > 160;
  const thread = light ? "#6b6457" : "#fffdf8";
  return svg.replace(/(<svg[^>]*>)/, `$1<style>svg>rect{fill:#fffdf8}.cut path{fill:${colour};stroke:#202c33;stroke-width:1.6}` +
    `.sew path{stroke:${thread};stroke-opacity:.7}.labels,.notches,.drills{display:none}.grain *{stroke:${thread}}` +
    `.decor-soutache *{stroke:${braid}}.fold *{stroke:${thread}}</style>`);
}
// package() of the site's hussar drape packer: checks contact on every recorded frame (ftx viewer --check-contact),
// thins the replay and writes drape.json / drape.gz / drape-summary.json / drape-pattern.json; never overwrites.
const PACK = `import runpy, sys, pathlib
m = runpy.run_path(${JSON.stringify(path.join(SITE, "scripts/prepare-hussar-drape.py"))}, run_name="packing")
m["package"](pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]), "drape")`;

const data = {};
for (const [outfit, { prefix, garments }] of Object.entries(OUTFITS)) {
  data[outfit] = {};
  for (const wearer of WEARERS) {
    data[outfit][wearer] = {};
    for (const garment of garments) {
      const ws = path.join(root, `${prefix}-${wearer}-${garment}`);
      if (!existsSync(ws)) throw new Error(`missing workspace ${ws}`);
      const rounds = readdirSync(path.join(ws, "rounds")).sort().map(r => path.join(ws, "rounds", r));
      const flat = rounds.filter(r => existsSync(path.join(r, "exports"))).at(-1);
      if (!flat) throw new Error(`${ws}: no round with exports`);
      const flatRound = json(path.join(flat, "round.json"));
      const exports = readdirSync(path.join(flat, "exports"));
      const pick = suffix => exports.find(f => f.endsWith(suffix));
      const out = path.join(PUBLIC, outfit, wearer, garment);
      mkdirSync(out, { recursive: true });
      const files = {};
      for (const [key, suffix, name] of [["a4", "_A4.pdf", "pattern-A4.pdf"], ["letter", "_LETTER.pdf", "pattern-letter.pdf"],
        ["svg", "_master_mm.svg", "pattern.svg"]]) {
        const f = pick(suffix);
        if (!f) throw new Error(`${flat}: no ${suffix} export`);
        copyFileSync(path.join(flat, "exports", f), path.join(out, name));
        chmodSync(path.join(out, name), 0o644); // ftx writes its exports 0600
        files[key] = `/exhibits/outfits/${outfit}/${wearer}/${garment}/${name}`;
      }
      // What a reader needs to redraft the garment for their own child: the style keys the program resolved
      // (pattern meta.style, the full set) and the fit targets this round was judged by. Drafting with the first and
      // rounding under the second reproduces these pieces exactly (checked on the Prussian tunic, 2026-12-10).
      const flatPattern = json(path.join(flat, "pattern.json"));
      if (!flatPattern.meta?.program || !flatPattern.meta?.style) throw new Error(`${flat}: pattern meta has no program or style keys`);
      const program = flatPattern.meta.program.replace(/^drafting\./, "");
      writeFileSync(path.join(out, "style.json"), JSON.stringify(flatPattern.meta.style, null, 1) + "\n");
      copyFileSync(path.join(flat, "fit_spec.json"), path.join(out, "fit.json"));
      chmodSync(path.join(out, "fit.json"), 0o644);
      files.style = `/exhibits/outfits/${outfit}/${wearer}/${garment}/style.json`;
      files.fit = `/exhibits/outfits/${outfit}/${wearer}/${garment}/fit.json`;
      // The page's picture of the sheet: the same master SVG with the pieces filled in the costume's cloth colour
      // and the small print hidden (the full-size files keep everything).
      writeFileSync(path.join(out, "preview.svg"), clothSheet(readFileSync(path.join(out, "pattern.svg"), "utf8"), CLOTH[outfit]?.[garment], BRAID[outfit]));
      files.preview = `/exhibits/outfits/${outfit}/${wearer}/${garment}/preview.svg`;
      const validation = json(path.join(flat, "validation.json"));
      // The round's own note stays in the workspace: it can speak of the wearer or of reference pictures.
      const entry = {
        program,
        flat: { round: path.basename(flat), status: flatRound.status, basis: flatRound.basis,
          seams: (validation.seams ?? []).length, points: (validation.points ?? []).length },
        files,
        drape: null,
      };
      // The drape: a closed-front drape-only run (WORKSPACE_ROOT/drapes/NAME/drape*, closed_drape.py; a retry with
      // other options sits beside the first, and the last admitted one in name order wins) when there is one, else
      // the newest round's own. Only an admitted run (no gating flag, settled) is packed for the 3D stage.
      const closedRoot = path.join(root, "drapes", `${prefix}-${wearer}-${garment}`);
      const draped = rounds.filter(r => existsSync(path.join(r, "sim"))).at(-1);
      let sim = null, closed = false, gating = [];
      const runs = existsSync(closedRoot) ? readdirSync(closedRoot).filter(d => d.startsWith("drape")).sort() : [];
      for (const run of runs) {
        const reportPath = path.join(closedRoot, run, "sim_report.json");
        if (!existsSync(reportPath)) continue;
        const report = json(reportPath);
        if ((report.gating ?? []).length === 0 && report.numerical?.settled) { sim = path.join(closedRoot, run); closed = true; gating = []; }
        else if (!sim) gating = report.gating ?? [];
      }
      if (!sim && draped) {
        const r = json(path.join(draped, "round.json"));
        gating = r.sim?.gating ?? [];
        if (gating.length === 0 && r.basis?.sim === "no gating flags") sim = path.join(draped, "sim");
      }
      // The stage shows the drape beside these downloads, so it must be of these very pieces: a drape of an earlier
      // cut (a round before a re-draft) is left out. A closed-front run differs only by its closure seam.
      const pattern = sim && (closed ? path.join(closedRoot, "pattern.json") : path.join(draped, "pattern.json"));
      if (sim && JSON.stringify(json(pattern).pieces) !== JSON.stringify(flatPattern.pieces)) {
        gating = [`drape ${path.relative(root, sim)} is of other pieces than round ${path.basename(flat)}`];
        sim = null;
      }
      if (sim) {
        // Already packed from this very recording: keep it (packing re-runs the contact check, about a minute).
        const packed = path.join(out, "drape-summary.json");
        const recorded = createHash("sha256").update(readFileSync(path.join(sim, "fold.pc2"))).digest("hex");
        if (!existsSync(packed) || json(packed).sourcePc2Sha256 !== recorded) {
          const pack = spawnSync("python3", ["-c", PACK, sim, pattern, out], { stdio: ["ignore", "inherit", "inherit"],
            env: { ...process.env, FTX_BIN: process.env.FTX_BIN ?? "ftx" } });
          if (pack.status !== 0) throw new Error(`${sim}: packing failed`);
        }
        const summary = json(packed);
        entry.drape = { closed, source: `/exhibits/outfits/${outfit}/${wearer}/${garment}/drape`,
          recording: { sourcePc2Sha256: summary.sourcePc2Sha256, layoutIntegrity: summary.layoutIntegrity, geometryIntegrity: summary.geometryIntegrity } };
      }
      data[outfit][wearer][garment] = entry;
      console.log(`${outfit} ${wearer} ${garment}: flat ${entry.flat.status} (${entry.flat.round}); drape ${entry.drape ? (entry.drape.closed ? "packed (front closed)" : "packed") : gating.length ? `refused: ${gating.join("; ").slice(0, 90)}` : "none"}`);
    }
  }
}
// The card picture of an outfit for the wardrobe section (/media/cards/outfit-ID.webp). A draped outfit's card is its
// sewn 3D stage, captured by scripts/render-exhibit-cards.mjs. An outfit with no admitted drape gets its first
// garment's age-5 pattern sheet on paper, the pieces filled in the costume's cloth colour (a look, not a fabric).
for (const [outfit, { garments }] of Object.entries(OUTFITS)) {
  if (Object.values(data[outfit]).some(sizes => Object.values(sizes).some(e => e.drape))) continue;
  const card = path.join(SITE, "public/media/cards", `outfit-${outfit}.webp`);
  const svg = readFileSync(path.join(PUBLIC, outfit, "child-5y", garments[0], "preview.svg"));
  const sheet = await sharp(svg, { density: 72 }).flatten({ background: "#fffdf8" })
    .resize({ width: CARD.width - 80, height: CARD.height - 80, fit: "inside" }).png().toBuffer();
  await sharp({ create: { ...CARD, channels: 3, background: "#fffdf8" } })
    .composite([{ input: sheet, gravity: "center" }]).webp({ quality: 84 }).toFile(card);
  console.log(`card ${path.relative(SITE, card)}`);
}
writeFileSync(path.join(SITE, "components/wardrobe/outfit-data.json"), JSON.stringify(data, null, 1) + "\n");
console.log("wrote components/wardrobe/outfit-data.json");
