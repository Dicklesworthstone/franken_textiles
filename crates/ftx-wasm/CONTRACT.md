# ftx-wasm

**Browser anatomical ease shells.** `knit_shell::knit_shell_json` (explicit source anatomy JSON)
and `knit_shell::knit_anny_shell_json` (accepted Anny body report + exact model bytes + region,
ease, pose, and skinning choices) are wired into `web/knit-worker.js`, `web/knit.html` Section 8,
and `web/knit-page.js`. Inputs stay bounded to 16 MiB per JSON document and 512 MiB for the Anny
model, with 32 MiB serialized `EaseShellMesh` and 48 MiB browser envelope caps; `knit_anny_shell_json`
validates ease, named body region, and report JSON before loading the model bytes. Browser responses
return exact Rust-generated `shell_json` (never re-serialized through JavaScript numbers),
`shell_sha256`, `source_body_sha256`, vertex/triangle/ring summaries, and explicit
`hardware_execution_authorized: false`, `physical_knitting_validated: false`, and
`fit_claimed: false` flags. Users can download `shell.json` or hand that exact string directly
into Section 4 (`knit_shape_json`); selecting a manual `#exportShell` file overrides the handoff,
and Section 8 input edits, cancellation, worker failure, or `pagehide` withdraw downloads and any
active handoff. Section 1 (`knit_swatch_json`) can hand its exact Rust `pattern_json` and
`knitout_text` directly into Section 6 (`dye_optimize_json`, forwarding `knitout_text` + machine ID
automatically in Regime III inline dancer-arm mode), Section 2 (`knit_panel_preview_json`) accepts
optional `texture` (`StitchTexture`) and `texture_zone` (`TextureZone`) overlays via
`ftx_pattern::knit::apply_stitch_texture` (preserving drafted rib hems when `start_course` is
omitted, returning `texture_report`, and refusing unsupported single-bed/carrier/short-row
combinations before chart generation) and can hand its exact `pattern_json` into Section 4
(`knit_export_json`), Section 5 (`knit_drape_json`), or Section 6 (`dye_optimize_json`), with
automatic cascade withdrawal on upstream edits or manual file overrides. `knit::knit_inspect_json`
(wasm32 `knit_inspect_json`, 4 MiB input budget, `ftx-knit-inspect/1`) inspects any saved
`ftx-knit/1` document with optional raw `qualification_json` and `options` (`actual_gauge`,
`skein_length_m`/`skein_weight_g`, `waste_factor_pct`, `machines`, `material_sha256`), emitting
the shared native report and formatted text with `hardware_execution_authorized: false`,
`physical_knitting_validated: false`, and `fit_claimed: false`. Section 4 (`knit_shape_json`, `knit_body_json`, and saved `knit_export_json`)
exposes exact Rust `pattern_json` alongside its ZIP archive (bounding `knit_shape_json` uncompressed
artifacts at 64 MiB before ZIP/base64 and refusing blank `material_sha256` across `knit_export_json`
and `knit_pullover_json` as well as sibling endpoints) and can hand that exact pattern directly
into Section 5 (`knit_drape_json`) or Section 6 (`dye_optimize_json`) with automatic withdrawal on
upstream edits or manual file override. These geometric offset shells do not establish cloth clearance, knitting
qualification, or wearer fit.

**Replayable dye artifacts & browser KnitDoc / motif image / Regime II/III optimization.** `knit::dye_optimize_json` accepts
optional `target_image_base64` (standard base64 of a local PNG, JPEG, or WebP motif up to 2 MiB decoded / 1M pixels,
decoded deterministically via `ftx_trace::raster::load_target_raster_with_limit` with straight sRGB and preserved
PNG/WebP `alpha_weight`, mutually exclusive with inline `width`/`height`/`srgb_u8`), optional `pattern_json`
(`ftx-knit/1` document mapped through the shared `ftx-drape::dye::knit_doc_to_stitch_map` authority up to the 40x40
browser grid budget, enforcing `wearer_age_class` equality and single-run Regime III constraints), optional
`yarn_run_id`, optional `drape_receipt_json` (sealed `ftx-drape-uncertainty/1` receipt or drape report verified against
the pattern's SHA-256 to couple stretch and pore grin-through), optional `machine_json` (1..=4 primaries on the
synthetic baseline or 1..=16 primaries when every primary supplies 31-node `k_spectrum`/`s_spectrum` cards, replacing
preset without fallback), and optional `knitout_text` + `knit_machine` (synthesizing the Regime III inline dancer-arm
intake timeline via the shared native parser and VM). Responses also report `uses_machine_spectra`, the resolved
`is_circular` stitch-map
topology and, when `target_image_base64` is supplied, `target_image_sha256`, `target_image_dimensions`, and bounded
`target_preview_grid`/`target_preview_srgb`. Section 5 can hand its exact draped `pattern.knit.json` and sealed
`knit_drape_receipt.json` into Section 6 (switching Section 6's knitting mode to `auto` so flatbed panels are never
silently forced into circular mode), and Section 6 emits `fit_claimed: false` alongside
`hardware_execution_authorized: false` and `physical_dyeing_validated: false` with one-click lossless handoff of exact
Rust `program_json` and `uncertainty_receipt_json` (plus any custom machine JSON) into Section 7 verification. `knit::dye_export_json` verifies saved programs through the native
dye exporter, including source/machine/qualification/receipt binding, wearer gates, hazards and
independent CSV/G-code read-back. A supplied qualification and material identity must be paired;
neither is silently accepted without the other. `knit::dye_swatch_json` exposes the same capped Exp-4 calibration kit as the CLI;
its template remains unmeasured and its program is not for garment wear. An explicit custom
machine JSON replaces the preset and is validated without fallback. Both routes accept at most
4 MiB of request JSON and 16 primary channels, with 16 MiB uncompressed-artifact and response
budgets. ZIPs retain exact original source strings, the selected profile and verified native
outputs with per-file and archive hashes. Optimizer program/receipt/certificate downloads also
cross JavaScript as Rust-generated strings. Browser edits, failed reads and cancellation withdraw
downloads and reject superseded work. These paths authorize no hardware execution, physical
dyeing quality or wearer fit.

**Brother AYAB operator schedule.** `knit_swatch_json` returns
`ayab_instructions_text` and `ayab_schedule_csv` from the same verified
compilation as its source-reference PNG and checklist. The workbench downloads both
companions and refuses a swatch response that omits either. Saved-pattern bundles
include the same text and CSV files. Manual controls and final compiler pauses
remain explicit; no hardware-execution authorization is introduced.

**Measured connected trousers.** `knit_body_json` shares the native
`garment: "trousers"` design, body-source admission and bounded two-leg compiler
path. Original source documents, exact girth/length residuals, both independent
yarn runs, trouser readiness and closed-ankle-cuff readiness remain in the download.
Model values retain `MODEL_FIT`; garment lengths remain explicit design inputs.
The workbench's measured route accepts this design locally. Branched trousers
still require a dedicated drape surface and placement.

**Continuous baked-body posing.** A live session splits an arm move at every crossed
baked sample of either arm. Each resulting body-vertex chord is the same piecewise
path displayed by the posing room; crossing a sample no longer shortcuts that path.
All segments share one trial and retained-geometry allowance. The complete move
publishes atomically, including solver history, final arms and diagnostics; a late
refusal leaves the previous session intact. `last_move.body_sample_times_s` records
crossed segment endpoints, while ordinary accepted sample times remain relative
to the whole move. All moves, even within one sampled interval, require strictly
increasing times after conversion to the browser's single precision replay format.
Optional `SessionSettings.max_cloth_turn_deg` requests the same whole-chord
normal bound as native motion, strictly between 0 and 90 degrees. Omit it for
the original stepping policy. When set, `last_move.max_cloth_turn_deg` reports
the request. Additional substeps can change the trajectory and consume the shared
trial and output budgets. Carried starts and intermediate tolerances keep
their existing roles. This is consistency with the baked approximation, not new
anatomical accuracy or empirical garment fit.

The live-session receipt retains the solver's instantaneous maximum cloth speed
for every accepted substep in `last_move.max_speed_m_s`, before viewer rounding.
The posing room requires three consecutive still-body moves whose entire speed
arrays stay below its existing 4 mm/s threshold. Older staged engines use every
returned substep's displacement and duration as an explicitly weaker fallback.
Reversing motion, malformed speed evidence and the 40-move stopping cap cannot
establish quietness. This interactive stopping rule remains separate from the
ordinary drape's 1 mm/s numerical gate and from physical fit.

Before the first move the posing room calls `ensure_motion_self_contact(1)`.
It preserves the solver's existing positive distance in mm or checks the held
geometry before enabling a 1 mm barrier. Failure leaves the held solver intact.
With adaptive barriers, newly enabled self-contact starts at the current body
stiffness and can subsequently adapt independently. On restart both saved
stiffnesses must be inside the configured range.
The original sew receipt stays unchanged. A session with added contact cannot
export a checkpoint under the original settings. `last_move.self_contact_mm`
records the active distance. The viewer interpolates between accepted cloth
samples at their elapsed times. These display intervals have no collision
guarantee. Older engines without this binding carry a visible warning.

**Independent initial arm poses.** Optional `FoldSettings.arm_pose` contains finite
`left_abduction_deg` and `right_abduction_deg` in 0..=180, overriding the common angle.
It uses the existing body kinematics and actual per-side placement frames when unequal;
omission and equal pairs preserve symmetric placement. Both workbenches, configured workers,
frozen study inputs and saved transfers preserve the complete pair. Invalid or null pairs
refuse. Accepted body-fit reports retain their shape-only role. Live-session drape diagnostics
also retain unequal initial arms. Reports and portable viewers name the actual pair; numerical
admission remains required and no captured-photo pose is inferred.

