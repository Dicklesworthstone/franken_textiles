"use client";

// Replays a Knitout program, operation by operation, on a drawing of a two-bed (V-bed) knitting machine:
// which needles hold loops, where the yarn carrier is, how far the back bed is racked, and which loops are
// transferred. It is a replay of the engine's own program text, not a simulation of yarn.
import { useEffect, useMemo, useRef, useState } from "react";
import type { KnitoutOp } from "./knitData";
import { innerWidth } from "./KnitFabric";

interface Machine {
  front: Map<number, number>;
  back: Map<number, number>;
  rack: number;
  carrier: { x: number; dir: number } | null;
  carriers: Set<string>;
  // Formed stitches per column (front needle number), newest last: 0 knit, 1 purl (back bed), 2 tuck.
  fabric: Map<number, number[]>;
  transfers: number;
  formed: number;
  maxLoops: number;
}

const fresh = (): Machine => ({
  front: new Map(), back: new Map(), rack: 0, carrier: null, carriers: new Set(), fabric: new Map(), transfers: 0, formed: 0, maxLoops: 0,
});

function bedOf(m: Machine, bed?: string) { return bed?.startsWith("b") ? m.back : m.front; }
// At racking r, front needle n faces back needle n - r: a back needle m sits at column m + r.
function column(m: Machine, bed: string | undefined, needle: number) { return bed?.startsWith("b") ? needle + m.rack : needle; }

function step(m: Machine, op: KnitoutOp) {
  const n = op.needle ?? 0;
  switch (op.op) {
    case "knit": case "tuck": case "split": {
      const bed = bedOf(m, op.bed);
      if (op.op === "split" && op.toNeedle !== undefined) {
        const to = bedOf(m, op.toBed);
        to.set(op.toNeedle, (to.get(op.toNeedle) ?? 0) + (bed.get(n) ?? 0));
        bed.set(n, 1);
        m.transfers++;
      } else if (op.op === "knit") bed.set(n, 1);
      else bed.set(n, (bed.get(n) ?? 0) + 1);
      m.maxLoops = Math.max(m.maxLoops, bed.get(n) ?? 0);
      const col = column(m, op.bed, n);
      if (op.op !== "split") {
        const rows = m.fabric.get(col) ?? [];
        rows.push(op.op === "tuck" ? 2 : op.bed?.startsWith("b") ? 1 : 0);
        if (rows.length > 64) rows.shift();
        m.fabric.set(col, rows);
      }
      if (op.op !== "tuck") m.formed++;
      m.carrier = { x: col, dir: op.dir ?? 1 };
      break;
    }
    case "miss": m.carrier = { x: column(m, op.bed, n), dir: op.dir ?? 1 }; break;
    case "xfer": {
      if (op.toNeedle === undefined) break;
      const from = bedOf(m, op.bed), to = bedOf(m, op.toBed);
      to.set(op.toNeedle, (to.get(op.toNeedle) ?? 0) + (from.get(n) ?? 0));
      m.maxLoops = Math.max(m.maxLoops, to.get(op.toNeedle) ?? 0);
      from.delete(n);
      m.transfers++;
      break;
    }
    case "drop": bedOf(m, op.bed).delete(n); break;
    case "rack": m.rack = op.rack ?? 0; break;
    case "in": case "inhook": op.carriers?.forEach(c => m.carriers.add(c)); break;
    case "out": case "outhook": op.carriers?.forEach(c => m.carriers.delete(c)); if (!m.carriers.size) m.carrier = null; break;
  }
}

const SPEEDS = [30, 120, 480, 1920];

