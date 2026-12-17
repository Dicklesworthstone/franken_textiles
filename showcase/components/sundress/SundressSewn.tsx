"use client";

import dynamic from "next/dynamic";
import { useState } from "react";
import type { DrapeLook, DrapeView } from "../atelier3d/SolverDrape";
import { fabrics } from "../atelier3d/weave";
import gathered from "../../public/exhibits/sundress/dress-summary.json";
import gatheredSection from "../../public/exhibits/sundress/dress-section.json";
import gatheredPattern from "../../public/exhibits/sundress/dress-pattern.json";
import eased from "../../public/exhibits/sundress/light-summary.json";
import easedSection from "../../public/exhibits/sundress/light-section.json";
import easedPattern from "../../public/exhibits/sundress/light-pattern.json";
// The same two cuts draped again in measured cloths (the posing room's, components/doll/materials.ts), by the
// solver revision each summary names. Only the cloth and, where a start crossed the form, the skirt panels'
// starting radius differ from one drape to the next; the page prints both from each drape's own files.
import dressShirting from "../../public/exhibits/sundress/dress-shirting-summary.json";
import dressShirtingSection from "../../public/exhibits/sundress/dress-shirting-section.json";
import dressShirtingPattern from "../../public/exhibits/sundress/dress-shirting-pattern.json";
import lightShirting from "../../public/exhibits/sundress/light-shirting-summary.json";
import lightShirtingSection from "../../public/exhibits/sundress/light-shirting-section.json";
import lightShirtingPattern from "../../public/exhibits/sundress/light-shirting-pattern.json";
import dressDenim from "../../public/exhibits/sundress/dress-denim-summary.json";
import dressDenimSection from "../../public/exhibits/sundress/dress-denim-section.json";
import dressDenimPattern from "../../public/exhibits/sundress/dress-denim-pattern.json";
import dressLeather from "../../public/exhibits/sundress/dress-leather-summary.json";
import dressLeatherSection from "../../public/exhibits/sundress/dress-leather-section.json";
import dressLeatherPattern from "../../public/exhibits/sundress/dress-leather-pattern.json";
import lightSilk from "../../public/exhibits/sundress/light-silk-summary.json";
import lightSilkSection from "../../public/exhibits/sundress/light-silk-section.json";
import lightSilkPattern from "../../public/exhibits/sundress/light-silk-pattern.json";
import lightLinen from "../../public/exhibits/sundress/light-linen-summary.json";
import lightLinenSection from "../../public/exhibits/sundress/light-linen-section.json";
import lightLinenPattern from "../../public/exhibits/sundress/light-linen-pattern.json";
import lightDenim from "../../public/exhibits/sundress/light-denim-summary.json";
import lightDenimSection from "../../public/exhibits/sundress/light-denim-section.json";
import lightDenimPattern from "../../public/exhibits/sundress/light-denim-pattern.json";
import { MATERIALS } from "../doll/materials";
import { finishes, skinColours, type Finish } from "../doll/figure";
import TorsoSlice from "../construction/TorsoSlice";
import { ConstructionMotion } from "../construction/ConstructionStudy";
import MuslinTrial from "./MuslinTrial";
import CodeBlock from "../site/CodeBlock";
import { repo } from "../site/links";

// The placeholder holds the height of the stage, timeline and flat pattern, so nothing below moves when they load.
const Making = dynamic(() => import("../atelier3d/SolverDrape"), { ssr: false,
  loading: () => <div className="sd-making-wait" aria-hidden="true" /> });

// A plain-weave cotton in the fitting room's sprig print, self-lined. The print runs with each piece's grain, so
// it shows how the cloth turns and gathers. Colour and print are for display; the drape's own fabric constants
// are in the note below.
// The other cloths are drawn in the posing room's colours for them; the shape is always the solver's.
export const looks: Record<string, DrapeLook> = {
  cotton: { fabric: fabrics.sprigCotton, edge: "hem" },
  ...Object.fromEntries(MATERIALS.map(m => [m.id, { fabric: m.look, edge: "hem" as const }])),
};
const cameras = ["Full length", "Bodice", "Waist profile", "Back"] as const;
const views: Record<(typeof cameras)[number], DrapeView> = {
  "Full length": { target: 0.9, span: 0.95, yaw: -0.32 },
  Bodice: { target: 1.22, span: 0.34, yaw: -0.25 },
  "Waist profile": { target: 1.02, span: 0.32, yaw: -Math.PI / 2 },
  Back: { target: 0.9, span: 0.95, yaw: Math.PI - 0.32 },
};
const pieces: Record<string, string> = { bodice_front: "Bodice front", bodice_back: "Bodice back", skirt_front: "Skirt front", skirt_back: "Skirt back" };

