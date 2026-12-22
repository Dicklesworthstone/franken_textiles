import LiveDraft from "../home/LiveDraft";
import LivePose from "../home/LivePose";
import { exhibits, install, repo, workbench } from "./links";
import CostumeWall from "../wardrobe/CostumeWall";
import PipelineArt, { type Step } from "../home/PipelineArt";
import "./home.css";

// The home page below its opening (components/home/Hero.tsx, via ExhibitionCover): the clothes first, then the live
// engine, the live figure (cloth solved on the visitor's GPU), the pipeline, what else it does, the assistant loop, why
// it is different, the files it writes and how to start. Paper and ink like the rest of the site, with one dark band
// for the assistant loop; every number and command on it is real.

const garments = [
  { image: "sundress", name: "Garden sundress", note: "Four pieces, gathered at the waist", href: "/wardrobe/sundress/", pdf: "/sundress/pattern-A4.pdf" },
  { image: "blue", name: "Hussar jacket, 1761", note: "A braided Swedish cavalry dolman", href: "/wardrobe/hussar/", pdf: "/patterns/hussar-blue.pdf" },
  { image: "flare", name: "Flared skirt", note: "Six gores with 168 cm of sweep", href: "/studies/skirt/", pdf: "/atelier/flare.pdf" },
  { image: "ensemble", name: "Bolero and trousers", note: "Two garments draped together", href: "/sections/studies/?outfit=joint#drape-room", pdf: "/patterns/bolero.pdf" },
  { image: "trousers", name: "Gathered trousers", note: "Elastic waist and cuffs", href: "/studies/trousers/", pdf: "/patterns/trousers.pdf" },
  { image: "bolero", name: "Zouave bolero", note: "A cropped jacket in five pieces", href: "/sections/studies/#drape-room", pdf: "/patterns/bolero.pdf" },
] as const;

const pipeline: { step: Step; title: string; text: string; href: string }[] = [
  { step: "measure", title: "Measure", text: "A few tape readings, a size chart, or a photo with a sheet of A4 in frame.", href: "/measuring/" },
  { step: "fit", title: "Fit the body", text: "A 3D body, newborn to adult, takes on those measurements.", href: "/fitting/" },
  { step: "draft", title: "Draft", text: "Every piece is drawn to size, with seam allowances, grain lines and notches.", href: workbench("index") },
  { step: "check", title: "Check", text: "Each seam is measured against its partner. One that will not match is drawn in red.", href: "/how-it-works/#flat-check" },
  { step: "sew", title: "Sew", text: "The pieces are sewn round the body and settle the way cloth does.", href: "/sections/studies/#drape-room" },
  { step: "make", title: "Make", text: "Print at home or at a copy shop, project it, or send it to a cutter.", href: "/studies/tiling/" },
];

// What the pipeline above does not already open.
const rooms = [
  { image: "/media/index/altering.webp", title: "Alter a pattern", text: "Lengthen, widen or ease a piece, and every seam is checked again at once.", href: "/altering/" },
  { image: "/media/index/tracing.webp", title: "Trace a paper sheet", text: "A drawn or scanned pattern becomes checked pieces you can edit.", href: "/sections/tracing/" },
  { image: "/media/index/sewing.webp", title: "Follow the sewing order", text: "Ten steps, played on the flat pieces and on the jacket together.", href: "/studies/sewing/" },
  { image: "/media/index/materials.webp", title: "Test a fabric", text: "Stretch, twist, wash and warm cloth on virtual test rigs.", href: "/sections/materials/" },
  { image: "/media/home/blue.webp", title: "Stitch the braid", text: "Embroidery files for a hussar’s chest, followed stitch by stitch.", href: "/wardrobe/hussar/embroidery/" },
  { image: "/media/index/knitting.webp", title: "Knit and dye", text: "Shape a sweater front, write the machine program, plan a dyed yarn.", href: "/knitting/" },
] as const;

const compareCols = ["Paper patterns", "Pattern CAD", "3D garment apps", "FrankenTextiles"] as const;
type Mark = "yes" | "part" | "no" | "na";
const compareRows: [string, Mark, Mark, Mark, Mark][] = [
  ["Drafted to the wearer’s own measurements", "no", "yes", "part", "yes"],
  ["Every seam checked before you cut", "no", "part", "part", "yes"],
  ["Sewn on a 3D body with real cloth physics", "no", "no", "yes", "yes"],
  ["A body model from newborn to adult", "no", "part", "part", "yes"],
  ["Printer, projector, plotter, cutter, embroidery and knitting files", "no", "part", "part", "yes"],
  ["Runs in a web browser, nothing uploaded", "na", "no", "no", "yes"],
  ["Driven by an AI assistant that can see its work", "no", "no", "no", "yes"],
  ["Free, with public source code", "no", "part", "no", "yes"],
];
const markText: Record<Mark, string> = { yes: "Yes", part: "Partly", no: "No", na: "Not applicable" };

