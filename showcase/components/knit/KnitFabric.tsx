"use client";

// Draws a knitted piece from the engine's stitch graph, at true proportions: one wale is 100/w mm wide and
// one course 100/c mm tall at the piece's gauge. Every mark is a stitch the engine recorded, drawn by its
// kind; `upto` draws only the first stitches in the order the yarn forms them.
import { useEffect, useRef } from "react";
import { KINDS, type KnitPiece } from "./knitData";

/** yarn: by carrier · shaping: increases, decreases, turns and edges · cam: by stitch size · plain: one
 *  neutral colour, for drawings whose own marks (seams) must stand out. */
export type FabricLook = "yarn" | "shaping" | "cam" | "plain";

const K = Object.fromEntries(KINDS.map((k, i) => [k, i])) as Record<(typeof KINDS)[number], number>;
const RUN_COLOURS = ["#2f5d62", "#b5822a", "#7a4f8a", "#3f6b3a"];
export const CAM_COLOURS = ["#2f5d62", "#b5822a", "#a24628", "#7a4f8a"];
const SHAPING = { base: "#d2c9b6", inc: "#3f7f3a", dec: "#a24628", tuck: "#b5822a", edge: "#5a5247", plain: "#b7ac96" };

/** The width a child canvas can take inside `el`: its client width less its horizontal padding. */
export function innerWidth(el: HTMLElement | null | undefined, fallback = 600) {
  if (!el) return fallback;
  const cs = getComputedStyle(el);
  return Math.max(0, el.clientWidth - parseFloat(cs.paddingLeft) - parseFloat(cs.paddingRight)) || fallback;
}

export interface FabricBox { minW: number; maxW: number; maxC: number }

export function fabricBox(piece: KnitPiece): FabricBox {
  let minW = Infinity, maxW = -Infinity, maxC = 0;
  for (let i = 0; i < piece.wale.length; i++) {
    minW = Math.min(minW, piece.wale[i]); maxW = Math.max(maxW, piece.wale[i]); maxC = Math.max(maxC, piece.course[i]);
  }
  return { minW, maxW, maxC };
}

/** Width over height of the drawn piece in millimetres. */
export function fabricAspect(piece: KnitPiece, box = fabricBox(piece)) {
  const w = (box.maxW - box.minW + 1) * (100 / piece.gauge[0]);
  const h = (box.maxC + 1) * (100 / piece.gauge[1]);
  return w / h;
}

