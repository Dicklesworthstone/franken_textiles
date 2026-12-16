# Shared Anny shape across changing poses

`ftx measure fit-body` fits one Anny shape to named 2D correspondences across independently
posed images, optionally constrained by independent tape measurements. Unlike triangulation
or a stationary bundle, it does not assume the body stayed still between decoded frames.
Sampled silhouettes can constrain surface shape alongside keypoints and tape, or supply the
only image observations. For silhouette-only fitting, keep `model.keypoints` empty and each
frame's `keypoints` list empty; no unused anatomical target is needed. Attach actual contour
evidence before authoring starts or fitting. This is not full-mask fitting or FTX-21's real-photo
acceptance gate.

```sh
ftx measure fit-body observations.json --model /path/to/anny-0.6.1-default.ftxbody \
    --out body-fit-report.json --iterations 50 --json
```

The model is the user's locally converted Anny 0.6.1 file. Nothing downloads a model, opens a
photo URL, runs an external detector or uploads data. `model.model_sha256` must equal the
SHA-256 of the exact converted file. The reader also verifies the file's individual array
hashes. Keep private photos, measurements and fitted bodies outside the repository.

## End-to-end local operator sequence (clip to garment round)

From a declared fixed-lens capture protocol with a printed stationary upright ChArUco board, the
complete local CLI sequence from raw clip to garment round is:

```sh
# 1. Print a metric ChArUco reference at 100% scale and calibrate the fixed camera epoch.
ftx measure calib-sheet --paper a4 --out sheet-001 --json
ftx measure calibrate-camera calibration-views.json --out accepted-calibration.json --json

# 2. Decode the clip locally via external FFmpeg/ffprobe (no masks or fit claims inferred).
ftx measure video-decode decode-request.json --out decoded-001 --json

# 3. Author person and stationary-sheet polygons offline, materialize masks, and select sharp windows.
ftx measure video-mask-review decoded-001/frames.json --out mask-review-001 --json
#    Open mask-review-001/index.html -> download edited annotations.json
ftx measure video-masks mask-authored.json --out masked-001 --json
ftx measure video-select masked-001/frames.json --out selection-001.json --json

# 4. Select eligible frames, age/sex, free shape/pose controls, and any independent tape evidence.
ftx measure capture-init-review masked-001/frames.json --model /path/to/anny-0.6.1-default.ftxbody \
    --calibration accepted-calibration.json --reference stationary-board.json \
    --reference-id studio-board --out capture-setup-001 --json
#    Open capture-setup-001/index.html -> download capture-choices.json
ftx measure capture-init capture-choices.json \
    --model /path/to/anny-0.6.1-default.ftxbody --out capture-input-001 --json

# 5. Declare anatomical mesh correspondence targets, review FIT/CHECK 2D points, and set multistarts.
ftx measure body-target-review capture-input-001/input.json \
    --model /path/to/anny-0.6.1-default.ftxbody --out target-review-001 --json
ftx measure body-targets body-targets-edited.json \
    --model /path/to/anny-0.6.1-default.ftxbody --out target-authored-001 --json
ftx measure capture-review target-authored-001/input.json --out capture-review-001 --json
ftx measure fit-start-review capture-edited.json \
    --model /path/to/anny-0.6.1-default.ftxbody --out start-review-001 --json
ftx measure fit-starts body-starts-edited.json \
    --model /path/to/anny-0.6.1-default.ftxbody --out start-authored-001 --json

# 6. Fit the shared Anny shape, inspect posed collider admissibility, and run an immutable garment round.
ftx measure fit-body start-authored-001/input.json \
    --model /path/to/anny-0.6.1-default.ftxbody --mesh-out accepted-fit-001 --json
ftx body --body-fit accepted-fit-001/fit.json \
    --model /path/to/anny-0.6.1-default.ftxbody --pose drape --out body-check-001 --json
ftx round ws --pattern draft/pattern.json --fit draft/fit_spec.json \
    --measurements wearer-measurements.json --sim --body-fit accepted-fit-001/fit.json \
    --model /path/to/anny-0.6.1-default.ftxbody --as-of 2026-11-11 --export --json
ftx report ws --json
```

Fail-closed operator boundaries enforced by this route (covered end-to-end in
`crates/ftx-cli/tests/video_decode_workflow.rs` and offline Chromium suites
`tools/check_photo_web.cjs`, `tools/check_capture_setup.cjs`, `tools/check_capture_review.cjs`,
`tools/check_body_targets.cjs`, and `tools/check_body_starts.cjs`):
- Unmasked `video-decode` manifests cannot enter `video-select` (exit `3`).
- `still-window` stationary multi-view candidates return `STILL_CANDIDATE` (exit `0`, human review
  still required), whereas excessive fit-landmark or held-out `CHECK` landmark motion jitter returns
  `REJECTED` (exit `2`).
- Blurred or occluded windows are rejected before `capture-init-review`; `<4` predeclared held-out
  ChArUco corners refuse `capture-review` (exit `3`), and occluded predeclared `CHECK` ChArUco
  corners or >3 px sheet-pose reprojection residuals refuse `capture-init` (exit `3`).
- Mutating `accepted-calibration.json`, `observations.json` (after `fit-starts`), source frames in
  `masked/` (after `capture-review`), masks, or `.ftxbody` bytes after preparation refuses downstream
  commands (`fit-starts`, `fit-body`, `body`, `round` — exit `3`) without publishing stale or
  partial outputs.
- Occluded or shifted held-out `CHECK` landmarks reject `fit-body` (`REJECTED`, exit `2`,
  `solution: null`) while leaving the fitted `shape` trajectory bit-for-bit identical (proving
  held-out `CHECK` observations never enter the optimization objective); stripping all held-out
  image observations emits an explicit `"No held-out image observations were supplied."` advisory.
- Weak-parallax / missing-scale observations return `UNOBSERVABLE` (exit `2`, `solution: null`),
  converged multistarts exceeding `max_shape_spread_fraction` return `AMBIGUOUS` (exit `2`,
  `solution: null`), and exhausting `--max-evaluations` returns `BUDGET_STOP` (exit `4`,
  `solution: null`); `ftx body --body-fit` and `ftx round --body-fit` refuse all three.
- Accepted body predictions carry `MODEL_FIT` provenance and never promote `round` readiness to
  `READY` (`MEASUREMENTS_NOT_READY` until required `MEASURED_TAPE` records are supplied).

## Import local segmentation masks in the browser

After opening the prepared observations, select a frame and expand **Import a segmented
silhouette mask for this frame**. Choose its opaque 8-bit grayscale PNG: background must be
exactly 0 and foreground exactly 255. The mask must already use the selected photograph's
oriented dimensions and calibrated lens coordinates. When using corrected captures, segment
the downloaded corrected PNG.

Enter the zero-based horizontal rows and vertical columns to sample, with separate FIT and
CHECK lists, an explicit contour sigma and the segmentation/clothing/occlusion evidence.
Unused lists may remain blank. At most 64 distinct slices are admitted, and at least one must
contain foreground. Border foreground, soft pixels, transparency, metadata-driven orientation,
resizing and out-of-domain contours refuse. FIT/CHECK roles are declared before fitting.

Import adds only the selected frame's source-bound silhouette. Apply or cancel other pending
observations first; a frame with an existing silhouette cannot be overwritten. Imported samples
stay read-only and can be reviewed over the verified original photograph. Download the prepared
input and import receipt, then continue through the ordinary starting-value and fitting controls.
The receipt retains both encoded-PNG and decoded-pixel hashes, original frame identity and slice
declarations. To correct an imported mask, restore the original input or reopen a saved draft
from before the import. Changing sources or cancelling prevents late worker results from being
applied. All processing is local; this operation establishes numerical/source consistency, not
segmentation accuracy, anatomical visibility or real-person fit.

## Prepare a body-fit draft from local still photographs

In **Fit one body shape across changing poses**, select the converted model and expand
**Start a body capture from local still photographs**:

1. Choose the 2–8 original images, checked camera calibration and original printed sheet sidecar.
   Enter the matching lens/rotation, stationary reference, measured board origin, at least four
   predeclared held-out corner IDs (leaving at least four FIT corners) and placement evidence.
   The calibration and lens/rotation fields are the shared default. For photographs from a
   different camera, lens setting, resolution or orientation, expand **Use different calibrated
   lenses for individual photographs** and enable an override for each affected image. Choose
   that image's original checked calibration report and enter its exact lens ID and already-applied
   rotation. A missing or mismatched override refuses acquisition; it never falls back to the default.
   Brown-calibrated photographs support silhouette editing in their original pixels. Optionally
   select **Correct lens distortion for silhouette editing** to derive supported pinhole images.
   Review the corrected crop before authoring; the body regions you intend
   to observe must remain visible. The corrected PNGs are offered as downloads with the draft.
2. Choose **Load available model controls**. Enter age and the Anny gender coefficient, select
   shared shape controls, and choose fixed values or explicit fitting bounds. All six roots
   begin fixed at zero; choose the roots or declared local-axis joints to fit in each frame.
   At least one shared shape control must be fitted. Pose controls may all stay fixed when the
   same declared root placement and joint angles apply to every image. Optionally add independent tape
   measurements from the checked model's catalogue: enter measured length and uncertainty in
   millimetres, retain the source/measurement definition, and choose FIT or CHECK explicitly.
   FIT measurements constrain shared shape; CHECK measurements only assess it. A FIT stature can
   help resolve shape/depth ambiguity. Up to 32 distinct observations are converted to the native
   metre units; no model prediction or chart value is supplied as tape evidence.
3. Supply metric-scale and capture/wearer evidence, then choose **Prepare calibrated body draft**.
   Photos are checked one at a time. Inspect the camera diagnostics; a refused source publishes
   no new draft.
4. Continue directly with the anatomical target, image-observation and starting-value editors
   below. The initial draft has no targets, observations or starts; ordinary fitting requires
   the completed evidence and at least two distinct initializations. The exact draft and
   complete acquisition report are available as downloads.

