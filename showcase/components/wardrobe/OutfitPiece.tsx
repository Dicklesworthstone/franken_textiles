import SitePage from "../site/SitePage";
import Crumbs from "../site/Crumbs";
import CodeBlock from "../site/CodeBlock";
import { OUTFITS, WEARERS, type Outfit, type Wearer } from "./outfits";
import OutfitDrape, { type DrapeRecording, type OutfitDrapeEntry } from "./OutfitDrape";
import outfitData from "./outfit-data.json";
import "./outfit.css";

// One children's costume outfit: its admitted drapes in the 3D stage (a refused drape is left out, never replaced by a
// picture), every garment's flat pattern at both chart sizes with its round status and full-size downloads, and the
// files and commands that redraft it for another child. Static: outfits.ts (authored) and outfit-data.json (staged
// from the ftx workspaces by scripts/stage-outfit-patterns.mjs).

type Entry = {
  /** the ftx drafting program, e.g. zouave_bolero */
  program: string;
  flat: { round: string; status: string; basis: Record<string, string>; seams: number; points: number };
  /** style.json: the program's resolved style keys; fit.json: the fit targets the round was judged by */
  files: { a4: string; letter: string; svg: string; preview: string; style: string; fit: string };
  drape: null | { closed: boolean; source: string; recording: DrapeRecording };
};

/** The redraft, garment by garment: draft with the style keys, judge the round by the fit targets. */
function redraft(outfit: Outfit): string {
  const steps = outfit.garments.flatMap(g => {
    const program = OUTFIT_DATA[outfit.id]["child-5y"][g.id].program;
    return [`ftx draft ${program} --measurements my-child.json --ws ${g.id} --style ${g.id}.style.json`,
      `cp ${g.id}.fit.json ${g.id}/fit_spec.json`, `ftx round ${g.id} --export`];
  });
  return ["# my-child.json: your child's measurements (see Get started)",
    "# beside it, each garment's style keys and fit targets, from the size nearer your child", ...steps].join("\n");
}
export const OUTFIT_DATA = outfitData as unknown as Record<string, Record<Wearer, Record<string, Entry>>>;

export function outfitById(id: string): Outfit | undefined { return OUTFITS.find(o => o.id === id); }

/** Every admitted, packed drape of an outfit: size by size, in garment order. */
export function outfitDrapes(outfit: Outfit): OutfitDrapeEntry[] {
  return WEARERS.flatMap(w => outfit.garments.flatMap(g => {
    const drape = OUTFIT_DATA[outfit.id][w.id][g.id].drape;
    return drape ? [{ garment: g.id, name: g.name, wearer: w.id, source: drape.source, recording: drape.recording,
      stature: w.statureM, jacket: !g.lower && !g.long, closed: drape.closed }] : [];
  }));
}

export default function OutfitPiece({ id }: { id: string }) {
  const outfit = outfitById(id)!;
  const drapes = outfitDrapes(outfit);
  let n = 0;
  const num = () => String(++n).padStart(2, "0");
  return <SitePage className="ow-page">
    <Crumbs trail={[["Exhibition", "/"], ["Wardrobe", "/sections/wardrobe/"], [outfit.title]]} />
    <div className="wrap">
      <header className="ow-heading">
        <p className="ow-kicker">Children’s costume · ages 2 and 5</p>
        <h1>{outfit.title}</h1>
        <p className="ow-lead">{outfit.lead}</p>
        <p className="ow-detail">{outfit.detail} · full-size patterns in two sizes</p>
      </header>

      {drapes.length > 0 && <section className="ow-chapter" aria-labelledby="ow-sewn">
        <div className="ow-chapter-head"><span>{num()}</span><h2 id="ow-sewn">From flat pattern to sewn costume</h2>
          <p>Watch the pieces fold up, sew together and settle on a child’s form of the same size, drawn by the
            FrankenTextiles cloth solver. Turn it, zoom in, or switch the size and the garment.</p></div>
        <OutfitDrape outfit={outfit} drapes={drapes} />
      </section>}

      <section className="ow-chapter" aria-labelledby="ow-patterns">
        <div className="ow-chapter-head"><span>{num()}</span><h2 id="ow-patterns">The patterns</h2>
          <p>Every seam matched, every ease checked, ready to print. Print at 100 % and check the test square before
            cutting.</p></div>
        {outfit.garments.map(g => <article key={g.id} className="ow-garment">
          <header><h3>{g.name}</h3><p>{g.how}</p></header>
          <div className="ow-garment-sizes">
            {WEARERS.map(w => {
              const e = OUTFIT_DATA[outfit.id][w.id][g.id];
              const ok = e.flat.status === "CONVERGED";
              return <figure key={w.id} className="ow-flat">
                <a href={e.files.svg} className="ow-sheet" aria-label={`Open the ${g.name.toLowerCase()} pattern, ${w.label.toLowerCase()}, full size`}>
                  <img src={e.files.preview} loading="lazy" decoding="async" alt={`Pattern pieces of the ${g.name.toLowerCase()}, ${w.label.toLowerCase()}.`} />
                </a>
                <figcaption>
                  <b>{w.label} <span>{w.basis}</span></b>
                  <span className="ow-status" data-ok={ok || undefined}>
                    {ok ? `${e.flat.seams} seams and ${e.flat.points} measurements checked` : e.flat.status.toLowerCase().replaceAll("_", " ")}</span>
                  <span className="ow-files">
                    <a href={e.files.a4} download>A4 PDF <span aria-hidden="true">↓</span></a>
                    <a href={e.files.letter} download>Letter PDF <span aria-hidden="true">↓</span></a>
                  </span>
                  <span className="ow-files ow-redraft">
                    <a href={e.files.style} download={`${g.id}.style.json`}>Style keys</a>
                    <a href={e.files.fit} download={`${g.id}.fit.json`}>Fit targets</a>
                  </span>
                </figcaption>
              </figure>;
            })}
          </div>
        </article>)}
      </section>

      <section className="ow-chapter ow-make" aria-labelledby="ow-make">
        <div className="ow-chapter-head"><span>{num()}</span><h2 id="ow-make">Make it for your child</h2>
          <p>Both sizes are drafted from public children’s size charts. With your child’s own tape measurements,
            FrankenTextiles redrafts every piece to fit them, checks every seam again and prints new sheets: download
            each garment’s style keys and fit targets under its pattern, then run</p>
          <div className="ow-code"><CodeBlock title="Redraft for your child" code={redraft(outfit)} /></div>
          <a className="ow-cta" href="/get-started/">Get started <span aria-hidden="true">→</span></a></div>
      </section>
    </div>
  </SitePage>;
}
