import LiveDraft from "../home/LiveDraft";
import { repo, workbench } from "./links";
import "./home.css";

// The home page below its opening (components/home/Hero.tsx, via ExhibitionCover): the live engine first, then
// the pipeline, the garments, posing, everything else it does, why it is different, the files it writes and
// how to start. Paper and ink like the rest of the site, with one dark band for the assistant loop; every number
// and command on it is real.

const pipeline = [
  { n: "01", title: "Measure", sub: "Tape or photo", text: "A few tape readings, a size chart, or a photo with a sheet of A4 in frame.", img: "/media/index/measuring.webp", href: "/measuring/" },
  { n: "02", title: "Fit the body", sub: "Anny body model", text: "A parametric body, newborn to adult, fitted to the tape.", img: "/media/index/fitting.webp", href: "/fitting/" },
  { n: "03", title: "Draft", sub: "Made to measure", text: "Pieces with seam allowances, grain lines and notches.", img: "/media/home/pattern.webp", href: workbench("index") },
  { n: "04", title: "Check", sub: "Seams walked", text: "Seam lengths, notches and ease bands. A bad seam is drawn red and named.", img: "/fittings/flat-check-labels.webp", href: "/how-it-works/#flat-check" },
  { n: "05", title: "Sew", sub: "Cloth physics", text: "The flat pieces are sewn round the body and settle with contact and friction.", img: "/media/index/drape-room.webp", href: "/sections/studies/#drape-room" },
  { n: "06", title: "Make", sub: "Print or cut", text: "Tiled pages, a copy-shop sheet, projector, plotter, cutter and embroidery files.", img: "/media/index/tiling.webp", href: "/studies/tiling/" },
] as const;

const garments = [
  { image: "sundress", name: "Garden sundress", note: "Four pieces, gathered at the waist", tags: ["4 pieces", "gathers"], href: "/wardrobe/sundress/", pdf: "/sundress/pattern-A4.pdf" },
  { image: "blue", name: "Hussar jacket, 1761", note: "A braided Swedish cavalry dolman", tags: ["historical", "braid"], href: "/wardrobe/hussar/", pdf: "/patterns/hussar-blue.pdf" },
  { image: "flare", name: "Flared skirt", note: "Six gores with 168 cm of sweep", tags: ["6 gores", "adult form"], href: "/studies/skirt/", pdf: "/atelier/flare.pdf" },
  { image: "ensemble", name: "Bolero and trousers", note: "Two garments sewn and draped together", tags: ["12 pieces", "cloth on cloth"], href: "/sections/studies/?outfit=joint#drape-room", pdf: "/patterns/bolero.pdf" },
  { image: "trousers", name: "Gathered trousers", note: "Elastic waist and cuffs, standing and in a squat", tags: ["elastic", "posed"], href: "/studies/trousers/", pdf: "/patterns/trousers.pdf" },
  { image: "bolero", name: "Zouave bolero", note: "A cropped jacket in five pieces", tags: ["5 pieces", "set-in sleeves"], href: "/sections/studies/#drape-room", pdf: "/patterns/bolero.pdf" },
] as const;

