# ftx-body contract

**Authored thumb poses (ftx-jnqs).** `ThumbPose` records independent left/right source-local
axis-angle vectors in radians for `finger1-1.L/R`. Validation refuses nonfinite components,
rotation magnitudes above pi, absent requested bones and malformed participating rest data.
`pose_deltas_with_thumbs` preserves the original arm/leg arithmetic and only changes authored
nonzero thumb deltas; zero vectors preserve the old result exactly. Existing FK and LBS/DQS move
the source vertices and descendant joints. `pose_rotation_vectors_with_thumbs` supplies those
same exact local vectors to source-pose interpolation, without a rest-frame roundtrip.
`joint_rotations_with_thumbs` exposes the corresponding rest-world axes for inspection.
The caller must use the same posed surface for display and collision. No default tucked pose,
anatomical safety, measured hand posture or successful long-sleeve drape is claimed.

**Capture model choices.** `correspondence::capture` owns the model catalogue and
`ModelChoices::configuration` conversion shared by native capture setup and portable still-photo
drafts. Shape names come from the actual loaded model; choices explicitly fix or bound each
selected shape, all six roots and declared joint axes. Conversion retains the original native
duplicate/unknown-root refusals and defaults. Callers still run the ordinary correspondence-model
and capture-authoring admission against the model, observations and work bounds; this helper
does not establish a fitted or observable body.

**Purpose.** The Anny parametric body model (anny 0.6.1, the `create_fullbody_model` default
configuration of `docs/spec/05` §0) evaluated in Rust: phenotype and local-change coefficients, rest shape
and skeleton, local-bone forward kinematics, linear blend skinning, anthropometry, and the WHO
years-to-age-parameter map; and the body as the drape needs it: poses, pose ramps, a nappy, the checked
skin mesh and a trimmed drape body (`drape.rs`), and part frames, landmarks and section radii for
placing pattern pieces (`landmarks.rs`); tape girths (`tape.rs`) and fitting the body to a wearer
(`fit.rs`).