export const cuts = {
  dress: { name: "Gathered waist", report: gathered, section: gatheredSection, pattern: gatheredPattern, pdf: "/sundress/pattern-A4.pdf", svg: "/sundress/master.svg", pages: 38 },
  light: { name: "Lightly eased waist", report: eased, section: easedSection, pattern: easedPattern, pdf: "/exhibits/sundress/light-A4.pdf", svg: "/exhibits/sundress/light-master.svg", pages: 37 },
};
const cutIds = ["dress", "light"] as const;

/** What the sewn stage reads from a drape's packaged `<stem>-summary.json`. */
interface DressDrape {
  bodyFit: typeof gathered.bodyFit;
  vertices: number; phases: { sew: number; drape: number }; flags: string[]; gating: string[]; solverArguments: string[];
  edgeStrainPercent: { p95: number }; armDeg: number; settled: boolean; bodyOffsetMm: { achieved: number; target: number };
  finalResidualN: number; fabric: { areal_kg_m2: number; bending_Nm: number }; spacingMm: number; solverRevision: string;
  sourcePc2Sha256: string; layoutIntegrity: string; geometryIntegrity: string;
}
/** What the sewn stage reads from a drape's starting pattern: the waist seam and the skirt panels' start. */
type DrapedPattern = { seams: (WaistSeam & { id: string })[]; pieces: { id: string; placement: { radius_mm: number } }[] };
type Draped = { stem: string; report: DressDrape; section: typeof gatheredSection; pattern: DrapedPattern };
const UNSOURCED = "unsourced";
// Per cut, the cloths it was draped in. `unsourced` is the first published drape, on the solver's synthetic default
// cloth. It remains the predeclared muslin trial.
const draped: Record<DressCut, Record<string, Draped>> = {
  dress: {
    shirting: { stem: "dress-shirting", report: dressShirting, section: dressShirtingSection, pattern: dressShirtingPattern },
    denim: { stem: "dress-denim", report: dressDenim, section: dressDenimSection, pattern: dressDenimPattern },
    leather: { stem: "dress-leather", report: dressLeather, section: dressLeatherSection, pattern: dressLeatherPattern },
    [UNSOURCED]: { stem: "dress", report: gathered, section: gatheredSection, pattern: gatheredPattern },
  },
  light: {
    silk: { stem: "light-silk", report: lightSilk, section: lightSilkSection, pattern: lightSilkPattern },
    shirting: { stem: "light-shirting", report: lightShirting, section: lightShirtingSection, pattern: lightShirtingPattern },
    linen: { stem: "light-linen", report: lightLinen, section: lightLinenSection, pattern: lightLinenPattern },
    denim: { stem: "light-denim", report: lightDenim, section: lightDenimSection, pattern: lightDenimPattern },
    [UNSOURCED]: { stem: "light", report: eased, section: easedSection, pattern: easedPattern },
  },
};
const clothIds = [...MATERIALS.map(m => m.id).filter(id => cutIds.some(c => id in draped[c])), UNSOURCED];
// A single-cut recording cannot predict a change of skirt. Never fill a
// missing half of the physical comparison with another fabric's result.
const trials = [UNSOURCED, ...MATERIALS.map(m => m.id)].filter(id => cutIds.every(cut => {
  const report = draped[cut][id]?.report;
  return report?.settled && !report.gating.length;
})).map(id => ({
  id, name: id === UNSOURCED ? "Original trial · synthetic cloth" : MATERIALS.find(m => m.id === id)!.name,
  cuts: {
    dress: { ...cuts.dress, ...draped.dress[id] },
    light: { ...cuts.light, ...draped.light[id] },
  },
}));
// The dress's own sprig cotton is drawn for the shirting and the unsourced cloth.
export const lookOf = (id: string) => id === "shirting" || id === UNSOURCED ? "cotton" : id;
// What each cloth did, read off its drape (front, side and back views at the last frame).
const clothSays: Record<string, string> = {
  silk: "A standard plain silk, 58 g/m²: half the shirting’s weight at about the same bending stiffness. The skirt falls almost straight from the hips and lies close to the legs.",
  shirting: "A light cotton shirting, 120 g/m²: thin and supple, so the skirt falls close to the legs and the hem ripples.",
  linen: "A plain linen, 250 g/m²: twice the shirting’s weight and five times its bending stiffness. It hangs in broad, firm folds.",
  denim: "A cotton denim, 380 g/m²: three times the shirting’s weight and six times its bending stiffness. The skirt flares out from the waist and its hem breaks into a few soft folds.",
  leather: "A garment leather, 815 g/m² and about seventy times the shirting’s bending stiffness: the skirt stands out from the waist as a smooth bell with almost no folds.",
  [UNSOURCED]: "The cloth of the first published drape: the solver’s synthetic default, 200 g/m² and about seven times the shirting’s bending stiffness. It holds the skirt out as a smooth bell.",
};
export function frontSkirt(pattern: Pick<typeof gatheredPattern, "pieces">) {
  const skirt = pattern.pieces.find(piece => piece.id === "skirt_front")!;
  return {
    outline: skirt.edges.map(edge => skirt.vertices[edge.from as keyof typeof skirt.vertices]!.join(",")).join(" "),
    waist: skirt.vertices.wr[0] - skirt.vertices.wl[0],
  };
}

