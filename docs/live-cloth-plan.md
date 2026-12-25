# Live cloth: a posable figure whose garment is solved on the GPU in the browser

Status: plan and work log, opened 2026-12-06 (tracker epic `ftx-ruyy`). Owner of the GPU path: GoldenFalcon.

## Resisting local panel collapse in motion (ftx-h1l6, ftx-2nny)

The linen bolero lost almost half the length of a back triangle during
the return from a wave. Restoring full compression resistance reduced the
peak shortening from 48.08% to 11.00% but increased peak extension from
16.25% to 19.55%. An intermediate factor of √0.05 still gave 16.93%
extension. Both used the same opening and discrete hinges.

For cloth given a preview compression factor `c` by `legacyCompression`,
let `q = E:E = E11² + E22² + γ12²/2` in raw Green strain. The GPU adds
`A k q³/6` to the energy with cut area `A` and `k = √(Q11 Q22)/c²` in N/m.
This numerical choice leaves the linear tangent unchanged. Compared with
the trial `A √(Q11 Q22) q²/(4c)`, the extra stress is smaller by a factor
of `q/c` when `q < c`. NeDO uses the energy and gradient, and the block solve
uses the same gradient and its strain Hessian. Damping, the authored
material fields, the trained weights and production IPC are unchanged.
This does not guarantee against inversion or establish a textile property.

On the 1,066-vertex bolero, each comparison started at an identical checked
IPC state for that cloth. Over 120 rest, lift, wave and return frames, the
following extrema compare `9f3c2eab` with the sixth-order preview. Shortening
and extension are positive magnitudes relative to cut lengths. The p95
column is the maximum over time of area-weighted p95 extension.

| Cloth | Shortening % | Extension % | p95 % | Peak speed m/s | Minimum sampled vertex gap mm |
|---|---:|---:|---:|---:|---:|
| Linen | 48.08 → 14.23 | 16.25 → 14.83 | 4.90 → 5.01 | 2.111 → 1.863 | 1.928 → 1.944 |
| Cotton shirting | 26.44 → 12.52 | 16.07 → 14.23 | 4.65 → 4.70 | 1.896 → 1.595 | 1.958 → 1.956 |
| Silk | 29.61 → 12.21 | 15.65 → 13.80 | 4.34 → 4.42 | 1.947 → 1.624 | 1.702 → 1.899 |

Peak extension fell but p95 rose slightly in all three. At frame 101 the
linen back triangle 237 retained 96.60% of cut area, up from 53.05%.
Over linen frames 47–119, the mean of per-frame area-weighted RMS length
changes across both principal directions fell from 2.49% to 2.10%.
The mean median angle between adjacent faces stayed at 13.1°. The quartic
trial brought that angle down to 12.7° and raised silk p95 to 4.82%.
The sixth-order response kept the median angle closer to the control.
All three final runs had zero detected self-crossings, inside vertices or
grid overflows. Swept contact and the drawn shell remain separate checks.
An 18-frame silk NeDO run also passed. The guard retained improvements
in 89 of 90 substeps. The dolman had a three-frame smoke check only.

The principal secant reuses its two blend evaluations. Opposite hinge
corners skip endpoint projections. Independent vertices of each colour
run in degree order, keeping storage barriers between updates. Only a
vertex with an inactive self plane needs a second activation scan.

On an 8-vCPU AMD EPYC-Milan guest, Chromium 159.0.8154.6 SwiftShader,
16 alternating paired trials timed one 1/300 s step with 14 VBD sweeps
and frame readback after two warm-ups. Each reset linen frame 58 to zero
velocity on the stationary raised form. Median time went from 478.65 ms
(455.1–557.2) to 451.05 ms (423.1–501.3). With the extra energy off it
was 444.15 ms (414.5–471.1), with the same position bytes as the original
on that step. This is a software adapter benchmark. Physical GPU frame
rates and NeDO throughput remain unmeasured.

Reproduce from `showcase/` with `LIVE_IPC_START=1 LIVE_CLOTH=linen LIVE_SECONDS=2 LIVE_AUDIT_EVERY_FRAME=1 node --test --test-name-pattern="follows a scripted pose" scripts/live-engine.test.mjs`.
Repeat with `shirting` and `silk`. Set `LIVE_OPTIONS='{"strainRegularization":0}'`
for the unregularized control. `LIVE_MOTION_DUMP` saves all audited XYZ
positions in frame and vertex order as f32 metres to a new file.

## Drape reality check, 2026-12-11

The most visible replay defect was introduced **after** simulation. The last trouser frame had
zero seam cracks, yet the atlas changed triangle edge lengths by 21.87% at p95 relative to the
recording. This measures transport error. Physical stretch requires the flat pattern as reference.

| Goal | Evidence and limit | Next decision |
|---|---|---|
| 1. Start from an identifiable pattern, form and fabric | The bolero has eight local checkpoints. The rig reproduces both baked meshes within 0.003 mm. Tape extrapolation remains `MODEL_FIT`. Fabric mass and bending have sources in `doll/materials.ts`, with estimates identified separately. | Keep the pattern, garment size, pose and initial state fixed when substituting specimens (`ftx-tm8`). |
| 2. Preserve native contact and convergence | `ftx-os1w` uses a second candidate list for cloth pairs. Both moving endpoints must remain within half the spare search distance. Misses use the full BVH. The same half-padded boxes, sorted pairs and narrow phase still decide contact. | Benchmark whole garments separately. G2 history in `FEATURE_PARITY.md` does not establish today's device budgets. |
| 3. Keep moving cloth stable | VBD is the default. NeDO retains its energy guard and VBD polish. Both use the exported transition width and a smaller point-query grid for penalty contact. The 45-frame pile produced 315 crossings unprotected and zero with either solver, with zero grid overflow on SwiftShader. | A final frame cannot rule out a transient crossing. Measure signed clearance at every frame and after reversals (`ftx-ghx5`). |
| 4. Check stationary poses independently | All eight old boleros resumed with self-contact disabled. `ftx-6con` enables a nominal 1 mm offset on the posed copy when absent. Existing offsets and local crease exceptions remain. The worker tests the rounded output. Only a clean settled result for the current pose replaces the GPU state. | Keep refusals visible. A linear blend between two checked endpoints has no clearance guarantee. |
| 5. Preserve the recorded surface | `ftx-est6` restores the board and all sewn coordinates bit-for-bit. `ftx-mtqw` gives cut edges a rim, leaves welded edges joined and keeps diagrams on the solver surface. The viewer already used zero subdivision. Its earlier default thickness was zero. | Check the extruded skins against the body and adjacent layers too. The display allowance, wrinkle shading and filament highlight are visual estimates. |
| 6. Establish physical realism and speed | The solver has known-answer tests, the network has pinned oracles and the replay has exact coordinates. The same-garment physical comparison and a hardware GPU frame-time distribution remain open. | Keep `ftx-w384` for cross-path regression and `ftx-ghx5` for device and physical trials. Fit still requires a muslin or dressed photograph. G5 remains separate. |

### Measurements on the same bolero

Chromium ran the actual worker with a fresh SIMD build, starting at the recorded base pose on the
synthetic rig. The automatic refinement budget was 24 steps, with two consecutive converged steps
below 4 mm/s required. All three returned zero flags and zero unconverged steps. The final column
compares membrane and hinge forces on the exported state and a seeded perturbation, taking the
worse maximum component error divided by the maximum reference component. Contact is disabled
in that gradient test. It is enabled in the refinement.

| Cloth | Steps | Final max speed (mm/s) | Residual (N) | GPU vs production gradient |
|---|---:|---:|---:|---:|
| Cotton shirting | 6 | 1.655 | 0.02674 | 8.28e-6 |
| Linen | 12 | 1.825 | 0.02183 | 7.32e-6 |
| Silk | 17 | 3.445 | 0.00343 | 8.00e-6 |

The separate one-step admission probe on all eight materials returned `step_limit` in every case.
The live GPU contact law is a penalty approximation. The production check uses the IPC barrier.
The two share elastic terms but a force comparison alone cannot qualify the full trajectory.

The stationary body grid is reusable only if **both ends** of its last sweep match the current
packed transform. The first held frame after motion still needs a rebuild to clear the previous
velocity. A two-frame start followed by hold, move, hold twice, return and hold twice gave
cumulative rebuild counts `1,1,2,3,3,4,5,5` on cotton VBD and silk NeDO. Both had finite
coordinates and zero overflow. The solver continues to query the moving cloth every substep.

Before the stationary grid optimization, the 21-frame silk NeDO motion check finished at
1.99 mm minimum signed body distance, zero final self crossings and zero grid overflow. The
held drift was 0.25 mm RMS and the highest sampled p95 stretch was 0.35%. The separate sweep
check above exercised the optimization on both solvers. Longer two-second pose sequences
were interrupted before their final CPU audits. A partial cotton run reached 6.65% p95
stretch during arm elevation, with a 19.85% peak on one triangle. The short runs do not
qualify that pose. Keep the longer motion and an independent outer-shell audit open.

After the grid change, a cold start on cotton VBD used three damped and three free frames
instead of the usual 20 of each. Its 12 motion frames finished with 1.99 mm minimum signed
body distance, zero final crossings and zero overflow. Held drift was 0.81 mm RMS and
sampled p95 stretch reached 0.45%. The different starts and durations preclude ranking
solvers by these two checks.

### Moving contact and displayed thickness

The original position checks missed a real piercing. On the 1,066-vertex cotton bolero
with six startup frames, pose 80 was clean. Pose 81 (zero-based, wave, solver time
1.467 s) had three piercings with **+1.986 mm** minimum signed body gap. The first was
edge 533–542 through triangle 934 (550,557,549), entirely on the left front piece.
The CPU audit checks the body against the matching submitted pose. The cloth test checks
each edge against triangles sharing neither endpoint. It does not rule out coplanar
overlap, substep crossings, or a collision between body and cloth triangle interiors.

In `c6996b0f` the penalty search visits the cells spanned by each deformed edge and checks
interior closest points on skew edges as well as the face midpoint. At the closest anchor,
both endpoint weights carry through to the VBD update, NeDO gradient, energy and friction.
A perpendicular edge at either quarter point of a 24 mm edge escaped the old 5 mm query.
The GPU control found both anchors at a gap of 1 mm across cell boundaries, split a 4 N
reaction 3:1 or 1:3 and balanced it with the opposite triangle. The two retained planes
per point, parallel cases and finite penalty leave limits. A grid or pair-list overflow
now stops publication. A complete grid does not prove complete physical contact.

The repeat found zero piercings over 120 submitted frames, zero dropped entries and
**+1.907 mm** minimum signed body gap. It **failed** the 3 mm hold criterion at 3.10 mm
RMS. Peak principal extension was 20.17% at frame 63 on triangle 1600 on the left sleeve.
The material extensions there were −1.85% and +11.33%, with shear cosine 0.287.
Peak element-count p95 was 6.62%, area-weighted p95 6.64%. The cold start is a stress test.
The page ordinarily settles for 20 damped and 20 free frames.

The ordinary-start comparison uses that longer settle, 120 submitted poses over two
seconds, five substeps per pose, and identical baked cotton input. The test reads every
pose back before allowing the next pose to advance. The reported p95 is the largest
rest-area-weighted p95 across poses. The peak is a separate single-element maximum.

| Solver | Poses checked | Held RMS (mm) | Minimum signed body gap (mm) | Self piercings | Peak p95 | Peak principal extension |
|---|---:|---:|---:|---:|---:|---:|
| VBD, 14 sweeps | 120 | 0.88 | 1.747 | 0 | 6.67% | 20.38%, frame 62, triangle 1600 |
| Guarded NeDO, 5 iterations + 14 VBD sweeps | 120 | 0.52 | 1.948 | 0 | 6.61% | 20.77%, frame 61, triangle 1600 |

Both passed the hold and contact criteria. Neither dropped a candidate or produced a
nonfinite vertex. The shared maximum occurs at the left underarm. At that instant the
element-count median over the whole garment was 0.35% for VBD and 0.22% for NeDO.
The NeDO guard recorded improvement over the start on 596 of 600 motion substeps
and rolled back the final proposal 54 times. A substep can count in both totals.
The serialized checks took 615.5 and 1,143.5 seconds of wall time respectively,
excluding initial settling, on Chromium 159 SwiftShader in concurrent runs. These
are functional test durations, with no hardware or interactive speed claim.

