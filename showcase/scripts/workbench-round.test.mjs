// Use the serial package staged for the site. Only public downloads cross between rounds.
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { after, before, test } from "node:test";
import init, { run } from "../public/workbench/pkg/ftx_wasm.js";
import { parseTiledPdf } from "../public/labs/pdf-tiles.mjs";

const body = { mode: "chart", stature_cm: 92 };
const round = request => run(JSON.stringify({ body, ...request }), "2026-12-15", "2026-12-15T00:00:00Z");
let draft;
before(async () => {
  const bytes = await readFile(new URL("../public/workbench/pkg/ftx_wasm_bg.wasm", import.meta.url));
  await init({ module_or_path: bytes });
  draft = round({ program: "zouave_bolero", style: { chest_ease: 140 } });
});
after(() => draft?.free());

function download(name, source = draft) {
  const bytes = source.file(name);
  assert.ok(bytes?.length, "Missing download " + name);
  return bytes;
}
const document = (name, source) => JSON.parse(new TextDecoder().decode(download(name, source)));

test("chart measurements and chosen ease reach the bolero draft", () => {
  const page = JSON.parse(draft.page());
  const { fused } = document("measurements.json");
  const pattern = document("pattern.json");
  const flat = document("validation.json");
  assert.equal(page.basis.measurements, "READY_REFERENCE");
  assert.equal(fused.stature.value_mm, 920);
  assert.equal(fused.chest.primary_provenance, "CHART_PRIOR");
  assert.ok(fused.chest.flags.includes("PRIOR_ONLY"));
  assert.equal(pattern.meta.style.chest_ease, 140);
  const chest = flat.points.find(p => p.id === "chest");
  assert.equal(chest.body_mm, fused.chest.value_mm);
  assert.equal(chest.finished_mm, chest.body_mm + chest.ease_mm);
  assert.equal(flat.status, "CONVERGED");
  assert.deepEqual(page.validation, flat);
});

test("rechecking a lengthened front reports both side seam residuals", () => {
  const pattern = document("pattern.json");
  const fit_spec = document("fit_spec.json");
  const front = pattern.pieces.find(p => p.id === "front");
  for (const extension of [0, 20]) {
    front.vertices.side_hem[1] -= extension;
    const audit = round({ pattern, fit_spec });
    try {
      const saved = document("validation.json", audit);
      assert.equal(JSON.parse(audit.page()).status, extension ? "NOT_CONVERGED" : "CONVERGED");
      for (const id of ["side_R", "side_L"]) {
        const side = saved.seams.find(s => s.seam === id);
        assert.equal(side.status, extension ? "FAIL" : "PASS", id);
        assert.ok(Math.abs(side.residual_mm - extension) < 0.1, id + " residual in mm");
        assert.ok(Math.abs(side.len_a_mm - side.len_b_mm - extension) < 0.1, id + " signed length difference");
      }
    } finally {
      audit.free();
    }
  }
});

test("the A4 download preserves physical scale and tile joins", async () => {
  const pdf = await parseTiledPdf(download("ZOUAVE_BOLERO_A4.pdf"));
  assert.deepEqual([pdf.pageWidthMm, pdf.pageHeightMm], [210, 297]);
  assert.equal(pdf.scaleBarMm, 100);
  assert.equal(pdf.overlapMm, 5);
  assert.equal(pdf.printedTileCount + pdf.blankTileCount, pdf.cols * pdf.rows);
  assert.equal(pdf.totalPages, pdf.printedTileCount + 1);
  assert.deepEqual(pdf.tiles.find(t => t.name === "A1")?.joins, ["A1|B1", "A1|A2"]);
});

test("metric DXF and plotter paths carry the drafted back hem", () => {
  const { pieces } = document("pattern.json");
  const { cb_hem, side_hem } = pieces.find(p => p.id === "back").vertices;
  const width = side_hem[0] - cb_hem[0];
  const dxf = Buffer.from(download("ZOUAVE_BOLERO_AAMA_METRIC.dxf")).toString("ascii").split(/\r?\n/).map(s => s.trim()).join("\n");
  assert.match(dxf, /\nUnits:METRIC\n/);
  for (const piece of pieces) {
    assert.ok(dxf.includes("0\nBLOCK\n8\n0\n2\n" + piece.id + "\n"), "block " + piece.id);
    assert.ok(dxf.includes("0\nINSERT\n8\n1\n2\n" + piece.id + "\n"), "insert " + piece.id);
  }
  // AAMA layer 14 is the sewing line. The back is unfolded in DXF and on the fold in HPGL.
  const back = dxf.split("0\nBLOCK\n8\n0\n2\nback\n")[1].split("\nENDBLK\n")[0];
  const seam = [...back.matchAll(/\nVERTEX\n8\n14\n10\n([^\n]+)\n20\n([^\n]+)/g)];
  for (const x of [-width, width]) {
    assert.ok(seam.some(v => Math.abs(Number(v[1]) - x) < 0.01 && Number(v[2]) === side_hem[1]), "back hem x = " + x);
  }
  const plot = Buffer.from(download("ZOUAVE_BOLERO_plot.plt")).toString("ascii");
  const hem = plot.match(/PU(\d+),(\d+);\s*PD(\d+),(\d+),/);
  assert.ok(hem, "back sewing line");
  assert.equal(hem[2], hem[4]);
  assert.ok(Math.abs((Number(hem[3]) - Number(hem[1])) / 40 - width) < 0.05, "plotter hem in mm");
  assert.match(plot, /SP0;\s*PG;\s*$/);
});
