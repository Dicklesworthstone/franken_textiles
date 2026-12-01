"use client";

import { useEffect, useRef, useState } from "react";
import { MAX_TRACE_DIMENSION, traceSilhouette } from "./silhouette.mjs";
import type { Pt } from "./shapes";

export type SilhouetteReport = ReturnType<typeof traceSilhouette>["report"];
const MAX_FILE_BYTES = 8 * 1024 * 1024;

/** Accept raster signatures, not a filename or a caller-supplied MIME type. SVG never reaches an image decoder. */
function rasterMime(bytes: Uint8Array): string {
  if ([137, 80, 78, 71, 13, 10, 26, 10].every((v, i) => bytes[i] === v)) return "image/png";
  if (bytes[0] === 255 && bytes[1] === 216 && bytes[2] === 255) return "image/jpeg";
  if (String.fromCharCode(...bytes.slice(0, 4)) === "RIFF" && String.fromCharCode(...bytes.slice(8, 12)) === "WEBP") return "image/webp";
  throw new Error("Choose a PNG, JPEG or WebP raster image. SVG and other formats are not accepted.");
}

/** Selects and traces a local raster; only the resulting physical outline reaches the parent. */
export default function LocalSilhouette({ onStart, onTrace }: {
  onStart: () => void;
  onTrace: (outline: Pt[], report: SilhouetteReport) => void;
}) {
  const [height, setHeight] = useState("300");
  const [foreground, setForeground] = useState<"dark" | "light">("dark");
  const [filename, setFilename] = useState("");
  const [report, setReport] = useState<SilhouetteReport | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const file = useRef<File | null>(null);
  const revision = useRef(0);
  const mounted = useRef(true);
  const urls = useRef(new Set<string>());
  const cancelDecode = useRef<(() => void) | null>(null);

  const stopDecode = () => {
    cancelDecode.current?.();
    cancelDecode.current = null;
    for (const url of urls.current) URL.revokeObjectURL(url);
    urls.current.clear();
  };
  useEffect(() => {
    mounted.current = true;
    return () => {
      mounted.current = false;
      revision.current++;
      cancelDecode.current?.();
      for (const url of urls.current) URL.revokeObjectURL(url);
      urls.current.clear();
    };
  }, []);

  const invalidate = () => {
    revision.current++;
    stopDecode();
    setReport(null);
    setError(null);
    setBusy(false);
    onStart();
  };

  const run = async (selected: File, chosenHeight: string, tone: "dark" | "light") => {
    invalidate();
    const token = revision.current;
    const current = () => mounted.current && revision.current === token;
    let url: string | null = null;
    setBusy(true);
    try {
      const heightMm = Number(chosenHeight);
      if (!Number.isFinite(heightMm) || heightMm <= 0 || heightMm > 2000) throw new Error("Choose a height greater than zero and no more than 2000 mm.");
      if (!selected.size || selected.size > MAX_FILE_BYTES) throw new Error("Choose an image between 1 byte and 8 MiB.");
      const bytes = new Uint8Array(await selected.slice(0, 32).arrayBuffer());
      if (!current()) return;
      const mime = rasterMime(bytes);
      url = URL.createObjectURL(selected.slice(0, selected.size, mime));
      urls.current.add(url);
      const image = new Image();
      image.decoding = "async";
      await new Promise<void>((resolve, reject) => {
        const finish = (failure?: Error) => {
          image.onload = null;
          image.onerror = null;
          if (cancelDecode.current === cancel) cancelDecode.current = null;
          if (failure) reject(failure); else resolve();
        };
        const cancel = () => {
          finish(new Error("Image tracing was replaced by another input."));
          image.removeAttribute("src");
        };
        cancelDecode.current = cancel;
        image.onload = () => finish();
        image.onerror = () => finish(new Error("The image could not be decoded. Try another PNG, JPEG or WebP file."));
        image.src = url!;
      });
      if (!current()) return;
      const width = image.naturalWidth, imageHeight = image.naturalHeight;
      if (!width || !imageHeight || width > 16384 || imageHeight > 16384 || width * imageHeight > 32_000_000) {
        throw new Error("The decoded image is too large. Resize it below 32 megapixels and 16384 pixels per side.");
      }
      const scale = Math.min(1, MAX_TRACE_DIMENSION / Math.max(width, imageHeight));
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(width * scale));
      canvas.height = Math.max(1, Math.round(imageHeight * scale));
      const context = canvas.getContext("2d", { willReadFrequently: true });
      if (!context) throw new Error("This browser could not create a local image canvas.");
      context.drawImage(image, 0, 0, canvas.width, canvas.height);
      const traced = traceSilhouette(context.getImageData(0, 0, canvas.width, canvas.height), heightMm, { foreground: tone });
      if (!current()) return;
      setReport(traced.report);
      onTrace(traced.outlineMm, traced.report);
    } catch (cause) {
      if (current()) setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      if (url) { URL.revokeObjectURL(url); urls.current.delete(url); }
      if (current()) setBusy(false);
    }
  };

  return <fieldset className="ks-measures ks-image">
    <legend>Knit a picture&rsquo;s silhouette</legend>
    <p>Choose one solid shape with a clear margin. The image stays in this tab and is never uploaded.
      Holes, clipped outlines and corners that touch themselves are refused.</p>
    <label>Local image
      <input type="file" accept="image/png,image/jpeg,image/webp,.png,.jpg,.jpeg,.webp" onChange={event => {
        const selected = event.target.files?.[0];
        if (!selected) return;
        file.current = selected;
        setFilename(selected.name);
        void run(selected, height, foreground);
      }} />
    </label>
    <label>Height of the finished outline (mm)
      <input type="number" min="1" max="2000" step="1" value={height} onChange={event => {
        setHeight(event.target.value);
        if (file.current) invalidate();
      }} onKeyDown={event => {
        if (event.key === "Enter" && file.current) { event.preventDefault(); void run(file.current, height, foreground); }
      }} />
    </label>
    <label>Foreground
      <select value={foreground} onChange={event => {
        const tone = event.target.value as "dark" | "light";
        setForeground(tone);
        if (file.current) void run(file.current, height, tone);
      }}>
        <option value="dark">Dark shape on a light background</option>
        <option value="light">Light shape on a dark background</option>
      </select>
    </label>
    <button type="button" disabled={!filename || busy} onClick={() => { if (file.current) void run(file.current, height, foreground); }}>
      {busy ? "Tracing locally…" : "Trace silhouette"}
    </button>
    {error && <p role="alert">{error}</p>}
    {report && <p role="status">
      {report.vertices} outline points; {(report.overlap * 100).toFixed(1)}% pixel overlap with the largest shape,
      analysed at {report.sourceWidthPx} × {report.sourceHeightPx} pixels.
      {" "}{report.ignoredPixels ? `${report.ignoredPixels.toLocaleString("en-GB")} foreground pixels outside that shape were left out.` : "No other foreground was left out."}
      {" "}The outline is {report.heightMm.toLocaleString("en-GB")} mm high and {report.widthMm.toLocaleString("en-GB", { maximumFractionDigits: 1 })} mm wide.
      Knitting has its own gauge and fidelity check.
    </p>}
  </fieldset>;
}