**Tape and fitting** (FTX-09). A girth is the perimeter of the convex hull of a section loop (a tape
bridges hollows); a vertex exactly at the cutting height counts as above it, so sections of a closed
mesh are closed loops. Torso girths are horizontal, around the torso axis; limb girths are perpendicular
to the right leg's or arm's part-frame axis (the vertices taken into that frame), around the axis or,
where the axis passes beside a narrow limb, the loop with the nearest section edge (`girth_near`).
Containing loops retain priority, with the outermost chosen if several contain the axis; external
distance ties retain section order. The fallback uses segment distance, not the mean of cut vertices:
subdividing a straight edge must not change which limb is measured. Nonfinite axis coordinates and
nonfinite or out-of-range slicing heights yield no reading. This is a native geometric rule, not an
independent qualification of the chosen anatomical axis. `Slicer` buckets triangles
by height (5 mm slabs) so a search over levels visits only nearby triangles (same loops, same order);
`Slicer::between` indexes only the heights a reading searches, and scans every triangle for any other.
Bucket and face-membership storage are bounded linearly by the mesh face count. Unsuitable slab widths
or excessive face replication use the original-order full mesh cut; tape definitions and values do not change.
`tape_readings` reads 21 measurements on the posed body (`TAPE_FIELDS`, definitions in the `fit.rs`
table and the `tape.rs` functions): stature, chest, waist, hip, waist and crotch heights, thigh, knee,
calf, ankle, upper arm, wrist, arm length, knee height, back neck to waist (along the back's median line
on the outermost section containing the declared torso axis). Disconnected posterior limbs and nested
sections cannot replace that torso surface; a missing axis-containing section yields no reading.
The direct and height-bucketed back-point functions take the full (x, y) torso axis, in mesh units.
An independent slanted-prism control checks both the back points and the resulting straight spine path
under detached/nested sections, translation and triangle order; this qualifies section geometry only.
On a very broad body the section across the lowered arm can run into the trunk. An upper arm whose loop also
goes round the torso's axis is left out of the readings after a fit (`ftx-n4et`); during the fit it stays, so
that a wearer who taped the arm is still fitted, and their residual shows it.
The remaining tape definitions are
neck base (the section across the neck axis where the neck turns into the shoulders: where the outline,
seen from the front, first spreads 45° on its way down from the `head` bone, looked for on sections a tenth
of the neck's length apart; its rightmost point is the side neck point; a body with no such place within one
neck length below the `neck01` head gives no neck, shoulder or across-back reading), head (the fullest
horizontal section round the head bone's axis, 15–50 % of the way from crown to C7), shoulder length
(along the top of the shoulder in the coronal section through the shoulder joint, from the side neck point
to the shoulder point, taken as the top of the shoulder above the joint).
Shoulder crossings belong to the outermost coronal section containing that joint; detached upper
sections and nested shells cannot replace the shoulder surface. A missing joint-containing section
yields no reading. A missing across-back section does not erase an independently available shoulder
path; both still require the declared side-neck evidence and shoulder height. Analytic flat-shoulder
controls check this geometric rule under translation and
triangle order; they do not qualify the anatomical joint or side-neck placement. Across
back (the back of the outermost horizontal section containing the torso axis 15 mm below the shoulder
points, between them, as a hull; disconnected arm sections are excluded and a missing torso section
yields no reading). The opposite shoulder x coordinate is mirrored about the declared torso axis,
not world zero, so a lateral translation preserves the tape path. This still assumes shoulder
symmetry about that axis; it does not independently qualify asymmetric anatomy. The existing
flat/ridged-back control includes positive and negative lateral offsets. Total
crotch length (the lower hull of the outermost median sagittal loops containing the declared waist
axis, within ±15 mm and clipped below the waist: a snug waist-to-waist tape bridges the gluteal cleft).
Sections belonging only to a lower foot or an offset arm do not belong to that path; absent
waist-containing loops yield no reading. The independent rectangular-path regression requires
180 mm (50 down, 80 across, 50 up), unchanged by detached or nested sections, translation and triangle
order; the previous unfiltered hull returned 236.619 mm with an unrelated lower section. This
qualifies geometric section selection, not the anatomical waist axis. Outseam runs from the waist's
side point over the hip, as a hull of the
right-side torso and leg seen from the front, to the hip's widest point, then straight down to the
floor. A straight or two-vertex projected outseam is a valid open tape path. Fewer than two profile
points remains unavailable, and the existing waist/landmark checks still apply. Independent box/frustum controls
check 100 mm vertical paths and a known diagonal plus its floor drop under translation and triangle
reordering. `fit_stature` bisects the height parameter to a stature. `fit_tape` runs Levenberg–Marquardt
(central differences, step 1e-3; stops when a step gains less than 1e-5 of the cost) over four phenotype
parameters (height, weight, muscle, proportions; prior 1σ = 0.5 about 0.5) and nineteen local changes
(fifteen `measure-*`, `measure-neck-circ-incr`, `measure-shoulder-dist-incr`, and both head scales, so the
prior spreads a head change evenly). Local targets are absolute displacements authored on the
MakeHuman template, so their prior scale about zero is `0.65 × selected_stature / template_stature`
(reproducing ~0.35 at 920 mm toddler stature while scaling proportionally down for newborns and up for adults).
The reference is the exact loaded template's `max(z) − min(z)`, with the metre-to-millimetre
conversion at this boundary; no population height is inferred. The selected stature uses the same
explicit tape-target precedence as fitting, otherwise the wearer stature. This scale is frozen before
optimization and cannot weaken as an iteration changes fitted height. Proportionately smaller bodies
receive proportionately smaller absolute local allowances. Invalid, zero or numerically unrepresentable scales refuse. This is a
numerical regularization policy, not a measured anatomical distribution or posterior uncertainty.
The four phenotype prior scales and existing parameter bounds stay fixed. Calibrated photo fitting
has no shape prior and retains its independent evidence, observability and multistart gates.
Each measurement residual and its Jacobian row use the
larger of its supplied `sigma_mm` and the existing functional fitting floor: 3 mm per girth and 2 mm
per length, except 5 mm for shoulder length, across back and total crotch length and 8 mm for the
outseam (`fit_sigma`: readings that rest on where a measurer puts the tape, whose catalogue tape σ is
10–15 mm). Missing sigma retains that floor exactly; invalid supplied sigmas refuse. This explicit
residual-scaling policy does not calibrate a model-error distribution or certify posterior uncertainty.
The phenotype is bounded to [0, 1], local changes to [−1, 1]; age and gender are set, not fitted.
Each damped step solves within those bounds, redistributing motion from saturated controls and
releasing a bound when the remaining gradient points inward. Interior steps retain the original
least-squares arithmetic. The full tape fit may start at the nearest height-only endpoint when
proportions or local lengths are needed to reach the requested stature; the standalone
`fit_stature` retains its strict one-parameter range refusal. Requested measurements are never
clipped, and unreachable targets retain their residuals. Independent analytic length and bounded
least-squares controls cover these numerical behaviors without claiming anatomical accuracy.
When LM stalls, an already evaluated finite-difference probe may resume the solve only if it
reduces the complete weighted measurement-plus-prior objective by the existing relative gain
threshold. This handles a zero central derivative at a shape kink without changing priors, bounds,
target uncertainties or ordinary LM steps; ties use fixed parameter and positive/negative order.
From that probe the solve goes on the same way, twice as far each time, while the objective falls: beside a
reading that jumps, every LM step can fail, and one probe a step ends at the iteration cap (`ftx-gae9`).
A taped belly depth's own solve starts from the finished body and takes a probe only for ten times that gain. On 68
invented people this left 56 bodies as they were and moved no reading of the others by more than 1.1 mm. The same rule
for the first solve gave broad adults a worse body, by up to 22 % of the objective, so it is not used there.
If a fitted reading is still more than `STUCK_SIGMAS` of its own `fit_sigma` from its target (30 mm on most
girths, 20 mm on most lengths, whatever uncertainty the tape declares), a second solve starts
again from the average build with every measurement scale loosened 16 times, then 4, then not at all, and the
answer with the lower objective is kept. Where nothing but the stature and the weight was measured, a miss must
also exceed `GUESS_SIGMAS` of the size chart's own uncertainty. Without this, 9 of 62 such people took two to five
times the steps for a body within 0.6 mm of the same (`ftx-gae9`). `TapeFit.iterations` counts the steps of an
answer that is not kept. For a woman of 12 or more that second solve may also move the cup size
(`BodyParams::cupsize`, prior 0.5 ± 0.5, bounded to [0, 1]). The package's default holds the cup at average,
where no breast shape acts, and a full bust could then come only from weight, which also thickens the neck and
shortens the shoulders and arms. `TapeFit.free` keeps its 23 entries; `ftx` lists `cupsize` in `fit.free` only
when it moved. A direct solve without such a miss is returned as it was, bit for bit. Both thresholds are
fitting policies, not anatomy.

**Armpit (`ftx-3u75`).** `tape::armpit_height` is the top of the gap between the right arm and the trunk: the highest
point of the lowest way over the skin from the wrist to the floor, on an arm held out with the wrist below it. The
frames' `chest` landmark is lower (42–121 mm on the 40 bodies compared at 35°) and keeps its uses: the tape's chest
level, qualification bands and placement. Drafts on a fitted body take the armscye level from the armpit.

**Measured belly depth (`ftx-lx5m`).** `belly_depth` is not one of the 21 readings. `tape_targets` passes it on only
when its fused value states a provenance other than `CHART_PRIOR` or `MODEL_FIT`, so the size chart's guess never
moves a body. `tape::belly_depth` reads it as a side view shows it: from the foremost trunk vertex between 20 % of the
way up from the crotch and the waist to the hindmost point of the trunk's section on that level. `fit_tape` first fits
the body without it, exactly as if it were not given, then runs one more solve from that answer with
`stomach-pregnant-incr` free as well (the same prior as the other local changes; σ at least 5 mm). `TapeFit.belly`
holds how far it moved and `ftx` lists it in `fit.free` only then. The shape mostly adds: on an average 2.5-year-old
+1 deepens the belly by some 85 mm and −1 flattens it by 12, so a belly much flatter than the average build's stays
a residual.
Previously recorded G1b results (`tests/fit_tape.rs`, before the bounded-step correction):
all 21 measurements drawn from the model itself (1.5, 2.5,
4 and 30 years, local changes up to ±0.3) are recovered within 1.5 mm (the gate asks 3 mm girths, 2 mm
lengths); the 92 cm reference toddler's 21 chart values in 9 iterations, the gate's within 2.6 mm and the
four gentler ones within 2σ (shoulder length 9 mm short and outseam 9 mm short: the chart's shoulder is
wider than Anny's toddler and its outseam 10 mm over its waist height; crotch length 7 mm long), where
the stature-only body read 75 mm less at the chest, 66 mm at the waist and 62 mm at the hip. With weak priors (1σ = 1)
the same fit had driven `weight` to 0 and compensated with large local changes. A known body weight
(`Wearer::weight_kg`) adds a row on Anny's mass (980 kg/m³ × volume) with 1σ = 1 % of it, at least
0.1 kg: with the stature alone it is the plan's "fit from little" (`tests/fit_tape.rs`: 2.5-, 6- and
35-year-olds reached within 2 mm and 1 %; a 15.5 kg toddler of 920 mm gets a 616 mm waist where a 12 kg
one gets 491 mm), with the tape it is one more measurement (synthetic masses within 0.3 %).
`tape_targets` and `Wearer::from_measurements` read a `fabric-measurements/1` file (fused values
whatever their provenance: the drape tests a pattern against the measurements it was drafted to; the
weight from `wearer.weight_kg`, else `wearer.bmi` × stature²). `tape_targets` retains each selected
fused value's optional `sigma_mm`. The independent `wearer.stature_mm` override never borrows a fused
stature's uncertainty, even when their values coincide; without the override, fused stature retains
its own sigma. A missing sigma remains supported for legacy fused-only inputs, while a supplied null,
non-number, zero, negative or nonfinite sigma is refused. Numerical residuals retain the original
reported sigma and the effective scale separately from signed millimetre discrepancies. The weighted
LM objective has an analytic quadratic control: changing which of two incompatible section
targets has 3 versus 30 mm uncertainty changes the fitted section toward the more precise target,
while absent and below-floor sigmas retain exactly the old fit. This is numerical fitting evidence,
not anatomical or empirical fit qualification.

**Drape poses** (definition in the `drape.rs` module notes). A joint turns its bone about its head by φ
about an axis in the rest pose's world frame; its local-bone delta is `φ·R_restᵀ·a`. Arms
(`upperarm01.L/R`): abduction θ from vertical in the plane of the rest arm and the vertical (rest ≈ 43°;
A-pose 35°, also 50° and arms up 150°). Legs about +X: seated = hips −90°, knees +90°; squat = hips −100°,
knees +110°, feet −10° (trunk upright). Straight arms (`Pose::drape`, A-pose 35° with them): Anny's rest
elbow is bent about 46° with the forearm forward, so `upperarm02` turns onto `upperarm01`'s line and
`lowerarm01` onto `upperarm02`'s, and a straight sleeve can contain the arm (a bent-elbow start crossed the
forearm). A ramp scales every φ by t.

