# ftx-measure

Measurement evidence in millimetres (degrees only for angle names), per spec 02 Part A.
No image decoding, retained personal data, body-model dependency, I/O or runtime Python. Catalogue and chart
constants come from the specification, not a new oracle. Records retain provenance,
definition and one-sigma uncertainty. Repeats of the same method are correlated: they never
reduce uncertainty. Incompatible definitions are excluded, not silently fused. Disagreement
above z=3 requires remeasurement; a chart cannot override out-of-bounds evidence.

The library exposes the 35-item catalogue, record validation/unit parsing, normalization,
public-data priors, single-measurement and whole-document fusion, the explicitly fictional
reference wearer, and garment-specific readiness. Built-in priors cover 800–1280 mm stature, and
wearers of 18 years or more through `size_chart` (`ftx-o600`, spec 02 A.4.5): per-sex fits on stature
and weight over the public ANSUR II survey, soldiers of 17 to 58, for 20 of the 35 names. They are
`CHART_PRIOR` records and never satisfy the gate. A taped `inseam` also serves `crotch_height` when
that has no evidence of its own (`ftx-ztpt`, A.6.4), and a taped `outseam` serves `waist_height` less
the chart's 10 mm, with 10 mm more σ (`ftx-9129`).
Outside both, whole-file fusion retains measured evidence and supplied priors and
reports the absent chart bounds. Disabling automatic priors does not disable sanity bounds
or discard supplied evidence. A numeric wearer.stature_mm is retained as evidence even
without an age/automatic stature prior. Original records are not changed, and a stored fused
cache is always recomputed. A file with `"chart_priors": false` keeps its own values: every command
and page then fuses it without the built-in priors (`ftx-53sy`), for a known form whose values are
all given. Merging files keeps that choice if either made it.

Native `fusion-positive-sigma` exception: fused and source-entry uncertainties retain their actual
positive value when ordinary display rounding (0.1 mm or 0.01 degree) would produce zero. Otherwise
reference rounding is unchanged. This preserves valid evidence for downstream positive-sigma
admission without inventing a minimum uncertainty or changing original records and fusion weights.
`tests/evidence.rs` covers whole-document replay, source entries and independent-source fusion.

Readiness checks bodices, set-in sleeves, trousers, gathered trousers and hats, including
pass-over, closed-cuff, nappy and elastic-waist options. Missing, conflicting, prior-only and
overly uncertain required evidence blocks readiness; optional evidence yields advisories.
A used direct source can qualify as OK_TAPE_LIMITED up to twice the target sigma. Reference
wearers are READY_REFERENCE, never ordinary READY, and keep the real-wearer measurement
requests in for_real_child. The caller supplies an ISO as_of date: no hidden system clock.
Staleness after 42 days is advisory, not a fit claim. blocking contains measurement names;
remeasure_request contains actionable instructions.

Native readiness exception: required items with primary or used-source `MODEL_FIT` provenance
block regardless of the supplied sigma; optional items remain advisory. Mixed measured/model
fusion cannot borrow a model's precision to qualify. Excluded model records do not affect the
gate. Fusion and retained predictions are unchanged, and reference wearers keep the explicitly
fictional READY_REFERENCE classification. This closes a reproduced capture-to-round case where
1 mm synthetic model weights incorrectly produced READY; it is not a new uncertainty model.

Tests pin every value/sigma/bound/method in spec 02 D.2, all five D.6 size columns, D.5 fusion
and readiness examples, garment options, staleness boundaries and invalid inputs. Oracle parity:
`tests/fixtures/oracle/measure/` (`tools/oracle/capture_measurements.py`, compared in
`ftx-conformance/tests/measurements.rs`) holds the reference's own outputs for priors across
statures, ages and sexes, the CDC table, reference wearers, fusion of synthetic evidence, the
schema checks and 284 readiness cases; all match key for key (numbers within 1e-9) except the
wearer-block stature kept as evidence above, a recorded parity exception. Fused `notes` are
lists and chart-prior sources carry the prior's note, as in the reference. None of this is a
real-wearer fit claim.
Coordinate-based photo measurement is available in `photo` (spec 02 A.10–12; boundary below).
Automatic sheet detection remains separate work. JSON maps are sorted;
numerical reductions use input order; formatting uses ftx-core's Python rounding. Invalid or
non-finite inputs get typed refusals.