At frame 60, both solvers put the highest principal extension on **the same triangle**,
1136, on the right sleeve at the underarm junction. VBD gave 20.13% principal, 18.56%
warp and 1.75% weft. Guarded NeDO gave 19.78%, 18.15% and 1.79%. The shirting input
uses one secant stiffness derived from the mean extension in the two directions
(5.87% and 5.61% at 490.3 N/m in `showcase/components/doll/materials.ts`). Those are
neither strain limits nor evidence for extrapolation. Before fitting a stiffer law,
compare the same armhole, seam lengths, body motion and load with a converged IPC run.
Inspect local mesh resolution and pose range, then repeat with measured directional
load curves. Changing the material everywhere could disguise a junction problem.

#### What persists after the arm stops

At `b0ae2cb8`, the worker can settle the saved pose while the GPU warms up. The first
successful handoff waits for the GPU's contact flags. A rejected checkpoint still gets
the complete GPU start. A drag cancels an active solve. Both automatic and explicit
comparisons require a current, settled, flag-free result with self-contact and the same
ordered solver faces. The page reports extension relative to the cut pattern. The 95th
percentile weights by flat area, so small triangles along a seam do not dominate it.

| Opening bolero | Saved → checked area p95 | Saved → checked peak | Steps | Residual (N) |
|---|---:|---:|---:|---:|
| Cotton shirting | 1.36% → 0.38% | 8.21% → 4.63% | 6 | 0.02674 |
| Linen | 1.40% → 0.37% | 10.32% → 3.58% | 12 | 0.02183 |
| Silk | 1.38% → 0.34% | 7.83% → 3.85% | 17 | 0.00343 |

For the arm lift, freeze a submitted cotton frame in the production worker. The earlier
48-step explicit check at frame 62 hit the limit at 1.744 mm/s, with 20.36% peak live
extension. Explicit checks now allow up to 144 steps with the same three quiet steps at
1 mm/s. Automatic checks retain their separate 24-step, 4 mm/s, two-step budget.
The two rows below use new runs. GPU repetitions differ slightly.

| Starting sample | Area p95 live → IPC | Peak live → IPC | Largest admission repair | Steps / Newton iterations | Residual (N) |
|---|---:|---:|---:|---:|---:|
| VBD, frame 62 | 5.91% → 3.98% | 19.95% → 14.63% | 0.775 mm | 89 / 975 | 0.7721 |
| Guarded NeDO, frame 61 | 5.84% → 3.98% | 20.64% → 14.63% | 1.012 mm | 82 / 812 | 0.7704 |

The earlier runs determined which frames to hold. In the reruns, the VBD maximum
shifted to the other underarm. Each run included 120 consecutive CPU audits, zero
sampled piercings, zero grid overflows and zero nonfinite coordinates.

| Cotton motion on SwiftShader | Held RMS | Smallest signed body gap | Worst area p95 | Largest extension | Frame | Triangle |
|---|---:|---:|---:|---:|---:|---:|
| VBD, 14 sweeps | 0.99 mm | 1.933 mm | 6.68% | 20.10% | 60 | 1136 |
| Guarded NeDO, 5 iterations + 14 VBD sweeps | 0.54 mm | 1.964 mm | 6.61% | 20.64% | 61 | 1600 |

NeDO improved on the initial energy in 596 of 600 substeps. Its last proposal was
rolled back 66 times. These counts can overlap. CPU reads serialize the test.

Both fixed-pose IPC runs met the correction and speed criteria with zero unconverged steps. Residual forces
remain appreciable. The independent endpoint audit found no cloth piercings and minimum
signed body gaps of 2.488 mm in both cases. This comparison holds each submitted body
still, starts with zero velocity and uses barrier contact. It cannot separate motion,
contact and solver error like an IPC run following the entire load history could.

Both selected live samples peak on triangle 1600. After IPC, the peak is on 272 for the VBD start
and 1600 for the NeDO start. The welded edge joining 1600 to the left front measures
13.921 mm on the cut sleeve and 13.328 mm on the front. The seam between 1136 and 272
measures 13.514 mm on the right sleeve and 12.897 mm on the back. These are local
ease differences. Neither explains the full peak by itself. Preserve both pattern lengths.

#### Friction during an arm lift (ftx-dohe, ftx-1m8l, ftx-912o)

A moving plane could grab the old cloth before it even reached it. With 20 kN/m
normal stiffness, a 0.1 mm overlap gives 2 N of normal load for friction. Moving
both surfaces 0.5 mm together gave 12 N in one direction and zero in the other.
At `a378d4a4` the moving plane, its edge samples and the sphere all give 2 N
in both directions and zero when initially out of range. Normal response still
acts at the new surface. The mesh kernel estimates the initial gap along the
selected end normal. This is exact for translation of a plane. On a rotating
mesh the closest feature and normal can change.

Native IPC now searches the accepted body hierarchy at the first friction
freeze and refreshes on the endpoint for further lag rounds. Both integrators
measure slip over the entire substep even when the initial guess is carried
with the body. In the first five moving frames, the old WASM solve used
292, 341, 317, 274 and 387 Newton iterations. The new native solve used
197, 198, 164, 172 and 161. These are work counts across different builds.

On the same 120-frame cotton motion and ordinary warm-up as above, with
the same materials and seam lengths, the maxima moved to the back at the
right underarm. Each frame passed the discrete CPU checks with no reported
grid overflow. The stretch columns are maxima over the run.

| Solver at a378d4a4 | Held RMS | Minimum signed body gap | Area p95 | Peak | Frame / triangle |
|---|---:|---:|---:|---:|---:|
| VBD | 0.88 mm | 1.938 mm | 4.69% | 16.17% | 60 / 272 |
| Guarded NeDO | 0.52 mm | 1.967 mm | 4.59% | 15.86% | 60 / 272 |

NeDO improved on the starting energy in 596/600 substeps. It rolled back
37 final proposals. Accumulated energy decreases were 2.39 J in NeDO and
0.196 J in VBD polish. SwiftShader with serialized readback gives no
hardware frame-rate evidence. These are synthetic garment results with
estimated laws. Residual extension still warrants a physical comparison.

Starting both live solvers at the same checked opening changes those numbers.
With the first six IPC settling steps, the opening had 4.63% peak extension,
0.38% area p95 and 0.02674 N force residual. On the same 120 submitted poses,
VBD reached 16.25% peak and 4.70% area p95. Guarded NeDO reached 15.99% and
4.69%. Both peaks occurred on face 272 at frame 60. Minimum sampled body gaps
were 1.902 and 1.970 mm respectively. Neither run had a sampled piercing.
NeDO improved on the start in 599/600 substeps with four final rollbacks,
2.70 J total decrease and 0.229 J additional decrease during the polish.

#### Matching the production motion (ftx-912o)

The native comparison resumed the synthetic standing bolero via
`Session::resume_posed` at 35° with the same ordered triangles, checked
positions and zero velocities. Opening SHA-256 over the 1,066 f32 triples
was `f002721147e8ae6b37f6609477d78c067a455c6d0f1b86f65c0a53ee69b38cff`.
Use 121 collision poses, the opening followed by each submitted frame,
as successive keys of the motion channel. Their largest coordinate
difference from CPU skinning was 7.451 nm. Advance one key per 1/60 s,
with five 1/300 s steps, 20 mm carry range, the 16 mm mesh, principal
compression at 0.04 and discrete shells. The IPC barrier uses 1.5 mm body
offset, 1 mm self offset and a 1 mm activation band. Live contact uses
2 and 3 mm penalty radii respectively. Damping also differs.

| Checked start, 120 frames | Held RMS | Minimum signed body gap | Worst area p95 | Peak | Frame / triangle |
|---|---:|---:|---:|---:|---:|
| Native IPC | 0.30 mm | 2.462 mm | 5.19% | 17.60% | 59 / 1600 |
| VBD | 1.22 mm | 1.902 mm | 4.70% | 16.25% | 60 / 272 |
| Guarded NeDO | 1.66 mm | 1.970 mm | 4.69% | 15.99% | 60 / 272 |

Peak extension already differed at frame 0, with 4.62%, 2.28% and
2.45% respectively. The IPC maximum on the left sleeve had −1.84% warp,
+10.51% weft and shear cosine 0.24018. One frame later all three peaked
at the right underarm on triangle 272 with 12.91%, 13.02% and 12.89%
weft extension. The independent CPU test found no body intrusion or
cloth piercing on any of the 360 samples. The separate skin and rim
audit found no piercing on the 120 IPC frames, with up to five collapsed
display vertices. The fastest change of face normal was 97.53° between
samples 58 and 59 on triangle 1536. Two such changes exceeded 90°.
No sampled face collapsed. A change of normal can come from rotation.

IPC accepted all 600 steps, using 20,805 Newton iterations with 142
collision-limited corrections and no line-search failures or rejected
trials. A second run reproduced the first 39 frames byte for byte. Motion
was still decaying on return to rest. No physical calibration follows from
agreement between synthetic runs. Timestep, mesh, seam and material
sensitivity remain separate checks.

#### One frame of timestep and material sensitivity (ftx-poj2)

Start both live solvers at the native frame 59 positions, zero velocity,
the standing rig after its 60 submitted targets, and advance to frame 60
with `083783ed`. The table measures the change in position relative to
each solver's control over that 1/60 s interval. An independent CPU audit
found no piercing on any of the 16 resulting endpoints.

| Change | VBD RMS, mm | NeDO RMS, mm | VBD peak | NeDO peak |
|---|---:|---:|---:|---:|
| Cotton control | 0 | 0 | 15.09% | 14.48% |
| Ten steps at 1/600 s instead of five at 1/300 s | 1.061 | 1.509 | 14.82% | 13.60% |
| Air damping off | 0.051 | 0.133 | 15.06% | 14.43% |
| Double the body penalty stiffness | 0.476 | 0.681 | 15.36% | 14.89% |
| Double bending rigidity | 0.105 | 0.386 | 15.09% | 14.52% |
| Linen material inputs | 0.385 | 0.748 | 15.14% | 14.66% |
| Silk material inputs | 0.462 | 0.587 | 14.81% | 14.16% |

The last three comparisons used a second cotton control. Both yielded
the same rounded peaks. The linen and silk trials replaced only masses,
membrane law and bending rigidity from the corresponding exports. Flat
shape gradients, areas, welds, hinges and triangles matched. Damping,
contact parameters and sweep counts stayed at cotton settings. All peaks
remained on triangle 272. The shorter timestep changed these endpoints
more than the other probes. This narrow test cannot establish convergence
or the behaviour of a garment settled in another material.

#### Mesh, sweeps and the underarm peak (ftx-poj2)

At `4cf4f571`, repeat the native frame 59 to 60 probe above with five
1/300 s steps. For the finer mesh split each edge once, using a single
midpoint across a weld. Recover each triangle's rest chart from its
material gradients and keep the distinct cut lengths on the two sides.
Rebuild the masses and hinges with native `ClothModel::from_triangles`.
This gives 4,163 vertices, 8,120 triangles and 12,076 hinges. The two
meshes start at 27.312 g, 17.60% peak and 5.19% area p95. Zero starting
velocity isolates this interval from prior momentum.

| Mesh and sweeps per substep | VBD peak / area p95 | NeDO peak / area p95 | Peak on original face |
|---|---:|---:|---|
| Original, 14 | 15.09% / 3.94% | 14.48% / 3.72% | 272, back |
| Original, 42 | 14.08% / 3.60% | 13.19% / 3.32% | 272, back |
| Split, 14 | 19.41% / 3.76% | 18.79% / 3.65% | 1600, sleeve |
| Split, 42 | 17.50% / 3.47% | 17.59% / 3.43% | 272, back |

NeDO used five guarded proposals then the stated number of polish
sweeps. No overflow, sampled body intrusion or cloth piercing was
detected at these endpoints. The smallest sampled signed gap was
1.980 mm. Finer resolution lowered area p95 but raised the peak.
Tripling the work on the split mesh moved the peak to another panel.
These results leave convergence unresolved. Keep the released counts.

An independent pair used the original topology and the native seam
portion of `ConstructionMechanicsOptions::standard()` (10 mm band,
twice the mass and three times the bending in the affected regions).
With damping held fixed, 250 vertex masses and 505 hinge rigidities
changed. Total mass reached 30.538 g. Peak extension went from 15.09%
to 15.10% for VBD and 14.48% to 14.52% for NeDO. RMS displacement from
the paired control was 0.102 and 0.246 mm. These are assumed construction
parameters. The exported cut and welds stayed fixed.

Independent sewing attempts with the motion rig could not supply a
finer opening. At 12 mm the back crossed the right sleeve at start.
At 8, 10 and 14 mm the start also intersected. At 16 mm the displayed
body was pierced at physical frame 87. Six Lloyd passes at 12, 14 and
16 mm still left crossings. So did adaptive 16 to 10 mm with repulsion.
The uniform 12 mm repulsion trial exhausted 32 million candidate checks.
Keep these separate from the accepted opening used for the motion study.