const formats = [
  ["PDF", "Tiled A4 & US Letter", "Home printer, 100 % scale, alignment marks"],
  ["PDF", "Copy shop A0", "One large sheet"],
  ["PDF", "Projector", "Full size, straight onto the cloth"],
  ["SVG", "Master pattern", "Millimetre-exact vectors"],
  ["DXF", "AAMA", "Cutting services and CAD"],
  ["PLT", "HPGL", "Plotters and cutting tables"],
  ["DST", "Tajima", "Embroidery and braid"],
  ["K", "Knitout · KCode", "Knitting machines, AYAB, hand charts"],
  ["JSON", "GarmentCode", "Other simulators"],
  ["JSON", "fabric-pattern/1", "The open pattern file"],
] as const;

const tools = [
  { page: "index", image: "/media/home/pattern.webp", name: "Pattern drafting", text: "Draft, alter, fold up in 3D and print." },
  { page: "trace", image: "/workbench/atelier-assets/trace-review.webp", name: "Pattern tracing", text: "A scanned sheet becomes checked pieces." },
  { page: "materials", image: "/workbench/atelier-assets/material-rig.webp", name: "Fabric studies", text: "How each cloth behaves on one pattern." },
  { page: "photo", image: "/workbench/atelier-assets/photo-example-sleeve.jpg", name: "Photo measuring", text: "Measure from a photo with paper in frame." },
  { page: "knit", image: "/workbench/atelier-assets/knit-workbench.webp", name: "Knitting & dyeing", text: "Swatches, shaped panels, Knitout, dye plans." },
] as const;

// Run with the bolero from /get-started/; the printed lines are copied from that run (see /how-it-works/).
const agentCmd: [string, string][] = [
  ["$", "ftx alter move bolero/pattern.json --piece front --vertex side_hem --dy -20 --out long.json"],
  ["$", "ftx round work --pattern long.json --measurements m.json --fit bolero/fit_spec.json"],
  ["!", "  - front.R/side is 20.0 mm too long for the declared ratio 1.000"],
  [">", "preview: work/rounds/000/preview.png"],
  ["$", "ftx preview long.json --labels --validation work/rounds/000/validation.json --out names.png"],
  ["$", "ftx alter move long.json --piece front --vertex side_hem --dy 20 --out fixed.json"],
  ["$", "ftx round work --pattern fixed.json --measurements m.json --fit bolero/fit_spec.json"],
  ["✓", "ROUND STATUS: CONVERGED"],
];
const startCmd = [
  install.unix,
  "ftx measure reference --stature-mm 920 --age-months 30 --out m.json",
  "ftx draft zouave_bolero --measurements m.json --out bolero",
  "ftx preview bolero/pattern.json --labels --out bolero/names.png",
];

function Head({ id, tag, title, accent, after = ".", text }: { id: string; tag: string; title: string; accent: string; after?: string; text?: string }) {
  return <header className="lb-head" data-reveal>
    <p className="lb-tag micro">{tag}</p>
    <h2 id={id}>{title} <em>{accent}</em>{after}</h2>
    {text && <p className="lb-intro">{text}</p>}
  </header>;
}

