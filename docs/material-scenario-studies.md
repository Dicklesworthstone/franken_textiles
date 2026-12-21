# Fixed-shape material scenarios with optional cloth motion

`ftx-ms2` now has an executable drape/heat/manufacturing composition, built on the existing
source-locked `ftx-material-study/1` request. Each alternative starts from the original pattern,
is bound through the existing material selection authority, and gets a **new production drape**.
An optional prescribed body trajectory then continues that same sewn cloth through movement.
No earlier alternative's cloth state, relaxation/plastic history, final pose or heat map is reused.
This is a software delivery, not closure of the empirical or optimization gates in plan §25.10.

## Guided browser studies

The material workbench can author the same scenario directly, or retain a complete original
scenario/matrix file. Guided cases include the original fit contract, optional sheet/layered heat
and vapor policies, material-direction strain and body-contact scopes, and prescribed body motion. Save
1–8 named snapshots to compare the same body and material/design alternatives under different
operating conditions. Each saved case keeps its original input fragments and numerical budgets;
editing the next draft does not change saved cases. Replacing a pattern clears the garment-specific
cases, motion endpoints and strain/contact scopes, and disables the retained transport policies.

Steady independent-sheet heat supports both nominal comparisons and complete source-reported
bounds. Choose the signed objective direction explicitly, and optionally supply inclusive lower
and upper power limits. A bounded decision requires the entire admitted interval to satisfy its
limits; absent intervals retain the nominal result but cannot qualify that decision. Overlapping
intervals are not a proved ordering. The selected comparison basis applies to objectives, while
limits can explicitly choose a separate basis. Source bounds do not include unreported uncertainty
in geometry, films or reservoir temperatures.

The guided comparison also exposes signed `body_coverage_power_w`, independent-sheet and
covered-body vapor heat/mass rates, and complete-motion covered-vapor energy/mass totals. All seven
support nominal or source-reported bounds with explicit objective directions and inclusive
lower/upper limits. Sheet and covered totals describe different domains; they are never summed.
Covered-vapor metrics and required consumers need complete coverage of the declared body domain,
even when a partial covered subtotal is available. Heat can retain its explicit bare-body paths.
Potential transport does not establish available sweat, actual evaporation or comfort.