#### Fresh openings on the motion form (ftx-upyp, ftx-poj2)

The local start repair in spec 04 now admits these same independent
cuts at 35° on both arms. Each run uses 12 sewing steps, 36 gravity
steps and up to 48 extra settling steps, 1 mm self-contact, principal
compression and discrete shells. The gap is the minimum reported
among nearby cloth pairs. Extension is the largest principal extension
of the exported triangles at the last endpoint, measured by
`materialStrain`. The repair column counts displaced welded vertices.

| Fabric and spacing | Repair / total | Largest move | Gap | Extension | Outcome |
|---|---:|---:|---:|---:|---|
| Cotton 16 mm | 87 / 1066 | 5.06 mm | 1.85 mm | 3.19% | passed |
| Cotton 14 mm | 134 / 1399 | 12.61 mm | 3.93 mm | 1.65% | passed |
| Cotton 12 mm | 190 / 1882 | 7.40 mm | 2.49 mm | 2.05% | passed |
| Cotton 10 mm | 271 / 2694 | 5.95 mm | 1.08 mm | 2.72% | passed |
| Cotton 8 mm | 300 / 4172 | 7.05 mm | 1.53 mm | 1.60% | failed to settle |
| Linen 12 mm | 190 / 1882 | 7.40 mm | 2.17 mm | 2.06% | passed |
| Silk 12 mm | 190 / 1882 | 7.40 mm | 1.81 mm | 2.22% | passed |

All seven passed the contact audit. The last three 8 mm steps reached
3.65 mm/s against a 1 mm/s limit. Initial local distortions remain large.
The 12 mm cotton start had 92.6% maximum edge strain before sewing,
1.98% afterwards. These are synthetic stationary openings. The motion
peak and agreement with physical fabric still require separate tests.

A separate WebGPU check loaded each fresh export with zero velocity.
Advance the poser toward rest, arms up, arms up, rest for one frame
each, with five 1/300 s substeps per frame and self-contact enabled.
Peak extension across the four frames for VBD and guarded NeDO was
2.61% and 2.71% for 12 mm cotton, 2.70% and 2.27% for linen, 2.10%
and 2.59% for silk. For 16 mm cotton it was 2.75% and 3.13%.
The arms only begin to rise in this test. Keep the full lift results
above as the evidence for underarm strain.

#### Moving the independently sewn cotton openings (ftx-poj2)

Start from those two accepted 35° cotton exports with zero velocity.
Use the default live solver settings in Chromium SwiftShader, self-contact
on, five 1/300 s steps per frame, and keep solver history throughout.
At 1 rad/s, target rest for frames 0–17, arms up for 18–59, wave for
60–95 and rest for 96–119. These are targets. The arms have moved
only 0.7 rad by frame 59. No settling claim follows from the return.

| Solver and spacing | Frames captured | Worst area p95 | Peak extension | Closest solver sample | Frames crossing the full display surface |
|---|---:|---:|---:|---:|---|
| VBD 12 mm | 120 | 4.46% | 18.24% at 61 | 1.93 mm | none detected |
| VBD 16 mm | 69 | 4.66% | 16.20% at 60 | 1.98 mm | 35 and 39 |
| Guarded NeDO 16 mm | 22 | 0.34% | 2.26% at 19 | 1.99 mm | none in the prefix |

Both 16 mm runs were interrupted. The NeDO prefix covers only four
frames of arm motion. At equal frame counts VBD peaked at 3.17% in
those first 22 frames. Each VBD maximum over the captured lift is on
the back panel by the armhole. Refinement leaves that strain unresolved.

The native replay triangle check tested the welded vertices against all
19,980 skinned display triangles before the renderer's inset. On both
failed frames, cloth triangle 1091 crossed body triangle 7237 despite
positive solver samples. The drawn 16 mm shell had no unresolved pairs
against the inset form over the 69 frames. The inset is a display choice.
These endpoint tests cannot rule out crossings between frames.

#### Live sweep work and contact order (ftx-5yyl, ftx-80hp)

The previous strain and bend are fixed during each substep. In a
14-sweep polish each triangle's previous strain was evaluated 42 times
and each hinge's previous bend 56 times. Each now runs once when enabled.
The bolero needs 80,368 extra bytes for these references. The contact
grid now orders the triangle IDs in each bucket and the point/slot IDs
in each reaction list before use. Body distance ties use the lower face
index. Separate repeats of the original 14-sweep motion probe produced
identical position buffers for each solver on this adapter.

On Chromium SwiftShader on the 8-vCPU AMD EPYC-Milan guest, compare
`a8df950c` to `4cf4f571` on the stationary raised form with the 1,066
cotton vertices from frame 60 and zero velocities. After warm-up, six
alternating paired trials timed one 1/300 s step including readback.
VBD median went from 601 ms (558–662) to 517 ms (510–558). NeDO went
from 1,182 ms (1,150–1,476) to 1,225 ms (1,156–1,281). All gave 16.24%
peak, 4.60% area p95 and zero grid overflow. The VBD position hashes
differed across versions. Concurrent work and software GPU timings
leave hardware performance and any NeDO speed gain unestablished.

#### Sliding edges at speed (ftx-xjal, ftx-8t9g)

Two skew edges closing 9 mm in 1/300 s from a 6 mm gap could swap sides
outside a 5 mm query. The old VBD result was −3 mm even with no grid
overflow. At `5297d078` both primitives contribute their maximum corner
travel to the query bound. Track the initial side and look for a reversal
along the inertial prediction. The one-moving and two-moving controls then
both retained 3.000 mm to the displayed precision. The 45-frame pile kept
zero sampled crossings with both solvers. Its smallest sampled floor gaps
were 1.377 mm for VBD and 1.602 mm for NeDO.

On the ordinary 120-frame arm lift at this revision, VBD and NeDO reached
16.09% and 16.06% peak extension respectively. Worst area p95 was 4.65%
and 4.72%, minimum sampled body gap 1.931 and 1.971 mm. Both passed the
discrete audits. These trials preceded the sliding refit below.

Tangential travel of 9 or 15 mm could still move the point of contact away
from both anchors. At `083783ed`, repeating the local search at the predicted plane crossing
keeps the force at the sliding contact. At the predicted location VBD kept
3.000 and 3.021 mm, guarded NeDO 3.747 and 3.040 mm. Sliding clear of the
end passed freely, as did the 4 mm near miss. The initial surfaces stay
unloaded for friction when outside the band. This protects the observed
reversals. A turn during a solver iteration, a nearly parallel edge or a
different closest feature can defeat the linear prediction.

The native `accd_chord` check at 1 mm offset limited the uncorrected
sliding paths to 0.4821 and 0.4695 of their step on edge 0–1 against
3–4. It admitted all the corrected straight paths in full, checking each
cross-sheet vertex against each opposite triangle and all nine edge pairs
per triangle pair. This also held for a flat middle sheet pinched by two
outer walls. The GPU gaps on either side were 3.081 mm with VBD and
2.999 mm with NeDO. The intervals checked are straight segments between
substep endpoints. This does not check the path through solver iterations.

At 9 m/s the free motion went through the other sheet and ended clear
of it. Both endpoints passed a static crossing check while the 30% sample
failed. With protection the ending gaps were 3.000 mm on VBD and 3.017 mm
on NeDO. After the sliding refit the 45-frame pile also passed on both
solvers with minimum floor gaps of 1.422 and 1.609 mm respectively.

For cost, reset both builds to the same moving cotton positions at
frame 60 with the form held there and velocities zero. Time one 1/300 s
substep through position readback. On Chromium SwiftShader in the Linux
guest below, one warmup and six pairs per solver alternating order gave
the following milliseconds, median and range.

| Solver | Before swept queries, a378d4a4 | With sliding, 083783ed |
|---|---:|---:|
| VBD | 1,080 (920–1,306) | 1,062 (1,001–1,176) |
| Guarded NeDO | 2,511 (2,346–2,960) | 2,824 (2,402–3,405) |

Both variants had 16.24% peak extension, 4.60% area p95 and no overflow.
Position hashes matched between builds for NeDO and differed for VBD.
These short, loaded software trials leave hardware cost unresolved.

#### Earlier pile and synchronization checks

In the 45-frame pile, the unprotected control first crossed at zero-based frame 16
(edge 14–38 through triangle 256, 155 crossings that frame, 315 at peak). Protected VBD
and guarded NeDO each had zero sampled crossings or overflows, with minimum floor gaps
of 1.422 and 1.659 mm. Between-frame contact and rendered shell clearance remain separate
questions. Updating only the last colour between successive colour solves reduces
position copies per cotton sweep from 9,594 to 2,130. In four paired runs per solver,
all 1,066 positions after one substep matched the previous shader at `35b98a19` exactly
from the same cotton checkpoint with velocity reset. Hardware timing remains open.

The exported page accepted one valid synchronization and ignored duplicate and stale
replies after a drag, reset, switch from silk to linen, or unmount. The idle draw count
held at 65 over five more animation frames. The same test exercised a real step limit,
contact refusal, mismatched faces and invalid output coordinates. On the exported NeDO
page a separate wrist drag resumed from the checked opening and settled again. The
small drag raised area p95 from 0.37% to 0.45% on settling. A check can increase local
extension as it redistributes load.

The woven material now fades in fine wrinkle shading as ripple amplitude approaches
half the estimated yarn pitch. The old 2% threshold was reached by just 18, 22 and 20
of 1,166 display vertices on the saved cotton, linen and silk boleros, respectively.
The before/after position buffers matched byte for byte on all three. The effect is
optical and cannot change a sleeve silhouette or fix a collision.

At rest, the old shell collapsed where a large face pulled a shared shading normal behind a
smaller neighbor. `bfca3216` keeps the lighting and mid-surface intact and chooses a
separate outward direction across the welded faces. For face normals n, seek the shortest
d with n·d ≥ 1 for every face. Normalizing d maximizes the least outward projection.
The taper uses the worst projection across the whole fan. An infeasible fan can still
collapse. This is a local display estimate, independent of the IPC barrier.

| Baked bolero | Display vertices with zero offset before → after | Minimum face-to-reverse vertex separation |
|---|---:|---:|
| Cotton shirting | 21 → 0 | 0.315 mm |
| Linen | 11 → 0 | 0.491 mm |
| Silk | 22 → 0 | 0.024 mm |

These measurements used `ClothShell` with the bolero's 1,166 display vertices, original
solver positions and weld indices, no subdivision and the production display settings.
At each initial pose the 4,268 shell triangles (including rims) and 19,980 body display
triangles gave zero detected shell self-piercings and zero body crossings in either edge
direction. The audit merges identical coordinates for shared vertices. Distance between
paired points is neither a minimum layer clearance nor a real fabric gauge.

On Chromium 159 and the same 8-vCPU Linux guest as the replay study, the real viewer's
`dressCloth.update` ran on those inputs after ten warmups. Median CPU time per call
over seven groups of ten was 0.92 ms (0.72–1.02) for cotton, 0.90 ms (0.79–0.93) for
linen and 0.50 ms (0.48–0.54) for silk. These are repeated geometry updates at a fixed
pose, in that order. They exclude rendering and simulation and cannot rank fabrics.

For the solo recordings, the same edge test checked every retained sample from source
frame 87 onward, using the exact coordinates and 1.1 mm nominal shell. All 39 bolero
and 19 trouser samples had zero detected mid-surface and shell piercings. The bolero
retained positive offsets throughout. The trousers had four collapsed display vertices
on each of the last 18 samples, beginning at source frame 88. At the endpoint the four
map to two welded locations, represented by vertices 41 and 1529. Their incident faces
leave no common positive direction. Further correction there needs a fold geometry or
topology change. The replay check excludes the body and the joint outfit.

#### How much room the displayed cloth has (ftx-73j7, ftx-o5ns, ftx-248v)

At `366819f8` the unrefined garment renderer checks nonincident faces
against one another. A separating plane for the six offset corners of
each face protects its two skins and the rim between them. Apply the
smallest allowed fraction to every copy of a welded point. With a 0.4 mm
gap between two sheets drawn 1 mm thick, the visible gap goes from −0.6
to +0.008 mm. The diagram and solver retain the original coordinates.
The live panel indicates local narrowing, collapse and unresolved overlaps.
Moving, frozen and refined poses check the inset form triangles in the pose
of the displayed cloth readback. The wardrobe checks every frame on the
mount, skipping the cutting table. This excludes the stand, cap and trim.
This is a display clearance check. It cannot repair a solver crossing.