Beginning a valid acquisition replaces the selected prepared input and withdraws previous
authoring results, fits and garment handoffs. Changing capture files, model choices or board
declarations cancels work and invalidates a generated draft. Late reads and workers cannot
republish it, and clearing or cancelling never falls back to an older prepared-file selection.
Per-photo calibration edits have the same invalidation behavior. Selecting a replacement image
list clears its overrides, including when the replacement files have the same names. The original
default and override calibration texts are frozen before acquisition and remain available with
the manifest, choices, sheet, prepared input and complete report for exact replay.
Photographs remain local; the exact image bytes bound to the draft are verified again when displayed
beneath authored observations or a fitted frame. With lens correction enabled, these are the derived
PNGs. The page supplies them automatically to the image editor; selecting an original distorted
photo instead refuses the image check.

The portable `body_capture_catalogue` and incremental `BodyCapture` API can prepare the
ordinary `ftx-anny-body-fit-input/1` directly from 2–8 local PNG/JPEG photographs. It uses the
existing pure-Rust ChArUco detector and calibrated sheet-pose solver. Retain the exact converted
`.ftxbody` model, original `fabric-calib-sheet/1` sidecar and checked camera-calibration report.
Each photograph must match its effective calibration's lens, image dimensions and declared
clockwise rotation, with already-oriented stored pixels (EXIF orientation absent or 1).

The manifest (`ftx-body-photo-capture/1`) declares the ordered, unique image names, lens and
reference identities, rotation, stationary upright board's bottom-left world X/Z coordinates,
evidence for that placement and the corner IDs reserved for independent CHECK before acquisition.
The board remains in the world Y=0 plane. Every detected corner is retained; missing CHECK
corners, fewer than four FIT corners, failed pose checks or a mismatched camera epoch refuse
that image. Adding a refused image leaves the existing batch unchanged.

For independently calibrated photographs, use manifest `ftx-body-photo-capture/2`, retaining all
the shared/default fields above, and call
`BodyCapture::with_calibrations(manifest, default_calibration, sheet, overrides_json)` or the
browser's `WebBodyCapture.with_calibrations(...)`. The fourth argument is the exact JSON text of
this envelope:

```json
{
  "schema": "ftx-body-photo-calibrations/1",
  "overrides": [
    {
      "image": "side-portrait.png",
      "lens_id": "portrait-camera",
      "rotation_cw_deg": 90,
      "calibration_json": "the complete original checked calibration report text"
    }
  ]
}
```

There must be 1–8 overrides with unique exact filenames from the manifest. Images without an
override use the checked default explicitly. Every calibration is recomputed and checked before
the first photograph is decoded; image dimensions, original pixel rotation and optional
rectification are then resolved independently for each image. The stationary board, world frame
and held-out corner declaration remain common to the entire capture. Different lenses do not
create different body shapes or imply synchronized exposure times.

Both original and corrected multi-lens captures return `ftx-body-photo-capture-result/3`.
`acquisition.calibration_overrides_json` retains the exact envelope text, with its SHA-256 in
`calibration_overrides_sha256`; the parsed `calibration_overrides` also retains each original
calibration text. Each acquisition frame has a `calibration` receipt naming the effective lens,
rotation, dimensions, exact calibration hash and `shared_default` or `image_override` source.
The page downloads `body-photo-calibrations.json` and the individual
`body-photo-calibration-override-N.json` originals alongside the shared capture sources.
With no overrides, the existing `/1` manifest and three-argument constructor remain unchanged.

Inspect the actual model catalogue, then supply `ftx-body-photo-choices/1`: exact model hash,
age/gender, explicit fixed or bounded fitted shape controls, all six root choices and any
declared joint axes. Supply metric-scale and observation evidence. Native capture setup and
this API share the same catalogue and choice-to-model conversion. Ordinary model and capture
admission requires at least one fitted shape control. Zero fitted pose controls retain the same
declared fixed root and joints across every view; bounds, stillness and anatomical correctness
are not inferred from image appearance.

Add each image's original encoded bytes once and finish with the exact model and choices.
A `ftx-body-photo-capture-result/1` result retains the exact prepared `input` JSON string,
its hash, source declaration hashes, calibration, sheet, choices, detected corners, complete
camera FIT/CHECK diagnostics and image bindings. Distinct files with identical decoded pixels
refuse. Each still image has its own source clock: `still-image:<encoded-byte SHA-256>` at
timestamp zero, paired with its decoded pixel hash. These identities do not assert exposure
times, a synchronized burst or a static person; each frame has its own fitted pose.

For optional fresh-capture correction, add `"rectify": true` to the manifest before adding any
images. Camera detection and FIT/CHECK acceptance still run on each original distorted photo.
The shared Rust rectifier chooses the largest fully supported crop of the original-sized pinhole
grid and samples the source by bilinear interpolation. Focal lengths, the accepted camera pose and
the certified lens radius are unchanged; the principal point shifts by the crop origin and Brown
coefficients become zero. Unsupported borders are discarded, with no padding or extrapolation.
This makes the resulting camera and actual raster suitable for the existing silhouette editor.

After every successful `add_image`, call `take_image()` to receive the exact derived PNG before
adding the next source or calling `finish`. Each addition receipt's `rectification` describes the
original and derived cameras, crop, dimensions, encoded image hash and decoded pixel hash. Keep
each PNG under its recorded `image.image_name`. The final opt-in report uses
`ftx-body-photo-capture-result/2`; its prepared input binds those PNGs while frame identities and
acquisition evidence still name the originals. Files differing only outside the retained crop do
not become independent views. Omitting the option retains the original `/1` result and images
for a shared-lens capture; multi-lens captures use `/3` in either mode.

Correction applies only while preparing a fresh draft. Previously authored points, masks, weights
and starts are not moved to new coordinates. Author new observations on the corrected images, and
review that cropping has preserved the body regions you need. The ordinary native `fit-body`
command and portable fitter consume the resulting prepared input without a separate fit mode.

The successful result is an unfinished `CAPTURE_DRAFT` with `body_fitted: false`, empty
anatomical targets/observations and no starts. Continue with the existing model-target picker,
FIT/CHECK image observations and independent starting values before fitting. Preserve the
returned input string exactly when downloading or passing it between these stages.
Calibration uncertainty remains in the source receipt; it is not propagated into the body-fit
objective by this acquisition step.

Manifest, sheet and choices are each limited to 256 KiB; calibration, prepared input and
complete result to 16 MiB; model to 512 MiB; each image to 64 MiB encoded and 16 million
decoded pixels. Images are decoded and released one at a time, with at most eight frames and
128 million pixels across the batch. File-backed native captures and clip/window selection
retain their existing route.
For multi-lens captures, the complete original default, sheet, manifest and override source
documents must also fit within 16 MiB. Retaining the exact override text and its parsed source
receipt can increase the result size; the 16 MiB retained-source/result limits still apply.
Oversized or refused sources are never dropped to make a partial capture appear complete.

## Fit prepared observations in the local browser

The local photo page (`web/photo.html`), under **Fit one body shape across changing poses**, runs
this same articulated fitter through WebAssembly. Select the converted `.ftxbody` model and an
original `ftx-anny-body-fit-input/1` JSON file, then choose **Fit body from all frames**. The model
hash and array checks, authored shape/pose controls, multistart agreement, held-out residuals and
observability gates are shared with the native command. Sampled inline silhouettes are supported.
The browser does not fit cameras again or infer anatomical correspondences.

The same page now supports the complete prepared-input authoring sequence: declare anatomical
model targets, observe keypoints and silhouette slices, then edit starting values.
Open the exact model and prepared input, select explicit model locations, and use the picker’s
return button to apply them. Each step works on the current native-produced input snapshot, so
target changes can continue directly into observations, start previews and fitting without a
download/re-upload cycle. Each applied stage also offers the exact edited input as a download.

For an existing reviewed capture, `ftx measure capture-review ... --out NEW_DIRECTORY` now also
writes **`prepared-input.json`**. This is the immutable calibrated-observation snapshot already
checked while creating that review. Its byte count and hash are retained under `prepared_input`
in `review.json`; original path-bound `capture.json`, source receipts and copied images remain
available. Load the prepared snapshot in the photo page with the same model. Imported mask
constraints have already become inline sampled silhouettes.

After applying point or editable inline-silhouette corrections in that review, choose
**Download prepared input for browser fitting**. The resulting **`prepared-input-edited.json`**
uses the current reviewed annotations with the original checked cameras, image coordinates,
model configuration, tape observations and starts. Imported mask samples remain unchanged.
Select that edited snapshot in the photo page to fit the corrected observations without another
native preparation step. Both edited downloads preserve exact full-width frame timestamps.

Neither prepared snapshot rereads original files. If an image, camera, calibration or source
mask has changed, generate a fresh native capture review. `capture-edited.json` retains the
path-bound route for that recheck and for resuming annotations. Original `prepared-input.json`,
`capture.json` and preparation receipts remain unchanged; the edited snapshot is a new input,
not a new source-file freshness receipt.

The form exposes the same limits as the CLI: 1–100 accepted steps per start (default 50) and
1–1,000,000 model evaluations across all starts (default 100,000). Input text is limited to
16 MiB and converted model data to 512 MiB. Invalid UTF-8, unknown input fields, wrong model
identity and unsupported path-based capture requests refuse. Limits do not relax residual or
ambiguity thresholds. Cancel terminates the fitting worker; changing either source or a limit
withdraws the previous result and prevents an obsolete read or worker from publishing.

The result lists every initialization and residual check, including unsuccessful starts, and
retains the complete original Rust report. Download `body-fit-report.json`, `body-fit-input.json`
and the explicit work limits in `body-fit-options.json`. Inputs and reports are downloaded
without a JavaScript parse/serialize round trip, preserving full-width frame timestamps.
`REJECTED`, `AMBIGUOUS`, `UNOBSERVABLE`, `NOT_CONVERGED` and `BUDGET_STOP` outcomes remain
diagnostic reports with no accepted shape.

After acceptance, **Continue with this body in Pattern Workbench** opens a local workbench
with immutable snapshots of the original report and the exact selected model. Choose garment
and primary measurement evidence, then **Draft and check**. Under **Reuse an accepted image-fit
shape**, confirm that the received fit belongs to the current wearer before checking the body
or draping. Receiving a body never confirms that association; pending source reads cannot retain
an earlier confirmation. The ordinary Pattern-to-Material handoff carries the same model and
report after this explicit review.

