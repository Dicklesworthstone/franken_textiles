import type { Metadata } from "next";
import SitePage from "../../components/site/SitePage";
import BoleroReplay from "../../components/BoleroReplay";
import CodeBlock from "../../components/site/CodeBlock";
import { install, repo, workbenches } from "../../components/site/links";

export const metadata: Metadata = {
  title: "Get started · FrankenTextiles",
  description: "Open a FrankenTextiles workbench in your browser with nothing to install, or install the ftx command-line tool with one line and draft, check and export a first sewing pattern.",
  alternates: { canonical: "/get-started/" },
};

const thumbs = ["drafting.webp", "trace-review.webp", "material-rig.webp", "photo-example-sleeve.jpg", "knit-workbench.webp"];

const unix = `
${install.unix}
`;
const windows = `
${install.windows}
`;
const build = `
git clone ${repo}
cd franken_textiles
cargo build --release -p ftx-cli
export PATH="$PWD/target/release:$PATH"
`;
const bodyModel = `
${install.bodyModel}
`;
const bodyModelWindows = `
${install.windowsBodyModel}
`;
const draft = `
# reference measurements for a synthetic 92 cm wearer, from population data
ftx measure reference --stature-mm 920 --age-months 30 --out m.json

# draft the bolero to those measurements
ftx draft zouave_bolero --measurements m.json --out bolero
`;
const check = `
ftx validate bolero/pattern.json --measurements m.json --fit bolero/fit_spec.json
> STATUS: CONVERGED

# draw it, with the name of every corner and edge
ftx preview bolero/pattern.json --labels --out bolero/names.png
`;
const exportAll = `
ftx export all bolero/pattern.json --out bolero/files
> PASS: 183/183 checks
`;
const own = `
ftx measure init --label demo --stature 92cm --age-months 30 --out mine.json
ftx measure add mine.json --name chest --value 52cm
`;
const materialsDemo = `
# list the 449 built-in fabrics, each with its source
ftx materials list --json

# follow heat through a sheet of cloth over time (run it inside the source repository)
ftx materials thermal-transient \\
  tests/fixtures/materials/synthetic-transient-exterior.json
`;
const commands = [
  ["ftx draft", "Draft a bolero, trousers or a fez to measurements or a fitted Anny body."],
  ["ftx validate", "Walk every seam and check every fit point on the flat pattern."],
  ["ftx preview", "Draw a pattern as a picture, failing seams in red; --labels names every corner and edge that ftx alter takes. Every round also writes one."],
  ["ftx alter", "Slash and spread, move a vertex, true a seam, ease a sleeve cap, or transfer a curve."],
  ["ftx import garmentcode", "Convert evaluated GarmentCode panels (with explicit circular-arc tolerances) to native pattern.json."],
  ["ftx trace", "Trace a PNG, JPEG or WebP pattern sheet in pure Rust, or trace again from a mask you painted over; pair with ftx annotate, scale-fit and audit."],
  ["ftx body", "Fit the Anny 0.6.1 body model to tape measurements or multi-frame reports (supports --skinning lbs|dqs)."],
  ["ftx place", "Preview wrapped and pre-sewn starting placements as stills in seconds, without running the solver."],
  ["ftx drape", "Sew a pattern or multi-garment outfit with IPC contact, friction, --time-subdivision and --hands knuckle."],
  ["ftx render", "Draw a finished drape's six stills. --shading legible adds a second set shaded for reading folds and hems."],
  ["ftx inspect-pixel", "Map any rendered PNG pixel deterministically back to its physical panel and nearest flat pattern edge."],
  ["ftx viewer", "Build an offline 3D fold-up HTML page or audit every recorded frame with --check-contact."],
  ["ftx outfit", "Put several finished drapes on one body and draw four stills and a report."],
  ["ftx sim-points", "Say how far each fit point rose between the flat draft and the finished drape."],
  ["ftx qualify", "Run three chest qualification bands (−20 / 0 / +20 mm) around a fitted torso collider."],
  ["ftx export", "Write tiled PDFs, copy-shop & projector PDFs, SVG, DXF, HPGL, cutter, GarmentCode and DST + 51 check rules."],
  ["ftx check", "Run the acceptance checks again on a folder of exported files."],
  ["ftx round", "Run the measurement gate, flat checks, drape/stills and exports in one immutable numbered directory."],
  ["ftx report", "Rebuild a workspace's report page from its saved rounds."],
  ["ftx measure", "Manage measurements, generate ChArUco sheets, calibrate lenses, scale photos and fit bodies from frames."],
  ["ftx materials / ftx-materials", "Inspect 449 sourced fabrics, apply wash shrinkage, run thermal/strip/cylinder physics and plan production."],
  ["ftx knit", "Draft knitted panels, tubes, pullovers or drawn outlines to a gauge, check them on a machine model, and write Knitout, Kniterate, AYAB or hand-knitting charts."],
  ["ftx dye", "Plan length-wise yarn dyeing for a knit and write the dye program, for dip baths or piezo heads."],
] as const;