On all four live forms the old horizontal cut retained jaw vertices. The
display now cuts at or below the first jaw vertex and runs the open ring up
to the cap with a 20% taper. This is a visual choice for the plaster mount.
The live collider and IPC inputs keep the original anatomy.

The arm lift also loads a particular seam. In the 1,066-vertex bolero,
triangles 272 (back) and 1136 (right sleeve) share vertices 5 and 6 on
`armhole_b_R`. Inverting the material gradients gives rest lengths 12.897
and 13.514 mm. During the 120-frame rest, lift, wave and return sequence
the edge reached 14.99 mm in linen and 14.98 mm in silk with VBD. The
peaks were 14.93 and 14.89 mm with guarded NeDO and VBD polish. The
maximum principal stretch was on the sleeve for VBD and on the back for
NeDO. Check both faces when changing the ease or the cut. These are preset
simulations with checked starts. Neither the cause of the peak nor a
physical stretch limit follows from the shared edge.

The shell first tests a cached projection on each cloth face normal and
uses the grid's existing expansion when querying the form. In a paired
Node 26.15.0 CPU measurement on an 8-vCPU EPYC Milan guest, the four runs
above each supplied 121 samples including the opening, with 11,592 retained
form triangles. Five passes in rotating order gave medians of 4.45–4.81 ms
and p95 of 4.72–5.40 ms per checked shell update. The same form against
`92f0a028` took 5.11–5.41 ms median, or 2.23–2.40 ms with no form check.
The two checked paths agreed byte for byte on positions and normals. None
of these samples needed extra form taper. These times exclude skinning,
normal reconstruction on the form, solving and GPU rendering.

An offline check of both layers together with the inset form covered the 49
sewn frames of the ensemble at 1.1 mm displayed thickness. Only frame 87
needed extra taper between nonincident triangles, affecting 33 display vertices across five trouser pairs.
For triangles 5423 and 3789 the signed projection on the cross product of
the inner edges was 0.952 mm for the mid-surfaces, −0.125 mm for the old
shells and +0.019 mm with taper. A negative projection alone does not prove
a piercing.

Testing the actual skin and rim edges in both directions exposed two more
cases. On the moving cotton cuff at frame 64, the faces at vertex 952
projected through 368° around the selected axis. Four piercings remained
even at 2.5% thickness. At `976abee7` the missing sector constrains the
direction and leaves 0.115 mm between skins at this corner. On ensemble
frame 112, rounding an almost closed crease to float32 pushed a corner
1.12 nm through face 5940 of the trousers. That caused eight edge hits.
The shell now reports and collapses the unrepresentable offset at the
whole weld. This affected two vertices in frames 108–112. Up to nine
vertices per sewn sample had zero offset including other crease tapers.
After both fixes, independent segment tests detected no piercings over
65 moving cotton poses and the 49 sewn samples, including the inset form.
They exclude coplanar overlap, endpoints within a nanometre and motion
between samples.

This extra protection costs CPU time. On the 8-vCPU AMD EPYC-Milan Linux
guest, Node 26.15.0, a paired `ClothShell.update` comparison against
`d1fb36f2` used these 65 cotton poses with 1,166 display vertices at
0.55 mm thickness, without the form. After one warm traversal, four passes
alternated order per pose. Over 188 moving samples per version the median
went from 0.87 to 2.21 ms, p95 from 10.85 to 34.18 ms with concurrent jobs.
Only the final cuff pose changed geometry. These timings exclude the solver
and rendering and are sensitive to host contention.

#### Rounded display between solver points (ftx-9grw)

At `ba672362` the live garment and the two standalone cloth replays
split the display triangles once. Corner angles weight the normals so
a diagonal does not double one panel's influence. After the existing
fold and thickness checks, shift each pair of skin midpoints together.
Limit the shift to the remaining separation, a tenth of the shortest
incident altitude and 1.2 mm. Diagrams use zero displacement. The
rounded surface and the weave are visual estimates. All strain readings
still use the solver mesh.

On the 65 cotton poses the median midpoint shift was 0.203 mm, p95
0.906 mm. Independent edge tests found no transverse piercing on those
65 poses or the 120 native samples. Six apparent hits in the former
and eleven in the latter had coplanar endpoints under integer orientation
tests. Coplanar overlap and continuous motion remain outside this check.
Up to five native display vertices still needed zero thickness. The 39
sewn jacket and 19 trouser samples also showed no transverse piercing,
with up to four zero offsets on the trousers. Scrubbing both recordings
forward and back gave identical geometry from the two FPZ1 windows
and the raw fallback, including the intentional hold on source frame
69 until frame 87. The joint outfit keeps its original display resolution.

With the same guest and Node version as above, 188 moving cotton updates
per version without the form increased from 2.06 ms median and 2.56 ms
p95 at `a8df950c` to 2.98 and 3.99 ms. The shell grew from 4,268 to
16,656 triangles including the rim. The paired timings exclude drawing
and simulation.

The sleeve close-up at frame 60 also revealed repeating bands in the old
wrinkle shading. At `0c097098` local crests vary over the flat pattern and
the filtered wrinkle, seam and hem shading uses only first derivatives.
The position buffers for this sleeve and the three saved boleros matched
byte for byte across both shaders and after zooming. Visible relief remains
an estimate and cannot alter the silhouette.

### Replay cost and error

At `f66f5365` the 64×64 FTGV files drove assembly. The player stopped the inverse transform
at the first sewn frame. FPZ1 carried the original board and sewn sequence with temporal
differences of float bit patterns, zigzag coding, byte planes and zlib. These are the
**intermediate** results. Byte counts include both streams and the joint body where applicable.
Layout JSON is common to both routes.

| Recording | Previous final p95 edge error | Restored frames including board | New bytes | Full recording bytes |
|---|---:|---:|---:|---:|
| Bolero | 8.08% | 40 | 190,055 | 1,665,936 |
| Trousers | 21.87% | 20 | 291,289 | 2,259,684 |
| Coupled outfit | 10.55% upper, 18.76% lower | 50 | 1,432,192 | 7,826,656 |

Every restored sample had zero coordinate error. The old errors count each triangle's three
edge occurrences. The original 98.5% compression figure applies to the atlas corpus alone.
Chromium also returned matching endpoint geometry for both individual garments when the
precision response was deliberately withheld, including a switch to diagrams and back.

#### Exact assembly and motion (ftx-ldjj, ftx-zo6a)

The display holds the last independent panels during zip, then cuts to the admitted welded
state. On the last visible wrap (source frame 69), the atlas displaced trouser vertices by
2.50 mm at p95 and 6.87 mm at worst. The often larger error in the skipped sample at 84
(9.13 mm maximum) was a recording error only. Neither measures physical strain.

The player now requests two disjoint FPZ1 windows, one for the board and sewn samples
and one for all intervening assembly samples. They decode directly into one coordinate
array. The compression experiment still uses the standalone atlas. The static build
checks each source SHA-256 before providing integrity metadata. On missing or invalid
data the player requests the original recording. The cut and sample selection are unchanged.

| Recording | Samples, all exact | Previous bytes | Current bytes | Previous median decode ms (range) | Current median decode ms (range) |
|---|---:|---:|---:|---:|---:|
| Bolero | 69 | 190,055 | 392,231 | 52.7 (41.1–65.8) | 8.4 (8.0–9.3) |
| Trousers | 49 | 291,289 | 998,037 | 40.3 (32.4–68.5) | 12.5 (10.2–13.9) |
| Coupled outfit | 136 | 1,432,192 | 3,965,970 | 253.7 (193.6–297.8) | 58.0 (51.8–85.0) |

Chromium 159.0.8154.6, 8-vCPU AMD EPYC-Milan Linux guest. One warmup, seven paired trials
alternating order. Inputs were already resident. The comparison times the assembly atlas
decode and sewn restoration against both exact windows. It excludes network, the common
static body, mesh construction and display. The larger transfer can cost more on a slow link.
Across three additional runs, the largest sampled increase in CDP backing storage was
5.8/8.8/36.1 MB respectively. Sparse sampling can miss the peak. In the two solo studies,
30 alternating seeks after five warmups took 3.15/2.60 ms median and 5.5/2.9 ms p95
for the cloth pose update alone. These are local observations on a shared machine.

The decoder comparison checks every float bit against each original, including both joint
layers. Chromium loaded the real players, sought forward and back and repeated the exercise
with missing assembly data. The solo surface digests matched after fallback and the joint
scene reached its ready state both ways. A matching recording can still contain a
simulation defect or acquire one during shell extrusion.

### Reproduction

On an 8-vCPU AMD EPYC-Milan Linux guest with rustc 1.100.0-nightly (908501772), seven release
trials of ten stationary queries on two 33×33 sheets 2 mm apart, 3 mm search, returned the same
81,602 ordered pairs. Median time was 124.86 ms fresh (107.68–128.43) and 9.56 ms with reuse
(7.75–26.63). This isolates repeated candidate search. No end-to-end speedup is inferred.

```sh
cargo test --locked --release -p ftx-drape --lib self_list_ -- --include-ignored --nocapture
cargo test --locked --release -p ftx-drape --lib -- --test-threads=2
cargo test -p ftx-drape --test kat --test kat_contact --test kat_realism --test self_contact
cargo test -p ftx-conformance --test solver_work_ledger
cargo test -p ftx-wasm --lib live_check_enables_contact
cargo test -p ftx-wasm --lib certify_settles_the_sessions
cargo clippy -p ftx-drape -p ftx-wasm --all-targets -- -D warnings
cargo build --target wasm32-unknown-unknown -p ftx-wasm
cargo build --profile wasm-release --locked --target wasm32-unknown-unknown -p ftx-wasm \
  --config 'target.wasm32-unknown-unknown.rustflags=["-C","target-feature=+simd128"]'
cd showcase
node scripts/pack-geometry-videos.mjs --physical-only
./node_modules/.bin/tsc --noEmit --incremental false
node --test scripts/geometry-video.test.mjs scripts/live-rig.test.mjs
node --test scripts/live-cloth.test.mjs
for solver in vbd nedo; do
  opts='{}'
  if [ "$solver" = nedo ]; then opts='{"measure":true}'; fi
  LIVE_IPC_START=1 LIVE_AUDIT_EVERY_FRAME=1 LIVE_SECONDS=2 LIVE_CLOTH=shirting LIVE_SOLVER=$solver \
    LIVE_OPTIONS="$opts" node --test --test-name-pattern='follows a scripted pose' scripts/live-engine.test.mjs
done
node --test scripts/live-self.test.mjs
node --test --test-name-pattern='failed contact|material strain' scripts/live-engine.test.mjs
# Requires a current staged SIMD package. LIVE_SITE is the local exported site.
LIVE_SITE="$LIVE_SITE" node --test --test-name-pattern='only the current' scripts/live.test.mjs
for solver in vbd nedo; do
  frame=62
  if [ "$solver" = nedo ]; then frame=61; fi
  LIVE_IPC_FRAME=$frame LIVE_AUDIT_EVERY_FRAME=1 LIVE_SECONDS=2 LIVE_CLOTH=shirting LIVE_SOLVER=$solver \
    node --test --test-name-pattern='follows a scripted pose' scripts/live-engine.test.mjs
done
# Repeat with LIVE_SHORT_START=1 for the deliberately abbreviated settling window.
node --test scripts/live-nedo-parity.test.mjs
LIVE_CLOTH=silk LIVE_SOLVER=nedo LIVE_SECONDS=0.35 node --test scripts/live-engine.test.mjs
LIVE_SHORT_START=1 LIVE_CLOTH=shirting LIVE_SECONDS=0.2 node --test scripts/live-engine.test.mjs
# LIVE_PKG points at the freshly built wasm-bindgen web package.
for cloth in shirting linen silk; do
  LIVE_CLOTH="$cloth" LIVE_PKG="$LIVE_PKG" node --test scripts/live-gradient-parity.test.mjs
done
```

The release library passed 736 tests plus the separately invoked timing case. The four integration
targets passed 28 active cases and left four long cases ignored. Both session tests, all four
solver-work checks, scoped Clippy, the wasm build, TypeScript, eight geometry tests and seven rig
and NeDO tests passed. The production worker used an isolated SIMD package built with the flags
in `scripts/stage-live-engine.sh`. The build regenerates the ignored browser package.

The workspace checks at `83df8989` have independent failures. Both `cargo test` and
`cargo clippy --all-targets -- -D warnings` stop at the missing `layered` field in
`crates/ftx-cli/tests/elastic_study_workflow.rs`. `cargo fmt --check` reports
`crates/ftx-drape/src/study/fitted.rs:201`. Both edited Rust files pass rustfmt.

## Status (2026-12-09)

