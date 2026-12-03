// Exact stitch-centre edge measurement and seam length agreement for any two knitted pieces
// (drawn, preset, or baked). Uses the same Euclidean stitch-centre polyline distance as
// `knitData.ts::edgeAlong` and `ftx-pattern`'s seamed pullover check (6 mm default limit).
// Horizontal top/bottom edges never bridge across open necklines or divided-hem gaps.

/** @typedef {"left" | "right" | "top" | "bottom"} SeamEdgeSide */
/** @typedef {"none" | "stretch" | "half"} SeamTopMode */
/** @typedef {{edge: SeamEdgeSide, fromCourse?: number, toCourse?: number, stretchIndex?: number, topMode?: SeamTopMode}} PieceEdgeSpec */
/** @typedef {{gauge: [number, number], course: number[], wale: number[]}} KnitPieceLike */
/** @typedef {{minW: number, maxW: number, minC: number, maxC: number, walePitchMm: number, courseHeightMm: number, widthMm: number, heightMm: number}} PieceBounds */
/** @typedef {{edge: SeamEdgeSide, mm: number, at: [number, number][], stitchCount: number, courseSpan: [number, number], stretchCount: number, stretchIndex: number, stepMm: number, stepUnit: "courses" | "stitches"}} MeasuredSeamEdge */
/** @typedef {{valid: boolean, agrees: boolean, toleranceMm: number, aMm: number, bMm: number, diffMm: number, absDiffMm: number, easePct: number, stitchRatio: string, repair: string | null}} SeamAgreement */

/** Default maximum allowed seam-edge mismatch in mm (matching SeamedPulloverSpec). */
export const DEFAULT_SEAM_TOLERANCE_MM = 6.0;

/**
 * Split a list of wale indices into sorted contiguous runs (step 1).
 * @param {number[]} wales
 * @returns {number[][]}
 */
export function contiguousRuns(wales) {
  const unique = [...new Set(wales)].sort((a, b) => a - b);
  if (!unique.length) return [];
  const runs = [[unique[0]]];
  for (let i = 1; i < unique.length; i++) {
    const cur = runs[runs.length - 1];
    if (unique[i] === cur[cur.length - 1] + 1) {
      cur.push(unique[i]);
    } else {
      runs.push([unique[i]]);
    }
  }
  return runs;
}

/**
 * Bounding box and physical dimensions of a compact KnitPiece at its stated gauge.
 * @param {KnitPieceLike} piece
 * @returns {PieceBounds}
 */
export function pieceBounds(piece) {
  let minW = Infinity;
  let maxW = -Infinity;
  let minC = Infinity;
  let maxC = -Infinity;
  for (let i = 0; i < piece.wale.length; i++) {
    const w = piece.wale[i];
    const c = piece.course[i];
    if (w < minW) minW = w;
    if (w > maxW) maxW = w;
    if (c < minC) minC = c;
    if (c > maxC) maxC = c;
  }
  if (!piece.wale.length) {
    minW = maxW = minC = maxC = 0;
  }
  const validGauge =
    Array.isArray(piece.gauge) &&
    Number.isFinite(piece.gauge[0]) &&
    Number.isFinite(piece.gauge[1]) &&
    piece.gauge[0] > 0 &&
    piece.gauge[1] > 0;
  const walePitchMm = validGauge ? 100 / piece.gauge[0] : 0;
  const courseHeightMm = validGauge ? 100 / piece.gauge[1] : 0;
  return {
    minW,
    maxW,
    minC,
    maxC,
    walePitchMm,
    courseHeightMm,
    widthMm: piece.wale.length ? (maxW - minW + 1) * walePitchMm : 0,
    heightMm: piece.wale.length ? (maxC - minC + 1) * courseHeightMm : 0,
  };
}

/**
 * Return the contiguous wale runs present on a specific course.
 * @param {KnitPieceLike} piece
 * @param {number} targetCourse
 * @returns {number[][]}
 */
export function courseStretches(piece, targetCourse) {
  const wales = [];
  for (let i = 0; i < piece.course.length; i++) {
    if (piece.course[i] === targetCourse) wales.push(piece.wale[i]);
  }
  return contiguousRuns(wales);
}

/**
 * Measure one edge of a knitted piece from its actual stitch centres at its stated gauge.
 * @param {KnitPieceLike} piece
 * @param {PieceEdgeSpec} [spec]
 * @returns {MeasuredSeamEdge}
 */