**Prescribed ambient wind.** Fold settings, live session settings and material-scenario
options share `damping.air_drag.air_velocity_m_s: [X,Y,Z]`, a finite uniform constant
world-space velocity in metres/second (z up). The common solver uses relative cloth/air
velocity during sewing, draping and subsequent motion; reports and frozen scenario
identity retain the exact vector. Omitted and explicit zero vectors retain still-air
serialization and behavior. Malformed vectors and non-finite native settings refuse.
An active nonzero wind refuses only the optional conservative static comparison,
preserving dynamic results. Reference drag coefficients remain uncalibrated; this is
neither a resolved airflow field nor empirical garment qualification.

**Opt-in drape solver strategies, Generalized-α, hand/foot colliders, microclimate, and viscoelastic lowering.**
`fold::FoldSettings` carries `hand_collider` (`"convex"` canonical default omitted from settings JSON,
enclosing each hand in a closed 3D convex hull so browser drapes cover displayed hands by default;
`"wrist"`, `"palm"`, `"knuckle"` and `"full"` explicit overrides forwarding into
`clothing_skin_with_limbs` and recorded on `sim_report.json["hand_collider"]` whenever not `"wrist"`,
wired across both browser workbenches, workers and round handoffs), `foot_collider` (`"convex"`
canonical default omitted from settings JSON, enclosing each foot in a closed 3D convex hull distal
to the trimmed ankle cap so ankle-level cuffs clear the displayed foot; `"ankle"` explicit legacy
override; recorded on `sim_report.json["foot_collider"]` whenever not `"ankle"`, wired across
Pattern, Materials, and Knit workbenches, workers, scenarios, and round handoffs), and `hand_pose` (`"open"` default
omitted from JSON; `"tucked"` for long-sleeve donning, emitting `sim_report.json["hand_pose"]` and
`body.hand_diagnostics`), `newton_strategy`
(`ProjectedNewton` default omitted from JSON;
`AdaptiveIlu`, `TrustRegionSteihaug`, and `Nedo`), `integrator` (`ImplicitEuler` default omitted from
JSON; `GeneralizedAlpha { rho_inf }`), opt-in physics/damping options including `damping.air_drag`
with optional uniform world-space ambient wind `air_velocity_m_s` (omitted when `[0, 0, 0]`;
uncalibrated drag coefficients, no airflow/fit claim), and schedule/tolerance overrides (`step_s`, `sew_steps`,
`drape_steps`, `newton_tol_m_s`, capped at `sew + drape + settle <= 512`), forwarding them directly
into `ftx_drape::run::DrapeOptions` while preserving legacy wire JSON when default; `session::SessionSettings`
on `WebDrapeSession` likewise accepts opt-in `newton_strategy` (refusing `pcg_iters > 256`, `max_shifts > 16`,
`cg_iters > 4096`, or NeDO `iterations == 0 || iterations > 128` before meshing) and `integrator`.
Local `.ftxnedo` (`FTXNEDO1`) and upstream `NEDW` v1 (raw or gzipped) weight files are verified purely in
local browser memory (16 MiB cap, zero uploads, SHA-256 / CRC32 + finiteness checked fail-closed) via
`validate_nedo_weights`, `fold_up_with_nedo`, `knit_drape_with_nedo`, `material_scenario_study_with_nedo`,
and `WebDrapeSession::{start_with_nedo, load_nedo_weights, clear_nedo_weights}`;
the Pattern (`web/index.html` + `web/worker.js`), Knit & Dyeing (`web/knit.html` + `web/knit-page.js` +
`web/knit-worker.js`), and Material (`web/materials.html` + `web/materials-page.js` + `web/materials-worker.js`
+ `web/materials-study-builder.js`) workbenches expose opt-in NeDO / NeDO fixed-budget selection and local
weight loading while keeping default `ProjectedNewton` unchanged;
fixed-iteration NeDO rollouts emit `nedo_fixed_budget_not_newton_converged`, publish their residual and
explicit `no_claim`, and never certify Newton equilibrium or physical garment fit. `thermal::microclimate` / wasm32
`thermal_microclimate` delegates to `ftx_drape::thermal::microclimate::evaluate_json`
(`ftx-microclimate/1`, 16 MiB cap, `Evidence::Estimate` convection + gray-diffuse enclosure), and
`materials::lower_visco` / wasm32 `material_lower_visco` delegates to
`ftx_pattern::material_relaxation::exact_exp::evaluate_lowering_json`
(`ftx-fractional-zener-lowering/1`, 16 MiB cap, ≤ 65,536 replay steps). Byte-for-byte parity with
the native evaluators is checked by `fold::tests::portable_microclimate_and_lower_visco_match_native_bytes`
and against the compiled `web/pkg/ftx_wasm_bg.wasm` bundle + native `ftx-materials` binary in
`tools/check_materials_wasm.cjs`. Both browser workbenches (`web/index.html` + `web/worker.js` and
`web/materials.html` + `web/materials-page.js` + `web/materials-worker.js`) expose opt-in
`drapeNewtonStrategy` / `drapeIntegrator` / `drapeRhoInf` controls with fail-closed validation,
round-handoff preservation (refusing non-preset strategy parameters instead of rewriting them),
stale-fold invalidation, and interactive `microclimate` / `lowerVisco` controls and worker
operations while keeping legacy `fold_up` untouched when default.
These establish numerical solver/recurrence behavior only, not benchmarked speedups, empirical
textile characterization, or physical garment fit.

**Source-bound landmark distance.** The Photo Workbench's straight-distance operation forwards one
original `ftx-triangulation-distance-input/1` string (up to 16 MiB) to the existing
`photo::triangulate_distance` / wasm32 `triangulate_distance` authority. It ignores the separate
single-landmark noise controls and requires every embedded requested component in the result.
Distance and conditional scalar sigmas stay in metres, including available zero shared-mode
contributions. Unavailable precision does not erase valid geometry. Source edits, cancellation,
operation changes and page exit terminate obsolete work and revoke report/source downloads.
Downloaded bytes never pass through display-only JavaScript number parsing. No fused record,
total uncertainty, anatomical correspondence, surface tape length or readiness claim is created.
See `docs/triangulation.md`; frontend lifecycle checks and Rust numerical checks remain distinct.


**Drafting and flat checks on a selected body.** `page::run_on_selected_body(model,
model_sha256, request, today, created, optional_report)` and wasm32
`run_on_selected_body(WebBody, request, today, created, optional_report)` share the
native body authority. An absent report selects the ordinary tape fitter; a
supplied report must pass accepted-shape admission without fallback. Existing
accepted-only `run_on_body` entry points remain available. The 64 MiB request and
16 MiB optional-report limits bound input text. Initial drafts and flat checks use
the same canonical reference body; imported and altered patterns retain their
geometry and historical drafting metadata. `validation_body.json` records the
current MODEL_FIT basis; initial drafts also save `draft_body.json`, and accepted
imports preserve exact `body_fit.json` bytes. Results and ZIPs include this evidence.
Original record fusion/readiness is unchanged. The workshop checkbox requires the
current loaded model and, for an imported report, its explicit wearer association.
Alteration continuation retains the same inputs; source changes invalidate old
results and association. Worker refusals clear the old round before checking a
replacement. A model-derived pattern requires explicit selected-body checking.
Ordinary analytic defaults remain available. See `docs/reuse-body-fit.md` for
passage and body-rise limits.

**Still-photo capture drafts.** `body_fit::body_capture_catalogue(model_bytes)` returns the
actual model's `ftx-body-capture-catalogue/1` and exact model hash, with `body_fitted: false`.
`BodyCapture::new(manifest, calibration, sheet)`, `image_ids`, `add_image(id, bytes)` and
`finish(model_bytes, choices)` expose the shared native acquisition and model-choice authorities.
wasm32 exports `body_capture_catalogue` and `WebBodyCapture` with those incremental methods.
All reports cross JavaScript as JSON strings; the result's prepared `input` remains an exact
string, with a checked hash, throughout later authoring.

Strict `ftx-body-photo-capture/1` manifests declare 2–8 unique image IDs, the calibrated lens,
rotation/reference, stationary upright board placement/evidence and predeclared CHECK corner IDs.
Strict `ftx-body-photo-choices/1` binds actual model identity and explicit shape/root/joint
choices plus scale/observation evidence. The native ChArUco detector and `StationarySheet`
use every detected corner and retain the existing held-out pose checks; no residual-based point
selection occurs. Original encoded bytes, decoded pixels, dimensions and rotation are bound
per frame. Reencoded duplicates refuse; a failed add changes no retained batch state.
Each still has a separate `still-image:<encoded_sha256>` source-clock origin at timestamp zero;
neither acquisition time nor temporal synchrony is inferred.

A successful `ftx-body-photo-capture-result/1` contains an ordinary prepared input, hashes,
parsed original declarations, complete detection/camera receipts, explicit frame-identity and
world-frame conventions, `CAPTURE_DRAFT` status and `body_fitted: false`. It has no targets,
image observations or starts: existing native-authoritative editors must supply them.
Calibration uncertainty is retained, not propagated into the objective. Manifest/sheet/choices
are bounded to 256 KiB each, calibration/input/result to 16 MiB, model to 512 MiB, images to
64 MiB encoded and 16 million pixels each, with at most 128 million total pixels. Already-oriented
stored pixels require EXIF absent/1 and the checked camera epoch's dimensions/rotation.
One image is decoded per add and its pixels are released before the next. This adds no file
access, automatic anatomical correspondence, empirical fit or readiness qualification.

The Photo Workbench exposes actual model controls and source declarations, transfers image file
handles to the worker and reads each photograph sequentially before loading the model for final
preparation. A valid acquisition clears any previously selected manual prepared input. The exact
returned draft enters existing target/observation/start editors; source edits, cancellation,
replacement and page exit terminate obsolete work. Reset restores the original generated draft's
known zero-start state; invalidation never falls back to an old manual file.