export function drawFabric(ctx: CanvasRenderingContext2D, piece: KnitPiece, opts: {
  x: number; y: number; scale: number; box?: FabricBox; upto?: number; look?: FabricLook; thread?: boolean; dim?: boolean;
}) {
  const box = opts.box ?? fabricBox(piece);
  const cw = (100 / piece.gauge[0]) * opts.scale;
  const ch = (100 / piece.gauge[1]) * opts.scale;
  const n = Math.min(opts.upto ?? piece.kind.length, piece.kind.length);
  const look = opts.look ?? "yarn";
  const px = (i: number) => opts.x + (piece.wale[i] - box.minW + 0.5) * cw;
  const py = (i: number) => opts.y + (box.maxC - piece.course[i] + 0.5) * ch;
  const lw = Math.max(0.6, cw * 0.3);
  ctx.lineCap = "round";
  ctx.lineJoin = "round";

  const cams = look === "cam" ? [...new Set(piece.cam)].sort((a, b) => a - b) : [];
  const colour = (i: number) => {
    const k = piece.kind[i];
    if (look === "yarn") return RUN_COLOURS[piece.run[i] % RUN_COLOURS.length];
    if (look === "plain") return SHAPING.plain;
    if (look === "cam") return CAM_COLOURS[Math.max(0, cams.indexOf(piece.cam[i])) % CAM_COLOURS.length];
    if (k === K.increase || k === K.split) return SHAPING.inc;
    if (k === K.decrease) return SHAPING.dec;
    if (k === K.tuck) return SHAPING.tuck;
    if (k === K.bind_off || k === K.cast_on) return SHAPING.edge;
    return SHAPING.base;
  };

  for (let i = 0; i < n; i++) {
    const x = px(i), y = py(i), k = piece.kind[i];
    ctx.strokeStyle = colour(i);
    ctx.globalAlpha = opts.dim ? 0.35 : 1;
    ctx.lineWidth = lw;
    ctx.beginPath();
    if (k === K.purl) {
      // A purl bump: the loop's back, a short arc across the stitch.
      ctx.ellipse(x, y, cw * 0.38, ch * 0.26, 0, Math.PI * 1.05, Math.PI * 1.95);
    } else if (k === K.tuck) {
      ctx.moveTo(x - cw * 0.3, y - ch * 0.2);
      ctx.quadraticCurveTo(x, y + ch * 0.55, x + cw * 0.3, y - ch * 0.2);
    } else if (k === K.cast_on) {
      ctx.ellipse(x, y + ch * 0.1, cw * 0.32, ch * 0.3, 0, 0, Math.PI * 2);
    } else if (k === K.bind_off) {
      ctx.ellipse(x, y, cw * 0.48, ch * 0.22, 0, 0, Math.PI * 2);
    } else {
      // A knit stitch from the front: the two legs of the loop meet at the bottom.
      ctx.moveTo(x - cw * 0.42, y - ch * 0.5);
      ctx.quadraticCurveTo(x - cw * 0.12, y + ch * 0.05, x, y + ch * 0.42);
      ctx.moveTo(x + cw * 0.42, y - ch * 0.5);
      ctx.quadraticCurveTo(x + cw * 0.12, y + ch * 0.05, x, y + ch * 0.42);
    }
    ctx.stroke();
    // A decrease pulls a second loop into the stitch: draw that loop's path from its own column.
    if (k === K.decrease && piece.p1[i] >= 0 && piece.p1[i] < n) {
      ctx.lineWidth = Math.max(0.5, lw * 0.6);
      ctx.beginPath();
      ctx.moveTo(px(piece.p1[i]), py(piece.p1[i]));
      ctx.lineTo(x, y + ch * 0.3);
      ctx.stroke();
    }
  }
  ctx.globalAlpha = 1;

  if (opts.thread && n > 0) {
    // The yarn's path over the last few hundred stitches, ending at the stitch being formed.
    const from = Math.max(0, n - 240);
    ctx.lineWidth = Math.max(0.8, cw * 0.12);
    for (let i = from + 1; i < n; i++) {
      if (piece.run[i] !== piece.run[i - 1]) continue;
      ctx.strokeStyle = `rgba(162,70,40,${(0.15 + 0.8 * (i - from) / (n - from)).toFixed(3)})`;
      ctx.beginPath();
      ctx.moveTo(px(i - 1), py(i - 1));
      ctx.lineTo(px(i), py(i));
      ctx.stroke();
    }
    const last = n - 1;
    ctx.fillStyle = "#a24628";
    ctx.beginPath();
    ctx.arc(px(last), py(last), Math.max(2.5, cw * 0.45), 0, Math.PI * 2);
    ctx.fill();
  }
}

/** A canvas that fits its piece to the container's width (or `height`), crisp at the device's pixel ratio. */
export default function KnitFabric({ piece, upto, look = "yarn", thread = false, maxHeight = 640, label }: {
  piece: KnitPiece; upto?: number; look?: FabricLook; thread?: boolean; maxHeight?: number; label: string;
}) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const size = useRef({ w: 0, h: 0 });
  const props = useRef({ piece, upto, look, thread, maxHeight });
  props.current = { piece, upto, look, thread, maxHeight };
  const draw = useRef(() => {});
  draw.current = () => {
    const el = canvas.current;
    if (!el) return;
    const p = props.current;
    const box = fabricBox(p.piece);
    const aspect = fabricAspect(p.piece, box);
    const parentWidth = innerWidth(el.parentElement);
    const w = Math.min(parentWidth, p.maxHeight * aspect);
    const h = w / aspect;
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    if (size.current.w !== w || size.current.h !== h) {
      el.width = Math.round(w * dpr); el.height = Math.round(h * dpr);
      el.style.width = `${w}px`; el.style.height = `${h}px`;
      size.current = { w, h };
    }
    const ctx = el.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const mmWide = (box.maxW - box.minW + 1) * (100 / p.piece.gauge[0]);
    drawFabric(ctx, p.piece, { x: 0, y: 0, scale: w / mmWide, box, upto: p.upto, look: p.look, thread: p.thread });
  };

  useEffect(() => {
    const parent = canvas.current?.parentElement;
    if (!parent) return;
    const ro = new ResizeObserver(() => draw.current());
    ro.observe(parent);
    return () => ro.disconnect();
  }, []);
  useEffect(() => { draw.current(); }, [piece, upto, look, thread, maxHeight]);

  return <canvas ref={canvas} className="kn-fabric" role="img" aria-label={label} />;
}
