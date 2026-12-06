// Bakes the home page's live drafting demo's first view: one round per garment at the starting height, made
// by the staged engine, so the page shows the engine's real output before the 7.6 MB engine has loaded.
// Usage (from showcase/): node scripts/bake-home-draft.mjs [PKG_DIR=public/workbench/pkg]
// Writes public/home/draft-opening.json. Rebake on every engine restage.
import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";
import { draftRound, PROGRAMS, STATURE } from "../public/home/draft.js";

const pkg = resolve(process.argv[2] ?? "public/workbench/pkg");
const ftx = await import(`${pkg}/ftx_wasm.js`);
await ftx.default({ module_or_path: readFileSync(`${pkg}/ftx_wasm_bg.wasm`) });
const out = { engine: ftx.wasm_interface_stamp(), stature: STATURE.start, garments: {} };
for (const program of PROGRAMS) {
  const t0 = performance.now();
  const [summary, round] = draftRound(ftx, { program, stature: STATURE.start });
  round.free();
  // The largest child's sheet size, so the page can draw every size on one fixed-scale cutting mat.
  const [largest, big] = draftRound(ftx, { program, stature: STATURE.max });
  big.free();
  const [, w, h] = /viewBox="0 0 ([\d.]+) ([\d.]+)"/.exec(largest.svg);
  summary.extent = [Math.ceil(Number(w)), Math.ceil(Number(h))];
  out.garments[program] = summary;
  console.log(`${program}: ${summary.status}, ${summary.seams.length} seams, ${summary.files.length} files, ${summary.points.length} points, ${(performance.now() - t0).toFixed(0)} ms`);
}
writeFileSync("public/home/draft-opening.json", JSON.stringify(out));
console.log("wrote public/home/draft-opening.json for", out.engine);
