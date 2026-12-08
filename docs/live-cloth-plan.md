# Live cloth: a posable figure whose garment is solved by NeDO in the browser

Status: plan and work log, opened 2026-12-06 (tracker epic `ftx-live`). Owner of the GPU path: GoldenFalcon.

## Status (2026-12-07)

- Built: the WebGPU NeDO network and cloth step, the rig, IK and drag, GPU body contact, GPU cloth-cloth contact,
  the live loop, `/live/` (Zouave bolero in eight measured cloths on the child form; 1761 hussar dolman on an adult
  form shown on a torso mount; garden sundress in three cloths on the whole woman's form), the home page's live
  section, "Check this pose" through the production solver in a worker, Print, the share card, the benchmark page
  `/live/bench/`, and the tests listed under Testing.
- Sundress (2026-12-07): its production model's principal-strain compression softening and Discrete Shells hinges are
  ported to the GPU and checked against `live_elastic_gradient` on all three cloths (Measurements).
- Cloth-cloth contact (2026-12-07, `ftx-ruyy.3.7` still open): Divide-and-Truncate on the GPU plus a lagged penalty
  (`public/live/engine/self-gpu.mjs`, Architecture), built and tested, but opt-in (`selfContact: {}`) and off on
  the page. On a piling sheet it removes every crossing; on the bolero's scripted poses the form is kinematic, so
  cloth squeezed between an arm coming down and the trunk cannot satisfy both contacts and the form ends up inside
  the cloth (Measurements). Shipping it would trade hidden layer crossings for visible ones through the form.
- Not yet live, and why: gathered trousers (`ftx-jknz`). The whole child form they were draped on crosses itself
  at the crotch point in its base pose (6 face pairs where the inner thighs meet, exactly where the crotch seam
  runs). Decision (maintainer delegated it, 2026-12-07): re-drape on a form that passes the base-pose
  self-intersection audit rather than admit the crossing, because GPU contact is ill-defined there and `certify`
  would refuse every pose. ftx-body's `LegJointPose` has hip flexion only, so this needs hip abduction or another
  synthetic child body first.
- Speed on real GPUs is not measured here (no GPU on this server): `/live/bench/` reports it on the visitor's
  machine, and what the opt-in cloth-cloth contact would cost.

## Goal

A visitor opens a page, sees a plain tailor's form wearing one of our simulated garments, grabs a hand,
elbow, knee, foot, the head or the hips with the mouse or a finger, and moves it. The skeleton follows
by inverse kinematics within real joint limits, and the garment stretches, folds and drapes at once,
every frame, solved by the Neural Deformable Optimizer (NeDO, Zhou et al. 2026) on the visitor's own
machine. "Check this pose" hands the live state to the production engine (wasm, Newton polish) for a
certified answer; "Print this pattern" downloads the pattern that was draped.

## What the numbers say (why the GPU carries the live view)

NeDO is a learned optimizer: per iteration it reads every vertex's energy gradient, runs a 113,574-
parameter graph network (about 102.5 k multiply-adds per vertex, one global scale head) and proposes a
move. The checkpoint (`2026-12-05.pt`) was trained at `dt = 1/300 s`, `tri_ke = 10 N/m`, 30 iterations.

- One second of motion at the checkpoint's own step and 5 iterations is 1,500 network passes. For the
  smallest garment (bolero, 1,166 cloth vertices) that is 1.75 M vertex-passes per second, about
  0.36 TFLOP/s of network arithmetic.
- CPU, after the mega-fused kernel (09dbe869, CONTRACT receipts, EPYC Zen 3, 4 threads): the portable
  build (what wasm gets, minus SIMD) runs the network at 2.071 ms per pass at 961 vertices, i.e. about
  2.2 µs per vertex-pass on 4 threads. 1.75 M vertex-passes then cost about 3.8 s per second of motion on
  4 native threads for the network alone, before gradients, contact and DAT. The AVX2+FMA backend
  (`--features frankentorch`) is native only. The browser engines are built without `simd128`.
- At the production engine's own step (`h = 1/24 s`) with 4 fixed NeDO iterations, the full solve
  measured 6.5 ms/step at 961 vertices natively (frankentorch, 4T), 10.8x faster than projected Newton.
  This is the regime in which a wasm NeDO session can make the posing room several times faster; it is
  a fixed-budget step (residual reported, `no_claim`), not a certified one. Measured wasm figures are
  in "Measurements" below.
- A GPU does 0.36 TFLOP/s comfortably (an M1-class laptop GPU peaks near 2.6 TFLOP/s), and upstream's
  own demo runs a 2-4 k vertex shirt in WebGPU. So the real-time path is WebGPU compute; the wasm
  engine is the certifier and the fallback.

## Architecture

```
 pointer/touch ─▶ IK (JS, joint limits, speed cap) ─▶ bone transforms (per frame, ~70 bones)
                                                          │ writeBuffer (small)
 WebGPU, one command encoder per frame ───────────────────▼──────────────────────────────────────
   skin body (LBS, k=4)  ─▶ body triangle grid (count, scan, scatter)
   per substep (dt = 1/300 s by default, adaptive count):
     lerp body to substep pose ─▶ contact planes per cloth vertex (closest body point, sign, motion)
     inertial predictor x̃ = x + h·v (+ gravity in the predictor) ─▶ candidate
     per NeDO iteration (k = 3..10):
       element gradients (membrane per triangle, hinge per edge) ─▶ per-vertex gather
         + inertia + gravity + body penalty + lagged friction (no float atomics: gather by CSR)
       gradient stats (peak, mean square) ─▶ network: encoder+LN ─▶ 1-ring mean, block, heads
         ─▶ global scale head (mean over vertices) ─▶ update = exp(log_scale)·direction
       [stage 2b] DAT truncation of cloth-cloth pairs ─▶ x += admitted update
     v = (x − x_prev)/h
   render: copy positions to a staging ring, read back asynchronously, draw with three.js (WebGL,
   the shared atelier3d cloth look). One frame of latency; no GPU→CPU stall.
```

Decisions and reasons:

- **Physics on the GPU is the production discretisation, not a new cloth model.** The session exports
  the solver's own `ClothModel` (membrane triangles with shape-function gradients and rest areas, the
  plane-stress matrix `Q`, compression factors and transition width, hinges with cotangent weights and
  weights, lumped masses, bending stiffness). The WGSL kernels port `MembraneElement::local` (Green
  strain, axis-aligned compression softening) and `Hinge::local` (quadratic bending) gradient-only, in
  f32. A gradient parity test compares the GPU gradient with the CPU engine's on the same state.
