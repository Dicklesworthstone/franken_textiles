import { OUTFITS, WEARERS, type Outfit } from "./outfits";
import "./costume-wall.css";

// The ten costumes standing side by side on one studio wall. Each still (scripts/render-exhibit-cards.mjs) is 840 x 560:
// the whole figure in its left 410 px and a close view in its right 428 px, both on the flat backdrop #44564b that the
// wall is painted in, so neighbours meet without a seam. The close view shows on hover and on keyboard focus.

// Left to right, so that no two neighbours wear the same colours. An outfit not named here joins the end of the row.
const line = ["zouave", "landsknecht", "hussar-dolman", "renaissance-dress", "generals-tunic",
  "viking", "hussar-pelisse", "dress-tunic", "zouave-turban", "prussian-tunic"];
const place = (o: Outfit) => { const at = line.indexOf(o.id); return at < 0 ? line.length : at; };
const row = [...OUTFITS].sort((a, b) => place(a) - place(b));

const sizes = (o: Outfit) => o.ages.length > 1 ? "Ages 2 and 5" : WEARERS.find(w => w.id === o.ages[0])!.label;

export default function CostumeWall() {
  return <ul className="cw">{row.map(o => <li key={o.id}>
    <a href={`/wardrobe/outfits/${o.id}/`}>
      <span className="cw-figure">
        <img src={`/media/cards/costume-${o.id}-study.webp`} alt="" width={840} height={560} loading="lazy" decoding="async"/>
        <img className="cw-close" src={`/media/cards/costume-${o.id}-study.webp`} alt="" width={840} height={560} loading="lazy" decoding="async"/>
      </span>
      <strong>{o.title}</strong>
      <span className="cw-sizes">{sizes(o)} · {o.garments.length} patterns</span>
    </a>
  </li>)}</ul>;
}
