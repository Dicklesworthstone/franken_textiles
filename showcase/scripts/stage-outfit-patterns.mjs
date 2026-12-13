// Stage the children's costume outfits (components/wardrobe/outfits.ts) from their ftx workspaces into the site.
// For each outfit garment and chart wearer: the newest round with exports gives the A4 and Letter PDFs and the master
// SVG; an admitted drape (no gating flag) is packed for the 3D stage, a refused one is left out (never replaced by a
// picture). Writes public/exhibits/outfits/..., the cards public/media/cards/costume-*.webp and
// components/wardrobe/outfit-data.json (program, round status, basis, files incl. the fit targets, drape package).
// Usage: node scripts/stage-outfit-patterns.mjs WORKSPACE_ROOT   (e.g. ~/fittings/outfits-v2: one workspace per outfit
// and size, one directory per garment holding its rounds)
//   node scripts/stage-outfit-patterns.mjs --accessories-only [OUTFIT ...]   rebuild from the published recordings
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { inflateSync } from "node:zlib";
import sharp from "sharp";
import { CLOTH_COLOURS, clothSheet, trimOf } from "./outfit-cloth.mjs";

const root = process.argv[2];
if (!root || (root !== "--accessories-only" && !existsSync(root))) throw new Error("usage: node scripts/stage-outfit-patterns.mjs WORKSPACE_ROOT | --accessories-only");
const SITE = new URL("..", import.meta.url).pathname;
const PUBLIC = path.join(SITE, "public/exhibits/outfits");

