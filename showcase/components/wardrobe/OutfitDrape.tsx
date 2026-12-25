"use client";

import dynamic from "next/dynamic";
import { useState } from "react";
import type { DrapeLook, DrapeView, SolverDrapeProps } from "../atelier3d/SolverDrape";
import { WEARERS, type Outfit, type Wearer } from "./outfits";
import prussianLaps from "./prussian-laps.json";

// Until three.js and the stage arrive, a block of the stage's own height and ground keeps the page from jumping.
const SolverDrape = dynamic(() => import("../atelier3d/SolverDrape"), { ssr: false, loading: () => <div className="ow-drape-wait" aria-hidden="true" /> });

// One costume's admitted drapes in the shared 3D stage (flat pattern → sewn garment, turn, zoom, pan), one size at a
// time: the whole outfit where its garments were draped together in one contact system (every piece in its own cloth),
// and each garment draped on its own. Garments draped separately are never shown together. Packaged by
// scripts/stage-outfit-patterns.mjs from the native drapes (prepare-hussar-drape.py's package()).

export type DrapeRecording = { sourcePc2Sha256: string; layoutIntegrity: string; geometryIntegrity: string; rise?: string; balance?: string };
export type OutfitDrapeEntry = { garment: string; name: string; wearer: Wearer; source: string; recording: DrapeRecording;
  stature: number; jacket: boolean; closed: boolean;
  /** For the whole outfit: each piece's cloth, and the garment whose look (weave, sheen, buttons) the cloth takes: the
   *  outermost (the request lists them from the innermost out), the one most of the figure shows. */
  cloths?: SolverDrapeProps["cloths"]; look?: string;
  /** For the whole outfit: its modelled pieces (hats, belts, boots, ornaments, fur) and, under a hat, a plain head. */
  accessories?: string; head?: "smooth"; crown?: number };
/** The garments of an outfit draped together, per size (outfit-ensembles.json). */
/** `closed`: a garment of the run is fastened shut by its own closures (buttons or hooks welded in the drape). */
/** `accessories`: the modelled pieces worn with it (scripts/outfit-accessories.py); `head` "smooth" when one is a hat;
 *  `crown`: the top of the tallest of them above the floor, as a fraction of the stature. */
export type OutfitEnsemble = { source: string; recording: DrapeRecording; garments: string[]; closed?: boolean;
  accessories?: string; head?: "smooth"; crown?: number;
  cloths: NonNullable<SolverDrapeProps["cloths"]> };
const WHOLE = "outfit";
const LAP = "lapped";

// Display colours after the costumes' usual cloths: a look, not a measured fabric (the drape's cloth is the
// pattern's default, recorded in each package's summary).
const wool = (colour: string, sheen: string): DrapeLook["fabric"] =>
  ({ colour, lining: "#c9bfa8", sheen, weave: "twill", yarnPitchMm: 0.85, thickness: 0.002,
    nap: .32, specular: .065, roughness: .98, normalDepth: .46, wrinkleMm: 16, wrinkleScale: .54 });