Optional `rectify: true` in the fresh-capture manifest derives actual pinhole PNGs before any
targets, image observations or starts are authored. Detection and camera FIT/CHECK admission
still use the original Brown image and checked calibration. The shared bounded Rust rectifier
retains those extrinsics, focal lengths and certified radius, crops unsupported borders and shifts
the principal point. Each addition receipt records both cameras, source/output dimensions, crop,
exact output PNG identity and decoded pixel hash. Original still-clock identities remain unchanged.
`take_image()` returns and releases that exact PNG; it must be drained before the next addition or
`finish`. A duplicate original or derived raster refuses transactionally. The opt-in result uses
`ftx-body-photo-capture-result/2` and binds its ordinary prepared input to the derived PNGs.
Omitted/false rectification retains the original `/1` behavior. The page transfers each PNG once,
offers its exact download and automatically supplies it to existing image verification and authoring.
Source edits/cancellation withdraw all derived files. The user must review crop coverage before
authoring silhouettes. This does not transform existing annotations, infer contours or propagate
calibration uncertainty; ordinary silhouette and body-fit acceptance remain unchanged.

**Independent per-photo calibrations.** `BodyCapture::with_calibrations` and the corresponding
`WebBodyCapture.with_calibrations` accept a strict capture `/2` manifest and an exact
`ftx-body-photo-calibrations/1` JSON envelope of image-specific calibration-text, lens-ID and rotation
overrides. Unlisted images retain the declared shared default. Duplicate or unknown image names,
invalid calibration evidence and mismatched lens/orientation declarations refuse before detection;
an invalid override never falls back to the default. Each effective calibration is independently
recomputed through the existing authority, including its own Brown rectifier and pixel dimensions.
The combined source envelope is bounded before parsing and actual per-image dimensions share the
existing aggregate pixel budget. Capture result `/3` preserves the exact override JSON and hash,
parsed evidence and each frame's selected lens binding. The page freezes every selected source
before asynchronous reads and invalidates dependent work after any override edit. Shared-calibration
requests retain the existing constructor and output schemas; no anatomical or synchronization claim
is added by mixing checked cameras.

**Local multi-frame Anny fitting.** `body_fit::fit_body(model_bytes, input, iterations,
max_evaluations)` and wasm32 `fit_body` accept the original prepared
`ftx-anny-body-fit-input/1` text and exact converted model bytes. Inputs are bounded to 16 MiB
and models to 512 MiB; SHA-256 identity and every converted array are checked before fitting.
The two work controls are strings parsed as native integers (1..=100 iterations and
1..=1,000,000 evaluations), avoiding JavaScript ABI truncation. The shared
`ftx-body::correspondence` evaluator and existing `ftx-measure` solver preserve all shape/pose
bounds, calibration, evidence, observability, multistart, held-out and budget behavior.
The ordinary `ftx-body-fit/1` report retains exact full-width frame identities, original input
hash, every attempt, residual and refusal; only accepted solutions contain reusable Anny
parameters. Inline reviewed silhouette slices use the same native rules. File-backed capture
inputs and separate mask paths are not followed by this fitting entry point. Its source photos
are not loaded, anatomy inferred, MODEL_FIT predictions promoted to evidence or physical-fit
acceptance added. Native/portable integration uses independently authored articulated synthetic
observations, held-out mutations, unobservable motion, capped solves and raster silhouettes.

Optional `capture_images` preserves the native capture's image-only bindings through prepared
inputs and fit reports: exact decoded frame identity, encoded-byte SHA-256, display name,
already-oriented dimensions and recorded rotation. A supplied collection must cover all frames
exactly once; inconsistent, duplicate or incomplete bindings refuse before fitting. Omission
preserves ordinary prepared inputs. These labels never cause file access or certify authenticity.

**Accepted image-frame inspection.** `body_fit::review_body_fit_frame(model_bytes, report, frame_index)`
and its wasm32 export re-evaluate one saved accepted pose without optimization. The report and model
retain the same 16 MiB/512 MiB bounds; model identity/arrays, accepted shape, complete named layout,
frame/pose pairing, parameter bounds and multistart pose agreement must agree before export.
The ordinal is native-parsed text and original u64 frame identities remain exact. Full-mesh keypoints
use the same `ftx-measure::body_fit::review_keypoints` kernel as native mesh export; all supplied FIT/CHECK
silhouette slices use the unchanged triangle-coverage gate. An inconsistent projection refuses the
review without replacing the accepted report. One evaluation supports at most 100,000 vertices and
200,000 faces. OBJ coordinates retain full precision in metres and all model topology.
The photo page draws the original oriented pixel projections and retains the raw review JSON.
Distorted cameras show vertices without invented straight lens-warped edges; unprojectable vertices
remain explicit and the OBJ keeps them. Frame/source changes, cancellation and page exit terminate
the review worker and withdraw its downloads; accepted report/model reuse remains independent.
Pose evaluation loads no photograph, no point visibility or full-mask agreement is inferred, and these diagnostic
meshes are not certified collision skins, measurement evidence or real-wearer fit.

**Declared initialization inspection.** `body_fit::review_body_fit_start(model_bytes, input,
start_index, frame_index)` and its wasm32 export inspect an exact prepared input without invoking
the fitter. Text ordinals select one of at most four starts and eight original-order frames;
canonical preparation joins the selected pose by full-width `FrameId`. All supplied starts,
observations, bounds, model identity and arrays remain checked. A one-start draft can be previewed,
but ordinary fitting still requires two to four distinct starts. The successful preview evaluates
one full requested pose and derives its targets from that same surface, without tape measurement
evaluation. The 16 MiB input, 512 MiB model and 100,000-vertex/200,000-face bounds remain explicit.
`ftx-body-start-frame-review/1` retains exact input/model hashes, named declared values, full OBJ,
all observed keypoints and silhouette samples, raw residuals and unavailable-projection diagnostics.
Large residuals and unprojectable points do not become acceptance refusals or invented predictions.
The local page labels every preview `INITIALIZATION_REVIEW`, never publishes an accepted body or
garment handoff, and retains any separate accepted result independently. Source/ordinal changes,
cancel, delayed file reads and stale worker replies withdraw obsolete previews and image overlays.
Held-out evidence stays fixed; inspecting it does not justify tuning starts to CHECK residuals.

**Local anatomical target authoring.** `body_fit::body_fit_targets(model_bytes, input, edits)` and
its wasm32 export open the same unfitted rest-mesh picker used by native `body-target-review`.
The shared `CorrespondenceModel::target_preview` supplies actual vertex indices, triangles,
bone endpoints and midpoint-shape metadata; no separate browser geometry or inference is used.
An empty edit opens exact prepared source bytes, including an empty or incomplete target map.
Opening adds unresolved observed names to the inspection layout only, so they can be explicitly
defined without inventing locations; all ordinary camera, evidence, pixel, start and budget checks
remain enforced. Explicit application replaces only `model.keypoints` and
requires matching input/model SHA-256 bindings, all observed names, and ordinary target validation.
Invalid indices, duplicate locations, unknown bones and invalid barycentric weights refuse.
Every other JSON value, including exact u64 frame timestamps, remains in Rust; the returned edited
input stays opaque in JavaScript. Limits are 16 MiB input, 512 MiB model and 256 KiB edits.
The photo page embeds the shared picker in a script-only opaque-origin iframe with downloads
enabled. An explicit return requires the current iframe window, a random one-use channel and
matching source hashes. A current native result updates the common prepared snapshot and can
continue into observation editing, start authoring and fitting. Pending definitions block those
operations; closing the picker discards unapplied work, and source changes or page exit invalidate
reads, worker replies and old channels. Targets do not establish anatomy, consent, an accepted body,
measurement evidence or readiness. Existing accepted-body reuse still needs its wearer confirmation.

**Local initialization authoring.** `body_fit::body_fit_starts(model_bytes, input, edits)` and its
wasm32 export prepare named shape/pose controls from the same checked model and input. Empty edit
text returns the original input bytes unchanged, including zero-start drafts. Explicit edits
replace one to four starts—or zero to four starts together with an optional complete `fixed_poses`
array—joining original frame ordinals to native full-width identities. Each `fixed_poses` entry
binds one `frame_index` to either `null` (releasing per-frame fixed pose constraints) or a
`FixedPose` (`values` + non-blank `evidence`) validated through ordinary native admission, and
requires both `input_sha256` and `model_sha256` matching the exact supplied source bytes.
All observations, bounds, cameras, source images and FIT/CHECK roles stay fixed. Duplicate starts,
missing or repeated frame ordinals, nonfinite values, blank/oversized fixed-pose evidence,
start/fixed-pose disagreement, free-parameter budget overflow and boundary/out-of-domain values
refuse through ordinary native admission. The returned input can immediately be previewed,
downloaded and fitted; a one-start draft is inspectable but fitting still requires two to four
distinct starts. Edits are limited to 64 KiB alongside the existing 16 MiB input and 512 MiB model
limits. Every result names both original and returned input hashes, with no optimization,
anatomical measurement or accepted body. Legacy start-only edit requests may omit both source
hashes; when present, both must match. The browser always sends both, lets users prescribe or
release per-frame fixed pose controls and explicitly reconcile complete starts before applying,
retains drafts across cancelled file choices, and invalidates in-flight applications when a newer
edit arrives. Reset and actual source selection discard the editor; a cancelled file choice never
silently reloads the original input over applied values.