type WaistSeam = { ratio?: number; gather_relief_mm?: number; gather_compression?: number };

export type DressCut = (typeof cutIds)[number];
type FigureChoice = { figure?: { finish: Finish }; tryOn: (finish: Finish) => void };
export type DressChoice = FigureChoice & {
  cut: DressCut; setCut: (cut: DressCut) => void;
  cloth?: string; setCloth: (id: string) => void;
};
export function FigureFinishes({figure,tryOn}: FigureChoice) {
  return <div className="sd-cloths sd-finishes" role="group" aria-label="Figure finish">
    <span>Try on</span>
    {finishes.map(finish => <button type="button" key={finish} aria-pressed={(figure?.finish ?? "Linen") === finish}
      onClick={() => tryOn(finish)}>
      <i aria-hidden="true" style={{ backgroundColor: finish === "Linen" ? "#e3dac5" : skinColours[finish] }} />{finish}
    </button>)}
  </div>;
}
export default function SundressSewn({cut,setCut,figure,tryOn,cloth,setCloth}:DressChoice) {
  const [view, setView] = useState<{ preset: (typeof cameras)[number] }>({ preset: "Full length" });
  const [failedStem, setFailedStem] = useState<string | null>(null);
  // After a visitor picks a cloth, each drape opens settled, so cloths compare at a click (Play replays the making).
  const picked = !!cloth || !!figure;
  // A cloth this cut was not draped in shows the shirting.
  const shown = cloth && draped[cut][cloth] ? cloth : "shirting";
  const {report: drape, section, stem, pattern} = draped[cut][shown]!;
  const {pdf} = cuts[cut];
  const material = MATERIALS.find(m => m.id === shown);
  // The cut comparison reads both cuts in one cloth: this one when both were draped in it, else the shirting.
  const pair = cutIds.every(id => draped[id][shown]) ? shown : "shirting";
  const source = "/exhibits/sundress/" + stem;
  const waistSeam = pattern.seams.find(seam => seam.id === "gather_front")!;
  const ratio = waistSeam.ratio;
  // A gathered waist may declare a band of pleats for the solver; the eased cut has none.
  const band = waistSeam.gather_relief_mm && waistSeam.gather_compression
    ? { depth: waistSeam.gather_relief_mm, percent: Number((waistSeam.gather_compression * 100).toPrecision(3)) } : null;
  const flags = drape.flags as string[], gating = drape.gating as string[];
  // The cloth model, read from the arguments the drape was run with.
  const solverArgs = drape.solverArguments as string[];
  const argAt = solverArgs.indexOf("--compression");
  const compressionPercent = argAt >= 0 ? Number((Number(solverArgs[argAt + 1]) * 100).toPrecision(3)) : null;
  const skirtRadius = (side: string) => pattern.pieces.find(piece => piece.id === "skirt_" + side)!.placement.radius_mm;
  return <><section className="sd-sewn" id="sewn" aria-labelledby="sewn-title">
    <div className="sd-cut-picker">
      <div><p className="kicker">Pattern revision</p><h2 id="sewn-title">One bodice, two skirt cuts.</h2>
        <p>Both skirts have a 168 cm hem. Each waist edge on the eased cut is 97.5 mm shorter. At the same wearer’s waist, in {pair === UNSOURCED ? "the solver’s default cloth" : MATERIALS.find(m => m.id === pair)!.name.toLowerCase()}, the simulated centre-front gap measures {draped.dress[pair]!.section.frontGapMm} mm on the gathered cut and {draped.light[pair]!.section.frontGapMm} mm on the eased cut.</p></div>
      <div className="sd-cut-options" role="group" aria-label="Skirt waist cut">{cutIds.map(id => {
        const {outline, waist} = frontSkirt(cuts[id].pattern);
        return <button type="button" key={id} aria-pressed={cut === id} onClick={() => setCut(id)}>
          <svg viewBox="-445 -20 890 645" aria-hidden="true"><g transform="scale(1 -1)"><polygon points={outline}/>
            <path d={`M${-waist/2} 0h${waist}`}/></g></svg>
          <span><strong>{cuts[id].name}</strong><small>{waist} → 390 mm</small></span></button>;
      })}</div>
    </div>
    <div className="sd-sewn-board" id="try-on">
      {failedStem !== stem && <FigureFinishes figure={figure} tryOn={tryOn}/>}
      {failedStem === stem ? <ConstructionMotion key={cut} garment={cut === "light" ? "eased" : "sundress"}/> :
      <Making key={stem} source={source} recording={drape} looks={looks} look={lookOf(shown)} views={views} view={view} opensFinished={picked} className="sd-making" onFailure={()=>setFailedStem(stem)}
        sundressFigure={figure} captureHook="ftxDressFrameDrape" pieceName={panel => pieces[panel] ?? panel}
        label="The garden sundress from flat pattern to sewn dress, made by the cloth solver on the reference form. Drag or use arrow keys to turn, and plus or minus to zoom.">
        <div className="sd-stage-caption"><i /> Fitted Anny body <span>·</span> solver drape</div></Making>}
      <div className="sd-cloths" role="group" aria-label="Cloth the dress was sewn in">{clothIds.map(id =>
        <button type="button" key={id} aria-pressed={shown === id} disabled={!draped[cut][id]} onClick={() => setCloth(id)}
          title={draped[cut][id] ? undefined : "Not draped in this cut"}>{id === UNSOURCED ? "Solver default" : MATERIALS.find(m => m.id === id)!.name}</button>)}</div>
      <div className="sd-viewbar">{failedStem === stem ? <><p role="status">Recorded construction · 3D unavailable</p>
        <button type="button" onClick={()=>setFailedStem(null)}>Retry 3D</button></> : <><div>{cameras.map(preset =>
        <button key={preset} aria-pressed={view.preset === preset} onClick={() => setView({ preset })}>{preset}</button>)}</div>
        <p>Drag to turn · scroll to zoom · right-drag to move</p></>}</div>
    </div>
    <div className="sd-sewn-text"><p className="kicker">From flat pattern to sewn dress</p><h3>{cuts[cut].name} · {shown === UNSOURCED ? "solver default cloth" : material!.name.toLowerCase()}</h3>
      <p>Choose a figure finish to see the sewn dress. Skin, eyes and hair are illustrative. The making plays on the linen form. Use <b>Waist profile</b> to inspect the folds from the side.</p>
      <p className="sd-cloth-says">{clothSays[shown]}{material && " Same cut, same form, same solver settings for every measured cloth, each sewn and settled natively; the notes below give each drape’s numbers."}</p>
      <a href={pdf} download>Full-size A4 pattern for this cut ↓</a>
      <dl className="sd-readings">
        <div><dt>Solver points</dt><dd>{drape.vertices.toLocaleString("en")}</dd></div>
        <div><dt>Gravity steps</dt><dd>{drape.phases.drape}</dd></div>
        <div><dt>Edge strain <abbr title="95th percentile">P95</abbr></dt><dd>{drape.edgeStrainPercent.p95.toFixed(1)} %</dd></div>
      </dl>
      <figure className="sd-slice"><TorsoSlice {...section} otherCut={draped[cut==="light"?"dress":"light"][shown]?.section.cloth}/><figcaption><strong>Through the wearer’s waist</strong>
        <span>Both cuts are sectioned at {(section.heightMm/10).toFixed(1)} cm above the sole. This cloth (red) clears the torso (brown) by <b>{section.frontGapMm} mm</b> at centre front and <b>{section.backGapMm} mm</b> at centre back.</span>
        <a href={source+"-section.json"} download>Section coordinates ↓</a></figcaption></figure>
      <div className="sd-sewn-flags">
        {gating.map(flag => <p key={flag} className="sd-flag">Solver flag · {flag}</p>)}
        {flags.filter(flag => !gating.includes(flag)).map(flag => <p key={flag} className="sd-flag">Solver note · {flag.startsWith("the body rides up ")
          ? <>The front hem settled {section.hemRiseMm.front} mm above its starting height, and the back hem settled {section.hemRiseMm.back} mm above its starting height.</>
          : flag}</p>)}
        <p><a href={source+"-pattern.json"} download>Exact pattern and starting placements ↓</a> · <a href={source+"-summary.json"} download>Solver summary ↓</a></p>
      </div>
    </div>
    <details className="sd-sewn-method" open><summary>What the solver did, and what is drawn</summary>
      <div>
        <p>The reference form has a 90 cm bust and a 72 cm waist, with arms {drape.armDeg}° from the side. The solver took {drape.phases.sew} sewing steps and {drape.phases.drape} gravity steps. Each skirt waist is {ratio} times the length of the bodice edge it joins.</p>
        <p>{drape.settled ? "The cloth met the solver’s motion threshold for settling." : "The cloth was still moving at the end of the run."} The body offset reached {drape.bodyOffsetMm.achieved} mm of the requested {drape.bodyOffsetMm.target} mm. The largest remaining force component on a free vertex was {drape.finalResidualN.toLocaleString("en", { maximumSignificantDigits: 3 })} N.</p>
        <p>The front panel starts {skirtRadius("front")} mm from the body axis and the back starts {skirtRadius("back")} mm away. The 1 mm cloth-contact barrier stays active through sewing and settling. {band
          ? <>For {band.depth} mm below the waist seam the solver lets the cloth shorten at {band.percent} % of its tensile stiffness. This models pleats finer than the {drape.spacingMm} mm mesh. The narrow pleats drawn below the waist illustrate that shortening. The side view shows the broader folds resolved by the mesh.</>
          : <>Look at the waist in profile. Its broad folds stand away from the form on the {drape.spacingMm} mm mesh.</>}</p>
        <p>The viewer draws weave, piece colors and seam guides on the recorded cloth surface. {material
          ? <>The cloth is {material.sources.filter(s => s.what === "areal density" || s.what === "bending").every(s => s.evidence === "measured") ? "a measured specimen" : "an estimate"}, {material.fabric.name}: {(drape.fabric.areal_kg_m2 * 1000).toLocaleString("en", { maximumSignificantDigits: 4 })} g/m² and {(drape.fabric.bending_Nm * 1e6).toLocaleString("en", { maximumSignificantDigits: 3 })} µN·m bending stiffness, one value for both directions (the mean of the specimen’s warp and weft).</>
          : <>The fabric uses the solver’s synthetic defaults of {(drape.fabric.areal_kg_m2 * 1000).toFixed(0)} g/m² and {drape.fabric.bending_Nm} N·m bending stiffness.</>}
          {solverArgs.includes("--bending-model") && <> Bending uses the solver’s {solverArgs[solverArgs.indexOf("--bending-model") + 1]!.replace("-", " ")} model.</>}{compressionPercent !== null && <> {band ? "Outside the pleat band" : "Throughout"} the cloth resists shortening at {compressionPercent} % of its tensile stiffness, measured on the principal strains, so loose cloth folds instead of standing out as a shell.</>}{solverArgs.includes("--construction-standard") && <> Hems and seam allowances carry the solver’s construction weighting.</>}{solverArgs.includes("--hands") && <> The whole hand is a contact surface, as drawn, so the skirt can rest against the fingers.</>}</p>
        {material && <ul className="sd-sources">{material.sources.map(s => <li key={s.what}><b>{s.what}</b> {s.value}: {s.from} <i>({s.evidence})</i></li>)}</ul>}
        <p>All {1 + drape.phases.sew + drape.phases.drape} recorded physical states passed checks for cloth crossing the body, hands or other cloth panels.</p>
      </div>
    </details>
    <details className="sd-sewn-method sd-replay" id="sundress-replay"><summary>Replay the {cuts[cut].name.toLowerCase()} cut{material && " in " + material.name.toLowerCase()}</summary>
      <div>
        <p>Save the <a href={source+"-pattern.json"} download>starting pattern</a>, <a href={source+"-measures.json"} download>synthetic body measurements</a> and <a href={source+"-fit.json"} download>fit targets</a> in one directory. Use the <a href={repo+"/tree/"+drape.solverRevision}>native solver at {drape.solverRevision.slice(0,8)}</a> and the converted Anny 0.6.1 model. Run these commands there to sew the cut and check every recorded cloth surface.</p>
        <CodeBlock key={stem} title={cuts[cut].name+" · native replay"} code={`ftx drape ${stem}-pattern.json --measurements ${stem}-measures.json --fit ${stem}-fit.json ${drape.solverArguments.join(" ")} --out ${stem}-drape\nftx viewer ${stem}-drape --check-contact`}/>
        <p>Recorded <code>fold.pc2</code> SHA-256<code className="sd-replay-hash">{drape.sourcePc2Sha256}</code></p>
      </div>
    </details>
  </section><MuslinTrial trials={trials} shown={shown}/></>;
}
