"use client";

import { useEffect, useMemo, useRef, useState } from "react";
import { drawFabric, fabricBox, innerWidth } from "./KnitFabric";
import type { KnitPiece } from "./knitData";
import {
  DEFAULT_SEAM_TOLERANCE_MM,
  compareSeamPair,
  measurePieceEdge,
  pieceBounds,
  type PieceEdgeSpec,
  type SeamEdgeSide,
} from "./seamPair.mjs";

export interface NamedKnitPiece {
  name: string;
  piece: KnitPiece;
}

const fmt = (n: number, d = 0) =>
  n.toLocaleString("en-GB", { maximumFractionDigits: d, minimumFractionDigits: d });

const EDGE_LABELS: [SeamEdgeSide, string][] = [
  ["left", "Left edge"],
  ["right", "Right edge"],
  ["top", "Top edge"],
  ["bottom", "Bottom edge"],
];

function fullEdgeSpec(piece: KnitPiece, edge: SeamEdgeSide): PieceEdgeSpec {
  const b = pieceBounds(piece);
  return { edge, fromCourse: b.minC, toCourse: b.maxC, stretchIndex: 0, topMode: "none" };
}

function edgeDescription(spec: PieceEdgeSpec, stretchCount: number): string {
  if (spec.edge === "top" || spec.edge === "bottom") {
    const base = spec.edge === "top" ? "Top edge" : "Bottom edge";
    if (stretchCount > 1) {
      const idx = (spec.stretchIndex ?? 0) + 1;
      return `${base} (section ${idx} of ${stretchCount})`;
    }
    return base;
  }
  const base = spec.edge === "left" ? "Left edge" : "Right edge";
  const topNote = spec.topMode === "half" ? " + half top" : spec.topMode === "stretch" ? " + shoulder top" : "";
  return `${base}, courses ${spec.fromCourse ?? 0}–${spec.toCourse ?? 0}${topNote}`;
}