// outfit id (as in outfits.ts) -> its workspace per size, and garment id (as in outfits.ts) -> the garment's directory
// in that workspace. A garment made in one size only is absent from the other's workspace.
const both = (a, b) => ({ "toddler-2y": a, "child-5y": b });
const OUTFITS = {
  zouave: { ws: both("p3-zouave-2y", "p3-zouave-5y"),
    garments: { zouave_bolero: "jacket", vest: "vest", zouave_trousers: "trousers", shirt: "shirt", sash: "sash", fez: "fez",
      gear: "gear" } },
  "zouave-turban": { ws: { "toddler-2y": "p1-zouave-2y" },
    garments: { jacket: "jacket", shirt: "shirt", trousers: "trousers", cap: "cap", sash: "sash", gear: "gear", gaiters: "gaiters" } },
  "hussar-dolman": { ws: both("p2-hussar-2y", "p2-hussar-5y"),
    garments: { dolman: "dolman", pelisse: "pelisse", breeches: "breeches", shako: "shako", gear: "gear" } },
  "hussar-pelisse": { ws: both("p9-pelisse-2y", "p9-pelisse-5y"), garments: { pelisse: "pelisse", trousers: "trousers", gear: "gear" } },
  "prussian-tunic": { ws: both("p4-prussian-2y", "p4-prussian-5y"), garments: { tunic: "tunic", trousers: "trousers", cap: "cap",
    helmet: "helmet", gear: "gear" } },
  "generals-tunic": { ws: both("p6-general-2y", "p6-general-5y"), garments: { tunic: "tunic", trousers: "trousers" } },
  "dress-tunic": { ws: both("p8-russian-2y", "p8-russian-5y"), garments: { tunic: "tunic", trousers: "trousers" } },
  landsknecht: { ws: { "child-5y": "p5-landsknecht-5y" }, garments: { doublet: "doublet", shirt: "shirt", pluderhose: "hose",
    stockings: "stockings", hat: "hat" } },
  "renaissance-dress": { ws: { "toddler-2y": "p5-renaissance-2y" }, garments: { dress: "dress", beret: "beret" } },
  viking: { ws: both("p7-viking-2y", "p7-viking-5y"), garments: { tunic: "tunic", undertunic: "undertunic", helmet: "helmet",
    cloak: "cloak", pelt: "pelt", gear: "gear", bracer: "bracer" } },
};
const WEARERS = ["toddler-2y", "child-5y"];
// A sash or belt worn at the waist is not draped; on the whole-outfit figure it is drawn as a band of its own cloth on
// the garments it is worn over (their directories), on every draped piece measured from the waist (placement
// y0_landmark "waist", the default). Its height comes from its pattern: the sash shows its cut width / 2.6 (sash.py
// cuts it 2.6 x the height it shows, hemmed and folded in thirds), the belt its own width. The sash sits from 0.75 of its height below the waist to 0.25 above; a belt
// over it on its middle, otherwise centred on the waist.
const WORN = {
  zouave: ["trousers", "vest", "shirt"], "zouave-turban": ["trousers", "shirt"], "hussar-pelisse": ["pelisse"],
  "prussian-tunic": ["tunic"], viking: ["tunic"],
};
function wornAtWaist(outfit, flatOf, ids) {
  const hosts = (WORN[outfit] ?? []).filter(d => ids.includes(d));
  const extent = (pc, k) => { const v = Object.values(pc.vertices).map(q => q[k]); return Math.max(...v) - Math.min(...v); };
  const sash = flatOf.sash?.pieces.find(p => p.id === "sash"), belt = flatOf.gear?.pieces.find(p => p.id === "belt");
  const shown = sash ? extent(sash, 0) / 2.6 : 0, worn = [];
  const band = (dir, pc, lo, hi) => ({ ...pc, id: `${dir}::${pc.id}`, sim: false,
    cut: { ...(pc.cut ?? {}), material: pc.cut?.material ?? flatOf[dir].fabric?.name ?? "cloth" },
    applied_on: hosts.flatMap(h => flatOf[h].pieces.filter(q => q.placement && q.sim !== false
      && (q.placement.y0_landmark ?? "waist") === "waist").map(q => {
      const y0 = q.placement.y0 ?? 0;
      return { piece: `${h}::${q.id}`, outline: [[-2000, y0 + lo], [2000, y0 + lo], [2000, y0 + hi], [-2000, y0 + hi]] };
    })) });
  if (!hosts.length) return worn;
  if (sash) worn.push(band("sash", sash, -0.75 * shown, 0.25 * shown));
  if (belt) { const c = sash ? -0.25 * shown : 0, w = extent(belt, 1); worn.push(band("gear", belt, c - w / 2, c + w / 2)); }
  return worn;
}
const CARD = { width: 840, height: 560 };
const json = p => JSON.parse(readFileSync(p, "utf8"));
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
/** What the cloth solver drapes: the simulated pieces' outlines and cuts. Notes, marks, seam allowances, a piece's
 *  cloth label (cut.material: the solver drapes the pattern's fabric) and the pieces it does not drape (trims, fur
 *  strips) can change without making a recorded drape stale. */
const drapeKey = pattern => JSON.stringify(pattern.pieces.filter(p => p.sim !== false).map(p =>
  ({ id: p.id, cut: p.cut && { ...p.cut, material: undefined }, vertices: p.vertices,
    edges: p.edges.map(({ id, from, to, curve }) => ({ id, from, to, curve })) })));
const TMP = mkdtempSync(path.join(tmpdir(), "ftx-stage-outfits-"));
// package() of the site's hussar drape packer: checks contact on every recorded frame (ftx viewer --check-contact),
// thins the replay and writes NAME.json / NAME.gz / NAME-summary.json / NAME-pattern.json; never overwrites.
const PACK = `import runpy, sys, pathlib
m = runpy.run_path(${JSON.stringify(path.join(SITE, "scripts/prepare-hussar-drape.py"))}, run_name="packing")
m["package"](pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]), pathlib.Path(sys.argv[3]), sys.argv[4])`;

/** Pack a finished native drape under a name from its recording, the pattern it is packed with and the packer, and
 *  return its stage entry; a package already made from all three is kept. */
