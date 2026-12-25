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
ftx validate bolero/pattern.json --measurements m.json --fit bolero/fit_spec.json \\
  --out bolero/validation.json
> STATUS: CONVERGED

# draw it, with the name of every corner and edge
ftx preview bolero/pattern.json --validation bolero/validation.json --labels \\
  --out bolero/names.png
`;
const exportAll = `
ftx export all bolero/pattern.json --out bolero/files
> PASS: 183/183 checks
`;
const own = `
ftx measure init --label demo --stature 92cm --age-months 30 --out mine.json
ftx measure add mine.json --name chest --value 52cm

# ask what a bodice still needs
ftx measure ready mine.json --garment bodice
> MEASUREMENTS: NOT_READY for bodice
>   neck_base: Tape round the base of the neck where a T-shirt neckband sits:
>     over the C7 bump and the breastbone notch. Need ±0.5 cm; only a
>     size-chart guess (±1.5 cm).
>   ...
`;
const materialsDemo = `
# list the 449 built-in fabrics
ftx materials list

# one linen in full: its numbers, their source, and what nobody has measured
ftx materials show blackbird/FL9910

# follow heat through a sheet of cloth over time (run it inside the source repository)
ftx materials thermal-transient \\
  tests/fixtures/materials/synthetic-transient-exterior.json