type Icon = "ruler" | "check" | "cloth" | "body" | "camera" | "scissors" | "pose" | "flask" | "trace" | "print" | "needle" | "yarn";
const capabilities: { icon: Icon; tag: string; title: string; text: string; href: string }[] = [
  { icon: "ruler", tag: "Drafting", title: "Made to measure", text: "Drafting programs turn tape readings or a size chart into finished pieces, ready to print.", href: workbench("index") },
  { icon: "check", tag: "Validation", title: "Every seam checked", text: "Each seam is walked against its partner and every ease point held to its band, before any cloth is cut.", href: "/how-it-works/#flat-check" },
  { icon: "cloth", tag: "Simulation", title: "Real cloth physics", text: "A contact cloth solver with barrier contact and Coulomb friction sews the pieces on and lets them hang.", href: "/sections/studies/#drape-room" },
  { icon: "body", tag: "Bodies", title: "Newborn to adult", text: "The Anny parametric body model, fitted to a tape measure and posed like a doll.", href: "/fitting/" },
  { icon: "camera", tag: "Measuring", title: "Measure from a photo", text: "A sheet of A4 in the frame sets the scale. Drag two points, read a length.", href: "/measuring/" },
  { icon: "scissors", tag: "Alteration", title: "Alter and re-check", text: "Lengthen, widen or ease a piece; every seam and ease check runs again in milliseconds.", href: "/altering/" },
  { icon: "pose", tag: "Posing", title: "Pose the body", text: "Drag an arm and the solver sews the jacket on again, live in your browser.", href: "/studies/pose/" },
  { icon: "flask", tag: "Materials", title: "A fabric lab", text: "Stretch, twist, wash and heat cloth on virtual test rigs and see what changes.", href: "/sections/materials/" },
  { icon: "trace", tag: "Tracing", title: "Trace any sheet", text: "Turn a drawn or scanned pattern sheet into checked, editable pieces.", href: "/sections/tracing/" },
  { icon: "print", tag: "Printing", title: "Print anywhere", text: "Tiled A4 or Letter with alignment marks, one A0 copy-shop sheet, or a projector file.", href: "/studies/tiling/" },
  { icon: "needle", tag: "Machines", title: "Cutters & embroidery", text: "DXF-AAMA for cutting services, HPGL for plotters and cutters, Tajima DST for braid.", href: "/wardrobe/hussar/embroidery/" },
  { icon: "yarn", tag: "Knitting", title: "Knit and dye", text: "Shape a sweater front, write the machine program and plan a dyed yarn.", href: "/knitting/" },
];

const icons: Record<Icon, string> = {
  ruler: "M3 17 17 3l4 4L7 21zM7 13l2 2M10 10l2 2M13 7l2 2",
  check: "M4 12l5 5L20 6M3 3h6M3 21h6",
  cloth: "M4 5c4 2 12 2 16 0v14c-4 2-12 2-16 0zM4 12c4 2 12 2 16 0",
  body: "M12 3a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5zM7 21l2-8-3-3 6-1 6 1-3 3 2 8",
  camera: "M3 8h4l2-3h6l2 3h4v11H3zM12 10a3.5 3.5 0 1 1 0 7 3.5 3.5 0 0 1 0-7z",
  scissors: "M6 6a2.5 2.5 0 1 1 0 .1M6 18a2.5 2.5 0 1 1 0-.1M8 7l12 10M8 17 20 7",
  pose: "M12 3a2 2 0 1 1 0 4 2 2 0 0 1 0-4zM12 7v7l-3 7M12 14l3 7M12 9l6-5M12 9 6 12",
  flask: "M9 3h6M10 3v6l-6 10h16L14 9V3M7 15h10",
  trace: "M4 20c3-8 6-12 16-16M4 4v4M4 4h4M20 20v-4M20 20h-4",
  print: "M7 9V3h10v6M5 9h14v8H5zM8 14h8v7H8z",
  needle: "M20 4 6 18M18 4l2 2M5 19l-1 1M8 16c-3 0-4 2-4 4",
  yarn: "M12 3a9 9 0 1 1 0 18 9 9 0 0 1 0-18zM5 8c5 0 10 3 14 9M4 13c5-1 10 1 13 6M9 3.6c2 4 6 7 11 7",
};