The received-source panel provides the original downloads and a clear action. Manual model or
fit selection replaces only the corresponding received source. Source edits or page exit cancel
an unfinished transfer; another origin, tab or token cannot supply its contents. A completed
snapshot remains independent of later edits in the photo page. Serve the local pages over HTTP
for the handoff; the original report and model can still be selected manually in either workbench.

The ordinary accepted-shape checks apply before body inspection or draping. Predicted measurements
remain `MODEL_FIT`; this route does not add photo measurement records, promote readiness,
establish anatomical accuracy or qualify physical garment fit. Model bytes, observations and
results stay in the local browser, with no uploads or browser storage.

### Use the accepted body in Knitting

After fitting or reopening an accepted report, choose **Continue with this body in Knitting**.
Keep Photo open until both downloads appear. The new tab receives the original report and
model together. Photographs and separate tape comparisons stay in Photo. After delivery the
tab keeps its own snapshot, even if you change Photo's inputs.

- **4. Draft a garment** selects the body measurements workflow. Supply the original
  `fabric-measurements/1` file, confirm the wearer and choose a design. **Verify & Build ZIP**
  reports the sizing basis, measurement readiness and any readings to repeat. Expand the
  comparison to see signed model-minus-target differences. A verified ZIP can still show
  `NOT_READY`. Keep it private because it includes source evidence and the full report.
- **5. Drape a knit** needs a supported pattern, a material selection and the original
  measurements. Confirm the wearer here too. The solver checks the starting geometry and
  reports settling and contact separately. Models larger than 256 MiB exceed this route's limit.
- **8. Extract an ease shell** needs the matching model and report only. Confirm the wearer,
  choose a region, pose, skinning and ease, then extract. You can send the resulting
  `shell.json` directly to Section 4 for shaping. Geometry alone establishes no clearance or fit.

Changing a measurement file withdraws that section's confirmation and results.
**Clear Photo body and use local files** withdraws the pair and its dependent outputs.
If the report changes before delivery, reopen from Photo or clear the transfer explicitly.
The transfer limit is 16 MiB for the report and 512 MiB for the model.

## Compare independent tapes

Before capture, decide which dimensions to reserve. Record the instrument, landmark definitions,
clothing, pose, repeat count and maximum absolute error for each dimension privately. Keep those
measurements out of calibration, start selection, fitting and acceptance. A CHECK tape already
influences which shapes are accepted, so the page excludes both FIT and CHECK tapes.

1. In section 6 of the photo page, run a fit or choose the exact converted model and **Resume a
   saved accepted fit**. Leave predictions and the complete report closed until the trial is recorded.
2. Open **Compare independent tapes or inspect all body estimates**. Add each reserved dimension
   and compare the displayed path with your physical tape placement. The model uses rest stature
   and a 35° A-pose for section and path readings. Record any differences in the notes.
3. Enter one limit per dimension and the planned number of readings in millimetres, separated by
   spaces. Use `?` for every missed reading. Confirm the association and choose **Compare tapes**.
4. Save `independent-tapes.json` privately alongside the original report. Save failures too.
   **Show all estimates only** instead lists the full model catalogue in `body-estimates.json`.
   Changing the form or switching views withdraws the previous download. Clearing the trial leaves
   the accepted shape intact.

Error is model minus tape. The inclusive limit applies separately to every unrounded model reading.
Mean signed error and maximum absolute error use only comparable pairs for that dimension. A missed
repeat or unavailable model section stays in the planned count and prevents a pass. The download
includes model, report and input hashes. The prior-view flag only describes this loaded fit in this
page. It cannot establish that the experiment was blind. No comparison tape enters the solver,
garment workbenches or measurement records. A passing trial establishes neither a population
error bound nor garment fit.

## Construct the first capture input

Prepared capture and initialization snapshots now retain `capture_images`: the original encoded
image hashes, exact frame identities, dimensions and already-applied rotations. Fitting preserves
these bindings so **Inspect an accepted frame** in the photo page can check a locally selected
original photograph before drawing the fitted body over it. Use the original encoded frame, not
a resized or re-encoded copy. A source mismatch refuses the photograph; it does not replace the
accepted body or change its residuals. See [frame inspection](body-fit-mesh-review.md). Older native
capture reports retain the same capability through their original capture receipt. Prepared
coordinate-only reports with no image source cannot claim a verified photograph.

The first-capture constructor starts from an ordinary decoded-frame manifest, a saved accepted
lens calibration, the converted model, and an existing `ftx-charuco-sheet-reference/1`
declaration. It creates the capture and model configuration without copying selected-source
records, computing their hashes, or assembling separate pose-vector and joint maps by hand.
This bounded route uses one stream/lens epoch and one stationary upright ChArUco board. The
board declaration has the same sidecar, predeclared held-out corner IDs, world origin and
physical-placement evidence described under **Join reviewed capture sources locally** below.

```sh
ftx measure capture-init-review decoded/manifest.json --model /path/to/anny.ftxbody \
    --calibration accepted-calibration.json --reference stationary-board.json \
    --reference-id capture-board --out capture-setup-001 --json
# Open capture-setup-001/index.html, complete the form, and download capture-choices.json.
ftx measure capture-init /path/to/downloaded/capture-choices.json \
    --model /path/to/anny.ftxbody --out capture-input-001 --json
ftx measure body-target-review capture-input-001/input.json \
    --model /path/to/anny.ftxbody --out target-review-001 --json
```

The generated choices start incomplete. Supply age in years, the model's gender coefficient,
explicit scale/observation evidence, and two to eight eligible frame indices from the native
catalogue. Those indices identify the canonical manifest entries; timestamps stay native and
are shown as exact text labels. All chosen frames must belong to one stream and camera epoch
and match the checked calibration's oriented dimensions, rotation and supplied focal metadata.
Displaying a candidate does not establish that its sheet camera will pass acquisition.

The local setup page shows exact source-image copies and their native frame labels. Incompatible
frames remain visible with selection disabled. Add shape and joint controls from the converted
model's catalogue, enter their choices and bounds, and optionally add named independent tape
observations. All six root components are visible with their original fixed-zero choices; the
unselected shape defaults and rest-joint assumptions are also shown. New shape, joint and tape
rows start blank, so their values, axes and roles must be supplied explicitly.

**Check choices and prepare download** validates the complete form and makes a new choices file.
Pending or invalid edits immediately withdraw that download. **Cancel pending edits** restores
the last applied form; **Reset to original setup** restores the incomplete original choices and
removes the edited download. The page uses only its local script and copied images, with no
server, browser storage or upload. It does not estimate cameras or compute a body. `setup.json`
and the original `capture-choices.json` remain available for explicit JSON authoring; the same
native command validates either route. Downloaded choices keep the absolute setup path, so keep
that setup directory and its original local sources available when applying them.

To revise completed choices, reopen the original setup page and select the saved
`capture-choices.json` under **Reopen saved choices for this setup**. The file must retain that
setup's exact path and hash. The local loader checks the existing choices format and restores
the explicit frames, controls, tape observations and evidence for review; choose **Check choices
and prepare download** again to save revisions. It accepts UTF-8 files up to 256 KiB. Opening the
file chooser or beginning a replacement read withdraws the previous download. Cancelled,
unreadable, invalid or different-setup files leave the current form intact; the download stays
withdrawn until the form is checked again or pending edits are cancelled. Later edits,
cancellation, reset, a replacement file or leaving the page cancel pending reads.
A cached-page return keeps entered choices visible and the download withdrawn; use the
explicit Check/Cancel controls to continue. A canceled read is shown as canceled.
**Cancel pending edits** returns to the last choices
applied in this page, or to its original incomplete setup. Native `capture-init` still rechecks
the original sources, model and camera admission before constructing an input.

Choose shared shape controls by their exact catalogue names. Each choice either fixes a value
or fits a declared interval, for example the row structures
`{"name":"height","choice":{"mode":"fixed","value":0.5}}` and
`{"name":"height","choice":{"mode":"fit","lower":0.1,"upper":0.9}}`.
These illustrate the format, not recommended body values or bounds. Unselected shape controls
retain the converted model's defaults. Select at least one fitted shape control. Zero to eighteen
pose controls are supported; the ordinary aggregate parameter budget still applies.

Declare each of the six root components as fixed or fitted. Translations use metres and the
rotation-vector components use radians. Add an articulated joint only by its exact non-root
bone name, with an explicit unit axis in that bone's local frame and a fixed angle or fitted
interval. Unselected joints remain at rest. A fitted parameter does not supply an initial value:
the separate initialization editor remains responsible for every start and every frame's pose.

Optional independent metric observations use the existing `name`, `value_m`, `sigma_m`,
`evidence` and `partition` fields. Their functional names, values, uncertainties and FIT/CHECK
roles are preserved in the constructed input. No demographic choice or model default becomes
a measured value, and no model targets or photo observations are invented.

`capture-init` verifies the setup bytes, original manifest, current image/mask selection,
calibration, board declaration/sidecar and exact model again. It then runs the ordinary sheet
acquisition and native draft validation before publishing a new private directory. The generated
`input.json` is an ordinary source-bound `ftx-anny-capture-input/1`; `construction.json` records
its preparation. Original choices and setup remain available in the output. Source paths still
refer to the original local files, so this is not a portable capture archive.

The new input intentionally has empty anatomical targets, photo observations and starts. For
landmarks, define targets with `body-target-review`/`body-targets` and annotate them in
`capture-review`. For silhouette-only fitting, keep the target map empty and attach explicitly
sampled contours or a binary-mask manifest. Then author starts with `fit-start-review`/`fit-starts`.
Only ordinary `fit-body` can evaluate observability, convergence, ambiguity and held-out acceptance.
A constructed draft does not qualify physical print scale, anatomy, a fitted body or READY measurements.

## Review capture observations

Before running the model fit on a reviewed capture input, inspect its actual images and named
points locally:

```sh
ftx measure capture-review capture/input.json --out capture-review-001 --json
# Open capture-review-001/index.html and review every FIT/CHECK point and model target.
ftx measure fit-body capture-review-001/capture.json --model /path/to/anny.ftxbody \
    --mesh-out fitted-review-001 --json
```