function packDrape(sim, packing, out, publicDir, label) {
  const recorded = createHash("sha256").update(readFileSync(path.join(sim, "fold.pc2"))).digest("hex");
  const name = `drape-${createHash("sha256").update(recorded).update(packing)
    .update(readFileSync(path.join(SITE, "scripts/prepare-hussar-drape.py"))).digest("hex").slice(0, 12)}`;
  const packed = path.join(out, `${name}-summary.json`);
  if (!existsSync(packed)) {
    const clean = path.join(TMP, `${label}.pattern.json`);
    writeFileSync(clean, packing);
    if (mentionsPhoto(clean)) throw new Error(`${label}: the scrub left a photo mention; reword it in the workspace`);
    const pack = spawnSync("python3", ["-c", PACK, sim, clean, out, name], { stdio: ["ignore", "inherit", "inherit"],
      env: { ...process.env, FTX_BIN: process.env.FTX_BIN ?? "ftx" } });
    if (pack.status !== 0) throw new Error(`${sim}: packing failed`);
  }
  for (const f of [`${name}.json`, `${name}-pattern.json`, `${name}-summary.json`])
    if (mentionsPhoto(path.join(out, f))) throw new Error(`${path.join(out, f)} mentions a photo`);
  const summary = json(packed);
  if (summary.sourcePc2Sha256 !== recorded) throw new Error(`${packed}: packed from another recording`);
  // Keep the measured rise and actual arm pose together, including asymmetric poses.
  const rise = summary.flags?.find(flag => flag.startsWith("the body rides up "))?.split(" (")[0].slice("the body rides up ".length);
  return { name, source: `${publicDir}/${name}`,
    recording: { sourcePc2Sha256: summary.sourcePc2Sha256, layoutIntegrity: summary.layoutIntegrity,
      geometryIntegrity: summary.geometryIntegrity, ...(rise ? { rise } : {}) } };
}
/** The modelled pieces worn with a packed outfit (scripts/outfit-accessories.py: hats, belts, boots, ornaments, fur),
 *  under a name from their own content so a changed piece is never served stale; null for an outfit with none. */
function accessoriesOf(outfit, wearer, packageBase, out, publicDir, cloths) {
  const scratch = path.join(TMP, `${outfit}-${wearer}-accessories.json`);
  // the stage's cloth colours, so each applied piece is laid on its host as a smooth-edged layer of its own cloth
  const colours = path.join(TMP, `${outfit}-${wearer}-colours.json`);
  writeFileSync(colours, JSON.stringify({ ...(cloths?.colours ?? {}), __trims: cloths?.trims ?? {} }));
  const run = spawnSync("python3", ["-I", path.join(SITE, "scripts/outfit-accessories.py"), outfit, wearer, packageBase, scratch, colours],
    { encoding: "utf8", stdio: ["ignore", "pipe", "inherit"] });
  if (run.status !== 0) throw new Error(`${outfit} ${wearer}: the accessories failed`);
  const summary = JSON.parse(run.stdout);
  if (!summary.parts) return null;
  const bytes = readFileSync(scratch);
  const name = `accessories-${createHash("sha256").update(bytes).digest("hex").slice(0, 12)}.json`;
  if (!existsSync(path.join(out, name))) writeFileSync(path.join(out, name), bytes);
  return { accessories: `${publicDir}/${name}`, ...(summary.head ? { head: summary.head } : {}),
    ...(summary.crown ? { crown: summary.crown } : {}) };
}
/** The colours the stage paints a package in: each cloth its pieces and applied pieces name (CLOTH_COLOURS, refusing
 *  one it lacks) and the costume's braid colours. */
