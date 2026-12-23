# ftx-trace

**Purpose.** Tracing pattern sheets (plan §13, spec 04 §10): a raster sheet (an image model's pattern, a scan,
a screenshot) becomes an UNSCALED `fabric-pattern/1` draft, 1 unit = 1 crop pixel, which is then named,
scaled and audited, all from the reference's `vectorize.py`: the trace itself (`trace_image`: channel and
threshold, contours, stroke centres, dashed-edge bridging, corners, edges, marks), `names.json`
(`annotate`), the reference grammar (`measure_ref`, `resolve_side`, `twin`), `fit_scale`, the round-0
`audit` with its label consensus, and `parse_length`. Native overlay, label-crop and audit PNGs are
available in `review` (visual parity boundary below), and baseline/progressive 8-bit JPEG plus lossless
and lossy VP8/VP8L/VP8X WebP inputs decode in pure Rust (`raster::jpeg`, `raster::webp`).

**Units and frames.** A traced draft is in crop pixels, y up, loops counter-clockwise; `trace.to_px` maps
piece coordinates back to source pixels and is kept current through mirroring and scaling. After scale-fit
the pattern is in millimetres (`meta.scale_status` FITTED).

**Printable capture reference.** `calibration_sheet::render` owns the file-free spec 02 A.9 renderer
shared by CLI and browser. Page geometry is millimetres, top-left origin/y down, rasterized at 300 DPI.
PNG, lossless one-bit PDF and path-free `fabric-calib-sheet/1` metadata share pixel-edge geometry;
`Sheet::sidecar_json` supplies identical deterministic bytes without a clock or filesystem. Invalid
sizes/layouts and unsupported dictionary names refuse before rendering; no clipping or substitution.
Native publication remains create-only in the CLI. Digital equality does not establish physical print
scale, flatness, camera accuracy or fit; the printed bars still need a ruler.

**Photo evidence decoding.** `raster::image::load_photo_with_limit` is the shared, file-free
decoder for native and browser measurement adapters. It accepts only opaque, already-oriented
8-bit gray/RGB PNG without transparency/animation/EXIF, or the existing strict complete JPEG
decoder with one exact EXIF pixel permutation. Caller pixel limits and 64 MiB encoded input
are checked before decoded allocation. The source receipt retains SHA-256, actual oriented
dimensions and JPEG stored-to-oriented mapping; a filesystem path is added only by a file
adapter. Tracing's more permissive image semantics are unchanged. Decoding establishes neither
physical image identity nor reference scale, camera accuracy or body measurement validity.

`load_capture_image_with_limit` shares the stricter, already-oriented decoded-frame admission
between native video selection and portable body-frame image review. PNG must be opaque 8-bit
gray/RGB with no EXIF, animation, transparency or trailing data; JPEG must have absent or identity
EXIF orientation. No second rotation is applied. The 128 MiB capture boundary retains the strict
JPEG decoder's 64 MiB ceiling. Capture previews may explicitly reserve up to 40 million pixels
through `encode_png_bgr_with_limit`; ordinary `encode_png_bgr` retains its 16-million-pixel limit.

`load_binary_mask_with_limit` accepts opaque 8-bit gray/RGB and 1/2/4/8-bit indexed PNGs whose
actual pixels are exactly black (outside) or white (inside). RGB channels are checked directly;
luminance rounding, thresholding, alpha compositing and resizing cannot manufacture evidence.
Indexed masks require a unique complete palette before image data and every referenced index must
exist. The same orientation, metadata, encoded/pixel budgets, CRC and scanline checks apply. Distinct
encodings of the same mask produce identical grayscale pixels and decoded-pixel hashes while the
original encoded source identities remain distinct. Ordinary tracing retains its reference palette
semantics; neither mask decoding nor source identity establishes segmentation accuracy or body fit.

**Reading documents.** Drafts and patterns are typed `PatternDoc`s parsed from text (vertex order and unknown
keys such as `trace` survive); `names.json` is an `OValue`, a JSON value whose objects keep their order,
because renames, splits and the reference's error messages follow it (a `serde_json::Value` sorts keys).