**Photo coordinate boundary.** `photo::analyze_reference` reads `ftx-photo-reference/1`:
`reference: plain_sheet`, `paper: letter|a4|auto`, `image_size_px: [width,height]`, four
`corners_px` clockwise on screen, optional `corner_sigma_px` (default 3) and `image` label.
These are full-resolution EXIF-oriented coordinates, supplied by the caller; the library does
not read, orient, detect or verify the image. It enforces convexity and the spec's rectangle
check, refusing to calibrate wrong/ambiguous paper. A rejected scale has `ok: false` and no
usable matrix. Manual coordinates cannot prove that the object actually is the named paper.

`photo::measure_photo` maps pairs to distances/angles, with Jacobian click uncertainty, depth
uncertainty and sheet-level uncertainty for angles, producing only PHOTO_ESTIMATED records.
Its manual-corner bootstrap perturbs each coordinate by the declared sigma and each sheet
side by 0.5 mm (rather than resampling detected edge pixels). SplitMix64/Box–Muller is seeded,
clock-free and deliberately not NumPy-stream parity. Bootstrap draws are bounded to 20–2000;
fewer than 80% usable draws, rank loss, projective horizons and malformed inputs are refusals,
not zero-sigma/partial results. The unrounded matrix is retained for calculations.

Known-answer tests recover spec D.7 exact-camera residuals/focal search and analytic distances,
angles and uncertainty terms. No automatic detector, image-oracle or real-wearer fit claim.

**Detected ChArUco dictionaries.** The native detector and camera-image admission use the same
OpenCV 4.13.0 captured prefixes as the sheet renderer, through `ftx_core::aruco`: all 27 names and
aliases, with 50 codes for the 4x4 family and 28 for each other family. Unsupported names and
boards beyond a captured prefix refuse; these are not complete upstream dictionaries. Sampling
uses the declared 4–7 data bits and one-cell border. At most one border cell and two weak data
cells are tolerated before the unchanged one-bit/runner-up correction rule. Defaults retain their
arithmetic/order. Receipts retain the declared dictionary. Existing pixel, corner, source, held-out
and uncertainty limits remain; synthetic detection is not physical camera or anatomical accuracy.

**Imported ChArUco.** The same input schema accepts `reference: charuco`, board dimensions
(`squares_x`, `squares_y`, `square_mm`, optional `origin_mm`) and identified image corners
`corners: [{id, point_px}]`. IDs are row-major internal corners. Fixed-seed RANSAC (512 trials,
2 mm threshold) followed by normalized algebraic least squares requires six consistent
inliers; reports retain excluded IDs and residuals. Detector ordering cannot alter results.
Bootstrap resamples only inliers and requires six unique points per draw; the 80% usable-draw
gate can refuse a sparse board despite successful calibration. At least twelve well-spread
corners are recommended. Duplicate/invalid IDs, excessive input, invalid coordinates and
unstable consensus are explicit errors. Blur, if supplied, is external metadata, not a
computed image diagnostic. No claim of OpenCV RANSAC/noisy-fit or NumPy RNG parity.
Runnable CLI and input examples are in `docs/photo-measurement.md`.

**Portable camera acquisition.** `photo::calibration_images::Acquisition` shares the native
manifest, board, capture and predeclared FIT/held-out admission with file-free callers. It freezes
the original manifest and sheet before detection, admits exactly one decoded image at a time in
canonical frame order, rejects duplicate decoded pixels before detection and retains every identified
corner without photo-scale RANSAC or fitted-lens redetection. Failed additions commit no state;
incomplete batches cannot calibrate. The existing 32-image, 16-million-pixel/image, 128-million-pixel
batch and 16-MiB JSON bounds apply. Receipts preserve original text hashes, capture labels and
partitions, detector identity and decoded/encoded hashes without retaining pixels.
`intrinsics::calibrate_document` supplies the common coordinate/noise source envelope around the
unchanged calibration and covariance engines. Tests cover partition/order invariance, raw Brown
admission, transactional acquisition and exact native/portable source replay. Synthetic raster
calibration in `ftx-wasm/tests/photo.rs` establishes software behavior, not empirical camera,
reference print-scale, lens-setting or wearer-fit accuracy.