`Pose.arm_pose: Option<ArmPose>` can override the common abduction with explicit
`left_abduction_deg` and `right_abduction_deg`. Each angle is finite and in `0..180` and applies
to its named source bone on the same rest-world axis. It does not change straightening or leg
rotations. Omission retains the existing joint order, arithmetic and geometry. Initial body
requests and garment placement retain their symmetric angle; material-study motion opts into
independent sides after the initial drape.

`Pose.elbow_pose: Option<ElbowPose>` authors independent `left_flexion_deg` and
`right_flexion_deg`, finite in the inclusive geometric range 0..180, from the straightened arm.
It retains upper-arm alignment and turns each `lowerarm01` in the plane of its actual source
rest axis and `upperarm02`'s axis. The original lower-arm straightening angle is reduced by the
requested bend; each bone still has one local delta. Nonzero flexion without a defined rest bend
plane refuses, as does an antiparallel alignment under an explicit elbow control. Omission
preserves existing poses; explicit zero preserves straight-arm deltas bit for bit. Shoulder
abduction, thumb controls, FK and LBS/DQS retain their existing authorities. The geometric
range is not a measured or safe anatomical range. Ordinary sleeve placement still uses straight
arms; motion may then reach independently authored bends under the existing collision checks.
Analytic synthetic hinge/descendant controls qualify the coordinate composition only, not
anatomical fidelity, physical clearance or garment fit. Exact convention: spec 05 §5.1.

The independent `Pose.leg_fraction` (finite, inclusive 0..1; default 1) scales only the selected
seated/squat hip, knee and ankle rotations. Arms retain their specified abduction and straightening,
so small explicit flexion endpoints do not inadvertently move the arms back toward rest. Zero is
the standing leg geometry; one is the existing complete posture. This is a kinematic control,
not a measured movement, anatomical correction or guarantee that a cloth trajectory is admissible.

