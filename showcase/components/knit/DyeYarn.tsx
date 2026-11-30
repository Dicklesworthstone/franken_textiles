"use client";

// One dyed yarn becoming a knitted picture. The colours are the engine's predicted stitch colours
// (`predicted_stitch_srgb`, course by course from the first course knitted, wales left to right); the
// drawing lays them along the yarn in the order the stitches use it: every course in the same direction for
// a tube, alternate courses reversed for a flat piece.
import { useEffect, useRef, useState } from "react";
import type { DyeView } from "./knitData";
import { innerWidth } from "./KnitFabric";

type RGB = [number, number, number];
const css = (c: RGB) => `rgb(${c[0]},${c[1]},${c[2]})`;

/** Index into `predicted` of the k-th stitch the yarn forms. */
export function yarnOrder(rows: number, cols: number, circular: boolean, k: number) {
  const course = Math.floor(k / cols), step = k % cols;
  const wale = !circular && course % 2 === 1 ? cols - 1 - step : step;
  return course * cols + wale;
}

export default function DyeYarn({ view, progress }: { view: DyeView; progress: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [width, setWidth] = useState(0);
  // Redraw when the stage changes width (a rotated phone, a resized window).
  useEffect(() => {
    const parent = canvas.current?.parentElement;
    if (!parent) return;
    const ro = new ResizeObserver(() => setWidth(innerWidth(parent, 520)));
    ro.observe(parent);
    return () => ro.disconnect();
  }, []);
  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const [rows, cols] = view.grid;
    const total = rows * cols;
    const formed = Math.round(progress * total);
    const w = width || innerWidth(el.parentElement, 520);
    // Room on each side of the fabric for the course-direction arrow.
    const cell = Math.max(4, Math.min(18, Math.floor((w - 40) / cols)));
    const gridW = cell * cols, gridH = cell * rows;
    // The label sits above the yarn, so the line from the yarn down to the fabric never crosses it.
    const labelH = 14, stripH = 22, gap = 34;
    const h = labelH + stripH + gap + gridH + 8;
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    el.width = Math.round(w * dpr); el.height = Math.round(h * dpr); el.style.width = `${w}px`; el.style.height = `${h}px`;
    const ctx = el.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const left = Math.round((w - gridW) / 2);
    const top = labelH + stripH + gap;

    // The whole dyed yarn, start at the left, each stitch's stretch in its colour; the part already knitted
    // is faded and the mark is where the machine has reached.
    ctx.fillStyle = "#6b6457";
    ctx.font = "500 10px 'IBM Plex Mono', monospace";
    ctx.fillText(`START → THE DYED YARN · ${view.yarnMetres.toFixed(2)} m`, 0, 10);
    const seg = w / total;
    for (let k = 0; k < total; k++) {
      ctx.globalAlpha = k < formed ? 0.25 : 1;
      ctx.fillStyle = css(view.predicted[yarnOrder(rows, cols, view.circular, k)]);
      ctx.fillRect(k * seg, labelH + 4, seg + 0.6, stripH - 8);
    }
    ctx.globalAlpha = 1;
    ctx.strokeStyle = "#cfc6b4";
    ctx.lineWidth = 1;
    ctx.strokeRect(0.5, labelH + 3.5, w - 1, stripH - 7);

    // The fabric so far, first course at the bottom.
    ctx.fillStyle = "#efe9dc";
    ctx.fillRect(left, top, gridW, gridH);
    for (let k = 0; k < formed; k++) {
      const i = yarnOrder(rows, cols, view.circular, k);
      const course = Math.floor(i / cols), wale = i % cols;
      const x = left + wale * cell, y = top + (rows - 1 - course) * cell;
      ctx.fillStyle = css(view.predicted[i]);
      // A stitch is a V: two legs meeting at the bottom of the cell.
      ctx.beginPath();
      ctx.moveTo(x, y);
      ctx.lineTo(x + cell / 2, y + cell * 0.35);
      ctx.lineTo(x + cell, y);
      ctx.lineTo(x + cell, y + cell * 0.55);
      ctx.lineTo(x + cell / 2, y + cell);
      ctx.lineTo(x, y + cell * 0.55);
      ctx.closePath();
      ctx.fill();
    }

    // Where the yarn goes next, and which way the current course runs.
    if (formed < total) {
      const i = yarnOrder(rows, cols, view.circular, formed);
      const course = Math.floor(i / cols), wale = i % cols;
      const dir = !view.circular && course % 2 === 1 ? -1 : 1;
      const x = left + (wale + 0.5) * cell, y = top + (rows - 1 - course + 0.5) * cell;
      const sx = formed * seg;
      ctx.strokeStyle = "#a24628";
      ctx.lineWidth = 1.5;
      ctx.beginPath();
      ctx.moveTo(sx, labelH + stripH - 4);
      ctx.bezierCurveTo(sx, top - gap * 0.2, x, top - gap * 0.4, x, y);
      ctx.stroke();
      // Which way this course runs, beside the fabric.
      ctx.fillStyle = "#a24628";
      ctx.font = "700 15px 'DM Sans', sans-serif";
      ctx.textBaseline = "middle";
      ctx.fillText(dir > 0 ? "→" : "←", dir > 0 ? left + gridW + 3 : left - 15, y);
      ctx.textBaseline = "alphabetic";
    }
  }, [view, progress, width]);
  return <canvas ref={canvas} className="kn-dye-canvas" role="img"
    aria-label={`Predicted knitted ${view.circular ? "tube" : "flat piece"}, ${Math.round(progress * 100)}% knitted`} />;
}

export function MotifSwatch({ pixels, rows, cols, size = 96 }: { pixels: RGB[]; rows: number; cols: number; size?: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    el.width = cols; el.height = rows;
    const ctx = el.getContext("2d")!;
    const img = ctx.createImageData(cols, rows);
    pixels.forEach((c, i) => { img.data.set([c[0], c[1], c[2], 255], i * 4); });
    ctx.putImageData(img, 0, 0);
  }, [pixels, rows, cols]);
  return <canvas ref={canvas} className="kn-motif" style={{ width: size, height: (size * rows) / cols }} aria-hidden="true" />;
}