function clothsOf(packageJson, outfit, wearer) {
  const layout = json(packageJson);
  const labels = new Set([...Object.values(layout.cloth ?? {}), ...(layout.patches ?? []).map(p => p.cloth)]
    .flatMap(c => c.split(" / ")));
  const missing = [...labels].filter(c => !(c in CLOTH_COLOURS));
  if (missing.length) throw new Error(`${outfit} ${wearer}: no colour for cloth ${missing.join(", ")} (scripts/outfit-cloth.mjs)`);
  // A folded cut is one unfolded instance on the board. The packer's
  // anchors describe only the drawn half. Preserve the actual fold direction.
  const foldNormals = {};
  const pattern = json(packageJson.slice(0, -5) + "-pattern.json");
  for (const p of pattern.pieces) {
    if (!p.cut?.on_fold || !layout.cords.some(c => c.instance === p.id)) continue;
    const edge = p.edges.find(e => e.id === p.cut.on_fold);
    const [x, y] = p.vertices[edge.from], [u, v] = p.vertices[edge.to];
    const length = Math.hypot(u-x, v-y);
    if (!(length > 0)) throw new Error(`${packageJson}: degenerate fold on ${p.id}`);
    foldNormals[p.id] = [(y-v)/length, (u-x)/length];
  }
  return { colours: Object.fromEntries([...labels].sort().map(c => [c, CLOTH_COLOURS[c]])), trims: trimOf(outfit, wearer),
    ...(Object.keys(foldNormals).length ? { foldNormals } : {}) };
}
/** An admitted native drape: settled with no gating flag. */
const admitted = dir => {
  const reportPath = path.join(dir, "sim_report.json");
  if (!existsSync(reportPath)) return false;
  const report = json(reportPath);
  return (report.gating ?? []).length === 0 && report.numerical?.settled === true;
};

function finishRecording(entry, outfit, wearer) {
  if (!entry) return;
  const base = path.join(SITE, "public", entry.source);
  const integrity = data => "sha256-" + createHash("sha256").update(data).digest("base64");
  if (integrity(readFileSync(base + ".json")) !== entry.recording.layoutIntegrity ||
      integrity(readFileSync(base + ".gz")) !== entry.recording.geometryIntegrity)
    throw new Error(`Mismatched recording for ${outfit} ${wearer}`);
  const worn = accessoriesOf(outfit, wearer, base, path.dirname(base), path.posix.dirname(entry.source), entry.cloths);
  if (!worn) throw new Error(`Missing accessories for ${outfit} ${wearer}`);
  Object.assign(entry, { head: undefined, crown: undefined }, worn);
  console.log(outfit, wearer, path.basename(worn.accessories));
}

if (root === "--accessories-only") {
  const file = name => path.join(SITE, "components/wardrobe/outfit-" + name + ".json");
  const garments = json(file("data")), staged = json(file("ensembles"));
  const selected = new Set(process.argv.slice(3));
  for (const id of selected) if (!Object.hasOwn(garments, id)) throw new Error("Unknown outfit " + id);
  for (const [outfit, sizes] of Object.entries(garments)) {
    if (selected.size && !selected.has(outfit)) continue;
    for (const [wearer, pieces] of Object.entries(sizes)) {
      finishRecording(pieces.shirt?.drape, "shirt", wearer);
      const principal = Object.keys(OUTFITS[outfit].garments)[0];
      const entry = staged[outfit]?.[wearer] ?? pieces[principal]?.drape;
      finishRecording(entry, outfit, wearer);
    }
  }
  writeFileSync(file("data"), JSON.stringify(garments, null, 1) + "\n");
  writeFileSync(file("ensembles"), JSON.stringify(staged, null, 1) + "\n");
  process.exit(0);
}

// A full stage limited to some outfits (node scripts/stage-outfit-patterns.mjs WORKSPACE_ROOT OUTFIT ...) re-stages
// only those; every other outfit keeps its published entries as they are.
const only = new Set(process.argv.slice(3));
for (const id of only) if (!Object.hasOwn(OUTFITS, id)) throw new Error("Unknown outfit " + id);
const published = only.size ? { data: json(path.join(SITE, "components/wardrobe/outfit-data.json")),
  ensembles: json(path.join(SITE, "components/wardrobe/outfit-ensembles.json")) } : null;