`Pose.leg_joint_pose: Option<LegJointPose>` replaces the symmetric shorthand with six required,
independent signed hip, knee and ankle flexion rotations plus optional `left_hip_abduction_deg` and
`right_hip_abduction_deg` (default 0, omitted from JSON when zero). Each flexion angle is absolute from
rest about the source-rest +X axis, and hip abduction splays the thigh outward about world −Y (left) /
+Y (right), all finite in −180..180 degrees; when both hip flexion and abduction are nonzero they compose
as flexion after abduction (`R_flex * R_abd`) so seated thighs keep their outward splay. The source frame
converts that world axis to the local bone delta; descendants follow ordinary FK and the selected LBS/DQS
skinning. Every named source bone and its axis must exist, including for zero controls. Explicit zero
preserves standing deltas, and the matching symmetric angles reproduce seated/squat deltas bit for bit.
Direct synthetic regressions cover those invariants, hip abduction/adduction, composed flexion+abduction,
and independently calculated articulated vertices. This adds kinematic authoring only; it does not supply
anatomical limits or physical fit.

Nappy of size s:
`buttocks-volume-incr` += s, `hip-scale-depth-incr` += s/2 (s = 1 adds about 113 mm to a 2.5-year-old's
torso seat girth); `calibrate_nappy` bisects `s` (`0..=2.0`) so `seat_girth` on the posed body matches a
taped `seat_over_nappy` target within 0.01 mm, refusing targets outside the reachable range. The skin is
the closed shell enclosing the most volume (the mesh also holds two eyes
and a tongue), refused unless every edge has exactly two oppositely wound triangles, no triangle is
degenerate and the volume is positive. `trimmed_skin` leaves out the regions skinned mostly to given
bones and their descendants and closes each opening with a fan, checked the same way.

**Declared nappy occupancy.** `nappy_occupancy` activates only for explicit `wearer.nappies: true`
and requires a positive fused `seat_over_nappy` target; absent, malformed or unreachable targets
refuse without a default thickness or bare-body fallback. The existing size calibration runs once
in the straight-arm 35-degree measurement pose, and the derived parameters are reused for all
requested poses and motion. The bare fitted/accepted parameters, source report, mass and tape
residuals remain unchanged. The separate `nappy_occupancy` description retains the complete fused
target evidence, any valid supplied sigma, achieved seat, size/local additions and occupied reference
geometry digest. Its `seat_over_nappy` is a MODEL_FIT prediction, including when the target is a
chart prior; calibration never creates measurement readiness. This is a geometric occupancy proxy,
not a characterized nappy garment, added body mass or an inferred thermal/friction/material law.

