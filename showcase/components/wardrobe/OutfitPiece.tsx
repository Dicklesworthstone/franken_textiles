import SitePage from "../site/SitePage";
import Crumbs from "../site/Crumbs";
import { OUTFITS, WEARERS, garmentAges, type Garment, type Outfit, type Wearer } from "./outfits";
import OutfitDrape, { type DrapeRecording, type OutfitDrapeEntry, type OutfitEnsemble } from "./OutfitDrape";
import outfitData from "./outfit-data.json";
import outfitEnsembles from "./outfit-ensembles.json";
import "./outfit.css";

// One children's costume outfit: its admitted drapes in the 3D stage (a refused drape is left out, never replaced by a
// picture) and every garment's flat pattern in each size it is made in, with its round status, full-size downloads and
// the fit targets it was judged by. Static: outfits.ts (authored) and outfit-data.json (staged from the ftx workspaces
// by scripts/stage-outfit-patterns.mjs).

type Entry = {
  /** the ftx drafting program whose block the garment starts from (e.g. zouave_bolero), or null: drawn piece by piece */
  program: string | null;
  flat: { round: string; status: string; basis: Record<string, string>; seams: number; points: number };
  /** fit.json: the fit targets the round was judged by */
  files: { a4: string; letter: string; svg: string; preview: string; fit: string };
  drape: null | { closed: boolean; source: string; recording: DrapeRecording; cloths?: OutfitEnsemble["cloths"];
    accessories?: string; head?: "smooth"; crown?: number };
};
export const OUTFIT_DATA = outfitData as unknown as Record<string, Partial<Record<Wearer, Record<string, Entry>>>>;
/** Each outfit's garments draped together in one contact system, per size (scripts/stage-outfit-patterns.mjs). */
export const OUTFIT_ENSEMBLES = outfitEnsembles as unknown as Record<string, Partial<Record<Wearer, OutfitEnsemble>>>;

export function outfitById(id: string): Outfit | undefined { return OUTFITS.find(o => o.id === id); }

/** The staged round of a garment in one size, or undefined when it is not made in that size. A size that outfits.ts
 *  lists but the staging run did not produce fails the build, rather than quietly vanishing from the page. */
function entryOf(o: Outfit, g: Garment, w: Wearer): Entry | undefined {
  if (!garmentAges(o, g).includes(w)) return undefined;
  const e = OUTFIT_DATA[o.id]?.[w]?.[g.id];
  if (!e) throw new Error(`outfit-data.json has no ${o.id} ${g.id} for ${w}: run scripts/stage-outfit-patterns.mjs`);
  return e;
}

const count = (n: number, noun: string) => `${n} ${noun}${n === 1 ? "" : "s"}`;
/** What the flat round checked: seams and fit points, or, for a piece with neither (a sash), that it is cut to size. */
const checked = (seams: number, points: number) =>
  seams + points === 0 ? "a flat piece, cut to size" : `${count(seams, "seam")} and ${count(points, "measurement")} checked`;

/** "ages 2 and 5", "age 2", "age 5": the sizes an outfit is made in. */
export function outfitAges(o: Outfit): string {
  const n = WEARERS.filter(w => o.ages.includes(w.id)).map(w => w.label.replace("Age ", ""));
  return n.length > 1 ? `ages ${n.join(" and ")}` : `age ${n[0]}`;
}

/** Every admitted, packed drape of an outfit: size by size, in garment order. */
export function outfitDrapes(outfit: Outfit): OutfitDrapeEntry[] {
  return WEARERS.flatMap(w => outfit.garments.flatMap(g => {
    const drape = entryOf(outfit, g, w.id)?.drape;
    return drape ? [{ garment: g.id, name: g.name, wearer: w.id, source: drape.source, recording: drape.recording,
      stature: w.statureM, jacket: !g.lower && !g.long && (!drape.accessories || g.id === "shirt"),
      closed: drape.closed, cloths: drape.cloths,
      accessories: drape.accessories, head: drape.head, crown: drape.crown }] : [];
  }));
}