const data = {}, ensembles = {};
for (const [outfit, { ws: wsOf, garments }] of Object.entries(OUTFITS)) {
  if (published && !only.has(outfit)) {
    data[outfit] = published.data[outfit] ?? {};
    ensembles[outfit] = published.ensembles[outfit] ?? {};
    continue;
  }
  data[outfit] = {};
  ensembles[outfit] = {};
  for (const wearer of WEARERS) {
    if (!wsOf[wearer]) continue;
    data[outfit][wearer] = {};
    const flatOf = {}; // garment directory -> the staged round's pattern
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
      flatOf[dir] = flatPattern;
      const program = flatPattern.meta?.program ? flatPattern.meta.program.replace(/^drafting\./, "") : null;
      copyFileSync(path.join(flat, "fit_spec.json"), path.join(out, "fit.json"));
      chmodSync(path.join(out, "fit.json"), 0o644);
      files.fit = `/exhibits/outfits/${outfit}/${wearer}/${garment}/fit.json`;
      // The page's picture of the sheet: the same master SVG with each piece filled in its own cloth's colour and
      // the small print hidden (scripts/outfit-cloth.mjs; the full-size files keep everything).
      writeFileSync(path.join(out, "preview.svg"), clothSheet(readFileSync(path.join(out, "pattern.svg"), "utf8"), outfit, wearer));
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
        // The cords and buttons on the stage are located from the pattern it is packed with: this round's pieces (the
        // same outlines as the drape's, by drapeKey, carrying this round's braid, marks and notes) on the drape's own
        // seams, so the figure wears what the sheet beside it shows. Packed under a name from the recording, that
        // pattern and the packer (which never overwrites a different drape): a new drape, a re-marked round or a
        // changed packer gets new files, and one already packed from all three is kept (packing re-runs the contact
        // check, about a minute).
        // the garment's pieces named by the cloth they are cut from (its own fabric for a piece without one)
        const clothed = { ...flatPattern, pieces: flatPattern.pieces.map(p => ({ ...p,
          cut: { ...(p.cut ?? {}), material: p.cut?.material ?? flatPattern.fabric?.name ?? "cloth" } })) };
        // The flat download can predate a change to the wrap. Keep the initial folds
        // with the recording along with its real closure pairs and seam definitions.
        const solved = json(pattern);
        const pieces = clothed.pieces.map(p => {
          const original = solved.pieces.find(q => q.id === p.id);
          return original && (original.placement?.flutes || p.placement?.flutes)
            ? { ...p, placement: original.placement } : p;
        });
        const packing = JSON.stringify(scrub({ ...solved, meta: clothed.meta, pieces }), null, 1) + "\n";
        const { name, source, recording } = packDrape(sim, packing, out, `/exhibits/outfits/${outfit}/${wearer}/${garment}`,
          `${outfit}-${wearer}-${garment}`);
        entry.drape = { closed, source, recording, cloths: clothsOf(path.join(out, `${name}.json`), outfit, wearer) };
        if (garment === "shirt") finishRecording(entry.drape, "shirt", wearer);
      }
      data[outfit][wearer][garment] = entry;
      console.log(`${outfit} ${wearer} ${garment}: flat ${entry.flat.status} (${entry.flat.round}); drape ${entry.drape ? (entry.drape.closed ? "packed (fastened)" : "packed") : gating.length ? `refused: ${gating.join("; ").slice(0, 90)}` : "none"}`);
    }
    // The whole outfit draped together in one contact system (ftx drape of an ftx-outfit-drape/1 request), from
    // WORKSPACE_ROOT/ensembles/<workspace>/<run>/ (request.json, drape/): the last admitted run in name order whose
    // every garment is of the staged round's pieces (drapeKey). It is packed with those rounds' pieces, each named
    // GARMENT::PIECE as the solver names them and carrying its own cloth, so the figure wears every piece in the cloth
    // its sheet shows (scripts/outfit-cloth.mjs colours); a garment the run leaves out (a hat, a belt) is not on it.
    const ensembleRoot = path.join(root, "ensembles", wsOf[wearer]);
    const dirToGarment = Object.fromEntries(Object.entries(garments).map(([g, d]) => [d, g]));
    let chosen = null;
    for (const run of existsSync(ensembleRoot) ? readdirSync(ensembleRoot).sort() : []) {
      const sim = path.join(ensembleRoot, run, "drape");
      if (!admitted(sim)) continue;
      const request = json(path.join(ensembleRoot, run, "request.json"));
      const stale = request.garments.filter(g => !flatOf[g.id] || drapeKey(g.pattern) !== drapeKey(flatOf[g.id]));
      if (stale.length) { console.log(`${outfit} ${wearer} outfit ${run}: of other pieces than the staged ${stale.map(g => g.id).join(", ")}`); continue; }
      chosen = { run, sim, request };
    }
    if (chosen) {
      const ids = chosen.request.garments.map(g => g.id);
      const pieces = [...ids.flatMap(id => flatOf[id].pieces.map(p => ({ ...p, id: `${id}::${p.id}`,
        cut: { ...(p.cut ?? {}), material: p.cut?.material ?? flatOf[id].fabric?.name ?? "cloth" } }))),
        ...wornAtWaist(outfit, flatOf, ids)];
      const first = flatOf[ids[0]];
      const packing = JSON.stringify(scrub({ schema: first.schema, units: first.units, style: "JOINT_OUTFIT",
        meta: { title: `${outfit} (${ids.join(", ")})` }, fabric: first.fabric, pieces, seams: [] }), null, 1) + "\n";
      const out = path.join(PUBLIC, outfit, wearer, "outfit");
      mkdirSync(out, { recursive: true });
      const packed = packDrape(chosen.sim, packing, out, `/exhibits/outfits/${outfit}/${wearer}/outfit`, `${outfit}-${wearer}-outfit`);
      // `closed`: a garment of the run is buttoned or hooked shut by its own closures (ftx spec 04 §2.8), as worn
      const closed = chosen.request.garments.some(g => (g.pattern.closures ?? []).length > 0);
      const cloths = clothsOf(path.join(out, `${packed.name}.json`), outfit, wearer);
      const worn = accessoriesOf(outfit, wearer, path.join(out, packed.name), out, `/exhibits/outfits/${outfit}/${wearer}/outfit`, cloths);
      ensembles[outfit][wearer] = { source: packed.source, recording: packed.recording,
        garments: ids.map(id => dirToGarment[id]), ...(closed ? { closed } : {}), ...(worn ?? {}), cloths };
      console.log(`${outfit} ${wearer} outfit: ${chosen.run} packed (${ids.join(", ")})${closed ? ", front closed" : ""}`);
    } else {
      // Only the principal garment anchors a solo look. If the tunic failed
      // admission, the trousers alone cannot position its belt and headgear.
      const garment = Object.keys(garments)[0];
      const e = data[outfit][wearer][garment];
      if (e?.drape) {
        const worn = accessoriesOf(outfit, wearer, path.join(SITE, "public", e.drape.source), path.join(PUBLIC, outfit, wearer, garment),
          `/exhibits/outfits/${outfit}/${wearer}/${garment}`, e.drape.cloths);
        if (worn) Object.assign(e.drape, worn);
      }
    }
  }
}
// The card picture of an outfit for the wardrobe section (/media/cards/costume-ID.webp). A draped outfit's card is its
// sewn 3D stage (the whole outfit where there is one), captured by scripts/render-exhibit-cards.mjs (re-run it after a drape changes); it is left alone here
// once it exists. Any other outfit gets its first garment's pattern sheet on paper (age 5, or age 2 when it is not
// made at age 5), the pieces filled in the costume's cloth colour (a look, not a fabric).
for (const [outfit, { garments }] of Object.entries(OUTFITS)) {
  const card = path.join(SITE, "public/media/cards", `costume-${outfit}.webp`);
  const draped = Object.keys(ensembles[outfit]).length > 0
    || Object.values(data[outfit]).some(sizes => Object.values(sizes).some(e => e.drape));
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
writeFileSync(path.join(SITE, "components/wardrobe/outfit-ensembles.json"), JSON.stringify(ensembles, null, 1) + "\n");
console.log("wrote components/wardrobe/outfit-data.json and outfit-ensembles.json");
rmSync(TMP, { recursive: true, force: true }); // this run's own scrubbed pattern copies