Production `clothing_skin` selects wrists, feet and, where present, paired `levator05` facial-detail
regions (`HandCollider::Wrist`, preserved for low-level callers and `kat9_fitted_pipeline_digest`).
`clothing_skin_with_hands` takes a `HandCollider`: `Convex` (canonical default since 2026-12-09) cuts
each forearm on a flat plane at most `4 mm` proximal to the most proximal displayed hand vertex, dividing the
skin triangles the plane crosses, and encloses
100% of what lies beyond it inside a closed, strictly outward 3D convex polyhedron
(`hand_hull.rs`) separated `+0.35 mm` distally from the forearm cap — eliminating both the `Wrist`
displayed-hand blind spot (frame-87 refusal on default 80/92 cm boleros) and the 13-month baby raw
finger-web self-intersection present in `Full`; `Wrist` is exactly `clothing_skin` (the reference
collider); `Palm` cuts at the five finger bases instead (wrist and metacarpals kept, the whole thumb
cut); `Knuckle` cuts at the second joint of each finger (thumb's first bone and the first phalanges
kept too); and `Full` cuts nothing of the hand, so the collider is the display skin there.
`HandPose::Tucked` (`Pose::with_hand_pose`, `--hand-pose open|tucked`) deterministically adducts the
thumb chain along the palm with palmar opposition and mild ulnar separation (`append_tucked_hand_rotations`),
shrinking hand radial reach by `24–26%` and enclosing girth by `11–13%` across 0.5 y–30 y cohorts
under both LBS and DQS with `0` self-intersections on 92 cm/116 cm/30 y (`Full`) and `0` hand
intersections at all 5 cohorts (`Convex`, `tests/drape_poses.rs::tucked_hand_pose_and_convex_hand_collider_pass_all_cohorts_lbs_and_dqs`);
`hand_section_diagnostics` reports left/right `max_radial_reach_mm`, `max_convex_girth_mm`,
`distal_extent_mm`, and `vertex_count`. Spec 05 "Clothing collider" has the roots and the measured
vertex counts; `tests/drape_poses.rs::the_hand_colliders_keep_source_vertices_and_close_trim_openings`
checks all three against the admitted model (it is ignored where the model is absent; its `Full`
assertions were replayed on the model on 2026-11-21: 11026 vertices, four caps against the wrist
collider's six, no kept vertex moved, no self-intersecting pair in 143780 and 144062 tested).
`HandCollider::drape_pose_line` (and `drape_pose_line_with_limbs`) is the one sentence reports carry
about the pose and what the collider leaves out of contact. `clothing_skin_with_limbs` additionally takes
a `FootCollider`: `Convex` (canonical CLI/WASM default for `ftx-nts7`) cuts each shin the same way short of
the most proximal displayed foot vertex and encloses 100% of what lies
beyond in a closed, outward 3D convex polyhedron separated `+0.35 mm` distally from the shin cap,
eliminating the displayed-foot blind spot for ankle-level trousers without toe-web self-intersections;
`Ankle` retains the legacy ankle-capped collider bit-identically. Until `ftx-y2sp` (2026-12-25) both `Convex`
colliders dropped every triangle that reached across the cut instead of dividing it, which left a strip of
skin bare round each limb: up to 15 mm tall at the ankle and 8 mm at the wrist on eight children of
853–1239 mm. The vertices on the cut are synthetic, like the cap centres (`source_vertex` is `usize::MAX`). `displayed_triangle_limb_region` names
the exact displayed foot, hand or forearm crossed by a replay-contact triangle index. The pinned detailed face has
intersections even with correct upstream coordinates. This
clothing proxy preserves retained source vertices exactly and identifies synthetic cap centres;
consumers still require the strict full-surface intersection audit.
`clothing_collider` (`skin_folds.rs`) is what every drape, placement, knit drape, browser fold and fitted
study collides with: the `clothing_skin_with_limbs` surface, and where that posed surface crosses itself
(a baby's lips, an arm pressed into the chest) both sides give way until nothing crosses: per step every
crossing vertex moves 0.25 mm out of the skin it is under and half the way, at most 0.75 mm, toward the mean of its
neighbours. No vertex moves more than `MAX_FOLD_MOVE_M` (12 mm); a deeper overlap, or one not cleared in
`MAX_STEPS` steps, is returned unmoved for the audit to refuse. The bound comes from 39 posed bodies, average to
16 % broader, of which half needed 3 mm and nine in ten 7 mm (`ftx-r8cd`). A surface that does not cross itself is
returned bit for bit. `SkinMesh::folds` and `body_contact_proxy.skin_folds` record the crossing pairs, the
vertices moved, the largest move and the bones; `source_vertices_moved` is then true. The skin a drape draws
and is checked against takes the same moves (`displayed_skin`): against the unpressed skin, cloth in the opened
armpit would always cross one side of it (`ftx-jn89`). `ftx body` and every measurement keep the posed skin as
it is, and nothing here models flesh, pressure or comfort. Tests: `skin_folds::tests`
and `tests/drape_poses.rs::the_collider_presses_shallow_skin_folds_apart_from_baby_to_adult`.
`SkinMesh::audit_self_intersections`
evaluates exact `ftx_core::intersection::indexed_triangle_pair` crossings/contacts over a deterministic
median-split AABB BVH in lexicographic `(a, b)` face order within an explicit candidate-pair budget.
`SkinMesh::pose_geometry_against_rest` and `body_pose_geometry_json` report `rest_volume_m3`,
`posed_volume_m3`, `volume_change_fraction`, `lbs_volume_loss_advisory` (`|ΔV / V_rest| > 3 %`),
`posed_area_m2` and `SkinIntersectionAudit` for both the full `skin_mesh` and `clothing_skin` when limb
cap roots are present. `body_contact_proxy` (`SkinMesh::contact_proxy_basis_with_rest`) in drape,
qualification, browser fold and fitted-study reports records selected roots, synthetic cap count and
rest-to-posed volume change. Full measurement/display skin is retained. No hand,
foot, facial-contact, anatomical or real-fit qualification follows from these caps. The positive
and detailed-source negative are in `ftx-drape/tests/kat_fitted.rs`.
`examples/posed_skins.rs` writes the poses as OBJ for a look. On the admitted Anny 0.6.1 mesh
(`tests/independent_tape_qualification.rs`), `clothing_skin` is strictly intersection-free (`0` crossing
pairs, `|ΔV/V_rest| ≤ 1.59 %`) across `rest`, `drape` (`35°`), `standing` (`50°`), `arms_up` (`150°`),
`seated` up to `leg_fraction = 0.50`, and `squat` up to `0.50` (`2.5 y` toddler) or `0.25` (`30 y`
adult). Deeper LBS flexion (`adult` `squat 0.50`: `12` pairs, `−2.03 %`; `toddler`/`adult` `seated` and
`squat` `0.75–1.00`: `82–286` hip/knee crease pairs and `−2.64 %` to `−7.03 %` enclosed-volume loss)
triggers `lbs_volume_loss_advisory` beyond `3 %` and refuses direct contact-collider start admission
(`IntersectingStart`). Opt-in deterministic Dual-Quaternion Skinning (`SkinningMode::DualQuaternion`,
`AnnyModel::pose_dqs` / `pose_with_skinning`, plan §9.2; Kavan et al. 2008 DLB with largest-weight pivot
hemisphere alignment and Shepperd rotation-matrix quaternion extraction) leaves default `AnnyModel::pose`
bit-identical to upstream LBS (`8.82e-16 m`) while cutting full-bend enclosed-volume collapse 4.0×–7.3× on
both full `skin_mesh` (`toddler_2.5y` seated `−4.70 % → −0.64 %`, squat `−5.61 % → −0.83 %`; `adult_30y`
seated `−5.63 % → −1.42 %`, squat `−6.64 % → −1.68 %`) and `clothing_skin` (`toddler_2.5y` seated
`−4.91 % → −0.67 %`, squat `−5.83 % → −0.84 %`; `adult_30y` seated `−5.89 % → −1.49 %`, squat
`−6.91 % → −1.73 %`), keeping all four well below the `3 %` volume-loss advisory threshold in
`tests/drape_poses.rs::dqs_reduces_volume_collapse_on_deep_seated_and_squat_poses`. Soft-tissue crease
overlaps on full `90°–110°` bends remain genuinely present (`160–336` pairs) and still refuse direct
contact-start admission without anatomical crease correctives. Non-finite, zero, singular, reflected, or
non-rigid bone transforms and non-finite weights fail closed with `RefusalCode::NonFinite` rather than
silently fabricating a rotation. Exposed via opt-in `--skinning lbs|dqs` on `ftx body`, `ftx drape`,
`ftx round`, `ftx qualify`, and `ftx place`, via `skinning` on `ftx-scenario-body/1` (`BodyRequest`) and
`FoldSettings`, and via `#drapeSkinning` in both local browser workbenches (`web/index.html`,
`web/materials.html`).

**Frames and landmarks** (`BodyFrames`, definitions in the `landmarks.rs` table). On the posed body, in
mm: floor, waist (Anny's waist loop), crotch, chest (the armpit), across back, hip, knee, calf, ankle,
shoulder tip, side neck point, C7 and head top, with the reference's formulas where it derives one from
others (hip = crotch + 0.45 × (waist − crotch), calf = ankle + 0.6 × (knee − ankle), across back midway
between chest and shoulder); torso and independent right/left arm and leg frames in the reference's
convention (spec 04 §3.2); section radii from the vertices of each region (by dominant skinning bone).
The separate `head` frame retains the actual posed head bone's origin and local axes
(`up = +Y`, `front = +Z`, `lat = +X`). Its `crown` landmark is the greatest head-axis coordinate
of skin assigned by dominant weight to the head or its descendants, so a raised hand cannot supply
the crown. Missing head skin leaves this landmark unavailable without withdrawing torso/limb
readings. These source-frame and crown definitions support beanie initialization; they do not
replace the existing horizontal head tape or global `head_top` landmark, and make no independent
anatomical measurement or fit claim. Synthetic rotated-head and missing-skin controls are included
in `landmarks.rs`; runtime validation remains a separate result.

Explicit left panels use the actual left upper-arm bone, shoulder/wrist distance and upper-arm
radius. Left leg placement uses its own hip-to-ankle axis, ankle/calf/knee levels and left-leg/pelvis
vertices; shared torso levels retain their original definitions. Generated mirrored pattern
instances keep the reference's right-then-reflect convention. Independent synthetic asymmetric
joints and regions are exercised through actual `BodyFrames::new`, placement, wrap and roll in
the drape scene tests and `tests/independent_tape_qualification.rs` (zero-shared-code
`IndependentBodyFrames` + Dan Sunday winding + Jarvis-march 2D hull + polyline path oracle: all 21
analytic closed-form functionals within `1e-9 mm`, `BodyFrames` within `1.14e-13 mm`, and end-to-end
6-cohort × 21-functional readings within `2.27e-13 mm` on admitted Anny 0.6.1); these establish side
selection and geometric/numerical fidelity, not real-person anatomical or empirical fit accuracy. On
the 92 cm reference toddler fitted to stature only: waist 525 mm (taped 530), crotch 394 (372.5), knee
248 (231), chest 617 (the reference's formula on the tape gives 635); fitted to the tape, waist and
crotch land on the taped heights. Across `0.5–35 y` on the `35°` measurement pose, the `shoulder`
heuristic (`0.8 × r_arm` along `arm.up`) sits `+14.8` to `+42.7 mm` above `upperarm01.R`, while the
`chest` armpit heuristic (lowest `upperarm01/02` vertex within `|shoulder.x| + r_arm`) sits `66.2` to
`194.4 mm` below `upperarm01.R` (`85.0 mm` at `2.5 y`) and rises `+27.0 mm` when abducted from `35°`
to `50°` (`±5 mm` landmark shifts move `2.5 y` toddler `chest` `−4.09/+3.85 mm`, `waist` `+5.82/−5.31 mm`,
`knee` `−1.86/+1.39 mm`). Raising arms to `150°` inverts `shoulder` below `chest`, and `seated`/`squat`
drop torso levels `235–290 mm`: direct flat-to-3D `BodyFrames` wrap is therefore bounded to standing
A-poses (`35°`/`50°`), whereas `150°`/`seated`/`squat` must be reached by pose ramp or motion
continuation, and `tape_readings`/`fit_tape` is pinned to `Pose::drape()` (`35°`). Held-out `fit_tape`
cross-validation (`tests/independent_tape_qualification.rs`) reports synthetic 21-target recovery
separately from unmeasured `MODEL_FIT` extrapolation: fitting girths+stature holds out 9 lengths at
`4.23–6.87 mm` RMSE (`max 17.19 mm`); fitting lengths+stature holds out 11 girths at `7.35–10.20 mm`
RMSE (`3.98–5.21 mm` with `weight_kg` when global `weight` dominates, `8.85 mm` under localized
bust/hip/arm blendshapes); and fitting core trunk (`stature`/`chest`/`waist`/`hip`) against the external
92 cm public-prior chart leaves `24.24 mm` held-out RMSE (`max 69.90 mm`), confirming why `MODEL_FIT`
never satisfies measurement readiness.

**Data.** `tools/body-model/convert_anny.py` builds the model from the pinned package into a fresh cache,
checks the installed files against the wheel's RECORD and every array against spec 05 §8.1, and writes a
`.ftxbody` file (~152 MB, outside the repository; `FTX_ANNY_MODEL` or
`~/.cache/franken_textiles/anny-0.6.1-default.ftxbody`). The reader refuses a wrong magic, version,
dtype, shape, index range, bone order or (with `verify`) SHA-256. Blend shapes are CSR-sparse f64,
reconstructing the package's dense array exactly.
The loaded model caches which CSR rows contain exactly the identity vertex sequence. Those rows
traverse sums and deltas directly, preserving the same shape order and multiply/add operations;
all sparse, reordered and repeated-index rows retain the indexed path. The file format is unchanged.

**Accepted shared shapes.** `accepted_shape::prepare` is the common file-free
native/browser importer. It checks an ACCEPTED `ftx-body-fit/1` report against the
caller-supplied digest of the same array-verified pinned model, reconstructs the
named parameters, checks declared wearer age/sex, and recomputes MODEL_FIT tape
predictions at 35 degrees. Parameter bounds and coefficients compare by exact numeric
value, including when a browser serializes `1.0` as `1`. It retains source residuals, exact report/request
identities and signed comparisons with the supplied target sigma without refitting or inventing
uncertainty. A reused accepted shape has no new fitting weights or normalized fitting residuals.
Measurements must already be validated and fused by the caller. Missing anatomy
remains unavailable. Report consistency is not authenticity or real-person fit.

**Calibrated image correspondences.** `correspondence::CorrespondenceModel` is the shared
Anny evaluator behind native and portable multi-frame fitting. It checks the existing authored
configuration against the exact array-verified model, resolves explicit vertex/surface/bone targets,
and evaluates shared shape, independent root/joint poses and requested rest-body tape functionals.
An empty target map returns no synthetic points and retains ordinary surface evaluation. The
measurement boundary requires actual validated silhouette evidence before start authoring or
fitting without targets; this evaluator does not infer image evidence or admit tape-only fitting.
An empty `pose_parameters` array retains exactly the declared fixed root transform and joint angles
in every frame. It adds no free nuisance control or inferred pose; fixed placement must be justified
by the caller. Shape-only fitting uses the same model evaluation and source identity as articulated
fitting, including nonzero root rotations and joint angles.
Surface points interpolate the individually skinned triangle vertices; skeleton endpoints use the
same posed rig. The sparse target path and complete-mesh export checks retain identical arithmetic.
`posed_with_points` evaluates one full requested pose and derives all ordered correspondences
from those same vertices and rig transforms. Initialization inspection shares the cached rest
shape but does not evaluate independent tape functionals; unavailable tape anatomy cannot hide
otherwise usable initial geometry. The fitter's measurement, sparse-point and ordinary posed
paths keep their existing requested-tape admission.
`target_preview` supplies the native and portable anatomical pickers with the same unfitted
rest geometry at the declared free-shape bound midpoints. It retains original mesh topology,
named rest-bone endpoints, fixed shape and explicit preview metadata. Nonempty finite geometry
is required, bounded to 100,000 vertices, 200,000 triangles and 1,024 bones. This inspection
does not evaluate tape functionals or change the authored configuration; target application
still uses ordinary correspondence validation.
The module has no camera, fitting solver, filesystem or measurement-crate dependency. Native and
portable adapters implement the existing `ftx-measure::body_fit::BodyModel` trait; that engine retains
all observability, multistart, held-out and work-budget gates. Configurations do not establish
anatomical correctness, calibrated scale, uncertainty, measured dimensions or physical fit.

`partial_tape_readings` retains each independently available positive finite reading in
`TAPE_FIELDS` order. A missing neck, shoulder or limb section cannot erase valid torso
circumferences, heights or stature. A failed dependency still withdraws every reading that
needs it; no inferred value replaces the missing section. Accepted-shape diagnostics identify
partial coverage and its exact unavailable fields, and material-study flat validation consumes
the same surviving MODEL_FIT values and signed residuals. The complete-only `tape_readings`
API still requires all 21 readings. The tape optimizer requires only the supplied targets,
the always-fitted stature and known weight. A missing requested reading refuses the start;
finite-difference probes and trial steps that lose a requested reading are inadmissible.
Unrequested sections never block a fit or become invented values. `TapeFit.readings` retains
each independently available prediction as an option; native, portable and study reports
identify partial coverage and the exact unavailable fields. Native MODEL_FIT records contain
only available predictions. Square-frustum, analytic-optimizer and articulated-prism workflow
regressions cover these boundaries; they do not establish new anatomical validity, uncertainty
or measurement readiness.

Tape fitting retains model, pose and frame admission on every evaluation while computing only
the requested tape functionals and their shared geometry dependencies. Landmark-only targets
need no surface slicing; a waist target needs no limb, neck, head or longitudinal tape scans.
All final independently available tape diagnostics are evaluated once at the fitted parameters.
Photo fitting uses the same demand-driven authority for its explicitly requested independent
tape constraints, preserving their authored order, cache behavior and missing-target refusals.
Neither path changes the requested functionals, fit objective, uncertainty weights or acceptance
thresholds; complete-diagnostic callers retain all 21 readings.

**Units and frames.** Metres, +Z up, the body faces −Y, +X is the body's left. Rest bodies sit in the
template frame (soles near z = −0.82 m); posed bodies are root-relative. Nothing is grounded here.

**Parameters.** gender 0 = male, 1 = female. Age is morphological (−1/3 newborn anchor … 1), not years:
use `age_parameter_for_years`. Out-of-range phenotype values clamp; local changes extrapolate linearly
beyond ±1 and are absolute offsets authored on the adult mesh (spec 05 §3). Batch size 1.

**Oracle and fixtures.** `tests/fixtures/oracle/body/anny-0.6.1-reference.json` (16 cases from
`tools/body-model/capture_anny_reference.py`: newborn anchor, birth, 1 y, toddler, 6 y, 12 y, adults,
extremes, out-of-range, local changes beyond ±1, two poses). `tests/anny_parity.rs` compares selected
vertices, bounding boxes, checksums, bone frames and poses, coefficients and anthropometry (1e-9 m and
1e-10 relative; measured 1.05e-14 m and 1.1e-13), and re-hashes every loaded array to the package's bytes.
`tests/fixtures/oracle/body/anny-0.6.1-poses.json` (10 cases from `tools/body-model/capture_anny_poses.py`,
which implements the pose definition again in NumPy and runs the package with it): `tests/drape_poses.rs`
compares joint axes, angles and local rotation vectors (worst 6.0e-15), posed vertices (8.8e-16 m),
checksums, and the skin shell's counts, vertex order, volume and area (5.7e-14 relative).
These tests are `#[ignore]`d without the converted model; run them with `--include-ignored`.

**Determinism class.** Fixed-order f64 arithmetic with `ftx-core::det` trig: bit-identical across targets. With the
`parallel` feature (`ftx-vv3k`; the published binaries and the threaded browser engine) `fit_tape` evaluates the
bodies of one iteration on rayon's pool and reads them in the serial order: the same bits, and the same refusal, on
any number of threads. The calling thread keeps its last fit in memory and answers the same request (model contents,
wearer, targets, pose) from it: a round drafted on the body, checked and draped fits once.
The stored bone-roll matrices are the package's float32 values (not exactly orthonormal); the rigid
inverse uses their transpose, as the package does.

**Error model.** `Refusal`: `io` (file), `invalid_document` (malformed or inconsistent data, a missing
bone or local change), `non_finite` (a parameter, delta, vertex or derived skin area/volume), `out_of_range` (wrong vector lengths,
an abduction outside 0–180°, a ramp outside 0–1, a negative nappy), `degenerate_geometry` (an open,
non-manifold or inconsistently wound skin, a degenerate triangle), `inward_wound` (negative volume).
Finite vertices can still overflow geometry arithmetic; skin admission refuses non-finite derived
metrics rather than publishing an unusable volume or area. This adds no coordinate clamp.

**No claims.** Fit quality against real people (gate G1 on held-out measurements; the fit reaches the
targets, which says nothing about whether the shape between them is the wearer's); the WHO-calibrated
age prior of plan §9.4 (the priors here are the population middle); the shape distribution's
weight and muscle priors (spec 05 §9.11); anything about the SMPL family or the `rig="anny"` preset.
Poses are plain linear blend skinning without correctives: seated and squat bodies show webbing at the
crotch and lose 4–6 % of their volume (2.5-year-old: −4.4 % seated, −5.4 % squat); `pose_geometry`
and `body_contact_proxy` report that volume change and exact surface self-intersection counts, and
drape consumers still refuse self-intersecting posed colliders (`IntersectingStart`), without claiming
soft-tissue volume conservation or anatomical crease fidelity. Independent plane-mesh slicing,
signed-angle winding and Jarvis-march convex-hull cross-checks in `tests/independent_tape_qualification.rs`
verify all 21 `TAPE_FIELDS` functionals geometrically without establishing real-person anatomical accuracy.
The nappy is a shape proxy, not a garment. Landmarks are heuristics
on the body (see above), not measurements.

## Open anatomical shells for knit shaping (`FTX-K12`)

`knit_shell::build_ease_shell_from_mesh` clips triangles at the two requested horizontal planes,
reuses shared edge/plane intersections, and returns an uncapped connected annulus. Boundary rings
must lie on the cut planes, have consistent outward winding and pass vertex-link, connectivity,
Euler and the existing bounded exact surface-intersection checks. Requested signed normal offsets
are preserved; impossible offsets and nonnegative ease below the declared minimum refuse. Cut-plane
vertices keep their exact heights after offsetting. No requested ease is silently shortened.

`AnnyAnatomicalShell` consumes the original `AnnyModel` and matching `PosedBody` before collider
trim caps. It extracts a full upper body (waist hem, neck, both wrist cuffs), an independently posed
left/right sleeve (armhole and cuff), a torso with both armholes, or a full lower body (waist and
both ankle cuffs). The source ordered waist loop
defines its section plane and interior witness; neck and wrist sections use the actual posed joint
heads and axes. Armholes follow the zero contour of normalized arm-subtree influence minus all
other influence. This is explicit rig segmentation, not an independently measured garment armhole.
`full_lower_body` retains the pelvis below the same source waist plane and selects each ankle
section using its own posed `lowerleg01`-to-`foot` axis and interior foot-joint witness. Its two
cuffs are start rings and the waist is the end ring. Regional ease interpolates the source leg
subtree weights, without requiring arm bones or discarding a bent leg when an unrelated cut
plane crosses it. The synthetic trouser regression checks distinct oblique ankle sections
against analytic perimeters, rigid rotation, missing source bones and invalid joint witnesses.
This produces an anatomical shaping target; the annular-only AutoKnit path still refuses its
branched topology, and neither public Anny asset nor physical trouser qualification is claimed.
Every cut conformingly splits source triangles, identifies one closed section and removes only its
opposite connected component. A plane may cross another limb without cropping that limb. The
explicit `AnatomicalShellSpec` API accepts genuine caller-owned planes or source segmentation fields
and preserves their named-opening provenance through later cuts. It refuses ambiguous witnesses,
nonseparating cuts, missing/intersected openings, inconsistent winding, nonmanifold vertex links,
handles and exact surface intersections. Full-upper-body regional ease interpolates the original
arm influence weights; requested displacement and planar openings are preserved, with the existing
conservative inward-offset admission and global exact audit before and after offset.

`AnnyKnitShell` retains the older generic tube/already segmented torso API; requests requiring the
source rig direct callers to `AnnyAnatomicalShell`. Absent landmarks never become guessed wearer
dimensions. The declared minimum bounds the requested normal displacement, not the closest
distance to the body or physical cloth clearance. Synthetic tests in
`knit_shell::tests` check off-grid cut area/perimeters, translation, shared vertices, removed caps,
signed offsets, both boundaries and invalid topology. These are geometric checks, not garment-fit or
physical knitting qualification. `knit_shell::anatomical::tests` independently checks a closed branched
skin with cuffs below the waist, exact analytic oblique-section perimeters, source-field sleeve
separation, named-opening loss, actual model/pose data plumbing and rigid axis rotation. No public
Anny asset qualification, real-person anatomical accuracy or physical garment evidence is inferred
from those synthetic fixtures.

The shared `AnatomicalShellRequest` consumes explicit `vertices_m`, `triangles`, `spec` and optional
`expected_body_mesh_sha256`. It recomputes the canonical finite source-mesh hash instead of trusting
a supplied identity. Native and portable JSON use the same 16 MiB request and 32 MiB output bounds.
`build_accepted_anatomical_shell` reuses the existing accepted Anny-shape admission and poses that
shape without tape refitting; callers hash and array-verify the actual model bytes. Named pose,
skinning and optional thumb choices remain explicit in its request.

`ftx knit shell --input SOURCE.json --out NEW_DIR` writes the uncapped shell JSON/OBJ and the exact
source. The accepted-body route takes `--body-fit ACCEPTED.json --model FILE --region
full_upper_body --ease EASE.json`, with optional `--pose`, `--skinning` and `--thumb-pose`.
Portable `ftx_wasm::knit_shell::{knit_shell_json, knit_anny_shell_json}` exposes those same two paths.
The native/portable workflow regressions check exact explicit-source output, consumed-geometry
identity, stale-input refusal, preserved source bytes and refusal to overwrite an earlier result.