**annotate** (spec 04 §10.10). Per piece, in the reference's order: `merge_at` and `split` with the traced
ids, renames (ids checked, no collisions), notch and mark edge renames, `cut` (qty 1 or 2, `on_fold` renamed
and checked), `drawn_side: L` mirroring about the bbox centre (vertices r3, edges reversed with mirrored
curves, notch fractions, grain and its angle, mark points, `to_px` composed), the copied keys and the new id.
Merges and splits re-fit their edges: a line when every point lies within max(1e-3·size, 1e-6) of the chord,
else a relative poly of the points GEOS's Douglas–Peucker keeps at a third of that (r5). Then seams (sides
resolved through the rename maps, shorthand expanded, `band` → `ratio_band`, left twins when either side was
shorthand) and checks; the result must pass the structure check. Errors are the reference's text.

**measure_ref** (spec 04 §10.11). `INST/eA[+eB]` a seam side as sewn, `PIECE/eA[+eB]` edges as drawn (fold
edges allowed), `PIECE:cA-cB[:x|:y]`, `PIECE:width|height`, `seam:ID[:a|:b]`; `KeyError` texts print quoted
as Python's `str(KeyError)` does.

**fit_scale** (spec 04 §10.14). `k = Σaᵢ / Σaᵢ²`, `aᵢ = Lᵢ/Tᵢ` (numpy's pairwise sums); vertices, grain and
mark points r4, offsets r3, `to_px` columns divided by k; the report (`k`, `mm_per_px`, targets with
residuals, rms, the 2 % warning) is also stored as `meta.scale_fit`.

**audit** (spec 04 §10.12–10.13). Scale basis FITTED, LABELS (a non-weak consensus) or NOMINAL (the median
seam side, or instance edge, as 250 mm); findings in the reference's order and words: structure, seam
mismatch (band, declared ratio, plain walk; only untargeted gathers unchecked), ratio checks and bad check refs, fold
squareness (Richardson-extrapolated end tangents), declared symmetry (GEOS's discrete Hausdorff distance
over 41 axis offsets, with `DistanceToPoint`'s alternating segment ends), cut-off pieces, inventory,
unsewn pieces, no seams, and the label findings. The label consensus is exhaustive RANSAC over the labels'
implied scales (ties by the smallest log spread; a disjoint group as large makes it weak), the scale the
geometric median of the winners. Logs, exponentials and angles go through `ftx_core::det`.
Malformed constraint lists fail annotation. The audit reports missing seam IDs, undefined
check lengths and invalid targets as errors, even on otherwise matching geometry (ftx-cnrx).

**Parity.** `tests/fixtures/oracle/trace/post.json` (captured by `tools/oracle/capture_tracing.py` from
drafts the reference traced off its own synthetic test sheets: plain, navy and filled) is reproduced
exactly by `ftx-conformance/tests/tracing.rs`: 408 cases (52 `parse_length`, 298 `measure_ref`, 33
`annotate` including 20 refusals, 7 `scale-fit`, 18 audits covering every finding kind), all 6,241 numbers
bit-identical and every message equal. `parse_length` reads ASCII digits (Python's `\d` also takes other
Unicode decimal digits).

**Raster** (`raster/`, for the trace; oracle `trace/raster_*` from `tools/oracle/capture_raster.py`, test
`ftx-conformance/tests/trace_raster.rs`). `load_png`: Pillow 12.3's `load_image` semantics (palette, gray+alpha
and RGBA composited on white with Pillow's fixed-point `alpha_composite`; 1/2/4-bit gray scaled, 16-bit gray
clipped at 255, 16-bit colour to its high byte; gray/RGB `tRNS` ignored), every filter and Adam7: 55 PNGs
bit-identical. Baseline and progressive 8-bit JPEGs (gray, YCbCr, CMYK and YCCK; progressive block smoothing via `jdcoefct.c` `decompress_smooth_data`; Pillow's EXIF `XResolution` length-1 and MPF `<16`-byte `MPEntry` header-walk refusals; an EXIF orientation is ignored, as `load_image` ignores it) and
lossless/lossy WebP images (`VP8L`, `VP8 `, `VP8X` with alpha composited on white; an animation's first frame
at its offset on the canvas, as `Image.open` shows it) decode in pure Rust (`raster::jpeg`, `raster::webp`).
Colour (OpenCV 5.0 `cvtColor`, 8-bit): Lab is OpenCV's integer formula over tables built as OpenCV builds them,
including its truncating `softfloat` cube root, bit-identical over all 16,777,216 colours; the `auto`
channel (float32 Lab distance) bit-identical. Gray and HSV saturation are OpenCV's own fixed-point code,
but the reference's arm64 OpenCV runs them through its KleidiCV/carotene HAL, which rounds 0.24 % (gray) and
0.02 % (saturation) of pixels one level differently and even depends on a row's memory offset: they agree
within one level, not bit for bit (on x86 the reference's own results would differ again). Otsu, binary
threshold, elliptical and rectangular morphology, `findContours` (`RETR_EXTERNAL`, `RETR_CCOMP` with its
hierarchy), `contourArea`, `arcLength`, `moments`, `boundingRect`, `approxPolyDP`, `convexHull`,
`distanceTransform` (L2, masks 3 and 5), `connectedComponentsWithStats` (8-connected, OpenCV's label order),
`HoughLinesP` (its random sequence, and the accumulator's `j·cos + i·sin` as the reference's clang build fuses
it), `fillPoly`, filled `drawContours` and thick lines are bit-identical to OpenCV 5.0 on the three noisy
benchmark sheets and synthetic cases (33 binarize, 13 contour, 12 distance, 6 Hough, 58 drawing cases).

**Adaptive Gaussian** (`raster/threshold.rs`, spec 04 §10.2). Local float32 separable filtering with
replicated borders, nearest-even u8 means and C = -10. The window follows `_odd(min(H,W)/20, 15)`:
round nearest-even before making it odd. Otsu still decides automatic polarity; explicit inversion
applies to the channel before filtering. The original OpenCV 5 adaptive trace matches exactly, and
36 independently captured OpenCV 4.13 masks cover narrow images, textures, ramps, impulses and window
rounding boundaries. This does not emulate every accelerated HAL's last-bit behavior. No runtime
OpenCV or new dependency; malformed rasters and the 40-million-pixel ceiling are checked. See
`docs/adaptive-tracing.md` for the CLI and unchanged unscaled-export boundary.

**Buffer** (`buffer.rs`, `buffer_graph.rs`). shapely's `buffer` of polygons and multipolygons with holes
(`buffer(polygons, distance, join)` → polygons): GEOS 3.14.1's curve set line for line
(`BufferCurveSetBuilder`: the fully-eroded and triangle in-centre tests, ring sides and labels by
orientation, the inverted-curve skip, a point ring's circle; `RepeatedInvalidPointFilter`;
`OffsetCurveBuilder`, `BufferInputLineSimplifier`, `OffsetSegmentGenerator` with mitre, limited mitre, bevel
and round joins, `LineIntersector`, the double-double line intersection and `orientationIndex` (Ozaki's
filter, then a double-double determinant that is not exact, so nearly collinear points are collinear exactly
where GEOS's are, and no coordinate range is out of bounds), `sinCosSnap`), then GEOS's graph stage:
`MCIndexNoder` + `IntersectionAdder` (every pair of segments whose envelopes meet; `SegmentNodeList` with
collapse nodes and its octant order), coincident edges merged with summed depth deltas, `PlanarGraph` stars in
`EdgeEnd` order, `BufferSubgraph`s in `NodeMap` order sorted by their rightmost x with libc++'s introsort
(`libcxx.rs`: tied subgraphs land where GEOS's land once there are 24 or more), depths from
`RightmostEdgeFinder` and `SubgraphDepthLocater` spread round each star, result edges, and `PolygonBuilder`'s
maximal and minimal rings, shells, holes and free holes. So a self-crossing offset curve's ring starts where
GEOS's does, a distance-0 buffer cleans spikes, pinches and bowties as GEOS does, and insets split or vanish
as GEOS's do. Oracles: `raster_buffer` (42 cases: the sheets' stroke-centre offsets and marks insets, stars,
ells and slivers; every ring GEOS's, 27 bit-identical, the rest within 1.2e-13 px) and `buffer_topology` (72
cases: self-crossing curves, an eroded triangle, a split dumbbell, spike/pinch/bowtie clean-ups, holes,
multipolygons, traced strokes 3–9 px, outlines with a one-pixel leader, 23 and 40 tied holes, a near-collinear
spike, point rings, coordinates of 1e155 and 1e-170, a distance of 1e160, −0.0; the polygons, their order,
every ring's start and length and the holes GEOS's, 56 bit-identical). Where GEOS's full-precision attempt
throws a `TopologyException`, its retry (`BufferOp::bufferReducedPrecision`) is ported: the curves made
precise at 12 significant digits of the envelope, then 11, down to 6 (the digits from a correctly rounded `ln`,
as macOS's `log` gives them beside the powers of ten), snap-rounded (`ScaledNoder` around `SnapRoundingNoder`:
hot pixels at the vertices and intersections, `SnapRoundingIntersectionAdder`'s near-vertex nodes, every
segment noded at the pixels it crosses) into the same graph. 3 of the 72 need it (offsets of the dozens of
touching parts a one-pixel leader leaves after the clean-up, with `--open` 0 or 1), bit-identical; so are 996
of 1,012 fuzzed retries (stars with one-pixel leaders), and all 1,012 with the platform's libm in place of
`det::` (the other 16 turn on (1)). Not matched: (1) joins built from `atan2`, `sin` and `cos` (round, limited
mitre, a point's circle) differ from macOS libm in the last bits (`det::` keeps every target equal; macOS's
`sin` and `cos` are not correctly rounded either, on about 4 % of arguments). At an exact reversal the limited
mitre's bevel ends lie on the offset lines, so that last bit decides the join; (2) an unclosed two-point ring (a
closed shell or hole never is one) has no curve. A non-finite distance refuses, as GEOS does. Plus
`LineString.distance` and `project(normalized=True)` for points.

**Trace** (`trace.rs`, spec 04 §10.2–10.9). `trace_image` in the reference's order: crop, erase (painted
with the background), the channel (`auto`/`bgdist` Lab distance from the frame's modal colour, `dark`,
`light`, `gray`, `sat`, `r`/`g`/`b`, `edge`), Otsu or adaptive Gaussian with Otsu's frame deciding polarity and a closing, the pieces
(`RETR_CCOMP` outer contours above the area floor, ring or fill by ink fraction, the stroke width from the
hole's area or the distance transform's ridge, each solid opened then closed), dashed runs bridged
additively, the panel retry (a contour over 60 % of the crop re-estimates the background inside it), the
reading order, and per piece: the contour resampled at 1 px and smoothed, offset to the stroke centre
(mitre, limit 4), flipped to y up and counter-clockwise, resampled at max(0.5, size/1500), corners (sharp by
turning over L, soft over 3L, splits to reach three) with numpy's `argsort` tie order, edges (a line, or a
relative `poly` of GEOS's Douglas–Peucker points when the run's total-least-squares deviation exceeds the
tolerance), confidence, and the marks (dashed groups and fold candidates, grainline or the Hough fallback,
dimension arrows, parallel inner lines, notches with their edge fraction). numpy's evaluation is kept where
it decides bits: `interp` fused, the Gaussian through `small_correlate` (a sequential fused sum, exact up to 11
taps, i.e. `smooth_px` ≤ 5/3; longer kernels go to BLAS in the reference and are not reproduced bit for
bit), float32 medians and percentiles of distance values, `argsort`'s introsort. Values the reference gets
from Accelerate (`np.cov` and `eigh` for a mark's axis, `svd` for straightness, BLAS dot products) agree to
about 1e-16 and decide only thresholds before rounding. `trace_mask` continues from a binarized mask.
The draft is a `PyJson` written as the reference's `json.dump(indent=1)`.

**Trace parity.** `tests/fixtures/oracle/trace/raster_trace.json` (22 cases: outlines on white and navy,
fills, a panel retry, a dashed fold with and without bridging, crop and erase, every channel, a forced
invert, a given background and stroke, changed knobs, a border piece, the Hough grain fallback, the
adaptive threshold and a bad channel; and the three noisy benchmark sheets from their masks): all 22 cases
match exactly, including the adaptive draft. Successful drafts, diagnostics and masks are byte-identical;
refusals retain the reference's text (`ftx-conformance/tests/trace_image.rs`). `ftx trace` on the rendered noisy sheets themselves writes `draft.pattern.json` byte for
byte as `vectorize.py trace` does, and the same mask. The reference's own grain fallback raised on OpenCV
5 (it indexed `HoughLinesP`'s old `(N, 1, 4)` layout), dropping every mark of the piece; fixed in the skill
(`vectorize.py`, with a regression test) before this port and the oracle.

**Error model.** `PyError` (`Key` prints quoted, `Value` as is) for `measure_ref`, `resolve_side`, `twin`,
`fit_scale`; `annotate` returns the reference's message as a `String`; `audit` reports every problem as a
finding and never fails.

**Native review images** (`review`, spec 04 §10.9/10.13). `overlay`, `label_crops` and
`audit_image` return PNG bytes without I/O or changing a document. Source transforms, crop offsets,
edge/corner/notch IDs, grain arrows and source-text crops are checked directly. Audits highlight
references and retain every finding in their legend; invalid geometry can give a text-only report.
The existing uppercase stroke font, solid clipped lines and nearest-pixel sampling deliberately
replace OpenCV's TrueType/antialiased/cubic rendering: no pixel-parity claim. Exact IDs stay in JSON.
Limits refuse rather than truncate (16 million source/output/aggregate crop pixels, 128 pieces,
100,000 sampled points; bounded findings and text). Eight direct tests plus five real-CLI tests cover
the native outputs and publication. CLI source images are explicit, never loaded from metadata;
new artifacts are created exclusively, with primary JSON last. See `docs/native-trace-review.md`
for controls, limits and compatibility exceptions. The numerical/oracle claims above are unchanged.

**Accounted-for parity exceptions (`ftx-q3m`).** Every remaining divergence from the macOS ARM64 Python/Pillow/OpenCV/GEOS reference is an explicit cross-target determinism or format-scope decision recorded in `FEATURE_PARITY.md`, never a silent drift:
1. `trace-jpeg-process-scope`: arithmetic (`SOF9`/`SOF10`/`SOF11`), lossless (`SOF3`), and hierarchical/differential (`SOF5`–`SOF8`, `SOF13`–`SOF15`) JPEG markers refuse explicitly across trace, photo, and capture decoders (`raster::jpeg::tests::arithmetic_lossless_and_hierarchical_sof_markers_refuse_explicitly`). In the other direction, a channel sampled at a fraction of the frame that is not a whole-number ratio (3:2, 4:3), which libjpeg-turbo refuses, is decoded: linear between sample centres, edge samples repeated, rounded once, within one level of Pillow's own resize of the separately decoded channel (`trace_raster::jpegs_with_fractional_channel_ratios_match_pillows_channels_resized`).
2. `trace-det-trig-joins`: GEOS round, point-circle, and limited-mitre joins evaluate `atan2`, `sin`, and `cos` through `ftx_core::det` so native x86_64, ARM64, and `wasm32` produce identical polygons (`buffer::tests::exact_reversal_limited_mitre_and_round_joins_are_deterministic_via_det_trig`); macOS `libm` differs in the last bit on ~4 % of arguments (`16 / 1,012` synthetic exact-reversal reduced-precision star leaders; `72 / 72` `buffer_topology` oracle cases and `69 / 69` stress traces match).
3. `trace-opencv-hal-color` & `trace-smooth-gaussian-blas`: `bgr_to_gray` and `bgr_saturation` execute OpenCV's portable fixed-point C formula rather than ARM64 KleidiCV/carotene SIMD (`<= 1` level on `< 0.25 %` of pixels, `trace_raster::colour_conversions_match_opencv`); Gaussian contour smoothing uses sequential fused correlation (`small_correlate`, bit-identical up to 11 taps / `smooth_px <= 5/3`, deterministic across targets above 11 taps where numpy calls platform BLAS).
4. `trace-damaged-simd-overflow`: damaged JPEG (`> 16`-bit dequantized coefficients, `raster::jpeg::tests::wide_quantization_dequantized_overflow_follows_portable_c_idct`) and damaged lossy VP8 WebP (`21 / 28,957` out-of-range transform coefficients) follow portable 32-bit C/Rust evaluation across targets rather than ARM64 Neon 16-bit wraparound; strict photo/capture decoding refuses damaged or block-smoothed JPEGs outright.
5. `trace-parse-length-digits`: `parse_length` matches ASCII digits `'0'..='9'` rather than Unicode `Nd` decimal digits (`length::tests::unicode_decimal_digits_remain_outside_ascii_parse_length_scope`).