export default function OutfitPiece({ id }: { id: string }) {
  const outfit = outfitById(id)!;
  const drapes = outfitDrapes(outfit), ensembles = OUTFIT_ENSEMBLES[outfit.id] ?? {};
  let n = 0;
  const num = () => String(++n).padStart(2, "0");
  return <SitePage className="ow-page">
    <Crumbs trail={[["Exhibition", "/"], ["Wardrobe", "/sections/wardrobe/"], [outfit.title]]} />
    <div className="wrap">
      <header className="ow-heading">
        <p className="ow-kicker">Children’s costume · {outfitAges(outfit)}</p>
        <h1>{outfit.title}</h1>
        <p className="ow-lead">{outfit.lead}</p>
        <p className="ow-detail">{outfit.detail} · full-size patterns{outfit.ages.length > 1 ? " in two sizes" : ""}</p>
      </header>

      {(drapes.length > 0 || Object.keys(ensembles).length > 0) && <section className="ow-chapter" aria-labelledby="ow-sewn">
        <div className="ow-chapter-head"><span>{num()}</span><h2 id="ow-sewn">From flat pattern to sewn costume</h2>
          <p>Turn the finished costume, choose Detail for a closer look, or press Play to watch the pieces sew together
            and settle on the chart form. Modelled accessories appear in the final frame.</p></div>
        <OutfitDrape outfit={outfit} drapes={drapes} ensembles={ensembles} />
      </section>}

      <section className="ow-chapter" aria-labelledby="ow-patterns">
        <div className="ow-chapter-head"><span>{num()}</span><h2 id="ow-patterns">The patterns</h2>
          <p>Check the seam and ease results for your size below. Print at 100 % and measure the test square
            before cutting.</p></div>
        {outfit.garments.map(g => <article key={g.id} className="ow-garment">
          <header><h3>{g.name}</h3><p>{g.how}</p></header>
          <div className="ow-garment-sizes">
            {WEARERS.filter(w => outfit.ages.includes(w.id)).map(w => {
              const e = entryOf(outfit, g, w.id);
              // a garment made in one size only keeps that size's column (an empty cell holds the other)
              if (!e) return <div key={w.id} className="ow-flat" aria-hidden="true" />;
              const ok = e.flat.status === "CONVERGED";
              return <figure key={w.id} className="ow-flat">
                <a href={e.files.svg} className="ow-sheet" aria-label={`Open the ${g.name.toLowerCase()} pattern, ${w.label.toLowerCase()}, full size`}>
                  <img src={e.files.preview} loading="lazy" decoding="async" alt={`Pattern pieces of the ${g.name.toLowerCase()}, ${w.label.toLowerCase()}.`} />
                </a>
                <figcaption>
                  <b>{w.label} <span>{w.basis}</span></b>
                  <span className="ow-status" data-ok={ok || undefined}>
                    {ok ? checked(e.flat.seams, e.flat.points) : e.flat.status.toLowerCase().replaceAll("_", " ")}</span>
                  <span className="ow-files">
                    <a href={e.files.a4} download>A4 PDF <span aria-hidden="true">↓</span></a>
                    <a href={e.files.letter} download>Letter PDF <span aria-hidden="true">↓</span></a>
                  </span>
                  <span className="ow-files ow-redraft">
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
          <p>Every size here is drafted from public children’s size charts. With your child’s own tape measurements,
            FrankenTextiles drafts the bolero, trouser and fez blocks these costumes are cut from to fit them, and checks
            every seam and every ease again; carry the costume’s collars, cuffs, braid and panels over from these sheets.
            Each garment’s fit targets sit under its pattern.</p>
          <a className="ow-cta" href="/get-started/">Get started <span aria-hidden="true">→</span></a></div>
      </section>
    </div>
  </SitePage>;
}