**Manual prepared observations.** `body_fit::body_fit_observations(model_bytes, input, edits)` and
its wasm32 export open empty or populated keypoint/contour drafts and replace explicitly supplied
per-frame keypoints and manual silhouette slices. Both source hashes are required for edits; original frame ordinals join to
native full-width identities. Canonical `prepare_capture_authoring` retains camera, target, pixel,
uncertainty and budget checks. Existing point uncertainty and FIT/CHECK roles cannot change;
new points require an explicit declared target, pixel, sigma and role. An optional per-frame
`silhouette_edit` explicitly replaces or removes manual contours; omission preserves the original
silhouette field, including absence or null. Replacements supply evidence and the canonical
1–64 distinct horizontal/vertical slices with at most eight ordered disjoint foreground intervals
each. Existing slices at the same axis/coordinate retain their sigma and FIT/CHECK partition.
Checked Brown lenses retain original oriented pixels; every foreground endpoint must lie in the
certified inverse domain. Imported-mask source receipts remain read-only and cannot be
asserted through a manual replacement. Every other input field, including starts, cameras, targets
and source images, remains fixed. Limits are 16 MiB input, 512 MiB
model and 256 KiB edits. Each frame's opaque `OBSERVATION_REVIEW` image receipt can use the existing
strict image verifier before a start exists; its already-oriented pixels receive no second rotation.
The photo page annotates named targets and sampled intervals on those verified original pixels or
accepts explicit stored pixel coordinates. Each frame reports whether manual silhouette editing
is available and why. Observation and initialization editors share one exact native prepared snapshot;
each application binds the current snapshot hash. Pending changes withdraw stale previews, fits and
handoffs, while cancellation restores the last applied values and reset restores the uploaded source.
This authoring path performs no model evaluation, fitting, anatomy inference or readiness promotion.

**Binary silhouette masks in prepared frames.** `body_fit::body_fit_mask(model_bytes, input, mask_bytes, selection)`
and its wasm32 export import one explicitly selected frame from an opaque 8-bit grayscale PNG.
The native video/mask reader and portable importer share `load_binary_mask_with_limit`:
only 0/255 pixels are admitted, with the original dimensions and orientation. Transparency,
animation, EXIF metadata, soft pixels and RGB/palette/depth conversions refuse. The existing
`sample_mask` and calibrated silhouette validator enforce uncropped foreground, 1–64 distinct
integer row/column samples, explicit sigma and FIT/CHECK roles, at most eight components per
slice and the original lens domain. The mask is released before loading the model.

The selection binds exact input/model hashes and an original frame ordinal. Existing silhouettes
cannot be replaced. Only that frame's silhouette is added; every other source, observation and
initialization stays unchanged, including full-width frame identities. The evidence retains both
encoded and decoded mask hashes; the ordinary observation review additionally returns a source
receipt with the filename, frame and original slice declarations. Manual observation edits cannot
modify imported samples. Limits are 16 MiB input, 512 MiB model, 128 MiB mask, 40 million pixels
and 64 KiB declarations. The Photo Workbench supplies local file and FIT/CHECK row/column controls,
requires pending edits to be resolved, and downloads the exact prepared input and complete import
receipt. Input changes and cancellation discard late reads and worker replies. Segmentation,
anatomical visibility and the mask's relationship to its selected photograph remain declared
evidence; no contour is inferred and no physical-accuracy or full-mask claim follows.

**Original capture image inspection.** An accepted frame review retains `source_image` when its
report has complete `capture_images` or an older native `capture_input` receipt. Both must agree
when present. `body_fit::BodyFitImage` and wasm32 `WebBodyFitImage` accept only explicitly supplied
image bytes and the exact review text. Initialization reviews retain the same source binding and
are admitted only with `status: INITIALIZATION_REVIEW` and `body_fitted: false`; their image receipt
keeps that review kind. Observation reviews likewise require their explicit status and unfitted flag.
All three review modes verify the original encoded hash, frame, dimensions
and rotation before publishing a lossless PNG and an image/review identity receipt. The shared
native capture decoder accepts opaque 8-bit PNG or strict JPEG with absent/identity EXIF; recorded
rotation has already been applied and is never applied again. Bounds are 16 MiB review, 128 MiB
encoded image (the JPEG decoder retains its 64 MiB limit), and 40 million pixels. Only the original
basename is retained for display; no source directory is exported. Pixels stay outside saved fit
reports and garment handoffs; selecting a matching image changes neither acceptance nor measurement readiness.

**Still-window candidates.** `photo::still_window(input, source)` and the matching wasm32 export delegate to
`ftx-measure::still::assess_still_window`, with the existing 256 KiB browser JSON limit. The shared
photo geometry worker preserves exact source/report text, the original filename and source-byte hash,
early/late displacement and native FIT, held-out, reprojection and parallax checks. A passing
`STILL_CANDIDATE` is only a filter for human
review; it creates no triangulation capture assertion, measurement record, READY or fit claim.

**Anchored joint refinement.** `photo::bundle_adjust(input, iterations)` and the matching wasm32
export call the existing `ftx-measure::bundle::adjust`. Input JSON is bounded to 256 KiB; the step
limit is text parsed in Rust and must be an integer in 1..=100, avoiding JavaScript ABI truncation.
Fixed metric controls, lens/capture/rank/parallax/held-out/convergence guards and failure reports
remain native. The existing photo geometry section shares source/report/download cancellation
between this mode and fixed-camera triangulation. Joint mode clears separate click-noise input;
its original observation sigmas supply fit weights. Exact input/report and submitted limit text
remain downloadable. Failed/budget-stopped initial guesses never become a solution. No covariance,
global optimum, measurement record, READY status, body-fit or empirical accuracy claim follows.

**Calibrated landmarks.** `photo::triangulate` and the wasm32 `triangulate(input, click_noise)`
export call the existing `ftx-measure` geometry and conditional click-noise estimators. Each source
is bounded to 256 KiB; empty noise requests geometry alone. Native parallax, lens, capture and
held-out gates remain authoritative. A valid point with unavailable requested covariance retains
both statuses. Exact input, optional noise and report text are downloaded without JavaScript
rewriting frame timestamps. Results create no measurement record, READY state or body-fit claim.

**Camera-source precision.** `photo::triangulate_with_lens_noise(input, click_noise, lens_noise)`
and its matching wasm32 export preserve the original geometry/click behavior when lens evidence
is empty. The native `ftx-triangulation-lens-noise/1` input holds supplied camera poses fixed;
`/2` re-solves the retained original sheet observations for each shared-lens perturbation.
Metric reference coordinates remain exact in both modes. Complete accepted calibration reports
are recomputed before their full correlated covariance is used.

`photo::triangulate_with_camera_noise(input, click_noise, lens_noise, sheet_noise)` and its
matching four-string wasm32 export add independent sheet-corner precision from
`ftx-triangulation-sheet-noise/1`. Empty sheet evidence delegates exactly to the existing lens
wrapper. Each lens/sheet JSON document is bounded to 16 MiB before parsing; geometry and click
inputs keep the 256 KiB limit. When lens-induced poses and sheet-corner noise are both requested,
the retained sheet reports must match exactly for every FIT frame before any estimate runs.
Native source replay, original FIT/CHECK partitions, corner budgets and geometric guards remain
authoritative. The parent geometry and optional click report stay unchanged; lens and sheet
results appear as separate `conditional_lens_uncertainty` and `conditional_sheet_uncertainty`
fields. Requested numerical failures remain UNAVAILABLE without partial or zero covariance.
The components are not summed, and they do not cover metric print error, motion, model mismatch
or total measurement accuracy.

**Photo section estimates.** `photo::photo_section` and the wasm32 `photo_section(width_source,
depth_source, options)` export delegate to the shared `ftx-measure` source-qualified section
engine. Exact original measurement and option texts survive in `section_sources`; native fusion,
same-wearer/provenance/conflict guards and input limits apply before estimation. An empty depth
text reuses one combined document. The result is an ordinary PHOTO_ESTIMATED girth document, or
a coefficient-only tape calibration without usable measurement records. No browser numerical
model, inferred landmarks, readiness or real-person fit claim is added.

**Configured garment drapes.** `fold::fold_up_configured` and the browser export
`fold_up_configured(body, pattern, measurements, fit_spec, settings_json, body_fit?)`
accept explicit `self_contact_mm`, `two_start`, `arm_abduction_deg`, `legs`
(`standing`, `seated`, `squat`), `leg_fraction` (0..=1), optional `hip_abduction_deg` (−180..=180,
default 0, omitted from JSON when zero), and `max_settle_steps` (0..=256).
Omitted settings mean 2 mm self-contact, one start, 35° arms, standing legs, full leg fraction,
zero hip abduction, and no additional settling. Optional `spacing_mm` sets the base mesh spacing
(12–24 mm, default 12) before local refinement. Optional `compression_factor` sets compressive
stiffness relative to tension (greater than 0, at most 1, default 1). Optional `elastic_ea_n` is the
stiffness EA in newtons of the elastic in every casing that names no measured one: `ftx drape
--elastic-ea`, 15 when omitted, 0 for no elastic, refused when negative or not finite. The shared material
restrictions and adaptive mesh refinement bounds still apply.

Pattern and Materials pass a nonzero symmetric hip angle to the configured solver
for tape-fitted and accepted shapes. Positive values spread the legs. The angle is
independent of the leg fraction. Both workbenches omit zero and export a settings
file even for ordinary folds. The Materials preview and accepted study sources
carry the same initial angle through supplemental measurement fusion and replay.
Separate body requests keep their own pose. The fitted measurements are unchanged.

The workbench offers a separate standing study on a checked Garden sundress or its redraft.
It passes the current round and selected body to this same configured fold, leaving the custom
controls intact. The 24 mm mesh, 1 mm self-contact, full hands, synthetic 0.05 compression
factor, principal model, construction multipliers and repelling start are study choices.
The resulting settings and report are downloadable. Both the ordinary fold controls and
the fixed study can run a compatible saved or in-tab reference. The worker keeps its
pattern and comparison digests in memory until forgotten or the page closes. A new
round can use the pattern only with the same reference ID and matching digests of the
measurements, fit contract, flat-check body, garment, pieces and seams. Folding uses the
current wearer's files. Identical patterns have no second fold. The two results keep
separate reports, downloads and gates. The viewer can compare another height when no waist
reading is shared. The worksheet includes a fold only for its matching checked cut and
keeps the original waist plane. Neither settling nor a matching shape establishes
physical fit.

