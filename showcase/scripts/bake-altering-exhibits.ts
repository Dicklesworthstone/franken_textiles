// Precomputes the altering page's first view with the staged engine (public/workbench/pkg): the bolero as
// drafted, and the page's opening step (lengthen the back), through the same steps the page's worker runs
// (public/altering/steps.js), so the page shows the engine's own results before the reader's tab has loaded it.
//
//   bun scripts/bake-altering-exhibits.ts            (from showcase/)
//
// Writes public/exhibits/alter/opening.json, stamped with the engine it came from. Rerun it whenever the
// staged engine changes.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { defaults, TOOLS } from "../components/alter/operations";
// A plain ES module shared with the browser worker.
import { draft, replay } from "../public/altering/steps.js";

const here = new URL("..", import.meta.url);
const pkg = new URL("public/workbench/pkg/", here);
const wasmBytes = readFileSync(new URL("ftx_wasm_bg.wasm", pkg));
const ftx = await import(new URL("ftx_wasm.js", pkg).href);
await ftx.default({ module_or_path: wasmBytes });
const engine = { stamp: ftx.wasm_interface_stamp(), wasm_sha256: createHash("sha256").update(wasmBytes).digest("hex") };

const base = draft(ftx);
const tool = TOOLS[0];
const op = tool.make(defaults(tool));
const opening = replay(ftx, base, [op]);
if ("refusedAt" in opening) throw new Error(`the opening step was refused: ${opening.message}`);
console.log("drafted", base.checks.status, "| opening", JSON.stringify(op), "->", opening.checks.status, opening.why[0]);
console.log("failing seams", opening.checks.seams.filter((s: { status: string }) => s.status !== "PASS").map((s: { seam: string }) => s.seam).join(" "));

const dir = new URL("public/exhibits/alter/", here);
mkdirSync(dir, { recursive: true });
const text = JSON.stringify({ schema: "ftx-showcase-altering/1", engine, drafted: { pieces: base.pieces, checks: base.checks },
  opening: { tool: tool.kind, values: defaults(tool), op, ...opening } });
writeFileSync(new URL("opening.json", dir), text);
console.log(`opening.json ${(text.length / 1024).toFixed(0)} KB`);
