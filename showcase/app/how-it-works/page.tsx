import type { Metadata } from "next";
import CodeBlock from "../../components/site/CodeBlock";
import SitePage from "../../components/site/SitePage";
import { Claims, Deliverables, Pipeline, PlatformCapabilities } from "../../components/site/Story";
import { repo } from "../../components/site/links";

export const metadata: Metadata = {
  title: "How it works · FrankenTextiles",
  description: "Trace a simulated bolero cuff back to its flat edge, replay a revised cut on an Anny body with full hand contact, and print the matching sewing pattern.",
  alternates: { canonical: "/how-it-works/" },
};

// Figures and statuses below are taken from the repository README (2026-11-19) and FEATURE_PARITY.md. Update them together.
const gates = [
  ["G1 · Body", "The Rust Anny 0.6.1 forward model stays within 0.05 mm of upstream PyTorch (matching to 1e-14 m), and tape fitting recovers synthetic targets within 3 mm.", "Passed 12 October 2026 · 7/7 strict chart fit passing", "passed"],
  ["G2 · Drape", "Closed-form known-answer tests pass, and drafted garments settle on fitted toddler bodies within budget with body and 2 mm cloth self-contact.", "Historical pass · 6/6 fitted KATs passing · full-body replay & physical fit open", "open"],
  ["G3 · Port", "Patterns, validation, drafting and exports pass their oracle fixtures, and a complete numbered round runs through the ftx CLI.", "Passed 13 October 2026", "passed"],
  ["G4 · Browser", "The WebAssembly build matches the reference on all 25 oracle cases and drapes garments bit-identically to the command line.", "Historical pass · 4.4 MiB gz staged bundle · broader browser qualification open", "open"],
  ["G5 · Gauntlet", "A convergent multi-round audit of parity, physics, benchmarks and surface completeness before version 1.0.", "Required before version 1.0", "open"],
] as const;

const dagLayers = [
  ["Layer 0 · Core", ["ftx-core"]],
  ["Layer 1 · Domain", ["ftx-pattern", "ftx-body", "ftx-measure"]],
  ["Layer 2 · Solvers & I/O", ["ftx-drape", "ftx-export", "ftx-trace"]],
  ["Layer 3 · Surfaces", ["ftx-cli", "ftx-wasm", "ftx-conformance"]],
] as const;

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
  ["Does a passing result mean the garment fits?", "No. It means the pattern is consistent, meets its fit targets on the flat, and sews together on the fitted body without a warning flag. Make a muslin."],
  ["Why a simulation at all, if only a muslin proves fit?", "It catches the failures that waste cloth: seams of different lengths, a sleeve cap that cannot be set in, trousers that slide down because the elastic is too long. Those are cheaper to find before cutting."],
  ["Why the Anny body model?", "It covers newborn to elderly, and its code and assets are licensed for any use (Apache 2.0 and CC0). The better-known alternatives are restricted to non-commercial use or cover infants only."],
  ["Why does it run on the processor and not the graphics card?", "A garment here is a few thousand points. Getting contact and friction right, and getting the same answer every time, matters more than raw speed. A processor-based solver also runs unchanged in a browser."],
  ["Why Rust?", "It gives a solver that returns the same result on every machine, a single program to install, and a browser build with nothing else to download. The earlier Python version remains the reference each ported part is checked against."],
  ["What does it cost?", "Nothing. The source is public under the MIT licence with an added rider; read the licence file for the terms."],
] as const;