The first command needs no body model. It reruns selection and camera checks, copies the exact
selected images, and overlays the supplied points at stored image coordinates without another
rotation or rectification. The table shows every name, FIT/CHECK assignment, pixel, sigma and
authored model target. Supplied silhouettes are shown as observed scanlines after the
existing calibrated-camera, lens-domain and interval checks. Imported mask constraints remain read-only;
inline constraints can be authored or corrected as described below. Dashed lines show sampled slices; thick segments
show foreground, and empty slices explicitly assert background. Every slice retains its original
FIT/CHECK role, axis, position, sigma and evidence. This does not validate the segmentation,
occluders or clothing against a body.
Before body annotation, expand **Review stationary sheet and camera** on every frame. Purple
circles show the original sheet observations; green crosses show the checked camera's projections.
The list retains each metric (x, z) position, observed/projected pixel, FIT/CHECK role and residual,
along with reference/lens identifiers and calibration/reference hashes. Verify that the points
actually identify the same stationary reference. Small residuals cannot establish flatness,
physical print scale or lens accuracy. This is read-only: correct the original reference input
before generating another review, preserving the predeclared held-out roles. No detector or
camera refitting runs in the page. The sheet SVG and script-disabled review remain available.

To correct a keypoint, select it in its table, then click that image or enter full-resolution
X/Y coordinates and choose **Apply coordinates**. The image transform accounts for display size,
scroll and zoom; numeric entry retains the supplied precision. Invalid/out-of-image values refuse.
Existing observations allow coordinates only: their names, sigmas and FIT/CHECK assignments stay
fixed. To start from an empty frame or add a missing observation, use **Place a new observation**:
choose the frame and an unused name already declared in `model.keypoints`, explicitly choose FIT
or CHECK and a sigma in `1e-6..1e6` pixels, then **Prepare new point**. Click that frame or apply
numeric coordinates. The target definition is shown for review; no anatomical mapping is inferred.
Duplicate names and more than 128 observations per frame refuse. Target definitions and all source
identities stay fixed. Correct annotations before fitting; do not tune held-out checks to a result.
To discard a mistaken correspondence, select it and choose **Remove selected observation**.
Resolve pending point/silhouette edits first. Other observations keep their names, targets, roles,
uncertainties and coordinates; the removed target becomes available for explicit placement again.
Reset restores the original complete point lists. Insufficient FIT evidence or failed CHECKs still
refuse. With no CHECK observations, the fitter instead reports an explicit no-held-out advisory;
acceptance then includes no independent image check. Do not remove CHECKs to improve a fit result.
Partial annotation drafts can be saved; the ordinary fitter still enforces observability, sufficient
FIT/CHECK evidence and acceptance. A saved draft does not establish a usable body fit.

To fit the applied annotations in the browser, download **`prepared-input-edited.json`** and
select it with the same converted model on the local photo page. To recheck original source
files, download **`capture-edited.json`** and create a new immutable native review:

```sh
ftx measure capture-review /path/to/capture-edited.json --out capture-review-002 --json
```

To continue annotation in the same local review page, use **Resume saved annotations** to load
its previously downloaded `capture-edited.json` (at most 16 MiB). The editor restores point lists
and editable inline silhouettes, including incomplete work, added or removed observations, and
their explicitly authored FIT/CHECK roles and uncertainties. It requires the same complete source
bindings, ordered frames, cameras, model targets, measurements, starts and other fit settings.
Imported mask constraints and frames without a checked calibrated camera remain read-only for
silhouettes. Review restored labels, coordinates and roles before using the edited prepared
snapshot or generating a new native review; loading a draft does not run the fitter or qualify
its evidence.

Opening the saved-file chooser, cancelling it, or starting a read withdraws both edited downloads.
Invalid, oversized, unreadable or different-capture files leave both applied annotations and
pending form edits intact. **Cancel loading** retains those edits; select a point or apply an edit
to continue. Any later editor action, reset, newer import or page exit prevents a delayed read
from replacing newer work. A successful load replaces pending edits with the checked saved input.

Pending/invalid edits or **Cancel placement** withdraw both edited downloads. **Reset all corrections**
restores the original point lists and inline silhouettes, removes in-memory additions, and revokes
both the corrected capture and edited prepared input.
Original files and preparation evidence stay unchanged;
SVG/report links explicitly refer to that original review. Nothing is stored in browser storage.
Browsers with JSON numeric-source and raw-JSON support preserve full-width integer identities,
including decoded timestamps, through edits and downloads. These opaque values are never converted
to approximate browser numbers. Without either capability, an input containing an integer outside
JavaScript's exact range still refuses editing; its original native review remains available.
Use an integer-preserving JSON tool in that case; do not round timestamps.
Native selection and fitting constraints, including selection-window timestamp overflow, still apply.

`review.json` says `PREPARED`, not accepted shape or READY. It retains the original input bytes'
SHA-256 and complete source/camera evidence. `capture.json` rebases only local paths and adds
`reviewed_sources_sha256`; the ordinary fitter rechecks that evidence and refuses later source,
selection-policy or sheet-point changes. It still needs the original images, masks, calibration,
reference and manifest at those paths; the review directory is not a portable capture archive.
All files are private (0700 directory, 0600 files on Unix), create-only, and the completion report
is written last. The original static review needs no scripts; editing uses its supplied local
`review.js`. Neither needs a server, network or installed viewer. Its content policy permits only
local images/scripts and no network connections. Visual agreement does not establish correct anatomy,
lens accuracy, observability or physical fit.

## Choose anatomical model targets locally

Before placing photo observations, define what each correspondence name means on the exact
converted model. The local target picker accepts either capture or prepared-fit input, including
an initially empty `model.keypoints` map:

```sh
ftx measure body-target-review capture/input.json --model /path/to/anny.ftxbody \
    --out target-review-001 --json
# Open target-review-001/index.html, select and name the model locations,
# then download body-targets.json.
ftx measure body-targets /path/to/body-targets.json --model /path/to/anny.ftxbody \
    --out target-input-001 --json
ftx measure capture-review target-input-001/input.json --out capture-review-001 --json
```

Orbit and zoom the mesh to inspect the intended side of the body. A surface selection retains the
actual triangle and its barycentric weights; a vertex selection retains its original model index.
Bone head and tail selections use the exact named rig endpoints. Give every target a reviewed
correspondence name that can then be selected in the photo editor. The preview is an **unfitted
rest shape**, using the declared fixed shape and midpoints of free shape bounds; its displayed
geometry is not a fitted person or an automatic anatomical definition. Choose the same physical
location consistently in every image. Do not infer a visible skin point from an internal bone
endpoint without an independently justified correspondence.

The picker can add targets and correct existing definitions. A name already used by an image
observation cannot be removed. The downloaded annotation contains only the target map and exact
source/model bindings. Native `body-targets` reloads the original input, verifies its byte hash and
the converted model's file and array hashes, and applies the target map through the ordinary
fitter's validation. It rejects missing observed names, duplicate physical locations, invalid
indices, unknown bones and invalid barycentric weights. It preserves the remaining input values,
including full-width decoded timestamps; capture paths are rebased to their original local files.
Neither command selects FIT/CHECK roles, changes measurements or computes a fit.

Both outputs require a new directory. `review.json` records the preview and its source identity;
`targets.json` records the applied annotations and new `input.json`. Original input bytes and
annotation files remain available in their bundles. Source files remain required when using the
reconstructed capture. If the original input changes, generate a new target review instead of
editing its recorded hash. The page uses local assets only and keeps edits in memory; pending,
invalid, cancelled or reset edits withdraw the previous edited download.

Use **Save applied target draft** to keep a nonempty partial target map as
`body-targets-draft.json`, then **Open saved target definitions** on the same review page to
resume it. Drafts use the existing `ftx-body-targets/1` annotation format and retain exact
source-path, source-byte and model bindings. The local reader accepts at most 256 KiB of strict
UTF-8 JSON and checks every definition against this page's mesh and rig before replacing any
work. Choosing a file, a pending read, a canceled chooser or an invalid file withdraws both
downloads. Selecting another target or changing the preview does not restore them; choose
**Apply target** or **Cancel pending edit** to resolve the import for retained definitions.
Invalid or unrelated files leave current definitions intact. Later edits, cancellation,
reset, another file choice or leaving the page cancel a pending read. After reopening, inspect
the definitions and apply a target; the completed download requires every observed name. The
native command continues to refuse incomplete maps. Saving a draft does not validate anatomy
or compute a fit, and unapplied picks remain unsaved.

### Declare targets in the local photo page

With a prepared `ftx-anny-body-fit-input/1` input, select it and its exact `.ftxbody` model in
`web/photo.html`, expand **Declare or correct anatomical model targets**, and choose **Open model target
picker**. This opens the same rest-mesh picker within the page. Vertex, surface and named bone
endpoint selection use the same native geometry and validation. Empty or incomplete
`model.keypoints` maps are allowed for review. Existing observed names with missing definitions
appear as **needs definition** and must be resolved before returning the completed map. All
camera, evidence, observation, start and budget checks still apply. Path-based capture input
continues to use native `body-target-review`.

Apply the individual target definitions in the picker, then choose **Use these targets in Photo
Workbench** to validate the complete map against the exact current input and model. The page applies
only `model.keypoints`; cameras, observations, FIT/CHECK roles, uncertainty, starts, source-image
bindings and full-width frame timestamps stay unchanged. Continue with observations and starting
values, then preview or fit using that same updated snapshot. Download `body-fit-input-edited.json`
to save the prepared result. Portable target drafts retain the existing annotation format with
an empty local source path; their exact source-byte and model hashes still bind them to this review.

The picker is isolated in an opaque-origin iframe. Only its current window and random channel
can return definitions, and Rust checks both source hashes before applying them. While it is open,
finish or close it before using observation, start or fitting actions. **Close picker / cancel unapplied targets**
discards unapplied definitions while preserving the last applied prepared snapshot. Opening or
editing targets withdraws earlier previews, fits and garment handoffs; changing sources, cancelling
or leaving the page prevents an old file read, worker or picker from publishing later. This is
manual correspondence authoring, with no inferred anatomy, fitted person or measurement-readiness
promotion. The ordinary wearer confirmation still applies when reusing any later accepted fit.