const explore = [
  ["/sections/wardrobe/", "Wardrobe"], ["/sections/studies/", "Drape room"], ["/sections/studio/", "Studios"],
  ["/sections/materials/", "Materials"], ["/sections/tracing/", "Tracing"], ["/sections/films/", "Films"],
  ["/knitting/", "Knitting"], ["/how-it-works/", "How it works"], ["/get-started/", "Get started"],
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
    <section className="lb-sec lb-live" id="live" aria-labelledby="live-title"><div className="wrap">
      <Head id="live-title" tag="Live engine · not a video" title="Draft a real pattern." accent="Right here"
        text="This is the project’s own Rust engine, compiled to WebAssembly and running in your tab. Pick a garment and a child’s height: it drafts every piece, walks every seam, checks the ease on the body and writes the print and machine files. Download any of them."/>
      <LiveDraft/>
    </div></section>

    <section className="lb-sec lb-alt" id="pipeline" aria-labelledby="pipeline-title"><div className="wrap">
      <Head id="pipeline-title" tag="The pipeline" title="Tape measure to" accent="cut cloth" text="Six steps, one engine, all on your own computer."/>
      <ol className="lb-pipe">{pipeline.map(s => <li key={s.n} data-reveal>
        <a href={s.href}>
          <span className="lb-pipe-img"><img src={s.img} alt="" loading="lazy" decoding="async"/></span>
          <span className="lb-pipe-n micro">{s.n} · {s.sub}</span>
          <strong>{s.title}</strong>
          <span className="lb-pipe-text">{s.text}</span>
        </a>
      </li>)}</ol>
    </div></section>

    <section className="lb-sec lb-garments" id="garments" aria-labelledby="garments-title"><div className="wrap">
      <Head id="garments-title" tag="The wardrobe" title="Sewn in" accent="simulation"
        text="Every garment here began as a flat pattern and was sewn onto a body by the solver. Open one to turn it around, or print its pattern."/>
      <ul className="lb-garment-list">{garments.map(g => <li key={g.name} data-reveal>
        <a className="lb-garment" href={g.href}>
          <span className="lb-garment-img"><img src={`/media/home/${g.image}.webp`} alt="" width={960} height={1200} loading="lazy" decoding="async"/></span>
          <strong>{g.name}</strong>
          <span className="lb-garment-tags micro">{g.tags.join(" · ")}</span>
          <span className="lb-garment-note">{g.note}</span>
        </a>
        <a className="lb-pdf" href={g.pdf} download>Pattern PDF ↓</a>
      </li>)}</ul>
      <p className="lb-after"><a className="lb-link" href="/sections/wardrobe/">The whole wardrobe →</a></p>
    </div></section>

    <section className="lb-sec lb-alt lb-pose" id="pose" aria-labelledby="pose-title"><div className="wrap lb-split">
      <div data-reveal>
        <p className="lb-tag micro">Live in your browser</p>
        <h2 id="pose-title">Move an arm. The jacket <em>follows</em>.</h2>
        <p className="lb-intro">Drag the form&rsquo;s arm like a doll&rsquo;s and let go. The cloth solver, compiled to WebAssembly and running
          in your tab, lays the five flat pieces round the new pose, sews the seams and lets the jacket hang.</p>
        <ul className="lb-specs">
          <li><b>81</b><span>poses ready to try</span></li><li><b>5</b><span>flat pieces</span></li><li><b>WASM</b><span>solver in your tab</span></li>
        </ul>
        <a className="lb-btn" href="/studies/pose/">Open the posing room <span aria-hidden="true" className="arrow"/></a>
      </div>
      <div className="lb-pose-figure" role="group" aria-label="The same jacket sewn in two poses" data-reveal>
        <figure><img src="/media/home/pose-arms-down.webp" width={816} height={768} loading="lazy" decoding="async"
          alt="A green bolero with cream edging on a tailor's form, both arms hanging at 35 degrees."/>
          <figcaption><span className="micro">Pose A</span>Arms at 35&deg;</figcaption></figure>
        <figure><img src="/media/home/pose-one-arm-up.webp" width={816} height={768} loading="lazy" decoding="async"
          alt="The same bolero sewn again with the form's left arm raised high. The sleeve follows the arm and that side of the jacket lifts."/>
          <figcaption><span className="micro">Pose B</span>Left arm at 135&deg;: the sleeve and side lift with it</figcaption></figure>
      </div>
    </div></section>

    <section className="lb-sec" id="capabilities" aria-labelledby="cap-title"><div className="wrap">
      <Head id="cap-title" tag="Everything in the box" title="A whole pattern room," accent="in one tab"
        text="Twelve rooms, one engine. Each opens on a working example."/>
      <ul className="lb-caps">{capabilities.map(c => <li key={c.title} data-reveal>
        <a href={c.href}>
          <svg className="lb-icon" viewBox="0 0 24 24" aria-hidden="true"><path d={icons[c.icon]}/></svg>
          <span className="micro">{c.tag}</span>
          <strong>{c.title}</strong>
          <span className="lb-cap-text">{c.text}</span>
          <span className="lb-cap-go" aria-hidden="true">→</span>
        </a>
      </li>)}</ul>
      <nav className="lb-explore" aria-label="Explore the exhibition"><span className="micro">Explore</span>
        {explore.map(([href, label]) => <a key={href} href={href}>{label}</a>)}</nav>
    </div></section>

    <section className="lb-sec lb-agent" id="agent" aria-labelledby="agent-title"><div className="wrap lb-split lb-split-agent">
      <div data-reveal>
        <p className="lb-tag micro">For you and your AI assistant</p>
        <h2 id="agent-title">Built for an AI that can <em>see</em>.</h2>
        <p className="lb-intro">Every try is drawn. Point at any pixel and the tool names the pattern piece and edge it came from. Change
          that edge, sew again, and compare both tries from the same camera.</p>
        <div className="lb-term" role="group" aria-label="A seam made too long on purpose, caught and fixed from the command line">
          <div className="lb-term-bar"><span className="micro">ftx · one round at a time</span></div>
          <pre tabIndex={0}>{agentCmd.map(([k, line], i) => <span key={i} className={`lb-t-${k === "$" ? "cmd" : k === "!" ? "bad" : k === "✓" ? "ok" : "out"}`}>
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
      <div className="lb-table-wrap" role="region" aria-label="Capabilities compared" tabIndex={0} data-reveal>
        <table className="lb-table">
          <thead><tr><th scope="col"><span className="micro">Capability</span></th>{compareCols.map(c => <th key={c} scope="col" data-us={c === "FrankenTextiles" || undefined}>{c}</th>)}</tr></thead>
          <tbody>{compareRows.map(([label, ...marks]) => <tr key={label}><th scope="row">{label}</th>
            {marks.map((m, i) => <td key={i} data-us={i === 3 || undefined}><span className="lb-mark" data-mark={m} role="img" aria-label={markText[m]} title={markText[m]}/></td>)}</tr>)}</tbody>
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
        text="Five workbenches open in your browser with a working example. Or build the ftx command-line tool from source."/>
      <ul className="lb-tools">{tools.map(t => <li key={t.page} data-reveal>
        <a href={workbench(t.page)}>
          <span className="lb-tool-img"><img src={t.image} alt="" loading="lazy" decoding="async"/></span>
          <strong>{t.name} <span aria-hidden="true">↗</span></strong>
          <span>{t.text}</span>
        </a>
      </li>)}</ul>
      <div className="lb-start-cli" data-reveal>
        <div className="lb-term">
          <div className="lb-term-bar"><span className="micro">Command line</span></div>
          <pre tabIndex={0}>{startCmd.map(line => <span key={line} className="lb-t-cmd"><span className="lb-t-k" aria-hidden="true">$</span>{line}{"\n"}</span>)}</pre>
        </div>
        <div className="lb-start-links">
          <a className="lb-btn" href="/get-started/">Get started <span aria-hidden="true" className="arrow"/></a>
          <a className="lb-link" href="/how-it-works/">How it works</a>
          <a className="lb-link" href={repo}>Source on GitHub <span aria-hidden="true" className="arrow arrow-diagonal"/></a>
        </div>
      </div>
    </div></section>
  </div>;
}