- Solver (2026-12-07, evening): the live figure no longer solves the cloth with NeDO. The maintainer saw the garments
  move "like jello", and measurements confirmed it (Measurements, "Why the live figure left NeDO"):
  - On our fabrics, NeDO's five iterations per substep leave the step far from converged.
  - The drape crept off a still form and gained speed.
  - The wool stretched 14–18 % (p95) when the arms rose.
  - Separately, the live contact model had no friction at edge midpoints, which carry most of a resting drape.

  The default is now vertex block descent (`solver: "vbd"`) on the same production cloth energy:
  - per substep, ten Gauss–Seidel sweeps of a per-vertex Newton step, all in one GPU dispatch;
  - friction at edge midpoints as well as at vertices;
  - the exported drape settled onto the live contact model before it is shown.

  NeDO remains available at `/live/?solver=nedo` and on `/live/bench/`. Since 2026-12-09 it runs guarded, as the
  production solver runs it: the same potential as block descent (damping, friction band, cloth-cloth pairs), every
  substep keeps NeDO's lowest-energy iterate and block descent polishes it (Measurements, "NeDO on the page,
  guarded").
- Built: the WebGPU VBD solver (default, with 3-DOF rigid coarse translation correction and 10/s velocity damping)
  and opt-in NeDO network, the rig, IK and drag, GPU body contact, GPU pair-force cloth-cloth penalty contact,
  the live loop, `/live/` (Zouave bolero in eight measured cloths on the child form; 1761 hussar dolman on an adult
  form shown on a torso mount; garden sundress in three cloths on the whole woman's form; gathered trousers in wool
  flannel with 124 tension-only elastic segments on the whole child form at 6° hip abduction), the home page's live
  section, "Check this pose" through the production solver in a worker, Print, the share card, the benchmark page
  `/live/bench/`, and the tests listed under Testing.
- Sundress (2026-12-07): its production model's principal-strain compression softening and Discrete Shells hinges are
  ported to the GPU and checked against `live_elastic_gradient` on all three cloths (Measurements).
- Gathered trousers (2026-12-07, `ftx-jknz` closed): `ftx-body` gained `LegJointPose` hip abduction
  (`--hip-abduction-deg` / `hip-abduction=6`), `bake-posable-body` takes the fused `synthetic_tapes(520)` form so it
  matches `ftx drape` with 0 base crossings (`0.0058 mm` rig error), and `ELASTIC` tension-only casing segments are
  exported and ported to WebGPU (checked against `live_elastic_gradient`, Measurements).