## Author and inspect starting poses before fitting

Once the photo observations and any anatomical targets are reviewed, inspect every declared
initialization in the calibrated image frame:

```sh
ftx measure fit-start-review capture-review-002/capture.json --model /path/to/anny.ftxbody \
    --out start-review-001 --json
# Open start-review-001/index.html and inspect every start and frame.
ftx measure fit-body capture-review-002/capture.json --model /path/to/anny.ftxbody \
    --mesh-out fitted-review-001 --json
```

This evaluates the actual declared shape and pose vectors through the ordinary native body model,
without optimization. The page shows each initial posed mesh over its checked source image,
observed keypoints, projected targets, and supplied silhouette slices. Parameter names and values,
residuals, contour comparisons and projection refusals are retained for every start/frame. Rectified
cameras show a wireframe; distorted cameras show individually projected vertices so straight screen
edges do not falsely represent lens distortion. Hidden surfaces remain visible in this diagnostic
view. The corresponding full initial meshes can be downloaded as OBJ files.

A misplaced start remains visible as a diagnostic: points behind the camera, missing foreground
coverage and residuals beyond the fitter's acceptance threshold are not omitted or renamed a pass.
Malformed observations, duplicate starts, missing frame identities and values outside the strictly
interior parameter bounds still refuse through the same preparation function used by the fitter.
The review checks source and model identity again, preserves exact original input bytes, and writes
`review.json` with `INITIALIZATION_REVIEW`, never an accepted body. Prepared-coordinate input works
without source photos; `--silhouettes MANIFEST` accepts the same explicit mask import as fitting.

The page also provides named controls for the shared shape and each frame's pose. Every control
shows its declared bounds and units: root translations are metres, rotations and joint angles are
radians, and shape controls are model coefficients. Add a start, enter its values, and apply it;
copy a start when preparing another initialization, then change it enough to make the starts
distinct. The optional midpoint action is an explicit initial guess inside the declared bounds,
not a pose estimated from the photographs. Up to four starts can be retained.

In the generated offline review, **Fixed pose by photograph** lists the declared pose controls
for each source frame. To prescribe a control, check it, enter an interior value and record
the independent evidence for that frame. Uncheck a control to release it. **Apply constraints
and reconcile all starts** copies the prescribed coordinates into every initialization and
keeps each free coordinate's current value. If two starts would become duplicates, cancel the
edit and choose distinct values for a free coordinate before reapplying. You can save fixed
constraints as a draft before entering any starts. The fit treats them as caller assumptions.

An input with `fit.starts: []` or one valid start can be opened for authoring. The empty case does
not generate a placeholder body. Downloading and applying a completed initialization set requires
the ordinary fitter's two to four distinct, strictly interior starts. Incomplete fields, bounds
violations and duplicate starts withdraw the downloads; cancel and reset discard pending edits.

After applying two to four complete distinct starts, **Download prepared input for browser fitting**
saves `prepared-input-edited.json`. Select it with the same converted model in the local photo
page to run the ordinary body fitter directly. The download applies the edited starts and any
explicit per-frame fixed constraints to the native `prepared-input.json` snapshot. Cameras, observations, imported mask samples,
model settings, metric evidence, uncertainty and FIT/CHECK roles stay fixed. Native frame ordinals
map each pose back to its exact original frame identity, including full-width timestamps.
The original snapshot and displayed previews remain unchanged. If the browser cannot preserve
those numbers exactly, the prepared download is withheld with an explanation; initialization
annotations and draft editing remain available for the native route below.

After applying a valid first start, **Save applied start draft** preserves it in
`body-starts-draft.json` even before a second start exists. Reopen the same review page and
choose that file under **Reopen an applied start draft for this source** to continue. The
existing annotation format retains the exact source/model/capture/silhouette bindings and
native frame ordinals. The local loader accepts UTF-8 files up to 256 KiB, checks every value
and refuses different bindings without replacing current work. Opening the file chooser withdraws
downloads, including during a slow read or after an invalid or canceled file selection.
Choose **Apply this start** or **Cancel pending edit** to restore downloads for retained values.
Pending edits also withdraw downloads; only applied values are saved. After loading, review
the starts and choose **Apply this start** before preparing completed annotations or browser input.
A one-start draft still refuses fitting and native materialization; add a distinct second start
to prepare either complete download. Original previews stay unchanged, and later editor actions cancel pending file
reads. Leaving the page cancels reads and withdraws downloads; a cached-page return retains
entered values and exposes the same explicit Apply/Cancel recovery controls.

The generated review's mesh and image overlays remain the **original** preview while values are
edited. You can evaluate the edited declaration directly in the local photo page, or materialize
it and generate a fresh native review.

### Observe keypoints and contours, then continue directly to fitting in the local photo page

Select the exact converted model and a prepared input in `web/photo.html`, then choose **Open
observations**. The input may have empty observations, no anatomical targets and no starts;
its calibrated cameras must already be declared. Add explicit silhouette slices or import binary
masks to fit without landmarks. Anatomical targets are required only for named keypoint observations;
the editor lists those authored names and definitions without inferring anatomy or adding targets.
Initialization authoring and fitting require actual attached silhouettes when the target map is
empty. Independent FIT evidence must identify the selected shape and pose controls; silhouettes
do not resolve an otherwise unconstrained shape/depth gauge. A known fixed pose can be declared
with no free pose controls, while every start still identifies every original frame.

For a frame with retained `capture_images`, select its original encoded photograph and choose
**Verify and show photograph**. The native decoder checks its hash, exact frame identity,
dimensions and recorded rotation before enabling image clicks. A resized or re-encoded copy
refuses. Displayed pixels are already oriented: there is no second rotation or lens transform,
and clicks account for the displayed canvas size. Select a declared target and click its observed
location, or enter its stored x/y pixel coordinates directly. Coordinate-only inputs remain
editable without a verified photograph.

Each new observation requires an explicit pixel uncertainty and FIT or CHECK role. Existing
uncertainties and roles stay fixed; coordinates can be corrected and points can be removed.
Changes across targets and frames remain pending until **Check and apply all observations** checks the
whole draft through the ordinary native camera, target, coordinate and uncertainty rules.
Missing or invalid fields refuse the application. Keep CHECK evidence independent and
predeclared; this editor does not justify tuning observations to a fitted body's residuals.

After applying, download the exact prepared snapshot or open the initialization editor below.
Both editors use the same current input: applying starts preserves observed points, and returning
to observations preserves the applied starts. Each application binds that current input and model
by their exact hashes. Frame timestamps and all untouched fields remain native, including
full-width integers. Preview and fitting consume this same snapshot without uploading it or
requiring a download/reselection cycle. Ordinary fitting gates and MODEL_FIT provenance remain
unchanged.

Pending changes withdraw old previews, fits, handoffs and downloads. Apply or cancel them before
switching editors or fitting; cancellation restores the last applied values. Opening or cancelling
a source chooser retains the work and blocks outputs until explicit recovery. Actual source
selection clears the editors, and **Restore original input** restores both observations and starts
from the selected uploaded file. Original photographs, cameras, imported-mask silhouettes, tapes and
model target definitions remain fixed; use the native capture workflow to revise those sources.
Manual contours can be authored in the same editor as described under **Author sampled silhouettes**.

### Edit and preview starts in the local photo page

Select the converted model and prepared input in `web/photo.html`, then open the initialization
editor. It reads the named shape controls and per-frame pose controls from the checked native
model, including their units and exclusive bounds. Add an explicit start, copy one as a draft,
edit the named values, or remove a start. Applying sends the complete proposed starts through
ordinary native validation before replacing the page's active prepared input. Observations,
cameras, target definitions, FIT/CHECK roles and original capture bindings stay fixed.

The edited input can immediately be previewed or fitted in the same page and downloaded for
native reuse. A zero-start source can be opened for authoring; one applied start can be saved
and previewed; fitting still requires two to four distinct complete starts. Frame ordinals are
joined to their full-width identities in Rust, so even timestamps beyond JavaScript's integer
precision remain unchanged. Opening an editor without edits retains the original source bytes.

Pending or invalid edits withdraw stale fits, previews and downloads. Apply validates every
start atomically; cancellation returns to the last applied values, and reset restores the
original selected input. Opening or cancelling a source file chooser retains current edits and
blocks outputs until you apply or cancel pending edits; selecting a different input or model
withdraws the editor. Each browser application binds the exact current input and model hashes,
and a newer edit cancels an in-flight application. Cancelled reads and obsolete worker responses
cannot restore old values or results. Downloaded snapshots remain independent of later edits.
Editing starts does not change fitting acceptance or establish anatomical or physical fit.

Select the converted model and the current prepared input in `web/photo.html`, then expand
**Inspect a declared starting pose before fitting**. Choose the start and frame and select
**Preview declared starting pose**. Frame numbers follow the original prepared input's frame
order; the result shows the exact decoded identity and the actual start/frame counts. This works
with an edited prepared snapshot from the initialization editor and avoids a native
materialize/review cycle for each visual check.

