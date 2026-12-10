"use client";

import dynamic from "next/dynamic";
import { useState } from "react";
import type { DrapeLook, DrapeView } from "../atelier3d/SolverDrape";
import { WEARERS, type Outfit, type Wearer } from "./outfits";

// Until three.js and the stage arrive, a block of the stage's own height and ground keeps the page from jumping.
const SolverDrape = dynamic(() => import("../atelier3d/SolverDrape"), { ssr: false, loading: () => <div className="ow-drape-wait" aria-hidden="true" /> });

// One costume's admitted drapes in the shared 3D stage (flat pattern → sewn garment, turn, zoom, pan), one garment and
// one size at a time: garments draped separately are never shown together. Packaged by
// scripts/stage-outfit-patterns.mjs from the native drape (prepare-hussar-drape.py's package()).

export type DrapeRecording = { sourcePc2Sha256: string; layoutIntegrity: string; geometryIntegrity: string };
export type OutfitDrapeEntry = { garment: string; name: string; wearer: Wearer; source: string; recording: DrapeRecording;
  stature: number; jacket: boolean; closed: boolean };

// Display colours after the costumes' usual cloths: a look, not a measured fabric (the drape's cloth is the
// pattern's default, recorded in each package's summary).
const wool = (colour: string, sheen: string): DrapeLook["fabric"] =>
  ({ colour, lining: "#c9bfa8", sheen, weave: "plain", yarnPitchMm: 0.9, thickness: 0.002, nap: 0.7, wrinkleMm: 14 });
const LOOKS: Record<string, Record<string, DrapeLook>> = {
  zouave: { zouave_bolero: { fabric: wool("#1b2440", "#4d5d86"), cord: "#c9a24a" }, zouave_trousers: { fabric: wool("#8c1f1c", "#b8544b") } },
  "hussar-dolman": { dolman: { fabric: wool("#1d4c52", "#4f8288"), cord: "#d8dcd8", button: "#c9cdc9" }, breeches: { fabric: wool("#e6e0d2", "#fffaf0") } },
  landsknecht: { doublet: { fabric: wool("#7b1f1f", "#a85a4f") } },
  viking: { tunic: { fabric: { ...wool("#6b5a45", "#93806a"), weave: "twill" } } },
};

/** `jacket`: framed on a jacket mount at the chest; otherwise the whole form (trousers, a long tunic). */
function views(stature: number, jacket: boolean): Record<string, DrapeView> {
  // Heights above the floor in metres, as fractions of the chart stature: the jacket's chest, the whole figure.
  const target = jacket ? 0.68 * stature : 0.5 * stature, span = jacket ? 0.27 * stature : 0.54 * stature;
  return { Front: { target, span, yaw: -0.35, fitWidth: true }, Back: { target, span, yaw: Math.PI - 0.35, fitWidth: true } };
}
const PIECES: Record<string, string> = { back: "Back", front: "Front", sleeve: "Sleeve", tr_front: "Front leg", tr_back: "Back leg",
  waistband: "Waistband", cuff: "Cuff" };
const pieceName = (panel: string) => PIECES[panel.replace(/\.[RLC]$/, "")] ?? panel.replace(/_/g, " ");

export default function OutfitDrape({ outfit, drapes }: { outfit: Outfit; drapes: OutfitDrapeEntry[] }) {
  const sizes = WEARERS.filter(w => drapes.some(d => d.wearer === w.id));
  const [wearer, setWearer] = useState<Wearer>(sizes.at(-1)!.id);
  const garments = drapes.filter(d => d.wearer === wearer);
  const [garment, setGarment] = useState(garments[0].garment);
  const [framing, setFraming] = useState({ preset: "Front" });
  const shown = garments.find(d => d.garment === garment) ?? garments[0];
  const size = WEARERS.find(w => w.id === wearer)!;
  // A jacket that ends near the waist is shown on a jacket mount; a long tunic or trousers on the whole form.
  const mount = shown.jacket ? 0.5 * shown.stature : undefined;
  return <div className="ow-drape">
    <SolverDrape key={shown.source} source={shown.source} recording={shown.recording} looks={{ [shown.garment]: LOOKS[outfit.id]?.[shown.garment] ?? { fabric: wool("#3d4a52", "#6f7f88") } }} look={shown.garment}
      views={views(shown.stature, mount !== undefined)} view={framing} mountAt={mount} headless pieceName={pieceName}
      label={`The ${shown.name.toLowerCase()} for ${size.label.toLowerCase()} from flat pattern to sewn garment, draped by the cloth solver on a child's form from the size chart. Drag or use the arrow keys to turn it, right-drag or Shift with the arrow keys to move it, scroll, pinch or use plus and minus to zoom.`}>
      <p className="ow-drape-tag">{shown.name} · {size.label}{shown.closed ? " · front closed" : ""}</p>
    </SolverDrape>
    <div className="ow-drape-controls">
      {sizes.length > 1 && <div role="group" aria-label="Size">{sizes.map(w =>
        <button key={w.id} type="button" aria-pressed={w.id === wearer} onClick={() => setWearer(w.id)}>{w.label}</button>)}</div>}
      {garments.length > 1 && <div role="group" aria-label="Garment">{garments.map(d =>
        <button key={d.garment} type="button" aria-pressed={d.garment === shown.garment} onClick={() => setGarment(d.garment)}>{d.name}</button>)}</div>}
      <div role="group" aria-label="View">{["Front", "Back"].map(v =>
        <button key={v} type="button" aria-pressed={framing.preset === v} onClick={() => setFraming({ preset: v })}>{v}</button>)}</div>
    </div>
  </div>;
}