export default function NeedleBed({ ops, title }: { ops: KnitoutOp[]; title: string }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const [at, setAt] = useState(0);
  const [playing, setPlaying] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [width, setWidth] = useState(0);
  const [visible, setVisible] = useState(false);
  const started = useRef(false);
  const atNow = useRef(0);
  atNow.current = at;
  const machine = useRef<{ m: Machine; at: number; ops: KnitoutOp[] }>({ m: fresh(), at: 0, ops });

  const range = useMemo(() => {
    let lo = Infinity, hi = -Infinity;
    for (const op of ops) if (op.needle !== undefined) { lo = Math.min(lo, op.needle); hi = Math.max(hi, op.needle); }
    return Number.isFinite(lo) ? { lo: lo - 3, hi: hi + 3 } : { lo: 0, hi: 20 };
  }, [ops]);
  const marks = useMemo(() => {
    const first = (pred: (o: KnitoutOp) => boolean) => ops.findIndex(pred);
    return [
      ["Start", 0],
      ["First transfer", first(o => o.op === "xfer")],
      ["First increase", first(o => o.op === "split")],
      ["First pause", first(o => o.op === "pause")],
    ].filter(([, i]) => (i as number) >= 0) as [string, number][];
  }, [ops]);

  useEffect(() => { setAt(0); setPlaying(false); started.current = false; }, [ops]);
  useEffect(() => { if (playing && at >= ops.length) setPlaying(false); }, [playing, at, ops.length]);

  // Off screen it does not advance: "on screen" is any part of the player (drawing, controls or program), so a
  // reader pressing Run with the drawing just scrolled away still sees the program move.
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const io = new IntersectionObserver(([e]) => setVisible(e.isIntersecting));
    io.observe(el);
    return () => io.disconnect();
  }, []);

  // The machine starts by itself the first time most of the drawing is in view, so the chapter never opens on
  // empty beds; with reduced motion it opens, still, on the first transfer instead.
  useEffect(() => {
    const el = canvas.current?.parentElement;
    if (!el) return;
    const io = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting || e.intersectionRatio < 0.5 || started.current) return;
      started.current = true;
      if (atNow.current !== 0) return; // the reader has already moved it
      if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
        const first = marks.find(([label]) => label === "First transfer");
        if (first) setAt(first[1] + 1);
      } else setPlaying(true);
    }, { threshold: 0.5 });
    io.observe(el);
    return () => io.disconnect();
  }, [marks]);

  // Redraw when the stage changes width (a rotated phone, a resized window).
  useEffect(() => {
    const parent = canvas.current?.parentElement;
    if (!parent) return;
    const ro = new ResizeObserver(() => setWidth(innerWidth(parent, 700)));
    ro.observe(parent);
    return () => ro.disconnect();
  }, []);

  // Advance in real time while playing and on screen.
  useEffect(() => {
    if (!playing || !visible) return;
    let raf = 0, last = performance.now(), carry = 0;
    const tick = (now: number) => {
      carry += ((now - last) / 1000) * SPEEDS[speed];
      last = now;
      const whole = Math.floor(carry);
      carry -= whole;
      if (whole > 0) setAt(a => Math.min(ops.length, a + whole));
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [playing, visible, speed, ops.length]);

  // Bring the machine to `at` operations of this program (idempotent: a repeated render with the same `at`
  // steps nothing; a new program or a step back starts again from an empty machine).
  {
    let state = machine.current;
    if (state.ops !== ops || at < state.at) state = { m: fresh(), at: 0, ops };
    const to = Math.min(at, ops.length);
    for (let i = state.at; i < to; i++) step(state.m, ops[i]);
    state.at = to;
    machine.current = state;
  }

  // Draw the machine after `at` operations.
  useEffect(() => {
    const el = canvas.current;
    if (!el) return;
    const m = machine.current.m;
    const current = at > 0 ? ops[at - 1] : undefined;

    const w = width || innerWidth(el.parentElement, 700);
    const h = Math.round(Math.min(380, Math.max(240, w * 0.42)));
    const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
    if (el.width !== Math.round(w * dpr) || el.height !== Math.round(h * dpr)) {
      el.width = Math.round(w * dpr); el.height = Math.round(h * dpr); el.style.width = `${w}px`; el.style.height = `${h}px`;
    }
    const ctx = el.getContext("2d")!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const count = range.hi - range.lo + 1;
    const s = w / count;
    const xOf = (col: number) => (col - range.lo + 0.5) * s;
    // The fabric hangs below the front bed's label, so on a narrow screen (where needles reach the left
    // edge) the label never sits under the stitches.
    const backY = 46, frontY = 96, fabricTop = 132;

    // Beds.
    ctx.fillStyle = "#e9e2d3";
    ctx.fillRect(0, backY - 16, w, 22);
    ctx.fillRect(0, frontY - 6, w, 22);
    ctx.font = "500 10px 'IBM Plex Mono', monospace";
    ctx.fillStyle = "#6b6457";
    ctx.fillText(`BACK BED · rack ${m.rack}`, 6, backY - 20);
    ctx.fillText("FRONT BED", 6, frontY + 27);

    const needle = (x: number, y: number, up: boolean, loops: number, lit: boolean) => {
      ctx.strokeStyle = lit ? "#a24628" : "#8d8577";
      ctx.lineWidth = Math.max(1, s * 0.18);
      ctx.beginPath();
      ctx.moveTo(x, y + (up ? 6 : -6));
      ctx.lineTo(x, y + (up ? -12 : 12));
      ctx.stroke();
      for (let k = 0; k < Math.min(loops, 4); k++) {
        ctx.strokeStyle = k > 0 ? "#b5822a" : "#2f5d62";
        ctx.lineWidth = Math.max(1, s * 0.22);
        ctx.beginPath();
        ctx.ellipse(x, y + (up ? -4 - k * 4 : 4 + k * 4), s * 0.32, Math.max(2, s * 0.18), 0, 0, Math.PI * 2);
        ctx.stroke();
      }
    };
    const litFront = current && !current.bed?.startsWith("b") ? current.needle : undefined;
    const litBack = current && current.bed?.startsWith("b") ? current.needle : undefined;
    for (let n = range.lo; n <= range.hi; n++) {
      needle(xOf(n + m.rack), backY, true, m.back.get(n) ?? 0, litBack === n || (!!current?.toBed?.startsWith("b") && current.toNeedle === n));
      needle(xOf(n), frontY, false, m.front.get(n) ?? 0, litFront === n || (!!current?.toBed?.startsWith("f") && current.toNeedle === n));
    }

    // A transfer or split: the loop's path between the beds.
    if (current && (current.op === "xfer" || current.op === "split") && current.toNeedle !== undefined) {
      const x0 = xOf(column(m, current.bed, current.needle ?? 0));
      const x1 = xOf(column(m, current.toBed, current.toNeedle));
      const y0 = current.bed?.startsWith("b") ? backY : frontY;
      const y1 = current.toBed?.startsWith("b") ? backY : frontY;
      ctx.strokeStyle = "#a24628";
      ctx.lineWidth = 2;
      ctx.setLineDash([4, 3]);
      ctx.beginPath();
      ctx.moveTo(x0, y0);
      ctx.quadraticCurveTo((x0 + x1) / 2 + 18, (y0 + y1) / 2, x1, y1);
      ctx.stroke();
      ctx.setLineDash([]);
    }

    // The yarn carrier, with the direction the carriage is travelling.
    if (m.carrier) {
      const x = xOf(m.carrier.x);
      ctx.fillStyle = "#a24628";
      ctx.beginPath();
      ctx.moveTo(x, frontY - 16);
      ctx.lineTo(x - 7, frontY - 28);
      ctx.lineTo(x + 7, frontY - 28);
      ctx.closePath();
      ctx.fill();
      ctx.font = "600 11px 'DM Sans', sans-serif";
      ctx.fillText(m.carrier.dir > 0 ? "→" : "←", x + (m.carrier.dir > 0 ? 9 : -20), frontY - 18);
    }

    // The fabric hanging below the beds, newest course at the top.
    const rowH = Math.max(3, Math.min(9, s * 0.8));
    const rowsShown = Math.floor((h - fabricTop - 6) / rowH);
    for (const [col, rows] of m.fabric) {
      const x = xOf(col);
      for (let r = 0; r < Math.min(rowsShown, rows.length); r++) {
        const kind = rows[rows.length - 1 - r];
        const y = fabricTop + r * rowH;
        ctx.strokeStyle = kind === 2 ? "#b5822a" : "#2f5d62";
        ctx.globalAlpha = Math.max(0.25, 1 - r / rowsShown);
        ctx.lineWidth = Math.max(0.8, s * 0.2);
        ctx.beginPath();
        if (kind === 1) ctx.ellipse(x, y + rowH / 2, s * 0.32, rowH * 0.25, 0, Math.PI, Math.PI * 2);
        else {
          ctx.moveTo(x - s * 0.36, y);
          ctx.lineTo(x, y + rowH * 0.9);
          ctx.lineTo(x + s * 0.36, y);
        }
        ctx.stroke();
      }
    }
    ctx.globalAlpha = 1;
  }, [at, ops, range, width]);

  // A steady nine-line window of the program: six lines already run, the current one, two to come.
  const current = at > 0 ? ops[at - 1] : undefined;
  const from = Math.max(0, Math.min(at - 7, ops.length - 9));
  const lines = ops.slice(from, from + 9);
  const m = machine.current.m;

  return <div className="kn-bed" ref={root}>
    <div className="kn-bed-stage">
      <canvas ref={canvas} role="img" aria-label={`${title}: knitting machine replay, operation ${at} of ${ops.length}`} />
    </div>
    <div className="kn-bed-controls">
      <button type="button" className="kn-play" onClick={() => { if (at >= ops.length) setAt(0); setPlaying(p => !p); }}>
        {playing ? "Pause" : at >= ops.length ? "Replay" : at === 0 ? "Run the program" : "Continue"}
      </button>
      <label className="kn-scrub">
        <span>Operation <b>{at.toLocaleString("en-GB")}</b> of {ops.length.toLocaleString("en-GB")}</span>
        <input type="range" min={0} max={ops.length} value={at} aria-label="Operation"
          aria-valuetext={`${at.toLocaleString("en-GB")} of ${ops.length.toLocaleString("en-GB")}`}
          onChange={e => { setPlaying(false); setAt(Number(e.target.value)); }} />
      </label>
      <div className="kn-seg" role="group" aria-label="Replay speed">
        {SPEEDS.map((v, i) => <button key={v} type="button" aria-pressed={speed === i} onClick={() => setSpeed(i)}>{v}/s</button>)}
      </div>
    </div>
    <div className="kn-bed-marks" role="group" aria-label="Jump to">
      {marks.map(([label, i]) => <button key={label} type="button" onClick={() => { setPlaying(false); setAt(i === 0 ? 0 : i + 1); }}>{label}</button>)}
    </div>
    <div className="kn-bed-read">
      <ol className="kn-code" aria-label="Program lines around the current operation">
        {lines.map(op => <li key={op.line} data-now={op === current || undefined}><span>{op.line + 1}</span>{op.text}</li>)}
      </ol>
      <dl className="kn-bed-stats">
        <div><dt>Stitches knitted</dt><dd>{m.formed.toLocaleString("en-GB")}</dd></div>
        <div><dt>Loops transferred</dt><dd>{m.transfers.toLocaleString("en-GB")}</dd></div>
        <div><dt>Most loops on one hook</dt><dd>{m.maxLoops}</dd></div>
        <div><dt>Racking now</dt><dd>{m.rack}</dd></div>
      </dl>
    </div>
  </div>;
}