**Conditional intrinsic covariance.** Opt-in Brown `corner_noise` declares independent isotropic
per-coordinate pixel noise and its evidence, never derived from residual RMS. The undamped
full fit-only Jacobian yields a nine-parameter covariance after marginalizing fitted poses;
every existing rank/held-out gate still applies. `PhotoScale::with_lens_uncertainty` requires
the identical lens and explicit independent-acquisition evidence. It propagates correlated
lens modes through refits of the same original inlier pixels, adds a separate intrinsic sigma
term, and retains the assumptions. No print/flatness error, lens drift, empirical calibration,
joint acquisition noise, nonlinear confidence region or general cross-record covariance claim.
Tests in `camera_brown` and `photo_lens` include independent pixel-difference/SVD marginalization, 80 independent
noisy refits, held-out independence, parameter correlations, pinhole-gauge cancellation and
horizontal-angle derivatives. The image-to-measurement CLI test includes recomputation, tamper
refusal, explicit independence and decoded-pixel acquisition-reuse rejection.

**Section girths** (spec 02 A.5). `girth_from_section` applies the documented uncertain
chest/waist/hip shape factors to the Ramanujan ellipse perimeter, propagating width, depth
and shape-factor uncertainty separately. Clothing offsets and calibrated k ratios are
explicit. `calibrate_k` estimates a coefficient from a tape girth; it is not another girth
observation. Published D.5 values and prior-section round trips are covered by direct tests.
The native `section-positive-precision` exception retains a positive section length, coefficient
or uncertainty when its prescribed decimal rounding would produce zero. This includes component
sigmas and returned calibration ratios, so record construction and coefficient reuse preserve
admitted evidence. Ordinary nonzero rounding is unchanged, including the rounded perimeter and
sigma consumed by calibration. True zero uncertainty stays zero and cannot become a measurement
record; no minimum sigma is invented. Independent circle derivatives, tape/section propagation,
calibration reuse and photo-document fusion are covered in `tests/section.rs`.
`section_measurement` constructs the ordinary PHOTO_ESTIMATED document for numeric and photo
callers. `photo_section` accepts exact width/depth measurement texts and strict options, recomputes
fusion from original records, and requires every used dimension source to be PHOTO_ESTIMATED with
no REMEASURE conflict. It does not relabel charts or model predictions as photo evidence. An empty
depth text reuses a combined document; separate files require explicit same-wearer confirmation,
and contradictory non-null wearer metadata or reference-wearer evidence still refuses. Source
documents total at most 16 MiB / 4096 records; options at most 256 KiB. Results retain exact source
and option texts with hashes, the selected fused dimensions, and the oldest known source date
(unknown if either is unknown). Calibration returns coefficients and retained evidence, never
another measurement record. The CLI's `--from`, optional `--depth-from` and `--same-wearer` route
uses this same authority. Shared files or model calibration do not establish independent evidence,
camera accuracy, anatomy, measurement readiness or garment fit. See `docs/section-girth.md` for
commands and independence limits.

**Calibrated sheet poses (FTX-20).** The shared `camera::Camera` (also exported as
`photo::Camera`) supports `from_sheet` and `project_with_jacobian`. Sheet pose recovery uses
known intrinsics and metric `(x,z)` points on the common stationary plane `y=0`; it rejects
non-rigid homographies and residuals above 3 px. Metres and z-up world coordinates are distinct
from x-right/y-down/z-forward camera coordinates. Projection derivatives follow the shared
Brown–Conrady calibration and its certified lens domain. Exact synthetic pose/scale recovery,
off-plane held-out projection and analytic-Jacobian finite differences are tested in
`photo::camera::tests`. This is an algebraic calibrated-pose slice, not unknown-focal
calibration, image detection, noisy-PnP parity, bundle adjustment or a real-wearer fit claim.

**Supported image rectification.** `camera::rectification::Rectification` maps an already-oriented
Brown-camera BGR raster to a cropped pinhole image. It retains the original focal lengths and
certified lens radius, shifts the principal point by the crop origin and clears only the Brown
coefficients. The largest supported rectangle of the original-sized virtual grid is selected in
linear pixel work with linear row storage; ties prefer the topmost, leftmost, then widest crop.
Every output sample has an in-image bilinear footprint; no padding, coordinate clamping or lens
extrapolation fills missing support. Identity lenses copy retained bytes exactly. Inputs are
limited to 16 million pixels, output is at least 2 by 2, and arbitrary point transforms check
their own continuous support. Camera extrinsics, calibration acceptance and image encoding belong
to the caller. Independent polynomial/ramp checks, a known radial crop and exhaustive small-mask
rectangle comparisons cover the numerical mapping; this does not establish physical accuracy.