export default function Home() {
  return <div className="lb">
    <section className="lb-sec lb-alt lb-garments" id="garments" aria-labelledby="garments-title"><div className="wrap">
      <Head id="garments-title" tag="The wardrobe" title="Sewn in" accent="simulation"
        text="Ten children’s costumes, cut from full-size patterns and sewn on by the cloth solver. Open one to turn it around, watch it being sewn, and print it."/>
      <CostumeWall/>
      <h3 className="lb-sub">Dresses, trousers and a cavalry jacket</h3>
      <ul className="lb-garment-list">{garments.map(g => <li key={g.name} data-reveal>
        <a className="lb-garment" href={g.href}>
          <span className="lb-garment-img"><img src={`/media/home/${g.image}.webp`} alt="" width={960} height={1200} loading="lazy" decoding="async"/></span>
          <strong>{g.name}</strong>
          <span className="lb-garment-note">{g.note}</span>
        </a>
        <a className="lb-pdf" href={g.pdf} download aria-label={`${g.name}: pattern PDF`}>Pattern PDF ↓</a>
      </li>)}</ul>
      <p className="lb-after"><a className="lb-link" href="/sections/wardrobe/">The whole wardrobe →</a></p>
    </div></section>

    <section className="lb-sec lb-live" id="live" aria-labelledby="live-title"><div className="wrap">
      <Head id="live-title" tag="Try it now" title="Draft a real pattern." accent="Right here"
        text="Pick a garment and slide to a child’s height. Your browser drafts every piece, measures every seam, checks the fit and writes the files. Download any of them."/>
      <LiveDraft/>
    </div></section>

    <section className="lb-sec lb-alt lb-pose" id="pose" aria-labelledby="pose-title"><div className="wrap lb-split">
      <div data-reveal>
        <p className="lb-tag micro">Live on your graphics card</p>
        <h2 id="pose-title">Pose it. The cloth <em>follows</em>.</h2>
        <p className="lb-intro">Grab a hand, the neck or the chest and move it. Your graphics card works the jacket out again
          for every frame, so the sleeve lifts and the hem swings as you drag. On the live page you can swap the garment and
          its cloth, then freeze any pose and check it with the full solver.</p>
        <ul className="lb-specs">
          <li><b>4</b><span>garments to pose</span></li><li><b>8</b><span>cloths for the jacket</span></li><li><b>1,066</b><span>points of cloth, moved every frame</span></li>
        </ul>
        <a className="lb-btn" href="/live/">Open the live figure <span aria-hidden="true" className="arrow"/></a>
        <p className="lb-after"><a className="lb-link" href="/studies/pose/">Or sew the bolero on in any pose, in your browser &rarr;</a></p>
      </div>
      <LivePose/>
    </div></section>

    <section className="lb-sec" id="pipeline" aria-labelledby="pipeline-title"><div className="wrap">
      <Head id="pipeline-title" tag="How it works" title="Tape measure to" accent="cut cloth"
        text="One jacket for a child 92 cm tall, from the tape to the printed page. Each step opens the room where it happens."/>
      <ol className="lb-pipe">{pipeline.map((s, i) => <li key={s.step} data-reveal>
        <a href={s.href}>
          <PipelineArt step={s.step}/>
          <strong><span className="lb-pipe-n">{i + 1}</span>{s.title}</strong>
          <span className="lb-pipe-text">{s.text}</span>
        </a>
      </li>)}</ol>
    </div></section>

    <section className="lb-sec lb-alt lb-more" id="capabilities" aria-labelledby="cap-title"><div className="wrap lb-more-grid">
      <div data-reveal>
        <p className="lb-tag micro">Everything in the box</p>
        <h2 id="cap-title">A whole pattern room, <em>in one tab</em>.</h2>
        <p className="lb-intro">Change a pattern, trace one, try a cloth, or knit the thing instead. Every room opens on a working example.</p>
        <p className="lb-also">Also here: the <a href="/sections/studies/">drape room</a>, the <a href="/sections/studio/">studios</a> and
          the <a href="/sections/films/">films</a>.</p>
        <p><a className="lb-link" href="#exhibits">All {exhibits.length} rooms and studies →</a></p>
      </div>
      <ul className="lb-rooms">{rooms.map(r => <li key={r.href} data-reveal>
        <a href={r.href}>
          <img src={r.image} alt="" width={330} height={220} loading="lazy" decoding="async"/>
          <span><strong>{r.title}</strong><span>{r.text}</span></span>
        </a>
      </li>)}</ul>
    </div></section>

    <section className="lb-sec lb-agent" id="agent" aria-labelledby="agent-title"><div className="wrap lb-split lb-split-agent">
      <div data-reveal>
        <p className="lb-tag micro">For you and your AI assistant</p>
        <h2 id="agent-title">Built for an AI that can <em>see</em>.</h2>
        <p className="lb-intro">Every try is drawn. Point at any pixel and the tool names the pattern piece and edge it came from. Change
          that edge, sew again, and compare both tries from the same camera.</p>
        <div className="lb-term" role="group" aria-label="A seam made too long on purpose, caught and fixed from the command line">
          <div className="lb-term-bar"><span className="micro">ftx · one round at a time</span></div>
          <pre>{agentCmd.map(([k, line], i) => <span key={i} className={`lb-t-${k === "$" ? "cmd" : k === "!" ? "bad" : k === "✓" ? "ok" : "out"}`}>
            <span className="lb-t-k" aria-hidden="true">{k}</span>{line}{"\n"}</span>)}</pre>
        </div>
        <p className="lb-links"><a className="lb-link" href="/how-it-works/#flat-check">See that seam fail and get fixed →</a>
          <a className="lb-link" href="/how-it-works/#visual-fitting">How a sleeve was shortened by eye →</a></p>
      </div>
      <div className="lb-sleeves" role="group" aria-label="One sleeve, two tries, seen from the same camera" data-reveal>
        <figure><img src="/media/home/sleeve-before.webp" width={310} height={500} loading="lazy" decoding="async"
          alt="A jacket sleeve on a child's arm. The cuff runs past the hand, over the thumb and fingers."/>
          <figcaption><span className="micro">Try 1</span>The cuff runs past the hand</figcaption></figure>
        <figure><img src="/media/home/sleeve-after.webp" width={310} height={500} loading="lazy" decoding="async"
          alt="The same sleeve from the same camera, 50 mm shorter. It ends at the wrist and the whole hand is clear."/>
          <figcaption><span className="micro">Try 2</span>50 mm shorter, clear of the hand</figcaption></figure>
      </div>
    </div></section>

    <section className="lb-sec" id="compare" aria-labelledby="compare-title"><div className="wrap">
      <Head id="compare-title" tag="Why it is different" title="Everything, in" accent="one place"
        text="Patterns, bodies, physics and machine files usually live in separate tools. Here they share one engine."/>
      {/* On a phone the rows are laid out as grids, which drops a table's built-in meaning in some browsers: the roles keep it. */}
      <div className="lb-table-wrap" data-reveal>
        <table className="lb-table" role="table" aria-label="Capabilities compared">
          <thead role="rowgroup"><tr role="row"><th role="columnheader" scope="col"><span className="micro">Capability</span></th>{compareCols.map(c => <th key={c} role="columnheader" scope="col" data-us={c === "FrankenTextiles" || undefined}>{c}</th>)}</tr></thead>
          <tbody role="rowgroup">{compareRows.map(([label, ...marks]) => <tr key={label} role="row"><th role="rowheader" scope="row">{label}</th>
            {marks.map((m, i) => <td key={i} role="cell" data-us={i === 3 || undefined}><span className="lb-mark" data-mark={m} role="img" aria-label={markText[m]} title={markText[m]}/></td>)}</tr>)}</tbody>
        </table>
      </div>
      <p className="lb-legend micro" aria-hidden="true"><span className="lb-mark" data-mark="yes"/>Yes <span className="lb-mark" data-mark="part"/>Partly <span className="lb-mark" data-mark="no"/>No</p>
    </div></section>

    <section className="lb-sec lb-alt" id="formats" aria-labelledby="formats-title"><div className="wrap">
      <Head id="formats-title" tag="Output" title="One pattern." accent="Every machine"
        text="Every round writes the files people and machines need, checked before they are handed over."/>
      <ul className="lb-formats">{formats.map(([k, name, note]) => <li key={name} data-reveal>
        <span className="lb-fmt-kind">{k}</span><strong>{name}</strong><span>{note}</span></li>)}</ul>
    </div></section>

    <section className="lb-sec lb-start" id="workbenches" aria-labelledby="start-title"><div className="wrap">
      <Head id="start-title" tag="Get started" title="Start" accent="making" after="."
        text="Five workbenches open in your browser on a working example. Or install the command-line tool, ftx, on macOS, Linux or Windows with one line."/>
      <ul className="lb-tools">{tools.map(t => <li key={t.page} data-reveal>
        <a href={workbench(t.page)}>
          <span className="lb-tool-img"><img src={t.image} alt="" loading="lazy" decoding="async"/></span>
          <strong>{t.name} <span aria-hidden="true">↗</span></strong>
          <span>{t.text}</span>
        </a>
      </li>)}</ul>
      <div className="lb-start-cli" data-reveal>
        <div className="lb-term">
          <div className="lb-term-bar"><span className="micro">Install, then draft a first jacket</span></div>
          <pre>{startCmd.map(line => <span key={line} className="lb-t-cmd"><span className="lb-t-k" aria-hidden="true">$</span>{line}{"\n"}</span>)}</pre>
        </div>
        <div className="lb-start-links">
          <a className="lb-btn" href="/get-started/">Get started <span aria-hidden="true" className="arrow"/></a>
          <a className="lb-link" href="/how-it-works/">How it works</a>
          <a className="lb-link" href={repo}>Source on GitHub <span aria-hidden="true" className="arrow arrow-diagonal"/></a>
          <p className="lb-start-note">Built in Rust: over 700,000 lines of it, with more than 5,000 tests.</p>
        </div>
      </div>
    </div></section>
  </div>;
}
