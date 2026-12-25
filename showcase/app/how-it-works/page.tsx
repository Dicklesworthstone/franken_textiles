import type { Metadata } from "next";
import CodeBlock from "../../components/site/CodeBlock";
import SitePage from "../../components/site/SitePage";
import { Claims, Deliverables, Pipeline, PlatformCapabilities } from "../../components/site/Story";
import { repo } from "../../components/site/links";

export const metadata: Metadata = {
  title: "How it works · FrankenTextiles",
  description: "From a few tape measurements to a fitted body, a checked pattern, a simulated sewing and files you can print and cut, with three real mistakes found and fixed along the way.",
  alternates: { canonical: "/how-it-works/" },
};

// Figures below are taken from the repository README (2026-12-09) and FEATURE_PARITY.md. Update them together.
const gates = [
  ["Body", "The body stays within 0.05 mm of the original Anny model, and tape fitting recovers known measurements within 3 mm.", "Passed · 7/7 strict chart fits", "passed"],
  ["Drape", "The solver gives the calculated answer wherever there is one, and drafted garments settle on fitted toddler bodies without passing through the body or themselves.", "Passed · 6/6 fitted known-answer tests", "passed"],
  ["Patterns and files", "Drafting, seam checks and every export are tested against the recorded results of the tool they replace.", "Passed", "passed"],
  ["Browser", "The browser build matches the reference on all 25 cases and drapes garments bit for bit like the command line.", "Passed · 25/25 cases", "passed"],
] as const;

// The figures in /about/anny-bodies.svg, left to right (`ftx body`, Anny 0.6.1).
const bodies = [["2½ years", "90 cm"], ["6 years", "116 cm"], ["30 years", "176 cm"], ["30 years", "163 cm"]] as const;

const inspectCmd = `# trace a pixel on the rendered front still back to pattern.json
ftx inspect-pixel work/rounds/000 --view front --pixel 597,415 --json
> hit.instance = "sleeve.L"  hit.nearest_edge = "hem"

# re-run the 335 mm cut with opt-in knuckle contact and audit every frame
ftx round work --pattern shorter/pattern.json --stills --self-contact-mm 2 --hands knuckle
ftx viewer work/rounds/001/sim --check-contact --json`;

// Run with the bolero from /get-started/ (ftx at 79b04160); the printed lines are copied from that run.
const flatCmd = `# make the front's side seam 20 mm too long, on purpose
ftx alter move bolero/pattern.json --piece front --vertex side_hem --dy -20 --out long.json

# a round checks it flat and draws it; failing seams are red
ftx round work --pattern long.json --measurements m.json --fit bolero/fit_spec.json
>   - front.R/side is 20.0 mm too long for the declared ratio 1.000
> ROUND STATUS: NOT_CONVERGED (flat: NOT_CONVERGED; ...)
> preview: work/rounds/000/preview.png

# name every corner and edge that the alteration commands take
ftx preview long.json --labels --validation work/rounds/000/validation.json --out names.png

# move the named corner back up and check again
ftx alter move long.json --piece front --vertex side_hem --dy 20 --out fixed.json
ftx round work --pattern fixed.json --measurements m.json --fit bolero/fit_spec.json
> ROUND STATUS: CONVERGED (flat: CONVERGED; ...)`;

const crates = [
  ["ftx-core", "Units, deterministic maths, curves, polygons, schemas and structured refusals."],
  ["ftx-pattern", "The pattern model, validation, alteration, drafting and the sourced material catalogue."],
  ["ftx-body", "The Anny body model, tape-style measuring, fitting and poses."],
  ["ftx-measure", "The measurement catalogue, priors, fusion, readiness, photo scale and photogrammetry."],
  ["ftx-drape", "The garment scene, the contact cloth solver, heat and moisture transport, metrics and flags."],
  ["ftx-export", "SVG, PDF, DXF, HPGL, cutter files, GarmentCode, DST, cutting and sewing planners, acceptance checks."],
  ["ftx-trace", "Tracing pattern sheets, printable calibration sheets and image decoders."],
  ["ftx-cli", "The ftx and ftx-materials command-line tools."],
  ["ftx-wasm", "Browser bindings for the workbenches."],
  ["ftx-conformance", "Reference, known-answer, property and determinism tests."],
] as const;

