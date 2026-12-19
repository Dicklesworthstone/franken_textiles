# Textile materials — common data and resolution contract

Status: initial implementation, 2026-10-13. This extends the comprehensive plan's fabric input (§1.1)
and drape material field (§11); it is not evidence of measured commercial-fabric physics or real fit.

## One authority, with honest coverage

`ftx-pattern::materials` owns `ftx-textile-catalog/1` records so the drape, exports, CLI and browser can
consume the same data without depending on a physics crate. No additional crate or runtime dependency.
The design follows frankensim's distinction between material cards, physical consumers and uncertain
inputs; no frankensim source code is copied. A material is a specimen/product variant, not just a fiber
name. Fiber, yarn/thread, woven, knit, nonwoven/felt, hide, fill and laminate are different record levels.
Construction descriptors identify spinning, weave/knit, finishes, tanning, thickness condition and SKU.
A blend's dry mass fractions are not a justified homogenization law. Yarn/fiber/fill records cannot be
passed to the shell solver even when someone supplies similarly named numbers.

Every numeric property carries a canonical unit, a source key, a method, evidence class, optional bounds,
and explicit test conditions. Sources carry a reference, access/measurement date and a note. Published
supplier specifications are not independently measured. Estimates require explicit opt-in. Unknown is an
absent property, not zero; a misspelled material identifier never falls back to a cotton-like default.
The catalog supports additional attributes without pretending that every consumer understands them.

## Bench scale readings

When `conditioning.notes.scale_id_role_width_mm_length_mm_mass_g` is present, the
recorder retains one weighed square per nonblank line. Read the five comma- or
tab-separated fields in the order given by the key. Require unique IDs, explicit
FIT or CHECK roles matching any printed suffix, and positive finite dimensions and
grams. A numbered kit square such as M01 may occur only once across both roles.
For each role in input order, the recorded areal mass must equal grams times 10⁶
(g/m²) or 10³ (kg/m²) divided by width times length in mm². Keep this operation
order and the full precision of the recorder. A tenfold change in raw grams can
otherwise pass the held-out check when the derived array stays unchanged.
Direct areal measurements without a scale note remain valid.

## Bench strips and independent widths

In `ftx-bench-observations/1`, the printed kit labels B and S followed by 0, 45 or 90
and the suffix _FIT or _CHECK identify one cantilever or weighted cut, direction and
partition. Match these labels case insensitively. Other IDs retain their own spelling.
The recorder's optional `conditioning.notes.strip_photo_stations` is a JSON string
containing the loaded distances in mm, conditional uncertainties, image SHA-256 and
station identities. Each entry must reproduce exactly one load on the named cut, including
the original dimensions, unit, orientation, role, extension and optional transverse width.
An image or station can occur only once. These observations require estimated strip evidence
and explicit estimate admission. The retained record allows a consistency check. It cannot
authenticate the photograph or establish the origin of an unannotated file.

The small-strain uniaxial model in the bench kit predicts loaded width
`w = w0 (1 − νθ ΔL / L0)` at the observed extension. The transverse ratios are ν12 at
0°, ν12 E2/E1 at 90° and E45/(2 G12) − 1 at 45°. For a bias cut, rotating the
orthotropic compliance gives axial and transverse compliances (A + 1/G12)/4 and
(A − 1/G12)/4 respectively, with A = 1/E1 + 1/E2 − 2ν12/E1. All coefficients come
from FIT. The independent force residual cannot detect a wrong CHECK width at fixed extension.

Report supplied CHECK widths, predictions, signed prediction minus observation, RMS and
peak absolute errors in `membrane_strips.length_unit`. An optional positive
`max_check_abs_width` requires widths at every CHECK station and rejects errors above
that limit. With CHECK widths but no declared limit, report the residuals and withhold
real-specimen qualification. A legacy force-only check has no width verdict. A width
comparison tests the stated linear law only and does not establish garment fit.

## Mechanical consumer vocabulary

| Property key | Unit | Meaning |
|---|---|---|
| `areal_density` | `kg/m2` | Dry fabric mass per undeformed area, including its stated finish |
| `warp_stiffness`, `weft_stiffness` | `N/m` | Effective membrane moduli; wale/course axes for knits |
| `poisson_warp_weft` | `1` | Major Poisson ratio, with reciprocal nu21 = nu12 E2/E1 |
| `shear_stiffness` | `N/m` | Engineering in-plane shear modulus |
| `bending_rigidity` | `N*m` | Effective sheet bending rigidity, independent of membrane modulus |
| `thickness` | `m` | Full sheet thickness at the recorded compression/conditioning state |
| `friction_skin`, `friction_self` | `1` | Interface-specific coefficients at recorded conditions |

