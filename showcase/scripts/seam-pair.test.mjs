import assert from "node:assert/strict";
import test from "node:test";
import {
  DEFAULT_SEAM_TOLERANCE_MM,
  compareSeamPair,
  contiguousRuns,
  courseStretches,
  measurePieceEdge,
  pieceBounds,
} from "../components/knit/seamPair.mjs";

function makePiece(gauge, coords) {
  return {
    name: "synthetic",
    gauge,
    course: coords.map(([c]) => c),
    wale: coords.map(([, w]) => w),
    kind: coords.map(() => 0),
    bed: coords.map(() => 0),
    run: coords.map(() => 0),
    cam: coords.map(() => 7),
    p0: coords.map(() => -1),
    p1: coords.map(() => -1),
    passStart: [0],
    passDir: [1],
    runMetres: [1],
    turns: [],
  };
}

test("measurePieceEdge computes exact Euclidean stitch-centre lengths across gauges and sloped edges", () => {
  // 20 wales x 25 courses per 100 mm -> pitch = 5 mm, height = 4 mm.
  // Vertical 11-course rectangle (c = 0..10, w = 0..5): height between centres = 10 * 4 = 40 mm.
  const rect = [];
  for (let c = 0; c <= 10; c++) {
    for (let w = 0; w <= 5; w++) rect.push([c, w]);
  }
  const p = makePiece([20, 25], rect);
  const b = pieceBounds(p);
  assert.equal(b.walePitchMm, 5);
  assert.equal(b.courseHeightMm, 4);
  assert.equal(b.widthMm, 30);
  assert.equal(b.heightMm, 44);

  const right = measurePieceEdge(p, { edge: "right" });
  assert.equal(right.mm, 40);
  assert.equal(right.stitchCount, 11);
  assert.deepEqual(right.courseSpan, [0, 10]);

  const top = measurePieceEdge(p, { edge: "top" });
  assert.equal(top.mm, 25); // 5 steps * 5 mm
  assert.equal(top.stitchCount, 6);
  assert.equal(top.stretchCount, 1);

  // Sloped edge: right edge steps left by 1 wale every course -> hypot(5, 4) per step * 4 steps.
  const sloped = [];
  for (let c = 0; c <= 4; c++) {
    for (let w = 0; w <= 8 - c; w++) sloped.push([c, w]);
  }
  const sp = makePiece([20, 25], sloped);
  const sRight = measurePieceEdge(sp, { edge: "right" });
  assert.ok(Math.abs(sRight.mm - 4 * Math.hypot(5, 4)) < 1e-9);
});

test("top and bottom edges never bridge across an open neckline or divided-hem gap", () => {
  assert.deepEqual(contiguousRuns([5, 1, 2, 0, 6, 7]), [[0, 1, 2], [5, 6, 7]]);
  // Split top course: left shoulder w = 0..3 (3 steps = 15 mm), open neck gap w = 4..5, right shoulder w = 6..10 (4 steps = 20 mm).
  const coords = [];
  for (let w = 0; w <= 10; w++) coords.push([0, w]);
  for (let w = 0; w <= 3; w++) coords.push([1, w]);
  for (let w = 6; w <= 10; w++) coords.push([1, w]);
  const split = makePiece([20, 25], coords);

  assert.deepEqual(courseStretches(split, 1), [[0, 1, 2, 3], [6, 7, 8, 9, 10]]);
  const leftShoulder = measurePieceEdge(split, { edge: "top", stretchIndex: 0 });
  const rightShoulder = measurePieceEdge(split, { edge: "top", stretchIndex: 1 });
  assert.equal(leftShoulder.stretchCount, 2);
  assert.equal(leftShoulder.mm, 15);
  assert.equal(rightShoulder.mm, 20);
  // Neither shoulder may include gap wales 4 or 5.
  for (const [, w] of [...leftShoulder.at, ...rightShoulder.at]) {
    assert.ok(w !== 4 && w !== 5);
  }
});

test("compareSeamPair enforces exact 6 mm tolerance and reports actionable course/stitch repairs", () => {
  const mkRect = (courses, gauge = [20, 25]) => {
    const coords = [];
    for (let c = 0; c <= courses; c++) {
      for (let w = 0; w <= 4; w++) coords.push([c, w]);
    }
    return makePiece(gauge, coords);
  };

  // Piece A: 20 courses * 4 mm = 80 mm; Piece B: 21 courses * 4 mm = 84 mm (diff 4 mm <= 6 mm -> agrees).
  const a = measurePieceEdge(mkRect(20), { edge: "right" });
  const bAgree = measurePieceEdge(mkRect(21), { edge: "left" });
  const ok = compareSeamPair(a, bAgree, DEFAULT_SEAM_TOLERANCE_MM, "Front", "Back");
  assert.equal(ok.valid, true);
  assert.equal(ok.agrees, true);
  assert.equal(ok.absDiffMm, 4);
  assert.equal(ok.repair, null);

  // Piece B at a different gauge: 25 courses * 4 mm = 100 mm (diff 20 mm > 6 mm -> disagrees with ~5 courses repair).
  const bLong = measurePieceEdge(mkRect(25), { edge: "left" });
  const bad = compareSeamPair(a, bLong, DEFAULT_SEAM_TOLERANCE_MM, "Front", "Back");
  assert.equal(bad.valid, true);
  assert.equal(bad.agrees, false);
  assert.equal(bad.diffMm, 20);
  assert.match(bad.repair, /Back is 20\.0 mm longer than Front/);
  assert.match(bad.repair, /~5 courses/);

  // Degenerate 1-stitch range refuses as invalid.
  const oneStitch = measurePieceEdge(mkRect(10), { edge: "right", fromCourse: 5, toCourse: 5 });
  const inv = compareSeamPair(oneStitch, bAgree);
  assert.equal(inv.valid, false);
  assert.equal(inv.agrees, false);
  assert.match(inv.repair, /at least two stitches/);
});
