# FrankenTextiles

<div align="center">

[![Status](https://img.shields.io/badge/status-development%20%C2%B7%20qualification%20open-orange)](#honest-status)
[![Reference](https://img.shields.io/badge/reference-Python%20skill%20%4088e03965-3776ab)](#oracles-and-pins)
[![Body model](https://img.shields.io/badge/body-Anny%200.6.1%20(newborn%E2%86%92adult)-2ea44f)](#bodies-anny-not-a-dress-form)
[![Core](https://img.shields.io/badge/core-Rust%20%2F%20Wasm-b7410e)](#architecture)
[![License](https://img.shields.io/badge/license-MIT%20%2B%20AI%20rider-yellow)](LICENSE)

</div>

**FrankenTextiles is a fitting room for a sewist and a vision-capable AI agent.** Start with a garment
brief, a measured draft or an existing 2D pattern. The agent can sew a candidate on a fitted body in
simulation, look at the result, identify the pattern edge under a pixel and try a different cut. Each
round keeps its inputs, views and checks so the sewist and agent can compare alternatives.

The sewist supplies the design intent. The agent interprets the silhouette, wrinkles and reference
images and chooses a revision. FrankenTextiles checks the flat seams and ease, solves cloth contact,
reports uncertainty and writes the PDFs and manufacturing files. A muslin or dressed photo supplies
the evidence of fit on the wearer.

It is the mechanical core of the `fabric-pattern-creation-and-alteration` agent skill, rebuilt in Rust so it
is deterministic, testable against known answers, and runs in a browser with nothing to install.

In this archived synthetic bolero study, shortening the sleeve draft by 50 mm brought the cuffs
towards the wrists. The flat-pattern check passed on the shorter cut. The current full-body
replay audit detects a crossing in both recordings at frame 87. Open the shared-camera review to
see the cuff edit and its unresolved contact problem. In a [fresh comparison with convex hands](docs/reality-check-2026-10-20.md#2026-12-15-project-reality-check),
both recordings cleared the replay check. Only the shorter cut reached the requested body clearance.
[Run the visual fitting skill](.agents/skills/visual-pattern-fitting/SKILL.md).

![Detail of the two bolero cuffs from the same camera beside their flat sleeve outlines. Both archived trajectories failed the full-body contact audit.](showcase/public/fittings/sleeve-contact-review.png)

**[The Pattern Room](showcase/README.md)** lets you drag a live WebGPU-solved figure (`/live/`), try a sundress on an adjustable adult form,
compare two Swedish hussar uniforms from 1761, browse ten settled children's costumes (`/sections/wardrobe/`), inspect spectral geometry-video compression and wrinkle bands (`/experiments/geometry-video/`), inspect shaped machine-knit garments and yarn dyeing (`/knitting/`), or follow a single flat sleeve into a sewn bolero.
The sundress reports signed ease and redrafts the bodice and skirt. Choose **My measurements**
to cut from adult bust and waist readings. **Compare both cuts in workbench** rechecks the original
and redraft together and offers a private two-cut muslin worksheet.
Choose **Load solved example** on a sample form to replay one recorded second cut. The historical wardrobe
includes a machine-readable braid sample. Material experiments replay native grip forces, wash shrinkage, thermal conduction, friction, and
specimen geometry as you stretch or twist the cloth. The gallery also lets you draft a bolero, trousers
or a fez and send the actual pattern to the cutting table. Rendered films play alongside the exhibits.

---

## Honest status

**December 24, 2026.** The signed [`v0.1.2`](https://github.com/Dicklesworthstone/franken_textiles/releases/tag/v0.1.2)
is out for Linux, macOS and Windows, built from `8bc79950`, the commit of the public site's browser engines. The
published Linux x86-64 and Apple silicon builds each draft, check, export and drape the 920 mm reference bolero and
trousers with no gating flags. The Windows ARM64 archive has not been run.

**What the drape covers.** Children reliably, and on `main` also babies and most adults, if an adult's pattern is
drafted from the fitted body (`ftx draft --model`). The table counts drapes that settle on invented people, each with
every reading of a full tape varied on its own. Children's and babies' patterns are drafted from the tape
alone. The 32 survey adults have the body proportions of people in a public survey. The `main` column is at the default
12 mm spacing, and every row of it ran on this version's solver:

| Wearers | Garment | `v0.1.2` | `main` |
|---|---|---|---|
| 30 children, 82 to 126 cm | bolero, trousers | 60 of 60 | 60 of 60 |
| 12 babies, 56 to 80 cm | bolero, trousers | 18 of 24 | 24 of 24 |
| 16 children, 85 to 124 cm, ankle-length | trousers | 0 of the 8 tried | 16 of 16 |
| 14 children, random styles | bolero, trousers | not tried | 27 of 28 |
| 6 children, bolero over trousers | outfit | not tried | 6 of 6 |
| 8 adults, 162 to 186 cm, drafted from the tape alone | bolero | 2 of 8, 18 mm mesh | 6 of 8 |
| the same 8, drafted from the fitted body | bolero | not tried | 8 of 8 |
| the same 8, fitted body, `--elastic-ea 45` | trousers | 6 of 8 from older patterns, 18 mm mesh | 6 of 8 |
| 32 adults, survey proportions, fitted body | bolero | not tried | 32 of 32 |
| the same 32, fitted body, `--elastic-ea 45` | trousers | not tried | 30 of 32 |

- **Draft an adult's bolero from the fitted body.** From the tape alone 2 of 8 are refused at the default arm angle, and
  so is a fuller woman of 162 cm who is outside the table. All three settle with the arms raised (`--arm-deg 45`), which
  the refusal suggests. Drafted from their fitted bodies, all three settle at the default angle.
- **Two broad babies**, also outside the table and picked because an earlier build refused them, come to rest too close
  to the skin at the default angle, and settle at 45 degrees. The message says so.
- **The one style that failed** is a pair of trousers whose elastic is cut to 99% of the waist. It slides down 30 mm and
  is flagged.
- **Adult trousers** need the firmer elastic (`--elastic-ea 45`), and whether they start can hang on a few millimetres.
  The two of the 32 that failed are broad men's: their thighs touch, so the start is refused with straight legs. Of the
  8, one is refused the same way, and one comes to rest too close to the skin, because the thighs leave 2.9 mm for cloth
  that needs 3. These two and one of the men settle with each leg 6 degrees out (`--hip-abduction-deg 6`), which the
  message suggests; 10 degrees failed for that man. The other man settles only at 10 degrees: he is refused at 3, 6, 8
  and 12, so the message now says to try 10 next. That drape took 7 hours on three threads. A man of 178 cm outside the
  table was refused in the first sewing step, where the elastic presses the cloth almost onto the skin. Standing the
  legs apart does not help him. `main` now stiffens the contact itself where it would refuse, and his settled with
  straight legs. It tries shorter steps first, which took over 3 hours on three threads; `--adaptive-barrier` skips that
  and gave the same animation. A belly depth on the tape now counts, so these patterns differ from the ones `v0.1.2` was
  tried on.
- **The adults' bodies changed a little on December 28**, with a faster body fit (`ftx-gae9`). The 15 garments whose
  body or pattern moved by more than 1 mm were drafted and draped again, and 14 settled. One pair of the 8 adults'
  trousers, refused before, now settles; those of the second broad man, which settled before, are now refused. A later
  change to the fit moved four of the 8 adults by at most 0.7 mm; their garments were not draped again.
- **A drape of several garments** needs a cloth record you write; [the steps](docs/joint-outfit-drape.md) include one to
  copy.
- **The drafted fez does not drape**, on purpose: a stiffened cone is judged flat.

"Settles" means the cloth came to rest with no gating flags. It says nothing about fit. The firmer elastic is
`--elastic-ea 45`, or 45 in the browser page's "Elastic stiffness" field: the default, 15 N, is a soft band chosen
for a small child, and most of the larger trousers slid down on it. Above 130 cm the command and the page both say
so before the drape starts.

The browser page takes these tapes too. Outside 80 to 128 cm no children's size chart fills an empty box, so measure
every row, or load the body model under "Use a fitted body" and let it predict the rest (`ftx draft --model` does the
same).
Predicted readings are estimates, and the hand or foot passage must be measured.

On a site that isolates the page (`showcase/public/_headers`) the browser drape runs on up to six threads, with the
same result to the last byte. On one 8-core Linux machine in Chrome 130, the 165 cm woman's bolero took 125 to
135 s on six threads (three runs) against 201 and 209 s on one, and her trousers 437 and 447 s against 732 s (one
run). On an Apple M4 Pro Mac mini in Chrome 159, the toddler example's bolero took 10.1 to 11.4 s on six threads (ten
runs) against 12.1 to 12.3 s on one (five), and its trousers 30.4 to 31.7 s against 46.5 to 47.4 s, after three
warmups each and with other work on the machine. These are `v0.1.2`'s engines. Safari, and a page served by a plain
local server, use one thread.

**Fitting a body to a full tape is faster on several threads on `main`, and slower on one** (`ftx-vv3k`, `ftx-gae9`). It
now uses all threads, and a round with a drape fits the body once instead of twice, but most fits take more steps than
in `v0.1.2`, which always uses one thread. For 12 invented people on a shared 64-core Linux machine, `v0.1.2` took 6 to
10 s for 8 children and 43 to 204 s for 4 adults. On eight threads `main` took 2.2 to 3.7 s and 13 to 43 s, faster for
all 12 (medians of three runs, the versions taking turns, both built like a release). A later change cut the work of
each step without changing a body. With it, one thread of an 8-core Linux server took 4.4 to 7.6 s for the children and
18 to 79 s for the adults, where `v0.1.2` took 3.2 to 5.3 s and 26 to 125 s: slower for 9 of the 12, at worst 2.5
times (processor time; two runs for each child, one for each adult). In the page, before the last two speed-ups, in
headless Chromium on the 64-core machine with much other work on it, the size-chart bodies of four children took 4 to
17 s on six threads instead of 10 to 22, and 12 to 41 s on one instead of 13 to 34 (one run each); the 116 cm child
was slower both ways. Safari runs the page on one thread, and was not timed.

**A coarser mesh is faster for an adult, and refuses more.** `--spacing-mm 18`, or the page's "Use 18 mm" button,
brought the same bolero down to 42 s and the trousers to 138 s on six threads. If it refuses, try the default 12 mm.
In six pairs of drapes, on this woman, the man and the 140 cm child, no hem moved by more than 4.3 mm from the
default, though one advisory about a distorted seam showed only at 12. Keep the default for a small child (an 80 cm
child's trousers fail at 18) and for the fuller woman's bolero, which comes to rest only there.

**Every release so far predicts women's necks too wide** (`ftx-or5d`, fixed on `main`). The model's tape ran over the
shoulder instead of round the neck. The check was 100 women and 100 men drawn from the public
[ANSUR II survey](https://www.openlab.psu.edu/ansur2/), fitted from stature, weight, chest, waist and hip alone. The
women's predicted neck base was 140 mm too wide and their shoulder 65 mm too short on average. **If you cut from a neck
or shoulder that `ftx draft --model` or the page predicted, draft again.** On `main`, with the chart below, both
women's averages are within 4 mm; for one woman the neck still misses by 13 mm typically and 34 mm at worst.

**An adult's untaped rows are rough guesses, and on `main` better ones** (`ftx-o600`, `ftx-napu`). No size chart covered
adults, so the body model filled in its own average. From 18 years `main` starts from that survey instead: sizes for
the stature, weight and sex, never for the waist or a length that ends there. The typical (rms) miss on the same 200
people, with a chart made without them:

| Not taped | Women, before | Women, `main` | Men, before | Men, `main` |
|---|---|---|---|---|
| Arm length | 51 mm | 18 mm | 33 mm | 19 mm |
| Crotch height | 55 mm | 30 mm | 31 mm | 29 mm |
| Across the back | 45 mm | 21 mm | 21 mm | 18 mm |
| Neck base | 22 mm | 13 mm | 29 mm | 17 mm |
| Hip, from stature and weight alone | 72 mm | 28 mm | 79 mm | 30 mm |
| Waist, from stature and weight alone | 65 mm | **75 mm** | 69 mm | 48 mm |

The survey measured soldiers of 17 to 58. It tapes the waist at the navel and these patterns use the natural waist, so
part of the waist's miss is the difference between the two, and nothing here says how much. Every release states
±12 mm for all of these; `main` states the spread it measured, and the readiness check still asks for a tape. Not every
row improved: a man's total crotch length now misses by 65 mm, against 44 before. With only chest, waist, hip, height
and weight known, a woman's crotch height still comes out 19 mm short on average, her thigh 12 mm small and her back
13 mm narrow. Tape what the garment depends on, the waist first.

**An adult no longer has to measure the armhole's depth** (`ftx-99qx`, fixed on `main`). Without the body model a
bolero needs `armscye_depth`, and the chart now has it. If you measure it for a release, start at the bony bump at the
base of the neck and go straight down the back to the level of the armhole's base, some 6 cm below the crease at the
front of the armpit. The releases' own text starts at the shoulder point, which makes the armhole too shallow.

**A taped inseam and outseam hardly counted** (`ftx-ztpt`, `ftx-9129`, fixed on `main`). The check asked for both, but
the draft used the size chart's crotch and waist heights: with the other sizes from the chart, a 33 cm and a 41 cm
inseam gave the same trousers, and so did a 50 cm and a 58 cm outseam drafted without a body model. In a release, enter
the inseam a second time as `crotch_height`, and the outseam less 1 cm as `waist_height`.

**A measured belly depth was ignored** (`ftx-lx5m`, fixed on `main`). The check asks for the belly's front-to-back
depth from a side photo, and nothing used it. The fitted body's belly now follows it: asked for 10, 25 and 40 mm more
than their own, four model bodies (toddler, child, woman, man) came within 9 mm, with their taped chest, waist, hip
and height within half a millimetre of where they were. A waist nobody taped gives way instead: 18 mm on a toddler.
A belly much flatter than the average build's stays partly unmatched, and a fit with a belly depth takes two to four
times as many steps. No real side photo has been compared.

**A bolero drafted from a fitted body had armholes that were too deep** (`ftx-3u75`, fixed on `main`; every release has
it). `ftx draft --model` and the page's "Use a fitted body" took the underarm's level from the underside of the
held-out arm. For seven people their armholes came out 18 to 36% longer than from the same tapes without the body
model. `main` starts from the armpit, and there the difference is −3 to +17%. **If you drafted a bolero from a body
with a release, draft it again.** Boleros drafted from the tape alone never had this. How far below the armpit the
level lies, 2% of the height, rests on one published men's size chart and the body model's average builds; no women's
or children's chart, and no sewn armhole, has been compared.

The [December 21 reality check](docs/reality-check-2026-10-20.md#2026-12-21-project-reality-check)
separates the release, this checkout and the public workbenches. On an M4 Pro Mac mini the `v0.1.1` binary drapes
the 920 mm reference bolero in 7.2 s and trousers in 27.2 s (medians of twenty runs), inside the plan's 60 s
native budget; `v0.1.2` writes the same frames there, and `main` drapes a slightly different body (`ftx-or5d`,
above). On chart values alone that body's chest is 19.3 mm under its target on `main`, 22.7 mm in `v0.1.2`. With
seven tape readings it is 2.1 mm under, so measure before you cut. No sewn garment has been
compared with a prediction yet, and no catalogued cloth has a complete set of measured mechanics. If you sew, the
[two-bolero sewing test](docs/bolero-sewing-test.md) is ready to run and would be the first.

All eight saved posing-room openings resume on the site's engines, and a workbench cut can be saved,
reopened and compared.

**Status.** Every crate has code: `ftx-core` (deterministic maths, geometry kernels), `ftx-body` (the Anny
body model, poses, landmarks, tape fitting and nappy calibration), `ftx-pattern` (the pattern model,
validation, drafting, alterations and the material catalogue/fitting/thermal platform; parity applies to
the ported reference cases), `ftx-measure` (the measurement catalogue, priors, fusion, the round's gate, ChArUco/paper sheet
pose and scale, camera intrinsics, 3D section girths, multi-view triangulation, bundle adjustment, stillness
and video frame selection), `ftx-drape` (the garment mesh, start state, cloth solver with body contact,
friction, self-contact, moving-body pose interpolation, two-start spread, frozen-outfit reviews, qualification
bands, fold-up animation, metrics and flags), `ftx-export` (every deliverable and its checks), `ftx-trace`
(tracing PNG, JPEG and WebP pattern sheets, adaptive threshold, native review images, browser workshop),
`ftx-cli` (the `ftx` binary), `ftx-wasm` (the browser page) and `ftx-conformance` (oracle fixtures).

| Question | Answer |
|---|---|
| Is there a design? | **Yes**: [`COMPREHENSIVE_PLAN_FOR_THE_DESIGN_OF_FRANKENTEXTILES.md`](COMPREHENSIVE_PLAN_FOR_THE_DESIGN_OF_FRANKENTEXTILES.md) |
| Is the reference behaviour specified? | **Yes**: four behaviour specifications extracted from the Python reference by running it, one for the Anny forward model, and one for the material/thermal platform ([`docs/spec/`](docs/spec/)), with fixture cases. The Anny spec was checked by re-implementing the model in NumPy from the text alone (agrees to 2e-15 m) |
| Is there a Cargo workspace with code? | **Yes**: all ten crates (`ftx-core`, `ftx-body`, `ftx-pattern`, `ftx-measure`, `ftx-drape`, `ftx-export` with every deliverable and all 51 acceptance checks, `ftx-trace` with PNG/JPEG/WebP raster trace, adaptive threshold, annotate, scale-fit, round-0 audit and native review images, `ftx-cli`, `ftx-wasm` and `ftx-conformance`) are implemented and tested |
| Can I run it? | **Yes.** See the [command examples](#command-surface) for drafting, rounds, exports, tracing, materials, knitting and dyeing. `ftx drape PATTERN --measurements M --fit F --out DIR` fits the Anny model, drapes the garment and writes the flags and a self-contained 3D fold-up page. `ftx body` writes the fitted body alone. For local browser use run `tools/build_web.sh` and serve `web/` with its five workbenches and calibration references. |
| Does the body model work? | **Yes, in Rust**: the Anny forward model matches the pinned Python package on 16 reference bodies (newborn to adult, extremes, local changes, two poses) to 1e-14 m, about 0.3–0.4 ms per body against 7 ms upstream. The drape poses (A-pose 35°/50°, arms up, seated, squat, with a ramp from rest and an optional nappy calibrated to a taped `seat_over_nappy` when present) match to 1e-15 m. The skin is checked for closed, outward-wound contact geometry. Fitting uses age, sex, stature, weight or BMI, and whichever of the **21** supported tape targets are supplied: stature; chest, waist, hip, thigh, knee, calf, ankle, upper-arm, wrist, neck-base and head girths; waist, crotch and knee heights; arm, back-neck-to-waist and shoulder lengths; across back; total crotch length; outseam. Targets are read the way a tape reads them (convex hulls of body sections, limbs across their own axes), by Levenberg–Marquardt, with priors that let Anny's scanned shape space explain the body before its hand-made blend shapes adjust it. On an 8-core Linux machine (December 25, one run each) a fit took 6 s for a toddler with seven readings and 25 s for a baby with a full tape, whose first attempt left a length more than 20 mm off and was followed by a second. Synthetic model-derived targets are recovered within 1.5 mm (`ftx-body/tests/fit_tape.rs`, requiring the converted model). Unmeasured values remain `MODEL_FIT`; synthetic recovery does not establish accuracy on a real person. A body fitted to stature alone was 62–75 mm too small round the chest, waist and hip of the 92 cm reference toddler |
| Does the drape solver exist? | **Yes, and it drapes a drafted garment on a realistic body**: orthotropic membrane, hinge bending and Newton on a sparse LDLᵀ pass their known-answer tests (anisotropy; a Peirce cantilever within 1.5 % of the exact elastica). Barrier contact on the thickness-offset gap with Coulomb friction passes its own: a ring on a cylinder holds below 2πμT and slides above it, a ring on a cone slides iff tan α > μ, and tight and loose tubes settle at the predicted strain and clearance. Results are bit-identical native and in wasm. The garment mesh and start state match the reference (all 42,003 triangles; pre-sew and relaxation to 1e-12 m), and the drafted bolero and trousers sew and drape on an Anny toddler fitted to the wearer's tape (14 and 40 CPU seconds on a laptop with cloth self-contact; pictures below) with no fit flag. In the browser they take about 21 and 60 seconds and come out bit-identical. Compression is as stiff as tension except in gather zones, as in the reference. An elastic casing is simulated as one: on the trousers an elastic of 0.85, 0.95 or 1.0 × the waist grips the toddler (its friction carries the garment) and one of 1.2 × does not, and the report says so. The metrics and flags match the reference's to the bit on recorded drapes, and the fold-up animation plays in a self-contained page. Cloth self-contact holds layers at Blender's 2 mm |
| Has anything been benchmarked? | **A bounded browser release workload**: 20 retained runs each, after three warmups, on an Apple M5 Ultra give bolero p50/p95 **16.66/17.43 s** and trousers **45.96/46.80 s**, with 2 mm self-contact and every Newton step converged. These are warm fold-click-to-result latencies on a shared desktop, not a general speed comparison. **Native, on an Apple M4 Pro Mac mini** (published `v0.1.1`, three warmups and twenty retained runs, whole-process wall time, December 22): bolero p50/p95 **7.22/7.48 s** (6.98–7.76), trousers **27.23/30.88 s** (26.63–31.81). **In Chrome on the same Mac mini** (the `v0.1.1` serial engine, same counts, fold click to result): bolero **12.12/13.83 s** (11.40–13.84), trousers **47.62/52.83 s** (45.25–53.22), against a 300 s budget, on a machine other work was also using. That is a desktop, so an M4 laptop is still untimed. Alternated with it there, `v0.1.2` wrote byte-identical drapes with instruction counts within 2 %. Inputs, artifact hashes, spread and limits are in the [reality check](docs/reality-check-2026-10-20.md). Other historical timings above remain single observations; the plan's unmeasured numbers remain targets |

**December 11 verification snapshot.** The revisions, test counts, timings and deployment results
below describe that run.
- **Local-Anny & NeDO test execution (`tools/run_anny_tests.sh`):** Pre-flights pinned `anny-0.6.1-default.ftxbody` and `anny-0.6.1-full-vertices.bin` SHA-256s fail-closed (`tools/body-model/PIN.md`) and executes all 9 Anny-backed test binaries + NeDO conformance locally with a zero-run guard and JSON receipt. On `HEAD`, all **59/59 tests pass with 0 failed and 0 ignored** (`ftx-9l7e` resolved without relaxing physics gates): `ftx-body` **23/23** (`anny_parity` 4/4, `drape_poses` 4/4 incl. opt-in DQS volume-collapse checks, `fit_tape` 7/7 incl. all 21 chart targets within G1b tolerances, `independent_tape_qualification` 7/7, `knit_shell_anny` 1/1), `ftx-drape` **7/7** (`kat_elastic` 1/1 passing both `μ = 0.3` and `μ = 0.5` on nominal chart targets; `kat_fitted` 6/6 incl. re-certified `kat9_fitted_pipeline_digest` `9887c34a...` with `unconverged == 0`, `kat8` 800/920/1160 mm, and `kat10` 0.0 mm spread), `ftx-cli` **18/18** (`body_model_fit` 4/4, `round_workflow` 14/14), and `ftx-conformance::nedo_conformance` **11/11** (incl. pinned `2026-12-05.pt` PyTorch oracle parity), alongside `ftx-drape` `--lib` **727/727**, `kat` **6/6**, `kat_contact` **4/4**, and `self_contact` **4/4**.
- **Colliders, start admission, knit shaping, spectral geometry video & bench trio:** Unified default `HandCollider::Convex` (`--hands`) + `FootCollider::Convex` (`--feet convex|ankle`) + opt-in `HandPose::Tucked` (`--hand-pose open|tucked`) and lapped-front/bloused-leg start admission (`77ec4f1a`/`a73f1761`) clear all 10 children's costumes (`/sections/wardrobe/`) and the 385 mm `ftx-jnqs` sleeve against unmodified `body.display`. Computational V-bed knitting (`ftx knit`, `web/knit.html`, `/knitting/`) now defaults `kniterate-7e` to pitch-derived gauge with Viterbi DP width scheduling, $H_0$ micro-branch collapse, and child-safety half-gauge float bounds (`<= 12 mm`). Spectral `.ftxgv` v2 compression, 10-bit `.y4m` side-channel export, and 2D DCT-II wrinkle diagnostics (`ftx viewer --export-gv / --export-y4m / --diagnose-wrinkles`) are verified cross-language (display/compression only, no physical fit claim). The Plan §25.1 3-archetype physical bench-kit binder (`bench-kit --preset plan-25-trio`, `bench-ingest-trio`, `web/materials.html`) and hardware-independent solver-work roofline ledger (`crates/ftx-conformance/tests/solver_work_ledger.rs`) + fingerprinted native G2 harness (`tools/bench_native_g2.sh`, non-M4 EPYC smoke clearly labeled non-M4) are wired and tested.
- **Browser engine versions.** On December 28, 2026 the [public serial](https://franken-textiles.com/workbench/pkg/manifest.json) and [threaded](https://franken-textiles.com/workbench/pkg-threads/manifest.json) manifests and the [SIMD](https://franken-textiles.com/live/engine/wasm/manifest.json) manifest all identify `eb4bd6cd`, the commit chosen for `v0.1.3`, which is not published yet. The deployment check passed 132 of 132 checks that day, and all three engines fit Cloudflare’s 25 MiB limit. To check a deployment against a specific build, set `FTX_EXPECTED_WASM_COMMIT` to its full commit hash and run [`sh showcase/scripts/check-deploy.sh`](showcase/scripts/check-deploy.sh). The earlier 8/8 native and Wasm NeDO/SubspaceVBD digest matches apply to the tested binaries. The signed `v0.1.2` release is built from the older `8bc79950`, and its installer passed with the signature required on Linux x86-64, Apple silicon and Windows x64. The ten-round software gauntlet is a separate requirement for `v1.0.0`, as are the textile, wearer-fit and release-candidate performance checks. [Current garment results](FEATURE_PARITY.md)

**Historical qualification (2026-11-06).** The garment runs without flags described above are historical
observations. The original bolero test on nominal fitted bodies now passes under its fixed schedule.
The 80, 92 and 116 cm cases reach the requested 1.5 mm body offset, settle and have no gating flags. The 80 cm case
retains its hem-balance advisory. The 92 cm chart trousers now complete the default 12 sewing and
36 draping steps with 2 mm self-contact and no gating flags. Their final relaxed start crossed a
cuff; the native path now selects an earlier fully audited relaxation block and reports that repair
as an advisory, including the accepted iteration count and actual initial strain. Fresh Chromium
ordinary bolero, paired bolero and trouser viewers match native byte for byte. The optional
static-equilibrium sewn cone-band regression
passes its original tolerance and 1,000-iteration cap: a static-only search direction lets free cloth
reach its support without treating a regularized step as convergence. Unsupported loads still refuse.
The [parity status](FEATURE_PARITY.md) and [drape contract](crates/ftx-drape/CONTRACT.md)
separate numerical evidence from physical qualification and real-person fit.

The plan is written to be falsifiable: it names kill gates that can stop the body port or the drape solver
early and fall back to the reference's tools.

The [2026-10-20 reality check](docs/reality-check-2026-10-20.md) distinguishes historical gate evidence
from current verification and remaining empirical work. Native drapes now refuse unconverged Newton
steps and report accepted-step residuals and instantaneous speeds under `numerical`. Gravity draping
requires three consecutive steps at at most 1 mm/s; failure adds a gating flag. The reference's
top-level `settled` remains its legacy window-drift metric. The historical native timings
above are not current benchmarks. The new browser release measurements use this stricter
boundary and the converted Anny asset. Neither numerical settling nor a clear simulation verdict
proves that a garment fits a person.

Native `drape` and `round --sim` check cloth against the body and other cloth by default, with a
2 mm cloth-to-cloth offset for the synthetic sheet. Use `--self-contact-mm` to change it. Ordinary runs
execute one sewing schedule. `--two-start-sew 18` optionally compares a second sewing duration at the
same placement; the browser fold-up exposes the same 12-vs-18 comparison behind an explicit checkbox
because it runs a second full solve. It reports path sensitivity, not a statistical error bar or proof
of a unique equilibrium.
Accepted reports retain body/self contact counts, sampled active gaps and final barrier reactions in N.
`--elastic-hold-steps N` selects the final N gravity intervals for a casing-displacement report without
adding simulation steps. Pressure remains unavailable without a justified physical contact area; a quiet
window does not establish physical grip or fit. See the [drape contract](crates/ftx-drape/CONTRACT.md).

The reference cloth resists being shortened as stiffly as being stretched, so on a mesh too coarse to fold,
loose cloth stands away as a smooth shell. `drape --compression F` (0 < F ≤ 1, default 1) lets it shorten along
warp and weft instead, which stands for folds finer than the mesh without resolving them. It is a different
cloth model with an authored factor; reports made with it carry `compression_factor`, and softer values solve
more slowly.

A drape divides a time step that stalls or whose straight path would cut the body, by itself: start without
options. `drape --time-subdivision` or `round --sim --time-subdivision` sets your own limits for that
instead, without loosening the convergence tolerance. Optional `--subdivision-max-halvings 8` and
`--subdivision-max-trials 4096` bound the retries; the trial allowance is shared by sewing, draping and extra
settling within each run. A failed nominal interval restores the complete solver state. Output frames and
nominal duration stay unchanged, while `numerical.time_subdivision` records the actual accepted partitions,
work and sampled diagnostics. This is convergence recovery, not a time-discretization error estimate:
smaller steps can change the trajectory. Configured portable folds and material/scenario options accept the same optional
`time_subdivision` policy; studies reserve its full trial allowance before evaluating an alternative.
The browser fold forms expose the policy as **Split stalled time steps**; checked garment transfers
between the pattern and material workbenches retain the selected limits.

**Prescribed wind.** `drape --air-drag --air-velocity 2,0,0` applies uniform air moving at
2 m/s along world +x; the same options work with `round --sim`. Components are world XYZ in m/s
(z up). Aerodynamic forces use cloth velocity relative to this air, so wind can move initially
stationary cloth. Omitting the velocity retains still air. Both browser workbenches expose the
three components with air drag, and material scenarios retain them for replay. Drag coefficients
remain uncalibrated reference values; this input does not set thermal convection. The optional
static gravity comparison reports a refusal with nonzero wind while retaining the dynamic result.

**Moving sewn garments.** Ordinary motion studies can opt into the posing room's nearest-body
starting guess with `motion.carry_radius_m` (for example, `0.02` for 20 mm). This helps Newton start
near the moving limb while the existing physical solve and collision checks still determine the
cloth response. It works with source-pose sampling, material-work capture and liquid-coupled
motion; whole-trajectory rollback and work limits stay in force. Both time integrators support
this starting guess; relaxation and plasticity models continue to require Implicit Euler.
The guided motion editor exposes
the same policy. See [motion scenarios](docs/material-scenario-studies.md#starting-nearby-cloth-with-a-moving-body).

Photo/video body fitting requires prepared, calibrated frames and reviewed correspondences or masks.
The [decoded-frame selection](docs/video-frame-selection.md), [multi-frame fitting](docs/multi-frame-body-fit.md)
and [accepted-shape reuse](docs/reuse-body-fit.md) guides document those stages. An arbitrary phone clip
is not yet a complete capture-to-body input; an accepted image fit does not promote measurement readiness.
The local photo page can now fit prepared multi-frame observations with the same Anny adapter and
solver as the CLI. Native capture review exports a calibrated `prepared-input.json` snapshot for this
route; accepted reports can be reused in ordinary body checks and drapes with the same model.
On the [photo page](web/photo.html#bodyFitSaved), an accepted fit can also show all 21 model
dimensions or [compare independent tape repeats](docs/multi-frame-body-fit.md#compare-independent-tapes)
before drafting. Missing measurements and out-of-budget repeats stay visible in the local download.
You can also [send an accepted body to Knitting](docs/multi-frame-body-fit.md#use-the-accepted-body-in-knitting)
to draft a garment, drape a supported knit or extract an ease shell. The draft shows measurement
readiness, remeasurement requests and model differences separately from export verification.

### Material substitutions and heat

Material observations, construction, finish and source conditions travel with each resolved selection.
The same selection supplies the consumers it can support; an absent mechanical or thermal measurement
stays absent. Start with the [catalog guide](docs/material-catalog.md) and
[piece-specific material assignments](docs/piece-materials.md).

To compare fabrics on a saved garment, open **Materials → Bind the same pattern → Open a saved
Pattern Workbench round**. Choose the original ZIP or select `pattern.json`, `measurements.json`
and `fit_spec.json` together. This replaces the current pattern, material assignments and wearer
inputs in this tab. Choose the material and bind again to recompute exports or run a study.
If the flat check used a fitted body, reopen the ZIP in Pattern Workbench with the original
model and use **Choose materials** there.

- [Compare heat predictions with independent readings](docs/steady-conduction.md#compare-independent-readings).
  Save a steady heat flux or [cell temperature prediction](docs/material-thermal.md#compare-a-sensor-with-a-cell-centre)
  before taking readings. Reopen it locally to see signed differences, missing trials and coverage
  of the declared measurement intervals.
- [Measured leather](docs/measured-leather.md): ten bovine leather sample groups distinguish tanning,
  finishes and neck/back locations, with measured dry/vapor resistance and thickness.
- [Potential evaporative transfer](docs/vapor-resistance.md): use source-qualified vapor resistance
  in a declared layer stack, retaining pressure drops and potential heat/water transfer. Actual sweat
  supply and garment comfort remain outside this calculation.
- [Transient exterior heat](docs/transient-exterior-heat.md): run source-qualified convection and
  material-following radiation on a layer stack, a saved drape or a complete motion history. Reports
  retain the exposed face temperature, separate signed heat contributions and reference-mass storage.
- [Material studies](docs/material-scenario-studies.md): compare substitutions through shared scenario
  execution and explicit objectives, retaining the material and geometry used by each result.
- [Material treatments](docs/material-treatments.md): apply source-qualified shrinkage or compensate
  cutting patterns in the grain frame, using explicit before/after material states. Five measured
  denim pairs are included; missing mechanical and process evidence remains visible.
- [Production sewing](docs/sewing-production.md): schedule operations across garment copies, share
  qualified setups, select recipes against batch totals and emit the actual ordered stitch program.

Try the self-contained synthetic heat example (its numbers demonstrate the solver, not a real fabric):

```sh
cargo run -p ftx-cli --bin ftx-materials -- thermal-transient \
  tests/fixtures/materials/synthetic-transient-exterior.json
```

---

## TL;DR

**The problem.** An AI image model will happily draw a convincing pattern sheet for a toddler's costume. The
reference implementation audited one: side seams 8 % apart, a sleeve cap shorter than its armhole (it cannot
be set in), printed dimensions contradicting each other by up to 57 %. A pattern has to be checked as
geometry, and then on a body, before anyone cuts cloth.

**What the reference already does.** The Python skill drafts measured patterns, walks every seam, checks
ease against the body, alters patterns, exports industry files with acceptance checks, and folds the pieces up
in Blender.

**What it cannot do, and why this project exists.**
- Its body is a stack of ellipses. The armpit sits 45 mm too high and the crotch had to be special-cased, so
  correct patterns looked wrong in 3D.
- Blender's cloth needs a collider inset (or every girth gains 4.4 cm), depends on the start state, jitters,
  and cannot say whether an elastic waistband holds.
- It needs Python, OpenCV and Blender installed.

**FrankenTextiles** replaces the body with a real parametric body model fitted to the wearer, replaces the
cloth with an incremental-potential solver with barrier contact and Coulomb friction, ports the rest
spec-first with conformance fixtures captured from the reference, and compiles to wasm.

---

## Bodies: Anny, not a dress form

<div align="center">
<img src="docs/images/anny-bodies.jpg" alt="Four Anny bodies: a girl of two and a half, a six-year-old boy, a man of thirty and a woman of thirty" width="760">
</div>

[Anny](https://github.com/naver/anny) (NAVER LABS Europe, arXiv 2511.03589) is a parametric body model built
from MakeHuman/MPFB2 assets that covers newborn to elderly, with height-for-age calibrated to WHO data. Its
code is Apache-2.0 and its assets CC0. The picture shows four bodies from it at average build: a girl of two
and a half (94 cm), a boy of six (132 cm), a man of thirty (190 cm) and a woman of thirty (176 cm). Six
phenotype parameters (gender, age, muscle, weight, height,
proportions) and 256 local shape changes, twenty of them tape-measure targets (bust, underbust, waist, hips,
neck, nape to waist, thigh, calf…), let it be fitted from age and height alone, from height, weight or BMI,
from a full set of tape measurements, or from photos and video with a sheet of paper for scale.

FrankenTextiles ports Anny's forward model to Rust (gate G1: within 0.05 mm of the upstream model), measures
it the way a tape does (a girth bridges hollows), fits it to the wearer, and reports what it could not match.
Everything it reads off the fitted body rather than measured is labelled `MODEL_FIT`.

---

## Draping that answers the questions that matter

<div align="center">
<img src="docs/images/fold-up-board.jpg" alt="The pieces of a toddler's jacket laid out flat in front of a dress form" width="420">
<img src="docs/images/fold-up-draped.jpg" alt="The same jacket sewn and draped on the dress form" width="420">
</div>

*The reference's fold-up (Blender, analytic dress form): pieces leave the pattern board, roll up, zip together
and drape. FrankenTextiles keeps the animation and the metrics and replaces both the body and the solver.*

<div align="center">
<img src="docs/images/bolero-on-anny-92cm.jpg" alt="The same drafted bolero sewn and draped on a realistic 92 cm toddler body, front, side and back" width="840">
<img src="docs/images/trousers-on-anny-92cm.jpg" alt="The drafted zouave trousers sewn and draped on the same toddler body: gathered waistband, full legs, gathered cuffs below the knee" width="840">
</div>

*The same drafted bolero and the zouave trousers, sewn and draped by FrankenTextiles on an Anny body of the
reference wearer's age fitted to the wearer's size-chart measurements, each held to the chart's own uncertainty
(2.5 years; drape pose with straightened arms; with the fitter of 2026-12-01 all 21 land within one chart standard
deviation except the shoulder, 9.2 mm short of a ±6 mm value, and the chest lands 22.7 mm under its ±30 mm value:
see franken-textiles.com/fitting/): seams welded, barrier contact with Coulomb
friction, 12 sewing and 36 draping steps of 1/24 s (`cargo run --release -p ftx-drape --example
drape_drafted -- OUT zouave_trousers-920`). Neither raises a fit flag; the trousers' waistband and cuffs
end within 7 mm of where they were drafted to sit. On a body fitted to stature alone (62–75 mm smaller
round the chest, waist and hip) the same trousers slid 63 mm down. The body is synthetic; no real child is
measured or shown in this repository.*

The drape solver (plan §11) minimises an incremental potential each time step: inertia, an orthotropic
membrane rotated to each piece's grainline, bending, a tension-only elastic, seams welded exactly, Incremental
Potential Contact on the gap minus the cloth's real thickness, and lagged Coulomb friction, with a projected
Newton solve and a line search capped by continuous collision detection. That makes questions answerable that
the Blender sim could not answer:
- **Does the elastic hold?** A ring on a cylinder holds iff the hanging weight is below `2πμT`; the solver
  reproduces that (KAT 4) and judges a waistband by it: the elastic's tension on the body against the
  garment's weight (KAT 7, the elastic ladder).
- **Is it tight?** Check simulated clearance and hoop strain against the fitted collider. Compare
  the collider's girth with the target before drawing conclusions about the wearer.
- **Is it settled?** Every Newton step must converge, and gravity draping requires three consecutive
  accepted endpoints at at most 1 mm/s. The legacy drift metric is reported separately. An ordinary drape takes those
  three steps after its fixed schedule, with an eighth of the friction smoothing speed and a finer Newton tolerance: at
  the schedule's own, a test ring loaded to 1.9 times what friction can hold did not move (`ftx-ghzk`). In six children's
  trouser drapes compared point by point, the extra steps left waistbands, cuffs and hems where they were to 0.1 mm;
  the largest move of any point was 2.6 mm. "Settled" still means slower than 1 mm/s, not proven balance, and not the
  only place the garment could rest: solving the whole drape with a ten times finer tolerance put one child's waistband
  5 mm lower, a difference made in the first sewing step. Optional paired sewing schedules expose sensitivity to sewing
  duration; perturbed-placement robustness remains unqualified.

Every metric and flag of the reference (seam closure, ring strain, contact, slip, hem balance, ride-up, band
positions) is kept with the same gating/advisory split.

---

## The four claims

| Claim | Meaning | What establishes it |
|---|---|---|
| **Parity** | A ported subsystem reproduces the reference | Fixtures captured from the pinned reference |
| **Physics** | The solver behaves like cloth where the answer is known | Known-answer tests |
| **Fit** | A garment fits a real person | A muslin or a dressed photo. Nothing computed does |
| **Performance** | A workload runs in a stated time | A benchmark with machine, inputs and spread |

They are never averaged into one number. A drape with no gating flags is a prediction, not a fit.

---

## Architecture

```text
 tape, photos, video, age/BMI ─► ftx-measure ─► fused measurements (value, σ, provenance)
                                      │                 │
                                      └──────► ftx-body ─► fitted body + landmarks + MODEL_FIT values
                                                   │
 idea / pattern JSON / sheet image ─► ftx-pattern, ftx-trace ─► pattern ─► flat validation
                                                   │                │
                                                   └──► ftx-drape ◄─┘ ─► drape report, frames, 3D viewer
                                                                     │
                                                                     └─► ftx-export ─► PDFs, SVG, DXF, HPGL,
                                                                                       cutter, DST, checks
```

`ftx round` runs the measurement gate, the flat validation, the drape and the exports, and writes one round
directory whose verdict names its basis. The browser page runs the same crates as wasm.

The Pattern Workbench reads uploaded pattern, fit and primary measurement files as strict UTF-8
JSON, up to 64 MiB per file. Their original text and the submitted style JSON reach Rust without
JavaScript rewriting integers, signed zero or integer/float distinctions. Rust still applies its
ordinary validation, numerical limits and canonical output formatting; this is not arbitrary-precision
JSON support. Invalid encoding, a BOM, malformed JSON or an oversized file refuses the round.

Use **Reopen a saved cut** to pick a ZIP from **Download everything** (up to 256 MiB) or select
`pattern.json`, `fit_spec.json` and `measurements.json` together. The files appear in the ordinary
input controls. The workbench recomputes measurement readiness, flat checks and exports with
today’s date and your current export options. It leaves the original download alone. A ZIP that
used a model needs the matching local model again. Review any saved fit, confirm its wearer and
press **Draft and check**. A loose trio carries no separate model or fit report. Keep round ZIPs
private because they contain measurement records.

After a round, **Alter the current pattern** offers six guided operations including
slash and spread, moving a vertex or a curve control, seam truing, sleeve-cap ease and curve-shape transfer. The
controls list the current pattern's actual pieces, vertices, seams and physical instance edges;
curve transfer can also use another local pattern file. **Apply alteration and check** starts a
fresh ordinary round with the changed pattern and current fit contract. Download the exact altered
pattern, or undo the last alteration and check again. A refused operation keeps the working pattern;
new source files or changed inputs invalidate pending results and old exports. Direct alterations
accept patterns up to 4 MiB, 128 drafted pieces and 8192 drafted edges. Flat checks, measurement
readiness and any subsequent drape retain their separate verdicts.

To reprint just a sleeve or another changed piece, open **Find print pages by piece**.
Choose A4 or US Letter, then tap the pieces on the map or check their names. Clear the
selection for the full pattern. Download the original PDF and print page 1 at **Actual size**.
Measure both test squares across and down before entering the suggested pages in the print dialog.
Page ranges skip blank placeholders and cover the full rectangle around each selected cut outline.
Some sheets can include parts of other pieces. Keep the pages for each piece from one PDF.
Recheck the mating seams before combining an altered piece with an earlier cut.

Open **Plan fabric for this cut** below the downloads to estimate a single-ply woven layout.
Enter the full roll width in millimetres, including both selvages. Check the number of garments,
piece gap and margins before choosing **Estimate on this roll**. The planner expands pairs and
folds, follows the marked grain and uses the round’s seam allowances. A piece too wide for the
usable width stops the plan. The optional tighter layout has a fixed search budget.
Allow separately for lining without its own cut pieces, shrinkage and print matching.

The entered width is an estimate on a separate layout copy. Keep the original round for fitting
and draping. Use **Choose materials** for patterns with material selections or different cutting
labels. Download **Layout-only pattern** and **Layout settings** to reproduce the plan and
full-size SVG locally with `ftx materials cut-plan roll-pattern.json roll-options.json --json` and
`ftx materials cut-svg roll-pattern.json roll-options.json 0 roll.svg`. The SVG is a planning
preview. Check the flat warnings and a muslin before committing cloth.

For fabric you already have, choose **Check a remnant**. Enter a stock ID and the dimensions of
a rectangle with the grain running up its length. Measure each interior defect from the lower
left corner, right and then up, and enter its width and height. The margin protects the edges
and defects. The piece gap separates cuts. A failed search leaves open the possibility that a
different arrangement will work. Unused area can be scattered across several scraps.

If a piece won’t fit, try entering **100** for **Maximum earlier placements to undo**.
This lets the planner move pieces from the current layout to make room. Leave the box blank to
keep its first choices. The planner stops at the first complete layout and reports how many
placements it undid. Reaching either search limit without a layout leaves the inventory intact.

Keep **Allow 180° turns** off for nap, shading and one-way prints. For cloth that can face either
direction, allowing a half-turn keeps the fabric face up and reverses the grain arrow. Check the
listed pieces against the layout. This choice applies only to the current fabric and cut.

Save the **Layout-only pattern** and **Original inventory** to replay the layout with
`ftx materials stock-plan remnant-pattern.json stock-request.json --json`. **Remaining stock**
reserves the outlines of all planned cuts. Use it as the next inventory only if you cut exactly
as shown, with the same frozen material selection. Keep the original inventory until then.

To use that fabric again, check the next cut and choose **Use remaining stock**. Open the
latest `residual-stock-request.json` downloaded here. Verify the stock ID, dimensions and
number of earlier cuts before entering the number of **new** garments. The workbench keeps
the original grain, defects, occupied outlines, material, gap, margin and search step.
Choose any placement retries and half-turns again for this job.
The new cut supplies its own seam allowances. Grey regions mark earlier cuts and red marks
defects. Save the new **Remaining stock** file for the next job. For mixed inventories,
nonrectangular stock or other material selections, use **Choose materials**.

Use **Find a cut piece** above the roll or remnant layout to highlight a placement in gold.
Copy 0 is the first garment. Measure right and up from the bottom left of the face-up fabric
to locate both ends of the grain arrow. Check the full cut outline, margins and any defects
before cutting. The displayed limits include allowances and outward tabs and round to 0.1 mm.
The downloaded cut plan retains the original coordinates.

**Show print pages for this piece** selects the matching paper template in the page finder.
The layout uses one layer of fabric. Trace both halves of a half-pattern across the fold line.
For a mirrored left piece, flip the paper. A 180° turn rotates the template on the same face.

To find the matching piece on the cloth, select a cut piece and choose **Match a seam on
this piece**. Gold marks your selection and blue marks its partner in the same garment copy.
Use **Go to** to swap between them. Both edges of an underarm seam may be on one sleeve.
Check the named edges and walk side B in the indicated direction, even when the cloth layout
turns a piece. **Show print pages for both pieces** combines the required sheets and lists
how to use each paper template. Always check the PDF scale on page 1 before printing the rest.

Open **Seam walk and truing** to find the two edges to join and the direction to walk side B.
The panel opens automatically for a warning or failure. Follow the seam lines from the start of
side A. Check each notch in order. A positive residual means extra length on A after accounting
for the ratio. Opposite errors between notches can cancel even when the total residual is zero.
If the notch counts differ, check the marks on both pieces before distributing the ease.

Choose **Show sewing lines** under a seam or select that seam on the cloth layout. The
two dots meet at the start and the two squares meet at the finish. Drag **Walk both sides**
to follow the curves together. The rings interpolate within each pair of edges from the
checked GarmentCode export. Use the printed notches for alignment. The drawings show the
pattern orientation without allowances, each scaled to its box. A seam omitted from the
export (for example, a piece with `sim: false`) still has its written walk.

To locate matching pins, enter millimetres from the dot on either sewing line or move the
slider. Choose **Mark pin pair** to keep that position. **Mark quarters of A** adds three
evenly spaced marks on A and finds their partners on B. The two sides can reach a notch at
different fractions of their lengths. Follow the dots even when the walk reverses side B.

Choose **Mark paired notches** to add the pattern’s own matches. Notch numbers follow
sewing order and correspond to the intervals in the seam check. You can combine them
with quarter marks or individual pins. The button appears only when each authored
notch pair can be located at one shared split in the checked export. Nearby marks may
merge in that export. Always check the paper pattern before pinning.

Read the bold distances from the start. Each interval gives the lengths since the previous
mark and which side has more cloth to distribute. This raw difference includes intentional
ease or gathers. The seam verdict above accounts for the specified ratio separately.
Distances use the checked seam lengths and approximate positions on the exported curves.
Displayed values round independently to 0.1 mm. A notch-count mismatch disables pinning.

Pins follow the seam between the cloth layout and the seam walk, including other copies
of the same cut. Download the muslin worksheet before changing the cut or running a new
check. Pins stay out of the pattern and round ZIP.

When a named seam fails its length check, choose **Compare repairs** to try moving
either end of side B. Start and end follow B’s own edge order, so on a reversed
seam the walk starts at B’s end. Each trial checks the changed pattern against the
same body and export settings. Look for new failures on adjacent seams, their mirrored
copies and corners. A change at the underarm can fix the side seam and spoil the sleeve.
The comparison leaves the current cut and its downloads intact. Choose **Apply** on
one result to recheck that cut, or leave both alone. For a mirrored copy, true the
drafted side. Check misplaced notches separately.

Under **Alter the current pattern**, choose **Keep the current cut open while trying
changes** before editing to keep using the original downloads, pins and fold. Set up
any of the six operations and choose **Preview alteration**. The workbench checks
the proposed pattern with the same measurements, fit contract and export settings.
It shows the trial’s flat, measurement and export results separately. Even a failed
seam can produce valid files.

In the preview, compare the dashed checked outline with the solid trial. Choose
a template, a shared corner and either the cut line or the sewing line. The table
reports trial minus checked in millimetres. On the 92 cm chart bolero, for example,
moving `front` vertex `side_hem` down 12 mm (`x = 0`, `y = -12`) lengthens both mirrored
front side seams by 12 mm. Both fail. Try `y = -2` from the same starting cut and
both pass with a 2 mm residual. Neither trial changes the saved reference or worksheet.

**Apply alteration and check** runs the selected edit and replaces the working cut
if the operation succeeds. Fold the new cut separately. Without the keep-open option,
editing withdraws the previous results. You can still preview against the last checked
pattern. Run **Draft and check** to restore its results without applying the edit.

To compare cuts **without a body model or a fold**, open the Pattern Workbench on localhost or
HTTPS. After a scaled round, select **Keep this flat pattern to compare cuts** under **Finished
measurements**. Alter the pattern or change a style dimension and check again. The table shows
current minus reference for finished lengths, ease, both sides of each seam and their residuals.
Notch residuals compare intervals by position in the walk. A different count leaves the change blank (—).
Out-of-band results stay visible even when unchanged. Keep the same garment, piece and seam
definitions, saved fit contract, measurements and any selected flat-check body. A mismatch
explains which inputs changed. Choose **Forget flat reference** to start over.

If both cuts are already saved, reopen the newer cut first. Under **Finished measurements**,
choose **Compare with a saved cut** and select the earlier ZIP or its three source files. The
workbench rechecks the earlier cut without replacing your editable pattern, undo history or
downloads. For model-based comparisons use both original ZIPs and the same local body sources.

**Compare paper patterns** overlays two checked master outlines at the same scale. Pick
a template and a shared corner under **Align at**. The dot pins that corner on both pieces.
The dashed line is the reference. The solid line is the current cut. Switch between the
sewing line and the cut line with notches. A square marks the current position of the
shared corner that moved farthest relative to the pin. Its offsets use the draft axes,
positive right and up. Try aligning a lengthened sleeve at the cap, then at the cuff.
The pin changes the apparent movement of each corner. The outline dimensions stay the same.

**Show print pages for changed templates** selects the current paper pieces whose cut,
sewing or notch paths differ. The comparison ignores placement on the sheet and allows
0.002 mm for rounding the sampled paths. A different sampling can also flag a change.
Check grain, labels, internal markings and mating seams separately. A mirrored pair shares
one template. Use the same fold mode for both exports. A saved cut is re-exported with
the current settings. To compare different seam allowances, hold the first cut in the tab
before changing the allowance. Print from the checked PDF at actual size.

For one cut or a matching pair, **Download muslin worksheet** saves a separate HTML file
with the seam walk and any corners that need truing. Identical walks appear once for both cuts.
Choose **Include this view** to keep the selected paper comparison in the two-cut worksheet.
The worksheet includes pinned seams from the current cut even if you close their guides.
Leave **Show sewing lines** open for any additional seams you want illustrated. You can move
the rings, add or remove pins offline and print the distances beside the drawings.

Before sewing, use **Check the cut fabric** to find misplaced marks. Measure
along each sewing line from its start dot without stretching the fabric. For
each pin, enter the two distances in millimetres on one line, A first, then
B, separated by a space. Finish with a line for the two end squares. With
no pins, enter just the totals. The worksheet compares each span with the
printed chart, allowing for the extra length already in the design. A pin
3 mm too far along A can give +3 mm in one span and −3 mm in the next,
even when both totals match. If you change the pins, restore the old chart
or clear the readings and measure again.

Keep the worksheet with each round ZIP and labelled piece map. Open it offline to print a blank sheet or
enter repeated finished-garment readings in millimetres, one per line. The worksheet shows the
finished range implied by the ease targets, the mean and spread of your readings, and how far
the sewn dimension differs from the prediction. It counts readings below, inside and above
the range separately. Readings within 0.05 mm of a limit are marked for review because the
reported body dimension, including any scale and offset, is rounded to 0.1 mm. Check the
uncertainty of the original body measurement separately.

To check how the body measurement affects ease, use **Recheck the body
measurements** in the worksheet. Take the tape off between readings and enter
the full measurements in millimetres, one per line. Leave unknowns blank.
**Round basis** identifies the sources used for each original body value.
For a model-based cut, the model supplies the predicted dimensions. Hand
and foot passage retain their separate sources. New readings stay on the
worksheet and leave the measurement gate unchanged.
Each point uses its own scale and offset from the fit contract. For example,
one head girth supplies both the opening and the diameter used for the fez.

Suppose a sleeve was drafted to 335 mm using a 320 mm arm length. The sewn
sleeve averages 334 mm, so it is 1 mm shorter than predicted. If the new arm
readings average 332 mm, the sewn ease is 2 mm. The original comparison still
shows 14 mm against the round's arm length. The repeat extremes combine the
smallest garment reading with the largest body reading and vice versa. They
show when the readings straddle an ease limit. They do not estimate uncertainty
or change the checked pattern.

For two cuts, compare the observed change with the predicted change. A sleeve predicted to
lengthen by 50 mm that actually lengthens by 53 mm has a +3 mm difference. A missing or
invalid reading leaves the comparison unavailable. The flat verdict stays as originally checked.
Assess fit separately on the wearer.

Choose **Save editable copy** to keep the readings and notes in a new, self-contained HTML file.
Reopen that file to continue. Keep both the blank and filled worksheets private. Nothing is
saved automatically. Use **Print or save as PDF** for a paper record.

After a gravity fold, open **Check how the cloth settled**. Read the last peak speeds
alongside the quiet limit, Newton correction, force residual and drift check. A solver can
accept a small correction before the cloth moves, so zero speed alone can be misleading.
Choose **Recheck with 10× tighter Newton tolerance** to repeat the full fold locally.
The original viewer, report and cut reference stay in place. The second run has its own
report, settings and viewer. For matching bodies and meshes at the same gravity time, compare
hem rise and the maximum and root mean square differences in final vertex positions. Seam
copies count separately. Extra settling can give the two runs different end times, in which
case the page withholds the position comparison. Check each run's drape gates separately.
This tests sensitivity to one solver setting. It cannot establish static equilibrium or fit.

When a shift is detected and the viewer has a body height reference, choose **Inspect both
folds in 3D**. The section opens at the height of the most displaced vertex in the tighter
fold, rounded to 0.1 mm. The pink line traces the original. Switch between garments from
the same camera or save the pair to inspect offline. The section shows the whole slice.
The maximum displacement can include movement along the surface and across the slice.

To compare drapes, fold a single-material garment and select
**Keep this fold to compare cuts**. Change the cut, run the checks and fold again. Keep the same
fit contract, simulated pieces and seams, measurements, body, pose, material and fold settings.
The comparison shows changes in flat dimensions and ease alongside simulated hem rise and band
shift. To take these predictions to the sewing table, keep both the flat pattern and its fold
before changing the cut. Fold the second cut, then download the muslin worksheet. It includes
matching folds, material basis, flags, settling evidence and the model's signed differences from
the supplied tape targets. Positive values mean the model dimension exceeds its target. Keep
the full simulation report for uncertainties. A changed comparison basis withholds paired fold
predictions. Check each drape gate even when the cloth settles. Physical fit still needs a muslin.
The reference stays in this tab until you choose **Forget reference** or leave the page.

For a standing fold, **Mean hem height above standing base** measures the final edge relative to
the lowest point on the displayed body. The report's raw `hem_heights_mm` uses the pose origin,
which can be above the hem. **Hem rise** measures movement from the initial wrap. A positive
change in height means the new hem hangs higher.

In **Check the hanging hem**, keep the form on a level base. Match the
**Simulated pose** on the worksheet, including the arm angle on each side
and whether the hands were open or tucked. Left and right are the wearer's.
Record any pose differences with the observations. Take vertical
readings at several evenly spaced marks along each named finished edge, including both ends.
Enter one mean per dressing in millimetres. The marks approximate the solver's average over
mesh vertices. Record zero for contact with the base and leave hidden edges blank. A bent pose,
missing body reference or below-base prediction supplies no measurement target. Treat gated or
unsettled predictions as provisional.

To fold both cuts side by side, choose **Keep this flat pattern to compare cuts**
before editing. Change the pattern and check again. For two saved patterns, open the
revised ZIP and select the original under **Compare with a saved cut** instead.
Both cuts need drape placements, the same garment pieces
and seams, identical measurements and fit targets, and the same flat-check body. Load
the local body model, choose the fold settings once and run **Fold reference cut** and
**Fold current cut** in either order. Only the current cut is editable. For example,
keep a checked bolero, change `sleeve_extra` from 15 to 65 mm and check again.
Undoing the change hides the second fold button. **Forget flat reference** releases
the saved pattern. An independently kept fold stays available until you forget it.

For the fixed Garden sundress study, **Compare both cuts in workbench** opens the pair
from the fitting room. Choose **Drape reference cut** and **Drape current cut** to use
the study settings. For tape fitting, include age when redrafting.

The workbench keeps both sets of downloads for the active pair. Save them before
editing inputs, forgetting a cut or leaving the page. Each fold includes
`fold-settings.json`, even with the default settings. Reference filenames start with
`reference-`. With matching fold settings and body, choose **Compare cuts in 3D**.
The viewer starts at the fitted waist when the cuts share a reading there. Otherwise
it starts midway up the current garment. This exploratory section leaves the worksheet
unchanged. A dash means the centreline reading is unavailable.
Use **Show reference garment in 3D** to switch without moving the camera. The change is
current minus reference in either solve order. **Return to last drape** reopens the
individual recording that finished last. Earlier viewers let you switch between
recordings with a camera reset. They do not overlay the cross-sections.

To reuse a custom fold, open a checked pattern and choose **Load custom fold settings**.
Select the saved `fold-settings.json` from either cut or from Materials. The controls
are editable before you start the next fold. Loading clears the current drape and its
downloads. A rejected file leaves them intact. To reproduce a result, use the same
pattern, measurements, fit contract, material, model and any accepted fit or NeDO
weights. Settings alone contain none of those sources. The fixed Garden study has its
own buttons above the custom controls.

For trousers, try **Hip angle per leg** in Pattern or Materials. Enter 6 to turn
each thigh outward by 6° or use a negative angle to draw the legs together. The
angle applies in full at every leg fraction. Return to standing with fraction 1
and angle 0 for waist and hem readings referenced to the standing body.
Materials saves the settings for both neutral and posed folds. A change in pose
can change the drape even when the flat cut stays the same.

**Find a pattern edge.** Tap the cloth in a new fold viewer to pause it, or choose
an edge by name below the picture. The orange line follows that physical edge on the
garment and on its flat panel. The dot marks where you tapped. The viewer measures
the straight-line distance to the nearest sampled edge of that panel in the displayed
pose. A fold can bring a distant edge close. Turn the garment and check the outline
before deciding what to change.

On a current fold in Pattern Workbench, choose **Edit** beside an endpoint to
select that vertex in the original draft. Both movements start at zero. For example,
`sleeve.L / hem` selects the drafted `sleeve` piece. Moving an endpoint also changes
the matching right sleeve. Enter the change in the draft's axes, choose **Apply
alteration and check**, and inspect both sleeves and their adjoining seams.
Saved viewers and comparison recordings support inspection only. Earlier recordings
without a panel map still play. To rebuild one from a saved native simulation, use
`ftx viewer SIMDIR --pattern PATTERN.json --out NEW.html` with the original pattern.

For standing drapes with a fitted waist height, **Measure a cross-section** in the viewer
shows the first cloth crossing at centre front and back. Changing the height in the viewer
leaves the worksheet at the fitted waist. On the physical form, record contact as zero and
leave a gap blank if you cannot measure it without moving a fold. Repeated readings and
the observed change between cuts are kept separately from flat garment ease. Negative
simulated gaps indicate penetration and have no physical measurement target.

To compare two finished drapes offline, open the current `fold_viewer.html`, expand
**Measure a cross-section** and choose **Compare with a saved viewer**. Select the
earlier HTML file as the reference. Both recordings need the identical body mesh
and pose, plus physical replay frames. The garment meshes can differ. Switch
**Show reference garment in 3D** to inspect seams or strain from the same camera.
The solid blue and dashed pink outlines show the current and reference sections.
Change is current minus reference, calculated before rounding. The viewer reads
the selected file locally. Check the two simulation reports for differences in
materials and settings. The viewer compares geometry only.

Choose **plain cloth** to see folds without seam or strain colours. The swatch
colours both cuts alike. **Finish** changes the form's display colour. Turn off
**Trace height on garment** for an unobstructed view. These choices leave the
recorded geometry, measurements and material properties unchanged.

At the final frame, **Save comparison** downloads one private HTML file. It
reopens offline with the selected cut, camera, colours and section height.
**Reset height** returns to that saved plane. The file contains the body,
current replay, final reference mesh and both sets of warnings. Keep the
original reference viewer for its animation. Removing a reference from the
open page leaves any files already saved on disk intact.

To reshape a curved seam while keeping its endpoints fixed, move an individual Bézier control in
millimetres along the drafted piece’s x/y axes. For example, this moves the second cubic control
on the bolero sleeve’s front cap 2 mm to the right. Quadratic edges have control `0` and cubic edges
have controls `0` and `1`, in the edge’s authored direction. Edge notches keep their arclength fractions.

```sh
ftx alter move-control pattern.json --piece sleeve --edge cap_f --control 1 --dx 2 --out sleeve-revision.json
```

The browser export `alter_pattern` accepts the operation as JSON text, for example
`{"op":"move-control","piece":"sleeve","edge":"cap_f","control":1,"dx":2,"dy":0}`.

---

## Workspace crates

| Crate | Responsibility |
|---|---|
| `ftx-core` | Units, deterministic maths, curves, polygons, `PyJson`/text/pole helpers, schemas, refusals |
| `ftx-pattern` | Pattern model, validation, alteration, drafting, source-bearing material catalog & laws |
| `ftx-body` | Anny forward model, tape functionals, fitting, poses |
| `ftx-measure` | Catalogue, priors, fusion, readiness, photo scale, photogrammetry |
| `ftx-drape` | Garment scene, contact cloth solver, multiphysics transport, qualification, metrics and flags |
| `ftx-export` | SVG, PDF, DXF, HPGL, cutter, GarmentCode, DST, cutting/sewing planners, acceptance checks |
| `ftx-trace` | Tracing pattern sheets, printable calibration references, raster decoders |
| `ftx-cli` | The `ftx` and `ftx-materials` binaries |
| `ftx-wasm` | Browser bindings for the five local HTML workbenches in `web/` (`index.html`, `materials.html`, `photo.html`, `trace.html`, `knit.html`) plus static printable references in `web/calibration/` |
| `ftx-conformance` | Oracle, known-answer, property and determinism tests |

Ten crates with a fixed dependency DAG (`core <- pattern, body, measure`; `core/pattern/body <- drape`;
`core/pattern <- export, trace`; `everything <- cli, wasm, conformance`) and no new crate without explicit
approval. Plan §25 deliberately expands scope beyond the initial garment-only port into source-bearing textile
materials, thermal/moisture transport, and manufacturing planning; arbitrary line-count ceilings are retired by
maintainer decision so tests and verified capabilities are never trimmed to hit a line counter.

`#![forbid(unsafe_code)]` everywhere. No Python, PyTorch, BLAS or C/C++ at runtime. Numerical code lifted
from [frankensim](https://github.com/Dicklesworthstone/frankensim) (sparse LDLᵀ, orthotropic membrane,
barrier function, deterministic elementary functions) carries a provenance header per file.

---

## Install

The installer selects the latest published release, now `v0.1.2`, and the commands below run on it.
If you have `v0.1.0`, run it again: that version rejects `--feet`, `viewer --export-gv` and
`bench-kit --preset`.

```bash
# Linux, macOS, Windows Git Bash: the prebuilt ftx and ftx-materials for this OS and CPU
curl -fsSL "https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.sh?$(date +%s)" | bash
# ... plus the converted Anny 0.6.1 body model (145 MiB) that drape, place, body and qualify need
curl -fsSL "https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.sh?$(date +%s)" | bash -s -- --body-model
```

Windows PowerShell: `irm https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.ps1 | iex`
(into `%LOCALAPPDATA%\Programs\franken_textiles\bin`, added to the user PATH).

The installer takes the newest release and the archive for the OS and CPU architecture:

- Linux x86-64 and arm64, needing glibc 2.28 or newer.
- macOS on Apple silicon and Intel.
- Windows x64 and arm64.

It checks the archive against the release's `SHA256SUMS`, and its minisign signature when `minisign` is
installed (`--require-signature` makes that mandatory; the public key is [`minisign.pub`](minisign.pub)). It runs a test draft on this machine before
installing into `~/.local/bin`.

Releases are built and signed with dsr, using `--profile dist --features parallel`: fat LTO, and the
parallel solver gives the same bits as the serial one. `install.sh --check` compares the installed build
with the newest. With no build for the machine (musl, older glibc), or with `--from-source`, it builds
with `-C target-cpu=native` instead; `--help` lists the rest. From a checkout:
`cargo build --profile dist --features parallel -p ftx-cli --bins`.

## Command surface

```bash
ftx draft zouave_bolero --measurements M.json --out DIR        # a measured draft (pattern.json + fit_spec.json)
ftx round WS --pattern DIR/pattern.json --measurements M.json --sim --export  # gate + validate + drape + exports
ftx qualify --ws WS                                            # three chest qualification bands (-20/0/+20 mm)
ftx body --measurements M.json --out DIR                       # fit Anny to tape measurements and write body.obj
ftx measure fit-body OBS.json --model MODEL.ftxbody --out accepted-fit.json  # prepared multi-frame observations
ftx place P.json --measurements M.json --out NEW_DIR           # look before draping: stills and numbers of the wrap and the pre-sewn start, no solver
ftx drape P.json --measurements M.json --fit F.json --out DIR  # garment drape (--hands convex|..., --feet convex|ankle)
ftx viewer SIMDIR --export-gv out.ftxgv                        # one viewer action per invocation
ftx viewer SIMDIR --export-y4m out.y4m
ftx viewer SIMDIR --diagnose-wrinkles
ftx export all P.json --out DIR                                # all files + 51 acceptance checks
ftx import garmentcode G.json --out NEW_DIR --annotations A.json # evaluated panels + optional sewing annotations
ftx trace sheet.png --out DIR                                  # trace a PNG/JPEG/WebP pattern sheet
ftx materials list --json                                      # inspect source-bearing textile catalog records
ftx-materials bench-kit --preset plan-25-trio --out NEW_DIR    # Plan §25.1 3-archetype physical bench binder (linen/leather/knit)
ftx-materials bench-ingest-trio DIR --pattern P.json --measurements M.json --out NEW_DIR # replay measured bench trio on one garment
ftx knit --help                                                # swatch, draft, measured, outline, pullover, shape, shell, verify, export, import-rve
ftx knit import-rve CARD.json --card-sha256 HEX --json           # check exact file bytes and import simulated laws as estimates
ftx dye --help                                                 # swatch, plan, optimize (--transport-model gaussian|porous), verify, export
ftx nedo inspect WEIGHTS.ftxnedo --json                        # inspect .ftxnedo/NEDW weights; `ftx nedo digest --json` checks determinism
# Local Anny suite & fingerprinted native G2 harness: bash tools/run_anny_tests.sh | bash tools/bench_native_g2.sh
# Optional native-only AVX2+FMA CPU kernels for NeDO & sparse LDLT: cargo build --release --features frankentorch
```

Use `ftx ... --json` for a stable CLI envelope. The separate `ftx-materials` tool emits JSON
directly. For example, `ftx-materials bench-kit --preset plan-25-trio --out NEW_DIR` rejects
an added `--json` flag. Use `ftx materials bench-kit --preset plan-25-trio --out NEW_DIR --json`
for the envelope.

### Plan and record a swatch test

In the [Material Workbench](web/materials.html#benchKitPreset), choose **My own specimen and lot**.
Generate the cut list and printable checklist, then check the design before cutting. Both steps use
the same request. To replay it locally, run `ftx-materials bench-kit bench-kit-request.json` and
`ftx-materials bench-kit bench-kit-request.json --check-design`.

For a single kit, open **Lay out swatches on a roll or remnant** before generating the worksheet.
Enter the full width, gap and margins in millimetres. For a remnant, tick the box and give it a
stock ID, length and placement grid. Measure a clean rectangle wholly inside the usable material.
Align its length with the 0° direction you chose for the test, such as warp, wale or a hide’s
backbone. Use the [finite stock planner](docs/finite-stock-cutting.md) for irregular outlines or defects.
If the placement search fails, check the dimensions and try a finer grid. The worksheet is still available.

Open **View cuts and downloads**. The coloured map gives each cut its own ID. The six bending
strips (B) form a FIT and a CHECK pair at each of 0°, 90° and 45°. Weighted strips (S) follow
the directions in your kit. Mark 25 mm grips at each end and set the CHECK strips aside.
Use the worksheet dimensions for cutting. The map is a diagram. The roll length is an estimate
for one ply, without seam allowance. To replay, run `ftx materials cut-plan bench-pattern.json bench-options.json --json`
or `ftx materials stock-plan bench-pattern.json bench-stock.json --json`. Only use
`bench-remaining.json` if the cuts match the plan. It reserves their complete outlines.

Choose **Record or edit observations here** and start a blank record from the kit. Verify the lot,
supplier and surfaces. With a layout, **Start with the cut IDs** fills the square and strip names,
roles and strip directions. To resume later, open `bench-cut-observations.json` as an incomplete draft.

Set aside the two mass squares marked CHECK. Under **Weighed squares**, keep one row per cut.
Measure each square’s actual width and length in mm, tare the scale and enter net grams.
For example, the synthetic row `M01_FIT, FIT, 100, 100, 2.10` gives 210 g/m².
The recorder multiplies grams by 1,000,000 for g/m² or 1,000 for kg/m², then divides by
the measured area in mm². Enter the instrument uncertainty in that **areal** unit. The recorder
does not estimate it from scale resolution or nominal cut dimensions. If you already have
areal readings, clear the square rows to enter the FIT and CHECK lists directly.

Saving keeps the square rows in `conditioning.notes.scale_id_role_width_mm_length_mm_mass_g`
and the converted readings in the two ordinary mass arrays. The recorder checks their agreement
when reopening. A blank measurement leaves a null entry in the draft. The CLI and browser also
check the rows when ingesting a file. Keep each numbered square in its printed role and use
it only once. Keep the original observations with your results.

Measure actual width and free gauge on each strip. Repeat its row for each additional load.
Enter the actual conditions, uncertainties, readings and independent CHECK
limits. Mark practice data as synthetic before saving. Review the reported errors and compare the
recorded counts and dimensions against your plan. For printed cantilever and strip IDs
such as `B45_CHECK` and `S0_FIT`, the recorder checks the test, direction and FIT or CHECK
role against the label, including when reopening a draft. The CLI and the browser also
check these labels on direct file ingestion. Passing ingestion alone cannot establish garment fit.

### Check transverse contraction independently

Before testing, set **Maximum absolute CHECK width error** in the strip length unit
(`membrane_strips.max_check_abs_width` in a file). Measure the loaded mid-gauge width
at every CHECK station. The reducer predicts each width at the observed extension
from the 0°, 90° and 45° FIT data. A correct force prediction can still miss the width.
The report lists observations, predictions and signed differences, plus RMS and peak
absolute errors. A missing reading or an error above the limit stops ingestion.

If you record CHECK widths without declaring a limit, the results are diagnostic
only and the material stays unqualified. Omit both the CHECK widths and the limit
to run a force-only check. The transverse FIT measurement is still required.

### Measure a loaded strip from a photo

In **Directional weighted-strip observations**, enter the cut ID, direction, measured
original width, free gauge length, role and applied load in newtons. Leave the final
two columns empty. For example, a row in millimetres might read
`S0_FIT, 0, 50, 150, FIT, 2, ,`.

1. Take a separate photo at each load. Keep a scale sheet in the same plane as the
   marks. Under **Fill a load station from a scaled photo**, choose **Measure in
   Photo Workbench**. Check the scale with a known span and review the uncertainty.
2. Name the distance between the loaded gauge marks `S0_FIT_2N_gauge`. Optionally
   name the transverse span at mid-gauge `S0_FIT_2N_width`. Substitute your strip
   ID and load, for example `S45_CHECK_2.5N_gauge`. Include only that station in
   `photo-measurements.json`. Keep the original image and report locally.
3. Choose **Return to strip recorder** in the photo tab. This sends the measurement
   report to the originating draft and leaves wearer measurements alone. If popups
   are blocked, open the [Photo Workbench](web/photo.html?sample=blank) separately
   and load the saved report in the recorder. Review the matching station and
   estimate policy, then click **Fill matching row**. A 151 mm loaded gauge
   gives 1 mm extension for the example above. The recorder converts distances
   to the record's unit, mm or m. A repeated image, ambiguous load, scale warning,
   nonzero depth offset or occupied reading prevents the import.

The loaded distances and their conditional uncertainties appear below the table.
Assess the common length uncertainty separately, including the free gauge and
other sources of error. The recorder keeps the image digest, distances, uncertainties
and station identity in `conditioning.notes.strip_photo_stations` in the observation
file. Reopening a draft checks that the rows still agree. Use **Undo last photo
reading** before correcting that row. The native reducer also checks that retained
photo entries match the load, dimensions, values and estimate policy. Keep the original
image for independent review. These checks cannot authenticate a photograph.

Using a photo marks the entire strip series as an estimate and enables estimated
output for this record. Undo keeps that classification. Keep a separate draft for
direct instrument readings. A non-practice result without physical qualification
downloads as `bench-unqualified-selection.json`.

### Test two fabrics in contact

For a shell and lining, enter the lining material ID under **Second material ID** when planning
the shell kit. The two U pieces come from the shell. Supply the lining separately. Load your
pattern, inspect the lining's frozen selection and assign it to the lining pieces. In the shell
recorder choose **Use inspected sheet as partner** before measuring. An ID alone cannot establish
which revision you tested.

Record the faces and direction, angle uncertainty and maximum absolute error in the friction
coefficient. Enter at least three steady-slip FIT angles in degrees and one independent CHECK.
Exclude breakaway angles. Ingest the observations to see the mean tangent of the FIT angles,
uncertainty and CHECK errors. The resulting kinetic coefficient is an estimate. Its contact
permission is independent of both sheet permissions.

Assign the ingested shell to its pieces. Choose **Stage this calibrated contact pair**, then
**Freeze selections & bind**. Staging checks both hashes. Keep the observations, both frozen
selections and `bench-interface.json` together. Use `staged-interfaces.json` for the complete
table in a material comparison. Changing either sheet revision prevents a match.
After binding, check the displayed friction matrix. Each diagonal entry describes the same
sheet sliding against itself. Read across a row to see its contact with the other sheets.
If contact is unavailable, the workbench shows the reason from the drape engine.

Reopen a saved draft and reattach the same inspected lining to prepare the pair again. The
guided recorder handles one partner. Files with several partners or no saved partner hash retain
their original series for diagnostic checks. Use the complete-file workflow to edit those series.

### Import an evaluated GarmentCode pattern

`ftx import garmentcode INPUT.json --out NEW_DIR` converts evaluated panels and stitches into
`pattern.json`, with an `import.json` report and the original `source.garmentcode.json` bytes.
`--annotations A.json` supplies construction information using `fabric-garmentcode-annotations/1`;
the original annotations are retained, and an included fit contract is written to `fit_spec.json`.
The destination must be new. Successful conversion exits 0 and always reports `REVIEW_REQUIRED`.

The importer preserves line, quadratic and cubic geometry, converts declared units to millimetres,
and keeps every expanded panel as one physical piece. Optional annotations supply grain, seam
allowances, notches, roles, placement and explicit seam ratios; they cannot turn an already expanded
panel into a mirror pair or an on-fold piece. Review the missing-information report before ordinary
flat validation, draping and export checks. Conversion does not establish fit or recover pieces omitted
from a simulation shell. See the [pattern contract](crates/ftx-pattern/CONTRACT.md)
for the supported subset, annotation coordinates and refusal boundaries.

Circular edges can enter the same workflow with explicit approximation limits in the annotations:

```json
{"schema":"fabric-garmentcode-annotations/1","circular_arcs":{"model":"bounded_chord_polylines/1","max_sagitta_mm":0.01,"max_length_error_mm":0.01}}
```

These example limits are authoring choices, not measured manufacturing accuracy. The importer converts
each source circle to one native polyline edge, retaining its source identity, stitch references and
notch fractions. It checks both the maximum geometric deviation and the complete edge's length error,
including a separately reported numerical allowance. The report and native pattern retain the requested
limits, radius, sweep, segment count, lengths and admitted bounds. Missing consent, impossible radii,
unattainable limits and excessive subdivision refuse. Bounds apply to the frozen imported sewing edges;
later alterations, stitch spacing, allowance offsets and drape meshing retain their own numerical behavior.
Minor and major arcs use the source's absolute panel-unit radius and explicit direction flags; no radius
correction or exact-circle claim is introduced.

For an arm or leg panel, annotations must name its physical side explicitly. For example, an
already expanded source panel named `sleeve_left` can carry:

```json
{"schema":"fabric-garmentcode-annotations/1","panels":{"sleeve_left":{"sim":true,"placement":{"part":"arm","side":"L","y0_landmark":"shoulder_tip","y0":200,"x0":30,"theta_deg":-90}}}}
```

Use the actual source panel name and the garment's authored anchors: `x0` and `y0` are millimetres
in that physical panel, and the angle is in its selected body frame. Side selection keeps the
panel's geometry, grain and seam references unchanged; it does not generate another cut piece.
Imported limb roles without explicit placement remain unplaced, with a review note. The current
Anny adapter uses a properly handed reflected right frame for left-side initial placement, with
the same right-derived landmark heights and radii. This enables the native wrap/roll path without
claiming independently qualified asymmetric anatomy or physical fit.

In the [materials workbench](web/materials.html), section 2 accepts an evaluated GarmentCode file
and optional annotations, each at most 4 MiB. Choose **Convert & review imported pattern**, inspect the source mapping,
missing construction information and `REVIEW_REQUIRED` report, then choose **Use imported pattern**
to make that geometry the original pattern for material binding and manufacturing. Conversion alone
does not replace the current pattern. The exact original inputs, converted native pattern and import
report remain downloadable. If annotations supply a fit contract, optionally check **Also select
the supplied fit specification** before adopting the pattern. The exact selected contract appears
under **Fit, exports and mechanical drape**, with a download link; choosing a fit file replaces it.
Pattern-only adoption keeps your manual fit-file choice. Import-source edits withdraw a contract
still owned by that import. Selection does not establish measurement readiness or physical fit.

To inspect the seams before choosing materials, select **Check panels in Pattern Workbench**
after reviewing the conversion. A separate tab opens with the converted panels and stitches.
Check **Also select the supplied fit specification** before opening the tab to include that contract.
Choose body evidence there and run **Draft and check** to walk seams, preview alterations or
print the cut. The materials study stays in place. The new tab keeps its own copy of the panels,
so open a fresh tab after changing the source. The import remains `REVIEW_REQUIRED`.

Without an annotations file, the workbench can create the circular-arc policy from the opt-in checkbox
and two positive millimetre limits. With a file selected, that file alone supplies the policy and the
controls are disabled. The review compares each admitted distance and length bound with the requested
limits; generated annotations are downloadable for native replay. Changing a limit withdraws the old
review and any adopted pattern, just like changing a source file.

The browser uses the same portable importer and Rust-generated JSON strings as the CLI. It preserves
numeric details in downloads and downstream pattern input. Editing either import file withdraws its
old review and, after adoption, that imported pattern and its dependent results. All conversion stays
local to the browser; no pattern or annotation file is uploaded.

---

## Oracles and pins

| Reference | Pin | Role |
|---|---|---|
| The skill's Python implementation | revision `88e03965` (2026-10-12) | Parity fixtures for everything ported |
| Anny | `anny==0.6.1` | Parity fixtures for the body forward model; the converted model data |
| zhojyu/nedo | commit `ef77a7c9` (Apache-2.0, `checkpoints/2026-12-05.pt`) | Parity fixtures for opt-in `NewtonStrategy::Nedo` (`tools/nedo/PIN.md`) |
| frankensim | commit per lifted file | Source of lifted numerics |

Fixtures are captured from the references and never regenerated from the port. A mismatch is a defect until
proven otherwise.

---

## Kill gates

1. **G1 Body**: Rust Anny within 0.05 mm of upstream; fitting recovers synthetic tape targets within 3 mm.
   *Passed 2026-10-12* (FEATURE_PARITY, body model).
2. **G2 Drape**: the known-answer tests pass (ring on a cylinder, ring on a cone, ease sweep, elastic ladder,
   armpit wedge, determinism) and real garments settle on fitted bodies within budget. If not, the Blender
   path stays. *Historical pass, 2026-10-13* (FEATURE_PARITY, dynamics); current qualification remains
   open as described above. Fresh numerical regressions do not replace empirical evidence or benchmarks.
3. **G3 Port slice**: patterns, validation, drafting and exports pass their fixtures; the skill's round runs
   through `ftx`. *Passed 2026-10-13* (FEATURE_PARITY, CLI / rounds).
4. **G4 Browser**: the wasm page reaches parity and drapes a small garment. *Historical pass, 2026-10-13*: the page's
   round equals the reference's on its 25 oracle cases, and the bolero and trousers drape in Chromium
   bit-identical to `ftx drape` (`tools/check_web.cjs`). The ordinary/paired bolero and trouser
   comparisons passed on the November 6 candidate; broader browser qualification remains open in the tracked release work.
5. **G5 Gauntlet**: a convergent multi-round parity, physics and surface audit before 1.0.

---

## Privacy

The usual wearer is a young child. No real person's measurements, photos, videos or name are ever committed;
fixtures are synthetic or the public-prior reference wearer. Everything runs locally, and the browser page
uploads nothing.

---

## Scope boundaries

Not a CAD curve editor, not a fashion renderer, not a body-scanning product, not a general cloth library, and
not a replacement for a muslin. Image generation and Blender rendering stay in the agent skill.

---

## Repository layout

```text
COMPREHENSIVE_PLAN_FOR_THE_DESIGN_OF_FRANKENTEXTILES.md   the technical constitution
AGENTS.md                                                 the operating contract for agents
FEATURE_PARITY.md                                         present / partial / missing / excluded, with fixture IDs
docs/spec/                                                behaviour specifications extracted from the reference
docs/                                                     subsystem design notes (photo, video, drape, materials, trace)
docs/images/                                              README figures
crates/                                                   the ten workspace crates (ftx-core .. ftx-conformance)
web/                                                      five self-contained browser workbenches + calibration/ (ftx-wasm)
showcase/                                                 The Pattern Room Next.js exhibition site (incl. /live/ WebGPU engine & /knitting/)
tools/oracle/                                             fixture capture against the pinned references
tools/body-model/                                         Anny pin and converter
tools/nedo/                                               NeDO pin, converter and PyTorch oracle capturer
tests/fixtures/oracle/                                    captured oracle fixtures
```

---

## Reading paths

- **What and why**: this README, then plan §1–3.
- **Implementing a port**: plan §8 or §12, then the matching `docs/spec/` file, then `FEATURE_PARITY.md`.
- **The body model**: plan §9.
- **The drape solver**: plan §11.
- **Measuring from photos and video**: plan §10.

---

## FAQ

**Why not keep Python?** The reference stays as the oracle until each subsystem is certified. Rust gives a
deterministic solver, a single native binary for the skill, and a self-contained browser wasm module
(22.16 MiB raw / 6.97 MiB gzipped under `[profile.wasm-release]`) without shipping a Python interpreter runtime.

**Why not SMPL?** Its licences are non-commercial, and SMIL covers infants, not the range here. Anny covers
newborn to elderly under Apache-2.0 code and CC0 assets.

**Why not a GPU cloth solver?** Certified engineering drapes stay on the deterministic CPU/WASM IPC
projected-Newton solver (`#![forbid(unsafe_code)]`, real thickness barriers, exact friction, native ==
WASM bit-identity). For interactive dragging in the exhibition, `/live/` (`showcase/public/live/engine/`)
runs a separate fixed-budget WebGPU vertex-block-descent preview (`docs/live-cloth-plan.md`), paired with
"Check this pose" to hand any pose back to the certified WASM solver.

**Does a converged round mean the garment fits?** No. Read the round's `basis`. A flat round can
converge with `sim: "not run"`. Request `--sim` or `--stills` to check the simulated garment,
and `--export` to check the files. Confirm fit with a muslin or a dressed photo.

---

## License

MIT with the OpenAI/Anthropic rider. See [LICENSE](LICENSE).