- Cloth-cloth contact (verified and closed 2026-12-09 across `ftx-ruyy.3.7`, `ftx-ruyy.3`, and `ftx-ruyy`):
  pair-force cloth-cloth penalty contact with rest-gap exclusion (`public/live/engine/self-gpu.mjs`, applied
  to both vertex and edge-midpoint pairs inside each vertex's initial gap) is **on by default** on `/live/`
  for both solvers (DAT truncation of NeDO's updates or of the solved step stays opt-in, `truncate: true`). All 8 live-cloth test scripts (`22/22` tests, `0` fail, `0` skip) passed on
  headless Chromium SwiftShader against the freshly rebuilt `showcase/out`: all four garments (`bolero` `0.08 mm`,
  `trousers` `0.12 mm`, `sundress` `0.33 mm`, `dolman` `0.07 mm` hold drift) finished 2 s scripted poses with
  `0` body crossings, `0` cloth-cloth crossings, and `0` grid overflows; `live-self` reduced sheet crossings
  `533 -> 0`; `live-gradient-parity` matched `live_elastic_gradient` (`rel 1.06e-5`); and `live.test.mjs` +
  `live-touch.test.mjs` verified interactive drag, touch, WASM production "Check this pose" (`Settled`),
  all garment routes, and the non-WebGPU fallback.
- Speed on real GPUs is not measured here (no GPU on this server; SwiftShader establishes correctness only):
  `/live/bench/` reports real-GPU frame times and cloth-cloth overhead on the visitor's machine.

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
     default, vertex block descent (cloth-gpu.mjs VBD): 12-18 sweeps, two dispatches per colour (its elements and
       cloth-cloth pairs, then its vertices) spread over as many workgroups as they fill; per sweep each
       vertex colour in turn: per vertex the 3×3 Newton step on G (inertia, membrane, hinges, elastics, body
       penalty at the vertex and its edge midpoints, lagged friction at both), storage barrier between colours
     or (solver: "nedo") per NeDO iteration (k = 3..10):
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
- **Cloth-cloth contact (stage 2b, `self-gpu.mjs`)** uses lagged penalty planes on vertices and edge anchors.
  The opposite reaction uses the projected contact point. Thin folds retain the closest feature's
  weights when recovering them from that point would be ill-conditioned. The two slots
  can represent opposing walls of a fold. A finite penalty can still allow penetration.
  With `truncate: true`, Divide-and-Truncate (DAT, ported from `crates/ftx-drape/src/nedo/dat.rs`) also
  limits VBD's solved displacement or NeDO's predictor, each neural update and the final polish. The polish
  starts at the guarded iterate. Velocity and the optional energy measurement use the admitted result.
  Each vertex or edge queries the cells of its entire swept box. The triangle grid covers two motion
  allowances of R = ½·γ·q from the inertial paths plus both half-gaps. The default query radius q is 5 mm
  and γ is 0.85. Nearby pairs use separating planes, combining per-vertex fractions with `atomicMin`.
  The kinematic body's outward push can override this limit in a squeeze.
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
  must cross itself (or the scene tests nothing); with the page's contact, solved by block descent and by guarded
  NeDO, an exact edge-through-triangle audit finds none.
  `scripts/live-engine.test.mjs` audits the same on the garment after the scripted poses.
- Physics: a sheet over a sphere settles, never goes non-finite, and ends outside the sphere, solved by block
  descent and by NeDO; a cloth on a moving body keeps zero vertices inside the body over a scripted pose sequence;
  the settled drape held on a still form drifts at most 3 mm RMS (`live-engine.test.mjs`, the jello check), and the
  run logs the principal stretch.
- Rig: FK + LBS reproduces the bake; IK reaches reachable targets, clamps unreachable ones, never
  exceeds a limit, stays finite at straight-arm singularities.
- End to end: the `/live/` page in headless Chromium (SwiftShader) loads, poses by scripted drags,
  reports telemetry, and shows no console errors; screenshots are looked at.
- Speed: only on real hardware. This server has no GPU; the benchmark page reports what a visitor's GPU does.

## No-claim boundaries

The live view is a fixed-budget preview on a synthetic form (ten block-descent sweeps per substep, or NeDO's
guarded passes and ten polish sweeps): not a Newton-tolerance equilibrium,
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

### Why the live figure left NeDO (2026-12-07, evening)

The maintainer saw the garments move "like jello" and not drape like cloth. The runs below measure it:
- **Engine and form.** The shipped engine in headless Chromium on SwiftShader, with the real forms.
- **Hold.** Nothing moves; a converged implicit step must keep a resting drape still.
- **Arms up.** The page's preset: shoulders 35° → 130° at the poser's 3.2 rad/s.
- **Units.** Stretch is the larger principal stretch per triangle. "Vertex weights" is the unbalanced force |∇G_i|
  in units of m_i·g, RMS over the cloth.
- **Probes.** Scratch scripts `jello-probe.mjs`, `vbd-energy.mjs`, `support.mjs`, `contact-start.mjs`.

**NeDO as shipped, on the bolero** (wool flannel, 10,000 N/m; 5 iterations per 1/300 s substep; started from the
certified drape):
- **The hold crept and sped up.** RMS drift was 1.7, 3.6, 10, 17, 28 and 39 mm at 0.08, 0.17, 0.25, 0.33, 0.42 and
  0.5 s, and RMS speed grew from 0.02 to 0.19 m/s on a still form. Energy was being added, not removed.
- **Arms up stretched the wool like rubber.** p95 stretch reached 14–18 %, the worst triangle 45–50 %; the certified
  drape's p95 is 1.6 %.
- **One substep at the held state was far from converged.** The unbalanced force fell from 2,956 vertex weights
  to 526 after 5 iterations, 117 after 30 and 51 after 60. Positions after 5 and after 60 iterations differed by up
  to 10.3 mm.
- **More iterations made the hold worse.** With 30 iterations it drifted 31 mm RMS by 0.25 s (10 mm with 5). The
  network divides its inputs by their RMS, so near equilibrium a tiny residual looks full-size and it keeps moving
  vertices.
- **Root cause: out of distribution.** The checkpoint was trained at tri_ke = 10 N/m with 30 iterations. Our cloths
  are about 1,000 times stiffer and get a sixth of the iterations.

**The live contact model, a bug that NeDO and block descent shared.**
- **Contact geometry.** No vertex of the certified bolero lies within the live penalty radius (2 mm). The nearest
  9 are at 2.0–2.5 mm, 294 at 2.5–5 mm and the rest further. Production's barrier reaches 2.5 mm, and the body's own
  vertices press on cloth faces. In the live model the drape rests mostly on edge midpoints: after settling, the
  lagged normal force is 19.3 N at edge midpoints against 4.7 N at vertices.
- **The bug: edge midpoints had no friction.** At μ = 0.4 a settled bolero slid off the shoulders exactly as at
  μ = 0 (48 mm and 51 mm RMS after 0.33 s). At μ = 1.0 it held.
- **The fix.** Edge midpoints now get the same lagged, smoothed Coulomb friction as vertices, half at each end.
  The settled bolero then holds at μ = 0.4: 1.1 mm RMS after 0.33 s, at 0.004 m/s.
- **Settling on load.** The page settles the exported drape on the live contact model before showing it
  (`LiveEngine.settle`): 30 frames with the velocity cleared after every substep, so the cloth creeps onto the form
  rather than dropping, then 40 ordinary frames.

**Vertex block descent** (`cloth-gpu.mjs` VBD; Chen, Liu, Yang & Yuksel 2024) on the same incremental potential:
- **Each sweep is a descent step.** In an f64 evaluation of G on the bolero, 0 of 30 sweeps raised it. Before the
  one-step active-set refinement for penalties a step enters, 8 of 30 did, all through the contact term.
- **Budget comparison.** The bolero settled first, then held, then arms up:

  | Substeps × sweeps | Hold drift, RMS after 0.17 s | p95 stretch 0.25 s into arms up | Peak p95 in arms up |
  |---|---|---|---|
  | 5 × 5 | 1.78 mm | 9.8 % | 13.7 % |
  | 5 × 10 (default) | 1.69 mm | 9.6 % | 14.0 % |
  | 5 × 20 | 1.09 mm | 9.7 % | 14.1 % |
  | 5 × 60 | 0.67 mm | 9.5 % | not run |
  | 10 × 10 | 1.00 mm | 9.0 % | 13.3 % |

- **The arms-up stretch is the live model's own answer, not solver error.** Tripling the sweeps leaves it
  unchanged. The form raises both arms to 130° at full speed and lifts the bolero 12 cm.
- **Other garments at 5 × 10.**
  - Sundress: holds to 0.5 mm; arms up takes p95 from 0.46 % to 1.28 %.
  - Dolman: holds to 0.55 mm; arms up takes p95 from 10.9 % to 20.6 %. Its exported production state is
    already at 10.9 %.
- **Trousers needed one more piece.** They hang from the elastic waistband, and Gauss–Seidel carries that support
  to 40 cm of leg slowly. At 10 sweeps they slid off as a whole (every height band equally): 0.36 m/s by
  0.42 s, then they blew up at the crotch. At 20 sweeps they still slid, 20 mm by 0.33 s. At 60 sweeps they
  stopped after 5 mm.
- **The remedy is a coarse correction.** After every sweep, the Newton step of G restricted to a rigid translation
  of the whole cloth. Elastic forces cancel in that sum, leaving inertia, gravity, the penalties and friction. It
  costs one 3×3 solve per sweep, from a workgroup reduction, and is capped at 1 mm. At 10 sweeps with it, the
  trousers settle 3.7 mm over 0.8 s at a speed falling to 0.009 m/s, and stretch stays at p95 0.70 %.
- **The rest of the trousers' sag.** Smoothed lagged friction treats slip below ε_v·h per step as sticking, which
  lets a resting garment creep at up to about ε_v. Block descent now takes the production session's
  ε_v = 1 mm/s (NeDO too since 2026-12-09; it had kept the 10 mm/s it was trained with). With that, the trousers'
  waist stops sinking 0.17 s into the hold.
- **The settle now ends with motion.** After its creeping part, `settle()` runs 40 ordinary frames at the same pose.
  Without them the trousers sagged another 4 mm in the first 0.4 s, then stopped. They now do it before the first
  picture.
- **Chebyshev acceleration was tried and dropped.** With ρ = 0.9 (Wang 2015, as in the VBD paper) it went
  unstable with contact after 0.1 s.
- **Cost.** Per sweep it does a few thousand flops per vertex, against the network's 102,500 multiply-adds per vertex
  per pass. Until 2026-12-21 every sweep of a substep ran in one single-workgroup dispatch, which a GPU puts on one
  core; see "Measured on a real GPU" for the change and the timings.

### Checked against production (2026-12-08)

The maintainer still saw the cloth looking wrong, including cloth passing through itself. So the live engine was put
side by side with the production solver on the same motions:
- **Production side.** The garment's recorded session, resumed as "Check this pose" does it, moved by
  `WebDrapeSession.advance`: projected Newton with IPC contact, in 0.2 s pieces as the posing room does.
- **Live side.** The live engine moves the form through the same baked arm samples. It blends world bone transforms
  linearly between samples, so the skinned surface is the same linear blend of sample surfaces.
- **What is measured.** Live minus production per solver vertex; principal stretch; cloth edges through the cloth
  (an exact edge-triangle audit); cloth vertices more than 0.5 mm inside the CPU-skinned form.
- **Path-independent check.** `certify` settles a live end state with production and reports how far it moved it.
- **Probes.** Scratch scripts `prod-reference.mjs`, `live-compare.mjs`, `compare.mjs`, `certify-check.mjs`.

**Bolero, both arms 35° → 75° at 50°/s, then held 1 s** (distances are live minus production):

| Live engine | End of move: RMS / p95 | After the hold: RMS / p95 / max | Crossings after the hold | Max speed after the hold |
|---|---|---|---|---|
| no damping | 7.1 / 9.3 mm | 12.1 / 14.0 / 105 mm | 8 | 0.19 m/s |
| damping 10/s | 8.6 / 11.4 mm | 8.2 / 10.5 / 70 mm | 0 | 0.005 m/s |

Production ends with no crossings, at 0.003 m/s.
- **The undamped cloth kept flapping.** The front panel moved 95 mm during the second after the move; production's
  moved 6 mm. The production solver's 1/20 s implicit steps dissipate such motion within a few steps; the live
  1/300 s steps hardly do.
- **Damping is air drag and internal friction.** Velocity damping at 10/s now enters every inertial prediction; at
  4/s the hold still ended 12 mm RMS from production, with 79 crossings.
- **Certify agrees.** `certify` (with its repair, which lifted cloth by at most 1.3 mm) moved the damped live end state
  1.7 mm RMS (p95 3.3 mm, max 9.2 mm) to a production equilibrium.

**Bolero, arms 35° → 90° → 35° at 50°/s, then held 1 s:**
- **Damping alone.** The live cloth ended 12.5 mm RMS from production (p95 26 mm, max 92 mm), with 10 crossings.
  Production had 2; its bolero session simulates no cloth-cloth contact.
- **Cutting the solved substep back with DAT** (`truncate: true`) made it worse: 43 crossings, 51 % peak stretch,
  53 mm RMS. Per-vertex cuts after the solve tear triangles.
- **Penalty planes inside the solve worked.** The cloth-cloth contact now on by default uses self-gpu.mjs's closest
  other triangle within 3 mm at 20,000 N/m, as a block in each vertex's Newton step, with no truncation. The cloth
  ended with no crossings, 7.0 mm RMS from production (p95 11.5 mm, max 19 mm), p95 stretch 1.07 % (production
  1.68 %), at rest.
- **The trousers needed rest exclusion.** At 3 mm and 20,000 N/m the penalty fought the trousers' waistband elastic:
  the gathers sit 2–3 mm apart at rest, and the held trousers kept pumping (27 mm RMS, 0.15 m/s, p95 stretch 7.4 %).
  At 2 mm they held (0.38 mm, p95 0.79 %), but the bolero then ended its arm move with 13 crossings.
- **Rest exclusion serves both.** Each vertex now records its gap to the nearest other cloth on the first substep
  (between 0.5 mm and 3 mm); its penalty acts only inside that gap. Results:
  - bolero up and down at 57°/s: no crossings, 7.3 mm RMS from production (p95 12.2 mm, max 17.6 mm), at rest.
    `certify` (repair lifted cloth by at most 0.65 mm) settled that end state in 27 steps and moved it 1.5 mm RMS
    (p95 3.0 mm, max 7.2 mm).
  - trousers: hold settles (2.4 mm RMS over 0.5 s, p95 stretch 1.0 %).
- **Trousers against production**, arms 35° → 45° → 35° (the 2 mm variant): 3.8 mm RMS (p95 7.4 mm, max 15 mm),
  p95 stretch 0.80 % vs 0.85 %, no crossings either side.

**The engine tests then failed on the dolman and the trousers** (scripted 2 s: rest, arms up, wave, rest):
- **Every exported drape is free of crossings**, so every crossing is the live solver's. The dolman ended with 11–16
  cloth edges through the cloth, the trousers with 2. All were between triangles one ring apart near seams, at the
  dolman's underarms and the trousers' hems. An edge slid sideways through a neighbouring panel's triangle while both
  its ends stayed clear, which a vertex-against-triangle penalty cannot see.
- **Edge midpoints got planes too.** Each edge's midpoint now has the closest triangle sharing neither end, as each
  vertex does. The dolman went to 4 crossings and the trousers to none.
- **But the held trousers crept**: 5.9 mm in 0.3 s on a still form, 7.4 mm after 0.5 s, and 4.2 mm with vertex planes
  only. With cloth-cloth contact off they held still (0.18 mm after 0.5 s). The penalty pushed the point away from
  the triangle and never pushed the triangle back, so near other cloth the forces did not cancel and the cloth pushed
  itself along.
- **It is now a pair force.** The potential ½·k·max(0, r − n·(x_P − Σ b_j x_j))², with b the closest point's
  barycentric coordinates, acts on the point and, weighted by b_j, against the triangle's three vertices. Each
  triangle vertex finds its pairs in a per-substep list that PENALTY appends to (up to 63 per vertex; drops are
  counted with the grid overflow). The held trousers now drift 0.19 mm in 0.5 s, the same as with no cloth-cloth
  contact, and settling moves the export 0.9 mm RMS instead of 5–7 mm.
- **With the pair force all four garments pass the engine test** (no crossings, held still):

| Garment | Hold drift | Crossings at the end | Worst p95 stretch | Closest to the form during the run |
|---|---|---|---|---|
| bolero | 0.08 mm | 0 | 6.9 % | 1.81 mm |
| dolman | 0.07 mm | 0 | 16.2 % | 1.22 mm |
| trousers | 0.12 mm | 0 | 0.81 % | 1.97 mm |
| sundress | 0.34 mm | 0 | 0.65 % | 1.98 mm |

  The dolman's 16 % comes from the test's "arms up", which raises its shoulders to 100°. Production baked the dolman
  only between 45° and 55°, so nothing here says what the dolman should do there.
- **Against production with the pair force** (arms at 50°/s, then held 1 s; live minus production after the hold):
  - bolero 35° → 90° → 35°: 7.7 mm RMS (p95 13.0 mm, max 21 mm), no crossings (production 2), p95 stretch 1.19 %
    (production 1.68 %), at rest (0.002 m/s);
  - trousers 35° → 45° → 35°: 1.4 mm RMS (p95 1.9 mm, max 4.4 mm; 3.8 mm with the one-sided penalty), no crossings
    either side, p95 stretch 0.81 % vs 0.85 %;
  - sundress (shirting) 22° → 35° → 22°: 1.8 mm RMS (p95 3.5 mm, max 12.6 mm), no crossings either side, p95 stretch
    0.46 % vs 0.57 %; its fastest vertex still moved at 0.019 m/s at the end of the hold (production 0.002 m/s).
- **The triangle vertices are stored as f32 numbers** in the plane record, which is exact below 2²⁴. Bitcast u32 bits
  would be subnormal floats, and an implementation may flush those to zero.
- **With the pair force the dolman also passes on vertex planes alone** (`selfContact: {edgePlanes: false}`): no
  crossings, so most of the dolman's crossings came from the one-sided push. The midpoint planes stay on as cover for
  an edge sliding through a triangle. On SwiftShader, a CPU emulation and no measure of a real GPU, settling the
  trousers (70 frames) took 200.6 s without cloth-cloth contact, 242.5 s with vertex pairs and 261.0 s with midpoint
  pairs too. Real GPUs are measured by `/live/bench/`, which has not been run on this change.
- **A sheet piling onto itself** (live-self.test.mjs) ends with no crossings. 31 pairs per triangle vertex overflowed
  there (743 dropped over 45 frames); the lists now hold 63.

**Bolero, the old "Arms up" (35° → 130° → 35°):**
- **At the poser's old 3.2 rad/s (180°/s) both solvers tangled the jacket.** Production ended with 77 crossings and
  p95 stretch 4.5 %; the live engine with 562.
- **At 60°/s production still threw cloth about above about 94°** (8–11 m/s), ending with 40 crossings; the live
  engine ended with 98.
- **So the poser changed.** It now moves at 1 rad/s per joint, near the posing room's 50°/s. Shoulders stop 60°
  outward of the base pose (95° on the child form). "Arms up" and "Wave" go to 55°.

**Sundress (shirting), arms 22° → 35° → 22° at 50°/s, damping 10/s:**
- At the end of the move: 1.4 mm RMS from production (p95 2.6 mm, max 8.8 mm).
- After the hold: 2.0 mm RMS (p95 3.7 mm, max 12.4 mm).
- The same stretch distribution (p95 0.46 % live, 0.57 % production); no crossings and no cloth inside the form,
  either side.

Not covered: production's sessions sample only the arms (the woman's and child's forms also a sit or trunk channel),
so leg, elbow and trunk poses on the live page have no production motion to compare with.

### NeDO on the page, guarded (2026-12-09)

The maintainer still saw, under `?solver=nedo`, an unrealistic drape, cloth through cloth, cloth with no thickness
and clothes moving on their own. The NeDO path lacked everything block descent had been given:
- **No cloth-cloth contact.** The page turned it on for block descent only, so NeDO's layers lay in and passed
  through one another.
- **No damping, and a friction band ten times wider** (10 mm/s, the checkpoint's), so a held garment could creep at
  up to 1 cm/s.
- **No energy check.** NeDO kept whatever its last pass proposed. Out of distribution on this cloth (above), a
  proposal that raised the incremental potential G was kept, and the held bolero sped up (39 mm in 0.5 s).

What changed (`cloth-gpu.mjs`, `live-engine.mjs`):
- **Both solvers minimise the same G**: damping 10/s, the session's ε_v, the cloth-cloth pair penalty (3 mm,
  20,000 N/m).
- **Every gradient pass also gives G.** Each element writes its share of the energy in its force vector's w,
  `VERTEX` adds the vertex's own terms (inertia and gravity from x̃, the penalties, the lagged friction) into
  `grad.w`.
- **`GUARD` keeps the substep's lowest-G iterate** (production's `monotone_guard`); after the last proposal a worse
  iterate is replaced by it, and the network's history forgets the refused update (production's
  `clear_last_update`). Iterates are ranked by the sum of per-vertex share differences from the best one, so
  an unchanged iterate is an exact tie and the ranking does not drown in the rounding of the absolute G (0.6 J on
  the trousers).
- **Then `polish` block-descent sweeps** (default 10) from the kept iterate. Production's default NeDO polishes with
  projected Newton; the GPU has block descent. The page says "NeDO + block descent".