**Calibrated 3D geometry** (plan §10.2, FTX-20). `camera` provides oriented-image intrinsics,
polynomial Brown distortion and bounded certified inversion; rotations must be right-handed
and orthonormal. Its 3D coordinates are metres, z up, unlike the millimetre evidence records.
`triangulate::triangulate` consumes `ftx-triangulation-input/1`: calibrated cameras in one
metric frame, unique decoded stream/timestamp identities, explicit fit/held-out assignments,
and a caller-reviewed still-window or synchronized-capture assertion. It does not detect
stillness, synchronize clocks or establish calibration/scale accuracy itself.

Ray-distance initialization uses the existing SVD with origin/baseline normalization
and canonical frame ordering. Bounded Gauss–Newton then minimizes equal-weight fit-view pixel
residuals using analytic projection derivatives, fixed cameras and strict objective descent.
Nonconvergence publishes no point; initial/final cost and convergence diagnostics are retained.
Closed-form unequal-focal stereo, noisy distorted-camera stationarity, metric-frame invariance
and held-out independence are covered by `tests/pixel_refinement.rs`.
Fit geometry must have at least 3-degree acute parallax before
and after solving. Every fit and held-out view must project in front of its camera, inside its
lens domain and within 3 pixels. Held-out views never fit or rescue weak geometry. Weak,
inconsistent or behind-camera geometry publishes diagnostics with no usable point; malformed
inputs produce typed refusals. Reports retain the full input receipt and distinguish fitted
from held-out errors. No measurement sigma, fused record, READY status or body-fit claim is
created. See `docs/triangulation.md` for the CLI, schema and remaining FTX-20 work.

`triangulate::uncertainty::triangulate_with_lens_noise` propagates the full correlated
Brown-lens covariance through that same estimator. An explicit
`ftx-triangulation-lens-noise/1` request partitions every FIT frame into at most eight
independent lens groups. Each group retains a complete accepted calibration report, which
the existing calibration authority recomputes before matching its exact intrinsics and
certified domain. Shared-lens views vary together along each covariance mode; CHECK views
never enter the derivatives. Complete frame assignment, unique lens identities and disjoint
calibration/measurement fitting observations are required, with caller-supplied independence
evidence. Canonical source identities and per-group contributions remain inspectable.
Checked finite differences at two step sizes return either a complete conditional covariance
or UNAVAILABLE with null covariance; they never change the original geometry or its gates.
Camera centers, rotations, scale and capture assumptions stay fixed. Camera-pose uncertainty,
lens/pose correlation, motion, systematic error and physical accuracy remain unqualified.
Native and portable consumers can retain both click and lens components without reporting
their sum as total measurement uncertainty.

Opt-in lens-noise `/2` adds exact original `ftx-sheet-pose/1` reports for every FIT frame.
The ordinary sheet authority replays source/held-out admission and exact camera identity;
all frames share one stationary reference ID and each lens group's image size/rotation.
Each correlated lens mode refits its sheet cameras before the existing estimator, preserving
the direct lens and induced-pose dependence. Legacy `/1` serialization and results stay fixed.
The native optional `intrinsics_source` annotation is admitted only after replaying its
calibration input and checking lens/settings. In lens `/2`, that canonical calibration input must
also match the assigned group's original acquisition; equal numeric intrinsics alone are insufficient.
Original-byte hashes remain retained provenance.

`triangulate_with_sheet_noise` separately propagates declared independent isotropic FIT
sheet-corner errors with fixed intrinsics/metric coordinates. Complete frame sources, positive
finite sigmas up to 1000 px, explicit independence evidence, 16 MiB input and aggregate limits
of 256 FIT/1024 retained sheet points bound admission and work. CHECK points never enter
derivatives. Original corner indices, per-frame Jacobians/covariances and source identities
remain inspectable. Both engines use fixed metric normalization, checked differential steps
and transactional complete-or-unavailable covariance, leaving original geometry/gates unchanged.
Analytic stereo and focal/principal-point answers, frame/scale invariance, source refusal and
native/portable replay cover software behavior. Sheet pixels (lens term), intrinsics (sheet
term), metric reference, capture assumptions and independent empirical accuracy retain their
separate scope; no total uncertainty, readiness, body measurement or fit claim is introduced.

