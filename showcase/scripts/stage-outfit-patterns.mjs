// Stage the children's costume outfits (components/wardrobe/outfits.ts) from their ftx workspaces into the site.
// For each outfit garment and chart wearer: the newest round with exports gives the A4 and Letter PDFs and the master
// SVG; an admitted drape (no gating flag) is packed for the 3D stage, a refused one is left out (never replaced by a
// picture). Writes public/exhibits/outfits/..., the cards public/media/cards/outfit-*.webp and
// components/wardrobe/outfit-data.json (program, round status, basis, files incl. the fit targets, drape package).
// Usage: node scripts/stage-outfit-patterns.mjs WORKSPACE_ROOT   (e.g. ~/fittings/outfits-v2: one workspace per outfit
// and size, one directory per garment holding its rounds)
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { inflateSync } from "node:zlib";
import sharp from "sharp";

const root = process.argv[2];
if (!root || !existsSync(root)) throw new Error("usage: node scripts/stage-outfit-patterns.mjs WORKSPACE_ROOT");
const SITE = new URL("..", import.meta.url).pathname;
const PUBLIC = path.join(SITE, "public/exhibits/outfits");

// outfit id (as in outfits.ts) -> its workspace per size, and garment id (as in outfits.ts) -> the garment's directory
// in that workspace. A garment made in one size only is absent from the other's workspace.
const both = (a, b) => ({ "toddler-2y": a, "child-5y": b });
const OUTFITS = {
  zouave: { ws: both("p3-zouave-2y", "p3-zouave-5y"),
    garments: { zouave_bolero: "jacket", vest: "vest", zouave_trousers: "trousers", fez: "fez", sash: "sash" } },
  "zouave-turban": { ws: { "toddler-2y": "p1-zouave-2y" },
    garments: { jacket: "jacket", trousers: "trousers", cap: "cap", sash: "sash", gaiters: "gaiters" } },
  "hussar-dolman": { ws: both("p2-hussar-2y", "p2-hussar-5y"),
    garments: { dolman: "dolman", pelisse: "pelisse", breeches: "breeches", shako: "shako" } },
  "hussar-pelisse": { ws: both("p9-pelisse-2y", "p9-pelisse-5y"), garments: { pelisse: "pelisse", trousers: "trousers" } },
  "prussian-tunic": { ws: both("p4-prussian-2y", "p4-prussian-5y"), garments: { tunic: "tunic", trousers: "trousers", cap: "cap" } },
  "generals-tunic": { ws: both("p6-general-2y", "p6-general-5y"), garments: { tunic: "tunic", trousers: "trousers" } },
  "dress-tunic": { ws: both("p8-russian-2y", "p8-russian-5y"), garments: { tunic: "tunic", trousers: "trousers" } },
  landsknecht: { ws: { "child-5y": "p5-landsknecht-5y" }, garments: { doublet: "doublet", pluderhose: "hose", hat: "hat" } },
  "renaissance-dress": { ws: { "toddler-2y": "p5-renaissance-2y" }, garments: { dress: "dress", beret: "beret" } },
  viking: { ws: both("p7-viking-2y", "p7-viking-5y"), garments: { tunic: "tunic", undertunic: "undertunic", bracer: "bracer" } },
};
const WEARERS = ["toddler-2y", "child-5y"];
const CARD = { width: 840, height: 560 };
const json = p => JSON.parse(readFileSync(p, "utf8"));
// Each garment's cloth colour on the page's pattern pictures and the pattern cards: the costume's usual cloth, a look
// (the 3D stage's colours are in components/wardrobe/OutfitDrape.tsx).
// A colour, or one per size where the sizes differ.
const CLOTH = {
  zouave: { zouave_bolero: { "toddler-2y": "#2346a0", "child-5y": "#1b2440" }, vest: { "toddler-2y": "#2346a0", "child-5y": "#1b2440" },
    zouave_trousers: "#8c1f1c", fez: "#8c1f1c",
    sash: { "toddler-2y": "#2346a0", "child-5y": "#a3201c" } },
  "zouave-turban": { jacket: "#1f2f5c", trousers: "#8c1f1c", cap: "#8c1f1c", sash: "#1f2a4a", gaiters: "#e8e2d4" },
  "hussar-dolman": { dolman: "#1d4c52", pelisse: "#1d4c52", breeches: "#e6e0d2", shako: "#1b1b1f" },
  "hussar-pelisse": { pelisse: "#1d3f66", trousers: "#1d3f66" },
  "prussian-tunic": { tunic: "#2f4636", trousers: "#1f2229", cap: "#2f4636" },
  "generals-tunic": { tunic: "#1f2a44", trousers: "#1f2a44" },
  "dress-tunic": { tunic: { "toddler-2y": "#7a1f2b", "child-5y": "#2f5a3a" }, trousers: "#1f2229" },
  landsknecht: { doublet: "#7b1f1f", pluderhose: "#b8892e", hat: "#1b1b1f" },
  "renaissance-dress": { dress: "#2f6b4a", beret: "#2a4a9a" },
  viking: { tunic: "#6b5a45", undertunic: "#4a3628", bracer: "#3a2a1e" },
};
const clothOf = (outfit, garment, wearer) => { const c = CLOTH[outfit]?.[garment]; return typeof c === "object" ? c[wearer] : c; };
// Reference pictures stay private: nothing published may point at them. A round whose sheet, fit targets or PDF text
// mentions a photo stops the run before anything is copied (reword it in the workspace, e.g.
// ~/fittings/outfits-v2/scrub.py, and round again). The drape packer is handed a copy of the drape round's pattern with
// such phrases removed (text only, the geometry is untouched), so a round's own files stay as recorded; the packed files
// are checked again.
const PHOTO = /photo/i;
const SCRUB = [[/\s*\([^()]*\bphotos?\b[^()]*\)/gi, ""], [/,\s*photos? \d+(?:\/\d+)?\s*$/gi, ""],
  [/\s+(?:added\s+)?from (?:the )?photos?(?: \d+(?:'s [a-z]+)?)?(?=[.:;,]|$)/gi, ""], [/\s+(?:read )?(?:off|in) (?:the )?photos?(?: \d+)?(?=[.:;,]|$)/gi, ""]];
const scrubText = s => SCRUB.reduce((t, [re, to]) => t.replace(re, to), s).replace(/\s+([.;:,])/g, "$1").replace(/[,;:]\./g, ".").trim();
const scrub = x => Array.isArray(x) ? x.map(scrub) : x && typeof x === "object" ? Object.fromEntries(Object.entries(x).map(([k, v]) => [k, scrub(v)]))
  : typeof x === "string" && PHOTO.test(x) ? scrubText(x) : x;
/** A PDF's text: its raw bytes plus every FlateDecode stream inflated (page text sits in compressed streams). */
function pdfText(buf) {
  let out = buf.toString("latin1"), i = 0;
  while ((i = buf.indexOf("stream", i)) >= 0) {
    let s = i + 6;
    if (buf[s] === 0x0d) s++;
    if (buf[s] === 0x0a) s++;
    const e = buf.indexOf("endstream", s);
    if (e < 0) break;
    let end = e;
    while (end > s && (buf[end - 1] === 0x0a || buf[end - 1] === 0x0d)) end--;
    try { out += inflateSync(buf.subarray(s, end)).toString("latin1"); } catch { /* not a deflate stream */ }
    i = e + 9;
  }
  return out;
}
const mentionsPhoto = file => PHOTO.test(file.endsWith(".pdf") ? pdfText(readFileSync(file)) : readFileSync(file, "utf8"));
/** What the cloth solver drapes: the simulated pieces' outlines and cuts. Notes, marks, seam allowances and the
 *  pieces it does not drape (trims, fur strips) can change without making a recorded drape stale. */
const drapeKey = pattern => JSON.stringify(pattern.pieces.filter(p => p.sim !== false).map(p =>
  ({ id: p.id, cut: p.cut, vertices: p.vertices, edges: p.edges.map(({ id, from, to, curve }) => ({ id, from, to, curve })) })));
const TMP = mkdtempSync(path.join(tmpdir(), "ftx-stage-outfits-"));
// A master pattern SVG drawn as cut cloth on paper: pieces filled, stitching and grain in a light thread, the small
// print (labels, notches, drill holes) hidden. A light cloth keeps dark stitching.
const BRAID = { "hussar-dolman": "#d8dcd8", zouave: "#c8322e", "zouave-turban": "#c8322e", "renaissance-dress": "#e58fb0" };
function clothSheet(svg, colour = "#3d4a52", braid = "#d9b45a") {
  const [r, g, b] = [1, 3, 5].map(i => parseInt(colour.slice(i, i + 2), 16)), light = 0.299 * r + 0.587 * g + 0.114 * b > 160;
  const thread = light ? "#6b6457" : "#fffdf8";
  return svg.replace(/(<svg[^>]*>)/, `$1<style>svg>rect{fill:#fffdf8}.cut path{fill:${colour};stroke:#202c33;stroke-width:1.6}` +
    `.sew path{stroke:${thread};stroke-opacity:.7}.labels,.notches,.drills{display:none}.grain *{stroke:${thread}}` +
    `.decor-soutache *{stroke:${braid}}.fold *{stroke:${thread}}</style>`);
}
// package() of the site's hussar drape packer: checks contact on every recorded frame (ftx viewer --check-contact),
// thins the replay and writes NAME.json / NAME.gz / NAME-summary.json / NAME-pattern.json; never overwrites.
const PACK = `import runpy, sys, pathlib
m = runpy.run_path(${JSON.stringify(path.join(SITE, "scripts/prepare-hussar-drape.py"))}, run_name="packing")
m["package"](pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]), sys.argv[4])`;

const data = {};
for (const [outfit, { ws: wsOf, garments }] of Object.entries(OUTFITS)) {
  data[outfit] = {};
  for (const wearer of WEARERS) {
    if (!wsOf[wearer]) continue;
    data[outfit][wearer] = {};
    for (const [garment, dir] of Object.entries(garments)) {
      const ws = path.join(root, wsOf[wearer], dir);
      if (!existsSync(path.join(ws, "rounds"))) { console.log(`${outfit} ${wearer} ${garment}: not made in this size`); continue; }
      const rounds = readdirSync(path.join(ws, "rounds")).sort().map(r => path.join(ws, "rounds", r));
      const flat = rounds.filter(r => existsSync(path.join(r, "exports"))).at(-1);
      if (!flat) throw new Error(`${ws}: no round with exports`);
      const flatRound = json(path.join(flat, "round.json"));
      const exports = readdirSync(path.join(flat, "exports"));
      const pick = suffix => exports.find(f => f.endsWith(suffix));
      const sources = [["a4", "_A4.pdf", "pattern-A4.pdf"], ["letter", "_LETTER.pdf", "pattern-letter.pdf"],
        ["svg", "_master_mm.svg", "pattern.svg"]].map(([key, suffix, name]) => {
        const f = pick(suffix);
        if (!f) throw new Error(`${flat}: no ${suffix} export`);
        return [key, path.join(flat, "exports", f), name];
      });
      // the privacy check runs on the round's own files, before anything reaches public/
      for (const src of [...sources.map(s => s[1]), path.join(flat, "fit_spec.json")])
        if (mentionsPhoto(src)) throw new Error(`${src} mentions a photo; reword it in the workspace and round again`);
      const out = path.join(PUBLIC, outfit, wearer, garment);
      mkdirSync(out, { recursive: true });
      const files = {};
      for (const [key, src, name] of sources) {
        copyFileSync(src, path.join(out, name));
        chmodSync(path.join(out, name), 0o644); // ftx writes its exports 0600
        files[key] = `/exhibits/outfits/${outfit}/${wearer}/${garment}/${name}`;
      }
      // The fit targets this round was judged by. The pieces start from a program's block (meta.program) or are drawn
      // piece by piece, then carry the costume's own pieces and marks, so the block's style keys alone no longer
      // reproduce them: no style file is published.
      const flatPattern = json(path.join(flat, "pattern.json"));
      const program = flatPattern.meta?.program ? flatPattern.meta.program.replace(/^drafting\./, "") : null;
      copyFileSync(path.join(flat, "fit_spec.json"), path.join(out, "fit.json"));
      chmodSync(path.join(out, "fit.json"), 0o644);
      files.fit = `/exhibits/outfits/${outfit}/${wearer}/${garment}/fit.json`;
      // The page's picture of the sheet: the same master SVG with the pieces filled in the costume's cloth colour
      // and the small print hidden (the full-size files keep everything).
      writeFileSync(path.join(out, "preview.svg"), clothSheet(readFileSync(path.join(out, "pattern.svg"), "utf8"), clothOf(outfit, garment, wearer), BRAID[outfit]));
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
      const closedRoot = path.join(root, "drapes", `${wsOf[wearer]}-${dir}`);
      // (a round still being draped has its sim directory but no round.json yet: skip it)
      const draped = rounds.filter(r => existsSync(path.join(r, "sim")) && existsSync(path.join(r, "round.json"))).at(-1);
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
      // cut (a round before a re-draft) is left out. A closed-front run differs only by its closure seam; a later round
      // that only rewords notes, moves marks or changes allowances keeps the drape (drapeKey).
      const pattern = sim && (closed ? path.join(closedRoot, "pattern.json") : path.join(draped, "pattern.json"));
      if (sim && drapeKey(json(pattern)) !== drapeKey(flatPattern)) {
        gating = [`drape ${path.relative(root, sim)} is of other pieces than round ${path.basename(flat)}`];
        sim = null;
      }
      if (sim) {
        // Packed under a name from the recording's hash (the packer never overwrites a different drape): a new drape
        // of the same garment gets new files, and one already packed from this very recording is kept (packing
        // re-runs the contact check, about a minute).
        const recorded = createHash("sha256").update(readFileSync(path.join(sim, "fold.pc2"))).digest("hex");
        const name = `drape-${recorded.slice(0, 12)}`;
        const packed = path.join(out, `${name}-summary.json`);
        if (!existsSync(packed)) {
          const clean = path.join(TMP, `${outfit}-${wearer}-${garment}.pattern.json`);
          writeFileSync(clean, JSON.stringify(scrub(json(pattern)), null, 1) + "\n");
          if (mentionsPhoto(clean)) throw new Error(`${pattern}: the scrub left a photo mention; reword it in the workspace`);
          const pack = spawnSync("python3", ["-c", PACK, sim, clean, out, name], { stdio: ["ignore", "inherit", "inherit"],
            env: { ...process.env, FTX_BIN: process.env.FTX_BIN ?? "ftx" } });
          if (pack.status !== 0) throw new Error(`${sim}: packing failed`);
        }
        for (const f of [`${name}.json`, `${name}-pattern.json`, `${name}-summary.json`])
          if (mentionsPhoto(path.join(out, f))) throw new Error(`${path.join(out, f)} mentions a photo`);
        const summary = json(packed);
        if (summary.sourcePc2Sha256 !== recorded) throw new Error(`${packed}: packed from another recording`);
        entry.drape = { closed, source: `/exhibits/outfits/${outfit}/${wearer}/${garment}/${name}`,
          recording: { sourcePc2Sha256: summary.sourcePc2Sha256, layoutIntegrity: summary.layoutIntegrity, geometryIntegrity: summary.geometryIntegrity } };
      }
      data[outfit][wearer][garment] = entry;
      console.log(`${outfit} ${wearer} ${garment}: flat ${entry.flat.status} (${entry.flat.round}); drape ${entry.drape ? (entry.drape.closed ? "packed (front closed)" : "packed") : gating.length ? `refused: ${gating.join("; ").slice(0, 90)}` : "none"}`);
    }
  }
}
// The card picture of an outfit for the wardrobe section (/media/cards/outfit-ID.webp). A draped outfit's card is its
// sewn 3D stage, captured by scripts/render-exhibit-cards.mjs (re-run it after a drape changes); it is left alone here
// once it exists. Any other outfit gets its first garment's pattern sheet on paper (age 5, or age 2 when it is not
// made at age 5), the pieces filled in the costume's cloth colour (a look, not a fabric).
for (const [outfit, { garments }] of Object.entries(OUTFITS)) {
  const card = path.join(SITE, "public/media/cards", `outfit-${outfit}.webp`);
  const draped = Object.values(data[outfit]).some(sizes => Object.values(sizes).some(e => e.drape));
  if (draped && existsSync(card)) continue;
  const first = Object.keys(garments)[0];
  const wearer = ["child-5y", "toddler-2y"].find(w => data[outfit][w]?.[first]);
  if (!wearer) throw new Error(`${outfit}: no staged size of its first garment ${first}`);
  const svg = readFileSync(path.join(PUBLIC, outfit, wearer, first, "preview.svg"));
  const sheet = await sharp(svg, { density: 72 }).flatten({ background: "#fffdf8" })
    .resize({ width: CARD.width - 80, height: CARD.height - 80, fit: "inside" }).png().toBuffer();
  await sharp({ create: { ...CARD, channels: 3, background: "#fffdf8" } })
    .composite([{ input: sheet, gravity: "center" }]).webp({ quality: 84 }).toFile(card);
  console.log(`card ${path.relative(SITE, card)}`);
}
writeFileSync(path.join(SITE, "components/wardrobe/outfit-data.json"), JSON.stringify(data, null, 1) + "\n");
console.log("wrote components/wardrobe/outfit-data.json");
rmSync(TMP, { recursive: true, force: true }); // this run's own scrubbed pattern copies