The Pattern Workbench can load a custom `fold-settings.json` of up to 64 KiB before
selecting the model. Local settings files and checked Materials handoffs share the
same validation and control restoration. Unsupported fields, incomplete controls
and invalid nested options refuse before changing any settings. A later edit or
solve supersedes a pending read. A settings file cannot supply model bytes, weights,
wearer evidence or consent. Use the dedicated Garden controls for its fixed recipe.

Set `step_s`, `sew_steps`, `drape_steps` and `newton_tol_m_s`
to reproduce a specific integration schedule and correction tolerance. Each sewing path has a
512-step limit across sewing, gravity and extra settling, including the optional 18-step comparison.
Both browser fold forms expose an opt-in custom schedule toggle (defaulting to `DrapeOptions::default()`
when enabled, omitted completely when disabled), validated by both workers and preserved across
pattern/material round handoffs. Guided material scenarios also expose opt-in `newton_strategy`
(`projected_newton` default omitted, `adaptive_ilu`, `trust_region_steihaug`) and `integrator`
(`implicit_euler` default omitted, `generalized_alpha` with `rho_inf` in `[0, 1]`).
Unknown fields and invalid values refuse. Imported body reports remain
exact source text; the configured arm angle must agree with `BodyFitSource.arm_deg` in Rust calls.
Tape fitting and nappy calibration keep their reference pose; requested poses change only garment
placement, collision and display geometry. The bounded settling tail continues the sewn state at
the original time step, retains its actual duration, and obeys the shared history-law restrictions.
Legacy fold exports retain their signatures and default behavior. Browser callers require the new
export for nondefault leg/settling settings, so older bundles cannot silently discard them.

Configured settings also accept optional `static_equilibrium` with explicit
`correction_tolerance_m` and `max_newton_iterations`. The same native independent conservative
solve adds an available/refused report and exact static geometry, without changing the dynamic
fold, elapsed time, flags or subsequent motion. Friction and material-history evolution are not
part of this static comparison. Omission preserves the existing settings serialization. Both browser
fold forms and guided material scenarios expose opt-in static-equilibrium controls (default 0.001 mm
tolerance and 300 iterations when enabled; omitted when disabled), validated by both workers and
preserved across pattern/material handoffs.

Configured settings also accept optional `time_subdivision: { max_halvings, max_trials }`.
The integer limits are 0..=16 halvings and 1..=65535 attempted steps; the allowance must cover the
requested sewing and draping intervals and is shared with any extra settling. Only a stalled Newton
solve retries at smaller intervals. The native transactional solver retains the nominal duration and
output frames, reports each accepted partition and refuses an exhausted allowance without committing
a partial interval. Omission preserves ordinary fold behavior. This recovers convergence without
loosening its tolerance; it does not estimate time-discretization error. Portable material/scenario
studies use the same option and reserve its full trial allowance within their vertex-frame budget.
Both browser fold forms expose an explicit opt-in with default limits of 8 halvings and 4096 trials.
Both workers validate the exact two-field policy, require the configured export when enabled and
preserve it in saved settings and checked pattern/material handoffs. Disabled forms
omit it entirely. Editing the checkbox or either limit withdraws stale drape and downstream outputs
and cancels in-flight work and pending handoffs through the existing lifecycle guards.

**Purpose.** FrankenTextiles in the browser (plan §15): the page's round behind a thin `wasm-bindgen`
boundary, replacing the skill's Pyodide page. `page` is the reference's `webapp.py` (`program_info`,
`form_fields`, `body_file`, `run`): a body from a size chart, tape readings or a measurements file; a
measured draft (`zouave_bolero`, `zouave_trousers`, `fez`, with style overrides; nappies set the trousers'
`nappy` style) or someone else's pattern (with its fit spec, or role-based default points); flat validation,
the measurement gate (`round_readiness`), every export with its acceptance checks, the round status and its
basis; the documents (`pattern.json`, `fit_spec.json`, `measurements.json`, `validation.json`,
`readiness.json`), the exports and one zip, all in memory. `web` (wasm32 only) exposes `program_info()`,
`form_fields(args, today)` and `run(req, today, created)` → `WebRound {page(), zip_name(), zip(), file(name)}`
to the page's worker as JSON text and bytes. The numerical crates never see browser types.

`form_fields` answers from 50 to 220 cm. Inside the size charts (80–128 cm) its rows are the reference's.
Outside them every row's `chart` is null, and the readings the draft itself lacks follow the garment's checks.
An adult's empty boxes are filled when the round is made, from the adult chart (`ftx_measure::size_chart`), which
needs the age and is better with the sex and weight; the form does not show those values. A draft refused for missing readings adds that a fitted body
(`run_on_selected_body`) can predict them. Those values are `MODEL_FIT`, never measurements, and the hand or
foot passage is never predicted.

Uploaded source metadata retains signed `i64` and full unsigned `u64` JSON integers through
the shared `PyJson` adapter and saved round documents. In particular, an actual photo report's
`bootstrap.seed` and `measurement_options.seed` remain exact when used in the primary
measurements file. Numerical conversion to a physical floating-point input still follows the
ordinary range checks; out-of-range integer literals refuse instead of being rounded. This
does not add arbitrary-precision numerical calculations or fit evidence. Test:
`page::full_width_photo_seed_and_source_metadata_survive_an_ordinary_round`.

**Saved cuts.** The Pattern Workbench accepts the three original JSON inputs together or a
round ZIP up to 256 MiB in the layout emitted by `zip.rs`. The worker checks the directory against
the local headers and bounds and verifies the decompressed source files. It ignores old verdicts,
previews and exports. Submitted inputs pass through the ordinary file-mode round again. Model-based
checks require a local model and fresh association of any accepted fit. No measurement or report
is placed in browser storage by the reader.

**Direct alterations.** `alteration::targets` and `alteration::apply` expose six native
operations to the primary Pattern Workbench, including slash-spread, vertex and curve-control movement, seam truing, cap ease and
curve transfer. Controls use actual drafted IDs and expanded physical-instance edges. Each pattern is
limited to 4 MiB, 128 pieces and 8192 drafted edges; operation text to 16 KiB. Source and result pass
ordinary structure checks before publication. The CLI's ordered serializer preserves unrelated source
fields, signed zero and full-width integer metadata while appending the canonical history sentence.
The browser adopts only a successful current candidate, retains one-step undo, and reuses the ordinary
round for seam, fit, measurement and export checks. Refusals retain the working pattern. Direct edits
withdraw earlier round, drape and material handoffs. The optional keep-open mode treats control
changes as proposals while those handoffs stay attached to the checked cut. In either mode
`tryAlter` checks an independent edit through the same native round with the original body selection,
fit and export options. It returns check results and comparison geometry, releases its temporary
handle and publishes no trial downloads. The worksheet, undo and saved reference remain unchanged.
Changing an operation cancels its pending reply. Replacing a round source invalidates both the
comparison baseline and the live results. An explicitly refused curve source never falls back to
another pattern. The trial supplies no drape or physical-fit evidence. Tests reuse captured
alteration bytes and the existing page and worker lifecycle checks.

**Material treatments and production.** `materials::treatment` and `treatment_pattern` expose the
shared source-qualified before/after state and grain-axis geometry consumers within a combined
64 MiB input budget. Browser exports `material_treatment` and `material_treatment_pattern` retain
exact report, selection, source and derived-pattern JSON for replay; no browser-side physics law
or property fill is introduced. Existing sewing/study APIs accept the shared optional production
policy and retain copy-scoped traversal, actual batch totals and qualified ordering proof. Tests:
`material_treatment`, `sewing_production`, and the material worker/page regressions.

The same adapters accept `production.parallel` with independently qualified whole-garment cells.
Plan `/16` and stitch program `/5` retain actual cell/global-copy assignment, per-cell serial histories,
raw feed, explicit millisecond padding and elapsed makespan with its lower bound. The recipe selector
accepts `/5` for `minimize_parallel_makespan`; studies use the distinct nominal
`sewing_parallel_makespan_seconds` metric. Aggregate configured work includes every nested schedule
and allocation. Browser results display actual selected cells rather than the outer serial reference,
preserve exact source downloads and withdraw stale views. Complete native/portable and compiled-worker
replay cases exercise the same shared authorities; no browser scheduler, machine transfer or hardware
authorization is introduced.

The existing study boundary also accepts canonical treatment design operations, including
grid/adaptive post-operations, without a separate browser law. Exact intermediate stage strings
remain in the ordinary report. The page exposes before/after/request downloads for selected,
screened and adaptive designs while retaining final admission/refusal status; stale edits revoke
their links. Sewing and study pages show finite fixture capacities and before/during/after
occupancy from the source-qualified production report. They do not recompute scheduling or infer
fixture geometry/hardware approval. Native command parity cases and the opt-in compiled-WASM
worker case cover measured treatment studies and capacity-dependent constrained schedules.

The same sewing exports enforce optional source-qualified `passes[].access` policies over every
complete needle chord in the explicit operation-local assembly. `ftx-sewing-plan/14` retains tool
clearances, limiting witnesses and exact machine/process locks; an edited receipt is never an input
shortcut. Direct sewing and study pages display those retained results and withdraw stale views.
Missing receipts stay unknown. This static planar model grants no grip, machine-registration,
three-dimensional approach or hardware-execution claim. The complete synthetic access example is
covered by core, native/portable and opt-in compiled-WASM worker regressions.

**Clock.** An input, never read: `today` (`YYYY-MM-DD`) dates tape files and judges staleness, `created`
(`YYYY-MM-DDTHH:MM`) stamps the exports and the zip entries. The worker passes the wearer's local date and
minute, as `webapp.py` reads them.