- **Body contact follows upstream NeDO, not IPC.** Each cloth vertex gets one contact plane per
  substep: the closest point on the posed body, an outward normal (sign from the closest face) and the
  body's motion there; energy `½·k·max(0, r − d)²` plus smoothed lagged Coulomb friction. A moving body
  that overtakes a vertex inside one substep produces a negative distance and a restoring force instead
  of an infeasible barrier start. This is the contact model the checkpoint was trained with.
- **Cloth-cloth contact (stage 2b, `self-gpu.mjs`)** uses DAT, a port of `crates/ftx-drape/src/nedo/dat.rs`:
  every proposed displacement (the inertial predictor, then each NeDO update) is cut per vertex so that every
  nearby vertex-triangle and edge-edge pair stays on its side of a certified separating plane with the cloth's
  thickness between them; fractions combine with `atomicMin` on non-negative f32 bit patterns. NeDO's update pass is
  split (propose, truncate, apply) so the history records the applied update. Candidates come from a hashed grid
  rebuilt every substep from each triangle's box swept from its start to its inertial prediction, grown by the
  query radius q = 5 mm and half the longest edge; completeness holds because a vertex may end each step at most
  R = ½·γ·q from its own swept segment (a segment, not dat.rs's sphere around the start, so cloth carried by a
  fast arm keeps its speed). A lagged penalty plane per vertex (closest other triangle, k = 1000 N/m, r = 2 mm,
  upstream NeDO's) lets the optimizer see the contact instead of only being truncated at it. Without contact a
  sleeve folded by a bent elbow, or a skirt over a raised knee, can pass through itself.
- **Frames.** Our scenes are z up; the checkpoint is y up. Gradients are rotated `R(x,y,z) = (x,z,−y)`
  before the network and updates rotated back, exactly as `AxisFrame::YUpCanonical` does on the CPU.
- **Network kernels.** Weights are re-packed at load as `vec4` along the input dimension, laid out so
  that thread `c` (one output channel) reads coalesced. A workgroup holds a tile of vertices' activations
  in workgroup memory (16 KiB WebGPU minimum respected: the 4W MLP is processed in four chunks of W).
  Width and depth come from the weight header; the synthetic oracle (W = 8 and 16, D = 1 and 2) and the
  real checkpoint (W = 96, D = 1) run through the same shaders.
- **Rendering stays on the existing three.js WebGL look** (`components/atelier3d/`). Reading back
  ~14 KB per frame asynchronously costs one frame of latency and keeps one renderer, one look and one
  set of controls (rotate/zoom/pan, no plain-wheel zoom). The posed body is skinned twice with the same
  matrices: on the GPU for contact, by three.js for display.
- **Rig.** `bake-posable-body` also writes the skeleton (bone names, parents, rest frames, the base
  pose's deltas) and four bone weights per vertex for both surfaces, taken from the same Anny model and
  fit as the baked body. Acceptance: JS forward kinematics plus LBS reproduces the baked base surface and
  every baked arm sample to rounding.
- **IK** (JS): analytic two-bone chains for arms (shoulder, elbow, wrist) and legs (hip, knee, ankle)
  with a pole vector; a damped CCD chain for spine and neck; swing-twist limits per joint (elbow and
  knee are hinges); a cap on joint angular speed so the body never outruns the cloth; a capsule test
  that stops a hand or forearm from entering the torso.
- **"Check this pose"** sends the GPU cloth state and the body pose to the wasm session, which admits
  it (no crossings), settles it with the production solver (NeDO steps then projected Newton) and shows
  the certified state and its residual. The live view is labelled a preview; published numbers keep
  coming from the reproducible CPU engine.
- **Fallbacks.** No WebGPU: the live page plays the recorded films and offers the wasm session's live
  mode, at whatever speed it actually achieves, labelled with its clock. A slow GPU gets fewer substeps;
  the page shows the simulation speed.
- **Weights.** `2026-12-05.ftxnedo` (413 KB, Apache-2.0, upstream `zhojyu/nedo@ef77a7c9`) is served from
  `showcase/public/live/` but not committed (policy: converted weights stay out of git). A script
  converts it from the pinned checkpoint and verifies its SHA-256; the page credits the authors and the
  licence.

## Stages and stop rules

| Stage | Delivers | Stop or rethink if |
|---|---|---|
| 0 Feasibility | WGSL network equal to the PyTorch oracle; GPU sheet over a sphere driven by NeDO; a benchmark page | a 2 k-vertex sheet runs below half real time on an M1-class GPU |
| 1 Posable body | rig bake, FK/LBS, IK with limits, drag on mouse and touch at 60 fps, no cloth | IK cannot respect limits without visible popping |
| 2 First garment | bolero on the moving child form, zero body crossings, stiffness experiment, cloth-cloth DAT | crossings or blow-ups under ordinary poses at the chosen budget |
| 3 Full experience | four garments, Check, Print, `/live/`, home hero, share card, fallbacks, end-to-end tests, deploy | — |

Side work: measure `simd128` for the wasm engine (scalar vs SIMD, same digest) and adopt it only with a
Safari-safe fallback build.

## Testing

- Network parity: WGSL forward pass against `tests/fixtures/oracle/nedo/nedo-synthetic-v1.json` (always)
  and `nedo-2026-12-05-reference.json` (with the converted weights), headless Chromium on SwiftShader.
- Element gradient parity (`scripts/live-gradient-parity.test.mjs`, `LIVE_GARMENT`, `LIVE_CLOTH`): GPU membrane +
  hinge + elastic-segment gradient against the production engine's (`live_elastic_gradient`) on the exported state
  and a perturbed one, for every garment and its models (axis-aligned or principal softening, quadratic or Discrete
  Shells, tension-only elastic segments).
- Cloth-cloth contact (`scripts/live-self.test.mjs`): a vertical sheet piling onto the floor; without contact it
  must cross itself (or the scene tests nothing), with contact an exact edge-through-triangle audit finds none.
  `scripts/live-engine.test.mjs` audits the same on the garment after the scripted poses.
- Physics: a sheet over a sphere settles, never goes non-finite, and ends outside the sphere; a cloth
  on a moving body keeps zero vertices inside the body over a scripted pose sequence.
- Rig: FK + LBS reproduces the bake; IK reaches reachable targets, clamps unreachable ones, never
  exceeds a limit, stays finite at straight-arm singularities.
- End to end: the `/live/` page in headless Chromium (SwiftShader) loads, poses by scripted drags,
  reports telemetry, and shows no console errors; screenshots are looked at.
- Speed: only on real hardware. This server has no GPU; the benchmark page reports what a visitor's GPU does.

## No-claim boundaries

The live view is a fixed-budget neural preview on a synthetic form: not a Newton-tolerance equilibrium,
not a fit claim, and its speed figures are the visitor's hardware, not ours. Parity (network vs PyTorch)
and physics (known answers) are reported separately, as everywhere in this project.

## Measurements

### The browser engine (wasm) with NeDO, in Node (2026-12-06, ftx-ruyy.1.2)

Engine: `ftx-wasm` at 09dbe869, `wasm-release` profile, built twice (as staged; and `RUSTFLAGS=-C
target-feature=+simd128`), wasm-bindgen 0.2.128, run in Node 26.3 (V8) on the AMD EPYC-Milan 8-vCPU server, one
thread, machine load 1.3-10 during the runs. Workload: the posing room's bolero (1,166 cloth vertices) on the
child-520 form, resumed from the published opening checkpoint with the page's settings (16 mm spacing, 0.05 s
motion step, adaptive barrier), then the left arm 35°→75° over 0.8 s of cloth time and back. Figures are wall time
per second of cloth time (min-max of 3 runs); "slower than life" means that factor. Script:
`scratchpad/live/wasm-nedo-bench.mjs` (session scratch).

| Strategy | Build | Raise arm | Lower arm | Both |
|---|---|---|---|---|
| ProjectedNewton (the posing room today) | scalar | 49.9-50.3x | 54.9-57.2x | 52.4-53.6x |
| ProjectedNewton | simd128 | 46.7-48.1x | 51.4-52.2x | 49.4-50.1x |
| NeDO, 4 fixed iterations | scalar | 18.4-19.2x | 68.1-70.1x | 43.2-44.6x |
| NeDO, 4 fixed iterations | simd128 | 14.2-14.3x | 52.2-58.2x | 33.2-36.2x |
| NeDO, 8 fixed iterations | simd128 | 20.3-27.4x | 71.4-77.3x | 45.8-51.1x |
| NeDO 4 + Newton polish (certified) | simd128 | 81.5-90.7x | 70.1-88.0x | 76.1-89.3x |

- simd128 changes no result: final-cloth checksums are identical to the scalar build in every run. It saves 5 %
  on Newton and 20-30 % on NeDO.
- NeDO with a fixed budget is about 3x faster than Newton while the arm rises, but slower while it lowers: the
  moving-body step rejects and subdivides fixed-budget substeps (116 trials for 65 accepted substeps), because at
  `h = 0.05 s` four iterations of a network trained at `h = 1/300 s` leave the cloth off equilibrium.
- So the CPU engine stays 14-70x slower than real time on the smallest garment, with or without NeDO. The live
  figure runs on the GPU; the wasm engine keeps certifying ("Check this pose") and stays the no-WebGPU fallback.

### WebGPU network and cloth step on SwiftShader (correctness only)

- Network parity (`scripts/live-nedo-parity.test.mjs`): synthetic W=8/16, D=1/2, 9 steps, relative error
  <= 1.3e-6, log-scale error <= 9.5e-7; pinned 2026-12-05 checkpoint, 6 steps, relative error 2-6e-6 (8.6e-5 on
  the zero-gradient case whose updates are 1.6e-6), log-scale error <= 1.9e-6.
- Element gradient (`scripts/live-cloth.test.mjs`): GPU membrane + hinge gradient against an f64 reference of the
  production element formulas, max error 2.7e-6 of 0.54 (5e-6 relative).
- Body contact stiffness on the bolero (`scripts/live-engine.test.mjs`, lined wool, 1,066 solver vertices, 5 NeDO
  iterations per 1/300 s substep, 1.2 s scripted: stand, arms up, wave, stand; vertex and edge-midpoint planes,
  radius 2 mm). Clearance is to the contact planes during the run; the audit is an independent CPU check of the
  final state against the CPU-skinned form:

  | Stiffness | Worst clearance during the run | Final CPU audit | Peak speed |
  |---|---|---|---|
  | 1,000 N/m | -3.2 mm (arms coming down) | 0 vertices inside, min +0.19 mm | 1.8 m/s |
  | 5,000 N/m | +0.07 mm | 0 inside, min +0.38 mm | 1.3 m/s |
  | 20,000 N/m (default) | +1.39 mm | 0 inside, min +1.81 mm | 1.2 m/s |

  The bolero's wool is 10,000 N/m in tension, a thousand times the checkpoint's training cloth, and NeDO's step
  scale settles near exp(-8) throughout: stiff fabric does not destabilise it at 1/300 s.
- "Check this pose" end to end (headless Chromium, the staged simd128 engine in a worker): the worker resumes the
  session and certifies in 17-22 s on this server. Before edge contact the standing pose was refused for a cloth
  edge through the right wrist; with edge-midpoint planes the remaining refusal is the production solver's 1.5 mm
  offset gate at one cuff edge (0.14 mm short), which certify's opt-in repair addresses.
- Sheet over sphere: 576-vertex sheet, `dt = 1/300 s`, 5 NeDO iterations, 2 s: no non-finite value, minimum
  clearance 1.98 mm (contact radius 2 mm), centre at z = 0.3014 m on a sphere top at 0.30 m, corners hanging to
  0.06 m, peak speed decaying from 2.8 to 0.065 m/s. SwiftShader took 201 s of wall time; that says nothing
  about a real GPU.
- Gradient parity against the production engine (`scripts/live-gradient-parity.test.mjs`, 2026-12-07), max
  |GPU − production| over all components at the exported state and at a perturbed one (±0.75 mm):

  | Garment, cloth | Models | Exported state | Perturbed state |
  |---|---|---|---|
  | bolero, wool | axis-aligned, quadratic | 2.8e-5 N of 2.6 N | 2.5e-5 N of 38 N |
  | sundress, shirting | principal, Discrete Shells | 2.9e-5 N of 1.1 N | 3.6e-5 N of 26 N |
  | sundress, denim | principal, Discrete Shells | 1.7e-5 N of 0.91 N | 2.2e-5 N of 18 N |
  | sundress, leather | principal, Discrete Shells | 3.9e-5 N of 1.6 N | 4.3e-5 N of 31 N |
  | trousers, wool flannel | axis-aligned, quadratic, 124 elastic segments | 1.6e-5 N of 3.6 N | 1.8e-5 N of 46 N |

  Before the deformation gradient and the quadratic hinge's curvature vector were formed from edge vectors, the
  floor was 4-7e-4 N on every garment: f32 sums of absolute positions about a metre from the origin lose ~1e-5 of
  strain, about half a vertex's weight in force.
- Cloth-cloth contact (`scripts/live-self.test.mjs`): a 576-vertex sheet standing on its edge, dropped on the
  floor, 0.75 s (45 frames of 5 substeps): 533 cloth edges through the cloth without contact, 0 with it, finite,
  no grid overflow, floor clearance 1.29 mm. SwiftShader took 59 s without contact and 459 s with it; its scalar
  emulation of the branchy pair tests says little about a GPU, where the network dominates: `/live/bench/` times
  the bolero with and without.
- Cloth-cloth contact on the bolero (`LIVE_SELF=1 scripts/live-engine.test.mjs`, 2 s: stand, arms up, wave, stand):
  no cloth edge through the cloth at the end, but body clearance fell to -13.5 mm in the wave and coming down
  (+1.4 mm without), and 2 vertices ended more than 0.5 mm inside the form. Letting a vertex the form overtakes take
  its whole step (the body wins a pinch) kept the wave at -0.2 mm, but coming down to stand bunched cloth at the
  armpit crossed and stayed crossed: -13.6 mm, 16 vertices inside, 78 crossings. Making the rule proactive (within
  the contact radius + 2 mm of its body plane, the outward part of a vertex's step is never truncated; the step is
  now a vector, `applied`) held the wave at -0.04 to -0.85 mm but ended at -8.4 mm with 5 vertices inside and 264
  crossings, barely fewer than with no cloth-cloth contact at all (287-355). The sheet test still passes with it.
  A kinematic form needs something to give in a squeeze; finding which vertices end inside and why (each bolero run
  takes 40 min on SwiftShader), then for example slowing the form while the cloth is pinched, is the open part of
  `ftx-ruyy.3.7`.
- As shipped (cloth-cloth contact off), 2026-12-07: bolero 2 s, worst body clearance +0.97 mm, final CPU audit 0
  vertices inside (min +1.58 mm), and 355 cloth edges through the cloth after the poses (the audit now counts them;
  where they are has not been looked at). Sundress 0.5 s (3,306 vertices, principal softening and Discrete
  Shells): worst +1.97 mm, final min +1.93 mm, 0 inside, 0 cloth edges through the cloth. "Check this pose" on the
  sundress (staged simd128 engine, this server): settled in 37-38 steps, 141-146 s, within 8.3-9.6 mm of the live
  drape after lifting cloth by up to 1.5-1.9 mm.
- Gathered trousers (`ftx-jknz`, 2026-12-07): fitted from `ftx measure fuse` of `synthetic_tapes(520)` so the baked
  form matches `ftx drape` to 0.00002 mm (earlier `bake-posable-body` calls on unfused `tapes-520` fitted a
  different body whose inner thighs crossed), posed with `hip-abduction=6` deg (0 base self-intersections, 0.0058 mm
  rig error) and draped natively with `--spacing-mm 12 --self-contact-mm 2 --self-mu 0.4 --arm-deg 35 --elastic-ea
  15 --legs standing --leg-fraction 1 --hip-abduction-deg 6` (0 gating flags, 36 drape steps, 0 unconverged,
  settled). `live_export` exports the 124 tension-only waistband elastic segments and `cloth-gpu.mjs` evaluates them
  in a dedicated compute pass writing into the tail of `hingeForce` (keeping `VERTEX` at 8 storage buffers).
  `live-engine.test.mjs` (2 s, 120 frames, 3,528 vertices, cloth-cloth contact off): worst body clearance +1.96 mm,
  final CPU audit min +1.96 mm, 0 vertices inside, 0 non-finite, 53 cloth edges through the cloth in the gathered
  zones with cloth-cloth contact off. "Check this pose" (`WebDrapeSession.certify` on the base pose, staged simd128
  engine): admitted and settled in 3 steps / 6 Newton iterations (1.7 s), residual 0.59 N, zero repair needed.