// Keyed by garment, or `garment@wearer` where the sizes differ (the Russian general: green at age 5, crimson at age 2).
const LOOKS: Record<string, Record<string, DrapeLook>> = {
  zouave: { zouave_bolero: { fabric: wool("#1b2440", "#4d5d86"), cord: "#c8322e" },
    "zouave_bolero@toddler-2y": { fabric: wool("#2346a0", "#5a76c4"), cord: "#c8322e" }, zouave_trousers: { fabric: wool("#8c1f1c", "#b8544b") } },
  "zouave-turban": { jacket: { fabric: wool("#1f2f5c", "#4f5f8c"), cord: "#c8322e", button: "#c9a24a" }, trousers: { fabric: wool("#8c1f1c", "#b8544b") } },
  "hussar-dolman": { "dolman@toddler-2y": { fabric: wool("#1d5c63", "#4f8a90"), cord: "#d8dcd8", button: "#c9cdc9" },
    "pelisse@toddler-2y": { fabric: wool("#1d5c63", "#4f8a90"), cord: "#d8dcd8", button: "#c9cdc9" },
    "dolman@child-5y": { fabric: wool("#1b1b1f", "#4a4a52"), cord: "#d9b45a", button: "#d9b45a" },
    "pelisse@child-5y": { fabric: wool("#1b1b1f", "#4a4a52"), cord: "#d9b45a", button: "#d9b45a" },
    breeches: { fabric: wool("#e6e0d2", "#fffaf0") } },
  "hussar-pelisse": { "pelisse@child-5y": { fabric: wool("#1d2747", "#4f5f86"), cord: "#d9b45a", button: "#d9b45a" },
    "pelisse@toddler-2y": { fabric: wool("#b0262a", "#d0605a"), cord: "#d9b45a", button: "#d9b45a" } },
  "prussian-tunic": { tunic: { fabric: wool("#2f4636", "#5a7262"), cord: "#b8282a", button: "#c9a24a" } },
  // the generals' cord is their piping (red; dark green on the crimson tunic), the gold is in the buttons
  "generals-tunic": { tunic: { fabric: wool("#1f2a44", "#4a5878"), cord: "#c02a2a", button: "#c9a24a" } },
  "dress-tunic": { "tunic@child-5y": { fabric: wool("#2f5a3a", "#5c866a"), cord: "#c02a2a", button: "#c9a24a" },
    "tunic@toddler-2y": { fabric: wool("#7a1f2b", "#a8505a"), cord: "#2f4636", button: "#c9a24a" } },
  landsknecht: { doublet: { fabric: wool("#7b1f1f", "#a85a4f"), cord: "#d9b45a", button: "#96938c" } },
  "renaissance-dress": { dress: { fabric: wool("#2f6b4a", "#5f9a78"), cord: "#e58fb0" } },
  viking: { "tunic@child-5y": { fabric: { ...wool("#7a6550", "#9a8570"), weave: "twill" } },
    "tunic@toddler-2y": { fabric: { ...wool("#5f3a22", "#99704a"), finish: "leather", roughness: .78,
      specular: .27, nap: .08, normalDepth: .32, wrinkleScale: .2, stain: .34 } },
    undertunic: { fabric: { ...wool("#33271e", "#5a483a"), weave: "twill" } } },
};
const lookOf = (outfit: string, garment: string, wearer: Wearer): DrapeLook =>
  LOOKS[outfit]?.[`${garment}@${wearer}`] ?? LOOKS[outfit]?.[garment] ?? { fabric: wool("#3d4a52", "#6f7f88") };

// The solver records the cloth names per cut piece. These display swatches
// change reflection and surface grain only, never the simulated material.
const finishes: Record<string, DrapeLook["fabric"]> = {
  // The sundress's plain cotton display weave, undyed and without the print.
  "white cotton": { colour: "#f3efe6", lining: "#eee9dd", sheen: "#fffaf0", weave: "plain",
    yarnPitchMm: .7, thickness: .0012, nap: .3, wrinkleMm: 14 },
  "tan leather": LOOKS.viking["tunic@toddler-2y"].fabric,
  suede: { ...wool("#564431", "#907a5c"), nap: .5, normalDepth: .22, wrinkleScale: .24, stain: .6 },
  "yellow satin": { ...wool("#d9a62a", "#fbdb81"), finish: "silk", nap: .58, roughness: .45,
    specular: .4, normalDepth: .17, wrinkleScale: .37 },
  "white linen": { ...wool("#ece6d6", "#fffaf0"), weave: "plain", nap: .14, normalDepth: .57 },
};

// Diameters of the closed button circles on the chart cuts, in millimetres.
// The short open marks amongst the hussar frogging are attachment stations.
function buttonSize(id: string, wearer: Wearer, garment: string) {
  switch (id) {
    case "generals-tunic": case "dress-tunic": return wearer === "child-5y" ? 16 : 13;
    case "prussian-tunic": return 15;
    case "landsknecht": return 14;
    case "zouave-turban": return 12.6;
    // The hussars' ball buttons go with the spacing of the frogging.
    case "hussar-dolman": return garment === "pelisse" ? (wearer === "child-5y" ? 8.5 : 6.5) : wearer === "child-5y" ? 10 : 7.5;
    case "hussar-pelisse": return wearer === "child-5y" ? 9 : 6.5;
  }
}