Checks (SwiftShader, correctness only; probes `energy-fd.mjs`, `hold-probe.mjs`, `live-compare.mjs`, session scratch):
- **G is the potential of the GPU gradient.** Along the gradient and a random direction, G(x + s·d) − G(x − s·d)
  against ∫ g·d (24-panel trapezoid), s = 0.1 and 0.3 mm: within 0.5 % on the bolero (axis-aligned softening,
  quadratic hinges, body and cloth-cloth contact, friction), 0.8 % on the sundress (principal softening, Discrete
  Shells), 0.9 % on the trousers (elastic segments). A 3-point rule disagreed by 30 %: hundreds of resting vertices
  sit at a penalty's kink, where the slope is continuous and the curvature is not. Re-checked on the deployed tree
  with cloth-cloth friction acting (57 of the bolero's 579 paired points carry a lagged normal force): bolero
  within 0.5 %, trousers within 0.9 %.
- **Hold, bolero, 0.5 s after settling:** drift 0.16 mm RMS (block descent 0.13 mm), fastest vertex 1.3 mm/s
  (0.9 mm/s), kinetic energy 4.5e-9 J falling to 4.0e-9 J (block descent 2.9e-9 J).
- **`live-engine.test.mjs`, `LIVE_SOLVER=nedo`, bolero, 2 s of scripted poses: passes.** Hold drift 0.10 mm, no cloth
  edge through the cloth, no vertex inside the form, closest 1.82 mm, worst p95 stretch 6.8 % (block descent 6.9 %).
- **Against production, bolero 35° → 90° → 35° at 50°/s, then 1 s:** 7.3 mm RMS after the hold (p95 13.4 mm, max
  20 mm; block descent 7.7 mm), no crossings (production 2), p95 stretch 1.04 % (production 1.68 %), at rest
  (0.003 m/s).
- **What the network itself does.** Its step scale settles at e⁻¹⁶ ≈ 1e-7 m per pass at rest (it proposes nothing
  below `gTol`, 1e-5 N RMS) and near e⁻¹⁰ ≈ 0.05 mm while the arms move. Over the settle and the first 0.1 s of
  the hold (380 substeps) its kept passes lowered G by 1.00e-2 J from free flight and the polish by a further
  1.11e-2 J; in the hold both are near zero, and in 94 of 120 held substeps its last proposal was worse than an
  earlier one and was refused. Whether the network lets the polish run fewer sweeps is not measured.
- **The page** `/live/?solver=nedo` goes live on SwiftShader with no page errors.

- **The other three garments under NeDO** (`live-engine.test.mjs`, `LIVE_SOLVER=nedo`, 2 s of scripted poses) all
  pass: no cloth edge through the cloth, no vertex inside the form, no dropped pair.

| Garment | Hold drift (NeDO / block descent) | Worst p95 stretch (NeDO / block descent) | Closest to the form |
|---|---|---|---|
| sundress | 0.12 / 0.34 mm | 0.60 / 0.65 % | 1.98 mm |
| trousers | 0.12 / 0.12 mm | 0.81 / 0.81 % | 1.97 mm |
| dolman | 0.07 / 0.07 mm | 16.1 / 16.2 % | 1.30 mm |

  The dolman's 16 % is the test raising its shoulders to 100°, outside anything production baked.

Not measured: any real-GPU cost (`/live/bench/` has the rows).

### Measured on a real GPU (2026-12-21, ftx-fo6l)

`/live/bench/` on a Mac mini Mac16,11 (Apple M4 Pro, 20 GPU cores, macOS 26.2, mains power, Chrome 159.0.8154.113
headless, WebGPU adapter `apple / metal-3`), three passes each, 30 frames per row after 6 warm-up frames. "Before" is
the deployed engine, byte-identical to commit 40c56e0a. Milliseconds per displayed frame of 1/60 s, minimum to maximum
of the three passes:

| Scene (block descent unless named) | Before | After | Cloth speed after |
|---|---|---|---|
| bolero, cloth-cloth contact | 20.6-20.8 | 15.3-15.4 | 1.08-1.09x real time |
| sundress, cloth-cloth contact | 34.8-35.5 | 14.6 | 1.14x |
| trousers, cloth-cloth contact | 57.2-57.6 | 26.8-27.6 | 0.60-0.62x |
| bolero, no cloth-cloth contact | 17.5 | 12.8-12.9 | 1.29-1.30x |
| bolero, NeDO with polish | 25.7-26.1 | 20.4-20.7 | 0.80-0.82x |
| sheet of 4,096 vertices over a sphere | 23.8 | 6.9-7.0 | 2.38-2.43x |

- **Why it was slow.** One workgroup runs on one GPU core. Spreading each colour over workgroups halved the trousers
  (57 to 30 ms) but slowed the bolero from 20.7 to 22-24 ms: an empty dependent dispatch costs 1.3 us there, and a
  colour step cost 14-25 us, set by one vertex working through its twenty or so elements in turn.
- **The change.** Each colour's elements are evaluated in parallel, one invocation per corner, and then gathered per
  vertex. The same dispatch publishes the previous colour's positions, and the blocks of the rigid-translation
  correction are evaluated in parallel before one workgroup adds them up in the old order.
- **Same cloth.** On that GPU, all sampled positions of the two engines agree bit for bit: four garments with
  cloth-cloth contact, the bolero without it and the bolero under NeDO, 8 settling frames and then 40 frames of raising
  and lowering the arms, sampled every tenth.
- **Checked on that GPU too.** `LIVE_GPU=1` runs the live test suites on the machine's own adapter. The cloth,
  self-contact, gradient and NeDO suites pass there (21 tests, seconds instead of minutes). Two-second scripted motions
  with every frame audited on the CPU pass for the bolero in cotton shirting, linen and silk under both solvers and for
  the sundress: no vertex inside the form, no cloth edge through the cloth. On December 23 the same check passed under
  block descent for everything else the live pages ship: the bolero in its default cloth, denim, drill, leather and
  satin, the sundress in denim and leather, the trousers and the dolman (120 frames each, smallest gap 0.74 mm on the
  dolman). The dolman's 13 % p95 stretch comes from arms at 100°; it was baked for 45° to 55°.
- **Not claimed.** These rows time the solver's own steps, not a visitor's frame rate with drawing and dragging. No
  phone and no other desktop GPU has been measured. The trousers are still below real time.

#### Six vertex colours instead of nine (2026-12-23, ftx-jav5)

Every colour costs two dispatches a sweep. Greedy colouring gave all four garments nine. `colourVertices` now starts
from DSATUR and removes one colour at a time by tabu search, down to six, in at most 0.1 s when a garment loads. Same
Mac and page as above, three alternating passes of each engine, milliseconds per displayed frame:

| Scene (block descent unless named) | Nine colours | Six colours | Cloth speed with six |
|---|---|---|---|
| bolero, cloth-cloth contact | 15.4-15.5 | 12.2-12.4 | 1.34-1.37x real time |
| sundress, cloth-cloth contact | 14.7-14.8 | 11.8 | 1.41-1.42x |
| trousers, cloth-cloth contact | 26.8-27.0 | 21.4-21.5 | 0.77-0.78x |
| bolero, no cloth-cloth contact | 12.8-12.9 | 9.8-9.9 | 1.68-1.70x |
| bolero, NeDO with polish | 20.4-20.5 | 17.3-17.4 | 0.96-0.97x |
| sheet of 4,096 vertices over a sphere | 6.9 | 7.3 | 2.28-2.29x |

- **The sheet gained nothing.** Greedy already gave that regular grid six colours; the new groups are only shaped
  differently, and it runs about 0.4 ms slower. No page a visitor sees uses it.
- **As accurate per sweep.** From the same cloth and speeds, one displayed frame was solved with each colouring and
  compared with its own 600-sweep frame, at ten moments of the scripted motion. RMS error at the shipped sweep counts,
  nine against six colours: bolero shirting 1.35 / 1.35 mm, silk 1.47 / 1.45, leather 0.49 / 0.50, linen 1.06 / 1.07,
  sundress 0.166 / 0.168, trousers 0.007 / 0.007, dolman 0.74 / 0.75. The sweep counts stay as they were. The
  scripted motion only raised the arms, so the trousers' figure is for standing still below the waist; with the legs
  moving it is 1.8 mm (next section).
- **Not the same positions.** The colours set the order the cloth is solved in, so a motion ends elsewhere: 7-12 mm RMS
  on the bolero, 2.7 mm on the sundress, 1.4 mm on the dolman, 0.02 mm on the (standing) trousers. Changing the sweeps
  by one moves a bolero's end by 9-15 mm with either colouring, so this is how far such a motion scatters, not an error
  of the new order.
- **Every shipped cloth passes the audited arm motion with six colours**: 13 garment and cloth pairs under block descent
  and the bolero in shirting, linen and silk under NeDO, 120 frames each, no vertex inside the form and no cloth edge
  through the cloth. The cloth, self-contact, gradient and NeDO suites pass on that GPU.

#### Moving legs (2026-12-23, ftx-xury)

Until this date every audited motion raised the arms, which leaves trousers standing still. `LIVE_MOTION=legs` (the
default for the trousers) lifts the left knee (hip 60°, knee 70°), swings the right one out (45° forward, 25° outward,
knee 60°), then plays the page's "Bend and turn" and stands. Same Mac, every frame audited:

- **It passes.** Trousers and the sundress in shirting, 120 and 240 frames each: no vertex inside the form, no cloth edge
  through the cloth, smallest gap 1.80 and 1.26 mm, worst p95 stretch 2.99 % and 0.94 %.
- **It is less converged than the arms suggested.** One frame of the moving trousers is 1.8 mm RMS from the same frame at
  600 sweeps (300 sweeps: 0.64 mm), and small errors in one direction add up. Over the whole four seconds, distance from
  the same motion at 200 sweeps, worst sample of each pose, mm RMS (150 or 199 sweeps instead of 200: 5-14 mm, the
  scatter of folds that settled differently):

  | Sweeps | Left knee up | Right knee out | Bend and turn | ms per frame |
  |---|---|---|---|---|
  | 4 | 41.6 | 40.1 | 23.6 | 9.5-9.8 |
  | 8 | 36.9 | 31.1 | 21.9 | 14.8-15.3 |
  | 12 (shipped) | 33.5 | 28.2 | 20.0 | 20.2-20.4 |
  | 16 | 30.3 | 27.6 | 19.8 | 25-26 |
  | 24 | 27.3 | 24.0 | 20.4 | 35 |

  The times are from before the next section's change. With sweeps alone the trousers trail a lifting knee by about 3 cm at
  any count a frame can afford; "Trousers that keep up with the leg" below is what fixed it. None of this measures where
  real trousers would be at that moment.
- **More, smaller substeps do not help.** 8 to 15 substeps with 2 to 5 sweeps cost the same time and give the same 33-36 mm.
- **Starting from the last substep's correction was tried and dropped (ftx-x0vx).** Block descent starts from free flight
  plus the part of the last acceleration along gravity. Starting from 0.75 of everything the last solve added, averaged
  over neighbours, cut the trousers' lag on the lifted knee from 23-24 to 11-15 mm (mean over the pose, at 11, 12 and 13
  sweeps) and roughly halved it on the linen, denim and leather boleros, for 0.2 ms a frame or less. But it feeds energy
  into free cloth: a loose strip held by one edge swung harder and harder, damped or not. Taking only the share that
  lowers the step's own energy kept most of the gain (15 mm) and still drove a strip of the shirting's stiffness from 0.07
  to 0.65 m/s at the page's damping, where today's start lets it fall to 0.02. The five live suites and all 20 audited
  motions passed with the first, unstable version: on a worn garment the body holds the cloth and hides it.
- **Starting nearby cloth with its limb's change of motion was tried and dropped too (2026-12-24).** It feeds nothing back,
  so it cannot shake, but it hardly helps: left knee 23.8 to 21.4 mm, the other poses within 1 mm.

#### Cloth-cloth contacts in parallel (2026-12-23, ftx-4kjj)

Cloth-cloth contact took 0.85 of the trousers' 1.34 ms per sweep. Each vertex walked its own contacts, about four in five
trousers vertices have none and the busiest has 28-36, so one vertex set the time of its whole colour. Now each substep
counts, places and stores every (vertex, plane) pair in colour order; a colour's elements dispatch evaluates its pairs, one
per invocation; and each vertex only adds up its own rows, in the order it always did. Same Mac, alternating with the
previous engine, best of six, milliseconds per 5-substep frame:

| Garment | Before | Now |
|---|---|---|
| trousers | 19.6 | 14.7 |
| sundress | 11.3 | 10.6 |
| dolman | 12.5 | 11.2 |
| bolero | 12.5 | 11.7 |

- **The same solve, to rounding.** From the same state one sweep of a piling sheet differs from the previous engine by at
  most 4e-5 mm, on that GPU and on SwiftShader. Over a motion rounding decides which way a fold falls, so later positions
  differ as they do between any two runs that are not bit-identical.
- **It repeats bit for bit** on both. The first version placed the pairs in the order they arrived; on SwiftShader (not on
  the Mac) that moved a piling sheet by up to 3 mm in one substep, differently in every run, and let it pass through
  itself. Why SwiftShader did so was not found; the fixed order removes the dependence. The piling test now runs the same
  pile twice and requires the same positions, and fails on that first version.
- **A colour with more pairs than its dispatch has invocations** evaluates the rest in the vertex pass. Forced with 16
  rows, that path gives the same positions as the normal one.
- The five live suites pass on both GPUs (27 tests each), and all 20 audited motions pass on the Mac: the 13 garment and
  cloth pairs on the arms, trousers and sundress on the legs, and four under NeDO.

#### Light boleros that shook while they hung (2026-12-24, ftx-1dou)