Retain the original `coverage` and `vapor_coverage` fragments rather than a computed map; both
declare `body_triangle_ids`, `instance_layers`, `settings` and `conditions`, and dry coverage may
retain qualified `thermal_bridges`. Independent-sheet vapor uses original
`ftx-vapor-surface-conditions/1` conditions. Moving totals additionally require
`motion.vapor_coverage_history` in the original motion file, with explicit integration and geometry
work limits, and `vapor_coverage` in the same case. The builder preserves source text and leaves
physical/source admission to each native consumer. Missing intervals or a refused optional
transport consumer leave independent numerical and manufacturing results inspectable. See
[the guided workflow](browser-material-workbench.md#compare-layered-heat-and-potential-vapor-transfer)
for source selection, units, work allowances and case snapshots.

Enable material-direction strain to inspect all retained physical instances, exact named
instances from a drape report, or named regions within a continuous panel. Six initial and
six complete-motion extrema expose warp E11,
weft E22 and engineering shear 2E12. These are signed dimensionless Green strains; the guided
controls never turn them into percent elongation or invent acceptable fabric limits. Raising a
minimum and lowering a maximum are separate explicit objectives. Minimum-strain constraints
apply lower bounds, and maximum-strain constraints apply upper bounds. All strain decisions use
the nominal basis and can accompany reported-bound heat or mass objectives through explicit
nominal limits.

For a local zone, select **Named polygon regions within physical instances** and save a region name, its exact physical
instance ID and a convex polygon in flat millimetres. Each line in the polygon field is an
`x, y` pair; either winding is accepted, without repeating the closing point. The coordinates
belong to the physical instance after mirroring and simulation scale, before grain rotation.
They are not body coordinates or a region that automatically follows an anatomical landmark.
An altered design recomputes membership on its new flat mesh against the same authored polygon.
Changing or adopting a garment clears the previous region definitions in the workbench.

Regions select **whole retained triangles by their exact mathematical centroid**; boundary
centroids count as inside. No triangle is clipped or subdivided, and the cloth topology is
unchanged. Every named region must select at least one triangle, and a retained triangle may
belong to at most one region. A shared polygon boundary can therefore refuse when a triangle
centroid lies exactly on it. Leave the unselected fabric outside the scope or adjust the polygons
explicitly; the engine never silently drops a conflicting triangle.

The native scenario form is:

```json
"material_strain": {
  "schema": "ftx-material-strain/2",
  "max_triangle_samples": 100000,
  "regions": [{
    "id": "shoulder-zone",
    "instance": "front.R",
    "selector": {
      "kind": "whole_triangle_centroid",
      "polygon_mm": [[0, 0], [80, 0], [80, 60], [0, 60]]
    }
  }]
}
```

Use 1–256 unique region names and 3–32 distinct vertices per convex polygon. Version `/2`
requires `regions` and excludes `instances`; the existing `/1` request retains its whole-instance
behavior. The triangle-sample allowance counts selected triangles across the initial state and
every accepted motion sample. A separate bounded selector workload prevents a large collection
of polygons from causing unbounded preparation.

Existing comparison metrics apply to the **union of all selected regions**. Named regional
summaries expose each zone's signed extrema and the source triangle, time and sample responsible.
They also report the selected reference area and exact triangle IDs; neither the polygon's area
nor unselected fabric substitutes for that selected area. If different zones need independent
limits, use explicit named cases with their own regional policies and comparison constraints.
Static and motion reports bind the original selectors, full retained flat mesh and material
sources. Comparison reconstructs the complete partition before admitting a result, and rejects
empty, overlapping, stale or inconsistent regional receipts. Independent manufacturing, drape
and heat results remain available when regional inspection refuses. These numerical requirements
do not establish a material failure threshold, physiological comfort or empirical garment fit.

Enable motion and choose either 1–16 authored absolute pose endpoints or an original
`ftx-drape-motion/1` JSON request. Original files preserve complete transient heat/water inputs
and source numbers. Form endpoints specify cumulative time after draping, arm abduction and
standing, seated or squat legs; no endpoint pose is inferred from a previous one. Use Add or
Replace to save an endpoint: typing in the endpoint fields prepares a draft without changing
the saved path or an active request. Switching between form and file retains both drafts;
only the active source and its work policies affect a run. The selected body shape is reused throughout. Separate trial, collision, retained-vertex and triangle-sample allowances
bound the existing production consumers. Complete-motion extrema include the initial state and
every accepted sample. Missing scope, exhausted work and refused trajectories stay explicit,
while independent initial drape, heat and manufacturing results remain available. Source and
policy edits cancel obsolete work and withdraw stale downloads; exact generated requests replay
through the commands below.

## Native commands

```sh
ftx materials scenario-study pattern.json study.json scenario.json body-input.json model.ftxbody --json
ftx-materials scenario-study pattern.json study.json scenario.json body-input.json model.ftxbody
```

The four JSON inputs share a 64 MiB limit; the converted Anny model has a 512 MiB native read limit.
The commands read inputs without modifying them and print a report. The main CLI uses its usual
`result` envelope; the companion prints that result directly. Use the existing model converter to
obtain `model.ftxbody`. This command does not download model assets or upload body evidence.
The body input may be a legacy measurement document or an explicit `ftx-scenario-body/1` request.
Legacy measurements keep the existing tape-fit behavior: require `wearer.age_months`, fit once in
the standard 35-degree straight-arm reference pose, and reuse that shape for every material.
An explicit request can instead reuse an accepted multi-frame shape **without fitting again**,
and independently choose arm abduction and leg posture. No material enters body fitting.

## Body evidence and independent poses

`ftx-scenario-body/1` accepts `measurements` (default `{}`), optional `accepted_body_fit`, and
`arm_abduction_deg` (default 35, finite, inclusive range 0..180), `legs` (`standing`, `seated`, or
`squat`; default `standing`), and `leg_fraction` (finite, inclusive range 0..1; default 1).
The fraction scales only the selected leg rotations: zero leaves standing legs, one reaches the
existing complete posture, and intermediate values let the garment follow smaller explicit bends.
Arms stay at the requested straight-arm abduction. Unknown fields refuse. Omit
`accepted_body_fit` to perform a tape fit; an explicitly null, rejected or inconsistent report
refuses instead of falling back. Changing the requested pose never changes the tape-fitting
reference pose or the accepted shape parameters. Nappy occupancy is also calibrated once in its
fixed reference pose and retained across all requested postures. Omitted posture fields preserve
the previous standing request serialization and behavior.

To reuse a fit, put the **complete intact `ftx-body-fit/1` report** in `accepted_body_fit`, not its
filename or the CLI envelope. For example, this creates a new request while retaining the report's
original JSON text; it neither edits the accepted source nor invents new body measurements:

```sh
python3 - <<'PY'
import json
from pathlib import Path
report = Path("body-fit.json").read_text()
json.loads(report)
with Path("body-input.json").open("x") as out:
    out.write('{"schema":"ftx-scenario-body/1","arm_abduction_deg":50.0,'
              '"accepted_body_fit":' + report + '}\n')
PY
```

The existing accepted-shape validator checks the exact model digest, pinned Anny identity, acceptance
status, starts/checks/spread, parameter bounds and reconstructed parameter consistency. The original
image-frame poses are never reused as drape poses. Receipt consistency is not cryptographic proof
of an experiment, and accepted model parameters remain `MODEL_FIT`, never measured body truth.
Optional supplied tapes are compared at the existing accepted-body measurement pose (35-degree
A-pose) without refitting; contradictory age or sex refuses. Missing predicted tape sections are
explicitly unavailable, not zero or guessed values. Source-fit residuals remain in `source_fit`.

Each request rebuilds the posed skin, collision mesh and placement frames. The report preserves
`shape_parameters`, `shape_sha256`, `measurements_sha256`, the original accepted source and its
canonical parsed-JSON digest, and the requested `pose`. A pose change retains the shape identity
but changes the body/scenario identity and reruns cloth and heat. Additional tapes change evidence
identity without changing an accepted shape. The original `body_input` is retained for replay.

Without `scenario.motion`, these are independent **static poses**, not a motion experiment.
The optional continuation below starts at the selected initial pose and keeps its shape fixed.
Seated/squat motion is selected explicitly on its keyframes. Invalid source/setup results remain
per-simulation refusals while independent manufacturing results survive. No previous body's drape
or temperature field is substituted.

## Numerical and material study policy

`study.json` is the existing manufacturing study format, including explicit variants or screening,
optional cutting/sewing and marker-derived purchasing. Here manufacturing may be omitted because
draping is explicitly requested. Ordinary `study` retains its manufacturing-consumer requirement.
Screening's scalar frontier is not reinterpreted as a garment-level Pareto frontier.

Minimal `scenario.json` (numerical policy, not measured fabric parameters):

```json
{
  "schema": "ftx-drape-scenario/1",
  "options": {"spacing": 12.0, "sew_steps": 12, "drape_steps": 36},
  "fit_spec": {},
  "max_mesh_points": 32768,
  "max_vertex_frames": 64000000
}
```

Supply the pattern's actual fit contract rather than `{}` for its normal points-of-measure reporting.
Omitted individual `options` use the production `DrapeOptions` defaults. Unknown fields refuse.
The per-run mesh budget counts conservative dense-outline, seam and lattice candidates before
meshing; it can exceed the eventual retained vertices. The aggregate vertex-frame budget is charged
in key order, including failed attempted drapes. Total sew/drape steps are capped at 256, lag rounds
at four and PCG iterations at 128. These are allocation/work limits, not a runtime guarantee.

## One material decision across named operating cases

The same native commands and `material_scenario_study` WASM function also accept
`ftx-drape-scenario-matrix/1` in the scenario input. The browser's existing scenario upload accepts
this file directly. See [the complete two-environment example](../examples/scenario-matrix.json).
Its temperatures and films are illustrative prescribed reservoirs, not measured service conditions;
provide your actual fit contract, qualified material observations and numerical settling policy.

A matrix has `schema`, `max_evaluations` and `cases`. Each case has a unique `key`, a complete existing
`scenario`, and an optional `comparison` override using the ordinary comparison policy. Omitted
overrides use `study.comparison`. Distinct cases may choose different objectives or directions, so
minimizing signed heat in one environment need not imply the same design preference in another.
If any case has no effective policy, its physical results and the other case comparisons remain
available, but no combined frontier is invented.

```sh
ftx materials scenario-study pattern.json study.json examples/scenario-matrix.json body-input.json model.ftxbody --json
ftx-materials scenario-study pattern.json study.json examples/scenario-matrix.json body-input.json model.ftxbody
```

The body shape and initial pose are selected once. Binding, scalar screening, cutting, sewing,
inventory and purchasing run once on the shared frozen alternatives. Every case/alternative starts
a fresh drape and independently evaluates its requested heat, vapor and motion consumers. Existing
motion programs may differ across cases; no previous case's final cloth state, material memory or
temperature field becomes another case's initial condition. Joint outfits are admitted separately
under every case's options and must produce the same exact prepared pattern.

The `ftx-material-scenario-matrix-study/1` result contains shared `manufacturing` and ordered `cases`.
Each case retains its descriptor, request identity, complete `simulations` and ordinary `comparison`.
The optional top-level matrix comparison retains case-keyed policies, readings, source protocols,
exclusions and a conditional all-cases `frontier`:

- A material is eligible only when **every case** admits its objectives, constraints and required
  consumers. A failed required case cannot disappear into an average or become a zero result.
- Dominance requires no worse performance in every declared case/objective coordinate and a strict
  improvement in at least one. A tie in one case can coexist with an improvement elsewhere; opposite
  improvements keep both choices. The existing nominal/source-range relation supplies each decision.
- Protocol compatibility is checked between materials **within each case**. Permission to mix source
  protocols in one case does not change another case. Different authored environments are retained
  as separate coordinates rather than asserted to be the same experiment.
- Reported-range constraints require the whole admitted range. Missing bounds, overlapping ranges
  and unsupported propagated uncertainties retain the existing comparator's behavior.

Matrices admit 1–8 cases and at most 64 case × alternative evaluations. The exact product is reserved
before manufacturing or physical callbacks; failed bindings remain in every case without starting
a solver. Case vertex-frame allocations must sum to at most 64,000,000, and active motion-trial
allocations to at most 32,768. Heat/vapor operation budgets and retained motion geometry are shared
across cases, including refused attempts; cases cannot multiply the ordinary session allowances.
Declared order determines execution and reservation order, while alternatives retain stable key order.

The browser shows manufacturing once, then the combined frontier and each case's actual outcomes.
Original input/report downloads retain their exact text; case-prefixed frozen replay downloads avoid
collisions. Changing the source, body, study or matrix cancels and invalidates all dependent output.
This is sensitivity to a finite set of explicitly authored cases, without inferred probabilities,
unseen operating conditions, measured garment validation or a whole-wearer comfort prediction.

## Prescribed motion of the sewn cloth

Add optional `motion` to the scenario request. Both native binaries and the model-backed WASM
entry point use the same implementation; no new command or browser-only solver is involved.
The following tiny motion is the **synthetic articulated-model regression policy**, not a measured
movement, recommended garment test duration or an anatomical acceptance case:

```json
{
  "motion": {
    "schema": "ftx-drape-motion/1",
    "keyframes": [
      {"time_s": 0.004, "arm_abduction_deg": 35.1},
      {"time_s": 0.008, "arm_abduction_deg": 35.2}
    ],
    "max_step_s": 0.001,
    "max_trials": 16,
    "max_pairs": 100000,
    "max_sample_vertices": 10000
  }
}
```

Times are cumulative physical seconds **after the initial drape**, strictly increasing; angles
use the same straight-arm convention as the body input. An unchanged full pose at a later time
is an explicit hold. Endpoint skins are generated once from the exact selected shape and
source-model digest. No tape fit or accepted-shape adjustment occurs between endpoints or materials.
Collision topology and vertex order must remain unchanged.

To change ambient wind during the same continuing garment simulation, supply optional
`motion.air_velocity_schedule_m_s`: one explicit world-space `[x,y,z]` velocity in m/s per
original authored interval. The scenario must enable `options.damping.air_drag`; its density and
coefficients stay fixed. Source-pose sampling and mechanical subdivisions hold the original
interval's vector. The initial drape uses its separate ordinary ambient velocity. The guided
workbench saves these vectors with Add or Replace and retains them in frozen named cases.
See [changing wind during motion](motion-wind.md) for complete JSON, boundary receipts and
rollback semantics. Thermal convection remains independently qualified.

### Resolving fast folds

In guided motion, **Maximum cloth turn per substep** limits how far a cloth
triangle's normal may turn from its starting direction during one accepted
step. Leave it blank to omit the limit. In an original `ftx-drape-motion/1`
file, put `"max_cloth_turn_deg": 30` alongside `max_step_s`, for example.
The angle must be greater than 0° and less than 90°.

The solver checks the entire linear path within a step. If it cannot establish
the bound, it retries a shorter step on the same body path. Retries consume
the existing trial budget and extra samples consume the retention budget.
Compare accepted and attempted steps in the motion results. Each saved case
keeps its own limit. A comparison that depends on motion excludes a result with
a missing, altered or unrequested limit. Independent static comparisons remain
available. A smaller angle alone cannot establish convergence or fit.

Open **Inspect retained motion samples** and choose **Find largest cloth turn**
to jump to the end of the interval with the greatest change in a triangle's
normal. Scrub back one sample to compare the two positions. The viewer tracks
that triangle in orange. This comparison only uses adjacent recorded states.
It cannot bound the motion between them or recover an absent initial state.

### Starting nearby cloth with a moving body

Optional `motion.carry_radius_m` lets ordinary native and browser studies use the same
nearest-body starting guess as the posing room. For example, `"carry_radius_m": 0.02`
starts cloth within 20 mm of a moving body with that body's local displacement. Influence
is full inside half the radius and fades to zero at the radius. The finite radius must be
strictly positive and at most 0.1 m; omission retains the existing stationary-cloth start.
Explicit null, zero, negative, nonfinite and excessive values refuse before simulation.

This changes **where Newton starts**, not the physical equations or the final cloth state.
The existing solver still determines positions, velocities, contact, friction and material
history. The joint body/cloth path is checked, and all post-solve contact and convergence
checks remain required. A useful starting guess can admit larger limb movements within the
existing trial budget; it does not guarantee convergence or establish a physical-fit claim.
Both Implicit Euler and Generalized-alpha use the starting guess. Relaxation and plasticity
histories continue to require Implicit Euler, with each memory advancing once after convergence.
Invalid bending-angle branches are rejected before Newton starts; Generalized-alpha checks
both the endpoint and its elastic evaluation point.

When Generalized-alpha needs an initial acceleration, including after a wind or liquid-transfer
reset, it evaluates the force against the accepted body pose before solving at the endpoint.
Already initialized acceleration is retained. This also corrects cold moving-body steps when
carry is omitted, so those Generalized-alpha trajectories can differ from earlier engine versions.

The same policy applies to every authored interval and generated source-pose segment. Material
work capture and liquid-coupled motion retain their normal accepted-step transactions: a
later mechanical, thermal or mass-transfer refusal cannot publish a partial trajectory.
The initial drape is unchanged. The guided editor exposes the radius in millimetres as one
whole-motion choice, and saved named cases retain it. Successful results record the exact
`carry_radius_m`; motion-dependent comparisons reject missing, altered or injected policy
metadata while preserving independently available initial-drape and manufacturing readings.

An initial `ftx-scenario-body/1` request may also supply a complete optional pair:

```json
"arm_abduction_deg": 35.0,
"arm_pose": {"left_abduction_deg": 30.0, "right_abduction_deg": 70.0}
```

The pair overrides the common angle. Both values must be finite and in 0..=180 degrees;
null, a missing side or an invalid value refuses. Distinct angles select each physical
limb's placement frame, including generated sleeve pairs. Omission and equal pairs keep
the symmetric placement convention. Body geometry, reports and scenario identity retain
the requested pose, while the fitted shape and reference tape readings remain fixed.
The first motion segment interpolates from these actual initial angles. In both workbenches,
the independent initial-arm controls retain this pair in previews, transfers and saved cases.
Accepted photo-fit reports supply shape only; their capture poses are not reused as garment poses.

For independent arm movement, supply the complete optional `arm_pose` pair at an endpoint:

```json
"keyframes": [
  {"time_s": 0.004, "arm_abduction_deg": 35.0,
   "arm_pose": {"left_abduction_deg": 35.1, "right_abduction_deg": 35.0}},
  {"time_s": 0.008, "arm_abduction_deg": 35.2}
]
```

Both side angles are absolute degrees from vertical, finite and in `0..180`, using the source
model's own left/right bone names. The pair overrides the still-required common
`arm_abduction_deg` at that endpoint. Omission or `null` uses that endpoint's common angle for
**both** arms; the second endpoint above therefore returns to a symmetric 35.2° pose. An
asymmetric hold must repeat the pair. Partial pairs, extra fields and invalid angles refuse.
The existing per-side abduction axes, straightening and source skinning remain the authority;
optional source-pose sampling interpolates each side independently. Initial garment placement
remains symmetric, and the selected body shape is unchanged.

The guided workbench's independent-arm checkbox exposes both angles. Add or Replace saves the
pair with its endpoint; unsaved field edits leave saved endpoints and named cases unchanged.
Result tables show each side's recorded angle, including symmetric returns. These controls add
prescribed one-arm movement without qualifying anatomical reach, sleeve clearance or physical fit.

For independent elbow bends after the accepted straight-arm drape, add a complete
`elbow_pose` to each desired endpoint:

```json
"keyframes": [
  {"time_s": 0.2, "arm_abduction_deg": 35.0,
   "elbow_pose": {"left_flexion_deg": 30.0, "right_flexion_deg": 60.0}},
  {"time_s": 0.4, "arm_abduction_deg": 35.0}
]
```

Each finite angle is absolute flexion from straight, within the numerical domain `0..180`
degrees. Positive flexion bends toward that side's original source forearm direction. The
hinge comes from the source upper/lower-arm rest directions; an undefined bend plane refuses
a requested nonzero bend instead of guessing an axis. These bounds do not establish an
anatomically valid pose. Omission or `null` returns to straight elbows at that endpoint, so
a bent hold must repeat the pair. Partial pairs, extra fields and invalid angles refuse.

The initial garment placement stays straight. Only the already sewn garment continues through
the requested bends, sharing the same body shape, material histories, collision checks and
whole-path rollback. Optional source-pose sampling interpolates the fixed-axis elbow rotations
alongside independent arm abduction, legs and root transforms. Use small source-pose intervals:
continuous contact still checks chords between sampled surfaces, not exact curved joint sweeps.
Actual sleeve ride-up, a feasible full-model path and physical garment fit require their own
evidence; the example angles and times are illustrative.

The guided motion form saves both elbow angles with Add or Replace. Named cases and request
downloads retain the exact pair, while unsaved field edits leave saved endpoints unchanged.
The result table displays the recorded left/right flexion and the straight default.

Each keyframe may also supply `"leg_pose":{"posture":"seated","fraction":0.25}` or the
same object with `"posture":"squat"`. The finite fraction must be in `0..1`; zero retains
the standing legs and one applies the existing model's complete posture. Intermediate fractions
scale only its hip, knee and foot rotations. Arms retain the separately specified abduction and
straightening, so bending the legs does not undo the initial sleeve pose. Omission means standing
legs at that endpoint, including when returning from a preceding bend. Fractions and postures are
absolute endpoint choices, not cumulative adjustments. Unknown postures and invalid fractions refuse.

The existing seated posture uses hip −90° and knee +90°; squat uses hip −100°, knee +110° and foot
−10°, about the source rest body's +X axis. The trunk stays upright. Joint rotations alone leave
the model root fixed; no floor contact, chair support or root descent is inferred.
Alternatively, an endpoint may supply independent six-joint leg rotations instead of `leg_pose`:

```json
"keyframes": [
  {"time_s": 0.2, "arm_abduction_deg": 35.0,
   "leg_joint_pose": {"left_hip_deg": -25.0, "left_knee_deg": 40.0, "left_ankle_deg": -5.0,
                      "right_hip_deg": 10.0, "right_knee_deg": 15.0, "right_ankle_deg": 2.0}},
  {"time_s": 0.4, "arm_abduction_deg": 35.0}
]
```

All six finite angles are absolute rotations in degrees (`-180..=180`) about the source rest body's
+X axis (negative hip moves the thigh forward, positive knee folds the lower leg back, negative
ankle raises the toes). `leg_joint_pose` and `leg_pose` are mutually exclusive on the same
keyframe; omitting both returns to standing at that endpoint. Partial objects, positional arrays,
extra fields, non-finite values, out-of-range angles and conflicting `leg_pose`/`leg_joint_pose`
pairs refuse. Optional source-pose sampling interpolates all six leg-joint rotation vectors
alongside independent arm abduction, elbow flexion and root transforms.

Author short explicit increments through the desired bend and return. The shared solver retains
its surface/contact checks, budgets and whole-trajectory rollback. These are the existing linear
blend skinning poses, including their known crotch webbing and volume loss; adding a motion route
does not qualify anatomical pose validity, real rise/seat ease or physical garment fit.

An endpoint may additionally supply `"root_translation_m":[x,y,z]`. These three finite coordinates
are an **absolute world-space displacement in metres**, with z up, from the selected body's fixed
origin. The displacement applies to the complete posed source surface before the collision skin
and its synthetic caps are derived. It combines with the endpoint's arm and leg choices without
refitting the body or moving the cloth directly. The ordinary moving-collider solver produces the
cloth response, contact/friction and all subsequent heat/coverage geometry.

Omission or `null` means zero displacement at that endpoint, even after a translated endpoint;
an explicit `[0,0,0]` also returns to the original origin and remains visible in the saved request
and endpoint report. Offsets are never accumulated or inherited. A later hold must repeat the
same translation as well as the same joint pose. For example,
`{"time_s":0.002,"arm_abduction_deg":35.0,"root_translation_m":[0.00001,-0.00002,0.00003]}`
is the small prescribed translation used in a synthetic continuation check, not a measured human
movement. Source-model posing remains fixed to the same selected shape; the initial drape body
and its display geometry still describe time zero. The motion viewer uses each accepted translated
`body_positions_m` sample. Large or invalid paths retain the existing contact and work refusals.

An optional `"root_rotation_rad":[rx,ry,rz]` adds an absolute whole-body orientation about the
selected model's root origin. It is an **axis times angle rotation vector in radians**, with vector
length at most pi; these components are not three Euler angles. For example, `[0,0,0.1]` rotates
0.1 radians around world +Z. The source surface is rotated before applying `root_translation_m`;
arm/leg poses, selected shape and occupied-body calibration stay unchanged. Omission, `null` or
an explicit zero vector means identity at that endpoint. Repeating a translated or rotated hold
therefore requires repeating both controls. Gravity, prescribed environment values and sourced
incoming-flow velocities remain in their existing world frame.

The guided workbench exposes translation and rotation independently. Add or Replace freezes the
complete endpoint; typing in either set of fields does not alter the saved trajectory or an active
request. Invalid or incomplete vectors refuse before replacing an endpoint. Saved named cases keep
their exact requested transforms, and endpoint tables display the recorded rotation vectors.
Use short turn increments: the solver still checks linear vertex chords, not circular rotation arcs.

The same scenario JSON reaches both native material-study commands and the browser's scenario
input. Reports retain each requested `arm_pose`, `elbow_pose`, `leg_pose`, `leg_joint_pose`,
`root_translation_m` and `root_rotation_rad` beside its endpoint time, arm angle and exact
collision geometry; motion comparisons reject a missing or changed requested arm pair, elbow pair,
posture, leg-joint set, translation or rotation (and reject mixed `leg_pose`/`leg_joint_pose`). Existing symmetric-arm and translation-only inputs
keep their previous behavior and serialized source identities. Calibrated nappy
occupancy follows the same fixed occupied shape through every endpoint without recalibration.

Between endpoints, the existing transactional motion kernel follows **linear body-vertex chords**,
using adaptive implicit cloth substeps, relative body/cloth friction and continuous collision checks.
These chords are not interpolated anatomical joint rotations. Large increments can distort a body
or refuse; author suitably short source-model pose increments. The ordinary geometric surface and
continuous-collision checks still apply; a requested seated or squat path never falls back to standing.
The solver continues the initial cloth's positions, velocities and constitutive history;
it does not place, weld, settle or zero velocities again at each keyframe. Each material alternative
still begins with a separate fresh initial drape. An unfinished physical-thickness ramp refuses motion.

The optional per-simulation `motion` outcome is **all-or-refused**. Even a late failure publishes
no partial trajectory; the complete initial static drape/heat and independent manufacturing remain
unchanged. A successful `ftx-drape-motion-result/1` retains every accepted adaptive sample, physical
time, cloth/body positions, topology, solve diagnostics, endpoint identities, final velocities and
material-history reports. A separate `initial_sample` retains the actual body and cloth at time zero;
`samples` remains the accepted continuation sequence, so `keyframes[].sample_index` is unchanged.
Initial material histories and final cloth/body identities permit direct continuation checks.
Its initial-position identity links back to the retained static result. A late mechanical failure
restores the complete solver, including velocities, contact caches and material memories; admitted
work stays charged even when the path refuses.
Peak absolute panel-edge strain includes the initial state and all accepted samples, using each
original flat panel chart across welded seams. It is not principal strain, a rupture criterion or fit.
Use the accepted sample sequence rather than inventing a long interpolation over omitted substeps.

Each endpoint independently recompiles source-locked steady sheet transport and body coverage from
the **new cloth and body geometry**. These are equilibrium snapshots, not a transient-temperature
history, energy accumulated during motion or a comfort prediction. A thermal refusal does not erase
the completed mechanical trajectory. The scenario's original `drape`, `surface`, `coverage`, positions
and existing static comparison metrics continue to describe the **initial static drape**.
Explicit motion/transient objectives
and the `motion`, `transient_surface` and `transient_coverage` required consumers below qualify a frontier
by the complete requested histories. A study using only static objectives still needs an explicit
motion consumer if movement must succeed. Neither initial geometric settledness nor successful
implicit substeps establish viscoelastic equilibrium or empirical garment accuracy.

Admission permits 1..16 endpoints through 60 seconds, 0..180-degree angles, maximum substeps in
1e-9..1 seconds, 1..512 attempted substeps for the **entire** trajectory, up to one million pairs
per continuous-collision query and up to two million retained sample units. Body/cloth vertex
positions and each optional captured plastic-work or Maxwell-work scalar consume one unit, including the initial
sample. Endpoint body meshes have an additional two-million-
vertex allocation cap. Omitted `max_sample_vertices` defaults to 500,000. The scenario's optional
`max_motion_trials` caps reserved trials across alternatives (default 4,096; range 1..32,768).
Static draping and motion have separate aggregate working-frame counters, each bounded by
`max_vertex_frames`: an earlier trajectory cannot spend a later alternative's static allowance.
Motion admission also reserves at most 2,000,000 retained vertex equivalents across the session,
conservatively accounting for samples, captured work, endpoint heat receipt geometry and final velocities. The
reservation uses conservative mesh counts and the requested trial/sample limits; a smaller actual
output does not retroactively release it. Each requested work channel is reserved once, even when both
thermal domains consume it; exact retained-sample admission uses the sewn triangle count. Admitted
attempts remain charged after a refusal.
The existing transient thermal work limits remain independent. Limits produce an independent
motion refusal instead of truncating a trajectory or erasing available static/manufacturing results.

Library callers with explicit meshes can construct `study::motion::Path` and attach it once with
`Session::set_motion_path` before evaluation. `FittedBody::motion_path` generates source-model
endpoints for the native and model-backed browser adapters. A fixed-body `on_body` call without an
attached source path refuses requested motion rather than pretending its body moved.

### Transient temperatures during the actual motion

Optional `motion.transient_surface` and `motion.transient_coverage` now execute the existing
transient solvers on **every accepted mechanical sample**, instead of restarting at each endpoint
or treating steady power as a temperature history. Both start at an explicitly authored cloth
temperature at motion time zero, after the initial drape, with optional exact-instance overrides
for dry heat. They do not infer that temperature
from the static result or integrate heat during initial sewing/settling. Source heat capacity and
areal mass are required; conductivity-only data remain usable by the independent steady consumers.

For the two-keyframe example above, a synthetic sheet policy is:

```json
{
  "transient_surface": {
    "schema": "ftx-motion-surface-heat/1",
    "initial_temperature_c": 15.0,
    "cells_per_layer": 2,
    "max_step_s": 0.0005,
    "max_cell_steps": 100000,
    "boundaries": [
      {"inside_c": 40.0, "outside_c": 5.0,
       "inside_resistance_m2_k_w": 0.1, "outside_resistance_m2_k_w": 0.2},
      {"inside_c": 5.0, "outside_c": 40.0,
       "inside_resistance_m2_k_w": 0.1, "outside_resistance_m2_k_w": 0.2}
    ]
  }
}
```

Put these fields **inside** `motion`, alongside its keyframes. The values illustrate the synthetic
regression, not sourced environmental films, an initial wearer temperature or a recommended test.
Each boundary applies throughout its keyframe interval, spatially uniformly, with no interpolation.
The temperature solver uses backward Euler at the accepted sample's right-endpoint geometry;
`max_step_s` subdivides the thermal step but does not invent finer cloth/body motion. Storage follows
undeformed reference mass even when exchange area changes. Independent-sheet heat counts every
retained sheet separately; it is not body heat loss through a layered garment.

`transient_coverage` instead uses schema `ftx-motion-coverage-heat/1` and adds the exact
`body_triangle_ids`, `instance_layers` and projection `settings` described above. Set thermal
resolution in `settings.cells_per_layer`; do not add the sheet policy's top-level `cells_per_layer`.
Supply `initial_temperature_c`, `boundaries`, `max_step_s`, `max_cell_steps`, and
`max_geometry_operations` (at most 20000000). The layer map must name every retained instance
exactly. All body IDs refer to this selected shape's collision mesh, not another pose or an assumed
anatomical part. There is no automatic reuse of the steady coverage policy.

Coverage also requires `exposed_boundaries`, an array with exactly one choice per keyframe interval.
`null` explicitly makes cloth outside the selected body coverage adiabatic; a film object uses the
same fields as above and applies to those exposed faces in original source-material orientation.
If that interval has no exposed cloth, the field has no exchange area. No ambient temperature is
inferred. At each new accepted pose, actual clipped overlap is rebuilt, and the existing first-order
enthalpy remapper transfers covered/exposed cloth storage without elapsed time. Material entering
or leaving body coverage therefore keeps its heat rather than resetting to the initial temperature.
Bare body fractions remain single-counted parallel paths with no textile heat storage.

Both dry policies accept an optional nonempty `initial_instance_temperatures_c` map. For example,
an explicitly warm lining and cold shell can use:

```json
{
  "initial_temperature_c": 20.0,
  "initial_instance_temperatures_c": {
    "lining.front": 30.0,
    "shell.front": 5.0
  }
}
```

These are illustrative authored states, not measured temperatures. Keys must be exact retained
physical-instance names from this drape; source-piece aliases and excluded or unknown instances
refuse. Every unlisted instance uses the explicit scalar fallback. Each actual starting value must
qualify against its source material, and covered stacks retain their common characterized domain.
Pieces sharing one material column keep separate temperatures. Each value is uniform through its
own sheet thickness; arbitrary initial depth profiles are not inferred.

Both dry policies also accept explicit
`initial_instance_temperature_profiles_c`, a complete map of retained physical-instance names to
temperature arrays in the original source material's inside-to-outside order. Each array must contain
exactly `cells_per_layer` values for `transient_surface`, or `settings.cells_per_layer` values for
`transient_coverage`; missing/extra names or cells refuse. This mode is exclusive with
`initial_instance_temperatures_c`. The legacy scalar remains required, finite and at or above absolute
zero but is unused, so it contributes neither heat nor reported extrema. For example, with two cells per
independent sheet:

```json
{
  "initial_temperature_c": 20.0,
  "cells_per_layer": 2,
  "initial_instance_temperature_profiles_c": {
    "lining.front": [30.0, 20.0],
    "shell.front": [15.0, 5.0]
  }
}
```

For coverage, use the same profile map and put its cell count in `settings.cells_per_layer` instead
of the example's top-level field. Every cell retains its source material and reference mass. The
existing thermal solver advances the full profile. For independent sheets,
`ftx-motion-surface-initial-condition/2` records exact owners, keyed profiles,
`cell_order: "inside_to_outside"`, model identity and actual extrema. Independent-sheet comparisons
integrate each initial-to-final cell enthalpy rather than
substituting a scalar or profile average. Qualified sheet textile-water policies use the same state;
free liquid initially shares the inside cell's temperature, including when coupled mass/momentum
drives later motion. Authored profiles do not establish measured conditioning.

For `transient_coverage`, each covered layer and its exposed remainder start from the same retained
instance's source profile. Covered cell order reverses when the body faces the opposite side of the
source material; exposed portions retain the original source order. Subsequent movement uses the
existing reference-mass enthalpy remap, so entering or leaving coverage does not reinitialize temperatures.
The result's profile `initial_condition` uses `ftx-motion-coverage-initial-condition/2` and records
exact owners, keyed profiles, `cell_order: "inside_to_outside"`, source model and initial frame
identities, and actual extrema. Comparison binds final geometry to retained motion and physical layers
to source owners, integrates covered and exposed initial-to-final source enthalpy, and subtracts the
separately reported `signed_remap_residual_j` to reconcile `physical_stored_change_j`.

Material/design comparisons include only actually applied initial temperatures in sample extrema;
an unused fallback cannot create a false maximum or minimum. Final-temperature metrics continue to
describe the final sample alone. Omitting the profile field preserves existing scalar initialization
and receipts. Original motion-file input preserves these fields in the browser and named-case replay.

The same initialization supports separately requested plastic, Maxwell and irreversible bending
heating in both sheet and coverage histories. Every active conversion observation qualifies the
actual starting temperature of every retained source cell, including covered and exposed
portions; a fully overridden fallback is not substituted into that check. Accepted mechanical
work is deposited through the existing source fractions and reference-mass enthalpy authority.
Initial preparation work remains excluded. Material/design comparisons reconcile the initial
owners and conversion domains before using the complete heat history. A refused sheet conversion
does not erase an independently supported coverage history or mechanical motion, and vice versa.
Qualified wet-sheet combinations retain the same scalar or explicit-profile ownership and independent
liquid sensible/latent accounting; see `textile-surface-water.md`.

`motion.transient_coverage.thermal_bridges` adds source-qualified instantaneous seam/closure excess
to the actual incoming and outgoing history energies. It requires the exact steady reference
observation **and** an independent zero-storage qualification covering elapsed time, each accepted
mechanical interval and all live material temperatures. Current mesh-edge lengths and projected
ownership are rebuilt at each accepted sample. Baseline textile temperatures, stored heat and remap
remain unchanged; this is a parallel memoryless exchange law, not seam heat capacity. The ordinary
`transient_coverage_inside_energy_j` comparison objective consumes its total, and independent source
or late geometry/time failures refuse the complete thermal history. See
[moving thermal bridges](moving-thermal-bridges.md) for the source schema, boundary ledger and limits.

Each requested history is independently `available` or `refused` beneath `motion.result`. A missing
property, invalid thermal domain or even late work-budget failure retains the complete mechanical
trajectory, the other thermal consumer, manufacturing and the initial static results. No partial
heat history is published. If mechanics fails, neither its partial motion nor partial heat is a result.
Malformed JSON/unknown fields still refuse parsing; independent consumer refusal applies to validly
decoded policies and numerical inputs. Material substitutions always start separate temperature states.

Reports retain sample/interval indices, physical time, temperature extrema, signed boundary energy
and physical stored change in joules, plus the final temperature fields and source identities. A
coverage history additionally retains remap accounting, bare exchange, explicit body fields and a
source-complete final `ftx-thermal-motion-state/1` checkpoint, restorable by the existing Frame API.
The checkpoint has the final state; physical time belongs to its parent history. Remap residual is
reported **separately**, never disguised as environmental heat. Net storage heat is accumulated
before cancellation of bare-body paths; incoming/outgoing totals include those paths. Initial and
final frame identities tie the thermal geometry to the retained motion. Independent-sheet and
coverage totals are alternative model domains and must not be added together.

Each thermal policy permits 1..64 cells per layer, maximum substeps in 1e-9..1 seconds and up to
10000000 cell-step units (coverage additionally counts body-face steps; opted-in dissipation heating
charges 129 units per cloth cell/substep in either domain). Whole-session reservations
across both thermal consumers and all attempted material alternatives are capped at 20000000
cell steps and 40000000 coverage geometry operations. Reservations persist after a later refusal;
use realistic declared limits rather than maximum values for every candidate. Projection/remap work
is checked after each existing bounded kernel; opted-in bridge ownership and qualification work
charges this same history/session geometry reservation. Limit exhaustion refuses rather than truncating.

These are **one-way** motion-to-heat calculations with prescribed films or explicit exterior
exchange. Mechanical heating requires the separate qualified material option below. They do not
include temperature feedback to mechanics, moisture, thermoregulation or empirical comfort prediction.
First-order remapping can mix unresolved gradients. Time/space refinement and held-out measurements
remain necessary; a small energy residual alone proves neither physical accuracy nor a warmth rating.
The comparator's existing metric names still describe the initial static result. The separate
motion metrics below compare signed cumulative energy and final cloth-cell temperatures.

### Prescribed compression during moving sheet heat

`motion.transient_surface.prescribed_compression` connects an acquired pressure/thickness/transport
branch to moving independent-sheet heat. The same optional object at
`motion.transient_coverage.prescribed_compression` conditions the actual moving body/layer history,
including covered cloth and exposed remainders. Either consumer can opt in independently.
This lets a scenario compare a declared loaded insulation state while carrying its reference-material
thermal state through later pressure changes. Pressure is a supplied operating boundary; no contact
force is divided by an assumed area.

The optional object uses `ftx-motion-surface-compression/1` for a monotone acquired pressure branch,
`/2` for an explicit source-qualified sequence of loading, unloading and reloading branches, or `/3`
for explicit pressure or clearance controls on those same acquired branches:

| Field | Required meaning |
| --- | --- |
| `thermal_evidence` | Explicit application evidence for constant dry thermal properties over the chosen temperature/time range, prescribed films/pressure, and omission of work-to-heat conversion. |
| `bindings` | A nonempty map of at most 256 exact retained physical instance IDs. Unlisted instances use their ordinary dry thermal material. |
| `bindings[id].material_sha256` | The exact original selected material hash, before pressure conditioning. |
| `bindings[id].preparation` | A complete existing `ftx-material-compression/1` acquisition, including the original material, source-qualified samples and invariants, specimen/conditioning/branch, date and explicit estimate consent. Its `pressure_pa` is the known initial preload. |
| `bindings[id].direction` | `loading` or `unloading` on the initial supplied monotone branch. |
| `bindings[id].pressure_pa` | Versions `/1` and `/2`: exactly one finite, nonnegative prescribed pressure for each mechanical keyframe interval, within the qualified branch and declared direction. Omit entirely for `/3`. |
| `bindings[id].controls` | Version `/3` only: exactly one `{ "kind": "pressure", "pressure_pa": 250 }` or `{ "kind": "gap", "gap_m": 0.015 }` for each keyframe interval. A gap must be finite and positive, in metres. |
| `bindings[id].branch_changes` | Versions `/2` and `/3`: an optional array with exactly one entry per keyframe interval. A `null` entry continues the active branch; an object supplies the original `entry` acquisition and `transitions` evidence for a reversal before that interval's control is applied. The whole field cannot be `null`. |

Version `/2` requires at least one actual branch change across its bindings; other bound instances
may continue their original monotone schedules. Version `/3` permits a monotone history without any
joins, or the same explicitly qualified reversals. It never accepts a second `pressure_pa` schedule,
even an empty array or `null`; earlier versions reject `controls`, including `null`. Each change uses the same `BranchChange` contract
as [cyclic compressed thermal histories](cyclic-compression-heat.md). Its `entry` is a
`ftx-compression-stack/1` input with one layer whose ID is the exact retained instance ID,
`reference_area_m2: 1`, the opposite direction, and the actual current clearance and preload.
The unit area keeps acquisition work in J/m²; the garment's accepted area supplies the later
work multiplier. The one matching `transitions[id]` receipt must identify the original source,
evidence, method, specimen, conditioning, old branch, new branch and actual reversal pressure.

The shared material authority verifies that both branches meet at the current pressure and
thickness with zero entry travel and work, unchanged original material and reference mass, and
unchanged evidence consent. Every replacement independently qualifies pressure-invariant areal
mass and specific heat. A branch name or a numerical intersection alone is insufficient. The
same active branch continues through later `null` entries until another qualified join; no
automatic return to the initial loading branch occurs. A change at the first interval is allowed
only if its independently qualified join matches the original preload within numerical
representation tolerance. Version `/1` rejects the new field, including an explicit `null`.

The acquisition's complete normalized base record must match the actual selected material; naming
a similar fabric or copying its hash is insufficient. Both `areal_density` and `specific_heat` must
have independently sourced pressure-invariance declarations. Sampled storage, temperature-dependent
thermal profiles and a silently changed reference mass are refused. See
[pressure-conditioned materials](pressure-conditioned-materials.md) for acquisition/source rules and
[compressed thermal histories](compressed-thermal-history.md) for the shared pressure and heat
authorities. An original mechanical record may obtain thermal transport from its pressure samples;
it need not pretend to have an uncompressed thermal observation.

At the first accepted mechanical sample of each keyframe interval, the existing single-layer
pressure or inverse-clearance solver conditions each bound sheet from its preceding pressure and
the original acquisition. A clearance control solves pressure from the actual acquired thickness
branch; it does not substitute the garment/body separation or a contact-force estimate. Unattainable
clearances, nonunique inverse pressure and undeclared direction reversals refuse. Switching control
kind does not change the active source branch. The next heat solve uses its exact frozen selection. Repeated samples in that interval
keep the same pressure state. Independent-sheet temperature cells transfer unchanged only after
the thermal boundary verifies identical cell capacity and identical reference areal mass.
For layered coverage, the existing projection recomputes body coverage, layer thickness and gaps
from the conditioned surface at the current cloth/body geometry. A narrowly qualified transport
change then remaps covered and exposed enthalpy in reference-material coordinates; ordinary remapping
still rejects a changed source model. Changing resistance or thickness supplies no environmental
heat and cannot reset newly covered cloth to a body or ambient temperature.

Resistance exchanges heat over the accepted **current area**; storage remains attached to
**reference mass**. Different physical instances can share an original fabric and follow different
pressure schedules without sharing a temperature or conditioned-material state. Layered remapping
retains its existing first-order mixing and geometric refusal boundaries.

Normal branch work is the acquired per-area integral over the actual current instance area, held
fixed during the instantaneous pressure traverse. It has a separate signed ledger and contributes
zero heat. This closure does not model lateral expansion during a squeeze, change garment geometry,
infer mechanical/contact coefficients or establish a recovery-time law. A pressure/source/geometry
or later thermal-budget failure rolls back pressure, source identity, temperatures and work together;
the complete independent heat consumer refuses without publishing a partial pressure history.

The result's ordinary `model` is the final conditioned thermal surface. Its
`prescribed_compression` receipt includes the exact original `source_model`, complete conditioned
`initial_model`, initial/final instance states, one `updates` entry per interval, interval model and
material hashes, actual work areas and separate cumulative normal work. `normal_work_to_heat_j` is
zero. Trace rows retain their active conditioned identities, so initial temperature/profile admission
and final heat objectives can replay the same original sources and pressure path. Layered results
also retain the final source in `checkpoint.frame.source`, with projection, coverage, frame and state
identities bound to that conditioned surface. Existing sheet or coverage heat metrics consume the
resulting heat; normal work is not added to a thermal objective.
Versions `/2` and `/3` additionally retain each authored branch change and its independently
reconstructed zero-work entry receipt at the actual transition interval. Version `/3` uses
`ftx-motion-surface-compression-result/3`; every update retains its exact requested `control`,
canonical solved pressure/thickness and `closure_residual_m` (zero for prescribed pressure). Material and design
comparisons replay those joins through the same material authority before admitting heat
objectives; missing or altered branch/source/state receipts withhold the affected thermal
result while independent manufacturing remains available.

Version `/4` supplies **different prescribed histories within one intact physical piece**. It replaces
`bindings` with a `regions` map of 1–256 unique names; omit `bindings` completely, including an empty
object or `null`. Each region has these fields:

| Field | Meaning |
| --- | --- |
| `instance` | The exact retained physical garment instance. Several regions may name the same instance. |
| `selector.kind` | Exactly `whole_triangle_centroid`. |
| `selector.polygon_mm` | A convex polygon of 3–32 distinct vertices, in either winding, without repeating the closing vertex. |
| `binding` | The complete existing `/3` binding: exact original material hash/acquisition, initial direction, explicit per-interval pressure or clearance controls, and any qualified branch changes. |

For example, this selector describes one rectangular material region:

```json
{
  "kind": "whole_triangle_centroid",
  "polygon_mm": [[20, 100], [60, 100], [60, 240], [20, 240]]
}
```

The coordinates are the physical instance's flat millimetres after mirroring and `sim_scale`, before
grain rotation, wrapping and welding. The example coordinates are illustrative geometry, not a
measured contact footprint. Coordinates must lie within ±1,000,000 mm; nonzero magnitudes below
1e-100 are outside the supported exact-predicate domain. Selection uses the original retained
mathematical triangle centroids once, using exact orientation with boundary centroids included.
Displayed centroid coordinates are rounded; they do not decide membership. The selected material triangles then
follow the cloth through motion. Regions do not slide over the current world-space cloth.

This is a **whole-triangle approximation**: triangles are not clipped at polygon edges. Review the
reported selected triangles and reference areas; refining the mesh can change the approximation.
Empty regions and regions selecting the same retained triangle refuse. A shared budget limits the
total candidate-triangle × polygon-edge tests to 16,777,216.

Each region gets its own conditioned thermal column and acquired history. A region's name does not
replace the physical instance ID in a branch-change stack layer or `transitions` map. Unselected
triangles retain their owner's exact original material and thermal state in an explicit remainder.
That original material must independently supply its thermal properties: the remainder cannot
borrow a pressure acquisition or be silently conditioned at zero/preload. An entirely selected
owner has no remainder. Region boundaries do not create new mechanical pieces or body-coverage
layers, and the existing owner-based initial temperatures and depth profiles keep their meaning.

The `/4` result retains `initial_regions`, `final_regions`, `updates[].regions` and `remainders`.
Its `ftx-motion-compression-source/2` snapshot includes original flat triangles and the
`column_regions` map so comparison admission reconstructs the exact partition and independently
replays material identities, controls, work and storage. Reference area owns mass; actual current
selected area multiplies the acquired normal work. Both independent-sheet and moving layered heat
use the existing solvers and whole-history rollback. The guided browser accepts the same original
regional source file for either heat consumer, preserves it through saved named cases, and displays
region histories and unchanged remainders separately. No contact area, force-derived pressure,
geometric compression feedback or physical insulation qualification is inferred.

All four versions use the existing uniform dry films. Independent-sheet and layered compression also
admit separately qualified convection and opaque-gray radiation through `exterior_exchange`.
Each environment must qualify its coefficient, source, estimate consent and surface-temperature domain
for the stated geometry, motion and compressed state. The outside film must be zero and `outside_c`
must equal that interval's `air_c`. Current accepted area sets exchange; pressure-conditioned transport
and retained reference mass set the heat response. Explicit zero convection is allowed.

Radiation uses an explicit `emissivity_property` and `exposed_face`. The original optical observation
must retain its specimen, conditioning, face, spectral basis and temperature domain through an
independently qualified pressure-invariant declaration or acquired pressure samples. Merely retaining
the uncompressed coefficient is insufficient. The same source authority checks every retained column,
including currently hidden cloth, and repeats qualification after branch changes. Automatic material
face selection remains refused because scalar pressure conditioning discards orientation mappings.
The environment still needs explicit opaque-gray enclosure consent; no optical defaults are inferred.

Source/domain or late heat failure rolls back the complete pressure and heat interval. Comparisons
reconstruct the conditioned optical observations and reconcile separate signed convection/radiation
power and energy with outside-boundary heat before admitting a thermal objective.

Layered compression admits independent covered `exterior_exchange` and uncovered
`exposed_exterior_exchange` schedules, with one entry per authored interval. A null entry keeps that
interval's film or adiabatic choice. Covered convection requires an explicit matching
`bare_boundaries` entry even when the selected body region is fully covered; other intervals leave it
null. Bare films share the covered path's prescribed body temperature and need a positive finite total
resistance; their outside temperature and film resistances remain independently authored.
Exposed convection requires the interval's explicit exposed films. Every declared environment
passes source and domain admission before movement, including future intervals and zero active areas.
Changing coverage carries the same retained cloth enthalpy between these paths.

Compressed coverage with any active exterior exchange retains five signed `outside_energy_paths`
in joules: `covered_convection_j`, `exposed_convection_j`, `covered_film_j`, `exposed_film_j`
and `bare_j`. If any interval requests radiation, both `covered_radiative_j` and
`exposed_radiative_j` are also present. Each trace sample retains cumulative totals and accepted
`outside_power_paths`; the final field retains corresponding `_w` powers. The paths reconcile with
total outside-boundary exchange, while bare-body films remain distinct from textile exchange. A later
film-only interval retains earlier convection and radiation energy. Comparisons check each path,
schedule and final field before admitting the ordinary heat objective. Existing film/convection-only
histories retain their original report shape.

Seam/closure bridges and dissipation heating require compatible pressure qualifications and
remain refused within compressed coverage. Independent-sheet compression still refuses its
textile-water and liquid-coupling options and dissipation heating. A separately requested wet-sheet
or mechanical history keeps its own domain; compressed coverage still models dry thermal storage
and supplies no wet/compressed law. Omission preserves the original
dry history and receipt shape. Numerical conservation and synthetic pressure/RC answers establish
software behavior; time-dependent recovery and measured garment thermal performance remain separate
qualification work.

In the Material Workbench's authored-motion controls, enable **Compression-conditioned insulation**,
choose **Independent-sheet heat**, **Moving body/layer heat**, or **Both heat histories**, and load
the original compression acquisition/schedule, including explicit pressure or clearance controls.
Enable the corresponding heat histories and save their
interval boundaries as usual. The existing sheet-only default remains unchanged. The selected
consumer and exact source bytes freeze with each named case and replay download; changing either
withdraws obsolete active results. Each history reports its own work and heat ledger, so requesting
both does not add their energies together.
Version `/3` preserves pressure and clearance controls, acquisition text and qualified branch changes
exactly through single studies, saved named cases and replay downloads. Convection-only environments
use the existing independent sheet, covered-cloth and exposed-cloth exterior controls. The result table shows each
declared control beside its solved pressure, actual thickness, clearance residual and signed work;
acquired branch joins retain their own chronological source table. Layered convection results also show
each outside path's signed energy and final power separately from compression work. Editing or replacing a compression
source cancels obsolete work and withdraws its results.

### Qualified irreversible material heating

Add `"plastic_dissipation_heat": "uniform_reference_thickness"` inside the existing
`motion.transient_surface` or `motion.transient_coverage` object to convert accepted plastic membrane
work into material heat. Each history independently opts in; requesting both does not sum their
energies or capture the mechanical work twice.
Each active plastic material must supply the source-qualified `membrane_plastic_heat_fraction`
observation documented in [permanent membrane stretch](material-membrane-plasticity.md#convert-accepted-irreversible-work-to-sheet-heat).
It needs admitted evidence, matching specimen/conditioning, the irreversible membrane work basis
and a temperature domain. Missing conversion evidence refuses this thermal consumer; it supplies
no default fraction and does not disable otherwise valid mechanics. Explicit zero is allowed.

Either domain can also request `"relaxation_dissipation_heat": "uniform_reference_thickness"`
to convert physical Maxwell dashpot work. Each active relaxing material needs its own
`membrane_relaxation_heat_fraction` observation in unit `1`, within [0,1], with the law's matching
`specimen_id`/`conditioning`, `work_basis: "membrane_maxwell_viscous_dissipation"`, and finite
`temperature_min_c`/`temperature_max_c` conditions. The ordinary material authority also checks
the actual equilibrium tensor and every relaxation branch against that specimen. Explicit zero
is supported; absent or mismatched evidence refuses only the requested thermal history.

Either domain can independently request
`"bending_plastic_dissipation_heat": "uniform_reference_thickness"` for accepted irreversible
source-panel curvature work. Each active permanent-curvature material needs its own
`bending_plastic_heat_fraction` observation, with the matching specimen/conditioning, work basis
`irreversible_bending_plastic_dissipation`, fraction and bounds in [0,1], and explicit temperature
domain. The source triangle's reference area supplies the work; overlapping six-node stencils do
not multiply it or deposit it in neighboring material. See [qualified bending heat](bending-heat.md).

The consumer subtracts the accepted cumulative work at motion time zero, after initial drape.
Only subsequent accepted increments become heat; rejected trials, initial forming work,
elastic/hardening storage and backward-Euler numerical spring loss are excluded. Maxwell work uses
the accepted dashpot endpoint quadrature. Work stays with its exact retained material triangle and
is distributed uniformly through reference thickness and over each accepted mechanical interval.
The thermal solver still uses each sample's right-endpoint geometry. Independent sheets use
`stored_change_j`; covered/exposed material uses `physical_stored_change_j`. The balance in either
domain subtracts its separately supplied source energies (an unrequested source contributes zero):

```text
balance_error_j = stored_change_j - net_boundary_energy_j
                  - plastic_dissipation_heat.supplied_heat_j
                  - relaxation_dissipation_heat.supplied_heat_j
                  - bending_plastic_dissipation_heat.supplied_heat_j
```

Both trace entries and the final thermal result expose `plastic_dissipation_heat` with motion-only
dissipation, supplied heat, unconverted work and excluded initial dissipation. The final receipt
also preserves conversion observations and material/law identities. Mechanical `initial_sample`
and `samples` retain `membrane_plastic_dissipation_j` arrays in triangle order; their cumulative
values include the excluded initial work. `retained_dissipation_scalars` reports the extra output.
Each scalar counts as one vertex-equivalent under `max_sample_vertices` and session admission,
once even when both histories consume it.

The Maxwell receipt uses `relaxation_dissipation_heat.viscous_dissipation_j`,
`initial_viscous_dissipation_j`, `supplied_heat_j`, and `unconverted_dissipation_j`; accepted mechanical
arrays are named `membrane_relaxation_dissipation_j`. Plastic and Maxwell work retain independent
source observations and ledgers. When both channels are requested, their heat is summed once before
material-depth deposition and the physical storage balance. This permits different material triangles
to use their respective laws; it does not enable an uncharacterized joint same-triangle viscoplastic law.

Bending receipts use `bending_plastic_dissipation_heat.plastic_dissipation_j` and
`initial_plastic_dissipation_j` with their separate supplied/unconverted heat. Captured arrays are
`bending_plastic_dissipation_j`, including exact zeros for inactive triangles. All selected channels
sum once into each consumer's balance; the two thermal consumers share each captured channel without
combining their separate temperature histories or energy totals.

With heating enabled, all cloth cells cost 129 work units per thermal substep, even for zero
conversion or an elastic triangle. Coverage additionally charges one unit per selected body face.
Size `max_cell_steps` accordingly. Source deposition integrates
sensible enthalpy, including temperature-dependent heat capacity. Its equivalent adiabatic preload
must remain inside the characterized thermal domain; large sources can require smaller thermal
substeps. Initial and accepted cell temperatures also stay within each conversion observation's
temperature range. No domain is silently extended.

For `transient_coverage`, each retained triangle's joules are partitioned by reference material
area into the current covered series layers and exposed cloth. Each layer keeps its own mass,
heat capacity and material identity. Even adiabatic exposed cloth receives its share; bare body
receives none. Remapping transfers the resulting enthalpy when cloth becomes covered or exposed
again without another source deposition. `signed_remap_residual_j` stays separate from physical
storage and source energy. The last field retains covered/exposed source allocation and its
rounding residual. The shared comparator reconciles each accepted source increment, its material
receipt and the domain's energy balance before admitting thermal objectives; a failed coverage
history does not erase an independent sheet result or successful mechanics.

Both domains support the existing qualified exterior exchange. There is no temperature feedback,
inferred layer topology, or bending/friction heating. `ftx-drape`'s `relaxation_heating` tests exercise
the real sewn-garment consumer, independent reference-mass enthalpy across covered/exposed cloth,
mixed-source accounting, coverage-only capture, replay, and source/temperature/budget refusals that
preserve mechanics and independent thermal results. These are synthetic software checks; measured
conversion laws and independent temperature measurements remain necessary for a physical garment claim.

## Independent thermal consumers

Optional `surface` accepts the existing `ftx-steady-surface-conditions/1`: prescribed films or the
existing qualified exterior-exchange policy. It evaluates independent material-following sheet
columns. It does not require heat capacity merely to compute steady conduction.

Optional `coverage` has `body_triangle_ids`, `instance_layers`, `settings` and `conditions`.
Triangle IDs are unique indices into this session's **trimmed collision body**, not triangles from
an unrelated OBJ or an older pose. The adapter assembles the existing steady-coverage request from
that exact geometry and the new drape report. Explicit layer identities and existing projection,
interface, gas-gap and environmental validity rules remain authoritative. Uniform boundary
conditions broadcast; spatial boundary conditions use the selected triangle order. Invalid or stale
coverage conditions refuse independently of surface heat, draping and manufacturing.

`tests/fixtures/materials/synthetic-scenario.json` and `synthetic-scenario-pattern.json` are
executable **synthetic cylinder/band test inputs**, not an Anny wearer example or a characterized
textile. In particular body triangle 0 in that fixture is chosen for the synthetic cylinder and
must not be reused as an assumed chest patch on Anny. The small step count tests propagation; it
does not establish a settled garment or a usable real-person fit.

## Declared computed scenario objectives

The study request's optional `comparison` also applies to actual scenario outputs. It uses the same
nominal Pareto engine as manufacturing, not a browser score or a surrogate drape. For example:

```json
{
  "basis": "nominal",
  "objectives": [
    {"metric": "body_coverage_power_w", "direction": "minimize"},
    {"metric": "stock_mass_kg", "direction": "minimize"}
  ],
  "constraints": [{"metric": "max_absolute_edge_strain_pct", "maximum": 8}],
  "required_consumers": ["sewing"],
  "allow_mixed_protocols": false
}
```

This example requires actual cutting and sewing requests plus coverage geometry/conditions. The
8% constraint is an illustrative authored requirement, **not** a measured material limit or safe-fit
threshold. Other scenario metrics are `independent_surface_power_w` and `simulated_cloth_mass_kg`.
Heat retains its sign; minimizing negative power does not mean minimizing its magnitude or improving
warmth. Independent sheet power and declared body-domain power are different quantities. Simulated
cloth mass excludes omitted pieces, trims and hardware; it is not a complete garment mass estimate.
Maximum absolute edge strain uses the extrema and precision in the production report, not principal
strain or a physical fit score. Manufacturing-only objectives remain usable after simulation refusal.
For a complete declared cut inventory, request `assembly_mass` in the study and compare
`assembly_mass_kg` instead. It counts all physical cut pieces (including unsimulated lining) and
explicit sourced retained extras, independently of the body. Unknown components or an incomplete
inventory block that mass objective, not valid drape/heat or other manufacturing results. It is one
pre-finishing assembly, not purchased waste or a weighed finished garment. Explicit `reported_bounds`
comparison can use its complete conditional mass range for whole-range constraints and separated-range
dominance. The same mode supports all eight vapor potential objectives from source-reported Ret
endpoints, including common stacks, independent sheets, covered body regions and motion integrals.
It checks canonical source/network ranges and their area/time aggregates; motion follows the declared
right-endpoint or composite-trapezoid rule. Missing endpoints preserve nominal results but exclude
robust ranking. Additional required consumers keep their ordinary gates. See
`docs/material-screening-and-studies.md`.

The same comparison basis supports `independent_surface_power_w` and `body_coverage_power_w`
from complete constant material-resistance endpoints. Positive prescribed convection without
radiation uses the fixed exterior resistance `(model area / outer cloth area) / h`, including
layered coverage with different allocated cloth areas. Both endpoint surface temperatures must
remain in the coefficient's qualified domain. Coverage adds separately declared bare-film power
as a fixed contribution and reconciles every covered region and body total; uncovered area does
not require textile exchange. Missing source endpoints, unsupported temperature-dependent laws,
radiation, zero convection, thermal bridges or consumed thickness-dependent stagnant gaps exclude
the affected bounded decision while preserving an available nominal reading.

Every scenario objective requires this bound pattern's identity, the retained body/scenario identities,
`drape.settled == true`, empty drape gating and `simulation_gating_clear == true`. Successful thermal
output on an unfinished frame is still excluded. Thermal consumers enforce their existing source,
temperature and geometry domains. Comparisons cannot substitute an older drape, mix environments,
or treat missing heat/mass as zero. Required consumers and failed constraints exclude a candidate
without erasing independent results. The top-level `comparison` is qualified by the entire scenario
request identity; there is no misleading manufacturing-only frontier nested beneath it.

Relevant reported methods, full conditions and evidence must match by source piece unless explicitly
relaxed. Different nonlinear/relaxation/temperature records and constitutive-model selectors use
conservative exact-record comparison. Protocol override never bypasses freshness, settledness or
missing-value checks. Nominal comparison requires explicit consent. Range admission is specific
to each declared consumer. Reported assembly-mass bounds hold authored geometry and
inventory fixed; vapor bounds hold geometry, boundaries and integration policy fixed. Steady heat
bounds hold geometry, interfaces, films, reservoirs and the prescribed convection coefficient fixed.
These are conditional reported-input ranges, not confidence intervals, general scenario uncertainty
or empirical validation. Geometric settledness is not viscoelastic equilibrium, measured fit, thermal
comfort or proof that the requested run duration was physically sufficient. Positive admission tests
use synthetic callback outcomes and an actual production sewing-only band after 120 sewing steps;
the latter explicitly reports that gravity was not simulated. The short cylinder integration also
demonstrates that clear-gating but drifting cloth is excluded. Neither establishes a gravity-settled
anatomical garment or measured fit.

### Finite body water through complete motion

The guided workbench exposes all five quantities below with explicit directions, inclusive
minimum/maximum guards and an independently required complete history. Choose the original motion
file with its body-bound `vapor_coverage_history.wet_film` and request covered-body vapor in the same
single or named case. Source presence is taken from that exact retained file; form endpoints, a
different case's film or textile-owned water cannot satisfy it. The same policies reach existing
linked grid and adaptive discovery. See the [guided controls](browser-material-workbench.md#compare-finite-body-water-outcomes).

When `scenario.motion.vapor_coverage_history.wet_film` declares an exact body-bound initial liquid
inventory and constant supply, the `motion_wet_film` consumer makes its conservative water results
available to nominal or conditional reported-bound objectives and constraints. It reuses the actual
moving layered coverage, source Ret, body identities, pressure boundaries and requested quadrature. The nominal readings use
`motion.result.vapor_coverage_history.result.wet_film.totals` and can also participate in individual
cases of a scenario matrix.

| Metric | Unit | Meaning |
|---|---|---|
| `motion_wet_film_evaporated_mass_kg` | kg | Modeled covered-domain transfer, limited by each body triangle's initial and supplied liquid. |
| `motion_wet_film_remaining_liquid_mass_kg` | kg | Liquid still stored on the declared body domain at the end of the complete motion. |
| `motion_wet_film_unmet_demand_mass_kg` | kg | Integrated canonical vapor demand that the finite liquid could not supply. |
| `motion_wet_film_supplied_mass_kg` | kg | Integrated prescribed supply, retained separately from the initial inventory. |
| `motion_wet_film_body_reservoir_latent_energy_j` | J | Modeled evaporation times the declared latent heat for its body triangle. The prescribed body reservoir supplies this energy. |

For example, a deliberately authored decision can maximize modeled evaporation while requiring
some liquid to remain:

```json
{
  "basis": "nominal",
  "required_consumers": ["motion_wet_film"],
  "objectives": [
    {"metric": "motion_wet_film_evaporated_mass_kg", "direction": "maximize"}
  ],
  "constraints": [
    {"metric": "motion_wet_film_remaining_liquid_mass_kg", "minimum": 0.00001}
  ],
  "allow_mixed_protocols": false
}
```

The threshold and direction above are illustrative decision inputs, not physiological
recommendations or textile measurements. A material that transfers more water can also exhaust its
supply earlier; multiple objectives preserve that tradeoff instead of introducing an undisclosed
score. Any of these objectives or constraints automatically requires `motion_wet_film`. Adding it
only to `required_consumers` lets a cost or mass objective require a complete finite-water history
without ranking its evaporation and sets `comparison.motion_required: true`. Missing film evidence
never becomes an assumed dry film or zero evaporation.

Admission requires the ordinary settled, gating-clear initial drape, complete prescribed motion,
and complete declared body coverage initially and at every retained mechanical sample. Unknown
uncovered evaporation cannot be treated as zero. It verifies the bound material assignments,
source protocols, boundary conditions, geometry, sample times and declared right-endpoint or
composite-trapezoid integrals, then checks the exact authored film, per-triangle supply and
finite-inventory limits, step and cumulative mass/demand balances, latent conversion, and
retained-state budget. Each liquid step is replayed through the same canonical finite-water
`State` authority used by production. Different projected regions and layers never receive separate
copies of a triangle's water.

Altering a request and recomputing a receipt hash cannot substitute a different initial inventory,
supply or body owner. The declared source and basis remain part of the retained inputs, and source
protocol mismatches remain explicit. Missing or stale water inputs, incomplete coverage or a refused
history exclude the candidate from policies requiring that consumer while preserving independent
manufacturing, mechanics and available thermal outputs.

Two materials with different potential vapor transfer can tie in realized evaporation when both
exhaust the same small initial film. With more available water, their realized amounts can differ
again. Unmet demand and remaining liquid retain those distinctions when explicitly requested; the
comparator does not choose a hidden preference among them. Higher unmet demand is not automatically
better or worse. Existing potential metrics retain their separate meaning.

These metrics also work in named scenario matrices. Each case can prescribe its own film, supply
and vapor conditions, with all alternatives in that case using identical prescribed water inputs.
Distinct cases retain their own climate, readings and exclusions. The combined frontier still
requires every case and uses the existing no-worse-in-all-cases relation; a water-limited tie in one
case can coexist with a strict improvement in another. Cases do not share liquid state.

With `basis: "reported_bounds"`, all five metrics also support conditional ranges for their final
cumulative results. The comparator replays low- and high-demand histories through the same canonical
finite-water `State`, using complete consumed source Ret endpoints. Geometry, body ownership,
coverage assignments, pressure boundaries, latent heat, initial liquid, prescribed supply and temporal
integration remain fixed. The result accounts for liquid depletion; it does not treat potential
vapor demand as available water or infer uncertainty in the declared water inputs.

Evaporation, unmet demand and latent energy use `[low-demand total, high-demand total]`. Remaining
liquid reverses that order: `[high-demand remaining, low-demand remaining]`. Declared supplied water
has the singleton range `[supplied total, supplied total]` and needs no Ret bounds, but still requires
complete canonical nominal coverage and water-history admission. If any of the other requested water
metrics lacks complete Ret bounds, the alternative is excluded from bounded ranking while its
available nominal readings remain visible. Inclusive constraints must contain the entire range;
strictly separated ranges can establish dominance, while overlapping or touching ranges remain
unresolved under the existing comparator. The same rules apply within each named matrix case.

Only comparator `readings.reported_bounds` carry these final ranges. The producer's cumulative
`wet_film` report and accepted-sample liquid ledgers remain nominal, with no per-interval water bounds.
These are conditional Ret-endpoint consequences, not confidence intervals or general water-state
uncertainty. The model does not cool textile heat storage, evolve body temperature, add wet textile
mass, infer sweating, bare-body transfer, sorption, condensation or whole-wearer loss. Its ledger
remains available for inspection, and exact retained histories replay the same nominal liquid
declaration and canonical balances through the ordinary coverage API. See
[vapor-coverage.md](vapor-coverage.md) for the source and physical-domain contract.

### Textile-owned water in guided design decisions

The guided workbench exposes all seven existing textile-water quantities: evaporated, remaining,
supplied, condensed and drained mass, plus separate evaporation and condensation latent energies.
They remain nominal `transient_surface` criteria with explicit directions and inclusive guards.
The same case must retain a direct water policy, `surface_water_alternatives`, or complete
`coupled_water_alternatives` under `motion.transient_surface`; an ordinary dry transient history
does not supply missing water evidence. Original qualifications can be loaded separately alongside
guided movement, or retained inside a complete original motion file. Exact per-instance material
qualification remains native authority: source-selected collections admit the independently qualified
material assignment, while missing or incompatible assignments refuse their affected consumer.

Five additional nominal criteria consume a qualified finite shared vapor reservoir: final pressure,
minimum and maximum sampled pressure, remaining vapor mass, and signed isothermal heat removed.
Pressure extrema include the initial state and retained mechanical endpoints. Thermostat energy is
independent of textile latent energy; negative values mean supplied heat. All five use complete
version-5 inventory and enthalpy admission, support inclusive guards and named-case comparisons,
and remain unavailable for older prescribed-pressure water policies. No extra consumer name,
continuous-time bound or propagated result interval is added. See the
[guided controls](browser-material-workbench.md#compare-textile-owned-water-and-latent-heat) and
[native water model](textile-surface-water.md).

The guided **Finite liquid delivery and ambient vapor exchange** controls also expose these
nominal kilogram objectives and inclusive limits:

| Metric | Owner and meaning |
|---|---|
| `textile_water_requested_supply_mass_kg` | Complete reference-area delivery demand, including time after the finite donor is empty. |
| `textile_water_unmet_supply_mass_kg` | Demand that the finite donor could not supply; this is not a physical water inventory. |
| `textile_water_remaining_supply_mass_kg` | Remaining shared donor stock, separately from water already on the textile. |
| `textile_water_ambient_vapor_inflow_mass_kg` | Cumulative vapor entering from the independently qualified ambient boundary. |
| `textile_water_ambient_vapor_outflow_mass_kg` | Cumulative reservoir vapor leaving through that boundary. |

The first three require finite liquid supply version 2. Older admitted donor receipts can still
provide remaining stock, but cannot provide requested or unmet delivery without a verified demand
ledger. Ambient readings require a qualified constant or interval boundary; a sealed reservoir
leaves them unavailable, while an explicitly qualified zero-conductance boundary reports zero.
The existing native admission checks remain authoritative. Criteria share the same motion and
textile-water requirements in single, named-case and adaptive studies; unsupported reported bounds
refuse. Saved named-case limits retain their original values when the current controls change.

Two nominal mechanical-load criteria use the same fully admitted coupled history:

| Metric | Meaning |
|---|---|
| `textile_water_final_inertial_mass_kg` | Actual coupled solver mass at the final accepted sample. |
| `textile_water_max_sample_inertial_mass_kg` | Largest actual solver mass over the initial state and retained motion endpoints. |

Both include the modeled dry substrate, independently attached inventory and current retained
liquid. They require direct `mechanical_coupling` or a selected complete
`coupled_water_alternatives` entry in the same case. An uncoupled thermal water film keeps its
ordinary heat/water readings but cannot provide these mechanical masses. Complete source,
inventory and history admission precedes either reading; missing or tampered coupling cannot
publish a partial maximum. The existing history pass retains both values once for all objectives
and inclusive guards. Reported bounds remain unsupported, and the sampled maximum is not a
continuous-time bound. Omitted garment parts are outside this mass scope; complete
`assembly_mass_kg` inventory remains a separate consumer.

### Compare mechanical energy during water exchange

Use these nominal objectives or inclusive limits with the same coupled history. Each reading is a
cumulative total over the motion. The comparison uses the final admitted value once, since summing
the cumulative samples would count earlier exchanges repeatedly.

| Metric | Required liquid mechanics | Meaning |
|---|---|---|
| `textile_water_mixing_dissipation_j` | Versions 2–6 | Kinetic energy lost when prescribed incoming streams mix with the moving cloth, in J. |
| `textile_water_outgoing_separation_work_j` | Version 6 | Mechanical work needed to separate evaporated vapor or drained liquid from the recoiling cloth, in J. |

For example, a study can minimize mixing loss while allowing at most 0.002 J of separation work.
The following limit is illustrative. Supply a version 6 qualification for every named case that
inherits this policy.

```json
{
  "basis": "nominal",
  "objectives": [
    {"metric": "textile_water_mixing_dissipation_j", "direction": "minimize"}
  ],
  "constraints": [
    {"metric": "textile_water_outgoing_separation_work_j", "maximum": 0.002}
  ]
}
```

A qualified zero is comparable. A model that omits the term leaves it unavailable and excludes the
alternative from a decision requiring it. Neither energy enters the thermal balance. These two
readings alone cannot establish a change in textile temperature or wearer comfort.

### Vapor potential on the current sewn geometry

With `scenario.vapor_surface` declared, comparisons can use the actual initial drape's independent
sheet vapor totals. These metrics differ from `vapor_potential_*`, which use an explicitly authored
common-area stack in the manufacturing study:

| Metric | Unit | Meaning |
|---|---|---|
| `independent_vapor_potential_heat_flow_w` | W | Potential heat flow integrated over current retained cloth triangles. |
| `independent_vapor_potential_mass_flow_kg_s` | kg/s | Potential mass flow using the explicitly supplied latent heat. |

For example, given common vapor pressure, film and latent-heat conditions:

```json
{
  "basis": "nominal",
  "objectives": [
    {"metric": "independent_vapor_potential_heat_flow_w", "direction": "maximize"}
  ],
  "constraints": [
    {"metric": "independent_vapor_potential_mass_flow_kg_s", "minimum": 0}
  ],
  "required_consumers": ["vapor_surface"],
  "allow_mixed_protocols": false
}
```

The objective direction and zero lower bound are authored requirements, not a comfort recommendation.
The underlying model requires inside vapor pressure at least as large as outside pressure; reverse
transport and condensation remain outside its domain.
Either metric automatically requires the vapor consumer. Adding `vapor_surface` explicitly also lets
a cost or mass comparison require successful draped vapor evaluation. Missing Ret, a refused result,
an unfinished drape or a mismatched material/geometry/condition receipt excludes the alternative;
the comparison cannot borrow an older frame or substitute zero. Dry conductivity and heat capacity
are not requirements for this independent consumer, and their refusals do not erase valid vapor output.

Admission checks the retained source selection, frame, current positions and triangle ownership,
frozen conditions, canonical column results and integrated totals. Only protocols of columns actually
consumed by each stable cloth-instance identity participate in cross-alternative matching. Column
reordering or deduplication does not change protocol meaning; exchanging protocols between different
instances does. Unused columns do not disqualify a pair. Cross-alternative `allow_mixed_protocols`
remains separate from the vapor request's within-column source admission.

These objectives are nominal, initial-frame sheet potentials. Source ranges are not propagated output
intervals, and motion endpoints do not become an unrequested time integral. Overlapping lining and
shell sheets remain separately prescribed surfaces; their sum does not represent covered-body
evaporation, water availability or latent cooling. See [vapor-resistance.md](vapor-resistance.md).

### Motion-qualified objectives

The same comparison policy now accepts the following separate metrics. They read the actual complete
production motion/heat results; they do not replace or reinterpret initial static metrics.

| Metric | Unit | Meaning |
|---|---|---|
| `motion_max_absolute_edge_strain_pct` | % | Peak absolute panel-edge strain across the initial state and every accepted mechanical sample. |
| `transient_surface_inside_energy_j` | J | Signed energy through the inward boundary of independent sheets over the complete motion. |
| `transient_surface_net_boundary_energy_j` | J | Signed inward minus outward boundary energy of independent sheets. |
| `transient_surface_min_sample_temperature_c` | C | Minimum sheet temperature over the initial state and all accepted sample endpoints. |
| `transient_surface_max_sample_temperature_c` | C | Maximum sheet temperature over the initial state and all accepted sample endpoints. |
| `transient_surface_final_min_temperature_c` | C | Minimum independent-sheet cell temperature at the final accepted sample. |
| `transient_surface_final_max_temperature_c` | C | Maximum independent-sheet cell temperature at the final accepted sample. |
| `transient_coverage_inside_energy_j` | J | Signed inward boundary energy of covered, exposed and bare paths in the declared coverage model. |
| `transient_coverage_net_boundary_energy_j` | J | Signed physical boundary energy into cloth storage, excluding remap residual and cancelling bare-body paths. |
| `transient_coverage_min_sample_temperature_c` | C | Minimum covered/exposed cloth temperature over the initial state and all accepted sample endpoints. |
| `transient_coverage_max_sample_temperature_c` | C | Maximum covered/exposed cloth temperature over the initial state and all accepted sample endpoints. |
| `transient_coverage_final_min_temperature_c` | C | Minimum final covered/exposed cloth-cell temperature. |
| `transient_coverage_final_max_temperature_c` | C | Maximum final covered/exposed cloth-cell temperature. |

For example, after authoring a common `scenario.motion` with `transient_coverage`, this study policy
compares peak motion strain, signed inward energy and complete declared assembly mass:

```json
{
  "basis": "nominal",
  "objectives": [
    {"metric": "motion_max_absolute_edge_strain_pct", "direction": "minimize"},
    {"metric": "transient_coverage_inside_energy_j", "direction": "minimize"},
    {"metric": "assembly_mass_kg", "direction": "minimize"}
  ],
  "required_consumers": ["sewing"],
  "allow_mixed_protocols": false
}
```

This needs the study's actual `assembly_mass` inventory and sewing request. Objectives automatically
require their consumers: transient metrics require both complete motion and their specific heat
history. Alternatively, add `motion`, `transient_surface` or `transient_coverage` to `required_consumers`
when completion matters even though the objective is cost, static heat or another metric. Successful
motion does not require unrequested heat; a refused independent-sheet history does not block a
coverage-only comparison, and a coverage refusal does not block a sheet-only comparison.
The returned `comparison.motion_required` states whether the policy requires completed movement;
merely supplying a motion scenario does not change an existing static comparison policy.

Admission retains the initial settled/gating-clear requirement. Motion must match the descriptor's
path and the initial drape's position identity, retain converged, contact-checked samples through the
exact requested duration, and link every requested endpoint time/pose to its accepted geometry.
Each required thermal history must retain the exact requested initial temperature, boundary/layer
policy and duration, with one time/interval/geometry-linked row for every accepted mechanical sample.
A late mechanical or thermal refusal, stale path, incomplete history or missing requested metric
excludes that candidate. Its successful manufacturing and initial static outputs remain available;
none can supply a substitute motion reading. Different heat-capacity methods, conditioning or evidence
make transient alternatives incomparable by default, alongside the existing mechanical and transport
protocol checks. Steady-only comparisons do not acquire a new heat-capacity requirement.

Energy retains its sign, and degrees Celsius can be negative. Minimizing signed inward energy is
not minimizing its absolute magnitude, and warmer cloth is not automatically a warmer wearer.
Independent-sheet and coverage histories are alternative domains whose totals must not be added.
Coverage temperature extrema include exposed cloth; they are neither average temperatures nor
anatomical body temperatures. Net physical boundary energy excludes enthalpy-remap residual, which
remains separately reported. Missing final temperature extrema never become the initial temperature.
The `*_sample_temperature_c` metrics include the initial state and all retained mechanical sample
endpoints; `*_final_*_temperature_c` metrics use only the last accepted sample. Neither includes
unreported thermal substep extrema or establishes a continuous-time temperature bound.
These remain nominal, one-way simulated outcomes, with no thermoregulation, comfort, fit, uncertainty
propagation or empirical accuracy claim.

## Reports and replay

`ftx-material-scenario-study/1` contains:

- `manufacturing`: the unchanged production study report with frozen changes, bound `pattern_json`,
  actual cutting/sewing/dated purchasing outcomes and their independent failures.
- `simulations`: key-matched outcomes. An available result retains actual `drape`, final positions,
  membrane triangles, resolved placements, gating flags, mass, and separate `surface` / `coverage`
  outcomes. Missing heat is null/refused, never zero heat. A body or mechanics refusal cannot erase
  a valid cutting or purchasing result.
- Optional `motion` inside each available simulation: complete continuation samples and endpoint
  steady heat, or its independent refusal. Initial static data is never replaced by endpoint data.
- `scenario`: numerical/environmental inputs, model hash, retained measurement evidence, model-fit
  residuals and actual body identity. The overall request identity binds the source pattern, study
  policy and scenario. Per-result placement hashes distinguish placement frames as well as skins.

A successful process exit means the study report was computed, not that every alternative passed.
Inspect each consumer's `status` and the drape's gating flags. Heat is evaluated on the computed final
frame even when those flags require review; an available number is not automatically admissible as a
settled-garment objective. Replay each alternative's `frozen_changes` against the original pattern,
using the same scenario, body input and model. Keep raw Rust-produced JSON text through browser
boundaries: parsing/stringifying source receipts in JavaScript can change numeric identities.

## Library and browser-callable API

`ftx_export::material_study::Request::evaluate_with` composes an additional production consumer with
existing manufacturing without adding a numerical dependency to the export crate. The numerical
implementation is `ftx_drape::study::Session`; `study::fitted::FittedBody::prepare` selects and poses
the common shape using `BodyRequest`. `FittedBody::fit` retains the legacy tape-only convenience API.
`ftx_wasm::materials::scenario::on_body` provides a file-free fixed-body entry point and
`on_model` the body-source adapter. The browser export is
`material_scenario_study(webBody, patternText, studyText, scenarioText, bodyInputText)`.
It uses the model bytes identified by `WebBody`, never a catalog material name as a physics shortcut.

## Material workbench

After `sh tools/build_web.sh`, open `web/materials.html` from the existing local web server.
Section 4 exposes screening, manufacturing studies and fresh model-backed scenarios through the
worker, with cancellation. Load the **original** pattern in section 2 and the study request in
section 4; a prior single-preview binding is neither required nor used. For scenarios, also select
the measurements and converted body in section 3 and the scenario request in section 4. The scenario
owns its fit/numerical/thermal policy; the separate single-preview controls do not override it.
For an accepted fit or another arm/leg pose, load the optional **body-source request** in
section 4. It replaces only the scenario's measurement input, not other preview controls; shared
measurement files are no longer needed for that scenario. Clearing the optional file restores
legacy tape input. Changing the file withdraws previous results and cancels stale reads/work.
Malformed overrides never fall back to a valid shared measurement file. Downloads retain the exact
request as `body-input.json`, along with source-locked patterns and the complete study report.

The comparison shows source-qualified scalar readings with units/bounds, excluded candidates,
independent cutting/sewing/purchasing outcomes, signed heat and explicit drape gating. Missing
values remain unknown, and incomplete offer coverage is not a free order. Source/protocol details
are inspectable per alternative. Downloaded reports, input JSON and bound alternative patterns
retain the original text; display-only JSON is not used as a replay artifact. Changing actual
dependencies removes their outputs and download URLs, while unrelated preview edits preserve
study results. Declared computed objectives display the Rust frontier, units, exclusions and
incomparable pairs; no weighted score or Pareto frontier is fabricated in JavaScript.
Requested motion adds a separate completion/substep/strain table and per-endpoint steady-heat table,
including independent refusals and the initial settledness warning. Raw reports contain the full
sample arrays and material history. Expand an available trajectory to inspect the retained body
and cloth from front or side. The integer slider selects an actual recorded state and displays its
exact physical timestamp, including nonuniform adaptive steps. Both views and every state use one
fixed metric scale; the inspector does not interpolate between states or infer depth from its
wireframe projections. A separate initial state is shown only when the report retains it. Older
accepted-only reports start at their actual first positive timestamp. The existing single-fold
viewer remains a separate static workflow. Editing the scenario's time/pose policy invalidates
these results and their inspector through the existing request lifecycle.
Requested transient histories add separate time/temperature/energy tables with independent refusals,
remap residuals and lazy source/checkpoint inspection. The page displays Rust results without summing
energy or deriving a warmth score. Its existing scenario download retains the exact thermal policy.

The existing frontend tests include optional **real compiled WASM** execution without a model
asset or native executable:

```sh
sh tools/build_web.sh
FTX_REAL_WASM=1 node --experimental-vm-modules --test tools/check_materials_frontend.cjs
```

That mode checks the actual worker-to-WASM bridge, causal marker/sewing changes, independent
missing-data outcomes, exact source/request downloads, frozen replay, deterministic repeats and
malformed-model rejection. Its Node loader is not an HTTP/browser transport or a successful
anatomical fitting/drape test; the existing `tools/check_materials_web.cjs` remains the separate
Chromium/native comparison lane.

For positive model-backed motion equality, the existing synthetic native test leaves its files in
`${TMPDIR:-/tmp}/ftx-shape-*`. Choose the directory containing `motion-report.json`, then run:

```sh
cargo test -p ftx-cli --test accepted_body_workflow scenario_binaries --locked
FTX_REAL_WASM=1 FTX_MOTION_REPLAY=/path/to/generated/ftx-shape-directory \
  NODE_OPTIONS=--max-old-space-size=6144 node --experimental-vm-modules --test tools/check_trace_frontend.cjs
```

This optional lane sends the intact pattern, study, scenario, accepted-body input and synthetic model
through the actual worker and compiled WASM. It compares the **entire** report against the native
binary, checks exact replay downloads and repeats the trajectory without retained prior state.

## Evidence and remaining gates

Synthetic tests compare against direct production drape, surface, coverage and manufacturing calls.
They exercise frozen replay, deterministic repeats, thermal-only substitutions preserving motion,
mechanical substitutions changing motion, independent refusals and admission before solver work.
Real-binary tests verify both commands retain manufacturing when model decoding refuses. Accepted
reuse additionally runs through both binaries on an explicitly synthetic articulated Anny-format
prism, with actual drape/steady heat, unchanged parameters across poses, visible tape disagreement,
identical native reports and transport-only material swaps. Prescribed motion additionally checks
every accepted sample against direct solver continuation, source-model endpoint equality, preserved
shape, timing-dependent response, fresh endpoint heat and late-failure isolation. Library tests
also verify transient sheet recurrence, reference-mass storage, conservative coverage remap, final
checkpoint restoration and independent thermal failures. The synthetic native motion fixture now
contains both transient consumers; the optional compiled-WASM replay compares their full reports.
These are deterministic software and numerical conservation checks, not measured heat-flux data.
This is a positive synthetic model-backed software run, not a successful anatomical garment fit,
and target compilation alone is not WASM
execution parity. Converted anatomical Anny assets were unavailable during this delivery.

`ftx-ms2` stays open for propagated uncertainty, finishing effects and empirical inventory/garment-mass
acceptance, independent body/pose qualification, two-way thermal coupling, qualified motion objectives and
physical acceptance of the nominal comparison path. Straight-arm and explicitly fractioned seated/squat
motion continuation are available within the existing geometric admission gates; they do not establish
an anatomical or empirical ride-up/seat-fit experiment.
Complete declared pre-finishing assembly accounting is available; it cannot discover an omitted component.
Synthetic coupons and numerical conservation
are not measured linen/leather/knit garment validation. No warmth rating, empirical fit,
whole-wearer accuracy, global optimum or hardware execution authorization is claimed.

## Body contact loads in material studies

Optional `scenario.contact_loads` summarizes body barrier forces from the production
contact model for the whole retained garment, selected physical instances, or named regions within intact panels:

```json
{
  "contact_loads": {
    "schema": "ftx-contact-loads/1",
    "instances": ["front", "back"],
    "max_vertex_samples": 100000,
    "max_pair_evaluations": 1000000
  }
}
```

Use exact instance IDs from the sewn garment, or omit `instances` to select all retained
instances. An explicit list must be nonempty and unique. Unknown, omitted or collapsed
instances refuse the optional consumer. Both work allowances are required positive integers
at most 64000000 and cover the initial state and all accepted motion samples together.

### Regions within intact garment panels

Use `ftx-contact-loads/2` to measure named areas without introducing artificial seams:

```json
{
  "contact_loads": {
    "schema": "ftx-contact-loads/2",
    "regions": [
      {
        "id": "waist",
        "instance": "front",
        "selector": {
          "kind": "whole_triangle_centroid",
          "polygon_mm": [[0, 0], [100, 0], [100, 20], [0, 20]]
        }
      }
    ],
    "max_vertex_samples": 100000,
    "max_pair_evaluations": 1000000
  }
}
```

Declare 1–256 uniquely named regions. Every region names one exact physical instance and
a convex polygon of 3–32 vertices in its original mirrored and scaled flat coordinates,
in millimetres. A retained triangle belongs to the region when its exact centroid lies
inside or on the polygon boundary. Entire triangles participate; polygon edges do not
clip triangles or create partial contact areas. A new design or remesh resolves the
same polygon against its own retained triangles.

Each region must select at least one retained triangle. Regions cannot share triangles;
unknown instances, malformed polygons, empty selections and excessive selection work
refuse the optional consumer. The native selector allows at most 16777216 polygon-edge
tests. The /2 request requires `regions` and forbids `instances`, including null;
the /1 request keeps its existing behavior and rejects `regions`.

Regions may share welded vertices. Each region retains the complete assembled body
force at those vertices, so **regional totals are not additive**. The existing six
comparison objectives apply to the union of selected vertices, counted once. A nominal
comparison objective or constraint may additionally name an exact `region`, allowing independent
force preferences and limits on different regions. Omission keeps the selected union. The admitted
value appears in `regional_readings[region][metric]`; missing regions refuse without a union fallback.
Per-region peaks and their witnesses remain available for inspection. See
[regional constraints](material-screening-and-studies.md#different-limits-for-individual-named-regions).

### Force scope and material propagation

The consumer reports body barrier force on cloth in newtons and simulation world coordinates.
It uses the solver's source-bound contact parameters and surface fields, including material
thickness and seam envelopes. Accepted body geometry moves the collider without discarding
those material fields. The physical material-thickness ramp must be complete first.

Selected retained triangles contribute a sorted union of welded cloth vertices, counted once.
A node shared with an unselected piece retains its whole body force: no unqualified allocation
between pieces is invented. Reports include the vector sum and its magnitude, the sum of individual
nodal-force magnitudes, and the maximum nodal magnitude with its global welded vertex witness.
Opposing forces can cancel in the resultant while their summed magnitudes remain large: two
opposite 5 N forces have a 0 N resultant and a 10 N sum of nodal magnitudes.

These are discrete body barrier forces, excluding self-contact forces and Coulomb tangential
friction. All reductions depend on mesh and barrier policy. No contact-area or physiological
model is supplied: `physical_validation_claim`, `pressure_claim`, `comfort_claim` and
`continuous_time_bound` are all false. Caller-supplied force limits remain numerical design
requirements, without an inferred comfort, safe-fit or garment-tightness threshold.

### Reports, witnesses and comparison

Within each available simulation's result, `contact_loads` is the initial outcome and
`motion.result.contact_loads` is the accepted-motion outcome. Each uses the ordinary
`status: "available"` plus `result`, or `status: "refused"` plus refusal envelope.
An available report has schema `ftx-contact-loads-report/1`, or `/2` for named regions, and unit `N`.
The initial scope `initial_state` means the completed drape state used to start motion.
The motion scope `accepted_motion_samples` contains that state followed by every accepted
sample, excluding rejected solver trials and unsampled intermediate states.

The report retains the exact request, instance/material hashes, triangle ownership, selected
welded vertex indices, body topology, material-report digest and `source_sha256`.
Each frame retains sample index, time, cloth-position hash, body-state hash,
active-contact-policy hash, candidate-pair count and
`body_force_on_selected_vertices_n` aligned with `source.selected_vertices`.
Its `body` reduction contains `resultant_n`, `resultant_magnitude_n`, `sum_vertex_force_n`,
`max_vertex_force_n` and `max_force_vertex`.

Whole-history `peak_body_resultant_n` and `max_body_vertex_force_n` retain their respective
`peak_body_resultant_sample` and `max_body_vertex_force_sample` witnesses. Equal maxima use
the earliest sample; equal nodal maxima use the lowest selected vertex index. Initial/final
cloth hashes, duration and consumed vertex/pair work remain inspectable.
The sum has its own `peak_body_sum_vertex_force_n` and `peak_body_sum_vertex_force_sample`,
including the initial state even when later resultant or single-vertex peaks occur elsewhere.
Legacy reports without summed readings retain their original metrics; they cannot supply a new
sum metric. Partially present or inconsistent summed fields refuse comparison admission.

| Comparison metric | Consumer | Unit | Meaning |
| --- | --- | --- | --- |
| `body_contact_resultant_n` | `contact_loads` | N | Initial selected resultant magnitude |
| `body_contact_sum_vertex_force_n` | `contact_loads` | N | Initial sum of selected nodal force magnitudes |
| `max_body_contact_vertex_force_n` | `contact_loads` | N | Initial maximum selected nodal force |
| `motion_peak_body_contact_resultant_n` | `motion_contact_loads` | N | Peak selected resultant over the complete accepted history |
| `motion_peak_body_contact_sum_vertex_force_n` | `motion_contact_loads` | N | Peak sum of selected nodal force magnitudes over the complete accepted history |
| `motion_max_body_contact_vertex_force_n` | `motion_contact_loads` | N | Peak selected nodal force over the complete accepted history |

Existing settled/gating-clear mechanical admission still applies before ranking; motion metrics
also need complete admitted motion. Contact admission reconciles frozen materials, selected
ownership and welded scope, cloth/body geometry, accepted samples, force reductions, extrema
witnesses and work totals. An independent initial collision-body identity in the session descriptor
prevents a receipt from another body from becoming eligible. Retained vectors support arithmetic
reconciliation without an additional solve; that is consistency checking, not physical validation.
Scope and mesh topology participate in comparison protocols, with incompatible protocols refused
unless the caller explicitly permits mixed protocols. Region names, physical instances and exact
polygons also participate: different polygons do not silently become the same protocol merely
because they currently select the same triangles. Only nominal readings are supported.

Regional reports retain `source.regions` with each region's original selector, source-triangle
indices, sorted welded vertices and reference area, plus the complete retained flat-triangle
digest. The simulation ownership descriptor retains those flat triangles. Admission reconstructs
the selection from this domain and checks the mesh, material and ownership binding rather than
trusting caller-supplied memberships. The `regions` summary includes resultant, summed-nodal and
maximum-nodal force peaks, each with its sample witness, and the maximum's welded vertex witness.
The /2 union summary also includes `max_force_vertex`. Admission recomputes every regional summary
from the retained union force vectors and rejects inconsistent peaks or incomplete motion.

### Work limits and optional failure

Each frame charges the full cloth plus full body vertex count against `max_vertex_samples`;
selecting a small garment region does not avoid full-geometry contact work.
`max_pair_evaluations` charges all production contact candidates considered for derivatives,
including inactive and self-contact candidates. The complete candidate set must fit before any
derivatives are evaluated. This allowance does not replace or bound the existing broad phase.

A session reserves the requested maxima for each evaluated alternative, with separate aggregate
64000000 ceilings for vertices and pairs. Missing source/body data, invalid scope, unfinished
thickness ramp or exhausted allowances refuse only this optional consumer. The trajectory and
other available consumers remain intact. If motion exhausts its allowance after a valid initial
reading, the initial report stays available and the motion-load outcome refuses; no partial
history can supply a supposedly complete peak.

The materials workbench displays separate initial and motion load tables, signed resultant
components, maxima, sample/time/vertex witnesses, selected instances and raw receipts. It displays
the Rust comparison result without deriving a pressure or reranking the alternatives in JavaScript.

In guided scenarios, enable **Track normal body forces on retained cloth**, choose all retained
instances, exact physical instance names or **Named regions inside intact panels**, and declare both work allowances. Save each named region with its exact instance and one x, y polygon vertex per line. The six force
criteria above can be minimized or given inclusive maximums independently of their goal checkboxes.
Required initial or complete-motion loads can also be declared without a force objective. These
criteria use nominal values; source-reported heat or mass objectives can retain explicit nominal
force limits. A complete-motion criterion needs motion and contact-load tracking in the same case.

Single, saved named, linked-grid and adaptive studies reuse the same request and native admission.
Saved cases freeze their own scope and allowances; editing another draft leaves those cases intact.
Controls are captured before source reads, edits cancel obsolete work, and removing or replacing
the pattern clears its contact-load scope. Each named case has its own session's aggregate contact
allowances; the authoring layer does not divide or increase them automatically.