/** `jacket`: framed on a jacket mount at the chest; otherwise the whole form (trousers, a long tunic). */
function views(stature: number, jacket: boolean, crown = 1, leftHip = false): Record<string, DrapeView> {
  // Heights above the floor in metres, as fractions of the chart stature: the jacket's chest, the whole figure (up to
  // the top of a hat when one is worn).
  const top = Math.max(1, crown);
  const target = jacket ? 0.68 * stature : 0.5 * top * stature, span = jacket ? 0.27 * stature : 0.54 * top * stature;
  const angle = leftHip ? 0.32 : -0.21;
  return {
    Front: { target, span, yaw: angle, fitWidth: true },
    Detail: { target: 0.676 * stature, span: 0.197 * stature, yaw: leftHip ? -0.38 : 0.38 },
    Side: { target, span, yaw: Math.PI / 2, fitWidth: true },
    Back: { target, span, yaw: Math.PI - 0.24, fitWidth: true },
  };
}
const PIECES: Record<string, string> = { back: "Back", front: "Front", sleeve: "Sleeve", tr_front: "Front leg", tr_back: "Back leg",
  waistband: "Waistband", cuff: "Cuff", collar: "Collar", front_side: "Side front", sleeve_lower: "Forearm",
  stomacher: "Front panel", chemise: "Chemise insert" };
// Any other piece: its id in words, without the instance side (".R", ".L"); in a whole outfit ("GARMENT::PIECE") the
// garment's directory name follows in brackets.
const pieceName = (panel: string) => {
  const [garment, piece] = panel.includes("::") ? panel.split("::") : ["", panel];
  const base = piece.replace(/\.[RLC]$/, "");
  const words = base.replace(/_/g, " ");
  const name = PIECES[base] ?? words.charAt(0).toUpperCase() + words.slice(1);
  return garment ? `${name} (${garment.replace(/_/g, " ")})` : name;
};