The real model evaluates only that declared shape and pose, without optimization. Review its named
parameter values and bounds, the projected mesh, and every FIT/CHECK keypoint and silhouette
comparison. Large residuals remain visible at their stored precision in the comparison table;
failed projections retain the observations and an explicit unavailable result. Model or coverage
refusals remain diagnostic entries. A missing usable mesh produces a JSON review without an OBJ,
so an invalid guess cannot masquerade as valid geometry. Distorted cameras retain the existing
vertex-only drawing. If the input retains `capture_images`, select the original capture photograph
to inspect it behind the projections using the same local source-image verification as
[accepted-frame inspection](body-fit-mesh-review.md#show-the-original-capture-photograph).

The result is labelled `INITIALIZATION_REVIEW`. It does not run fitting, accept a body, create
measurement records or enable garment reuse. A valid single declared start can be previewed;
an empty source has no pose to evaluate. Ordinary fitting still requires two to four distinct
complete starts. Revise starts in the page's initialization editor and apply them before previewing
again; the preview itself does not change authored values or CHECK evidence. The separate native
initialization editor and its prepared snapshots remain supported. Do not tune initializations
to held-out residuals.

The frame JSON is downloaded unchanged from Rust, retaining exact frame identities and input/model
hashes; OBJ coordinates remain unrounded metres. Input/model limits are 16 MiB and 512 MiB, with at most 100,000 vertices
and 200,000 faces in the preview. Fitting work-limit controls are not used by this action. Changing
the selected start/frame, replacing a source, cancelling, starting a fit or leaving the page
withdraws the old preview and photograph; delayed reads or workers cannot restore them. A preview
refusal or cancellation preserves any separately accepted fit already displayed. Its garment
handoff continues to use that original accepted report, never the initialization preview.

### Reevaluate edited starts natively

Download `body-starts.json`, materialize it, and generate a fresh review:

```sh
ftx measure fit-starts /path/to/body-starts.json --model /path/to/anny.ftxbody \
    --out starts-applied-001 --json
ftx measure fit-start-review starts-applied-001/input.json --model /path/to/anny.ftxbody \
    --out start-review-002 --json
# Inspect the new projections before fitting starts-applied-001/input.json.
```

The annotation contains only start values, source/model bindings and native frame ordinals.
Native code maps those ordinals back to the original exact frame identities, preserving timestamps
beyond JavaScript's integer range. It verifies the source input bytes, converted model and capture
sources again before changing `fit.starts`. It preserves observations, model targets, parameter
bounds, uncertainty and FIT/CHECK assignments; capture file paths are rebased to their original
locations. A separate `--silhouettes` option is also bound to its exact imported evidence. Applying
the download materializes those additional slices inline, so the resulting input retains the
reviewed constraints without requiring the old command-line option. Existing constraints remain
intact. The new private directory contains `input.json`, the exact annotations and original input,
and a final `starts.json` receipt.

It also writes **`prepared-input.json`** for the local photo page's body fitter. This snapshot
contains the starts just applied, the cameras checked in this invocation, the exact native frame
identities and all inline or imported silhouette samples. `starts.json` retains its byte count
and SHA-256. After reviewing the updated starts, select this new snapshot and the same model in
the photo page; no additional capture-review round is needed merely to prepare browser input.
The earlier capture review's snapshot still contains its original starts. Keep `input.json` for
the native route, which rechecks original capture sources on use. Portable snapshots do not
follow file paths or recheck source images. Applied start or observation edits can be exported
from their respective review pages while retaining the rest of that page's prepared context.
Changed photographs, masks, calibration or other source-bound inputs require a fresh native
review. Publishing an edited snapshot does not run the fitter or accept a shape.

Keep predeclared CHECK observations fixed; this preview does not authorize fitting to their residuals.
The original input download retains its original relative paths and belongs at its original
location. Source images are copied privately for review, but the directory is not a portable
capture archive. Inspecting a start establishes neither observability nor anatomical accuracy;
ordinary `fit-body` remains responsible for convergence, ambiguity and held-out acceptance.

## Input structure

### Join reviewed capture sources locally

The same command also accepts `schema: "ftx-anny-capture-input/1"`. This joins
the existing decoded-frame selector and checked sheet-pose cameras before fitting.
It has `video_manifest` (relative local path), `reference_id`, the same `model`
configuration below, and `fit` with the same schema, evidence, measurements and
starts. Each `fit.frames` entry instead contains:

```json
{
  "source": {"...": "one exact selected_sources entry from video-select"},
  "lens_id": "the declared calibrated lens",
  "calibration": "calibration.json",
  "calibration_sha256": "SHA-256 of the exact accepted calibration report",
  "reference": "sheet-points-for-this-image.json",
  "keypoints": [{"name":"reviewed_target", "pixel_px":[640,480],
                 "sigma_px":1, "partition":"fit"}]
}
```

Relative paths resolve from the capture document except the video manifest's own
image/mask paths, which remain relative to that manifest. Copy each complete
`selected_sources` entry from `video-select`, preserving its decoded timestamp,
already-applied rotation, image/mask hashes and lens epoch. The reference is the
original `ftx-sheet-pose-input/1` document **without inline intrinsics**, as used
with `sheet-pose --calibration`. Its `image` must equal that selected source's
image label, and it must include at least one predeclared held-out sheet point.
The source record retains both original file hashes and the decoded grayscale
buffers used for selection; re-encoding a file therefore requires a new review.
These person/sheet masks govern sharpness selection. They add no body silhouette
constraints; optional fitting silhouettes require the separate review below.
Every frame uses the same stationary `reference_id`. The calibration must match
the declared lens, oriented image dimensions and rotation; one stream/epoch
cannot silently switch calibration. Declared focal metadata, when present,
must equal the checked calibration's focal lengths.

For the first review, copying those full records and computing calibration hashes is optional.
Use an explicit frame declaration instead:

```json
{
  "frame": {"stream":"camera-1", "timestamp_us":133333},
  "lens_id":"the declared calibrated lens",
  "calibration":"calibration.json",
  "reference":"sheet-points-for-this-image.json",
  "keypoints":[]
}
```

Run `capture-review` on this new, unbound input. It resolves only the exact declared timestamps
through the current selector, verifies the declared calibration and sheet references, and writes
complete `source` records and `calibration_sha256` values into `capture.json`. The original input
and bytes remain in the review evidence. Add observations in the local page, download the edited
input, and make its next review before fitting as above. Model targets, measurements, starts and
their frame identities are still caller-authored; no pose or anatomy is guessed.
Declare exactly one of `frame` and `source`. Supplied hashes must match. Full source records still
require hashes. Frame declarations cannot be fitted directly or used in an input with an existing
`reviewed_sources_sha256` binding; use the complete replay for that route. Unselected/missing or
duplicate identities refuse instead of substituting another view.

### Acquire the stationary sheet directly from selected images

For a printed ChArUco sheet, each frame's `reference` may instead be an explicit acquisition
declaration. This removes the need to transcribe sheet corner pixels into a separate JSON file:

```json
{
  "schema": "ftx-charuco-sheet-reference/1",
  "sheet": "calib-sheet-a4.json",
  "held_out_corner_ids": [0, 6, 35, 41],
  "board_bottom_left_xz_m": [-0.1, 0.4],
  "stationary_upright_evidence": "The original board is fixed upright; its print scale and unchanged placement were checked before capture."
}
```

Use the original sidecar from `ftx measure calib-sheet`. Declare at least four distinct held-out
corner IDs before acquisition; every declared CHECK corner must be detected, together with at
least four FIT corners. The example IDs belong to the default A4 board. The native ChArUco
detector runs on the exact selected image with its already-checked lens. Every detected corner
is retained; camera fitting never trims CHECK points or changes their role to rescue a result.
The ordinary sheet-pose residual and geometry gates still decide whether the camera is usable.
Acquisition uses the shared photo boundary's limits of 64 MiB encoded and 16 million decoded
pixels per selected image; it never resizes a frame or rescales its calibration to fit that budget.

`board_bottom_left_xz_m` is the world `(x, z)` location, in metres, of the **outer bottom-left
corner of the printed chessboard**, not the paper corner or an inner chessboard intersection.
The board must be upright and fixed in the plane `y = 0`, with printed right aligned to world
`+x` and printed up aligned to world `+z`. All acquired frames must use the same sidecar bytes
and bottom-left location. Detection does not verify these physical assumptions. The evidence
field records the operator's declaration; no gravity direction, print scale or stationarity is
inferred from the image.

`capture-review` displays the acquired FIT/CHECK points through the existing stationary-sheet
overlay. Its evidence retains the original sidecar, all detections, detector identity, exact
image/sidecar hashes and generated metric correspondences. `capture.json` rebases the sidecar
path; the reviewed source binding covers the complete acquisition. Subsequent review or fitting
reruns detection and refuses changed images, sidecars, declared partitions, board placement or
calibration instead of refreshing an old approval. Original file-based references retain their
existing behavior. No external detector, network request or body model is needed for this step.

The command reruns selection on current pixels, requires every requested source
to match exactly and still be selected, recomputes the retained calibration and
sheet pose, and then calls the unchanged articulated fitter. Original capture,
selection and camera evidence stay in `capture_input` in the fit report. A
changed image/mask, stale lens/calibration, failed camera or missing source
refuses before fitting or publishing output. This does not authenticate caller
labels or prove that the physical reference stayed stationary.
Individual JSON sources are limited to 16 MiB; the retained capture evidence is
limited to 4 MiB before model loading/fitting. Use a shorter reviewed decoded
manifest when that budget is exceeded; no frames or evidence are silently dropped.

Capture two or more sharp views with the same fixed, flat metric reference and
stable lens settings. Decode locally with original presentation timestamps and
apply orientation consistently to images, masks, keypoints and calibration;
the local FFmpeg boundary and manual mask/correspondence review remain explicit steps.
Choose fit/held-out observations and supported model targets before fitting.
Independent poses may differ between images. Sharpness selection never asserts
stillness; use the separate still-window/triangulation tools only for a reviewed
stationary region or synchronized capture. Keep independent tape evidence for
scale/shape observability. No accepted image fit makes measurements READY or
establishes real-body accuracy or garment fit.

With `--mesh-out NEW_DIR`, the existing local review also includes hash-checked
copies of these original images under the observed/fitted overlays. They remain
private workspace files (0700 directory, 0600 files); no images are embedded into
Git or uploaded. If an image changes during fitting, review publication refuses.
The existing 256 MiB complete review budget applies, including source images.

Use [`ftx measure video-decode`](video-frame-selection.md#import-a-local-phone-clip) to
prepare a clip for selection. Its strict request declares the chosen video
stream, camera epoch and clockwise turn; it snapshots the original clip locally,
checks every original PTS against the actual decoder log, and writes `frames.json`
with the oriented images. Use `video-mask-review` to author person/sheet sharpness
regions locally and `video-masks` to materialize their binary masks. Run `video-select`
on the resulting manifest, then use that selection in the capture declaration above.
You can also supply the original manifest's named binary masks or explicit
`{"rect_px":[left,top,width,height]}` sampling regions as documented in the selection guide.

Choose the actual display transform from the acquisition and verify it against
the source. Apply that same orientation to reviewed masks and coordinates;
calibrate the exact orientation, resolution and lens setting. The importer does
not infer masks, body correspondences, calibration or camera stationarity.
FFmpeg and ffprobe must be installed locally for this command; they are external
executables, not linked libraries or requirements for prepared-image workflows.

For an independently prepared decoded manifest, retain the original source,
probe, command and decoder log. Check the complete decoded PTS sequence against
the probe; refuse missing, duplicate or negative timestamps instead of deriving
them from frame rate. Keep the exact source ticks and timebase when converting
to microseconds, without shifting the stream origin. File names are transport
labels only: FFmpeg's `image2 -frame_pts 1` can wrap large timestamps in some
versions, so a timestamp-looking filename is not evidence of frame identity.

For the original prepared-coordinate input, the top-level document has exactly
`schema: "ftx-anny-body-fit-input/1"`, `model`, and `fit`.
Unknown keys, missing fields and misspelled parameters are errors. Vectors use JSON arrays,
not objects with x/y/z keys. Use the same model topology and correspondence definitions in all
images; there is deliberately no automatic mapping from a detector's "shoulder" to a mesh vertex.

The `model` object specifies:

| Field | Contract |
|---|---|
| `model_sha256` | Exact lowercase file digest, obtainable with `sha256sum` or `shasum -a 256` |
| `age_years`, `gender` | Fixed Anny inputs, 0–110 years and 0–1 respectively; not inferred |
| `fixed_shape` | Optional map of fixed phenotype/local-change values |
| `shape_parameters` | Ordered array of `{name, lower, upper}` for the shared variables |
| `root_translation_m`, `root_rotation_rad` | Optional fixed root translation and rotation vector, both defaulting to `[0,0,0]`; named free pose parameters override their respective components |
| `joints` | Optional map from exact bone label to `{axis: [x,y,z], angle_rad: 0}`; axis is a unit vector in that bone's **local rest frame**, not a world axis |
| `pose_parameters` | Ordered array of `{name, lower, upper}` used in every frame; a frame's `fixed_pose` can fix a named subset; `[]` keeps the same declared root/joint values fixed across views |
| `keypoints` | Map from correspondence name to an explicit vertex, triangle-surface or bone target |
| `measurements` | Ordered array of requested rest-body tape functional names |

Shared shape names are `height`, `weight`, `muscle`, `proportions` (within 0–1), or exact
local-change labels from the converted model (within -1–1). `height` and `weight` are Anny
phenotype controls, **not** metres or kilograms. A free shape value cannot also be fixed.
Unselected phenotype controls remain at 0.5; unselected local changes remain at zero unless
explicitly fixed. These defaults are conditional model assumptions, not observations.

Pose names are `root_x_m`, `root_y_m`, `root_z_m`, `root_rx_rad`, `root_ry_rad`, `root_rz_rad`,
and `joint:EXACT_BONE_LABEL`. A free joint needs a corresponding `joints` entry defining its
axis. The root rotation's three components are an axis-times-angle vector, not Euler angles.
Joint angles and root rotation components use radians within +/-pi; root translation bounds
are finite metres within +/-1e6. Choose physically meaningful tight bounds around the starting
estimate, not enormous ranges that make finite-difference perturbations leave the camera domain.
Every free parameter starts and remains strictly inside its bounds: no silent clamping.

### Prescribe different known poses in individual frames

Each `fit.frames[]` record may include an explicit subset of the existing pose controls:

```json
{
  "fixed_pose": {
    "values": {"root_y_m": 0.1, "joint:arm": -0.4},
    "evidence": "Explicit independently supplied placement and arm angle for this frame"
  }
}
```

This is a fragment to add to a complete frame, and the names must already appear in
`model.pose_parameters`. The map must be nonempty, every value must be finite and strictly
inside its declared bounds, and the evidence text must identify the supplied assumption or
source. Different frames may fix different subsets to different values. Omission preserves
ordinary fitting of all listed pose controls in that frame.

Every start still carries the full ordered pose vector for every frame. Its fixed entries
must equal that frame's declarations exactly; disagreement refuses rather than overriding
the start. Fixed entries are excluded from optimization and the free-parameter rank test.
They remain exact in accepted poses and have zero multistart spread because they are
constraints, not because their physical uncertainty is zero.

A frame containing only CHECK observations becomes usable when all its pose controls are
explicitly fixed. Its observations can reject the final body, but cannot move the fitted
shape or improve the FIT-data rank. Any still-free control in a CHECK-only frame remains
unobservable. The native and local Photo Workbench start editors label and lock fixed
entries, retaining them when adding, copying or taking midpoint guesses for free controls.
Capture preparation, accepted-frame review and downstream body reuse preserve the original
declarations and evidence. This is conditional numerical fitting, not measured pose accuracy.

Keypoint targets have one of these forms (syntax examples, not anatomical mappings):

```json
{
  "marked_surface_point": {"kind": "vertex", "index": 123},
  "interior_surface_point": {"kind": "surface", "face": 42, "barycentric": [0.2, 0.3, 0.5]},
  "named_joint_head": {"kind": "bone_head", "bone": "EXACT_BONE_LABEL"},
  "named_joint_tail": {"kind": "bone_tail", "bone": "ANOTHER_EXACT_BONE_LABEL"}
}
```

Vertex indices are zero-based final-model indices, not MakeHuman base-mesh indices. Bone heads
and tails follow the same forward kinematics as the skinned surface. Unknown or out-of-range
targets, non-unit axes and duplicate target definitions under different names are refused.
Surface targets use the triangle's original vertex order and nonnegative weights summing to one
within `1e-12`; weights are never silently normalized. The target interpolates the three **posed**
vertices, so an interior point follows actual skinning instead of a blended rest-frame transform.

The `fit` object has exactly the `ftx-body-fit-input/1` contract:

| Field | Contract |
|---|---|
| `schema` | `ftx-body-fit-input/1` |
| `metric_scale_source` | Nonempty receipt for the shared calibrated camera frame/scale |
| `observation_evidence` | Nonempty source and correspondence-definition receipt |
| `frames` | 2–8 frames, each with `frame: {stream, timestamp_us}`, `camera`, `image_size_px`, `rotation_cw_deg`, and `keypoints` |
| `measurements` | Up to 32 `{name, value_m, sigma_m, evidence, partition}` tape targets |
| `starts` | 2–4 distinct `{shape: [...], poses: [{frame, values: [...]}]}` initializations |

Each frame's keypoints are `{name, pixel_px: [x,y], sigma_px, partition}`. Partitions are
`fit` or `held_out`, chosen before fitting. Image dimensions and pixels are full-resolution
and already oriented; `rotation_cw_deg` records a rotation already applied, not one the tool
should perform. Calibration must describe that same orientation, crop and resolution.
Camera representation is the shared format documented in `triangulation.md` and produced by
`sheet-pose`. World coordinates are metres, z up; camera coordinates are right/down/forward.
The Anny body's +X is its left and it faces -Y before root placement.

Pose arrays are attached by decoded frame identity, never by whichever order a file happened
to use. Shape/pose vectors follow the declared parameter-array order. Keypoint names map to
targets by name; the report preserves the canonical sorted correspondence layout.

Tape values and sigmas are **metres**, unlike existing measurement JSON's millimetres. Supported
functionals are the 21 `ftx-body::TAPE_FIELDS` names, including `stature`, `chest`, `waist`, `hip`
and `arm_length`. Stature is the rest mesh's z extent; other functionals reuse the existing
body tape implementation at its standard 35-degree A-pose. They do not change as image poses
move. Give actual independent tape evidence, not a size-chart guess masquerading as tape.
Only the functionals explicitly requested in the model configuration must be available.
For example, a missing head section does not invalidate independently available waist or
stature targets. A requested unavailable functional rejects the fit with its name in the
attempt diagnostics; it is never omitted, set to zero or replaced by a prior. Accepted
output still contains exactly the requested predictions in their declared order.

## Author sampled silhouettes in capture review

The local capture-review page can author body-contour constraints directly on the selected images,
without first preparing a separate binary mask. These constraints describe the visible body contour
at explicit sampled lines. They are separate from the person/sheet regions used for video sharpness.

The ordinary **photo page** also supports these constraints for prepared
`ftx-anny-body-fit-input/1` inputs. Open the observation editor and select a frame, then use
**Sampled silhouette in stored pixels** to add or correct slices. The editor shares its exact prepared
snapshot with keypoint and initialization editing, so **Check and apply all observations** returns
one input that can immediately be previewed, downloaded and fitted. A separate native capture-review
round is not required for this prepared-input route. Inspect the selected frame's original verified
image before picking endpoints, or enter coordinates directly in its stored pixel frame.

Contour edits are explicit: replacing the slices changes only that frame's manual silhouette;
removing all its contours requires the removal control. Frames with imported mask receipts remain
read-only. Checked Brown cameras permit manual contours in their original oriented pixels.
Existing slices keep their declared role and uncertainty
when endpoints are corrected. Switching frames retains drafts; cancelling pending observations
restores the last applied snapshot. Pending edits invalidate previews, fitting results and garment
handoffs until applied or cancelled, and stale worker replies cannot replace newer work.

Choose a frame in the silhouette editor, then declare a horizontal or vertical slice, its fixed
full-resolution pixel coordinate, FIT or CHECK role, and contour-location sigma. Explain the
contour definition and the treatment of clothing and occluders in the evidence field. Add each
foreground interval by its two endpoints, either numerically or by picking endpoints on that
frame's image. Horizontal slices hold Y fixed and describe X intervals; vertical slices hold X
fixed and describe Y intervals. Display scaling and zoom do not change stored coordinates.

Keep separate intervals for disconnected foreground, such as gaps between limbs. An explicit
empty interval list asserts background on that slice. A complete silhouette needs at least one
foreground slice; background-only or unfinished drafts cannot become valid contour evidence.
The existing native limits apply: 1–64 unique slices, up to eight ordered, disjoint intervals per
slice, in-image coordinates, nonempty evidence, and sigma in `1e-6..1e6` pixels. The editor
refuses crossing, touching or out-of-order intervals instead of merging or clipping them.

Existing slice edits preserve their axis, fixed coordinate, FIT/CHECK role and sigma while
correcting endpoints. Remove an unwanted inline slice explicitly. Pending or invalid changes
withdraw the corrected-input download; cancel returns to the saved draft, and reset restores
the complete original input. Changes remain in memory until you download `capture-edited.json`.
Run `capture-review` on that downloaded document in a new output directory, then pass the reviewed
capture to the ordinary fitter. Source identities, calibration and model-target definitions remain
unchanged, and the native fitter still owns observability, optimization and acceptance.

Authoring uses the checked camera attached to the original oriented pixels. Brown radial and
tangential distortion are preserved, and every foreground endpoint must lie in the certified
lens domain. Do not zero lens coefficients or rectify only part of the evidence. Frames supplied
by a silhouette-mask manifest remain read-only so edits
cannot replace or detach their source-bound evidence. Other frames may use explicit inline slices.
Choose held-out lines before fitting. A plausible outline, a successful download or agreement on
the sampled lines does not establish anatomical correctness or physical fit.

## Silhouettes from calibrated masks

Review these constraints before loading a body model or fitting:

```sh
ftx measure capture-review capture/input.json --silhouettes masks/manifest.json \
    --out capture-review-with-masks --json
# Review capture-review-with-masks/index.html, then fit its capture.json without another mask flag.
```

The flag adds an absolute `silhouettes` manifest path to the replay capture document. A capture
document may instead declare that path itself, relative to the document. The flag cannot replace
an existing declaration, and masks cannot replace inline silhouettes. The ordinary fitter rereads
the manifest and masks; the review's source digest binds manifest bytes, samples and decoded mask
hashes, so later changes refuse. Keep the original mask files available. Captures without a mask
manifest retain their original source-digest calculation. Original input bytes and masks stay unchanged.
The masks used for video-selection sharpness remain separate from these body constraints.

For prepared ordinary observations, the original direct fitting route also remains available:

```sh
ftx measure fit-body observations.json --model /path/to/anny-0.6.1-default.ftxbody \
    --silhouettes masks/manifest.json --out silhouette-fit.json --json
```

The mask manifest has this structure; frame identities must match the fitting request exactly:

```json
{
  "schema": "ftx-body-silhouettes/1",
  "evidence": "Reviewed segmentation in original calibrated pixels; describe clothing/occluders",
  "frames": [
    {
      "frame": {"stream": "camera-1", "timestamp_us": 133333},
      "mask": "body-133333.png",
      "samples": [
        {"axis": "horizontal", "index": 420, "sigma_px": 1.0, "partition": "fit"},
        {"axis": "horizontal", "index": 480, "sigma_px": 1.0, "partition": "held_out"},
        {"axis": "vertical", "index": 640, "sigma_px": 1.0, "partition": "fit"}
      ]
    }
  ]
}
```

Mask paths are relative to the manifest, not the working directory. A mask must be an opaque
8-bit grayscale PNG containing only 0 (background) and 255 (body), with the frame's exact
oriented dimensions. Transparency, animation, EXIF metadata, soft masks, mismatched dimensions
and foreground touching an image border are refused. No resizing, threshold guessing,
segmentation inference or coordinate rotation is performed. Pixel centers are integer indices;
a foreground run at centers `i..j` has boundaries `i-0.5` and `j+0.5`.

**Keep the mask, keypoints and calibrated camera in the same original oriented pixel frame.**
Brown lenses use curved projected boundaries when comparing the actual triangle union with the
supplied scanlines. The image and observed intervals are not resampled. Foreground endpoints and
projected surfaces outside the certified lens domain refuse. Rectified inputs with zero distortion
retain their existing straight-edge calculation; zeroing coefficients without rectifying the
evidence invalidates the measurement assumptions.

Choose fit/held-out rows and columns before fitting. Up to 64 distinct slices and eight
foreground intervals per slice are supported, in both the observation and prediction;
excess components are refused, not dropped.
Empty sampled rows/columns explicitly assert background, but at least one line must contain
foreground. Sampling does not establish what happens between the requested lines. Use both
orientations and appropriate coverage for the dimensions being fitted.

The actual posed Anny triangles are projected and unioned: gaps between limbs remain gaps,
overlapping surfaces do not create duplicate boundaries, and internal mesh edges do not become
silhouette evidence. The fitting objective adds signed boundary distances in both directions and
the signed foreground-length difference on fit lines only. Sixteen reverse-boundary slots are
zero-padded to keep residual dimensions fixed; missing/extra coverage remains diagnostic data.
Every line, including held-out lines, must pass a 3-pixel
symmetric boundary-displacement gate; an empty/nonempty mismatch always fails. A model that does
not intersect a foreground fit slice has no finite contour residual and needs a better start.
Silhouette topology changes can also prevent convergence; no failed attempt publishes a body.

Alternatively, supply `silhouette` directly inside a fit frame as
`{"evidence":"...", "lines":[{"axis":"horizontal", "at_px":420,
"intervals_px":[[560.5,719.5]], "sigma_px":1.0, "partition":"fit"}]}`.
Intervals must be ordered and disjoint. A mask cannot overwrite inline silhouette evidence.
The report retains the derived intervals, partitions and per-line checks. Mask imports also
retain the manifest, its byte digest, image dimensions and SHA-256 of each decoded row-major
grayscale buffer (not a hash of the PNG encoding). Original inputs/masks are never modified.

Contour sigmas are fitting weights, not a validated independent-noise model; neighboring
mask boundaries may be strongly correlated. Segmentation, loose clothing and occluders can
produce a self-consistent but wrong body estimate. Those systematic errors are not inferred.

## Observability, acceptance and output

For shape-only fitting, set `model.pose_parameters` to `[]` and explicitly declare the fixed
root translation, root rotation and any joint angles. Every view then observes the same posed
world-space body through its own calibrated camera. Each start still lists every frame, with
`values: []` for that frame's pose; two to four distinct shared-shape starts remain required.
A fixed pose is a caller assumption, not a pose recovered from the photographs. Use free pose
controls for unknown movement, or per-frame `fixed_pose` values for explicitly prescribed
movement between views. In the Photo Workbench initialization editor, users can prescribe or
release named per-frame fixed pose controls with explicit evidence, explicitly reconcile all
complete starts to those values (`Apply fixed pose values to all starts`), and apply edits through
`body_fit_starts` without hand-editing JSON—preserving exact frame identities, cameras,
observations and CHECK-only roles. Supplied pose assumptions do not establish measured anatomy or
physical fit. With an empty pose catalogue, the output retains empty pose and pose-spread
vectors and states that pose was not fitted. Incorrect fixed placement still faces every original
pixel, silhouette and tape check, and insufficient shape information still returns `UNOBSERVABLE`.

Known cameras alone do not generally fix body scale when each pose has a free distance to
its camera. A tape constraint such as stature can resolve that shape/depth ambiguity. The
solver checks the **undamped fit-data** Jacobian for local rank/conditioning before allowing
LM damping. Priors or an initial guess cannot rescue rank-deficient data. Unseen parameters
should be fixed explicitly, not reported as recovered. Fixed unmeasured controls remain
model assumptions; a local rank check only covers the selected variables.

Only fit observations influence optimization, derivatives, stopping or solution selection.
Every fit and held-out image residual must be at most 3 px, regardless of sigma; tape residuals
must be within three declared sigmas. Every initialization must converge and pass all checks.
Successful shared-shape estimates must agree within 1% of each parameter's declared range.
Distinct fitting shapes produce AMBIGUOUS rather than an arbitrarily chosen body. Agreement
between a few starts is not proof of global shape or pose uniqueness.
Per-frame pose parameters must also agree within 1% of their declared ranges; pose ambiguity
cannot be hidden by shared-shape agreement. `--max-evaluations` bounds all model calls across
starts, derivatives, trials, surface comparisons and final checks (default 100,000; 1–1,000,000).
Exhaustion returns exit 4 without a solution, even when earlier starts converged.

`result` in the usual JSON envelope contains `ftx-body-fit/1`, full canonical input, the verified
model ID/configuration, raw input digest, numerical policy, every attempt's objective history,
per-observation checks and shared-shape spread. `solution` is null on every unsuccessful outcome.
An accepted solution includes shared shape, frame-specific poses, predicted metric functionals
and `anny_parameters` tagged MODEL_FIT. These are not fused measurement records, do not include
an invented sigma, and do not make a real person's measurement gate READY. This report is not
a replacement for the existing drape body's `ftx-body/1` file or its mesh-validation checks.

Exit codes are 0 accepted, 2 rejected/ambiguous/unobservable/not converged, 3 invalid input or
output refusal, and 4 iteration budget exhausted. `--iterations` accepts 1–100 (default 50).
`--out` creates a new report exclusively, including on diagnostic failures, and refuses to
overwrite source data, previous reports or their file aliases.

The core's hard budgets and algorithm are in `crates/ftx-measure/BODY_FIT.md`. Its analytical
tests exercise actual shape-depth degeneracy and multiple shape minima. Regular CLI tests execute
the real loader, forward model, skinning, fitter and file writes using a tiny synthetic two-bone
model. The opt-in production case in `crates/ftx-cli/tests/body_model_fit.rs` also exercises the
admitted full Anny 0.6.1 asset: three independently moving root/arm poses, two shared shape
controls, two nontruth starts, 144 projected points (24 held out), a stature constraint and
20 withheld tape predictions. Other shape controls stay at explicit model defaults. It checks
the 3 mm girth / 2 mm length bounds, accepted-shape body export, held-out rejection and exhausted
budgets. With the admitted asset selected through `FTX_ANNY_MODEL`, run
`cargo test -p ftx-cli --release --test body_model_fit -- --include-ignored --nocapture`.
The production case refuses a different model hash; body assets and private observations stay out of Git.

Known synthetic correspondences and cameras do not establish detector visibility or independent
physical accuracy. The production case does not use silhouettes. Full-mask validation, automatic
keypoint inference, camera/tape/segmentation systematic uncertainty, broader production capture
qualification and a ruler-in-frame real-photo check remain unverified or outside this slice.
No real-wearer or garment-fit claim follows from accepted geometry.