export default function GetStarted() {
  return <SitePage>
    <section className="ft-hero"><div className="wrap ft-hero-grid">
      <div><p className="kicker">Get started</p>
        <h1>Open a workbench, or <em>install the tool</em>.</h1></div>
      <div><p className="ft-lead">The workbenches run in your browser and need nothing installed. The command-line tool runs the same Rust code
        on your own machine and writes every file a sewist, a copy shop or a cutting service asks for.</p>
        <div className="ft-hero-actions"><a className="primary" href="#workbenches">In your browser <span aria-hidden="true" className="arrow"/></a>
          <a className="ft-text-link" href="#command-line">On the command line <span aria-hidden="true" className="arrow"/></a></div></div>
    </div></section>
    <div className="ft-tape" aria-hidden="true"/>

    <section className="ft-block" id="workbenches"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Nothing to install</p><h2>Five workbenches.</h2>
        <p>Each opens with a working example. Open your own files when you are ready. They stay on your device.</p></div>
      <ul className="ft-shelf">{workbenches.map((item, index) => <li key={item.href} data-reveal><a href={item.href}>
        <img src={`/workbench/atelier-assets/${thumbs[index]}`} alt="" width="112" height="84" loading="lazy"/>
        <span><strong>{item.label}</strong><small>{item.note}</small></span></a></li>)}</ul>
    </div></section>

    <section className="ft-block" id="command-line"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Command line</p><h2>A first pattern in four steps.</h2>
        <p>One line installs <code>ftx</code> on macOS, Linux or Windows. Each release is signed, and the installer checks every download before it installs it.</p></div>
      <div className="ft-stack">
        <div><p className="ft-step-label"><b>01</b><span>Install the tool.</span></p>
          <div className="ft-stack">
            <CodeBlock title="macOS and Linux" code={unix}/>
            <CodeBlock title="Windows · PowerShell" code={windows}/>
            <details className="ft-more"><summary>Build it from source instead</summary>
              <p>You need Git and Rust. The repository pins its own Rust version, and <code>rustup</code> fetches it on the first build.</p>
              <CodeBlock title="Build" code={build}/></details>
          </div></div>
        <div><p className="ft-step-label"><b>02</b><span>Draft a bolero from synthetic reference measurements.</span></p>
          <CodeBlock title="Draft" code={draft}/></div>
        <div><p className="ft-step-label"><b>03</b><span>Check it flat: every seam walked, every fit point compared with the body. Then look at it, with every corner and edge named for the alteration commands.</span></p>
          <CodeBlock title="Check" code={check}/></div>
        <div><p className="ft-step-label"><b>04</b><span>Write every file: tiled PDFs, copy-shop and projector sheets, SVG, DXF, HPGL, cutter and embroidery files.</span></p>
          <CodeBlock title="Export" code={exportAll}/></div>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Your own wearer</p><h2>Start from a tape measure.</h2></div>
      <div className="ft-stack">
        <div className="ft-prose"><p>Begin a measurements file with a nickname, a height and an age, then add each measurement you take.</p></div>
        <CodeBlock title="Measure" code={own}/>
        <div className="ft-prose"><p>The flat check tells you exactly what each fit point needs: with only a height it answers
          {" "}<code>STATUS: BLOCKED</code> and names the measurements to take. Add them and run it again.</p>
          <p><a className="ft-text-link" href="/measuring/">See what each garment needs, and watch the measurement gate decide →</a></p></div>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">In three dimensions</p><h2>Sew it in simulation.</h2></div>
      <div className="ft-stack">
        <div className="ft-prose"><p>Sewing needs a body. The installer fetches the body model, a 152 MB download, once:</p></div>
        <CodeBlock title="Body model · macOS and Linux" code={bodyModel}/>
        <CodeBlock title="Body model · Windows PowerShell" code={bodyModelWindows}/>
        <div className="ft-prose"><p>Then replay the gallery’s five-piece bolero on its 52 cm chest form, from the gallery cut and its
          checked starting placements. If you keep the model somewhere else, point <code>FTX_ANNY_MODEL</code> at it, or
          {" "}<a href={repo + "/tree/main/tools/body-model"}>convert it yourself</a>.</p></div>
        <div className="ft-prose"><BoleroReplay chest={52} angle={35}/></div>
        <div className="ft-prose"><p>The output folder holds the report and <code>fold_viewer.html</code>, a single page that replays the
          fold in three dimensions.</p></div>
      </div>
    </div></section>

    <section className="ft-block" id="materials-cli"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Materials &amp; heat</p><h2>Inspect fabrics and run thermal studies.</h2>
        <p>Every record carries its source and its original observations.</p></div>
      <div className="ft-stack">
        <div className="ft-prose"><p>Browse the 449 built-in records (linen, muslin, habotai silk, 33 Sperl 2022 knits, 10 Wang 2011 specimens, bovine leather groups and laundered denim pairs), or run the transient heat example, whose input file is in the <a href={repo}>source repository</a>.</p></div>
        <CodeBlock title="Sourced textile catalog & transient heat" code={materialsDemo}/>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Reference</p><h2>The commands.</h2>
        <p>Each prints plain text, or a stable JSON envelope with <code>--json</code>. Run <code>ftx --help</code> or <code>ftx-materials --help</code> for every option, and <code>ftx help draft</code> for one command&rsquo;s. A misspelt option comes back with the nearest correct spelling.</p></div>
      <dl className="ft-rows">{commands.map(([name, text]) => <div key={name}><dt><code>{name}</code></dt><dd>{text}</dd></div>)}</dl>
    </div></section>

    <section className="ft-block"><div className="wrap ft-next">
      <a href="/how-it-works/"><span className="mono">Read</span><strong>How it works</strong>
        <span>The body model, the cloth solver, and a sleeve fitted by eye.</span></a>
      <a href={repo}><span className="mono">Source</span><strong>GitHub</strong>
        <span>The code, the design plan and the licence.</span></a>
    </div></section>
  </SitePage>;
}