export default function DrawnSeamWorkbench({
  initialA,
  initialB,
  studioPiece,
  studioPendingOrRefused,
}: {
  initialA: NamedKnitPiece;
  initialB: NamedKnitPiece;
  studioPiece: NamedKnitPiece | null;
  studioPendingOrRefused: boolean;
}) {
  const [pieceA, setPieceA] = useState<NamedKnitPiece>(initialA);
  const [pieceB, setPieceB] = useState<NamedKnitPiece>(initialB);
  const [specA, setSpecA] = useState<PieceEdgeSpec>(() => fullEdgeSpec(initialA.piece, "right"));
  const [specB, setSpecB] = useState<PieceEdgeSpec>(() => fullEdgeSpec(initialB.piece, "left"));
  const [toleranceMm, setToleranceMm] = useState<number>(DEFAULT_SEAM_TOLERANCE_MM);
  const [width, setWidth] = useState(0);
  const canvasRef = useRef<HTMLCanvasElement>(null);

  const boundsA = useMemo(() => pieceBounds(pieceA.piece), [pieceA]);
  const boundsB = useMemo(() => pieceBounds(pieceB.piece), [pieceB]);
  const measA = useMemo(() => measurePieceEdge(pieceA.piece, specA), [pieceA, specA]);
  const measB = useMemo(() => measurePieceEdge(pieceB.piece, specB), [pieceB, specB]);
  const agreement = useMemo(
    () => compareSeamPair(measA, measB, toleranceMm, `Piece A (${pieceA.name})`, `Piece B (${pieceB.name})`),
    [measA, measB, toleranceMm, pieceA.name, pieceB.name],
  );

  useEffect(() => {
    const parent = canvasRef.current?.parentElement;
    if (!parent) return;
    const ro = new ResizeObserver(() => setWidth(innerWidth(parent, 760)));
    ro.observe(parent);
    return () => ro.disconnect();
  }, []);

  useEffect(() => {
    const el = canvasRef.current;
    if (!el) return;
    const boxA = fabricBox(pieceA.piece);
    const boxB = fabricBox(pieceB.piece);
    const gapMm = 36;
    const totalMm = Math.max(boundsA.widthMm + boundsB.widthMm + gapMm, 40);
    const tallMm = Math.max(boundsA.heightMm, boundsB.heightMm, 40);
    const w = width || innerWidth(el.parentElement, 760);
    const scale = Math.min((w - 16) / totalMm, 380 / tallMm);
    const h = Math.max(180, tallMm * scale + 52);
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    el.width = Math.round(w * dpr);
    el.height = Math.round(h * dpr);
    el.style.width = `${w}px`;
    el.style.height = `${h}px`;

    const ctx = el.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    const startX = (w - (boundsA.widthMm + boundsB.widthMm + gapMm) * scale) / 2;
    const origA = { x: startX, y: 12 + (tallMm - boundsA.heightMm) * scale };
    const origB = { x: startX + (boundsA.widthMm + gapMm) * scale, y: 12 + (tallMm - boundsB.heightMm) * scale };

    drawFabric(ctx, pieceA.piece, { x: origA.x, y: origA.y, scale, box: boxA, look: "plain", dim: true });
    drawFabric(ctx, pieceB.piece, { x: origB.x, y: origB.y, scale, box: boxB, look: "plain", dim: true });

    const toPx = (
      piece: KnitPiece,
      orig: { x: number; y: number },
      box: ReturnType<typeof fabricBox>,
      [course, wale]: [number, number],
    ): [number, number] => [
      orig.x + (wale - box.minW + 0.5) * (100 / piece.gauge[0]) * scale,
      orig.y + (box.maxC - course + 0.5) * (100 / piece.gauge[1]) * scale,
    ];

    const ptsA = measA.at.map(pt => toPx(pieceA.piece, origA, boxA, pt));
    const ptsB = measB.at.map(pt => toPx(pieceB.piece, origB, boxB, pt));

    // Dashed alignment lines linking the ends of the two seam edges.
    if (ptsA.length >= 2 && ptsB.length >= 2) {
      ctx.save();
      ctx.setLineDash([4, 4]);
      ctx.strokeStyle = agreement.agrees ? "rgba(63,107,58,0.55)" : "rgba(162,70,40,0.55)";
      ctx.lineWidth = 1.4;
      for (const [pa, pb] of [
        [ptsA[0], ptsB[0]],
        [ptsA[ptsA.length - 1], ptsB[ptsB.length - 1]],
      ]) {
        ctx.beginPath();
        ctx.moveTo(pa[0], pa[1]);
        ctx.lineTo(pb[0], pb[1]);
        ctx.stroke();
      }
      ctx.restore();
    }

    const drawEdge = (pts: [number, number][], color: string) => {
      if (!pts.length) return;
      ctx.strokeStyle = color;
      ctx.fillStyle = color;
      ctx.lineWidth = 4;
      ctx.lineCap = "round";
      ctx.lineJoin = "round";
      ctx.beginPath();
      pts.forEach(([x, y], i) => (i ? ctx.lineTo(x, y) : ctx.moveTo(x, y)));
      ctx.stroke();
      for (const [x, y] of [pts[0], pts[pts.length - 1]]) {
        ctx.beginPath();
        ctx.arc(x, y, 4.2, 0, Math.PI * 2);
        ctx.fill();
      }
    };
    drawEdge(ptsA, "#a24628");
    drawEdge(ptsB, "#2f5d62");

    ctx.font = "600 11px 'IBM Plex Mono', monospace";
    const labelY = h - 24;
    const subY = h - 9;
    const maxWidthA = Math.max(60, origB.x - origA.x - 10);
    const maxWidthB = Math.max(60, w - origB.x - 8);
    ctx.fillStyle = "#a24628";
    ctx.fillText(`A · ${pieceA.name.toUpperCase()} (${fmt(measA.mm, 1)} mm)`, origA.x, labelY, maxWidthA);
    ctx.fillStyle = "#6b6457";
    ctx.font = "500 10.5px 'IBM Plex Mono', monospace";
    ctx.fillText(
      `${fmt(boundsA.widthMm)} × ${fmt(boundsA.heightMm)} mm · ${pieceA.piece.gauge[0]}×${pieceA.piece.gauge[1]}`,
      origA.x,
      subY,
      maxWidthA,
    );

    ctx.font = "600 11px 'IBM Plex Mono', monospace";
    ctx.fillStyle = "#2f5d62";
    ctx.fillText(`B · ${pieceB.name.toUpperCase()} (${fmt(measB.mm, 1)} mm)`, origB.x, labelY, maxWidthB);
    ctx.fillStyle = "#6b6457";
    ctx.font = "500 10.5px 'IBM Plex Mono', monospace";
    ctx.fillText(
      `${fmt(boundsB.widthMm)} × ${fmt(boundsB.heightMm)} mm · ${pieceB.piece.gauge[0]}×${pieceB.piece.gauge[1]}`,
      origB.x,
      subY,
      maxWidthB,
    );
  }, [pieceA, pieceB, boundsA, boundsB, measA, measB, agreement.agrees, width]);

  const isFullEdge = (spec: PieceEdgeSpec, bounds: ReturnType<typeof pieceBounds>, edge: SeamEdgeSide) => {
    if (spec.edge !== edge) return false;
    if (edge === "left" || edge === "right") {
      return (
        (spec.fromCourse ?? bounds.minC) === bounds.minC &&
        (spec.toCourse ?? bounds.maxC) === bounds.maxC &&
        (spec.topMode ?? "none") === "none"
      );
    }
    return (spec.stretchIndex ?? 0) === 0;
  };
  const isPresetSeam = (edgeA: SeamEdgeSide, edgeB: SeamEdgeSide) =>
    isFullEdge(specA, boundsA, edgeA) && isFullEdge(specB, boundsB, edgeB);

  const applyPresetSeam = (edgeA: SeamEdgeSide, edgeB: SeamEdgeSide) => {
    setSpecA(fullEdgeSpec(pieceA.piece, edgeA));
    setSpecB(fullEdgeSpec(pieceB.piece, edgeB));
  };

  const captureA = () => {
    if (!studioPiece || studioPendingOrRefused) return;
    setPieceA(studioPiece);
    setSpecA(fullEdgeSpec(studioPiece.piece, specA.edge));
  };

  const captureB = () => {
    if (!studioPiece || studioPendingOrRefused) return;
    setPieceB(studioPiece);
    setSpecB(fullEdgeSpec(studioPiece.piece, specB.edge));
  };

  const swapPieces = () => {
    setPieceA(pieceB);
    setPieceB(pieceA);
    setSpecA(specB);
    setSpecB(specA);
  };

  const resetPair = () => {
    setPieceA(initialA);
    setPieceB(initialB);
    setSpecA(fullEdgeSpec(initialA.piece, "right"));
    setSpecB(fullEdgeSpec(initialB.piece, "left"));
    setToleranceMm(DEFAULT_SEAM_TOLERANCE_MM);
  };

  const renderEdgeControls = (
    slot: "A" | "B",
    named: NamedKnitPiece,
    bounds: ReturnType<typeof pieceBounds>,
    spec: PieceEdgeSpec,
    measured: ReturnType<typeof measurePieceEdge>,
    setSpec: (next: PieceEdgeSpec) => void,
    colorVar: string,
  ) => {
    const isSide = spec.edge === "left" || spec.edge === "right";
    const fromVal = spec.fromCourse ?? bounds.minC;
    const toVal = spec.toCourse ?? bounds.maxC;
    return (
      <fieldset className="kn-pair-edge" style={{ "--edge-color": colorVar } as React.CSSProperties}>
        <legend>
          Piece {slot}: <b>{named.name}</b> ({fmt(named.piece.course.length)} stitches)
        </legend>
        <div className="kn-seg kn-pair-sides" role="group" aria-label={`Piece ${slot} seam edge`}>
          {EDGE_LABELS.map(([side, label]) => (
            <button
              key={side}
              type="button"
              aria-pressed={spec.edge === side}
              onClick={() => setSpec(fullEdgeSpec(named.piece, side))}
            >
              {label}
            </button>
          ))}
        </div>
        {isSide ? (
          <div className="kn-pair-range">
            <label className="kn-slider">
              <span>
                Piece {slot} from course <b>{fromVal}</b>
              </span>
              <input
                type="range"
                aria-label={`Piece ${slot} from course`}
                min={bounds.minC}
                max={bounds.maxC}
                step={1}
                value={fromVal}
                onChange={e => {
                  const nextFrom = Number(e.target.value);
                  setSpec({ ...spec, fromCourse: nextFrom, toCourse: Math.max(nextFrom, toVal) });
                }}
              />
            </label>
            <label className="kn-slider">
              <span>
                Piece {slot} to course <b>{toVal}</b>
              </span>
              <input
                type="range"
                aria-label={`Piece ${slot} to course`}
                min={bounds.minC}
                max={bounds.maxC}
                step={1}
                value={toVal}
                onChange={e => {
                  const nextTo = Number(e.target.value);
                  setSpec({ ...spec, fromCourse: Math.min(fromVal, nextTo), toCourse: nextTo });
                }}
              />
            </label>
            <label className="kn-check">
              <input
                type="checkbox"
                checked={spec.topMode === "half"}
                onChange={e => setSpec({ ...spec, topMode: e.target.checked ? "half" : "none" })}
              />
              Include half the top edge (sleeve cap)
            </label>
          </div>
        ) : measured.stretchCount > 1 ? (
          <div className="kn-seg" role="group" aria-label={`Piece ${slot} separated section`}>
            {Array.from({ length: measured.stretchCount }, (_, idx) => (
              <button
                key={idx}
                type="button"
                aria-pressed={measured.stretchIndex === idx}
                onClick={() => setSpec({ ...spec, stretchIndex: idx })}
              >
                Section {idx + 1} of {measured.stretchCount}
              </button>
            ))}
          </div>
        ) : null}
      </fieldset>
    );
  };

  const canCapture = Boolean(studioPiece && !studioPendingOrRefused);
  const studioLabel = studioPiece ? `${studioPiece.name} (${fmt(studioPiece.piece.course.length)} sts)` : "studio shape";

  return (
    <div
      id="kn-seam-pair"
      className="kn-pair-block"
      data-seam-agreement={!agreement.valid ? "invalid" : agreement.agrees ? "agrees" : "disagrees"}
      data-piece-a={pieceA.name}
      data-piece-b={pieceB.name}
      data-a-mm={measA.mm.toFixed(1)}
      data-b-mm={measB.mm.toFixed(1)}
      data-diff-mm={agreement.absDiffMm.toFixed(1)}
    >
      <div className="kn-pair-head">
        <h3>Seam any two pieces from Shape Studio</h3>
        <p>
          Draw, reshape or pick any two pieces in <a href="#kn-shape">Chapter 02</a>, capture each one here, and pick
          which knitted edges sew together. Both pieces are drawn at one shared millimetre scale and measured stitch by
          stitch along their actual loop centres — open necklines and divided hems are never bridged.
        </p>
      </div>

      <div className="kn-pair-actions">
        <button type="button" onClick={captureA} disabled={!canCapture}>
          Use {studioLabel} as Piece A
        </button>
        <button type="button" onClick={captureB} disabled={!canCapture}>
          Use {studioLabel} as Piece B
        </button>
        <button type="button" onClick={swapPieces}>
          Swap A ↔ B
        </button>
        <button type="button" onClick={resetPair}>
          Reset to Front + Back
        </button>
        {studioPendingOrRefused && (
          <span className="kn-pair-wait" role="status">
            Finish knitting a valid shape in Chapter 02 before capturing it here.
          </span>
        )}
      </div>

      <div className="kn-pair-grid">
        <div className="kn-pair-stage-wrap">
          <div className="kn-seg kn-pair-presets" role="group" aria-label="Quick seam presets">
            <button type="button" aria-pressed={isPresetSeam("right", "left")} onClick={() => applyPresetSeam("right", "left")}>
              Side seam (A right ↔ B left)
            </button>
            <button type="button" aria-pressed={isPresetSeam("left", "right")} onClick={() => applyPresetSeam("left", "right")}>
              Opposite side (A left ↔ B right)
            </button>
            <button type="button" aria-pressed={isPresetSeam("top", "top")} onClick={() => applyPresetSeam("top", "top")}>
              Top / shoulder seam
            </button>
            <button type="button" aria-pressed={isPresetSeam("bottom", "bottom")} onClick={() => applyPresetSeam("bottom", "bottom")}>
              Hem / bottom seam
            </button>
          </div>
          <div className="kn-pair-canvas-wrap">
            <canvas
              ref={canvasRef}
              role="img"
              aria-label={`Piece A (${pieceA.name}, ${fmt(measA.mm, 1)} mm) beside Piece B (${pieceB.name}, ${fmt(measB.mm, 1)} mm) at equal scale`}
            />
          </div>
          <div className="kn-pair-edges">
            {renderEdgeControls("A", pieceA, boundsA, specA, measA, setSpecA, "#a24628")}
            {renderEdgeControls("B", pieceB, boundsB, specB, measB, setSpecB, "#2f5d62")}
          </div>
        </div>

        <aside className="kn-pair-facts">
          <div
            className={agreement.agrees ? "kn-pair-verdict kn-pair-ok" : "kn-pair-verdict kn-pair-bad"}
            role={agreement.agrees ? "status" : "alert"}
          >
            <b>
              {!agreement.valid
                ? "Seam edges incomplete"
                : agreement.agrees
                  ? "Seam edges agree"
                  : "Seam edges disagree"}
            </b>
            <p>
              {!agreement.valid
                ? agreement.repair
                : agreement.agrees
                  ? `Difference is ${fmt(agreement.absDiffMm, 1)} mm (within the ${fmt(toleranceMm, 1)} mm limit).`
                  : agreement.repair}
            </p>
          </div>

          <dl>
            <div>
              <dt>Piece A edge</dt>
              <dd>
                <b>{fmt(measA.mm, 1)} mm</b> · {edgeDescription(specA, measA.stretchCount)} ({fmt(measA.stitchCount)}{" "}
                stitches)
              </dd>
            </div>
            <div>
              <dt>Piece B edge</dt>
              <dd>
                <b>{fmt(measB.mm, 1)} mm</b> · {edgeDescription(specB, measB.stretchCount)} ({fmt(measB.stitchCount)}{" "}
                stitches)
              </dd>
            </div>
            <div>
              <dt>Length difference</dt>
              <dd data-disagree={!agreement.agrees || undefined}>
                {agreement.diffMm >= 0 ? "+" : "−"}
                {fmt(agreement.absDiffMm, 1)} mm ({agreement.diffMm >= 0 ? "+" : "−"}
                {fmt(Math.abs(agreement.easePct), 1)}% B vs A)
              </dd>
            </div>
            <div>
              <dt>Stitch pairing ratio</dt>
              <dd>{agreement.stitchRatio}</dd>
            </div>
          </dl>

          <label className="kn-slider kn-pair-tol">
            <span>
              Agreement tolerance <b>{fmt(toleranceMm, 1)} mm</b>
            </span>
            <input
              type="range"
              aria-label="Seam agreement tolerance"
              min={1}
              max={15}
              step={0.5}
              value={toleranceMm}
              onChange={e => setToleranceMm(Number(e.target.value))}
            />
          </label>

          <p className="kn-3d-note">
            Measured along each knitted piece&rsquo;s stitch centres at its stated gauge (the same Euclidean edge check
            used by the engine&rsquo;s seamed pullover, 6 mm default limit). Flat stitch-graph agreement does not
            replace a washed swatch or physical basting when easing curved seams.
          </p>
        </aside>
      </div>
    </div>
  );
}