export default function OutfitDrape({ outfit, drapes: single, ensembles = {} }:
  { outfit: Outfit; drapes: OutfitDrapeEntry[]; ensembles?: Partial<Record<Wearer, OutfitEnsemble>> }) {
  // The whole outfit first in each size that has one, then each garment on its own.
  const drapes: OutfitDrapeEntry[] = WEARERS.flatMap(w => {
    const e = ensembles[w.id];
    const whole = e ? [{ garment: WHOLE, name: "Whole outfit", wearer: w.id, source: e.source, recording: e.recording,
      stature: w.statureM, jacket: false, closed: e.closed === true, cloths: e.cloths, look: e.garments.at(-1),
      accessories: e.accessories, head: e.head, crown: e.crown }] : [];
    if (e && outfit.id === "prussian-tunic") {
      whole.push({ ...whole[0], ...prussianLaps[w.id], name: "Lapped cut", garment: LAP, closed: true,
        // Its recording calls the breeches' navy black wool plain dark blue.
        cloths: { ...e.cloths, colours: { ...e.cloths.colours, "dark blue wool": e.cloths.colours["navy black wool"] } } });
    }
    return [...whole, ...single.filter(d => d.wearer === w.id)];
  });
  const sizes = WEARERS.filter(w => drapes.some(d => d.wearer === w.id));
  // open on the oldest size draped as a whole outfit, else the oldest size draped at all
  const [wearer, setWearer] = useState<Wearer>((sizes.filter(w => ensembles[w.id]).at(-1) ?? sizes.at(-1)!).id);
  const garments = drapes.filter(d => d.wearer === wearer);
  const [garment, setGarment] = useState(garments[0].garment);
  const [framing, setFraming] = useState({ preset: "Front" });
  const [portrait, setPortrait] = useState(true);
  const shown = garments.find(d => d.garment === garment) ?? garments[0];
  const look = lookOf(outfit.id, shown.look ?? shown.garment, shown.wearer);
  const cloths = shown.cloths && { ...shown.cloths, finishes,
    continuousBand: outfit.id === "renaissance-dress" ? "stomacher" : undefined,
    colours: { ...shown.cloths.colours, "tan leather": finishes["tan leather"].colour } };
  const base = shown.garment === "shirt" && shown.cloths?.colours["white cotton"]
    ? { ...look, fabric: finishes["white cotton"] }
    : outfit.id === "viking" && shown.garment === WHOLE ? LOOKS.viking.undertunic : look;
  const size = WEARERS.find(w => w.id === wearer)!;
  // A jacket that ends near the waist is shown on a jacket mount; a long tunic or trousers on the whole form.
  // A pack of buttonholes or applied braid belongs on the garment mount.
  // Only the principal look carries the rest of the outfit on a full form.
  const lapped = shown.garment === LAP;
  const dressed = !!shown.accessories && (shown.garment === WHOLE || lapped ||
    (!ensembles[wearer] && shown.garment === outfit.garments[0].id));
  const mount = shown.jacket && !dressed ? 0.5 * shown.stature : undefined;
  const presets = views(shown.stature, mount !== undefined, shown.crown, outfit.id.startsWith("hussar-"));
  if (dressed && portrait) {
    const seated = outfit.id === "generals-tunic";
    presets.Front.yaw = seated ? .3 : 0;
    if (seated) presets.Front.elevation = .18;
    presets.Back.yaw = Math.PI;
    // The reference portraits run from full length to waist-up. Keep Front
    // full length and offer the closer composition independently of the pose.
    const lower = {
      "dress-tunic": .32, "generals-tunic": .34, "hussar-pelisse": .27,
      "hussar-dolman": .14, "prussian-tunic": .16, zouave: .13, viking: .12,
    }[outfit.id] ?? .055;
    const upper = (shown.crown ?? 1) + .055;
    presets["Photo crop"] = { target: (lower + upper) * .5 * shown.stature, span: (upper - lower) * .5 * shown.stature,
      reach: .25 * shown.stature, yaw: seated ? .23 : outfit.id === "dress-tunic" ? -.13 : .08, elevation: seated ? .22 : .14 };
  }
  if (shown.crown && dressed) {
    const elevation = outfit.id === "landsknecht" ? .50 : outfit.id === "renaissance-dress" ? .24 : .12;
    presets.Headwear = { ...presets.Front, yaw: -.27, headwear: true, elevation };
  }
  if (dressed) {
    presets.Footwear = { ...presets.Front, yaw: -.43, footwear: true, elevation: .34 };
  }
  if (shown.garment === "shirt") {
    presets.Cuff = { ...presets.Detail, cuffPanel: "wrist_band.R", span: .088*shown.stature, yaw: .85, elevation: -.21 };
  }
  // Drop unavailable close-ups when changing garment or starting playback.
  // SolverDrape takes a fresh view object as a request to reset the orbit.
  const view = presets[framing.preset] ? framing : { preset: "Front" };
  if (view !== framing) setFraming(view);
  if (outfit.id === "viking" && shown.garment === WHOLE) {
    // Keep the pelt and its downward-facing muzzle in the portrait aperture.
    presets.Detail = { target: .666*shown.stature, span: .215*shown.stature, yaw: -.26 };
  }
  if (outfit.garments.find(g => g.id === shown.garment)?.lower) presets.Detail.target = 0.37 * shown.stature;
  return <div className="ow-drape">
    <SolverDrape key={shown.source} source={shown.source} recording={shown.recording}
      looks={{ [shown.garment]: base }}
      look={shown.garment} cloths={cloths}
      views={presets} view={view} mountAt={mount} wardrobe headless opensFinished
      portrait={dressed && portrait ? (lapped ? "prussian-lap" : outfit.id) : undefined}
      onRecorded={dressed ? () => setPortrait(false) : undefined}
      buttonDiameterMm={buttonSize(outfit.id, shown.wearer, shown.garment)}
      pairedToggles={outfit.id === "hussar-pelisse"}
      pipedFront={lapped || outfit.id === "generals-tunic" || outfit.id === "dress-tunic" ? "L" : undefined}
      buttonFront={outfit.id === "zouave-turban" ? "R" :
        ["generals-tunic", "dress-tunic", "prussian-tunic", "landsknecht"].includes(outfit.id) ? "L" : undefined}
      head={dressed ? "smooth" : shown.head}
      accessories={shown.accessories} pieceName={pieceName}
      label={`The ${shown.name.toLowerCase()} for ${size.label.toLowerCase()} from flat pattern to sewn ${shown.garment === WHOLE ? "costume" : "garment"}, draped by the cloth solver on a child's form from the size chart. Drag or use the arrow keys to turn it, right-drag or Shift with the arrow keys to move it, pinch, hold Control or Command while scrolling, or use plus and minus to zoom.`}>
      <p className="ow-drape-tag">{shown.name} · {size.label}
        {dressed && portrait && " · posed for display"}
        {shown.closed && (outfit.id === "renaissance-dress" ? " · back fastened" : " · front closed")}
        {!ensembles[wearer] && garments.length > 1 ? " · garments draped separately" : ""}
        {dressed && outfit.id === "zouave-turban"
          ? " · jacket and trousers draped together · shirt front, cuffs and accessories added at rest"
          : dressed ? " · accessories and trims modelled" : shown.accessories ? " · trim modelled" : ""}</p>
    </SolverDrape>
    <div className="ow-drape-controls">
      {dressed && <div role="group" aria-label="Stance">
        <button type="button" aria-pressed={portrait} onClick={() => setPortrait(true)}>Portrait</button>
        <button type="button" aria-pressed={!portrait} onClick={() => setPortrait(false)}>Recorded pose</button>
      </div>}
      {sizes.length > 1 && <div role="group" aria-label="Size">{sizes.map(w =>
        <button key={w.id} type="button" aria-pressed={w.id === wearer} onClick={() => {
          if (w.id !== wearer) {
            setWearer(w.id);
            setGarment(drapes.find(d => d.wearer === w.id)!.garment);
          }
        }}>{w.label}</button>)}</div>}
      {garments.length > 1 && <div role="group" aria-label="Garment">{garments.map(d =>
        <button key={d.garment} type="button" aria-pressed={d.garment === shown.garment} onClick={() => setGarment(d.garment)}>{d.name}</button>)}</div>}
      <div role="group" aria-label="View">{Object.keys(presets).map(v =>
        <button key={v} type="button" aria-pressed={view.preset === v} onClick={() => setFraming({ preset: v })}>{v}</button>)}</div>
    </div>
    {dressed && <p className="ow-rise">Press Play to watch the flat pieces sew together and settle on the chart form; modelled accessories appear in the final frame.
      {" "}Portrait adjusts the stance and proportions of the form and clothing for display. Recorded pose and playback show the original simulation used in the drape report.
      {outfit.id === "prussian-tunic" && !lapped && " Choose Lapped cut to see a separate simulation with overlapping fronts."}</p>}
    {lapped && <p className="ow-rise">This study uses a separate cut with {wearer === "child-5y" ? "eight" : "seven"} fastenings through overlapping fronts.
      {" "}Choose Whole outfit for the cut on the printable sheets.
      {" "}{wearer === "child-5y" ? "The trouser cuffs sit 34–36 mm high and one seam distorts by 15%." : "Four seams distort by 8–10%."}
      {" "}<a href={shown.source + "-pattern.json"}>Study pattern (JSON)</a> · <a href={shown.source + "-summary.json"}>Drape report (JSON)</a></p>}
    {(shown.recording.rise || shown.recording.balance) && <p className="ow-rise" role="status">
      {shown.recording.rise && <>The garment rides up {shown.recording.rise} on the chart form. Check underarm room before cutting.{" "}</>}
      {shown.recording.balance && <>At the hem, the {shown.recording.balance} in this drape.{" "}</>}
      <a href={shown.source + "-summary.json"}>Drape report (JSON)</a>
    </p>}
  </div>;
}