Moduli, mass and thickness must be positive, bending/friction nonnegative, and the orthotropic stiffness
positive definite. Constituent bulk Young's modulus in Pa is NOT accepted as sheet stiffness in N/m.
The solver retains its existing grain rotation and gathered-seam compression field. This first effective
law is not a nonlinear yarn/loop homogenizer, hysteresis law, damage law or anisotropic bending model.

`Material::mechanics` remains the strict complete-contact capability check. The ordinary drape uses
`mechanics_for_contacts` with its actual self-contact policy: when self-contact is disabled, absent
`friction_self` remains `null` in the resolved mechanical report and cannot become a frictionless
interface. Body friction is still required, and supplied same-sheet observations retain all unit,
evidence and physical-value checks. Enabling self-contact requires the complete same-sheet and
unlike-sheet table before meshing. Source freezing and flat drafting/export do not require unused
mechanical properties; their own consumers enforce the capabilities they actually use.

Per-piece drape admission compiles mechanics only for source pieces not explicitly
marked `sim:false`. Excluded selections and unused defaults still pass canonical source,
unit, shape and digest validation and remain in the receipt; they cannot add contact
offsets, require phantom pair friction or contribute constitutive histories. Supplied
interface observations remain validated against all declared piece snapshots, while the
active matrix covers only simulated sources. Every active piece needs its own complete
selection or a complete inherited default. Missing placement never implies exclusion.
Uniform legacy active cloth can retain excluded source selections without changing its
legacy numerical path or becoming characterized. Cutting/BOM scope remains independent.

The extensible property map also admits test-qualified tensile/tear/cut resistance, abrasion cycles,
flammability results, ignition and decomposition observations, thermal conductivity/resistance, vapor
resistance, air permeability, absorbency, shrinkage, colorfastness, UV performance, yarn tex/denier,
twist, thread counts, stitch geometry, fill power and loft. These are observations, not universal
certifications. A cut-resistance force needs its test standard; a burn-test class needs its jurisdiction,
method and conditioning. Unknown coatings/finishes never imply laser-safe or child-sleepwear-safe.

Direct tensile-test observations use `tensile_maximum_force` and `tensile_force_at_break` in N,
with original kgf normalized by exactly 9.80665 N/kgf. `tensile_displacement_at_break` is the
reported instrument displacement in m, not local strain. Source-axis labels and specimen geometry
stay in conditions; neither force becomes a warp/weft stiffness or strength per unit width.
`reported_thickness` is inspectable gauge thickness in m and does not supply the separately
qualified `thickness` required for contact or the unloaded clearance required by manufacturing.

## Unloaded manufacturing clearance

`Material::unloaded_thickness(allow_estimates)` and `ResolvedMaterial::unloaded_thickness()`
are the shared admission boundary for sewing stacks, folded plies, knife programs and browser
capability inspection. They prefer the separate canonical `unloaded_thickness` property, in m,
with the same dimensional conversion, source, evidence, method and optional bounds as other
quantities. An explicit observation requires nonempty `conditions.specimen_id` and
`conditions.conditioning`, plus exactly `conditions.thickness_state: "unloaded"`.

For example, this is an **invented software-test observation**, not a textile recommendation:

```json
"unloaded_thickness": {
  "value": 0.8, "unit": "mm", "bounds": [0.7, 1.0],
  "evidence": "estimate", "source": "synthetic",
  "method": "Independent synthetic unloaded observation",
  "conditions": {
    "specimen_id": "synthetic-sheet",
    "conditioning": "synthetic dry state",
    "thickness_state": "unloaded"
  }
}
```

The source key must resolve to a complete source record, estimates require the selection's
explicit consent, and the nominal value and every supplied bound must be positive and finite.
Manufacturing uses the reported upper endpoint when present; absent bounds remain absent and
the nominal value carries no invented tolerance. A selected retained-liquid state requires this
particular observation to qualify the same wet specimen, conditioning and liquid loading.

An explicit unloaded observation may coexist with pressure-conditioned `thickness`. It neither
replaces that gauge in heat/contact consumers nor recovers unloaded loft by a guessed law.
Pressure, force or gauge qualifiers on the explicit observation contradict unloaded admission;
zero or unknown pressure alone is not proof of recovery. Recorded unloading history may accompany
an independent unloaded measurement, but does not supply a recovery law or extrapolation.