**Common reference-scale precision.** `triangulate_with_reference_scale_noise` admits one explicit
positive fractional sigma bound to the exact original stationary-sheet reports for every FIT frame.
Complete source replay fixes the original sheet zero; the shared Jacobian is the accepted point,
and covariance is the outer product of sigma times that point. Cross terms remain and added views
do not average away the common mode. Source-pose lens and sheet-corner requests must use identical
complete acquisitions. Rejected geometry or nonrepresentable covariance publishes no partial
precision, while the original geometry remains unchanged. Native/portable/browser consumers expose
this separate component and retain exact replay inputs. Tests: `sheet_triangulation`,
`triangulation_workflow` and `check_photo_frontend.cjs`; no total uncertainty, anisotropic print/warp
model, independent capture qualification, fused evidence or body/garment fit is established.

**Source-bound straight distances.** `triangulate::distance::run` consumes exactly two named
original triangulation inputs in one identical metric, capture, camera and FIT/CHECK cohort.
It preserves each endpoint's original estimator and gates, publishes a positive finite Euclidean
distance only when both endpoints pass, and retains complete source input and its canonical hash.
The 16 MiB complete-request budget and existing per-estimator limits bound retained data and work.

Optional endpoint-click models require an explicit cross-endpoint independence declaration. One
shared lens, sheet-corner or scale input is replayed against both endpoints; source identities and
correlated mode responses are paired before reducing the length Jacobian. Shared translations cancel,
and common fractional scale gives distance times sigma without origin or view-count dependence.
Unavailable conditional precision remains null beside accepted geometry; genuine zero cancellation
stays available. Components are separate and never establish total error, anatomical correspondence,
a surface/tape measurement, fused evidence, readiness or physical fit. Native/portable workflow
tests and module known answers cover this consumer; see `docs/triangulation.md`.

**Anchored joint bundle refinement (FTX-20).** `bundle::adjust` jointly refines all camera
extrinsics and free landmark positions against sigma-weighted fit pixel residuals. Fixed
metric controls define the gauge and absolute scale; intrinsics and lens distortion remain
fixed. This initial slice requires at least four distinct fit controls per camera, 2–8 cameras,
1–32 free landmarks and at most 2048 observations. It is for a caller-reviewed still window
or synchronized acquisition of stationary landmarks, not a moving child's cross-frame shape.

Assembly is canonical and uses analytic pose/point derivatives, a normalized metric frame,
column-scaled dense Levenberg–Marquardt and strict objective descent. An undamped normalized
Hessian Cholesky-pivot check (floor 1e-10) rejects rank loss or severe ill-conditioning before
damping; this is a conservative numerical gate, not a statistical observability certificate.
Held-out observations never enter assembly, convergence or rank checks. Both observed and
reconstructed free-point parallax must reach 3 degrees after refinement, and every observation
must project within its lens domain and 3 pixels, regardless of sigma. Budget stops, rank loss,
nonconvergence and failed held-out checks publish diagnostics but no optimized geometry.

Synthetic tests cover joint metric recovery, nine-coordinate derivative differences, noisy
overdetermined fitting, fixed intrinsics, held-out independence, gauge/order invariance,
collinear controls, missing fit information, strict schemas and budget-stop atomicity.
No external numerical dependency. No estimated reference-scale parameter, joint intrinsic
calibration, covariance, global-minimum guarantee, body fit or real-wearer accuracy claim.