**Parity.** `tests/fixtures/oracle/web/webapp.json` (`tools/oracle/capture_webapp.py`, the reference's
`webapp.py` with its clock fixed) is reproduced by `tests/page.rs`: 25 cases — `program_info`; `form_fields`
for every program and for someone else's pattern, with and without nappies, at two statures; `run` on chart,
tape and file bodies, all three programs, a style override, someone else's pattern with and without a fit
spec, a BLOCKED pattern, an UNSCALED trace, and five refusals (an unknown program, a stature, an unknown or
non-positive tape reading, an invalid file) with the reference's messages. Every page field (status, basis,
validation, readiness, exports, table, solved, title, the key files) and every document is equal (numbers
to 1e-9 relative); the exports' bytes are the exporters' own (their fixtures). Style defaults list their keys
alphabetically (the drafting programs return sorted maps); the reference lists them in definition order.

**Uploaded evidence freshness.** File-mode measurement documents are validated and re-fused from their
records even when `fused` is nonempty. Cached values cannot override edits, invent independent evidence
from MODEL_FIT records or supply a stale readiness result. The original records and caller input remain
unchanged; the round's saved measurements, validation, draft and later fold inputs use current fusion.
Readiness already re-fused records; this repair aligns the draft and saved provenance with that gate.
This explicit reference exception is covered beyond the unchanged oracle cases in `tests/page.rs` and
the actual compiled-browser upload/download checks in `tools/check_web.cjs`. It does not estimate new
uncertainty or establish real-body fit.

**Supplemental measurements.** Tape/file bodies may import up to eight original measurement-document
strings (16 MiB total, 4096 combined records), with explicit same-wearer association. Shared validation
and fusion consume their records, never cached values; source text and photo uncertainty reports remain
in `measurement_imports`. Reference/demo mixing refuses. An unknown source date keeps the aggregate date
unknown; otherwise the oldest date is retained. This is no per-record freshness or independence proof.
The original primary date remains in `measurement_primary_taken_on` when the aggregate date changes.
Source/body edits reset consent, invalidate downloads and discard superseded reads/replies. The imports
remain local and never enter browser storage. The numerical fusion and readiness rules are unchanged.

The Material Workbench uses the same `measurement_file(body, today)` binding before exports,
drapes and body studies that select its primary measurements. It retains the original supplemental
strings and uses the fused document throughout each consumer; drapes also download that document.
Explicit same-wearer confirmation is required again after evidence replacement. Separate body-request
studies retain their own evidence. Malformed or refused supplements never fall back to the primary alone.

