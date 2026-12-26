# ftx-pattern contract

**Bench acquisition.** `material_bench_kit::ingest_bench_observations` checks printed cut
roles and recomputes both areal mass arrays when raw scale rows are retained.
It replays retained `strip_photo_stations` from the original gauge and loaded
distances, preserving estimate admission. FIT stations alone identify the linear law.
The optional transverse CHECK budget and all width residuals use the strip length
unit. A declared budget requires complete CHECK coverage. The three directional
known answers, evidence limits and file semantics are in
[spec 06](../../docs/spec/06-textile-materials.md#bench-strips-and-independent-widths).

**Shared outline textures.** `knit::draft_outline_panel_with_texture` is the canonical
outline-plus-overlay path for native and portable clients. Optional `StitchTexture` and
`TextureZone` inputs preserve rib hems, divided-hem joins and independent upper branch
carriers under the existing overlay admission rules. `OutlineDraft.texture_report` retains
actual modifications and float warnings; omission preserves plain draft serialization.
Fidelity remains stitch-grid geometry at the supplied gauge, not measured textured-swatch
dimensions. Compilation and VM float checks remain independent of draft generation.

**Exact-exponential Prony recursion and Fractional-Zener NNLS lowering**
(`material_relaxation::exact_exp`). Adapted from FrankenSim `crates/fs-visco` (`source_root`
`f6c2ec6714e374fa3253654042d5ce3aed56e19dffc166f7e212617b226751b3`; `#![forbid(unsafe_code)]`,
deterministic `ftx_core::det::{exp, expm1, ln}`, zero `mul_add`). `ExactPronyModel` /
`ExactPronyState` integrates piecewise-linear strain ramps analytically via `a = exp(-Δt/τ)` and
`b = -expm1(-Δt/τ)/(Δt/τ)` with exact work/stored/dissipated-energy accounting and step-size
invariance on relaxation holds. `FractionalZener` + `lower_to_prony` fits a nonnegative Prony
series over a declared frequency band `[ω_min, ω_max]` via log-spaced relaxation times and
Lawson–Hanson active-set NNLS, verified on a 512-point log sweep and refusing fail-closed if
`max_rel_err` exceeds tolerance. `evaluate_lowering_json` exposes the strict bounded JSON contract
(`ftx-fractional-zener-lowering/1` → `ftx-fractional-zener-lowering-report/1`, 16 MiB input cap,
≤ 65,536 replay steps) shared by `ftx materials lower-visco`, `ftx-materials lower-visco`, and
`ftx-wasm::materials::lower_visco`. The same exact piecewise-linear exponential scheme is also
available on 3-component Green-strain `Relaxation` (and opt-in `ftx-relaxation-calibration/1`
inputs via `integration`) via `integration = IntegrationScheme::ExactExponential` (omitted when
default `BackwardEuler`, preserving legacy fingerprints and reports), giving step-size-invariant
holds/ramps and exact continuous viscous dissipation in `CompiledRelaxation`/`Memory`. This establishes numerical
recurrence and spectral approximation within the declared band only, not empirical textile
characterization or physical garment fit.

**Shared material inspection.** `ResolvedMaterial::inspection` retains the existing browser report
and frozen source-bearing selection for both native inspection commands. Mechanical coefficients,
steady conduction, transient storage, width and sewing clearance report independent admission;
availability does not establish successful draping, empirical fit or process qualification.
Stock-width readiness requires a positive nominal width in metres under the selected evidence
policy; nonpositive authored observations remain inspectable without being admitted for stock.
Regression: CLI `material_binding_workflow` (both native commands and the portable adapter).

**Pressure-qualified optical assignments.** `material_compression::condition` admits reserved
`invariants.optical_faces` only for the original source-side map, complete pressure domain and
matching specimen, conditioning, branch and estimate policy. Every mapped emissivity independently
survives as a row or invariant with unit `1`; only exact mapped names extend the scalar allowlist.
The output preserves side labels and weaker evidence, binding the map to the complete compression
receipt. Omission still removes the map, and ordinary consumers retain spectral/temperature/side
qualification. Tests: `tests/material_compression.rs` optical retention, replay, mass and refusal
cases. No pressure-dependent optics or orientation is inferred from compression alone.

**Fixed material-region selection.** `material_compression::regions` admits convex 3–32-vertex
polygons in a physical instance's mirrored, simulation-scaled flat millimetres. Its explicit
`whole_triangle_centroid` rule selects complete retained triangles by exact orientation of their
mathematical centroids, including boundaries. Canonical rounded coordinates serve only reporting.
Both windings are accepted;
crossed, concave, repeated, degenerate or unsupported coordinates refuse. Coordinates are bounded
to ±1,000,000 mm, with nonzero magnitudes below 1e-100 excluded from exact-predicate arithmetic.
The shared 16,777,216 candidate-triangle × polygon-edge budget bounds a regional partition.
Drape construction and export replay use the same selector; callers enforce disjoint ownership
and complete original-material remainders. No triangle clipping, mesh mutation or pressure law is
introduced. Tests independently cover boundaries, corner ordering, winding and malformed geometry.

**Bounded origin approximation.** `material_linearization::linearize` transfers exact Wang2011
origin coefficients into the existing `TabulatedMembrane`, with G12=C33/2, explicit estimate consent,
operator-authored physical Green-strain bounds and dated rationale. Original observations and
parent hashes survive. Existing laws/history, source/specimen mismatches and unstable tensors refuse;
no other physical property is filled. Result selections feed the ordinary strip/cloth consumers.
Checks: `material_linearization`, CLI `material_origin_workflow`; source/usage: `wang2011-materials.md`.

**Published source-origin observations.** Ten Wang2011 study specimens supply 50 attributed
mass/origin-matrix quantities with exact tensor-shear basis and missing conditioning retained.
These do not activate a membrane law; the indefinite Navy origin remains unchanged. Source/freeze
checks: `wang2011_catalog`; details: `docs/wang2011-materials.md`.

**Self-contained material ingress.** `textile_import::resolve_fabric` resolves an embedded record
through the existing canonical resolver against an empty catalog, preserving all unit, override,
source, policy and digest checks. Identifier-only lookup still uses the merged catalog, and callers
that explicitly provide a catalog still validate it. No global cache or malformed-record fallback
is introduced. Regression coverage: `textile_import` unit tests.

**Canonical scalar thermal admission.** `Material::thermal_resistance` and `ThermalStack` use
`ConductionLaw::constant_resistance` after the shared form, source, evidence and declared thermal
specimen/conditioning checks. Fiber/yarn observations remain inspectable but cannot impersonate a
finished insulating layer. Constant stacks retain their arithmetic and output. A temperature series
retains its domain even if its knots are equal and requires the existing temperature-aware steady
consumer. Regressions: `thermal_conduction`; CLI inspection reports independent steady/storage readiness.

**Conditional exterior source intervals.** `ConductionLaw::reported_radiation_bounds` is the common
constant-transport/opaque-gray endpoint authority for steady production and comparison admission.
It preserves signed corner extrema, positive area factors and qualified root brackets; its explicit
exterior receipt keeps nonlinear radiation separate from conductive resistance. Missing intervals
or unsupported domains refuse ranges without inventing nominal endpoints. `Material::thermal_emissivity`
validates the original material and exact face, spectral basis, specimen, conditioning and optical
temperature domain. Geometry and boundary inputs stay fixed; these are numerical source envelopes,
not confidence, weather uncertainty or physical-validation claims. Tests: `thermal_conduction`.

**Contact-specific mechanical admission** (`Material::mechanics_for_contacts`,
`ResolvedMaterial::mechanics_for_contacts`). Body-contact sheet mechanics can retain absent
same-sheet friction when self-contact is disabled. `Mechanics.friction_self` is optional and
serializes missing evidence as null; supplied observations still pass evidence, units and physical
checks. The existing `mechanics` API remains strict and complete. No coefficient is guessed, and
complete-record source identities and report values remain unchanged. Regressions: `materials`
unit tests and the real drape `materials`, `piece_materials` and liquid source-replay tests.

**Unloaded manufacturing thickness** (`materials::Material::unloaded_thickness`,
`material_catalog::ResolvedMaterial::unloaded_thickness`). Source-qualified
`unloaded_thickness` observations normalize to m while retaining specimen/conditioning,
explicit unloaded state, evidence and bounds. The shared helper rejects contradictory gauge/load
qualifiers and validates the exact selected wet state. Legacy `thickness` is a fallback only
without structured loading qualifiers; `reported_thickness` never qualifies clearance. Sewing,
folded assemblies, knife planning and browser capability inspection share this admission boundary.
Gauge/thermal/contact observations remain unchanged, and no recovery, process qualification or
empirical machine-clearance guarantee is inferred. See `docs/spec/06-textile-materials.md`;
regressions: `material_catalog`, export `sewing`, `sewing_assembly`, `sewing_pressure`,
`cutting_program`, and browser `materials`.

**Released production-knit cohort** (`material_catalog::knit_strips`). All 33 Sperl2022 source
fabrics retain construction, yarn/finish identity, mass, reported gauge and exact 10%/30% directional
grip-force observations. The original three records remain unchanged; 30 additional records add 238
scalar observations and 90 separately retained, source-pinned force histories. Missing exact rows
remain missing, ambiguous yarn identities do not become known fibers, and observations beyond the
paper's 5 N model-working range are explicitly qualified. The ordinary source-aware screen, mass,
selection and frozen replay consume them; mechanics, thermal and physical-fit readiness are not
inferred. Source details: `docs/measured-knit-strips.md`; checks: `knit_strip_catalog`,
`knit_strip_acquisition` and the compact-summary/original-source replay unit tests.

**Released bovine tensile specimens** (`material_catalog::leather_tensile`). Ten exact source trials
retain 40 direct caliper, force and instrument-displacement observations. Ordinary unit normalization,
condition-qualified screening and frozen selections consume them. Conflicting source gauge/stress
metadata prevents derived strain, modulus or membrane admission; `reported_thickness` cannot supply
contact/sewing clearance. Source, license and verified workbook identity are documented in
`docs/leather-tensile-materials.md`; regressions: `leather_tensile_catalog`.

**Released Fabric-101 observations** (`material_catalog::fabric101`). Ninety-six concordant,
individually identified release records add measured areal density and reported gauge thickness to
the ordinary catalog, bindings, mass and screening paths. Immutable release/source pins, raw
specimen/header identities and conflicting article metadata remain attached. Conflicting or
unreleased rows are excluded. Reported thickness does not qualify contact or sewing clearance;
raw cylinder force/torque data do not become membrane, bending or friction laws. Missing transport
and mechanics remain missing. Tests: `fabric101_catalog`; source notes: `docs/fabric101-materials.md`.

**Source-qualified treatment** (`material_treatment`, `ftx-care1`). Frozen before/after selections,
exact process/cycles/conditioning and sourced directional dimensional changes produce one nominal
material-axis map. Both states qualify the specimen and their respective conditioning on every
retained observation or response; a content lock cannot admit an unrelated BEFORE specimen.
The AFTER record independently qualifies every retained physical observation;
missing properties and response laws never inherit old coefficients. `geometry::Input::apply`
derives an ordinary pattern for treatment or inverse cutting compensation, preserves source topology,
transforms absolute curve geometry and physical notch positions, and recomputes the existing seam
walk. Mirrored pieces and material-aligned folds work through normal instance generation; unsupported
fold/scale compositions and repeat compensation refuse. Returned source/request/pattern JSON is
exact frozen replay text. Standard seam allowances remain authored manufacturing choices. These
free dimensional changes do not establish constrained sewn-garment wash behavior or measured fit.
Tests: `material_treatment`, `material_treatment_geometry`, `laundered_denim_catalog`. Source and
paired observations: [laundered-denim-materials.md](../../docs/laundered-denim-materials.md).

**Purpose.** The `fabric-pattern/1` document and what every later stage reads from it: instances (mirror
pairs, on-fold unfolding), the structure checks with the reference's messages, seam sides, notch fractions
and notch-piecewise seam sampling (`docs/spec/01` §2, §6–8). Validation (FTX-04, `validate.rs`) and the
alteration ops (FTX-05, `alter.rs`) and the drafting programs (FTX-07, `draft/`) build on it.

**Units and frames.** Millimetres, 2D, x right, y up, loops counter-clockwise; pieces use the
wearer's-right drafting convention, except explicitly placed physical limb panels below. All are
seen from their public side. Generated `.L` instances are mirrored about x = 0.

**Invariants.**
- `Pattern::new` never panics: problems land in `build_errors`, and when there are any no instances are
  built (no partial geometry of an ambiguous pattern).
- Structure checks run on the raw JSON, so malformed input gets the reference's messages; the typed
  `PatternDoc` exists only for documents that type cleanly.
- Reading and writing a document is lossless up to key order and number spelling (semantic equality,
  spec 01 §14.6). `Pattern::from_json` keeps vertex order; a `serde_json::Value` input has sorted keys.
- Seams stay JSON objects read with Python semantics (`reverse: null` is false; an absent `ratio_band`
  differs from a `null` one).

**Oracle and fixtures** (`tests/fixtures/oracle/pattern/`, compared in `ftx-conformance`):
`instances` (F7–F10, curved pairs), `structure` (24 F11 cases, exact messages; check-1 messages as a
multiset because the reference iterates a set), `seams` (F12–F21, F26, F27: sides, notch fractions, seam
pairs at 5 and 7 mm, tangents, corner angles), `drafts` (bolero, trousers and fez for public reference
wearers of 80, 92 and 116 cm: every instance, side and seam pair, and the round trip). 96–99 % of the
numbers are bit-exact, the worst 5.7e-14 relative.

**Deviations from the reference** (each on input the reference crashes on or silently accepts; spec 01
§15): a piece without an id is `piece {i}: missing id`; `cut: null` reads as absent; `cut.qty` must be the
integer 1 or 2 (the reference truncates 2.7 to 2); a Bézier with the wrong number of control points is a
definition error; a seam ref without `/` has its own message; a zero-length seam side with notches reports
the implausible length instead of dividing by zero; an edge's `"curve": null` is written back as absent.

**Error model.** Structure checks return messages. Lookups return `PyError` (`Key` prints quoted, like
Python's `str(KeyError)`; `Value` prints as is).

**Determinism class.** Fixed-order f64 arithmetic over `ftx-core`; bit-identical across targets.

**Evaluated GarmentCode import.**

`garmentcode_import::import_garmentcode` admits an evaluated GarmentCode specification and an optional
`fabric-garmentcode-annotations/1` sidecar into the existing `fabric-pattern/1` model. The text wrapper
`import_garmentcode_json` bounds each input to 4 MiB and records its exact-text SHA-256 in the pattern
and report. This is a conversion boundary, not a GarmentCode parameter-program evaluator or an
SVG/DXF/PDF parser.

Declared `units_in_meter` supplies the scale `1000 / units_in_meter` to native millimetres. Line,
quadratic and cubic edges retain their exact supported curve representation; relative controls use
`start + t * chord + h * perp(chord)`, with no unit-normalization of the perpendicular. A clockwise
loop is reversed with its controls, notch directions and stitch orientation kept consistent. Original
panel names and edge indices remain traceable. A two-sided stitch means native `reverse: true`;
`right_wrong` means `false`, adjusted when a panel's loop is reversed.

Each panel must have one consecutive closed edge loop with no unused vertices or zero-length chords.
Sampled outlines reject intersections, self-touching and overlaps; this does not prove analytic
Bézier simplicity. Active parameters, normalized panel translation, unsupported fields
and invalid or reused stitch references refuse. Input depth, panel/edge counts, sampled points and
intersection work have deterministic budgets. Supported curves are retained, not replaced by the
sampled audit outline.

Circular arcs require an explicit sidecar `circular_arcs` policy; without it they still refuse:

```json
{"schema":"fabric-garmentcode-annotations/1","circular_arcs":{"model":"bounded_chord_polylines/1","max_sagitta_mm":0.01,"max_length_error_mm":0.01}}
```

The source convention is pinned to GarmentCode
[`CircleEdge::assembly`](https://github.com/maria-korosteleva/GarmentCode/blob/d449629979028123a5c4dc9e732a2ec19b7fce31/pygarment/garmentcode/edge.py)
and [`CircleEdgeFactory::from_points_radius`](https://github.com/maria-korosteleva/GarmentCode/blob/d449629979028123a5c4dc9e732a2ec19b7fce31/pygarment/garmentcode/edge_factory.py):
`{"type":"circle","params":[radius,large_arc,right]}`. Radius uses **panel units**, including when
`curvature_coords` is `relative`; both flags must be JSON integers 0 or 1. `right: 1` puts the arc
midpoint on the chord's negative perpendicular; `large_arc: 1` selects the major arc. Native coordinates
are y up; the upstream display adapter's y reflection and reversed sweep do not apply. Full circles,
nonpositive or above-1,000,000-mm radii and chords longer than the diameter refuse without radius repair.
Circle existence and center offset use the exact squared diameter-minus-chord margin in the original
source units, before cancellation or independent normalization rounding. Nonzero source coordinates
and radii must lie in `[2^-300,2^300]`, and the final native chord's squared length must be normal.
Source arc points are scaled before their conversion into the native chord frame; exact source
semicircles remain valid when independently rounded native endpoints would suggest another radius.

Positive finite tolerances up to 1,000,000 mm govern deterministic uniform-angle chord subdivision.
At most 4096 segments per arc and 65,536 total outline samples are admitted before allocation. The
ideal sagitta is `2 R sin²(angle / (4 n))`; `R angle³ / (24 n²)` bounds the whole edge's ideal length
deficit. Separate numerical position/length allowances cover the coordinate round trips, including
winding reversal. Requested tolerances smaller than the available budget or numerical allowance refuse;
they are never relaxed. The final stored polyline's actual length error is checked again. These are
floating-point geometric bounds with an explicit numerical allowance, not interval-arithmetic proofs.

Each arc remains one ordinary native `poly` edge with its original edge identity. Every poly control
survives native dense sampling; stitches and source-direction notch fractions retain the existing
winding rules. The importer records the policy, source arc flags/radius, segment count, geometric and
numerical bounds, source arc length and actual polyline length in `report.circular_arcs` and
`pattern.meta.import.circular_arcs`. A supplied policy with no arcs retains an empty curve list. Bounds
describe frozen imported sew-edge geometry; later alterations, tangent fitting, allowance offsets,
sewing stations and cloth remeshing use their own ordinary numerical rules. Notches follow the native
polyline's arclength, not an exact analytic circle. No exact-circle, physical-fit or seam-quality claim
is inferred. Importer tests independently exercise minor/major/semicircle geometry, both directions,
rotation, units, reversed stitches/notches, refinement, shallow arcs, near-diameter conditioning,
source-radius existence across normalization and unsupported precision/inputs.

Each panel is already a physical instance, so its native cut quantity is one. Neither names nor the
sidecar infer mirror pairs or fold geometry. The import cannot restore allowances, grain, construction
marks or pieces absent from its source. Original translation and rotation remain verbatim source
metadata; they do not supply native body-placement hints.

The sidecar's optional `panels` map is keyed by the original panel names. Supported fields are `role`,
`grain`, `placement`, `sa`, `sim`, `note`, `material` and `notches`. Dimensional annotations use native
millimetres; `notch.edge` is the original integer edge index and `notch.s` is its original-direction
arclength fraction. Optional `stitches` entries are keyed by original decimal stitch indices and may
supply `ratio`, `ratio_band`, `tol_mm` and `kind`. The optional `fit` is a separate `fabric-fit/1`
contract with explicit, nonempty points of measure; it is retained as `report.fit_spec`. Its geometric
references use the emitted native IDs (`p0000`, `e0000`, etc.), available in the report's panel/edge
mapping. Import checks those references against the emitted pattern; ordinary validation evaluates
the points and their measurement targets. Unknown panel or
stitch annotation fields and source references refuse, as do geometry-changing cut overrides.
`sim: true` requires explicit native placement. Torso placement and explicit physical arm/leg
placement are admitted, including spec 04 §3.4 `placement.frame_offset_mm` and
`placement.frame_rotation` (validated fail-closed on import). Limb placement requires `placement.side: "R" | "L"`; panel names and roles
never infer it. The native extension is valid only for cut quantity one without unfolding. It selects
the corresponding body frame and fit landmarks while retaining the physical panel's vertices,
curves, grain, instance ID and seam references. Its instance remains `C`, unmirrored. `x0` and
`theta_deg` describe the selected physical frame, not a generated mirror copy. Invalid side,
torso-side and quantity/fold contradictions block pattern construction. Absent side preserves
the reference behavior for existing native patterns. Role inference leaves unplaced imported limb
panels unchanged with an explicit review note; flat import/export remains available.

`instance::physical_side`, importer tests and `validate::raw_point_tests` cover admission, unchanged
geometry and distinct left/right fit landmarks. `ftx-drape` tests cover the actual sewn mesh,
selected placement, outward public normals, partial rolls and the leg midline. The ordinary
measurement model and current Anny placement adapter remain symmetric; this is not anatomical or
physical-fit qualification.

An optional top-level `provenance` object is retained verbatim in the report and pattern import
metadata as unverified caller assertions. Source `fabric_pattern_export` metadata is retained as
`pattern.meta.import.source_export`, preserving supplied warnings and edge maps for review.

For example, annotate a source panel actually named `front` with a 100 mm grain-direction segment,
10 mm allowance and a notch a quarter of the way along its original edge zero:

```json
{"schema":"fabric-garmentcode-annotations/1","panels":{"front":{"grain":[[0,0],[0,100]],"sa":10,"notches":[{"edge":0,"s":0.25}]}}}
```

The result contains the native `pattern` and an import `report`, always `REVIEW_REQUIRED`. Structural
or budget refusals publish no successful conversion; the report lists missing construction
information. Run ordinary validation afterward for seam and fit checks. Import does not supply wearer
measurements, fabricate a fit contract, infer a matching seam ratio from its lengths, or establish
physical fit. The CLI retains exact source and annotation bytes in a new directory and writes
`import.json` last. Native and WebAssembly callers use
the same core; browser authoring controls are separate work.

**MIT source-row material data** (`material_catalog::mit`). Existing summary IDs stay unchanged;
`mit.raw-2013.NNa` etc. retain 52 lettered workbook rows for the same 30 fabrics. Four published
quantities per row retain original units and source conditions; `lb/in3` normalizes to `kg/m3`
using the exact international pound/inch. Source formula area weights are not independent mass
observations; ordinal bending confidence is metadata, never uncertainty or a weight. Unknown gauge
pressure, conditioning, sample direction, coupon width and replicate independence stay unknown.
`reported_thickness` normalizes to metres for inspection; it does not supply contact/sewing's
qualified `thickness`, because the archive does not establish an uncompressed state.
Specimen EI in `N*m2` never becomes sheet rigidity in `N*m`. Existing catalog/frozen selection,
mass accounting and condition filters consume these facts; mechanics and heat still refuse missing
inputs. Source hashes, discrepancies and retention boundary: `docs/mit-fabric-measurements.md`.

**Finite prescribed body liquid** (`material_vapor::wet_film`). One canonical geometry-independent
reducer advances explicitly sourced per-body-triangle liquid and constant supply under admitted
covered vapor demand. Motion and decision admission share the same step/cumulative mass, unmet-demand,
latent-energy and conservation receipts. The caller binds exact body identity and canonical Ret-based
regional rates; the reducer does not infer geometry, physiology or textile moisture properties.
Right-endpoint or trapezoid interval-average demand consumes at most available water, without pooling
triangles. This is nominal reservoir accounting, not textile-temperature feedback or uncertainty
propagation. `ftx-drape` retains its public history types and geometry adapter. See
`docs/vapor-coverage.md` and `docs/material-scenario-studies.md`.

**Retained extra mass** (`material_mass`). One shared source-qualified total-group `Extra` observation
feeds assembly accounting and optional `attached_mass` dynamics. Explicit physical instance/boundary
vertex targets allocate fractions summing to one; mirrors are never inferred and mass is not multiplied
by target count. Unknown or unadmitted observations stay unknown for accounting. Dynamics requires an
admitted nominal kg value. Structural, evidence and budget failures are typed refusals. Schema, units,
shared-ID semantics and the point-mass/no-accessory-geometry boundary are in `docs/attached-mass.md`;
synthetic tests are `tests/attached_mass.rs`.

**Fixed retained liquid** (`material_mass`, `ftx-vc2.2`). The explicit
`dry_textile_plus_fixed_retained_liquid/1` mechanical mass selector adds separately sourced liquid
to explicitly dry reference-area mass. Exact specimen/conditioning and closed co-moving no-exchange
qualification prevent wet-total double counting; mechanics additionally requires each consumed
observation and history to name the exact liquid loading. Assembly accounting shares the same
nominal mass and only sums complete source bounds. Dry heat/vapor consumers refuse this state,
because mechanical mass supplies no liquid thermal storage or wet transport. Missing selector
preserves existing behavior. See `docs/attached-mass.md`; tests: `attached_mass`.

**Permanent membrane identification** (`material_membrane_plasticity::calibration`). Whole acquired
histories replay the existing raw-Green/second-Piola incremental return map from explicitly pristine
reference states. Four source-qualified elastic observations and six independently supplied strain/
accumulation domains stay fixed; only six yield/hardening values are identified inside declared bounds.
FIT alone controls bounded multistart optimization, equivalent-candidate checks and local sensitivity;
CHECK replays the fixed choice afterwards. Missing force channels remain absent while their strain
nodes advance memory. Numerical bound projection never substitutes for stationarity, and every forward
probe/refusal/replay consumes the shared work budget. Ambiguous, incomplete or rejected reports carry
no material. Accepted source-bearing fitted quantities remain estimates with no inferred confidence,
continuous-path, measured-textile, damage, fatigue or empirical garment claim. The independent synthetic
cycle fixture and `tests/membrane_plasticity_calibration.rs` exercise signed history, coupled elasticity,
unobserved peaks, held-out isolation and constrained identification.

**Qualified irreversible bending heat** (`material_plasticity`). Optional
`bending_plastic_heat_fraction` converts only accepted curvature-yield dissipation. The canonical
compiler requires admitted evidence, a normalized fraction and bounds in [0,1], the active law's
exact specimen/conditioning, the irreversible bending work basis and an inclusive physical
temperature domain. Mechanical-only consumers do not require this observation, and inactive laws
return no conversion. Full frozen source identity is retained. No conversion default, temperature
feedback or empirical material claim is inferred. Contract and synthetic regression scope:
`docs/bending-heat.md`, `tests/material_plasticity.rs`.

**Validation** (`validate`, spec 01 §9): seam walk, truing, points of measure, report status, text table
and the role-based default fit spec. The body comes through the `BodyMeasure` trait (values, σ, landmark
heights); `Measurements` implements it for a measurement file (flat or fused) with the reference's
analytic landmark formulas, and an Anny-fitted body can implement it later. Fit specs stay JSON read with
the reference's dictionary semantics. Oracle: `tests/fixtures/oracle/validate/` (48 reports bit-exact and
48 tables identical, 9 default fit specs exact). Deviations, all on inputs the reference crashes on: a
`ratio_band` that is not `[lo, hi]` is an ERROR row; a `null` ratio without a band reads as 1.0; a
measurement entry without a value counts as missing; a point without `body` is UNMEASURABLE and not
listed as missing.

**Alteration** (`alter`, spec 01 §10): slash-spread, vertex movement, true-seam, cap-ease and
transfer-curve return a new raw JSON document, preserve unedited fields and append `meta.history` with
`origin = VECTOR_EDIT`. Coordinate changes use the reference's ties-to-even rounding. Grain/internal/
decor/trace marks follow slash-spread and cap-ease; drills, notches and placement do not. true-seam and
cap-ease use the reference's 60-step bisection (±60 mm; 0.3–3 × cap height),
a band's mean by numpy's pairwise sum, and its sentences (`:+.1f`, `:.3f`). Direct regressions use the
spec's published F33–F36 and F39–F40 values. Oracle: `tests/fixtures/oracle/alter/alterations.json`
(`tools/oracle/capture_alterations.py`): 21 cases (the drafted bolero and trousers at 80, 92 and 116 cm,
a mutated bolero, error paths); `crates/ftx-conformance/tests/alterations.rs` matches all 27,437 numbers
bit for bit, every history sentence and every structure error, and each reference error is a refusal
naming the same thing. Malformed input and non-finite results are typed refusals, not panics or JSON
nulls; invalid axes or ends, zero-length source chords and a side b on a mirrored (`.L`) copy are
refused, as are the unknown seam, missing cap seam and missing destination edge the reference crashes on.
These operations alone establish neither structural validity nor garment fit.

Plan safety deviations, covered by `tests/alter_safety.rs`: unbracketed targets return `NoRoot`, not a
silently saturated bound; non-finite residuals, zero tangents/armholes, non-positive ratios,
malformed/reversed bands and duplicate/unknown seam ids are refused. Cap refs must actually join the
requested piece to another piece and use a single cap instance; unfolded mirrored cap edges are
refused rather than applied in the wrong frame. All 21 captured oracle cases still match bit for bit,
unchanged.

**Drafting** (`draft`, spec 02 Parts B–C): `draft(program, measurements, style) → (pattern, fit spec)` for
`zouave_bolero` (with the soutache layout), `zouave_trousers` and `fez`, on a `fabric-measurements/1` document
or a flat name → value object. `draft::form` is the reference's analytic body (`body.py`: landmarks, the
girth-matched torso sections with the crotch ring solved to the total crotch length, part frames, section
radii, landmark heights; the stable default form), which the programs read for levels and placements. The
programs keep the reference's solvers step for step (60-step bisections for the neck scale, armhole scoop,
cap height, cap balance and back crotch extension; the damped 2×2 Newton that trues the trouser legs; 200-
and 400-sample lengths) and its rounding of stored geometry. The soutache border goes through
`draft::geos`, GEOS 3.14.1's own offset-curve construction ported line for line (the buffer-input
simplifier with its middle-vertex sampling, the segment generator's mitres, inside-turn crossings and
closing segments, the vertex snap), with the loops at inside corners cut where the curve crosses itself,
then clipped to the piece. Oracle: `tests/fixtures/oracle/draft/` (`tools/oracle/capture_drafting.py`):
the body for three reference wearers and a flat dict (804 numbers within 1e-9), 21 drafts (three programs
at 80, 92 and 116 cm, belly room, no soutache, no motifs, a roomy bolero, nappy, knee and ankle cuffs, a
tall fez, a four-arc fez, flat dicts with a custom size label): of about 15,000 numbers all but 40 are
bit-identical (those within 1.2e-13), every vertex, curve control and braid point included; shapely's
offset curves and clipped borders reproduced point for point (1.7e-12 mm). Refusals: an unknown style
key (`unknown_parameter`, the reference's message), a fez style out of range (`out_of_range`), missing
measurements (`invalid_document` naming every one the program lacks, `draft::missing_measurements`; the
reference's `KeyError` stops at the first). No claims: the dress-form mesh
and the simulator's placement helpers (spec 02 B.6–B.7; the drape places pieces on Anny); the fez's
taper refusal, which the style ranges make unreachable (the widest allowed sector is 314°); a braid line
that comes back within twice its inset of itself (the curve would then need the buffer's other side).

The native `draft_on_body(program, &dyn DraftBody, style)` entry point uses the same three programs
with a selected dimension and geometry authority. `DraftBody` supplies named dimensions, part-frame
landmarks, frame origins and actual section radii in millimetres; `form::Meas` adapts the analytic body.
The bolero needs two chest levels from it: `torso/armscye`, which sets the underarm, and `torso/chest`, where
the chest ease is measured. They are one level on the analytic body only (`ftx-3u75`).
Missing model geometry is not replaced with analytic widths or supplied targets. The selected-body
entry point refuses non-finite dimensions, landmarks and frames, and nonpositive dimensions or
section radii. The legacy `draft` wrappers retain their analytic behavior and eager landmark refusal
order. Body selection, source provenance and explicit passage evidence remain the caller's concern;
the interface alone establishes neither measured wearer evidence nor physical fit. Unit regressions
exercise selected levels/sections/axes, missing passage, invalid geometry and unchanged analytic
results for all three reference wearers and programs.

**Bounded thermal fits** (`material_thermal`, `tests/thermal_polynomial.rs`). A thermal series
contains either reported temperature observations or an explicitly classified polynomial fit of
maximum degree three. Coefficients are in ascending Celsius powers and canonical output units;
fits preserve their source/method/domain and never acquire measured-knot status. Admission checks
positive values at both endpoints and all interior stationary points and refuses numerically
cancellation-dominated positivity. All fitted/interpolated laws require explicit estimate consent.
Local Simpson integration is algebraically exact through cubic degree and avoids subtracting large
absolute enthalpies near equilibrium. Existing tabulated arithmetic and serialization are unchanged.
The same law reaches dry thermal stepping and source-locked surface replay; evidence qualification
is independent from physical specimen validation, uncertainty propagation and garment safety.

**Conditional steady vapor transport** (`material_vapor`, `tests/material_vapor.rs`). The canonical
material resolver supplies only source-qualified `vapor_resistance` observations in m²·Pa/W. A fixed,
common-area isothermal series assumption adds nominal layer Ret and two explicit positive films;
prescribed inside/outside vapor pressures determine potential latent heat flux and a layer pressure
profile. Caller-supplied positive latent heat converts that potential to mass flow. Water availability,
actual sweating, condensation, dry/wet thermal coupling and warmth/comfort are not inferred. Observed
specimen/method/conditions and variability remain separate from the network assumptions. Complete
positive source Ret bounds propagate monotonically through fixed areas, films, interfaces, pressures
and latent heat into optional resistance/flux/flow endpoints. Missing or unrepresentable endpoints
leave nominal results available with an explicit range-unavailable reason. No SD/CV conversion,
independence assumption, confidence interval or geometry/model-error bound is inferred; source
temperature extrapolation remains unsupported. Complete protocol differences
require explicit admission; exact filters, estimate consent and digest locks still apply. Frozen
requests replay offline. Vapor data do not supply missing mechanics or transient heat-storage inputs.

**Purchasing instants** (`material_cost`). `ftx-textile-quotes/1` retains its calendar-only observation,
scope and conflict semantics. Explicit `/2` books require UTC source timestamps and an explicit
matching-date evaluation instant. Bounded Gregorian/clock parsing and integer nanoseconds establish
ordering without platform timezones or floating-point truncation; unsupported clocks refuse. Choose
the latest observation at or before evaluation before checking inclusive source expiry, availability,
exact material lock and complete minimum/increment-rounded stock. A failed latest observation never
revives an older price. Distinct records at the same instant conflict. Quote fields retain original
source identity and estimates are not made into purchases or reserved inventory. The same evaluator
feeds ordinary price commands, marker procurement and native/WASM studies; see
`docs/textile-price-refresh.md` and the `material_cost` unit tests.

**Membrane-only history compilation** (`material_relaxation::binding`). Resolving an optional Maxwell
law checks the same source policy, equilibrium specimen/conditions, supported sheet form and stable
reference tangent as full garment mechanics, while requiring only the membrane observations it uses.
It does not require mass, bending, thickness or friction. Dynamic consumers independently require
source-qualified mass. This allows timed coupon experiments on incompletely characterized sheets
without declaring them garment-ready. Same-triangle permanent strain and Maxwell memory require the
explicit `membrane_relaxation.parallel_plasticity` model `parallel_green_maxwell_plastic/1`.
The joint qualification has its own source, method, evidence and shared specimen/conditioning;
every elastic, plastic and Maxwell observation must match. Only complete-material compilation creates
paired locks with full source identity and the intersection of physical Green-strain domains.
The elastoplastic branch sees its own stress; each Maxwell branch sees total Green strain minus its
own viscous strain. Separate numerical laws without that declaration remain incompatible. No joint
parameter identification, same-branch viscoplasticity or empirical textile qualification is inferred.
See `docs/material-parallel-memory.md` and `tests/material_parallel.rs`.

**Opt-in isotropic scalar membrane stiffness degradation** (`material_membrane_plasticity`, `ftx-ps1`).
`structure.membrane_damage_model = "isotropic_accumulated_damage/1"` (paired with
`orthotropic_green_return_map/1`) requires three matched source-bearing properties
(`membrane_damage_threshold >= 0`, `membrane_damage_rate > 0`, `0 < membrane_damage_limit <= 1 - 1e-6`)
sharing exact `specimen_id` and `conditioning` with the elastic and plastic observations. Uses
deterministic `ftx_core::det::expm1` for `d(a_tot) = limit * (1 - exp(-rate * max(0, a_tot - threshold)))`
in Simo-Ju strain-equivalence with explicit accepted-step damage updates: trial potentials, stresses,
and symmetric PSD tangents scale by `(1 - d_n)`, while step acceptance advances `d` monotonically and
reports nonnegative `damage_dissipated_j_m2 = (d_{n+1} - d_n) * (psi_el + psi_hard)` separately from
`dissipated_j_m2 = (1 - d_n) * sum_i(Y_i * |dz_i|)`. Omitting `membrane_damage_model` preserves
bit-identical behavior and fingerprints. Refuses combination with parallel Maxwell, undamaged plastic
calibration, and undamaged plastic-heat conversion; excludes fracture/rupture, monolithic softening,
and empirical textile claims. Tests: `tests/material_membrane_plasticity.rs`.

**Knitting stitch-graph IR, Knitout v2, shaping seam, V-bed VM and receipts** (`knit`, `FTX-K02` / `FTX-K03` / `FTX-K04` / `FTX-K05` / `FTX-K12`).
Pure serializable data, drafting, compilation, and discrete verification inside `ftx-pattern` with zero
dependency on `ftx-body`, `ftx-drape`, `ftx-trace`, `ftx-export`, or `spade` (preserving the 10-crate
acyclic DAG and a mechanical extraction boundary).
- `knit::ir` defines `ftx-knit/1` (`KnitDoc`, `#[serde(deny_unknown_fields)]`, required non-defaulting
  `wearer_age_class: WearerAgeClass`, `StitchNode` with hook-stack-ordered `parents: Vec<ParentRef>`,
  `ShortRowTurn`, `CableGroup`, `YarnRun`, `GaugeSpec`, `CarrierId`, `CamStitchSetting`) and lossless
  CMU Knitout v2 AST (`KnitoutProgram`, `KnitoutOp` with carrier sets, quarter-pitch `Rack`, `Amiss`,
  `Pause`, `AddRollerAdvance`, `SpeedNumber`, `PresserMode`, `CarrierSpacing`) plus canonical serializer
  `to_knitout_text` and bijective read-back parser `parse_knitout`, sealed via
  `ftx_core::receipt::canonical_json_sha256`.
- `knit::shaping` defines Seam 1 (`ShapingSurface`, `EaseProfile`, `EaseShellMesh` with open
  `boundary_rings`, `KnitShellRegion`) so `ftx-body` supplies uncapped shells without introducing
  a reverse crate edge. The source-body adapter now supplies torso, sleeve and full-upper-body
  shells using actual posed anatomical sections, exact clipping, explicit ease, named rings,
  manifold checks and exact discrete triangle-intersection audits. Rig armhole segmentation
  remains model anatomy, not a measured garment armhole or proof of continuous physical clearance.
- `knit::receipts` defines Seam 4 pure receipts: `KnitSwatchQualification` (`#[serde(deny_unknown_fields)]`,
  `material_sha256`, `machine_sha256`, `yarn_lot_id`, `was_washed_and_blocked`, `evidence`, `source`,
  `conditioning`, `allow_estimates`), `DrapeUncertaintyReceipt` (`ftx-drape-uncertainty/1`), and
  `KnitMachineCert` (`ftx-machine-cert/1`) unconditionally sealing `hardware_execution_authorized: false`,
  `physical_knitting_validated: false`, and `four_claims.fit_claimed: false`.
- `knit::profile` & `knit::vm` define built-in `MachineProfile` envelopes (Kniterate 7E, Brother KH-930/KH-270
  AYAB, `generic-vbed-12e`, `generic-slider-12e`, hand-knit, Tier-B Shima/Stoll 12E handoffs) with
  `supports_pause()` and `timing_kinematics()` (`MachineTimingKinematics` feeding
  `synthesize_regime3_intake_timeline` for Regime III yarn dyeing), plus `verify_knitout_program` and
  `verify_racking_strain` / `verify_knitout_program_with_racking_strain` (`RackingStrainSpec`) enforcing
  all 7 discrete crash & child/infant safety gates (slider ban on `Knit`/`Tuck`/`Split`, hook-stack/tuck
  caps, carrier insertion/hook/duplicate guards, whole-pitch Kniterate racking & `sqrt(g^2 + (rp/4 * p)^2)`
  cross-bed racking yarn-strain `SF >= 2.0`, manual-carriage AYAB rack/unflagged-xfer refusal,
  `UniformRoller` short-row imbalance, blocked-pitch child float limit, EN 14682 hood/neck drawstring ban,
  infant unanchored short-row eyelet refusal, and `CalibrationSwatchCaps` hard limits, with ranked repairs
  on every refusal).
- `knit::compile` consumes exact parent loop identities on independent front/back hooks, including
  stack order through cross-bed transfers. Flat courses alternate direction; full tube courses
  traverse front ascending and back descending. Bounded transfer hooks and temporary parking
  preserve unrelated loops. Reused, missing, stranded or over-capacity parents refuse. A complete
  terminal bind-off chain ends with an operator tail-securing pause; calibration swatches retain
  live loops for manual bind-off because their transfer prohibition remains in force. Open flat
  necklines may retain explicitly identified center loops while two separate carriers work
  contiguous shoulders and independent terminal bind-off chains. The compiler checks the held
  identities against live hooks, introduces the second carrier at first use, and preserves both
  the source-course holding bound and the VM's two directional passes per shoulder course.
  Held center loops require manual neckline finishing; excessive holding duration refuses.
  Optional explicit `KnitPass` schedules require complete causal coverage, strict needle order
  and consistent course/carriers/cam. Tucks retain old loop identities until knit-off; infant
  interior returns are derived from live loops, so omitting turn metadata cannot bypass anchoring.
  Earlier-course transfers are dependency ordered before formation. Declared front-bed cable
  blocks use empty back hooks and preserve their crossed parents and over/under order.
  Explicit `Split`/`Increase` nodes require a structured `split_to` main-bed/wale destination
  and one exact parent. They form a new source loop while retaining the old parent's identity
  at an otherwise empty destination. The bounded lowering splits at zero rack onto the
  opposing hook and optionally returns that retained loop to a same-bed destination using
  the existing racking/strain checks. Same-course destination formation, occupied transfer
  hooks, missing/reused/stranded parents and out-of-bed destinations refuse.
  Kniterate source controls explicitly suppress extra take-down for segmented logical passes
  and manual final drops; the exporter independently checks actual pass exposure.
- Qualified production requires an independently supplied material digest and exact agreement with
  the washed swatch's gauge, any supplied thickness and cam setting, the machine pitch/family, and retained
  material/yarn-lot metadata. `ftx knit draft|verify` accept `--material-sha256`; a qualification's
  own digest cannot select the active material implicitly.
- `knit::inspect` reports source-identified layout, shaping, yarn requirements, gauge drift, and
  software compatibility against the original machine profiles. `ftx knit inspect` and portable
  `knit_inspect_json` share this calculation; qualification and the independently selected material
  digest remain intact through compiler admission. Incomplete/overlapping yarn coverage and unknown
  supply counts remain unknown, and arithmetic overflow refuses. Lengths use declared loop/run totals;
  finishing tails and swatch allowances require an explicit waste margin. Bind-off and held-only rows
  do not add fabric height. Branched/short-row layouts do not imply one finished rectangle or a global
  gauge redraft. Machine times are estimates; software admission never authorizes hardware execution,
  validates physical knitting, or establishes fit. Inspection does not mutate or redraft the source.
- Supported drafting includes flat panels with side/armhole decreases, straight tops or held-center
  necklines with separately carried shoulders and tuck-anchored short rows, shaped torso tubes,
  half-gauge 1x1 collar/hem rib, and symmetric three-branch sleeve/torso pullovers. Four actual
  cross-branch decrease nodes join the underarms; three separate carriers and half-gauge bed
  capacity are mandatory. Torso length includes hem rib; sleeve length explicitly excludes cuff
  rib, with actual counts and quantization residuals retained. Every removed outer edge
  loop is consumed once; widening uses explicit edge cast-ons. Neckline dimensions and their
  quantization residuals describe the actual omitted center stitches and shortened center height.
  `draft_connected_panel` optionally replaces edge cast-ons with connected split increases:
  an established prior-course stockinette edge retains its old parent at the new wale,
  then the next course knits both loop identities. Existing row counts, residuals and
  per-loop yarn estimates remain; growth before established plain knitting or by more
  than one wale per edge/course refuses. Opposite-bed nonaligned splits, stacked-parent
  splits, arbitrary cable beds/permutations and arbitrary mesh-to-branched-garment synthesis refuse. Single-bed rib requests refuse without changing the
  requested rib count. The independently added four-piece seamed pullover remains separate from
  the three-branch machine schedule.
- Measured trousers use the shared native/portable `BodyKnitInput` selector `garment: "trousers"`.
  Only canonical waist/hip/thigh/ankle girths plus explicit signed ease determine circumference;
  cuff-to-crotch, crotch-to-hip and hip-to-waist lengths remain authored garment dimensions.
  Two distinct carriers form independent half-gauge leg tubes. Plain-round split increases
  preserve old parent identities at the new edges; only the initial cuffs cast on. One plain
  round after cuff rib and at most one new logical wale per edge/round are mandatory.
  One same-bed parent pair on each bed joins the crotch, leaving exactly `2*thigh_count-2`
  stitches before bounded narrowing through independently quantized hip and waist stations.
  Every decrease consumes all removed loops; the continuous waist chain binds off the final
  opening. Missing carriers/back bed, total half-gauge width, unsupported hip expansion,
  insufficient shaping depth/hook capacity and the 5000-course/1000000-stitch budget refuse.
  Exact source basis, uncertainties, requested/actual dimensions and residuals survive in
  the sizing report. Cuff rib is inside leg length; waist rib and the terminal bind-off have
  separately stated added heights. No crotch gusset, asymmetric seat rise, elastic insert,
  drawstring, anatomical-shell-to-branched AutoKnit, physical knitability or fit is inferred.
- No-claim boundary: discrete VM verification and parametric/autoknit shaping establish software kinematics
  and declared constraint checks only — never physical knitability, yarn-lot equivalence, unattended machine
  safety, or real-body fit.

**Continuous yarn-dyeing IR, machine profiles and qualification** (`dye`, `FTX-K13`).
Pure serializable data and fail-closed qualification gates in `ftx-pattern` with zero solver or raster-decoder
dependency:
- `dye::ir` defines `ftx-dye-program/1` (`YarnDyeProgram`, `#[serde(deny_unknown_fields)]`, required
  non-defaulting `wearer_age_class`, five-regime `DyeingRegime` IA..IV, contiguous positive-speed
  `DyeSegment`s, sacrificial `startup_leader_m`/`shutdown_trailer_m`, mandatory `not_for_garment_wear: true`
  on `CalibrationSwatchOnly`, and `Regime3IntakeTimeline`).
- `dye::machine` defines `DyeMachineProfile` (`DyeApplicatorKind`, `CapstanPinSpec`, `DancerAccumulatorSpec`,
  `DyePrimarySpec`, oven temperature/length/scorch cap, line speed/accel bounds, and optical fiducial sensor
  capability).
- `dye::qualification` defines `YarnDyeingQualification` (`#[serde(deny_unknown_fields)]`, `material_sha256`,
  `dye_machine_sha256`, `yarn_lot_id`, `dye_lot_id`, `OpticalMeasurementBasis` including `CalibratedChartScanner`,
  `UnqualifiedUncalibrated`, and `EstimateOnly`, capillary `wick_dispersion_mm`, bounded `shrinkage_axial_pct`,
  `wet_tenacity_retention_ratio`, `yarn_breaking_force_n`, optional `yarn_tg_c`, `washing_off_validated`,
  `ISO 105-C06`, `ISO 105-X12`, `saliva_fastness_validated`, `evidence`, `source`, `allow_estimates`), refusing
  estimated optical/coupon records without opt-in and enforcing child/infant wash-off and fastness thresholds
  fail-closed.
- `dye::receipt` defines standalone Seam-4 `DyePlanUncertaintyReceipt` (`ftx-dye-uncertainty/1`,
  `#[serde(deny_unknown_fields)]`, sealed via `canonical_json_sha256`, carrying `DyeDriftLedger`,
  `DyeFeatureFloorSummary`, `DressedAppearanceSummary`, and `DyeFourClaimsStatus`), forcing
  `color_fidelity_claimed: false` whenever uncalibrated/unqualified/estimated and unconditionally sealing
  `visual_realization_swatch_verified: false`, `hardware_execution_authorized: false`,
  `physical_dyeing_validated: false`, and `fit_claimed: false`.
- No-claim boundary: IR validation and qualification checks do not substitute for physical Exp-4 bleed/wash
  coupons, spectrophotometer calibration, or unattended dye-rig execution.