export function measurePieceEdge(piece, spec) {
  const bounds = pieceBounds(piece);
  const { walePitchMm, courseHeightMm, minC, maxC } = bounds;
  const edge = spec?.edge ?? "right";
  if (!piece.course.length) {
    return {
      edge,
      mm: 0,
      at: [],
      stitchCount: 0,
      courseSpan: [0, 0],
      stretchCount: 0,
      stretchIndex: 0,
      stepMm: courseHeightMm,
      stepUnit: "courses",
    };
  }

  /** @type {[number, number][]} */
  let at = [];
  let stretchCount = 1;
  let stretchIndex = 0;
  let stepMm = courseHeightMm;
  /** @type {"courses" | "stitches"} */
  let stepUnit = "courses";

  if (edge === "top" || edge === "bottom") {
    const targetCourse = edge === "top" ? maxC : minC;
    const runs = courseStretches(piece, targetCourse);
    stretchCount = runs.length;
    stretchIndex = runs.length ? Math.min(Math.max(0, Math.trunc(spec?.stretchIndex ?? 0)), runs.length - 1) : 0;
    const chosen = runs[stretchIndex] ?? [];
    at = chosen.map(w => [targetCourse, w]);
    stepMm = walePitchMm;
    stepUnit = "stitches";
  } else {
    const side = edge === "left" ? "left" : "right";
    const from = Math.max(minC, Math.min(maxC, Math.round(spec?.fromCourse ?? minC)));
    const to = Math.max(from, Math.min(maxC, Math.round(spec?.toCourse ?? maxC)));
    const byCourse = new Map();
    for (let i = 0; i < piece.course.length; i++) {
      const c = piece.course[i];
      if (c < from || c > to) continue;
      const row = byCourse.get(c);
      if (row) row.push(piece.wale[i]);
      else byCourse.set(c, [piece.wale[i]]);
    }
    const courses = [...byCourse.keys()].sort((a, b) => a - b);
    at = courses.map(c => {
      const w = byCourse.get(c);
      return [c, side === "left" ? Math.min(...w) : Math.max(...w)];
    });
    const topMode = spec?.topMode ?? "none";
    if (topMode !== "none" && courses.length) {
      const topC = courses[courses.length - 1];
      const w = [...new Set(byCourse.get(topC))].sort((a, b) => (side === "left" ? a - b : b - a));
      const run = [w[0]];
      for (const x of w.slice(1)) {
        if (Math.abs(x - run[run.length - 1]) !== 1) break;
        run.push(x);
      }
      const mid = (Math.min(...w) + Math.max(...w)) / 2;
      for (const x of run.slice(1)) {
        if (topMode === "stretch" || (side === "left" ? x <= mid : x >= mid)) {
          at.push([topC, x]);
        }
      }
    }
  }

  let mm = 0;
  for (let i = 1; i < at.length; i++) {
    mm += Math.hypot((at[i][1] - at[i - 1][1]) * walePitchMm, (at[i][0] - at[i - 1][0]) * courseHeightMm);
  }
  const courseSpan = at.length ? [at[0][0], at[at.length - 1][0]] : [minC, minC];
  return {
    edge,
    mm,
    at,
    stitchCount: at.length,
    courseSpan,
    stretchCount,
    stretchIndex,
    stepMm,
    stepUnit,
  };
}

/**
 * Compare two measured knitted seam edges against an explicit tolerance in millimetres.
 * @param {MeasuredSeamEdge} a
 * @param {MeasuredSeamEdge} b
 * @param {number} [toleranceMm]
 * @param {string} [labelA]
 * @param {string} [labelB]
 * @returns {SeamAgreement}
 */
export function compareSeamPair(a, b, toleranceMm = DEFAULT_SEAM_TOLERANCE_MM, labelA = "Piece A", labelB = "Piece B") {
  const validTol = Number.isFinite(toleranceMm) && toleranceMm > 0;
  const validGauge =
    Number.isFinite(a.stepMm) && a.stepMm > 0 && Number.isFinite(b.stepMm) && b.stepMm > 0 && Number.isFinite(a.mm) && Number.isFinite(b.mm);
  const valid = validTol && validGauge && a.at.length >= 2 && b.at.length >= 2;
  const diffMm = b.mm - a.mm;
  const absDiffMm = Math.abs(diffMm);
  const easePct = a.mm > 0 ? (diffMm / a.mm) * 100 : 0;
  const agrees = valid && absDiffMm <= toleranceMm;

  let stitchRatio = `${a.stitchCount} : ${b.stitchCount}`;
  if (a.stitchCount > 0 && b.stitchCount > 0) {
    if (a.stitchCount === b.stitchCount) {
      stitchRatio = `${a.stitchCount} to ${b.stitchCount} (1 : 1)`;
    } else {
      const hi = Math.max(a.stitchCount, b.stitchCount);
      const lo = Math.min(a.stitchCount, b.stitchCount);
      stitchRatio = `${a.stitchCount} to ${b.stitchCount} (${(hi / lo).toFixed(2)} : 1)`;
    }
  }

  let repair = null;
  if (!valid) {
    repair = !validTol
      ? "Tolerance must be a positive finite number of millimetres."
      : !validGauge
        ? "Both pieces must have positive, finite stitch and course gauges."
        : "Each seam edge needs at least two stitches (widen the course range or pick a non-degenerate edge).";
  } else if (!agrees) {
    const bLonger = diffMm > 0;
    const longerLabel = bLonger ? labelB : labelA;
    const shorterLabel = bLonger ? labelA : labelB;
    const longer = bLonger ? b : a;
    const shorter = bLonger ? a : b;
    const cutSteps = Math.max(1, Math.round(absDiffMm / longer.stepMm));
    const addSteps = Math.max(1, Math.round(absDiffMm / shorter.stepMm));
    repair = `${longerLabel} is ${absDiffMm.toFixed(1)} mm longer than ${shorterLabel} (limit ${toleranceMm.toFixed(1)} mm). Shorten ${longerLabel}'s edge by ~${cutSteps} ${longer.stepUnit} or lengthen ${shorterLabel}'s edge by ~${addSteps} ${shorter.stepUnit} in Shape Studio, then capture it again.`;
  }

  return {
    valid,
    agrees,
    toleranceMm,
    aMm: a.mm,
    bMm: b.mm,
    diffMm,
    absDiffMm,
    easePct,
    stitchRatio,
    repair,
  };
}