const faq = [
  ["What does a passing result tell me?", "That the pattern is consistent, meets its fit targets on the flat, and sews together on the fitted body without a warning flag."],
  ["Why simulate before cutting?", "To catch the failures that waste cloth: seams of different lengths, a sleeve cap too short for its armhole, trousers that slide down because the elastic is too long. Find them before the scissors come out."],
  ["Why the Anny body model?", "It covers newborn to elderly, and its code and assets are licensed for any use (Apache 2.0 and CC0). The better-known alternatives are restricted to non-commercial use or cover infants only."],
  ["Why does it run on the processor and not the graphics card?", "A garment is a few thousand points, so exact contact, friction and the same answer on every machine win over raw throughput. A processor-based solver also runs unchanged in your browser."],
  ["Why Rust?", "It gives a solver that returns the same result on every machine, a single program to install, and a browser build with nothing else to download. The earlier Python version remains the reference each ported part is checked against."],
  ["What does it cost?", "Nothing. The source is public under the MIT licence with an added rider; read the licence file for the terms."],
] as const;

export default function HowItWorks() {
  return <SitePage>
    <section className="ft-hero"><div className="wrap ft-hero-grid">
      <div><p className="kicker">How it works</p>
        <h1>From a tape measure to <em>cut cloth</em>.</h1></div>
      <div><p className="ft-lead">Give it the wearer&rsquo;s measurements. FrankenTextiles fits a body to them, drafts the pieces,
        sews them in simulation and writes the files you cut from. When something is wrong, you see it on the screen
        and not in the cloth.</p>
        <div className="ft-hero-actions"><a className="primary" href="/get-started/">Get started <span aria-hidden="true" className="arrow"/></a>
          <a className="ft-text-link" href="/sections/studies/#drape-room">See a garment sewn <span aria-hidden="true" className="arrow"/></a></div></div>
    </div></section>
    <div className="ft-tape" aria-hidden="true"/>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Why it exists</p><h2>A drawing is not a pattern.</h2></div>
      <div className="ft-prose">
        <p>An image model will happily draw a convincing pattern sheet for a child’s costume. The pieces look right, the labels look right,
          and the dimensions are printed neatly beside each edge. Then someone measures it.</p>
        <div className="ft-audit">
          <div data-reveal><strong>8%</strong><span>difference in length between two side seams that have to be sewn to each other</span></div>
          <div data-reveal><strong>57%</strong><span>largest contradiction between dimensions printed on the same sheet</span></div>
          <div data-reveal><strong>Too short</strong><span>a sleeve cap shorter than its armhole, which cannot be set in</span></div>
        </div>
        <p>A real pattern is checked as geometry, then on a body, before anyone cuts cloth. FrankenTextiles does both: it
          measures every seam against its partner, then sews the pieces onto a full body and tells you whether the elastic
          holds.</p>
        <p><a className="ft-text-link" href="/altering/">Alter a pattern in the browser and watch every check run again →</a></p>
      </div>
    </div></section>

    <Pipeline more={false}/>

    <section className="ft-block" id="body"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">The body</p><h2>A body, not a dress form.</h2>
        <p>The usual wearer is a small child, and a child is not a scaled-down adult.</p></div>
      <div className="ft-prose">
        <p>The body comes from <a href="https://github.com/naver/anny">Anny</a>, a parametric model from NAVER LABS Europe that covers newborn to
          elderly, with height for age calibrated to World Health Organization data. FrankenTextiles ports its forward model to Rust and matches
          the original on sixteen reference bodies.</p>
        <figure className="ft-figure ft-bodies" data-reveal><img src="/about/anny-bodies.svg" width="3954" height="1838" loading="lazy"
          alt="Outlines of four figures side by side on one floor line, arms held out: a toddler, a child, a man and a woman. A rust line crosses each at chest, waist and hip."/>
          <ul>{bodies.map(([who, height]) => <li key={height}>{who}<span>{height}</span></li>)}</ul>
          <figcaption>Four bodies from the model, drawn to one scale, with the tape at chest, waist and hip. The toddler&rsquo;s head is
            46 cm round on a body 90 cm tall; the woman&rsquo;s is 53 cm on one of 163 cm. No real person is shown.</figcaption></figure>
        <p>It is fitted from age, sex and height alone, from weight, or from any of <strong>21 tape measurements</strong>: chest, waist, hip, thigh,
          arm length, back length and more. A girth is read the way a tape reads it, bridging hollows instead of following them.</p>
        <p>Every value says where it came from: measured on the wearer, or read off the fitted body. Each measurement
          you add pulls the body closer to the wearer: on the 92 cm reference toddler, height alone leaves chest, waist and hip
          62 to 75 mm short, and the tape closes that gap.</p>
        <p><a className="ft-text-link" href="/fitting/">Watch the body change as the fit is told more of the tape →</a></p>
        <p><a className="ft-text-link" href="/measuring/">Measure in the browser: which measurements, from a tape or a photo, and when they are enough →</a></p>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">The drape</p><h2>Sewn together, on that body.</h2>
        <p>The pieces leave the pattern board, wrap around the figure, join at their seams and settle under gravity.</p></div>
      <div className="ft-prose">
        <p>The cloth has its real thickness, stretches differently along and across its grain, and touches the body and itself without passing
          through. Seams are joined exactly. That lets the simulation answer the questions a sewist would ask.</p>
        <div className="ft-questions">
          <div data-reveal><h3>Does the elastic hold?</h3><p>A waistband is judged by the elastic’s grip on the body against the garment’s weight.
            On the trousers, an elastic no longer than the waist holds and one 20% longer does not, and the report says so.</p></div>
          <div data-reveal><h3>Is it tight?</h3><p>Body and cloth keep their true sizes, so the room between them can be read in millimetres, and so can the
            stretch in every part of the cloth.</p></div>
          <div data-reveal><h3>Has it settled?</h3><p>The cloth must hang nearly still for three steps in a row. If it does not, the result says so.</p></div>
        </div>
        <div className="ft-fitting-wide ft-portraits">
          <figure><img src="/media/home/bolero.webp" width="960" height="1200" loading="lazy"
            alt="A red cropped jacket with long sleeves on a child-sized tailor's form."/>
            <figcaption><strong>Zouave bolero</strong>Five pieces, sewn and hung. <a href="/sections/studies/#drape-room">Turn it round</a></figcaption></figure>
          <figure><img src="/media/home/trousers.webp" width="960" height="1200" loading="lazy"
            alt="Full blue trousers gathered at the waist and below the knee on a child-sized form."/>
            <figcaption><strong>Gathered trousers</strong>Seven pieces, held up by elastic. <a href="/studies/trousers/">Bend the knees</a></figcaption></figure>
        </div>
        <p>On a body fitted to fifteen tape measurements, the trousers&rsquo; waistband and cuffs ended within 7 mm of where they
          were drafted to sit. On a body fitted to height alone, the same trousers slid 63 mm down.</p>
        <p>Where the correct answer is known from physics, the solver is tested against it: a ring of cloth on a cylinder holds below a
          calculated load and slides above it, and a hanging strip bends within 1.5% of the exact curve. The same garment gives the same
          result, bit for bit, on the command line and in a browser.</p>
      </div>
    </div></section>

    <section id="flat-check" className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Fixed on the flat</p><h2>When a seam is too long.</h2>
        <p>A bolero with the front&rsquo;s side seam made 20 mm too long on purpose.</p></div>
      <div className="ft-prose">
        <div className="ft-fitting-stack">
          <figure>
            <a href="/fittings/flat-check-labels.png"><img src="/fittings/flat-check-labels.webp" width="857" height="460" loading="lazy"
              alt="The bolero back and right front drawn flat. Both side seams are red. Every corner carries its name in dark red, such as side_hem at the foot of each side seam, and every edge its name in blue."/></a>
            <figcaption><strong>First round · the side seams do not match</strong>The side seams that failed are red. With labels, every
              corner and edge carries the name the alteration commands take, drawn in capitals: the front&rsquo;s side seam
              ends at <code>side_hem</code>.</figcaption>
          </figure>
          <figure>
            <a href="/fittings/flat-check-repaired.png"><img src="/fittings/flat-check-repaired.webp" width="857" height="460" loading="lazy"
              alt="The same two pieces after the repair. Both side seams are now green, the shoulders pink and the armholes yellow and blue, and nothing is red."/></a>
            <figcaption><strong>Second round · every seam matches</strong><code>side_hem</code> moved 20 mm back up. Edges that are sewn
              together share a colour, and nothing is red.</figcaption>
          </figure>
        </div>
        <p>Every round checks the flat pattern before anything is sewn: it walks each seam, compares the two sides and
          draws <code>preview.png</code> with any failing seam in red. Here the front&rsquo;s side seam measured 123.5 mm
          against the back&rsquo;s 103.5 mm. <code>ftx preview --labels</code> names every corner and edge, so the fix is
          one command: move <code>side_hem</code> on the front up 20 mm. The next round passes.</p>
        <CodeBlock title="Check flat, look, alter, check again" code={flatCmd}/>
        <div className="ft-hero-actions"><a className="ft-text-link" href="/altering/">Try alterations in your browser
          <span aria-hidden="true" className="arrow"/></a>
          <a className="ft-text-link" href="/get-started/#command-line">Make this bolero first <span aria-hidden="true" className="arrow"/></a></div>
      </div>
    </div></section>

    <section id="visual-fitting" className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Fixed by looking</p><h2>Let the hands show.</h2>
        <p>Two cuts of one bolero on the same synthetic child, and one change to the flat pattern.</p></div>
      <div className="ft-prose">
        <div className="ft-fitting-pair">
          <figure>
            <img src="/fittings/sleeve-385.webp" width="744" height="1199" loading="lazy"
              alt="A jacket sleeve on a child's arm, seen from the front. The cuff passes through the hand, with the thumb and fingers showing through the cloth."/>
            <figcaption><strong>First cut · 385 mm</strong>The cuff runs through the hand. The solver catches cloth
              inside the body, stops, and keeps this frame so you can see exactly where.</figcaption>
          </figure>
          <figure>
            <img src="/fittings/sleeve-335.webp" width="744" height="1199" loading="lazy"
              alt="The same sleeve from the same camera, 50 mm shorter. It ends at the wrist and the whole hand is clear of it."/>
            <figcaption><strong>Second cut · 335 mm</strong>The cuff stops at the wrist. The drape finishes and stays
              clear of the whole body, hand included, on every recorded frame.</figcaption>
          </figure>
          <figure>
            <img src="/fittings/sleeve-outlines.svg" width="521" height="726" loading="lazy"
              alt="The left sleeve of both cuts laid one over the other. The second is 50 millimetres shorter at the cuff."/>
            <figcaption><strong>The change</strong>The same sleeve piece, 50 mm shorter at the cuff. Dashed: the first cut.</figcaption>
          </figure>
        </div>
        <p>Pick a point on the cuff and it traces straight back to the <code>hem</code> edge of the
          <code>sleeve</code> piece. That is how an assistant knows which line of the flat pattern to move.
          Same body, same camera: only the pattern changed.</p>
        <CodeBlock title="From a point in the picture to an edge of the pattern" code={inspectCmd}/>
        <div className="ft-hero-actions"><a className="ft-text-link" href="/fittings/bolero-revision-A4.pdf" download>
          Print the revised A4 pattern <span aria-hidden="true" className="arrow"/></a>
          <a className="ft-text-link" href={repo+"/blob/main/.agents/skills/visual-pattern-fitting/SKILL.md"}>
          Reproduce the fitting <span aria-hidden="true" className="arrow"/></a></div>
        <h3 id="full-hand-bolero">A 355 mm sleeve, checked against the whole hand</h3>
        <p>A longer sleeve with a wider cuff, on the same 92 cm figure. The 3D replay runs from the flat pieces through
          the sewing to the finished hang, and in all 49 frames the cloth stays clear of the body, hands included, and of
          itself.</p>
        <div className="ft-visual-frame"><img src="/fittings/bolero-full-hand-views.webp" width="1941" height="900"
          loading="lazy" alt="Three-quarter and side views of the simulated bolero on a tailor's form, showing where the cuffs end at the hands."/></div>
        <div className="ft-hero-actions">
          <a className="primary" href="/fittings/bolero-full-hand-replay.html">Replay the cut in 3D</a>
          <a className="ft-text-link" href="/workbench/?sample=full-hand-bolero">Open this draft in Pattern Workbench</a>
          <a className="ft-text-link" href="/fittings/bolero-full-hand-A4.pdf" download>Download this full-scale A4 pattern</a>
        </div>
      </div>
    </div></section>

    <section id="raised-arm-start" className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Fixed before sewing</p><h2>When the sleeves cross.</h2>
        <p>One bolero on a 54 cm chest, with both arms raised to 90°.</p></div>
      <div className="ft-prose">
        <div className="ft-fitting-wide">
          <figure>
            <img src="/fittings/raised-start-refused.webp" width="1200" height="600" loading="lazy"
              alt="The bolero from behind with both arms raised, as placed before sewing. A yellow patch at the right armhole marks where the sleeve crosses the back."/>
            <figcaption><strong>First start · caught</strong>The pieces as placed before sewing. Yellow: the
              right sleeve crossing the back at the armhole.</figcaption>
          </figure>
          <figure>
            <img src="/fittings/raised-start-revised.webp" width="1200" height="600" loading="lazy"
              alt="The bolero from behind with both arms raised after sewing and hanging, with folds below the collar where the raised arms pull the back up."/>
            <figcaption><strong>Pieces started 25 mm further · sewn</strong>The same cut, started further
              along each piece&rsquo;s axis, sewn and hung with the arms up.</figcaption>
          </figure>
        </div>
        <p>The solver spotted the right sleeve crossing the back panel before a single stitch, and marked it. One pixel on the back led straight to the right armhole in the flat pattern. Starting the five pieces 25 mm further along their axes cleared the sleeves, with every cutting line left where it was.</p>
        <p>The revised drape passes its contact checks with no warnings, and shows the hems riding up 24 to 31 mm with the arms raised.</p>
        <div className="ft-hero-actions"><a className="ft-text-link" href="/patterns/bolero.pdf" download>Print this bolero at actual size</a>
          <a className="ft-text-link" href="/exhibits/poses/bolero-start.json" download>Download the revised placements</a>
          <a className="ft-text-link" href="/sections/studies/?chest=54&arm=90&surface=cloth#drape-room">Turn the raised-arm bolero</a></div>
      </div>
    </div></section>

    <Deliverables/>

    <PlatformCapabilities/>

    <Claims/>

    <section className="ft-block" id="status"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Tested</p><h2>Checked at every layer.</h2>
        <p>Every ported part is matched against its reference, and the solver against physics wherever the answer is known.</p></div>
      <div>
        <dl className="ft-rows">{gates.map(([name, text, status, state]) => <div key={name}>
          <dt>{name}</dt><dd>{text}<br/><span className="ft-status" data-state={state}>{status}</span></dd></div>)}</dl>
        <div className="ft-prose" style={{marginTop:24}}>
          <p>In a desktop browser on an Apple M5 Ultra, the bolero sews and settles in a median of
            {" "}<strong>16.7 s</strong>, the trousers in <strong>46 s</strong>.</p>
        </div>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">For developers</p><h2>One engine, everywhere.</h2></div>
      <div>
        <div className="ft-prose"><p>The command line and the browser run the same ten Rust crates, with no unsafe code and
          nothing else to install: no Python, no PyTorch, no C or C++ libraries. <a href={repo}>Read the source</a></p></div>
        <div className="ft-faq"><details><summary>What each crate does</summary>
          <dl className="ft-rows">{crates.map(([name, text]) => <div key={name}><dt><code>{name}</code></dt><dd>{text}</dd></div>)}</dl></details></div>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Privacy</p><h2>Private by design.</h2></div>
      <div className="ft-prose">
        <p>Everything runs on your own device, and the workbenches upload nothing. Because the usual wearer is a young child, every
          example uses a synthetic body or a reference wearer built from published population data.</p>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Questions</p><h2>Asked often.</h2></div>
      <div className="ft-faq">{faq.map(([question, answer]) => <details key={question}><summary>{question}</summary><p>{answer}</p></details>)}</div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-next">
      <a href="/get-started/"><span className="mono">Next</span><strong>Get started</strong>
        <span>Open a workbench in your browser, or build the command-line tool and draft a first pattern.</span></a>
      <a href="/sections/studies/#drape-room"><span className="mono">Or look around</span><strong>The exhibition</strong>
        <span>Sew a bolero onto a fitted body, pose a sundress, and pull cloth on the bias.</span></a>
    </div></section>
  </SitePage>;
}