**Body-fit initialization preparation.** `body_fit::prepare_input` exposes the fitter's existing
canonical input admission without running a model or optimization. It orders frames and their
corresponding poses together, checks observations and parameter bounds, and requires the same
2–4 distinct strictly interior starts. The ordinary fitter uses this same function. Native
pre-fit visualization can therefore inspect exact declared starts without duplicating validation
or claiming observability, convergence or acceptance.
One to twelve shared shape controls can be fitted with zero to eighteen per-frame pose controls.
With zero pose controls, each start still binds one empty pose vector to every original frame;
starts must differ in shared shape. The same undamped rank, strict-bound, held-out, multistart and
global work-budget checks apply. Reports retain empty pose/spread vectors and explicitly disclose
that fixed pose and placement are caller assumptions, not recovered values.
An optional per-frame `fixed_pose: {values, evidence}` fixes a nonempty named subset of the
declared pose controls to finite strictly interior values. Complete starts must retain those
values exactly. Only free coordinates enter differentiation, rank, optimization and the
128-variable budget; complete physical pose vectors and zero constrained spread remain in
reports. Distinct frames can therefore retain distinct known poses, including CHECK-only
frames whose every pose coordinate is fixed. Held-out evidence still cannot identify free
coordinates or change the fitted trajectory. Zero constrained spread is not an uncertainty
estimate. Native/portable frame review rejects altered fixed values and constrained spreads.
`prepare_start_authoring` uses that same admission with a zero-start minimum so an operator can
begin with an empty or one-start draft. The four-start cap, validation of every supplied start,
identity association, bounds and distinctness remain unchanged. It supplies no initialization
values and cannot make a draft admissible to `fit_body`.
Both preparation paths permit an empty anatomical-target layout only when at least one frame
contains a validated silhouette with foreground. No unused target or landmark observation is
synthesized. CHECK-only silhouettes remain independent checks; FIT evidence must still identify
every free parameter through the undamped rank gate. A first capture draft may lack both targets
and contours, but starts and fitting refuse that state even if it contains FIT tape measurements.
`preview_keypoints` retains each original observation, FIT/CHECK role and sigma alongside the
declared model point, projected pixel and raw residual when available. Model and camera refusals
remain per-observation diagnostics; a large initialization residual is not an acceptance refusal.
Native and portable start reviews share this kernel. The accepted `review_keypoints` gate is
unchanged, and preview diagnostics supply no additional fitting evidence.
`prepare_capture_authoring` also permits an empty model-target map for a first capture draft.
It retains the ordinary frame/camera, evidence, parameter-domain, measurement and aggregate-variable
checks. Unknown observations still refuse, and neither this draft helper nor empty starts changes
ordinary fitting admission. The native first-capture constructor uses it before publication.

**Capture image identities.** Optional `CaptureImage` records bind every prepared observation
frame exactly once by its full `FrameId`, original encoded SHA-256, stored pixel dimensions and
already-applied rotation. `validate_capture_images` rejects incomplete, duplicate or mismatched
bindings; `capture_images_from_receipt` extracts the same records from native capture receipts.
Only display basenames are retained, and they never authorize file access. These records preserve
local inspection through prepared-input and initialization handoffs; they add no fitting evidence or acceptance claim.

**Sampled body silhouettes (FTX-21).** Optional frame silhouettes participate in the shared
shape/per-frame pose fitter through `BodyModel::surface`. Fixed horizontal/vertical lines stay
in the calibrated camera's original oriented pixels. Zero-distortion triangle unions retain
their existing arithmetic and output; Brown lenses use bounded polynomial edge crossings and
positive winding to preserve gaps, overlapping surfaces and curved boundaries without image
resampling or straight-chord substitution. Observed Brown foreground endpoints must invert in
the existing certified lens disk; empty lines invent no foreground point.

Brown comparisons and fit checks retain an optional `prediction_error_bound_px`, a per-endpoint
crossing enclosure conditional on the prepared normalized pinhole vertices. Their existing
3-pixel gate includes this numerical bound conservatively; it is neither camera/calibration
uncertainty nor a bound on aggregate coverage-length error. Unresolved orientation, crossing
order, precision or deterministic work limits refuse without partial coverage. Fit-only residuals,
multistart, rank and held-out rules remain unchanged. Binary-mask sampling keeps half-pixel
boundaries and refuses clipping, soft evidence and excess components. No full-mask, segmentation
accuracy, covariance or real-wearer fit claim. See `BODY_FIT.md` and
`docs/multi-frame-body-fit.md` for exact input conventions, limits and failure behavior.

**Still-window candidates (FTX-20).** `still::assess_still_window` checks one 4–64-frame,
one-stream interval with calibrated cameras in a common stationary-reference frame and the same
named sparse landmarks in every frame. At least three fit landmarks are required. Each landmark is
triangulated independently in the early and late temporal halves and over the complete interval;
each subset needs at least 3-degree parallax and at most 3 px reprojection error. The early/late
metric displacement must stay within a caller-supplied positive threshold (at most 100 mm). Held-out
landmarks never rescue fit evidence and independently reject the candidate. Weak parallax is
UNOBSERVABLE, not evidence of stillness. No outlier is trimmed. A `STILL_CANDIDATE` remains only a
filter for explicit human review: it does not create `triangulate::Capture::StillWindow`, prove that
untracked anatomy was still, or establish camera/scale accuracy. See `docs/still-window.md`.