export default function HowItWorks() {
  return <SitePage>
    <section className="ft-hero"><div className="wrap ft-hero-grid">
      <div><p className="kicker">How it works</p>
        <h1>From a tape measure to <em>cut cloth</em>.</h1></div>
      <div><p className="ft-lead">A sewist sets the brief. A vision-capable agent inspects the dressed body, edits the flat
        pattern and tries another cut. FrankenTextiles sews each version in simulation and keeps the views, seam checks
        and files that let you decide what to make.</p>
        <div className="ft-hero-actions"><a className="primary" href="/get-started/">Get started <span aria-hidden="true" className="arrow"/></a>
          <a className="ft-text-link" href="/sections/studies/#drape-room">See a garment sewn <span aria-hidden="true" className="arrow"/></a></div></div>
    </div></section>
    <div className="ft-tape" aria-hidden="true"/>

    <section id="visual-fitting" className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">A visual fitting</p><h2>Let the hands show.</h2>
        <p>Two cuts of one bolero on the same synthetic child, and one change to the flat pattern.</p></div>
      <div className="ft-prose">
        <div className="ft-fitting-pair">
          <figure>
            <img src="/fittings/sleeve-385.webp" width="744" height="1199" loading="lazy"
              alt="A jacket sleeve on a child's arm, seen from the front. The cuff passes through the hand, with the thumb and fingers showing through the cloth."/>
            <figcaption><strong>First cut · 385 mm</strong>The cuff runs through the hand. The solver does not draw cloth
              inside a body, so it refuses this drape and keeps the state it refused: this one.</figcaption>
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
        <p>A point on the cuff in the first picture traces back to the <code>hem</code> edge of the
          <code>sleeve</code> piece in the pattern. That is how an assistant knows which line of the flat pattern to
          move. Both pictures use the same body and the same camera; only the pattern changed.</p>
        <CodeBlock title="Pixel-to-pattern inspection and knuckle contact audit" code={inspectCmd}/>
        <div className="ft-hero-actions"><a className="ft-text-link" href="/fittings/bolero-revision-A4.pdf" download>
          Print the revised A4 pattern <span aria-hidden="true" className="arrow"/></a>
          <a className="ft-text-link" href={repo+"/blob/main/.agents/skills/visual-pattern-fitting/SKILL.md"}>
          Reproduce the fitting <span aria-hidden="true" className="arrow"/></a></div>
        <h3 id="full-hand-bolero">The 355 mm sleeve with full hand contact</h3>
        <p>This cut combines a 355 mm sleeve with a 201.7 mm cuff on a synthetic 92 cm Anny body.
          Both flat dimensions passed their checks. The 3D replay goes from the flat pieces through sewing
          and gravity drape. The contact audit checked all 49 physical frames against the full displayed
          body and the other cloth panels.</p>
        <div className="ft-visual-frame"><img src="/fittings/bolero-full-hand-views.webp" width="1941" height="900"
          loading="lazy" alt="Three-quarter and side views of the simulated bolero on a tailor's form, showing where the cuffs end at the hands."/></div>
        <p>The simulation used default cloth properties. A sewn sample is still needed to assess fit.</p>
        <div className="ft-hero-actions">
          <a className="primary" href="/fittings/bolero-full-hand-replay.html">Replay the cut in 3D</a>
          <a className="ft-text-link" href="/workbench/?sample=full-hand-bolero">Open this draft in Pattern Workbench</a>
          <a className="ft-text-link" href="/fittings/bolero-full-hand-A4.pdf" download>Download this full-scale A4 pattern</a>
        </div>
      </div>
    </div></section>

    <section id="raised-arm-start" className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">A refused start</p><h2>When the sleeves cross.</h2>
        <p>One bolero cut on the same synthetic 54 cm chest, with both arms raised to 90°.</p></div>
      <div className="ft-prose">
        <div className="ft-fitting-wide">
          <figure>
            <img src="/fittings/raised-start-refused.webp" width="1200" height="600" loading="lazy"
              alt="The bolero from behind with both arms raised, as placed before sewing. A yellow patch at the right armhole marks where the sleeve crosses the back."/>
            <figcaption><strong>First start · refused</strong>The pieces as placed before sewing. Yellow: the
              right sleeve crossing the back at the armhole.</figcaption>
          </figure>
          <figure>
            <img src="/fittings/raised-start-revised.webp" width="1200" height="600" loading="lazy"
              alt="The bolero from behind with both arms raised after sewing and hanging, with folds below the collar where the raised arms pull the back up."/>
            <figcaption><strong>Pieces started 25 mm further · sewn</strong>The same cut, started further
              along each piece&rsquo;s axis, sewn and hung with the arms up.</figcaption>
          </figure>
        </div>
        <p>Before sewing began, the right sleeve crossed the back panel, so the solver refused to start. Picking a marked pixel on the back led to the right armhole in the flat pattern. Starting the five cut pieces 25 mm further along their axes let the sleeves clear the jacket. Their cutting lines stayed in the same place.</p>
        <p>The revised drape passed its contact checks with no warnings. With the arms raised, the back and front hems rode up 24 to 31 mm. The separate flat-pattern check remained open in both rounds.</p>
        <div className="ft-hero-actions"><a className="ft-text-link" href="/patterns/bolero.pdf" download>Print this bolero at actual size</a>
          <a className="ft-text-link" href="/exhibits/poses/bolero-start.json" download>Download the revised placements</a>
          <a className="ft-text-link" href="/sections/studies/?chest=54&arm=90&surface=cloth#drape-room">Turn the raised-arm bolero</a></div>
      </div>
    </div></section>

    <section id="flat-check" className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">A flat check you can see</p><h2>When a seam is too long.</h2>
        <p>The bolero from Get started, with the front&rsquo;s side seam made 20 mm too long on purpose.</p></div>
      <div className="ft-prose">
        <div className="ft-fitting-stack">
          <figure>
            <a href="/fittings/flat-check-labels.png"><img src="/fittings/flat-check-labels.webp" width="857" height="460" loading="lazy"
              alt="The bolero back and right front drawn flat. Both side seams are red. Every corner carries its name in dark red, such as side_hem at the foot of each side seam, and every edge its name in blue."/></a>
            <figcaption><strong>First round · not converged</strong>The side seams that failed are red. With labels, every
              corner and edge carries the name the alteration commands take, drawn in capitals: the front&rsquo;s side seam
              ends at <code>side_hem</code>.</figcaption>
          </figure>
          <figure>
            <a href="/fittings/flat-check-repaired.png"><img src="/fittings/flat-check-repaired.webp" width="857" height="460" loading="lazy"
              alt="The same two pieces after the repair. Both side seams are now green, the shoulders pink and the armholes yellow and blue, and nothing is red."/></a>
            <figcaption><strong>Second round · converged</strong><code>side_hem</code> moved 20 mm back up. Edges that are sewn
              together share a colour, and nothing is red.</figcaption>
          </figure>
        </div>
        <p>Every round checks the flat pattern before anything is sewn. It walks each seam, compares the two sides and draws
          the pattern as <code>preview.png</code>, with each seam that failed in red. Here the front&rsquo;s side seam
          measured 123.5 mm against the back&rsquo;s 103.5 mm. <code>ftx preview --labels</code> draws the same picture with
          the name of every corner and edge, so the change can be made without opening the pattern file: move
          <code>side_hem</code> on the front up 20 mm. The next round passed.</p>
        <CodeBlock title="Check flat, look, alter, check again" code={flatCmd}/>
        <div className="ft-hero-actions"><a className="ft-text-link" href="/altering/">Try alterations in your browser
          <span aria-hidden="true" className="arrow"/></a>
          <a className="ft-text-link" href="/get-started/#command-line">Make this bolero first <span aria-hidden="true" className="arrow"/></a></div>
      </div>
    </div></section>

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
        <p>A pattern has to be checked as geometry, and then on a body, before anyone cuts cloth. An earlier Python tool already did the
          first part. Its body was a stack of ellipses, though, and its cloth simulation could not say whether an elastic waistband holds.
          FrankenTextiles replaces both and rebuilds the rest in Rust, tested against that earlier tool case by case.</p>
        <p><a className="ft-text-link" href="/altering/">Alter a pattern in the browser and watch every check run again →</a></p>
      </div>
    </div></section>

    <Pipeline more={false}/>
    <Deliverables/>
    <PlatformCapabilities/>

    <section className="ft-block" id="body"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">The body</p><h2>A body, not a dress form.</h2>
        <p>The usual wearer is a small child, and a child is not a scaled-down adult.</p></div>
      <div className="ft-prose">
        <p>The body comes from <a href="https://github.com/naver/anny">Anny</a>, a parametric model from NAVER LABS Europe that covers newborn to
          elderly, with height for age calibrated to World Health Organization data. FrankenTextiles ports its forward model to Rust and matches
          the original on sixteen reference bodies.</p>
        <figure className="ft-figure" data-reveal><img src="/about/anny-bodies.jpg" width="1000" height="627" loading="lazy"
          alt="Four unclothed grey mannequin figures standing side by side with arms held out: a toddler, a child, a tall man and a woman."/>
          <figcaption>Four bodies from the model at average build: a girl of two and a half (94 cm), a boy of six (132 cm), a man of thirty (190 cm)
            and a woman of thirty (176 cm). All are synthetic.</figcaption></figure>
        <p>It is fitted from age, sex and height alone, from weight, or from any of <strong>21 tape measurements</strong>: chest, waist, hip, thigh,
          arm length, back length and more. A girth is read the way a tape reads it, bridging hollows instead of following them.</p>
        <p>The fit reports what it could not match. Every value it reads off the fitted body without a measurement behind it is
          labelled <code>MODEL_FIT</code>, never “measured”. That label matters: a body fitted to height alone came out 62 to 75 mm too small
          around the chest, waist and hip of the 92 cm reference toddler.</p>
        <p><a className="ft-text-link" href="/fitting/">Watch the body change as the fit is told more of the tape, and see what it cannot match →</a></p>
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
          <div data-reveal><h3>Is it tight?</h3><p>The earlier simulation had to shrink the body, or every girth gained 4.4 cm. This one does not,
            so clearance and strain can be read directly.</p></div>
          <div data-reveal><h3>Has it settled?</h3><p>Every solver step must converge, and the cloth must stay nearly still for three steps in a
            row. If it does not, the result carries a flag.</p></div>
        </div>
        <figure className="ft-figure" data-reveal><img src="/about/bolero-on-anny-92cm.jpg" width="1260" height="513" loading="lazy"
          alt="A blue cropped jacket with long sleeves on a grey toddler mannequin, shown from the front, the side and the back."/>
          <img src="/about/trousers-on-anny-92cm.jpg" width="1260" height="513" loading="lazy" style={{marginTop:12}}
          alt="Full blue trousers gathered at the waist and below the knee on the same mannequin, shown from the front, the side and the back."/>
          <figcaption>The drafted bolero and trousers on a body fitted to fifteen tape measurements of a synthetic reference wearer aged two and a half.
            Neither raises a fit flag, and the trousers’ waistband and cuffs end within 7 mm of where they were drafted to sit. On a body fitted to
            height alone, the same trousers slid 63 mm down.</figcaption></figure>
        <p>Where the correct answer is known from physics, the solver is tested against it: a ring of cloth on a cylinder holds below a
          calculated load and slides above it, and a hanging strip bends within 1.5% of the exact curve. The same garment gives the same
          result, bit for bit, on the command line and in a browser.</p>
      </div>
    </div></section>

    <Claims/>

    <section className="ft-block" id="status"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Honest status</p><h2>Where it stands.</h2>
        <p>In development. The plan names falsifiable kill gates that can stop the body port or cloth solver early. Verified as of 19 November 2026:</p></div>
      <div>
        <dl className="ft-rows">{gates.map(([name, text, status, state]) => <div key={name}>
          <dt>{name}</dt><dd>{text}<br/><span className="ft-status" data-state={state}>{status}</span></dd></div>)}</dl>
        <div className="ft-prose" style={{marginTop:24}}>
          <p><strong>Current verification (19 November 2026):</strong> the strict 92 cm chart tape-fit suite (<code>fit_tape</code>, 7/7, all 21 targets within G1b tolerances), independent tape qualification (7/7), Anny forward/pose parity (4/4 + 2/2, including opt-in Dual-Quaternion Skinning volume-collapse checks cutting deep-bend volume loss 4.0×–7.3×), and all six fitted-garment KATs (<code>kat_fitted</code>, 6/6) now pass. All three nominal boleros (80, 92 and 116 cm) settle at the full 1.5 mm body offset with zero gating or advisory flags; the 92 cm chart trousers recover a fully audited complete-block start; and <code>kat9_fitted_pipeline_digest</code> matches bit-for-bit between native debug and release (<code>91e3738f…</code>, 2073 vertices).</p>
          <p><strong>Browser build &amp; open items:</strong> the staged <code>wasm-release</code> bundle is 15.1 MiB raw / 4.4 MiB gzipped (down from 27.95 MiB; 4.3 MiB gzipped at the 19 November baseline) and passes all WASM-vs-native parity suites, 967/967 pure-Node frontend tests, and all three Chromium E2E suites. On the default 92 cm bolero draft, the strict full-body <code>ReplayContact::check</code> detects a cuff-to-displayed-hand crossing at frame 87 (opt-in <code>--hands knuckle</code> passes on the 335 mm cut while honestly refusing the 385 mm cut). Full candidate, physical-fit and performance qualification remain open.</p>
          <p><strong>Bounded browser benchmark:</strong> on an Apple M5 Ultra over 20 retained runs each after three warmups, warm browser folds with 2 mm self-contact took <strong>16.66 s</strong> median / <strong>17.43 s</strong> p95 for the bolero and <strong>45.96 s</strong> / <strong>46.80 s</strong> for the trousers. That is one desktop browser workload, not a general speed comparison.</p>
          <p><a href={`${repo}/blob/main/FEATURE_PARITY.md`}>Read the full parity status</a> for every present, partial, missing and excluded item.</p>
        </div>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Inside</p><h2>Ten Rust crates.</h2>
        <p>Strict acyclic dependency graph, <code>#![forbid(unsafe_code)]</code> everywhere, and zero Python, PyTorch, BLAS, or C/C++ FFI at runtime. The browser workbenches run the exact same crates.</p></div>
      <div>
        <div className="ft-dag" aria-label="Workspace crate dependency layers">
          {dagLayers.map(([layer, items]) => <div key={layer} className="ft-dag-row">
            <span className="mono">{layer}</span>
            <div className="ft-dag-chips">{items.map(name => <code key={name}>{name}</code>)}</div>
          </div>)}
        </div>
        <dl className="ft-rows">{crates.map(([name, text]) => <div key={name}><dt><code>{name}</code></dt><dd>{text}</dd></div>)}</dl>
      </div>
    </div></section>

    <section className="ft-block"><div className="wrap ft-block-grid">
      <div className="ft-block-head"><p className="kicker">Scope and privacy</p><h2>What it is not.</h2></div>
      <div className="ft-prose">
        <ul>
          <li>Not a drawing program with a curve editor.</li>
          <li>Not a fashion renderer. The figures on this site are for inspection.</li>
          <li>Not a body scanner.</li>
          <li>Not a general cloth simulation library.</li>
          <li>Not a replacement for a muslin.</li>
        </ul>
        <p>Because the usual wearer is a young child, no real person’s measurements, photographs, videos or name appear anywhere in the project.
          Examples use synthetic bodies or a reference wearer built from published population data. Everything runs on your own device, and
          the workbenches upload nothing.</p>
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
