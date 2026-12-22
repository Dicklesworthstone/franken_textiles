import ConstructionStudy from "../construction/ConstructionStudy";
import { OUTFITS } from "../wardrobe/outfits";
import "../site/home.css";

// The home page's opening: the construction study's hero (what it is in one line, the construction film from
// flat pattern to sewn garment) and, under it, what a visitor gets, in numbers.

// 449: the records in the built-in catalogue (docs/material-catalog.md). 183: the export checks of the bolero the
// live demo opens on (public/home/draft-opening.json).
const stats = [
  { value: String(OUTFITS.length), label: "Full costumes", note: "Head to toe in children’s sizes, ready to print" },
  { value: "183", label: "Checks on one jacket", note: "Run on its files before you print or cut" },
  { value: "449", label: "Fabrics on file", note: "Each one with the source of its numbers" },
  { value: "0", unit: "bytes", label: "Uploaded", note: "Your measurements and photos stay on your device" },
];

export default function Hero() {
  return <>
    <ConstructionStudy hero/>
    <div className="hm-stats" role="group" aria-label="What you get, in numbers">
      <dl className="wrap">{stats.map(s => <div key={s.label}>
        <dt>{s.label}</dt>
        <dd><strong>{s.value}{s.unit && <small> {s.unit}</small>}</strong><span>{s.note}</span></dd>
      </div>)}</dl>
    </div>
  </>;
}