For compatibility, an ordinary `thickness` remains usable when it has no structured pressure,
force, gauge or loading-state qualifier and the selection has no compression/selected-load
marker. Recognized qualifier families include `pressure_*`, `gauge_*`, `compression_*`, and the
existing `thickness_test_pressure`, `measurement_pressure`, `measurement_force_n`, contact/load
and history keys. Presence blocks that fallback even when its value is unknown or zero; method,
conditioning and source prose are never parsed into a physical law. This compatibility path is
not new empirical clearance evidence. `reported_thickness` is never a fallback. An invalid explicit
`unloaded_thickness` refuses instead of reviving an older ordinary thickness.

Unknown clearance blocks only the consuming manufacturing operation. The original thermal/gauge
observation, independent marker geometry and purchasing remain useful. This admission rule does
not establish measured machine clearance, workholding, cutting quality, sewn fit or safety.

## Fixed retained-liquid mechanical state

The optional `structure.mechanical_mass_model` selector
`dry_textile_plus_fixed_retained_liquid/1` adds `retained_liquid_areal_density` (kg/m²) to
explicitly dry substrate mass on dry reference textile area. Both quantities must identify the
same specimen and conditioning; additional liquid requires a qualified closed co-moving
no-exchange regime. All consumed mechanical observations additionally require the exact
`retained_liquid_kg_m2` qualification. Ordinary mechanical and assembly-mass consumers use the
same total, while retaining the two source terms and only complete summed endpoints. This model
does not infer wet stiffness from dry stiffness or convert moisture regain into mass. Dry thermal
and vapor consumers refuse the selected state pending independent coupled liquid storage/transport.
Full input and consumer contract: [attached-mass.md](../attached-mass.md#fixed-retained-liquid-on-a-textile).

## Independently qualified incoming liquid streams

The accepted-step wet-mechanics schema `ftx-coupled-liquid-mechanics/4` is the phase-specific contract. `phase_specific_incoming_velocity_mass_exchange_frozen_mechanics/1`
qualifies constant phase-specific streams. Every physical instance
declares `incoming_stream_velocities_world_m_s: {supply: [x,y,z], condensation: [x,y,z]}`;
both finite world-frame velocities are required, including for an inactive stream. The older
single `incoming_velocity_world_m_s` field and the interval schedule are forbidden in this model. Existing evaporation-only,
co-moving exchange and single-velocity qualifications keep their original semantics.

The thermal authority supplies exact accepted supplied, condensed and evaporated triangle masses.
Supplied and condensed mass remain distinct until each stream's one-third reference-triangle
shares reach the actual welded vertices. At each endpoint, all incoming shares mix with the old
dry/accessory/liquid mass once: `v_new = (m*v + sum(a_i*u_i))/(m + sum(a_i))`.
Mixing work is `0.5*m*|v-v_new|² + sum(0.5*a_i*|u_i-v_new|²)`. Evaporation then leaves at
`v_new`. Per-triangle total and split incoming masses must agree within the existing floating-point
mass tolerance; malformed, unrepresentable or overflowing transfers refuse without state changes.
The result uses `ftx-coupled-liquid-mechanics-result/4`, retains the complete independent source
qualification and reports aggregate momentum, bulk energy and mixing dissipation separately from
thermal sensible/latent heat. No source velocity, heat conversion, wet material law, drainage or
empirical garment qualification is inferred. This is an explicitly declared endpoint closure;
mechanical time-step refinement remains necessary.

Schema `ftx-coupled-liquid-mechanics/3` remains the published scheduled-interval model `scheduled_incoming_velocity_mass_exchange_frozen_mechanics/1`. It
declares `incoming_velocity_world_m_s_by_interval` for every instance: one finite world vector
per mechanical keyframe interval, covering exactly the request's boundaries (1–16 intervals).
Each accepted substep uses its enclosing interval's common incoming velocity for both supply and
condensation, including after thermal subdivision. Constant and phase-specific velocity fields
are forbidden in this variant. Constant schedules reproduce the single-velocity transfer law;
changing directions affects the next actual cloth step. Exact qualifications remain in the
result and comparison protocol. The scheduled result schema stays `ftx-coupled-liquid-mechanics-result/3`. Combining phase-specific `/4` fields with this `/3` contract is
unsupported and refuses; neither model is silently averaged or interpolated.

## Joint cylindrical permanent-set and recovery identification

`ftx-cylinder-calibration/5` uses the existing cylindrical-holder inverse solver to identify
two to five explicitly selected coefficients spanning both an existing permanent-set law and
an existing Maxwell spectrum. At least one target must be a directional yield/hardening
coefficient and at least one must name a Maxwell stiffness ratio or recovery time with its exact
branch ID. The complete source-qualified `parallel_green_maxwell_plastic/1` network, fixed
elastic tensor, untargeted observations, loading protocol and original validity domains remain
authoritative. Missing laws, unqualified observations and absent replacement consent refuse.

The same three-start, finite-difference excitation, independent FIT/CHECK, spatial and temporal
refinement, aggregate-work and FIT-only support gates precede publication. A successful result
marks only selected quantities as estimates and binds both families to the same joint-calibration
SHA-256 receipt. Each selected quantity retains its family marker and
`cylinder_joint_fit_sha256`; all quantities naming that receipt require identical FIT support.
Ordinary material resolution enforces this support without the original inverse request. Later
independent family refits retain the unchanged quantities and intersect their inherited domains.
This identification does not establish measured material behavior, inside-clamp slip, damage,
a same-branch viscoplastic law or garment fit.

## Thermal consumer

`ThermalStack::evaluate` computes dry one-dimensional steady conduction through series layers, with
explicit area, inner/outer temperatures and a combined boundary-film resistance. It prefers tested
`thermal_resistance` in `m2*K/W`, otherwise requires `thickness` in `m` and `thermal_conductivity` in
`W/(m*K)`. It never derives warmth from fiber name, fill power or a marketing label. The output is signed
heat flow in W, not a comfort index, clo certification, temperature rating or survival guarantee.
Wind, sweating, evaporative transport, air-gap geometry, layer compression, transient storage, seams,
thermal bridges, metabolism and thermoregulation are outside this scalar stack consumer.

The separate steady body-coverage consumer accepts source-qualified centerline bridge excess over
its exact unbridged stack. It preserves original area conduction and adds only the observed linear
excess times current covered length and signed reservoir temperature difference. Exact source model,
ordered material/interface/film identities and geometry/temperature domains are required. Shared
boundaries partition each line once; unqualified heterogeneous seam sides, uncovered intervals,
duplicate physical paths and unsupported exterior/transient bridge modes refuse. The ordinary
scenario total-coverage heat objective consumes baseline plus bridge power, with source-qualified
comparison protocols and frozen replay. This is not a generic seam microgeometry or comfort model.
See [steady-thermal-coverage.md](../steady-thermal-coverage.md#qualified-seam-and-closure-thermal-bridges).

### Conditional source ranges under opaque-gray exterior radiation

Steady sheet and body-coverage comparisons may propagate complete constant transport and selected
outer-face emissivity intervals through the existing qualified exterior boundary. Convection, air
and radiant temperatures, geometry, films, interfaces and face selection remain fixed. Every
consumed transport observation and the actual emissivity observation require explicit bounds;
missing intervals leave the nominal calculation available but exclude reported-range decisions.

The common arithmetic solves the monotone balance at every resistance/emissivity corner. For each
fixed emissivity, signed heat is monotone in resistance; for fixed resistance it is monotone in
emissivity (its direction depends on the radiant reservoir). Thus all four corners enclose the
complete rectangle, including opposing convection/radiation and heat-flow sign changes. Every
corner's outer-face temperature must remain in the intersection of the qualified convection and
optical domains. Temperature-dependent transport, unsupported interfaces and unrepresentable
endpoint arithmetic still withhold ranges. No confidence interval or empirical accuracy follows.

Radiative ranges carry an explicit `exterior` receipt with their emissivity and outer-face
temperature envelopes. Their `total_resistance_m2_k_w` contains only material, interface and
inside-film resistance; radiation is a nonlinear boundary, never an invented constant film.
Convection-only receipts and their existing arithmetic remain unchanged. Producer and comparison
admission share the endpoint authority and independently retain exact material, face and area
identities; covered regions expose only the actual outermost layer and keep bare films separate.

## Dated purchasing and finite observed stock

`ftx-textile-quotes/1` may bind an offer to `material_sha256`, the exact resolved material
snapshot used for its width and specimen identity. A supplied lock must match before any price
conversion; a same-ID material edit cannot inherit that offer. Legacy observations without the
optional lock retain their existing ID-based behavior and do not establish snapshot qualification.
The optional `available_quantity` is the supplier's observed capacity in the quote's original
`unit`, not packages or the area of pattern pieces. It is finite and nonnegative; absence means
unknown capacity. The complete minimum/increment-rounded order must fit a stated capacity.
Neither these dated observations nor their hashes reserve inventory or guarantee stock at checkout.

Price scopes and cut-procurement markets may set `require_observed_quantity: true` to exclude
unknown capacity; omission preserves legacy observational pricing. Select the latest observation
in the exact market before checking expiry, availability, snapshot identity or quantity. A later
insufficient or mismatched observation must not revive an older offer. Eligible offers retain
whether quantity sufficiency was observed, and excluded latest observations retain their reason.
Marker procurement must keep total cost unknown when any material has no eligible whole-order
offer. Missing stock numbers never mean infinite stock or zero cost.

## Verification

The optional `ftx-wang2011-linearization/1` request prepares an ordinary frozen material from exact
source-origin observations; it is not a second constitutive solver. It requires explicit estimate
admission, a dated approximation rationale and a physical Green-strain box in `[E11,E22,2E12]` order.
All four source coefficients must name the same source/specimen/conditioning and tensor-shear
origin basis. The conversion uses G12=C33/2 and the unchanged source normal block. Existing
membrane/history laws, conflicting source identities and unstable origins refuse. The generated
`TabulatedMembrane` carries estimate evidence and enforced domain bounds; original observations and
the parent material hash are retained. No unrelated bending/contact/thermal property is inferred.
Native and portable consumers share this operation. See [Wang2011 materials](../wang2011-materials.md).

Synthetic unit tests cover anisotropy, explicit estimate admission, missing fields, dimensional mistakes,
non-finite inputs, constitutive stability, zero friction/bending, unsupported material levels, blend mass
balance, source references/bounds, duplicate catalog IDs and a known-answer series thermal stack. These
are software/physics checks, not measurements of any commercial fabric. Existing parity paths must remain
unchanged unless a material is explicitly selected.

## Prescribed pressure conditioning

`ftx-material-compression/1` prepares an ordinary, content-locked `Selection` through
`material_compression::condition`; it does not add a parallel material or contact solver.
The request owns the original material, sources, fixed specimen/conditioning/loading branch,
pressure table and target Pa. Positive loft is nonincreasing on the declared branch. Exact knots
retain authored observations; in-domain interpolation is an explicitly admitted estimate.

Every retained scalar must be observed in the complete pressure-row keyset or have an explicit
source-qualified invariant covering the entire table. An original fixed-pressure observation must
also lie inside that invariant range; malformed or conflicting pressure qualifiers refuse.
Sampled areal mass is prohibited, and retained reference mass is unchanged. No bulk-density/loft
mass reconstruction, conductivity mixing or thickness-derived stiffness is inferred. At most one
thermal resistance/conductivity authority survives. Unqualified scalar properties, response blocks
and `*_model` selectors are removed and named in the receipt; missing consumer inputs remain missing.

The report's `selection_json` is the exact portable selection text; display-layer numeric
reserialization must not replace it. Reserved `compression_` structure markers identify the prescribed
state and prevent reconditioning its incomplete result. These selections do not by themselves
establish unloaded manufacturing clearance: a separately qualified `unloaded_thickness` is needed.
The existing pressure-qualified sewing path retains its independent loaded-stack checks. This establishes neither
dynamic pressure/loft coupling nor moisture, recovery or empirical garment performance.
See [Pressure-conditioned materials](../pressure-conditioned-materials.md) for the runnable native and
browser workflow, full qualification rules and synthetic known answers.

Explicit acquired-branch changes use `material_compression::stack::qualify_branch_change`,
shared by standalone compressed thermal histories, moving-sheet heat and material-study replay.
The original material, specimen, conditioning, consent, layer order and reference mass stay fixed;
an independently sourced transition identifies both branches and the actual reversal pressure.
Every layer must join at its current thickness with zero entry travel and work. Thermal consumers
add their own unchanged cell-capacity and pressure-invariant storage checks. Moving-sheet schema
`ftx-motion-surface-compression/2` binds such joins to authored intervals and exact physical
instances, while version `/1` retains its original monotone contract. This allows declared
loading/unloading/reloading histories without inferring a recovery-time law, contact pressure,
mechanical heating, wet-material qualification or empirical garment performance.