**The fold-up.** `fold` is `ftx drape` without files: `load_body(bytes)` reads a converted model the page
was given (`.ftxbody`, with array hashes checked, at most 512 MiB), and `fold_up(model, pattern,
measurements, fit_spec, self_contact_mm, two_start, progress)` fits Anny to the tape in the drape pose, trims the
collision skin, sews and drapes with the cloth crossing barrier (the default offset is 2 mm and an explicit zero retains the barrier), and
returns the fit report (`sim_report.json` without the CLI's `pattern` and `wall_s`) and the viewer page.
Its `body` diagnostics retain unrounded target/body/signed residual mm, supplied measurement
`sigma_mm`, the effective fitting scale and the residual divided by that scale, supplied-weight residual
kg, fit iterations and all predicted readings as MODEL_FIT. The shared fitter uses the larger of each
supplied uncertainty and its existing tape-functional tolerance; absent uncertainty retains the
existing tolerance. Explicit invalid uncertainty refuses. The native commands and material studies
retain the same diagnostics. These are fitting weights and residuals, not confidence intervals or
newly estimated measurement uncertainty. They use the already-computed TapeFit, not a second fit.
Only requested tape readings must be available to fit the body. Unavailable unrequested sections
remain absent from `readings_mm`; `tape_evaluation` identifies partial coverage and its exact
`unavailable_fields`. A missing requested section refuses instead of dropping its constraint.
Explicit `wearer.nappies: true` requires fused `seat_over_nappy` and applies the same separately
reported calibrated occupancy used by native body export and material studies. Bare shape/source,
mass and fit residuals remain intact. `nappy_occupancy` retains the original target evidence and
occupied reference geometry; `readings_mm.seat_over_nappy` is its computed MODEL_FIT seat. Every
requested pose reuses the one 35-degree calibration. Missing/unreachable active targets refuse
instead of falling back to bare geometry; no nappy material properties or readiness are inferred.
The fold report includes `qualification_basis`, `tightness_qualified: false`, and `collider_tightness_qualified: false`;
because a browser fold-up has no workspace `qualify.json` (`ftx qualify`), `fold_on_source` applies
`ftx_drape::qualify::gate_tightness` before rendering `fold_viewer.html`, demoting any unqualified
`tightness_gating` flags out of `gating` into `advisory` in both `Fold.report` and `Fold.viewer`
(spec 04 §7.3). When `tightness_gating` is empty, `Fold.viewer` remains byte-for-byte identical to
standalone `ftx drape`. The wasm boundary adds the exact loaded model and saved measurement document hashes.
The page shows residuals beside the cloth verdict, with unavailable data explicit; existing fold
invalidation withdraws both. Targets can be priors, and these diagnostics supply no new measured
evidence, inferred sigma, fit threshold or readiness approval. The CLI's historical rounded body fields are
not a byte-parity claim for this extension. The shared generator embeds the pinned renderer, orbit controls and
MIT notice; downloaded HTML and blob previews need no network for rendering. `web` exposes `WebBody(bytes)`, `fold_up(body, pattern, measurements, fit,
mm)` → `WebFold {report(), viewer()}`, and calls the worker's `self.ftxProgress(line)` with the drape's
progress lines.

The accepted-fit Rust entry groups self-contact thickness (mm) and the paired-sewing choice in
`fold::FoldOptions`; JavaScript keeps its existing arguments. These controls reach the same fold
implementation for both body sources, with no added defaults or changed numerical settings.
The opt-in accepted-fit fold uses `ftx_body::accepted_shape::prepare`, retaining the
original report bytes and exact parameters without tape refitting or image-pose
reuse. It checks the same model/wearer identity and exposes the existing native
arm-angle choice. Report replacement, edits and failed reads invalidate the fold;
no stale shape or tape fallback is allowed. Draft/readiness remain independent.

**Standalone body check.** `fold::inspect_body` and the WASM `inspect_body` export use the same tape
fitter/raw diagnostics or exact accepted-shape importer without constructing or simulating a garment.
The `ftx-body-check/1` result retains the body description, exact measurement/model hashes and
`cloth_simulated: false`. Record-bearing inputs are validated and re-fused; each JSON source is bounded
at 16 MiB. The worker checks round/model identity and explicit accepted-report association. Shared
model/report controls remain available for flat-only garments; source edits and stale responses withdraw
the separate check. MODEL_FIT predictions and residuals cannot change measurement readiness or certify
physical fit. The ordinary fold-up remains a separate action with its existing placement/contact gates.

**The page.** `web/index.html` is the skill's `browser/index.html` with its Pyodide worker replaced by
`web/worker.js` (a module worker loading `web/pkg`, built by `tools/build_web.sh`: `--profile wasm-release`
keeping hot solver crates `ftx-drape`/`ftx-core`/`spade` at `opt-level = 3` and cold glue/schema/export/trace
crates at `opt-level = "s"`, thin LTO, single codegen unit, `panic = "abort"`, symbol stripping, and
`wasm-bindgen --target web --remove-name-section --remove-producers-section`, producing a `21.89 MiB` raw
(`22,956,987 B`) / `6.87 MiB` gzipped (`7,208,512 B`) serial `ftx_wasm_bg.wasm` bundle (with `threads`
at `22.00 MiB` / `23,069,138 B` and `simd128` at `21.49 MiB` / `22,538,333 B`, all under Cloudflare's
25 MiB / `26,214,400 B` asset limit) as of 2026-12-10; historically `21.76 MiB / 6.84 MiB` gz on 2026-12-09, `15 MiB / 4.3 MiB` gz in Nov 2026 before knitting, dyeing, NeDO,
bench-kit/DOE and SubspaceVBD were added, and `3.2 MB` in Oct 2026 before the materials/photo/trace workbenches).
Each staged bundle (`web/pkg`, `showcase/public/workbench/pkg`, `showcase/public/workbench/pkg-threads`,
and `showcase/public/live/engine/wasm`) emits a deterministic content-addressed `ftx-wasm-manifest/1`
provenance manifest (`tools/write_wasm_manifest.mjs`) recording `flavor`, `wasm_interface_stamp`,
`git_commit`, exact `.wasm`/`.js`/`.wasm.gz` byte counts and SHA-256 digests, sorted `export_surface_sha256`,
required export checks, worker stamp parity, and Cloudflare 25 MiB cap enforcement, checked live by
`showcase/scripts/check-deploy.sh` with `Cache-Control: public, no-cache, no-transform`. A round (draft, checks, every export, the zip) takes about a second.
After a round whose pattern has fold-up placements, the page offers the fold-up: the wearer picks the
converted model file (145 MB, read in about 0.1 s, kept for later rounds), and the worker drapes the round's
own `pattern.json`, `measurements.json` and `fit_spec.json`, then shows the flags, the viewer in the page
and both files to download. `basis.sim` keeps the reference's "not run" text, since the round itself does not
drape. `tools/check_web.cjs` (Playwright) drives it in headless Chromium: every program's round, an empty
tape form NOT_READY, a refused stature, and with `--model` both garments folded up (bolero 25 s, trousers
76–85 s; natively 22 s and 57 s) with viewer pages byte-identical to `ftx drape`'s on the same documents
(bolero `c8a4ae42…`, trousers `3c5b499e…`), so the drape is bit-identical across native and the browser.
These sizes, timings and viewer digests describe the historical browser checks of 2026-10-13;
they are not benchmarks or acceptance of a newer artifact under the numerical settling gate.

On a cross-origin isolated page with at least three cores, `worker.js` loads the threaded engine from
`pkg-threads/` beside `pkg/` instead (at most six threads, one core left to the page) and the page says how many
threads it runs. It is built with `simd128`, and its drapes are the single-threaded engine's bit for bit. The
public site sends the isolation headers for all of `/workbench/`; a plain local server does not, and then, or if
the threaded engine is missing, stale, not compilable (a browser without WebAssembly SIMD, such as Safari before
16.4) or cannot start its pool, the page uses `pkg/`, which needs neither. A solver thread that stops mid-solve
reports to the page on its own channel, because the worker is waiting for it; the page then ends the worker and
asks for a reload. Both engines may grow to 4 GiB; the threaded one needs more (863 MiB against 709 for a 165 cm
woman's trousers). The posing room gives it 1 GiB at most, for phones. The other workbenches always use `pkg/`.

The workshop withdraws round downloads on measurement, garment or style edits, and withdraws only
the drape when the body model or self-contact setting changes. Worker replies and fold source
documents carry request identities; superseded replies and asynchronous file reads cannot publish
results. A cleared or refused replacement model leaves folding disabled until a current model loads.
Round and fold handles are freed even when extraction refuses. `check_materials_frontend.cjs` covers
these lifecycle paths with explicit DOM/WASM doubles; those checks establish no numerical or fit claim.
Obsolete synchronous solver work may finish in the worker, but its result is not published.

**Error model.** `page` returns the reference's message as a `String` for a request it refuses, and a
refusal's message for a draft or export the library refuses; `web` turns them into `JsError`s.

**Local photo measurements.** `photo::Photo` and wasm32 `WebPhoto` share the native strict photo
decoder, plain Letter/A4/auto detector and unrounded uncertainty calibration. `report` retains
scale diagnostics and exact source hash/orientation without a filesystem path. `preview` encodes
the actual oriented pixels losslessly; `measure` accepts full-resolution named point pairs and
native uncertainty options, producing ordinary `fabric-measurements/1` PHOTO_ESTIMATED records
with unknown capture date. JSON is limited to 256 KiB per document; encoded images to 64 MiB and
decoded images to 16 million pixels. Existing engine bootstrap/point/detector limits still apply.
The disposable worker/page in `web/photo*` keeps source pixels local, cancels old requests and
withdraws affected downloads on edits. Plain-paper detection does not identify physical paper,
body landmarks or girths. Explicit ChArUco sidecars and retained same-lens calibrations use
`Photo::with_reference`; empirical camera/print accuracy and fit remain outside this browser slice.
See `docs/photo-measurement.md`.

**Printable references.** `WebCalibrationSheet` delegates to `ftx-trace::calibration_sheet::render`,
the same renderer as native `measure calib-sheet`. PNG, lossless PDF and path-free sidecar downloads
retain identical native bytes. It performs no file IO/upload, inference or print-scale qualification.
Invalid names/dimensions/layouts refuse without a partial sheet. See spec 02 A.9 and the trace contract.

**Local camera calibration.** `photo::camera_calibration` / wasm32 `camera_calibration` fit original
coordinate JSON with optional original corner-noise JSON through `calibrate_document`.
`photo::CameraCalibration` / wasm32 `WebCameraCalibration` accept an original image manifest and
sheet, expose exact `image_ids`, acquire one selected PNG/JPEG per `add_image`, and solve the complete
batch with non-consuming `finish`. The shared acquisition authority freezes capture and held-out
identities, checks duplicate decoded pixels and retains all raw corners; it runs no photo-scale
RANSAC. JSON is bounded to 16 MiB; the native 32-image, 64-MiB encoded/image, 16-million-pixel/image
and 128-million-pixel batch limits apply. Original text, image identities, detector receipts and
requested uncertainty survive in the ordinary retained report, which `Photo::with_reference`
recomputes before reuse. Rejected calibrations remain inspectable but supply no usable camera.
The disposable browser worker reads selected files sequentially and uploads nothing. Source edits
cancel pending acquisition and withdraw stale generated calibration/photo results. Tests cover known
coordinate answers, Brown covariance, independently rendered multi-view images, native receipt
equality, direct photo reuse, refusal paths and actual compiled-WASM replay. See
`docs/camera-calibration.md`; these are synthetic software checks, not empirical camera qualification.

**Potential vapor transport.** `thermal::vapor` and wasm32 `thermal_vapor(input)` delegate the
bounded `ftx-vapor-stack/1` request to `ftx_pattern::material_vapor`. They preserve canonical Ret
observations, source/evidence refusals, explicit boundaries and exact frozen replay JSON. Their
potential heat/water outputs do not establish sweat supply, comfort or coupled dry/wet histories.
See `docs/vapor-resistance.md`.

`thermal::vapor_coverage` / wasm32 `thermal_vapor_coverage(input)` expose the same bounded
geometry-derived layered coverage consumer as the native command. Retained material selections,
body/cloth geometry, explicit vapor boundaries and frozen replay stay with the report. Missing dry
thermal properties do not prevent this independent consumer; uncovered body transfer remains unknown.

`thermal::vapor_coverage_history` / wasm32 `thermal_vapor_coverage_history(input)` replay the same
bounded moving-coverage potential as the native history command. Scenario motion can opt in with
`vapor_coverage_history` while reusing its existing `vapor_coverage` geometry and boundary policy.
The browser displays complete sample coverage and potential integrals, preserves exact replay bytes,
and withdraws stale histories on dependent edits. This evolves no moisture state or latent cooling.

**Selected-body manufacturing.** `materials::scenario::manufacturing_on_model`
and `material_study_on_body` reuse the ordinary selected-body and flat-fit
authorities with `Request::evaluate_with_fit_body`, retaining the existing report
schema and identities. Explicit `design_fit` is required; body setup and
scenario-dependent objective failures refuse rather than falling back. No cloth
session or thermal solver is invoked. Browser downloads keep original pattern,
study and body-input text; dependent edits/cancellation withdraw stale outputs.

**Complete mixed-stock jobs.** `manufacturing::cut_job` / wasm32
`material_cut_job(pattern, request)` invoke the canonical explicit roll/finite-stock routing planner.
The combined JSON input limit is 64 MiB. Every original instance/copy is accounted for once; pricing
is independently reported, and the exact frozen pattern/request strings can replay the result offline.
Existing material-study/scenario transports expose this outcome without another browser planner.

**Same-plan roll preview.** `manufacturing::roll_job` / wasm32 `roll_job` builds the complete
`CutPlan` once and renders only the requested marker from that same object. The plan remains exact
Rust JSON text; the escaped combined response is bounded to 64 MiB using the same serializer as
`stock_job`. An invalid marker index refuses; a preview-only refusal preserves the complete plan.
The current material worker uses this combined adapter and keeps the earlier exports for older
bundles. This removes a repeated planning call, without a measured latency or optimality claim.

**Source-bound knit draping.** `knit_drape::knit_drape_json(request_json, model_bytes)` and the same
wasm32 export run the shared `FittedBody` and `drape_knit_doc` consumers locally. The request retains
original `pattern_json`, material `Selection` in `material_json`, `measurements_json`, and optional
`body_fit_json` as raw strings. Original measurement records are re-fused with the explicit
`use_priors` policy (false by default); target-only inputs retain their authored values and
provenance unchanged, matching the native drape's source policy. An accepted shape must
match the exact loaded model and is never replaced by a tape fit. Its image-frame poses are not
drape poses. `arm_abduction_deg` selects an independent pose, and opt-in `skinning` (`lbs` default,
`dqs`) and `hand_collider` (`wrist` default, `palm`, `knuckle`, `full`) forward into `BodyRequest`
only when non-default so legacy defaults stay byte-identical. Source panels and explicitly placed
torso tubes retain their actual loop vertices, parent-derived faces and intrinsic gauge charts;
branched garments, anchored short rows, cable cells and unplaced annuli retain the shared refusal.

`settings` contains `sew_steps`, `drape_steps`, `max_settle_steps`, `step_s`,
`newton_tolerance_m_s`, and `self_contact`, plus opt-in `newton_strategy` (`projected_newton`
default, `adaptive_ilu` bounded to `pcg_iters <= 256` and `max_shifts <= 16`, or
`trust_region_steihaug` bounded to `cg_iters <= 4096`), `integrator` (`implicit_euler` default or
`generalized_alpha` with `rho_inf` in `[0, 1]`), `bending_model` (`quadratic` default or
`discrete_shells`), `damping` (`air_drag`, `rayleigh_membrane_s`, `rayleigh_bending_s`),
`adaptive_barrier` (Li et al. 2020 adaptive IPC barrier stiffness scaling; omitted by default) and
`time_subdivision` (automatic step halving with default `SubdivisionOptions`; false and omitted by
default). Material identity, gauge densities, and solver-vs-knit-law compatibility are validated
through the shared `ftx_drape::knit::validate_knit_drape_inputs` preflight before decoding the body
model. Thickness, mass, friction, nonlinear response, bending
and optional history come from the selected material, never gauge defaults. The optional
`audit_patch` (`all`, `boundary`, `selvedge`) samples that same continuum law and is not an
independent yarn-level audit. The optional `audit_patch_rung1` (`all`, `boundary`, `selvedge`,
`cable`) invokes the shared Kirchhoff–Love Rung-1 local Cosserat patch zoom (`Evidence::Estimate`
reference worsted yarn mechanics), writing `patch_audit_rung1.json` in the ZIP and embedding
`patch_audit_rung1` in `sim_report.json` without claiming empirical validation or wearer fit. Request/model inputs are bounded to 32/256 MiB, individual source
documents to 16 MiB, source vertices to 12,000, the complete schedule to 512 intervals and retained
vertex-frames to 500,000. These are refusal budgets, not measured peak-memory or runtime claims.
Artifact and escaped response budgets are 64/96 MiB. Work limits are checked before model decode.
Browser execution uses `tools/build_web.sh` and the repository's `wasm-release` profile. The
unoptimized curvature AD frames exceed the default 1 MiB WASM stack; the optimized browser profile
is verified against native geometry, full trajectory, receipt and artifact bytes.

The result includes exact `report_json`, sealed `receipt_json`, `surface_json`, and when requested
exact `patch_audit_json` and `patch_audit_rung1_json` matching the ZIP bytes without JavaScript
reserialization, plus the actual body mesh and every nominal cloth frame for local viewing. The ZIP
retains raw sources, the frozen material, final OBJ meshes and all reported trajectories and
diagnostics. Sources and final geometry are hashed without JavaScript reserialization. The complete
assessment, swatch qualification, physical knitting and fit remain unclaimed; ordinary exports still
enforce their own qualification gates. A changed, refused or cancelled request must withdraw the old
viewer and downloads.

**Finite-strip characterization.** `materials::strip_experiment` and `calibrate_strip` expose
the shared `strip::evaluate` and `strip::fit` authorities without filesystem access. Their wasm32
exports are `material_strip_experiment(input)` and `material_calibrate_strip(input, allow_estimates)`.
Input-size, evidence, physical-model, numerical-work and constitutive-domain guards are shared with
native consumers. Explicit output estimate consent overrides the effective request's output policy
but does not admit estimated observations. Complete unaccepted fits retain reasons and predictions
with null material/selection fields; exhausted work and failed solves become ordinary errors.

The material workbench displays finite geometry and warp axes, FIT/CHECK residuals, search bounds,
local strain support, mesh refinement, source-domain replay and actual reaction/width predictions.
Accepted exact selection JSON enters the existing pattern-binding path; absent bending/contact or
other evidence remains unavailable. Replaced, refused or unaccepted results cannot leave a stale
selection assigned. Native adapter tests cover actual physics, immutable source identities and
refusals; `check_materials_frontend.cjs` additionally executes the compiled WASM through the worker,
with optional complete native calibration replay under `FTX_STRIP_REPLAY`. See
`docs/clamped-strip-calibration.md` for the scope and executable synthetic acquisition.

The same boundary accepts independent signed tangent intervals under `nonlinear`, separately from
the existing fixed-shape `response_family`. The page displays every returned coefficient with its
canonical descriptor and bound, and shows the declared fixed strain knots. Compiled-worker checks
replay the accepted ordinary material on a refined held-out strip and optionally compare the complete
native report and exact selection under `FTX_INTERVAL_STRIP_REPLAY`. These synthetic checks do not
qualify a measured textile or supply absent bending, mass, contact or thermal evidence.

**Measured membrane, bending and contact.** `materials::calibrate_linear`, `calibrate_bending` and
`calibrate_friction` expose the existing source-qualified calibration engines with a 64 MiB input
budget. Their wasm32 exports use the `material_` prefix and preserve exact Rust-generated selections
and bindings. Fitted-output permission never admits estimated input observations or missing material
properties. Pair friction produces a separately scoped interface and per-sheet readiness, with no
replacement selection. `material_stage_interface` delegates to `Changes::with_interface`: it retains
the effective table, requires explicit same-pair replacement consent, validates all final assigned
hashes, and returns exact `interfaces_json` / `changes_json` without changing source geometry.
`tests/materials.rs` replays actual material/contact consumers and preserves incomplete readiness,
independent consent, retained numeric evidence, and refusal of stale or duplicate interfaces.

**Evaluated GarmentCode import.** `import_garmentcode(input, annotations)` calls the canonical
`ftx-pattern` importer without files or network access. Both original inputs retain their separate
4 MiB limits and exact source hashes. The response keeps the converted `pattern` and review `report`,
and supplies Rust-generated `pattern_json`, `report_json` and optional `fit_spec_json` strings. These
pretty JSON strings include a final newline and match native CLI artifacts byte-for-byte, preserving
signed zero and round-trip-sensitive numbers without a browser serialization step. The complete
escaped response must fit the existing 16 MiB output limit.

The materials workbench separates conversion/review from explicit pattern adoption. Adoption uses the
existing original-pattern lifecycle, clearing old assignments, interface substitutions, outfit maps,
combinations and downstream results. Source/annotation edits cancel pending work and withdraw stale
reviews and adopted inputs; a delayed read or worker reply cannot replace a later pattern. Original
inputs and all native artifacts stay downloadable. Optional fit remains an explicit separately chosen
consumer input. `REVIEW_REQUIRED`, missing construction semantics and source limitations remain visible;
conversion does not supply measured body readiness, physical fit or complete garment construction.

**Joint-outfit material workbench.** `materials::outfit::prepare` and its wasm32 export
`material_outfit_prepare(input)` use the production outfit composer to freeze an `ftx-outfit-drape/1`
request into one ordinary pattern. The import retains exact request bytes, their SHA-256, exact
composed pattern JSON and the source composition receipt. Whole-outfit, per-garment and per-piece
material substitutions enter the existing binding, drape, cutting, purchasing and study consumers.
The initial composition receipt remains explicitly scoped before substitutions; consumers retain
their current pattern separately. Imported outfits require self-contact, enforced both by the page
and the worker. Replaced imports invalidate dependent results and reject stale asynchronous replies.
The workbench uses the ordinary composed-pattern drape route; it does not append the native
`Prepared::drape` runtime garment-ownership report or claim successful physical dressing or fit.

**Complete physical bench binder.** The existing `material_bench_kit` export accepts
`{"preset":"plan-25-trio"}` to build all three acquisition worksheets, printable SVG checklists,
blank observation templates and shared Fisher rank certificates. Its `ftx-bench-trio-binder/1`
response includes a `download` object with the exact 13 UTF-8 files, file digests and a deterministic
ZIP (`archive_base64`, `archive_sha256`). The archive keeps the native binder's archetype directories
and filenames. All nominal parameters remain planning priors; blank templates and rank certificates
do not qualify a real specimen or establish fit. The browser offers the ZIP and individual artifacts,
removes stale downloads on preset changes, and uses an uploaded custom request only while the
custom-file option is selected. `materials::bench_kit` integration tests check the generated files
against the shared worksheet and DOE authorities; frontend tests cover complete transport and
failures without publishing partial downloads.

**Timed strips, cylindrical holders, and current-geometry vapor.** `materials::strip_history`,
`materials::cylinder_experiment`, `materials::calibrate_cylinder`, and `thermal::vapor_surface`
are file-free adapters to the shared production consumers, exported as `material_strip_history`,
`material_cylinder_experiment`, `material_calibrate_cylinder`, and `thermal_vapor_surface` (introduced at stamp
`ftx-wasm-interface/2026-11-11.4`; current canonical stamp `ftx-wasm-interface/2026-12-08.1` also exports
`material_bench_kit`, `material_bench_check_design`, `material_bench_ingest`, `nedo_determinism_digest_json`,
and `nedo_stiff_cloth_eval_json`). The material workbench retains complete state/source reports and
exact Rust-generated replay or conditional `Selection` JSON (`cylinderFit` adopts an accepted selection only when `calibration.accepted === true`, never promotes `reported_thickness` to unloaded contact `thickness`, and withdraws stale outputs on request changes). New request files withdraw their own previous results; material,
fit and geometry changes also withdraw draped vapor outputs. Scenario displays retain independent
initial and motion-endpoint vapor outcomes. Forward experiment controls do not create fitted selections, replace
existing assignments, infer wearer evaporation or couple latent cooling into dry heat.

`material_calibrate_cylinder` also accepts `ftx-cylinder-calibration/2` for the shared source-qualified
Maxwell inverse solver. The `/2` report retains exact branch identities, complete history predictions,
FIT-only support and the required doubled-time-step comparison. The workbench accepts both report
versions, displays branch targets and temporal acceptance, and retains exact Rust-generated source,
report and frozen-selection bytes. Failed calibration cannot be assigned, and request changes
invalidate prior results. Native and portable adapters share the same calibration and subsequent
frozen-material forward replay; synthetic recovery does not qualify measured material behavior.

The same adapter accepts `ftx-cylinder-calibration/3` for Maxwell identification with an
independently qualified fixed permanent-stretch branch. It preserves the complete parallel network,
equilibrium/plastic quantities and sources through production replay. The workbench requires the
report schema to match the requested model, displays separate plastic and recovery losses, and
retains the original input/report/frozen-selection bytes. A rejected or stale-model response cannot
publish an assignable selection. This extension adds no new browser-only constitutive implementation.

The `/4` request and report identify selected `membrane_yield_warp/weft/shear` and
`membrane_hardening_warp/weft/shear` quantities in N/m while preserving the complete qualified
Maxwell law. The caller must opt into replacing existing qualified plastic observations.
Yield bounds are positive; hardening bounds may start at zero. The ordinary material resolver
validates selected-quantity receipt/source identities and enforces their FIT-only domain during
frozen replay, intersecting any previous fitted support. Unselected quantities and sources remain
unchanged. The worker requires the exact `/4` report, retains source/report/selection bytes, and
the page displays identified plastic parameters, fixed recovery scope and separate dissipations.
Existing spatial, temporal, excitation, source and held-out gates remain required; rejected or
stale results cannot supply a selection. This synthetic numerical capability does not establish
measured material behavior.

The `/5` request and report jointly identify explicitly selected permanent-set yield/hardening and
exact-branch Maxwell ratio/recovery-time coefficients in the same qualified parallel network,
binding both families under one FIT-only source receipt while retaining the elastic tensor and all
unselected observations. The worker requires the exact `/5` report, retains source/report/selection
bytes, and the page displays both identified families without labeling them as a fixed spectrum.