`;
const commands = [
  ["Measure and draft", [
    ["ftx measure", "Keep a wearer’s measurements, ask which are still missing, read lengths from photographs and print calibration sheets."],
    ["ftx body", "Fit a body to the measurements and save it as a 3D model."],
    ["ftx draft", "Draft a bolero, trousers or a fez to the measurements or to a fitted body."],
    ["ftx trace", "Turn a scanned or drawn pattern sheet into pieces you can check and alter."],
    ["ftx import garmentcode", "Bring in evaluated panels from GarmentCode."],
  ]],
  ["Check and alter", [
    ["ftx validate", "Walk every seam and check every fit point on the flat pattern."],
    ["ftx preview", "Draw the pattern as a picture, failing seams in red. --labels adds the name of every corner and edge."],
    ["ftx alter", "Slash and spread, move a corner, true a seam, ease a sleeve cap or copy a curve."],
    ["ftx round", "Check, sew, draw and export in one go, each time in a new numbered folder."],
    ["ftx report", "Rebuild the report page from the saved rounds."],
  ]],
  ["Sew and look", [
    ["ftx place", "See the pieces wrapped round the body before anything is sewn."],
    ["ftx drape", "Sew one garment or a whole outfit onto the body and let it hang."],
    ["ftx render", "Draw six views of a finished drape. --shading legible brings out folds and hems."],
    ["ftx inspect-pixel", "Point at a spot in one of those views and get the piece and edge it belongs to."],
    ["ftx viewer", "Write a page that replays the sewing in 3D. --check-contact tests every recorded frame for crossings."],
    ["ftx outfit", "Put several finished garments on one body and draw them together."],
    ["ftx sim-points", "Say how far each fit point rose between the flat draft and the finished drape."],
    ["ftx qualify", "Sew it again on chests 20 mm smaller and larger."],
  ]],
  ["Print, cut and make", [
    ["ftx export", "Write tiled, copy-shop and projector PDFs, SVG, DXF, plotter, cutter, GarmentCode and embroidery files, and check each one."],
    ["ftx check", "Check a folder of exported files again."],
    ["ftx materials", "Look up 449 fabrics, allow for shrinkage in the wash, test stretch and warmth, and plan the cutting."],
    ["ftx knit", "Draft knitted panels, tubes, pullovers or drawn outlines to your gauge, and write machine files or hand-knitting charts."],
    ["ftx dye", "Plan a yarn dyed in colours along its length for a knit, and write the dye program."],
  ]],
] as const;

// An option inside a sentence is code, and never breaks at its hyphens.
const flags = (text: string) => text.split(/(--[a-z-]+)/).map((part, index) => index % 2 ? <code key={index}>{part}</code> : part);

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
        <div><p className="ft-step-label"><b>03</b><span>Check it flat: every seam measured against its partner, every fit point against the body. Then look at it.</span></p>
          <CodeBlock title="Check" code={check}/>
          <figure className="ft-figure ft-result"><img src="/about/first-pattern/names.webp" width="857" height="470" loading="lazy"
            alt="The bolero's back and right front as flat outlines. Seams that are sewn together share a colour, and every corner and edge carries its name."/>
            <figcaption>Part of <code>names.png</code>. Edges that are sewn together share a colour. The names are the ones <code>ftx alter</code> takes, so
              &ldquo;lengthen the front at the side&rdquo; becomes one command.</figcaption></figure></div>
        <div><p className="ft-step-label"><b>04</b><span>Write every file: tiled PDFs, copy-shop and projector sheets, SVG, DXF, HPGL, cutter and embroidery files.</span></p>
          <CodeBlock title="Export" code={exportAll}/>
          <figure className="ft-figure ft-result"><div className="ft-sheets">{[1, 2, 3, 4, 5, 6, 7].map(page =>
            <img key={page} src={`/about/first-pattern/a4-${page}.webp`} width="300" height="424" loading="lazy"
              alt={page === 1 ? "The first of seven printed A4 pages: two test squares, instructions and a map of the pages. The other six carry the sleeve, front and back." : ""}/>)}</div>
            <figcaption>The A4 file: seven pages. The first has the test squares and a map of how the others go together.</figcaption></figure></div>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Your own wearer</p><h2>Start from a tape measure.</h2></div>
      <div className="ft-stack">
        <div className="ft-prose"><p>Begin a measurements file with a nickname, a height and an age, then add each measurement you take.</p></div>
        <CodeBlock title="Measure" code={own}/>
        <div className="ft-prose"><p>Anything you have not measured is filled in from size charts, so you can draft straight away. Before you cut,
          {" "}<code>ftx measure ready</code> lists what to take, how to take it and how close it has to be.</p>
          <p><a className="ft-text-link" href="/measuring/">See what each garment needs →</a></p></div>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">In three dimensions</p><h2>Sew it in simulation.</h2></div>
      <div className="ft-stack">
        <figure className="ft-figure ft-result ft-sewing"><div>{["The five pieces laid flat, each named.", "The pieces lifted and curved, with lines joining the edges to be sewn.", "The finished red jacket on a child-sized form with its arms held out."].map((alt, index) =>
          <img key={alt} src={`/about/first-pattern/sew-${index + 1}.webp`} width="720" height="628" loading="lazy" alt={alt}/>)}</div>
          <figcaption>The same bolero cut, matched edge to edge and sewn on the body. <a className="ft-text-link" href="/sections/studies/#drape-room">Turn it round in the drape room</a></figcaption></figure>
        <div className="ft-prose"><p>Sewing needs a body. The installer fetches the body model, a 152 MB download, once:</p></div>
        <CodeBlock title="Body model · macOS and Linux" code={bodyModel}/>
        <CodeBlock title="Body model · Windows PowerShell" code={bodyModelWindows}/>
        <div className="ft-prose"><p>Then sew the bolero from our drape room yourself, on a 52 cm chest. If you keep the model somewhere else,
          point <code>FTX_ANNY_MODEL</code> at it, or <a href={repo + "/tree/main/tools/body-model"}>convert it yourself</a>.</p></div>
        <div className="ft-prose"><BoleroReplay chest={52} angle={35}/></div>
        <div className="ft-prose"><p>The output folder holds the report and <code>fold_viewer.html</code>, a single page that replays the
          fold in three dimensions.</p></div>
      </div>
    </div></section>

    <section className="ft-block" id="materials-cli"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Fabric</p><h2>Look up a cloth, and test how warm it is.</h2>
        <p>Every number names its source.</p></div>
      <div className="ft-stack">
        <div className="ft-prose"><p>There are 449 fabrics built in: linen, muslin, silk, knits, leather, denim before and after washing. The heat example&rsquo;s
          input file is in the <a href={repo}>source repository</a>.</p></div>
        <CodeBlock title="Fabrics and heat" code={materialsDemo}/>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Reference</p><h2>The commands.</h2>
        <p>Each prints plain text, or JSON with <code>--json</code>. <code>ftx help draft</code> shows one command&rsquo;s options, and
          a misspelt one comes back with the nearest correct spelling.</p></div>
      <div className="ft-stack ft-commands">{commands.map(([group, items]) => <div key={group}><h3>{group}</h3>
        <dl className="ft-rows">{items.map(([name, text]) => <div key={name}><dt><code>{name}</code></dt><dd>{flags(text)}</dd></div>)}</dl></div>)}</div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-next">
      <a href="/how-it-works/"><span className="mono">Read</span><strong>How it works</strong>
        <span>The body model, the cloth solver, and a sleeve fitted by eye.</span></a>
      <a href={repo}><span className="mono">Source</span><strong>GitHub</strong>
        <span>The code, the design plan and the licence.</span></a>
    </div></section>
  </SitePage>;
}