After arms up, a wave and back to rest, the satin and silk boleros could start to shake with nothing moving them. It
depended on luck: at the shipped 18 sweeps satin hung quietly for twelve seconds and then burst (99th percentile of the
vertices' step between displayed frames 16 mm, one vertex over 133 mm); at 28 sweeps it shook within four.

- **Cause 1: every sweep visited the colours in the same order.** A substep stops well short of convergence, and with one
  fixed order the error it leaves is lopsided, which feeds energy into the motions the sweeps correct slowly, once per
  substep. Going up through the colours and back down makes it even-handed. The first version turned round after every
  sweep; since later the same day it goes up for the first half of a substep's sweeps and down for the second (see "The
  strip test was wrong" below).
- **Cause 2: the start of each solve.** It added the part of the last step's acceleration along gravity, and with it the
  unconverged part of the last solve. Boleros now start from plain free flight.
- **Neither is enough alone** on the real garment: with only the first change satin still shook at 18 and 22 sweeps.
- **Standing for 30 seconds after the wave,** worst of three ten-second windows, 99th percentile of the step between
  displayed frames, mm (M4 Pro, one run each):

  | Bolero cloth | default | denim | drill | leather | linen | satin | shirting | silk |
  |---|---|---|---|---|---|---|---|---|
  | Before | 0.74 | 0.67 | 1.4 | 0.75 | 1.2 | 16.1 | 2.0 | 9.8 |
  | Now | 0.53 | 1.5 | 0.75 | 0.83 | 0.28 | 0.27 | 0.45 | 0.76 |

  Denim's 1.5 and silk's 0.76 are in the first window, while folds still slide into place (silk's worst vertex moves
  99 mm); after that they stay under 0.8 and 0.3. Leather and denim never shook and are no calmer than before.
- **Only the boleros use it** (`steady`, on up to 1,500 vertices). The dolman, sundress and trousers hang still either
  way, and following the legs the sundress and trousers lagged further behind the 200-sweep path with it: 76 against 47 mm
  and 20 against 16 mm in the bend (mean over the pose, RMS), 13 / 12 and 27 / 24 mm on the lifted knee. They solve
  exactly as before, bit for bit. On the six bolero cloths measured (not drill or linen) the lag changed by less than the
  scatter between two converged runs, up or down, and a frame costs the same.
- **The strip test was wrong, and it hid a fault in the first version.** The test was a 4×30 strip with satin's stiffness
  and weight and no gravity, which can only slow down. One end was made a million times too heavy to hold it still, and
  two starts were run. At that weight rounding decides which starts run away, so an engine that is the same to rounding
  passed or failed by luck; at 10,000 times none of the three orders runs away at all. A strip with no heavy end settles
  it. Starts of 96 that keep moving (over 0.1 m/s RMS between 0.8 and 1.4 s, 18 sweeps, M4 Pro):

  | Strip | Same order every sweep | Turning round after every sweep (first version) | Once, halfway (now) |
  |---|---|---|---|
  | free | 0 | 89 | 0 |
  | one end a million times too heavy | 43 | 10 | 1 |

  Without damping a free strip should keep its 0.5 m/s. The first version sped 47 of 48 past 0.6, one to 2.1; now 47 of 48
  stay below 0.6 and one reaches 0.98, so a little energy can still get in where nothing damps the cloth (the page always
  does). Why turning round every time feeds a free strip was not found; more sweeps only help slowly (18 of 24 starts
  still move at 32 sweeps, 2 at 64). The first version was never on the public site.
- **On the garments the two versions are equally calm.** The same 30 s, all eight cloths, and satin and silk at 13 to 28
  sweeps with the new order: the 99th percentile step stays under 3 mm in every window (worst 2.9, satin at 20 sweeps, in
  the first ten seconds), and no run bursts. Neither version is calmer across the cloths; these are single runs. The
  "Now" row above is the first version's.
- `live-cloth.test.mjs` now runs free and held strips: 4 and 12 starts on a real GPU, 1 and 2 on SwiftShader, which takes
  about a minute a start. The free strips fail the first version, the held ones the fixed order.

#### Trousers that keep up with the leg (2026-12-24, ftx-x0vx)

The correction after each sweep moves the whole garment as one rigid piece, but only shifted it. Once a substep, halfway
through the sweeps, it may now also turn (`turn`): the same external blocks, summed into a 6×6 system instead of a 3×3 one,
since the forces inside the cloth have no moment either. Distance from the same motion at 200 sweeps, mean over the pose,
mm RMS, M4 Pro:

| Garment | Solve | Left knee up | Right knee out | Bend and turn | Standing after |
|---|---|---|---|---|---|
| trousers | 12 sweeps (before) | 23.8 | 20.4 | 16.1 | 8.0 |
| trousers | 11 sweeps and the turn (now) | 5.7 | 11.0 | 14.3 | 6.7 |
| trousers | 199 sweeps (scatter of folds) | 1.8 | 8.2 | 12.0 | 6.0 |
| sundress, shirting | 12 sweeps / 12 and the turn | 12.4 / 11.7 | 26.3 / 23.5 | 47.3 / 37.5 | 35.7 / 31.7 |
| sundress, denim | 12 sweeps / 12 and the turn | 8.5 / 8.9 | 30.2 / 26.4 | 46.2 / 43.5 | 22.5 / 20.7 |
| sundress, leather | 12 sweeps / 12 and the turn | 8.0 / 7.7 | 30.3 / 29.0 | 42.8 / 33.9 | 24.1 / 19.5 |

- **How it was found.** The gain was measured before any GPU code: the engine's own gradient, a finite-difference matrix
  and a solve on the CPU between sweeps, for 1 to 8 blended regions that shift and turn. Four regions gave 4.6 / 11.2 /
  12.3 mm on the trousers and one gave 5.4 / 10.9 / 14.1, so one region, which needs no elastic stiffness, was built. The
  shift-only step after every sweep is still needed: without it the trousers fall 45 to 124 mm behind. Two turns a substep
  were worse than one (7.4 / 14.7 / 16.5), and so was one after every sweep (7.1 / 16.5 / 20.4).
- **Trousers and sundress only.** The dolman was within 1.5 mm and went to 3.1; the bolero did not change. Both solve
  exactly as before, bit for bit. What is left of the sundress's lag is in its folds.
- **Cost.** From the same state the turn costs nothing measurable: 15.45 and 15.46 ms a frame with the knee up, 12 sweeps
  each. Each on its own path, trousers that follow the leg take longer to solve (16.3 against 15.6 ms), and doing one sweep
  less more than pays for it: side by side, 13.8 ms a frame now against 14.6 before. On the public page, a visitor dragging
  the left foot up and down got 0.88-0.95x real time with the new engine swapped in and 0.86-0.92x without (four passes
  each). The 0.97-0.99x below is for standing trousers.
- **Checks.** Standing for 30 s after the legs moved, trousers come to rest sooner (worst vertex in the first ten seconds
  5 mm, was 17) and the sundress about as before. Eight motions, six on the legs or arms of the sundress in three cloths and
  two on the trousers' legs, audited every frame: no vertex inside the form, no cloth edge through the cloth, smallest gap
  1.24 mm. Over six knee lifts the waistband slips 27 mm down; before it was 13, and 40 at 200 sweeps. It drops
  about 21 mm on the first lift and then stays 21 to 32 mm down, and a tenth or ten times the friction's smoothing speed
  changes nothing, so it takes a lower seat once and does not go on sliding.
- `live-cloth.test.mjs` checks the shift and turn of a sheet against tilted planes with a direct f64 solve of the six
  unknowns: 0.006 µm apart on a 27.6 µm move. The five live suites pass on that GPU and on SwiftShader (29 tests).

#### Reading ahead, and edge planes in parallel (2026-12-24, ftx-fidj)

GPU timestamps put 6.9 of a trousers frame's 14.8 ms in the per-vertex solve, 21 µs for each of its 330 dispatches, mostly
waiting for memory. Three changes, none of which changes what is solved:

- the body's planes at a vertex's edges are evaluated in the parallel dispatch before the solve, like the contact pairs;
- the solve reads four element rows, and four contact pairs, before it uses the first, and adds them in the same order;
- the second look at planes the vertex was clear of is skipped when its step is too short to reach any of them.

Milliseconds per 5-substep frame, alternating with the previous engine, best of six, M4 Pro:

| Garment | Before | Now |
|---|---|---|
| trousers | 13.9 | 11.0 |
| sundress | 10.0 | 8.0 |
| dolman | 11.2 | 8.7 |
| bolero | 11.8 | 9.6 |

- **The same solve, to rounding:** from the same state one sweep differs from the previous engine by at most 8e-5 mm on
  the trousers, dolman and bolero (the bolero before its change of order above). Folds then drift apart as they do
  between any two runs that are not bit-identical.
- **On the public page,** dragging the left foot up and down for 8 s, three passes each: trousers 0.97-0.98x real time and
  58-59 new frames a second with this engine swapped in, 0.83-0.93x and 50-56 as served. The sundress was already at
  0.96-0.99x and stays there. Headless Chrome on the same Mac; no phone or other GPU was measured.
- **Tried and left out:** storing the swept boxes of the contact search (0.2 ms), other cell sizes (at most 16% of the
  search, and they change the order contacts are found in), sorting in private memory (2-3 times slower).
- The five live suites pass on that GPU and on SwiftShader (29 tests), and so do 20 two-second motions audited every frame.
  Longer motions fail, with this engine and with the public one: arms up for seven seconds, then waving. In the crease of
  the bent elbow the two skins come within 3 mm of each other, too close for two layers of cloth. Five of the eight bolero
  cloths (default, linen, satin, shirting, silk) then have up to 4 of 1,066 points inside an arm, at most 2.8 mm deep; none
  is left inside at the end (ftx-wnp9). Two fixes were tried on the M4 Pro and left out:
  - A body four times stiffer (80,000 N/m) cut the time points spend inside from 38 to 6 point-seconds over the eight
    boleros and the dolman. But satin and linen still failed the audit, denim went through itself at 5 places where it now
    passes, and the converged sundress moved by up to 149 mm RMS. At 40,000 N/m three cloths still failed.
  - One contact plane that clears both skins of a crease gave 30 point-seconds alone and 4.5 with the stiffer body.

#### What the page delivers (2026-12-23, ftx-t3e9, ftx-hb7z)

`/live/` itself on the same Mac: built site, headless Chrome 159, 1440×900 at 2x, block descent, "GPU only", a new pose
every second for ten seconds, garments and builds alternating. The screen refreshed every 16.7 ms throughout. "Cloth
speed" is cloth time over wall time; "new frames" are cloth frames drawn a second. Ranges over the passes:

| Garment | Public site (nine colours, 3 passes) | Six colours (6 passes) | And every frame drawn (6 passes) | And contacts in parallel (3 passes) |
|---|---|---|---|---|
| bolero | 0.86-0.87x, 48-49 new frames | 0.90-0.99x, 43-49 | 0.96-0.97x, 58 | 0.98-0.99x, 59-60 |
| sundress | 0.97-0.99x, 30-38 | 0.97-0.99x, 37-57 | 0.98-0.99x, 59 | 0.97-0.98x, 58-59 |
| trousers | 0.61x, 37 | 0.75-0.76x, 43-45 | 0.73-0.76x, 44-45 | 0.97-0.99x, 58-59 |
| dolman | 0.80-0.82x, 46-47 | 0.93-0.95x, 45-52 | 0.93-0.97x, 56-58 | 0.97-0.99x, 58-59 |

- **Why frames were lost.** Two readbacks can finish between two refreshes. The engine kept only the newest, so cloth
  solved in real time still moved in uneven steps. `LiveEngine.nextFrame()` now hands out the older one first and the
  newest at the next refresh. The picture is at most one refresh later than before.
- **Not claimed.** Headless, on a shared machine (load average 7 to 14, once 37 just after the first series, and falling
  from 100 five minutes before the last one; its two builds alternated). No phone,
  no other desktop GPU, no display latency, and nothing about dragging by hand.

#### Safari's engine (2026-12-24, M4 Pro, the system WebKit of macOS 26.2, off-screen web view)

- `/live/` on the public site: ready in 3.7 s, 59.5 refreshes a second, no script errors. Without WebGPU the page shows its
  fallback message.
- One frame of work took as long as in Chrome on the same Mac, within 4%: bolero 10.3 ms against 9.9, trousers 12.2 against
  12.1, sundress 9.1 against 8.8, dolman 9.0 against 8.9.
- The two browsers' cloth differs by at most 0.07 mm RMS after one frame, and by 2.9, 10.6, 0.6 and 1.1 mm after 240 frames
  (same order), as folds drift apart between any two runs that are not bit-identical.
- **Not claimed.** Safari itself was not driven, only its engine. No iPhone or iPad was measured.
