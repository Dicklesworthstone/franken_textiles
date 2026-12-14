# Textile-owned free liquid, evaporation, condensation and drainage

## Liquid exchange coupled to cloth motion

An optional `motion.transient_surface.mechanical_coupling` qualification connects textile
water to ordinary accepted mechanical steps. The original `ftx-evaporating-liquid-mechanics/1`
qualification remains limited to initial-liquid water `/1` and evaporation. A separate
`ftx-coupled-liquid-mechanics/1` qualification also admits supplied liquid and condensed vapor,
using water `/1`, `/2`, `/3` or `/4`, including prescribed liquid drainage in water `/4`.
Both bind every retained material instance and the complete
material/interface report, and explicitly qualify frozen membrane, bending and contact behavior
over the entire thermal temperature and liquid-loading domains. No dry constitutive law is
silently promoted to a wet law. Pinned cloth coordinates and material that already
contains fixed retained-liquid inertia remain outside these models.

The same coupling accepts explicitly selected `coupled_knit_shell/1` materials
on ordinary sewn pattern panels, including mixed knit and woven assignments.
It retains the nonlinear knit membrane, its characterized strain support,
asymmetric panel bending and optional yarn-slip hysteresis. Admission compares
the actual solver laws and play banks with their canonical source records;
copying a material hash onto a changed solver cannot qualify it. Water updates
inertia and gravity without replacing knit response by its scalar origin tangent
or clearing accepted history. Hysteresis continues to require implicit Euler.
The qualification must independently establish that every selected law remains
valid over the entire liquid-loading and temperature domain. This does not
derive wet coefficients from dry observations.

The existing dry drape supplies the initial geometry and velocity. At motion time zero,
the declared liquid is an initial co-moving inventory; this is not a wet equilibrium or an
inferred deposition process. Each accepted interval first solves cloth and contact with its
current liquid mass, then evolves the existing thermal/water model on the accepted
geometry, and finally applies its independently qualified incoming and outgoing mass. The next
mechanical interval uses the resulting inertia and gravitational load. Source-triangle reference areas
own water, and the real seam weld map distributes its lumped mass exactly once. Attached
accessory mass remains separate and unchanged.

For these version-1 mechanical qualifications, the admitted mean velocity of both incoming and outgoing mass equals the local accepted cloth
velocity. This explicit co-moving boundary condition leaves cloth velocity unchanged during
mass transfer. The separately qualified version-2 momentum model below accepts prescribed incoming
velocities. Incoming and exported momentum, bulk kinetic energy and signed
gravitational potential energy are mechanical boundary terms,
separate from the thermal model's latent and sensible enthalpy. This is a first-order
sequential coupling: mechanical step refinement is required, especially near dryout, even
if the thermal substeps are already small. A failed thermal or mechanical interval refuses
the coupled motion and restores all accepted-state histories; it cannot fall back to a
successful dry trajectory. Uncoupled requests retain their existing independent heat
failure behavior. Numerical conservation and synthetic convergence do not establish wet
fabric behavior or real garment fit.

### Mechanical qualification fields

The optional `mechanical_coupling` object requires the following fields. Its source is
independent of the thermal/water qualification; choosing the same material alone does not
authorize frozen wet mechanics.

| Field | Required value or meaning |
| --- | --- |
| `schema` | `ftx-evaporating-liquid-mechanics/1` for evaporation only; `ftx-coupled-liquid-mechanics/1` for qualified incoming/outgoing flow |
| `model` | Corresponding `co_moving_evaporation_frozen_mechanics/1` or `co_moving_mass_exchange_frozen_mechanics/1` |
| `material_report_sha256` | SHA-256 of `serde_json::to_vec(&run.report["material"])` from the ordinary selected-source drape, including all material assignments and unlike-sheet interfaces |
| `bindings` | Every retained instance exactly once, including dry instances and separate mirrored instances |
| `bindings.<instance>.material_sha256` | Exact normalized material hash used by that instance's water binding |
| `bindings.<instance>.maximum_liquid_loading_kg_m2` | Positive upper bound; must cover Water's entire declared `[0, maximum]` loading domain |
| `bindings.<instance>.temperature_range_c` | Inclusive `[minimum, maximum]` covering the entire authored Water pressure-table domain |
| `source` | `{reference, accessed_on, note}` identifying the independent mechanical qualification |
| `evidence`, `allow_estimates` | Existing evidence class and explicit estimate consent, separate from the material and water consent |
| `method`, `qualification` | Nonempty method and basis for the chosen co-moving transfer model with the exact frozen membrane, bending, contact and material-history laws |

Obtain the material report from the same ordinary drape before opting into this coupling;
hash its canonical parsed JSON using the Rust serialization above, not pretty-printed file
bytes. A changed assignment, material or interface requires a new exact qualification.
For material studies, each alternative must match its own actual source; one variant's
permission cannot be reused for a different material. The first and final motion samples,
each thermal trace row, and the final heat report retain the relevant mechanical inventory.
The native/portable integration example is
`evaporating_mechanical_water_replays_in_native_portable_and_named_case_decisions` in
`crates/ftx-cli/tests/accepted_body_workflow/surface_water.rs`; its numbers are deliberately
synthetic, with no implied textile qualification.

Bidirectional results use `ftx-coupled-liquid-mechanics-result/1`. The existing outgoing
`exported_momentum_kg_m_s`, `exported_kinetic_energy_j` and
`exported_gravitational_energy_j` fields remain separate from thermal enthalpy. The additional
`exchange` object records cumulative `incoming_mass_kg`, `outgoing_mass_kg`, initial admitted
liquid momentum/kinetic/gravitational energy, and the corresponding cumulative incoming quantities.
Each retained thermal trace row includes the same compact mechanical ledger. Its incoming mass
must equal supplied plus condensed water; its outgoing mass must equal evaporation plus any
qualified liquid drainage. Every source
triangle independently satisfies `remaining = previous + incoming - outgoing` before any solver
mass changes. Small floating-point transfer residuals stay visible; unrepresentable positive
transfers refuse. Existing attached-mass receipts keep dry `cloth_mass_kg` and accessory sources,
with changing liquid separately reported as `exchanging_liquid_mass_kg`.

The real consumer regression
`incoming_mechanical_water_replays_actual_native_portable_and_named_case_decisions` exercises
supply and condensation in both native commands, the portable API, named-case comparisons and
manufacturing coexistence. A sewn-motion regression confirms that liquid acquired after one
accepted solve changes the next solve. Kernel tests independently check shared-vertex mass,
momentum and bulk energy, and growing-mass oscillator convergence. None qualifies an actual wet
fabric or an unspecified incoming-flow velocity.

### Prescribed incoming velocity and mechanical mixing work

`ftx-coupled-liquid-mechanics/2` with model
`prescribed_incoming_velocity_mass_exchange_frozen_mechanics/1` adds an independently qualified
world-frame `incoming_velocity_world_m_s: [x, y, z]` to **every** instance binding. Each vector
is constant over the motion request and applies to both supplied liquid and condensed vapor for
that instance. Different pieces may have different incoming velocities. All existing material,
interface, loading, temperature, source and estimate-consent requirements still apply. Missing,
null or nonfinite vectors refuse; older mechanical versions cannot accept this field.

At a welded vertex, let `m, v` be the previous total mass and velocity, and `a_i, u_i` each
incoming stream's lumped mass and qualified velocity. All incoming streams first mix perfectly
inelastically with the retained dry textile, accessories and liquid:

```text
v_new = (m v + sum(a_i u_i)) / (m + sum(a_i))
D_mix = 0.5 m |v - v_new|² + sum(0.5 a_i |u_i - v_new|²)
```

Outgoing evaporation and qualified drained liquid then leave at `v_new`. The thermal inventory still owns the final mass;
equal incoming/outgoing mass therefore changes momentum even when no liquid remains. Stable
relative-momentum arithmetic preserves an exactly co-moving stream without creating an impulse,
and squared relative speeds make mixing dissipation nonnegative without cancellation or clipping.
Every transfer is staged before changing solver mass or velocity. Pinned coordinates remain
unsupported; accessory mass contributes to inertia without being relabeled as water.

The result schema is `ftx-coupled-liquid-mechanics-result/2`. Its `exchange` ledger additionally
retains cumulative `mixing_dissipation_j`; incoming momentum and kinetic energy use the prescribed
stream velocities, and outgoing quantities use the mixed endpoint velocity. The existing kinetic
transfer residual is `K_after - K_before - K_in + K_out + D_mix`. Mixing work is **not** deposited
as thermal heat: no conversion fraction, physical deposition profile or empirical qualification is
inferred. Sensible/latent enthalpy and bulk mechanical energy retain their separate authorities.

Known-answer tests cover multiple streams sharing welded vertices, equal-net throughflow,
Galilean invariance, exact co-moving behavior and overflow rollback. Constant-rate accretion
reproduces the independent control-volume momentum solution and converges to its logarithmic
position history under mechanical-step refinement. Actual sewn motion with attached accessories
checks a late thermal failure restores the complete pre-motion state and that replay is identical.
These are software and numerical guarantees, not rain interception, inferred runoff, measured wet laws,
damage or real garment validation. A changing source velocity requires a separately supported
qualification.

### Separate supplied-liquid and condensed-vapor velocities

`ftx-coupled-liquid-mechanics/4` with model
`phase_specific_incoming_velocity_mass_exchange_frozen_mechanics/1` qualifies two constant world
velocities per instance through `incoming_stream_velocities_world_m_s`:

```json
{"supply": [0.2, 0.1, -0.5], "condensation": [-0.1, 0.3, 0.4]}
```

These example values are synthetic. Both finite vectors are required, including for an inactive
phase; the older `incoming_velocity_world_m_s` and interval schedule fields are forbidden. Older mechanical versions
reject the new field. All material, source, domain and consent requirements above still apply.

The thermal adapter retains the accepted supplied and condensed increments separately, then
lumps each through the real weld map. Their sum must reconcile to aggregate incoming mass before
any state changes. Both phase streams enter the same vertex mixing equation above, together with
all neighboring material instances; evaporation and qualified liquid drainage leave only after that single mixing operation.
Opposing stream momenta can cancel while their kinetic energies and mixing dissipation remain
positive. No averaged source velocity replaces these separate energy terms.

Results use `ftx-coupled-liquid-mechanics-result/4`, retain both qualified velocities, and use the
same cumulative mechanical ledger as version 2. Thermal reports retain separate supplied and
condensed mass. Mixing work remains separate from thermal enthalpy. Independent welded-vertex,
opposing-stream, Galilean and rollback tests, plus native/portable named-case replay, exercise this
numerical capability. Phase-specific constant velocities remain available as schema `/4`. Time-varying phase-specific
velocities use the separately versioned schema below. Empirical wet-fabric behavior remains unsupported.

### Scheduled supply and condensation velocities

Use `ftx-coupled-liquid-mechanics/5` with model
`scheduled_phase_specific_incoming_velocity_mass_exchange_frozen_mechanics/1` when supplied liquid
and condensed vapor each need an independently qualified velocity in every mechanical keyframe
interval. Every instance binding replaces the constant phase object with:

```json
"incoming_stream_velocities_world_m_s_by_interval": [
  {"supply": [0.2, 0.1, -0.5], "condensation": [-0.1, 0.3, 0.4]},
  {"supply": [-0.3, 0.4, 0.2], "condensation": [0.5, -0.2, 0.1]}
]
```

The array length must exactly match the mechanical keyframe intervals for every retained instance.
Both finite phase vectors are explicit in every entry, even when one phase carries zero mass in that
interval. The thermal authority still provides the accepted supplied and condensed masses separately;
the mechanical mixer applies their corresponding interval velocities at the shared welded vertices.
Momentum cancellation never erases either stream's independently accumulated kinetic energy or
inelastic mixing work. There is no interpolation, velocity averaging, or fallback to a constant phase
velocity.

Schemas `/1`–`/4` reject this field, and `/5` rejects the aggregate constant/scheduled fields and
the constant phase-specific field. Missing, extra, short, nonfinite or ambiguous schedules refuse
before state mutation. Results use `ftx-coupled-liquid-mechanics-result/5`; the existing cumulative
mass, momentum, kinetic, gravitational and mixing-dissipation ledgers are unchanged. Drainage remains
an independently qualified outgoing water process and, in this version, still leaves co-moving with
the post-mixing cloth velocity. Whole-motion rollback and comparison protocol identity retain the
complete phase schedule. This is a numerical boundary condition, not a rain, condensation, runoff or
wet-material measurement claim.

### Changing incoming velocity across keyframe intervals

Use `ftx-coupled-liquid-mechanics/3` with model
`scheduled_incoming_velocity_mass_exchange_frozen_mechanics/1` to prescribe a separate incoming
world-frame velocity for each mechanical keyframe interval. Replace the constant velocity field
in **every** instance binding with:

```json
"incoming_velocity_world_m_s_by_interval": [
  [0.2, 0.1, -0.5],
  [-0.3, 0.4, 0.2]
]
```

This example declares two intervals; the actual request must have exactly two keyframes.
The first vector applies from the initial state to the first keyframe, and the next from that
keyframe to the second. Every accepted mechanical substep, including thermal dryout subdivisions,
uses its enclosing keyframe's vector. There is no interpolation or inferred flow direction.
All supplied and condensed incoming water for an instance still shares that interval's velocity.

The source must qualify the complete schedule and the existing exact material/interface,
loading and temperature domains. Missing, null, nonfinite, extra or short schedules refuse,
as does supplying constant or phase-specific fields alongside the schedule. Older versions reject the new field.

The result uses `ftx-coupled-liquid-mechanics-result/3` and retains the same separate mass,
momentum, bulk energy and mixing-dissipation ledgers. Constant schedules reproduce version-2
transfer arithmetic. Schedule changes enter the next actual cloth step; whole-motion failure
restores the original solver and histories. Comparison protocol identity includes the exact
mechanical qualification for motion-dependent consumers, while static and manufacturing
comparisons remain independent. Native, portable and browser reports retain the original
schedule. Drainage requires the independent water `/4` source below. This velocity extension supplies no rain interception, phase-specific flow, mixing
heat, new wet constitutive law or empirical garment qualification. Phase-specific supply and condensation velocities are schema `/4`, not a second `/3` model. Combining `/3` and `/4` fields refuses.

### Qualified outgoing recoil

Use `ftx-coupled-liquid-mechanics/6` with model
`scheduled_phase_specific_incoming_and_outgoing_velocity_mass_exchange_frozen_mechanics/1` to retain
the `/5` phase-specific incoming schedules and additionally prescribe evaporation and drainage
velocity **relative to the post-incoming-mixing cloth velocity** in every keyframe interval:

```json
"outgoing_stream_velocities_relative_to_cloth_m_s_by_interval": [
  {"evaporation": [0.0, 0.0, 0.4], "drainage": [0.2, 0.0, -0.1]},
  {"evaporation": [0.0, 0.0, 0.2], "drainage": [-0.1, 0.1, -0.2]}
]
```

Every retained instance has exactly one finite pair per mechanical interval. The actual world velocity
of each outgoing phase is the accepted post-incoming-mixing cloth velocity plus its qualified relative
vector. At each welded vertex the retained cloth/liquid velocity recoils so total momentum is conserved.
Opposing evaporation and drainage momenta may cancel, but their separate kinetic energies cannot.

Creating relative outgoing velocity can require mechanical work. The exchange receipt therefore adds
`outgoing_separation_work_j`, computed without cancellation as the sum of relative-stream kinetic
energy plus the retained-mass recoil term. The kinetic residual becomes final retained kinetic energy
minus previous kinetic energy minus incoming kinetic energy plus outgoing kinetic energy plus incoming
mixing dissipation **minus** this separation work. Separation work is a mechanical boundary term; it
is not deposited into the thermal sensible/latent ledger and no heat-conversion fraction is inferred.

Schema `/6` rejects constant or aggregate incoming velocity fields, incomplete interval arrays,
nonfinite vectors and mixed outgoing policies. Older schemas reject the outgoing-recoil field and
retain their exact co-moving outflow behavior. Drainage still requires water `/4`; an inactive drainage
phase keeps an explicit velocity but contributes zero momentum and zero energy. Whole-motion failure
rolls back the recoil state and all ledgers. This contract supplies no jet-pressure law, droplet-size
model, runoff direction, aerodynamic coupling, measured wet constitutive behavior or empirical garment
validation.

Ordinary single-case and named-case material/design studies admit complete `/5` and `/6` histories
through the shared comparison authority. Admission checks the exact source qualification and
interval schedules, every retained instance, phase masses, mechanical transfers and thermal balance.
Separation work must be finite, nonnegative, initially zero and cumulative, with no increase when
outgoing mass is unchanged. Older models cannot carry this field. The workbench shows separation
work beside incoming mixing loss while keeping both out of the sensible/latent energy table.

## Thermal water model

`motion.transient_surface.surface_water` evolves explicitly declared **free liquid on the textile**
together with the existing independent-sheet temperature history. Version 1 starts from an initial
inventory. Version 2 also admits independently sourced delivery rates and incoming liquid temperatures.
Version 3 adds independently qualified condensation and re-evaporation, including incoming vapor
sensible energy and latent release.
Version 4 admits independently sourced, stock-limited prescribed drainage, with optional condensation.
Version 5 closes evaporation and condensation against one independently sourced finite vapor inventory
shared by every textile patch, with optional prescribed drainage.
Evaporation removes latent energy from that textile/liquid system, so cooling changes subsequent
vapor demand. Water remains attached to its source material triangles as the cloth moves.

This is a conditional numerical model. No repository material is automatically qualified for this
coupling. The request must cite evidence for the liquid/boundary inputs and for retaining the exact
selected material's frozen dry thermal law and effective vapor resistance across the specified
temperature and water-loading domain. The dry law can retain its independently characterized
temperature dependence. This does not identify absorption, sorption, capillary flow,
changing wet conductivity, physiology or real garment performance.

## Authored request

Add an optional `surface_water` object to `ftx-motion-surface-heat/1`. The same typed scenario passes
through the native and browser material-scenario workflows; no separate portable solver exists.
The following lists required fields and their meaning. Numbers are supplied by the caller, never
defaulted from fiber names, a saturation formula or a different measured conditioning state.

| Field | Contract |
| --- | --- |
| `schema` | `ftx-textile-surface-water/1` for initial-only liquid; `/2` for prescribed supply; `/3` for supplied liquid and qualified reverse phase transfer; `/4` for supply and prescribed drainage, with optional qualified condensation; `/5` for supply, condensation and a finite shared vapor reservoir, with optional drainage |
| `model` | `inner_cell_equilibrium_free_film_frozen_properties/1` |
| `bindings` | Map containing every retained instance name, including mirrored instances separately |
| `bindings.<instance>.material_sha256` | Exact normalized source material hash already used by mechanics and dry heat |
| `bindings.<instance>.initial_liquid_kg_m2` | Nonnegative kg per **reference** material m²; use explicit zero for dry instances |
| `maximum_liquid_loading_kg_m2` | Positive upper end of the qualified loading domain; lower end is zero |
| `liquid_specific_heat_j_kg_k` | Positive constant liquid sensible capacity |
| `latent_heat_j_kg` | Positive constant latent energy relative to liquid at the sampled temperature |
| `enthalpy_reference_c` | Explicit common reference for liquid storage and exported sensible enthalpy |
| `wet_vapor_pressure_pa` | 2–128 `[temperature_c, pressure_pa]` knots; temperature strictly increases, pressure is nonnegative and nondecreasing |
| `outside_vapor_pressure_pa` | Nonnegative ambient pressure for each mechanical keyframe interval in versions 1–4; omit or use an empty array in version 5, whose reservoir solves pressure |
| `inside_film_resistance_m2_pa_w` | Positive declared vapor film before the material Ret |
| `outside_film_resistance_m2_pa_w` | Positive declared vapor film after the material Ret |
| `replenishment_kg_m2_s` | Version 1 requires exactly zero; versions 2/3/4/5 omit this field and require `supply` |
| `condensation` | Required in versions 3/5, optional in version 4, forbidden in versions 1/2; independently qualified reverse-transfer object below |
| `drainage` | Required in version 4, optional in version 5, forbidden in versions 1/2/3; independently qualified prescribed liquid-export object below |
| `vapor_reservoir` | Required only in version 5; independently qualified finite inventory and pressure law below |
| `source` | Existing `{reference, accessed_on, note}` provenance object |
| `evidence` | `measured`, `published` or `estimate` for the explicit coupling inputs |
| `allow_estimates` | Independent opt-in required for `estimate`; never relaxes a material selection's evidence policy |
| `method` | Method for the fluid and pressure inputs |
| `qualification` | Source basis for retaining locked dry thermal/Ret observations throughout the full temperature/loading domain |

The selected materials still need their ordinary source-qualified dry heat capacity, areal mass,
thermal resistance and `vapor_resistance`. Constant properties and the canonical `thermal_response`
conductivity/specific-heat laws are accepted. The latter retain their exact source domains and
integrated enthalpy; a temperature-dependent material cannot fall back to a scalar average.
A material substitution changes its hash and requires new coupling qualification; the old binding
cannot silently authorize a new specimen.

### Select independently qualified materials in one scenario

Instead of `surface_water`, a surface-heat request may contain `surface_water_alternatives`:
an array of 1–64 complete water requests in the formats above. The collection may contain at most
65,536 total instance bindings. It is retained unchanged in the shared scenario and its motion
identity; each evaluated garment selects exactly one entry by its **complete retained
instance-to-material-hash assignment**. Material names, fiber families and study candidate keys do
not participate in selection. No matching assignment or multiple matching assignments refuses the
water/heat history while preserving independent consumers.

Every entry supplies its own source, evidence, estimate consent, method, qualification and exact
material hashes. Its qualified maximum liquid loading may differ. All other physical inputs must
agree, including initial loading on every instance, phase schema, liquid properties, pressure and
temperature histories, vapor films, supply/drainage schedules and finite-reservoir conditions.
Changing these operating inputs belongs in a separately declared scenario, rather than being hidden
inside a material comparison. Every entry is checked even if it is not selected.

The collection is mutually exclusive with the single `surface_water` field, `mechanical_coupling`
and `coupled_water_alternatives`. It supplies heat and free-liquid feedback. Select the paired form
below when liquid must also change mechanical mass and momentum. Existing single water requests
retain their supported mechanical coupling and original numerical behavior.

Successful heat reports retain the complete original `request` and add
`surface_water_selection: {index, request_sha256}`. The index is zero based; the digest identifies
the selected, ordinarily serialized water request. `surface_water.request` retains that exact
selected qualification. Comparison admission independently reconstructs the match from the
evaluated garment's material assignments, checks the chosen request and digest, and applies the
existing complete-history mass/energy checks. The collection remains the common comparison
protocol, so each fabric can select its own qualified request without rewriting source identities.

The browser's existing retained-motion controls, seven textile-water criteria and named cases
accept this form. Results show which source qualification was selected. Saved requests replay
through the native and portable APIs without a browser-specific solver. Missing thermal/vapor
properties, invalid sources and out-of-domain histories still refuse; the selector supplies no
missing measurements or wet constitutive law.

### Select paired thermal and mechanical qualifications

A surface-heat request can instead contain `coupled_water_alternatives`: an array of 1–64 pairs.
Each pair has exactly two fields, `surface_water` and `mechanical_coupling`, containing the complete
existing water request and independent mechanical qualification. Across the collection there may
be at most 65,536 instance assignments, counting each paired assignment once. The paired form is
mutually exclusive with the top-level single water/coupling fields and uncoupled alternatives.

Each pair must qualify the same complete instance-to-material map in both sources. Its mechanical
loading and temperature domains must contain the complete water domain. Every pair is validated,
including unused alternatives. Source metadata and containing qualification domains may differ;
thermal operating inputs, mechanical transfer schema/model and every imposed incoming/outgoing
phase-velocity schedule must agree. Repeated complete water assignments are rejected even if their
mechanical material-report hashes differ.

The actual retained material assignment selects one pair. Before initializing mechanical liquid
mass, the existing binder independently verifies its `material_report_sha256` against the complete
ordinary material/interface report. The original request remains unchanged. Successful heat results
add `coupled_water_selection: {index, pair_sha256}`, with a zero-based index and the canonical digest
of the complete selected pair. The selected water request remains in `surface_water.request`;
the selected mechanical qualification remains in `mechanical_coupling.qualification`.
The uncoupled `surface_water_selection` receipt is absent.

Paired requests opt into mandatory coupling before heat initialization. A missing or stale pair,
incompatible domain, failed transfer or late thermal refusal cannot continue as dry motion. The
existing whole-motion rollback applies, while independent initial/static and manufacturing outcomes
remain available under their ordinary contracts. Existing water /1–/5 and evaporation-only plus
coupled mechanical /1–/6 consumers retain their conservative transfer and recoil behavior.

Comparison admission checks the complete selected pair, actual material report and thermal/mechanical
accounting. This also applies when only motion, strain or contact is scored. Relevant thermal,
vapor and requested heat-conversion methods and conditions then contribute to the comparison
protocol because they affect the trajectory; static and manufacturing-only decisions retain their
independent protocols.

The browser retains paired collections through original-motion inputs, saved cases and water
criteria, and displays both selected source references and the pair digest. These qualifications
authorize the existing mechanical/interface laws over a declared liquid/temperature domain;
they do not supply missing measurements, infer wet constitutive changes, or establish physical
garment agreement.

### Different initial temperatures for wet garment pieces

The containing `motion.transient_surface` policy can supply the existing
`initial_instance_temperatures_c` map together with either `surface_water` or
`surface_water_alternatives`. This applies to all five uncoupled water versions: initial liquid,
prescribed supply, qualified condensation, drainage and a finite shared vapor reservoir. The scalar
`initial_temperature_c` remains the explicit fallback for retained instances missing from the map.

Names identify exact retained physical instances. The thermal initialization receipt binds their
resolved temperatures to the source model and every retained triangle. Shared material columns do
not merge different starts. Every applied temperature must lie in its dry thermal law's domain and
the selected water-pressure table, including initially dry pieces that can later receive liquid.
A fallback used by no retained instance does not enter these domain checks or reported extrema.

Each scalar instance value initially gives a uniform through-thickness textile temperature; its liquid shares the
inner-cell temperature. Initial liquid sensible enthalpy is the sum of each patch's initial mass
times `liquid_specific_heat_j_kg_k * (initial_patch_temperature - enthalpy_reference_c)`. Final liquid
storage subtracts this original patch-specific energy. Evaporation, incoming liquid/vapor mixing,
drainage and reservoir exchange then use the same existing transport and thermal solvers.

Material/scenario comparison independently reconstructs the exact initial ownership and liquid
enthalpy. Dry storage uses each source material's enthalpy integral from that patch's own starting
temperature. Sample bounds aggregate initial enthalpy by material column once: one pass over source
patches, then one pass over material columns for each retained sample. The enthalpy audit therefore
avoids a per-sample scan of all starting patch states. A forged map, owner, domain or initial-energy
balance refuses admission.

For a nonuniform starting state, `motion.transient_surface` instead accepts
`initial_instance_temperature_profiles_c`. This is a complete map from every retained physical
instance to exactly `cells_per_layer` temperatures, ordered from the declared inside boundary to
the outside boundary. It cannot be combined with `initial_instance_temperatures_c`. The required
legacy `initial_temperature_c` remains finite but is unused in this mode; missing instances or cells
refuse rather than acquiring a fallback, interpolation or averaged temperature.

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

These illustrative values are authored initial conditions. Every cell must qualify against its
material, water and any requested dissipation-conversion domains. Initial dry storage integrates
each cell's original source enthalpy; liquid begins at the first, inside cell's temperature. The
outer-cell temperature and the profile average cannot replace that liquid temperature. Subsequent
heat conduction, phase exchange and optional liquid mechanics use the existing full cell state.

The result binds these profiles in `ftx-motion-surface-initial-condition/2`, with the exact model,
instance and triangle-owner identities, `cell_order: "inside_to_outside"`, the keyed
`instance_temperature_profiles_c` object and extrema over all actual initial cells. Comparison
admission reconstructs both the initial profile and the dry initial-to-final enthalpy independently,
then reconciles the complete liquid sensible/latent ledger. Existing scalar requests retain their
original receipt shape and numerical path.

Direct `mechanical_coupling` and `coupled_water_alternatives` can use the same initial-temperature
map. The mechanical binder checks every actual source cell against its exact owner's independently
qualified mechanical domain. Each domain must contain the complete water temperature and loading
domain, and the full dry material/interface report hash must match. Different starts do not relax
those requirements or change the prescribed incoming/outgoing phase velocities.

Accepted liquid exchange continues to update the next mechanical interval's mass and momentum.
Thermal sensible/latent energy remains separate from mechanical mixing dissipation and outgoing
separation work. Direct and material-selected pairs use the same initialization and integrator.
The complete initial-state receipt is also required when a comparison scores only motion, strain
or contact. A late coupled failure restores the whole original solver and publishes no partial
trajectory or uncoupled fallback. Independent static and manufacturing results remain available.

Moving body-coverage heat retains its dry contract. This sheet extension does not supply wet
constitutive laws, profile remapping onto moving body coverage or empirical garment qualification.
Explicit independent-sheet profiles use the existing thermal, water and mechanical authorities;
they do not infer a measured preparation state or a thermal restart.

### Temperature-dependent textile storage and transport

All five water versions use the existing nonlinear dry thermal authority when the selected material
has a tabulated or polynomial temperature law. No extra conductivity or heat-capacity fit is created.
The coupling qualification must support retaining those exact profiles over the declared liquid
loading range; dry characterization alone does not establish wet-property invariance.

For reference dry mass `md` in the inner cell and remaining liquid mass `m1`, the step's storage law is

```text
Hcombined(T1) - Hcombined(T0)
  = md * integral(Cp_dry(T), T0..T1) + m1 * cp_liquid * (T1 - T0).
```

The source-preload inverse uses this strictly increasing combined enthalpy for either heating or
cooling. It brackets against the applicable measured temperature endpoint and refuses an unsupported
preload instead of extending the source law. The same implicit finite-volume solver evaluates
conductivity at the solved cell temperatures. The liquid term appears only in the inner cell;
every other cell retains its dry enthalpy. Dry storage in reports removes the added liquid term,
so liquid storage, supplied/condensed enthalpy and latent exchange still reconcile separately.
At exact dryout the remaining capacity is zero and the ordinary dry law advances the rest of the
interval. The frozen dry material/model identity remains unchanged throughout.

Variable-law liquid histories reserve the existing 129 cell-operation allowance per cell and
thermal substep, covering the bounded enthalpy inversion. Constant-only histories keep their
previous work accounting. A late domain, inversion or budget failure rolls back the whole accepted
mechanical interval, including water, temperature and source counters.

Material/scenario comparison reconstructs final dry storage from the same source integrals. Sampled
temperature ranges bound each material's enthalpy inside its own qualified domain; `Cp(Tfinal)*ΔT`
is not admitted as a substitute. This enables the existing native, portable and browser scenario
consumers without changing the water request schemas or inventing a wet constitutive law.

### Prescribed liquid supply

Water versions 2–5 require a `supply` object. Schema `ftx-textile-liquid-supply/1` prescribes delivery
without a finite upstream inventory; version 2 adds the shared finite source described below. The `bindings` map
contains exactly the same instance names as the top-level water bindings, including dry/zero-feed
instances. Each entry has `rate_kg_m2_s` and `temperature_c` arrays, one value per mechanical keyframe
interval. Rates are nonnegative kilograms per **reference material square metre per second**;
temperatures describe the incoming liquid, not a replacement textile temperature. Every incoming
temperature must lie inside the raw qualified temperature domain. Rates and temperatures remain
constant within their declared interval while accepted mechanical samples and thermal substeps
can subdivide that interval.

The supply also declares its own `source: {reference, accessed_on, note}`, `evidence`,
`allow_estimates` and `method`. Estimate consent is independent of both the free-film qualification
and material selection. The source must describe delivery of the same qualified liquid. A feed
does not imply sweat, rain interception, absorbed moisture, transfer from the body reservoir or an
empirically characterized wet textile. Those connections need separately supported models.

For example, the supply portion of an explicitly synthetic two-interval request can be:

```json
{
  "schema": "ftx-textile-liquid-supply/1",
  "bindings": {
    "front": {"rate_kg_m2_s": [0.00001, 0.00002], "temperature_c": [20, 25]},
    "back": {"rate_kg_m2_s": [0, 0], "temperature_c": [20, 20]}
  },
  "source": {
    "reference": "test:prescribed-liquid-feed",
    "accessed_on": "2026-10-23",
    "note": "Synthetic delivery to demonstrate the request; not measured fluid or textile data"
  },
  "evidence": "estimate",
  "allow_estimates": true,
  "method": "Artificial piecewise-constant reference-area delivery"
}
```

### One finite liquid source shared by the garment

Use `supply.schema: "ftx-textile-liquid-supply/2"` with a required `finite_reservoir` to draw the
prescribed piece rates from one finite, homogeneous liquid inventory. This owner is shared by every
retained triangle and piece, including pieces with different reference areas or material assignments.
The original rates are delivery demands; once the source is empty, subsequent demand delivers no
water. There is no refill or implicit transfer from the separate body wet-film model.

The nested source qualification has this shape. All values below are synthetic examples:

```json
"finite_reservoir": {
  "schema": "ftx-textile-liquid-reservoir/1",
  "model": "well_mixed_constant_temperature_liquid_inventory/1",
  "initial_liquid_mass_kg": 0.001,
  "temperature_c": 30.0,
  "source": {
    "reference": "test:finite-liquid-source",
    "accessed_on": "2026-11-20",
    "note": "Synthetic shared liquid inventory, not a measured wearer or textile"
  },
  "evidence": "estimate",
  "allow_estimates": true,
  "method": "Homogeneous withdrawal from a finite constant-temperature liquid source",
  "qualification": "Declared initial inventory and temperature shared by every recipient"
}
```

Initial mass must be finite and nonnegative. Every supply binding's temperature must equal the
source temperature in every interval, including intervals with zero delivery demand. That temperature
must lie inside the water model's qualified domain. Source evidence and estimate consent are
independent of delivery, textile, and vapor qualifications. Supply `/1` forbids `finite_reservoir`;
`/2` requires the complete object, and explicit null is invalid.

At each accepted state the source sums `reference_area × rate` over all recipient triangles. Its
remaining mass divided by that total rate supplies an exact exhaustion event. The same event bounds
all recipients and any finite-vapor pressure trials, alongside textile dryout and the thermal step
limit. All recipients receive their prescribed rates until that event; the remaining physical time
continues with zero liquid feed. Neither a changing current cloth area nor a finer thermal timestep
duplicates stock or extends delivery. Rounding at exhaustion is assigned deterministically while
retaining a visible conservation residual. Unrepresentable positive transfers refuse.

The source joins the existing accepted-step transaction. Discarded pressure probes consume no liquid,
and a later thermal or mechanical failure restores donor inventory together with textile water,
temperature, and mechanical histories. The source composes with condensation, drainage, qualified
liquid mechanics, and the finite vapor reservoir. Condensation and drainage keep their own owners;
neither silently refills the source.

Every thermal trace and final water result includes `supply_reservoir`, with schema
`ftx-textile-liquid-reservoir-result/1`:

| Field | Meaning |
| --- | --- |
| `initial_liquid_mass_kg`, `remaining_liquid_mass_kg`, `supplied_liquid_mass_kg` | One shared source inventory and cumulative actual withdrawal |
| `requested_liquid_mass_kg`, `unmet_liquid_mass_kg` | Complete authored delivery demand and the portion requested after the source was exhausted |
| `temperature_c`, `elapsed_seconds` | Fixed qualified source temperature and accepted physical duration, including time after exhaustion |
| `exhaustion_events` | Zero until positive stock is exhausted, then one; an initially empty source has zero events |
| `liquid_enthalpy_change_j`, `exported_liquid_enthalpy_j` | Source sensible-storage change and energy delivered to the textile, using the water model's explicit heat capacity and enthalpy reference |
| `mass_balance_error_kg`, `enthalpy_balance_error_j` | Source conservation residuals, separate from the textile and vapor ledgers |
| `demand_balance_error_kg` | `(supplied - requested) + unmet`, separate from physical liquid conservation |

Requested delivery integrates the original rates over the entire accepted duration, including
empty-source time and later changes to the delivery schedule. Unmet demand is accumulated directly
over those empty-source intervals, preserving small shortfalls without subtracting two large totals.
It is an unsatisfied operating requirement, not water removed from a physical owner. Discarded
probes and rolled-back intervals retain neither requested demand nor shortfall.

Homogeneous withdrawal leaves source temperature unchanged: its storage change is the negative
of delivered sensible enthalpy. The existing textile mixing equation receives that same delivered
mass and energy. Material comparisons independently reconstruct shared exhaustion from original
reference areas and keyframe schedules, then check each patch, every trace, and the donor ledger.
Changing the source inventory or temperature changes the operating case. The browser retains the
original qualification and displays the remaining stock and energy account.

This supplies a finite delivery boundary, without a physiological sweat model, body-to-cloth contact
transfer, absorbed moisture, automatic rain interception, or empirical wet-garment qualification.

## Discrete physical model

Each independent material triangle retains its initial liquid mass as loading times reference area.
Its free liquid shares the **inner cell-centre temperature**. It is not an independently solved outer
surface film or a body reservoir. Without the separately qualified `mechanical_coupling`
option above, water does not add mechanical mass.

At a thermal substep's initial temperature, interpolate the authored wet-pressure table without
extrapolation and ask the canonical qualified Ret network for potential mass flux. Multiply that
flux by the current triangle area. The earliest positive `remaining_mass / evaporation_rate` over
all wet triangles limits the substep, alongside the existing thermal maximum step. At a dryout event,
remove exactly the remaining water; the remaining physical time still advances through dry heat.
No unmet demand evaporates from a dry triangle.
Patch dryout times within `64 * f64::EPSILON` relative event-time roundoff share that event.
Time is measured from the start of the accepted mechanical interval, including earlier thermal
substeps. A dryout that lands at the scheduled timestamp completes that step, including its
remaining share of mechanical heat. The complete depleted inventory enters the outgoing phase
and its latent, sensible and mechanical accounts. Genuinely later dryouts retain their liquid.

In version 1, evaporation can leave a small positive film whose heat capacity rounds away
when added to a constant dry cell capacity. If the initial film capacity was resolvable, the
solver can account for the remaining liquid's sensible energy separately. It solves the dry
column with the signed source, then subtracts the liquid's `C * ΔT` from that source and checks
that the resulting preloaded temperature is identical in floating point. Otherwise it refuses
the step. This preserves the remaining mass, its sensible storage and its later latent outflow.
Temperature-dependent columns and models with supply still require resolvable combined capacity.

With version 2, the supplied mass rate is the authored rate times reference triangle area; current
area still controls potential evaporation. A wet triangle's depletion time becomes
`remaining_mass / (evaporation_rate - supply_rate)` when evaporation exceeds supply. At zero stored
liquid, actual evaporation is limited to the smaller of potential demand and supply. Excess delivery
rewets that triangle. This continuous, well-mixed discrete closure can sustain evaporation after
dryout without inventing water. A step that would exceed the qualified maximum reference-area loading
refuses the complete accepted interval; it never clips the inventory or invents overflow/drainage.

For an accepted substep, let `m0` and `m1` be old and remaining liquid masses, `e = m0 - m1`, `c` the
liquid specific heat, `L` the latent heat and `Tref` the explicit sensible reference. Vapor mass and
exported vapor sensible energy both sample `T0`, the initial inner-cell temperature. The conserved
balance, including independently requested mechanical heat `Q`, is:

```text
ΔH_dry + c [m1 (T1 - Tref) - m0 (T0 - Tref)]
       + e c (T0 - Tref) + e L = E_inside - E_outside + Q
```

The two liquid sensible terms reduce to `m1 c (T1 - T0)`. Therefore the existing implicit thermal
solver temporarily receives **remaining** liquid capacity in the inner cell and signed source
`Q - e L`. Its source material, dry capacities and public dry model identity stay unchanged. This
also keeps a dryout remainder on the original dry heat authority. Qualified exterior convection/
radiation and independently selected membrane/Maxwell/bending heat can coexist with the film.

For version 2, let `s` be the supplied mass and `Ts` its incoming temperature during the substep.
Then `m1 = m0 + s - e`, and the right-hand side of the same full balance additionally contains
`s c (Ts - Tref)`. The remaining-capacity heat equation receives the signed source
`Q - e L + s c (Ts - T0)`. This mixing term changes the actual computed textile temperature;
incoming enthalpy is not merely added to a report. The final and every retained sample separately
report supplied mass and sensible enthalpy, and the full energy residual subtracts that incoming
enthalpy. Changing the common sensible reference changes storage/flow labels but leaves temperatures
and the complete energy balance invariant.

This is an explicit mass-transfer / implicit heat discretization. Halving thermal step size is
needed to assess accuracy; energy conservation is not a convergence certificate. All material-cell
temperatures must remain inside the raw table's qualified domain. Versions 1 and 2 refuse wet pressure
below ambient or a post-step crossing into condensation. Every version refuses unrepresentable
mass/time/capacity or a budget failure. A smaller `max_step_s` can resolve numerical overshoot;
it does not create missing evidence.
The whole accepted mechanical interval stages its temperature, liquid and source counters together
and publishes no partial heat state on failure. Without mechanical coupling, independent mechanical
results and other consumers survive. With coupling, the entire dependent motion rolls back as above.

## Condensation and subsequent re-evaporation

Version 3 explicitly admits reverse exchange in the same retained free-film model. Set
`schema: "ftx-textile-surface-water/3"`, keep the independently qualified version-2 `supply`
(including explicit zero rates when no liquid is delivered), and add:

```json
"condensation": {
  "schema": "ftx-textile-condensation/1",
  "vapor_temperature_c": [40.0, 10.0],
  "source": {
    "reference": "test:synthetic-reversible-film",
    "accessed_on": "2026-10-27",
    "note": "Invented software example; no measured fabric or vapor qualification"
  },
  "evidence": "estimate",
  "allow_estimates": true,
  "method": "Prescribed incoming vapor temperatures in two mechanical intervals",
  "qualification": "Synthetic reverse use of the exact locked Ret, phase transfer onto wet and dry patches, and constant latent plus cp_liquid effective sensible enthalpy over the full declared pressure, temperature and liquid-loading domains"
}
```

There must be one vapor temperature for every mechanical keyframe interval, inside the same qualified
temperature domain. Reverse-transport evidence and estimate consent are independent of both the base
film and liquid supply. A forward Ret observation or a material name does not establish reverse
permeation, nucleation on a dry textile, or validity of this enthalpy approximation. The source must
justify those assumptions for the exact frozen material and its declared domain. Versions 1 and 2
reject this extension; removing or failing its qualification does not silently enable condensation.

The canonical fixed Ret network supplies a signed flux from the initial substep temperature:
positive pressure difference evaporates available liquid; negative pressure difference condenses
incoming vapor onto that same triangle. Current area controls transfer, while reference area owns
the resulting liquid. Water can condense onto an initially dry patch and later evaporate when the
boundary pressure changes. This is an independent-sheet inner-cell film, not a prediction of dew
location inside an arbitrary garment layer stack.

Let `a` be condensed mass, `Tv` the explicit incoming vapor temperature and retain the earlier symbols.
The inventory becomes `m1 = m0 + s + a - e`. The full balance is:

```text
ΔH_dry + c [m1 (T1 - Tref) - m0 (T0 - Tref)]
       + e c (T0 - Tref) + e L
  = E_inside - E_outside + Q + s c (Ts - Tref) + a c (Tv - Tref) + a L
```

The existing implicit heat equation therefore receives remaining liquid capacity and source
`Q - e L + s c (Ts - T0) + a c (Tv - T0) + a L`. Both incoming sensible energy and latent release
change the solved textile temperature. The effective convention uses the already supplied **liquid**
sensible coefficient for both vapor enthalpy labels and a constant latent heat; it does not derive a
real gas heat capacity or temperature-dependent latent heat. That approximation requires explicit
qualification over the requested domain. Changing the common enthalpy reference only relabels the
storage/flow terms and does not change computed temperatures.

Version 3 uses `ftx-textile-surface-water-result/3`. It retains every version-2 field and adds
`condensed_liquid_kg`, `condensation_latent_energy_j` and `incoming_vapor_sensible_energy_j` to every
sample and the final receipt. Final patch rows retain condensed mass and incoming sensible energy.
Existing `latent_energy_j` remains nonnegative **evaporative removal**; condensation release is kept
separately. The mass residual is `remaining + evaporated - initial - supplied - condensed`, and the
full energy residual subtracts incoming vapor sensible energy and condensation latent release.

Nominal comparison metrics `textile_water_condensed_mass_kg` and
`textile_water_condensation_latent_energy_j` use the same admitted complete history. Admission checks
exact sources, per-patch inventory, mass/energy totals and interval-temperature-weighted incoming
enthalpy. No statistical bounds, unsampled-time guarantees or empirical condensation rates are
inferred. Maximum liquid loading still refuses transactionally; there is no invented runoff,
drainage or absorbed-water law. Mechanical water mass requires the separate incoming/outgoing
qualification above. Refinement remains necessary when pressure
reverses within a thermal step.

## Prescribed liquid drainage

Use water `schema: "ftx-textile-surface-water/4"`, retain the complete version-2 `supply`, and
add an independent drainage qualification. `condensation` is optional; omitting it retains the
same condensation refusals as version 2. Supply must remain explicit even when every rate is zero.
This example is synthetic and supplies no empirical runoff law:

```json
"drainage": {
  "schema": "ftx-textile-liquid-drainage/1",
  "bindings": {
    "front": { "rate_kg_m2_s": [0.001, 0.002] },
    "back": { "rate_kg_m2_s": [0.0, 0.001] }
  },
  "source": {
    "reference": "test:synthetic-prescribed-drainage",
    "accessed_on": "2026-10-31",
    "note": "Illustrative boundary input, not measured textile drainage"
  },
  "evidence": "estimate",
  "allow_estimates": true,
  "method": "Explicit reference-area liquid export demand",
  "qualification": "Stock-limited co-moving drainage at the old inner-cell temperature, with proportional evaporation/drainage sharing on empty cloth"
}
```

Every retained instance, including dry and mirrored instances, needs exactly one binding and one
finite nonnegative rate per physical keyframe interval. Rates use source-triangle **reference
area**, independently of the current area used for vapor transport. This source, evidence,
estimate consent, method and qualification are independent of the supply and material sources.
The qualification explicitly covers the stock limit, co-moving liquid export, sensible enthalpy
convention and competition with evaporation.

For one frozen thermal substep, let `I` be supplied plus condensed input, `E` evaporative demand,
and `D` prescribed drainage demand, all in kg/s. Wet inventory changes at `I - E - D`. A net
depleting patch splits exactly at `liquid / (E + D - I)` before continuing with zero stock.
On empty cloth, available incoming mass is shared proportionally between `E` and `D` when their
combined demand exceeds `I`. Excess inflow can rewet the patch. Neither phase can export water
that is unavailable. The complete loading cap still applies: insufficient drainage refuses the
interval instead of silently discarding overflow.

Drained liquid exports `mass * liquid_specific_heat_j_kg_k * (old_inner_temperature -
enthalpy_reference_c)`. It carries **no latent term**. Water result `/4` adds cumulative
`drained_liquid_kg` and `exported_liquid_sensible_energy_j` to every retained water sample,
final total and per-patch result. The separate balances are:

```text
remaining + evaporated + drained = initial + supplied + condensed
dry_storage + liquid_storage + exported_vapor_sensible + exported_liquid_sensible
  + evaporative_latent = net_boundary + qualified_material_heat
  + supplied_sensible + incoming_vapor_sensible + condensation_latent
```

All four incoming/outgoing mechanical models can carry drainage. Their schema continues to
identify the incoming velocity law, including separate supply/condensation velocities in mechanical
`/4`. The evaporation-only mechanical model refuses drainage. Full mechanical reports add
`drained_liquid_mass_kg`; compact samples add `drained_liquid_kg`. These fields are explicit,
including zero at admission, only for a drainage request. Existing evaporation counters continue
to mean evaporation, while `exchange.outgoing_mass_kg` is evaporation plus drainage. Both outgoing
phases share the co-moving endpoint velocity after incoming mixing and retain a single bulk
momentum/kinetic/gravitational export ledger, separate from thermal enthalpy.

The nominal `textile_water_drained_mass_kg` objective or inclusive constraint uses the admitted
complete history. Comparison admission checks exact source bindings, rates over each physical
interval, reference-area demand limits, separate phase mass totals, sensible enthalpy within the
qualified temperature domain, and agreement with every mechanical sample. The complete water
policy participates in protocol identity. These checks do not infer gravity-driven runoff,
rain interception, wicking, absorbed-water transport, wet constitutive changes or empirical
garment performance.

## Finite shared vapor reservoir

Version 5 replaces prescribed outside pressure with a finite, well-mixed, fixed-temperature vapor
inventory. Every retained textile patch exchanges water with this same owner. Evaporation raises its
pressure, condensation consumes its inventory, and patches can transfer water through the shared
vapor without duplicating stock. The model requires an independently sourced constant vapor
capacitance `C`, with `mass = C * pressure`; it does not infer enclosure volume, an ideal-gas law,
gas heat capacity or moisture capacity from a material name.

Set water `schema` to `ftx-textile-surface-water/5`, retain independently qualified `supply` and
`condensation`, omit `outside_vapor_pressure_pa`, and add this nested object. These numbers are a
synthetic software example, not a qualified atmosphere or fabric experiment:

```json
"vapor_reservoir": {
  "schema": "ftx-textile-vapor-reservoir/1",
  "model": "isothermal_constant_vapor_capacitance/1",
  "vapor_capacitance_kg_pa": 0.000001,
  "initial_vapor_mass_kg": 0.001,
  "temperature_c": 20.0,
  "pressure_domain_pa": [0.0, 10000.0],
  "max_iterations": 96,
  "mass_tolerance_kg": 0.000000000001,
  "source": {
    "reference": "test:synthetic-finite-vapor",
    "accessed_on": "2026-11-01",
    "note": "Illustrative constant storage law; no empirical qualification"
  },
  "evidence": "estimate",
  "allow_estimates": true,
  "method": "Explicit finite mass and source-qualified constant vapor capacitance",
  "qualification": "Synthetic well-mixed isothermal inventory, declared pressure domain and the existing constant-latent plus cp_liquid effective vapor enthalpy convention"
}
```

Every entry in `condensation.vapor_temperature_c` must equal the reservoir temperature. The initial
pressure `initial_vapor_mass_kg / vapor_capacitance_kg_pa` must lie in the declared closed pressure
domain. Supply remains explicit even when all rates are zero; drainage remains independently
qualified and optional. Versions 1–4 retain their prescribed-pressure semantics and reject a reservoir.

At each thermal substep, every pressure trial starts from the same accepted liquid inventory and
textile temperatures. Without ambient exchange, the solver balances
`m_v1 - m_v0 = evaporated - condensed` using actual patch transfers at the trial pressure.
All patches share the earliest liquid-depletion time for that trial.
Because dryout time itself changes with pressure, an ordered search must find the earliest admissible
event; ordinary bisection over the entire pressure range could skip it. The accepted plan then enters
the existing implicit thermal solver once. The bounded solve refuses unresolved events, exhausted
iterations, unrepresentable transfers and pressure/loading-domain departures. Every pressure probe
counts against the existing whole-history cell-step allowance, including discarded or failed probes.
Thermal or mechanical failure rolls back the complete affected physical interval.

The finite solve adapts accepted-state pressure trials and compensated signed inventory sums from
[FrankenSim's finite moisture atmosphere](https://github.com/Dicklesworthstone/frankensim/blob/d1aea97c310fa4b6767e975af8c126f450e9f71f/crates/fs-couple/src/moisture/atmosphere.rs)
and [reservoir adapter](https://github.com/Dicklesworthstone/frankensim/blob/d1aea97c310fa4b6767e975af8c126f450e9f71f/crates/fs-couple/src/moisture/reservoir.rs),
pinned at `d1aea97c310fa4b6767e975af8c126f450e9f71f`. It retains this project's free-film and thermal
models; it does not import a second diffusion or thermal engine.

Result `ftx-textile-surface-water-result/5` retains the complete supplied/condensed/evaporated liquid
ledger and any explicit drainage. Each trace sample and the final receipt add `vapor_reservoir`
with schema `ftx-textile-vapor-reservoir-result/1`: initial/remaining vapor mass and pressure, signed
`net_vapor_received_kg`, `mass_balance_error_kg`, `elapsed_seconds`, `pressure_trials`, and
`maximum_step_mass_residual_kg`. A caller's loose mass tolerance cannot authorize nonexistent vapor;
inventory-scaled roundoff and actual available stock must also pass.
Accepted vapor mass comes from the actual phase transfers, so pressure-iteration error cannot
accumulate as artificial water loss. The maximum step residual reports that separate pressure
closure defect; `mass_balance_error_kg` reports the physical inventory balance.

The existing effective vapor enthalpy is `h_v = L + cp_liquid * (T_reservoir - T_reference)`.
The reservoir records `vapor_enthalpy_change_j = h_v * (m_v1 - m_v0)` and the signed net enthalpy
received from textile evaporation minus condensation. Their difference is
`isothermal_heat_removed_j`: positive heat leaves the reservoir to hold its declared temperature,
while a negative value supplies heat. `enthalpy_balance_error_j` checks storage plus that heat exchange
against net received enthalpy. This explicit thermostat term keeps the combined textile/reservoir
energy account closed; it is separate from textile boundary heat and bulk mechanical transfer.
The browser displays both reservoir ledgers. Comparison admission checks the source, inventory,
pressure, enthalpy, elapsed time and work receipts before admitting any dependent objective.

### Source-qualified ambient vapor exchange

The optional `vapor_reservoir.ambient_exchange` supplies a constant outside vapor boundary. This
lets a finite textile microclimate exchange moisture with its surroundings while keeping its own
humidity feedback and inventory. It requires an independent source for the conductance, ambient
pressure and temperature; neither textile Ret nor a wind speed supplies that qualification.
Omitting the object preserves the sealed reservoir. A declared zero conductance keeps the same
physical solution and reports an explicitly closed boundary.

Add this object inside `vapor_reservoir`. Its values are synthetic software examples:

```json
"ambient_exchange": {
  "schema": "ftx-textile-vapor-exchange/1",
  "model": "linear_pressure_vapor_exchange/1",
  "conductance_kg_pa_s": 0.000000001,
  "ambient_vapor_pressure_pa": 1200.0,
  "ambient_temperature_c": 25.0,
  "reservoir_pressure_domain_pa": [0.0, 10000.0],
  "source": {
    "reference": "test:synthetic-ambient-vapor-exchange",
    "accessed_on": "2026-11-16",
    "note": "Illustrative independent boundary; no empirical qualification"
  },
  "evidence": "estimate",
  "allow_estimates": true,
  "method": "Explicit constant ambient conditions and linear vapor mass conductance",
  "qualification": "Synthetic exchange over the full reservoir pressure domain, using the existing effective vapor enthalpy convention"
}
```

Conductance `k` has units kg/(Pa·s) and must be nonnegative. Ambient pressure is nonnegative,
ambient temperature is above absolute zero, and the qualified reservoir-pressure interval must
cover the complete reservoir domain. Estimated exchange needs its own `allow_estimates` consent.
These conditions remain constant across the history in reservoir version 1. Version 2 below
selects a separately qualified boundary per motion interval. Neither version infers an airflow model.

At each trial pressure `p`, the ambient transfer is `k * (p_ambient - p) * accepted_seconds`.
It enters the same implicit pressure and earliest-dryout solve as textile evaporation and
condensation. Every owner uses the actual accepted duration, including a shortened dryout step;
discarded probes cannot deliver moisture. The conserved mass equation becomes
`m_v1 - m_v0 = evaporated - condensed + ambient_incoming - ambient_outgoing`.
An exhausted solve, unavailable inventory, unsupported domain or later thermal failure rolls back
the whole affected interval.

Incoming vapor carries `L + cp_liquid * (T_ambient - T_reference)` per kilogram. Outgoing vapor
carries the reservoir-temperature value. These signed enthalpies enter the same fixed-temperature
heat balance: `isothermal_heat_removed_j = textile_net_enthalpy + ambient_net_enthalpy - storage_change`.
Changing the enthalpy reference changes the separate storage/transfer terms without changing the
physical pressure or thermostat heat.

Each reservoir trace sample and final receipt then contains
`ambient_exchange` with schema `ftx-textile-vapor-exchange-result/1`:

| Fields | Meaning |
|---|---|
| `incoming_vapor_mass_kg`, `outgoing_vapor_mass_kg`, `net_vapor_received_kg` | Cumulative accepted ambient inflow, reservoir outflow and their signed difference |
| `incoming_vapor_enthalpy_j`, `outgoing_vapor_enthalpy_j`, `net_vapor_enthalpy_received_j` | Corresponding signed effective enthalpies at their separately declared temperatures |
| `reservoir_pressure_time_pa_s` | Sum of accepted endpoint pressure times accepted duration |
| `inward_pressure_time_pa_s`, `outward_pressure_time_pa_s` | Accepted positive and negative ambient pressure differences integrated over their actual durations |

The enclosing reservoir's existing `net_vapor_received_kg` and
`net_vapor_enthalpy_received_j` continue to mean **textile** exchange. Its mass and energy residuals
include both owners. Comparison admission independently checks the source, conductance-times-pressure
integrals, every retained interval's pressure-domain bounds, both phase enthalpies and the complete
conservation balances. Balanced but unsourced extra water is refused. The workbench displays textile
and ambient exchange separately and retains the original source policy and complete replay report.

### Changing ambient conditions during motion

Use `vapor_reservoir.schema: "ftx-textile-vapor-reservoir/2"` and replace its
`ambient_exchange` field with `ambient_exchange_by_interval`. The latter is an ordered array of
complete `ftx-textile-vapor-exchange/1` records, each with the fields and independent evidence shown
above. Its length must equal the number of mechanical keyframes. Entry zero applies from time zero
to the first keyframe; each following entry applies from the preceding keyframe to its own endpoint.
There is no interpolation, implicit repeat, missing-interval default or separate ambient clock.
The enclosing `surface_water` schema remains version 5.

For example, three intervals may declare a warm humid boundary, a cooler dry boundary, then a
closed boundary. Supply each interval's actual qualified pressure, temperature and conductance;
the last interval explicitly uses zero conductance. All three records still need their own valid
source, pressure-domain qualification and estimate consent. Version 2 requires the array and
forbids the constant `ambient_exchange` field. Version 1 does not accept a schedule. Null, empty,
short, extra or mixed schedules refuse before advancing any physical state.

The reservoir's temperature, capacitance, pressure domain and accumulated inventory remain those
of the single original storage owner. Only the outside boundary changes. Every pressure trial
uses the enclosing motion interval's boundary and the same accepted dryout duration as the textile.
Cloth heat, retained liquid and vapor are carried across interval boundaries; changing the ambient
conditions does not restart the garment or replenish the reservoir. Failed probes and failed heat
steps commit no boundary transfer. Existing whole-motion rollback also restores the scheduled ledgers.

Each reservoir trace sample and final receipt uses `ftx-textile-vapor-reservoir-result/2`. Its
`ambient_exchange` object uses `ftx-textile-vapor-exchange-result/2`, retaining the nine aggregate
fields above and adding `intervals`. Every interval entry has the version-1 exchange receipt fields,
a zero-based `interval` index and `elapsed_seconds` for its accepted physical duration. Future
intervals are retained with zero duration and zero transfers. Completed intervals retain their own
totals while later boundaries act on the same reservoir.

Incoming enthalpy is computed separately for each interval before summation:

`sum_i incoming_mass_i * (L + cp_liquid * (ambient_temperature_i - reference_temperature))`.

Using the last temperature to value all prior inflow would change the energy already delivered.
Outgoing vapor always carries the fixed reservoir temperature's effective enthalpy. Signed inflow,
outflow and thermostat heat remain separate from the textile's latent and sensible heat ledgers.

Material/design comparison admission checks each original boundary, reconstructs each elapsed
interval from the motion timeline, verifies its conductance against accepted pressure integrals,
and reconciles every aggregate with the interval receipts before using the reservoir outcomes.
Changing the boundary schedule changes the comparison protocol. Independently qualified material
alternatives may retain different evidence for the same operating conditions, but cannot change
those conditions while claiming they are the same case. Native and portable scenario requests
share this path; the workbench displays interval conditions and transfer receipts alongside totals.

This is a piecewise-constant, source-qualified boundary extension of the existing isothermal
inventory model. It does not infer ventilation, sorption, varying gas heat capacity or an ambient
weather history from a garment, and numerical conservation does not establish measured textile
behavior or physical garment fit.

### Finite-reservoir comparison metrics

The same admitted finite inventory supports nominal material/design objectives and inclusive
constraints for final vapor pressure (`textile_water_final_vapor_pressure_pa`), remaining vapor mass
(`textile_water_remaining_vapor_mass_kg`) and signed thermostat energy
(`textile_water_isothermal_heat_removed_j`). The pressure metrics
`textile_water_min_sample_vapor_pressure_pa` and `textile_water_max_sample_vapor_pressure_pa`
include the initial pressure and every retained mechanical endpoint. Their extrema are collected
during the existing complete-history admission pass and shared by all criteria; no transport solve
or repeated history scan is added. They are sampled extrema, not thermal-substep or continuous-time
bounds. All five require version 5; an older prescribed atmosphere cannot supply a missing finite
inventory or an artificial zero. Source-reported uncertainty bounds remain unavailable.

When water version 5 also enables a separately qualified constant or interval-scheduled ambient
boundary (`ambient_exchange` or `ambient_exchange_by_interval`), cumulative inflow
(`textile_water_ambient_vapor_inflow_mass_kg`) and outflow
(`textile_water_ambient_vapor_outflow_mass_kg`) are available as separate nonnegative kilogram
objectives and inclusive constraints. Closed finite reservoirs and prescribed infinite atmospheres
leave both unavailable without inventing zeros.

When liquid supply version 2 (`ftx-textile-liquid-supply/2`) enables a shared finite donor, final
remaining donor inventory (`textile_water_remaining_supply_mass_kg`, distinct from liquid retained
on the textile) is available for all admitted donor receipts, and complete authored delivery demand
(`textile_water_requested_supply_mass_kg`) and post-exhaustion shortfall
(`textile_water_unmet_supply_mass_kg`) are available whenever the admitted donor receipts carry the
verified demand ledger. Comparison admission independently integrates reference-area schedules and
checks every retained trace and final donor receipt, including tiny post-exhaustion shortfalls and
balanced forged totals, while preserving replay of older donor receipts without inventing
unavailable demand readings. Unlimited supply (`supply/1`) and version 1 water leave all three donor
metrics unavailable.

No absorbed moisture, sorption, in-plane wicking, droplet/fog phase, changing wet material law,
body-to-textile water delivery, thermoregulation or empirical garment qualification is inferred.

## Reports and scope

The available transient heat result retains the full policy at `request.surface_water` and a
`surface_water` receipt containing:

- `initial_liquid_kg`, `remaining_liquid_kg`, `evaporated_liquid_kg` and `mass_balance_error_kg`;
- `latent_energy_j`, `exported_vapor_sensible_energy_j` and `liquid_stored_change_j`;
- `dryout_events` and the combined `balance_error_j`;
- `unit_pressure_networks`, the canonical source-qualified material networks used for transport;
- `patches`, including source triangle/instance identities and explicit zero entries for dry triangles.

Version 2 uses result schema `ftx-textile-surface-water-result/2` and additionally retains
`supplied_liquid_kg` and `supplied_liquid_sensible_energy_j` in every sample, the final receipt and
each final patch row. Its mass residual is `remaining + evaporated - initial - supplied`; its energy
balance includes the supplied sensible term described above. Version 1 retains its original schema
and fields and cannot silently enable a feed.

Each retained thermal sample includes cumulative water and energy quantities. The existing top-level
`stored_change_j` remains **dry textile sensible storage**. With surface water enabled, top-level
`balance_error_j` includes liquid storage, vapor and drainage sensible export and latent energy as shown above.
Temperatures and boundary fluxes are actual results of that coupled equation. Nominal transient-surface
comparisons admit matching source-qualified histories after canonical material/Ret replay, retained
patch/reference ownership, cumulative mass/latent/enthalpy consistency and the full source/boundary
balance. Sampled temperature and boundary metrics plus textile evaporated/remaining mass and latent
energy are available; supplied-mass admission requires matching version 2/3/4/5 receipts and independent
schedule reconstruction. These comparisons do not propagate water or thermal bounds.

The separate `vapor_coverage_history.wet_film` belongs to a prescribed **body** reservoir. Its latent
energy is never deducted from this textile film. A request that enables both specifies two separate
water owners; this feature does not transfer water between them or assert that their experiments
are physically compatible. There is no inferred water delivery, absorption/sorption, in-plane transport,
wet-dependent material law, unqualified mechanical mass change, thermoregulation or comfort/fit claim.

Analytic tests check sampled-temperature sensible export, reference invariance, rate feedback,
time refinement, exact dryout, dry remainders, incoming sensible heat, supply-limited evaporation,
rewetting, condensation onto dry textile, latent warming, subsequent re-evaporation,
reference/current area separation and transactional overflow/source/domain refusals.
Moving sewn-garment tests exercise thermal cooling, reference-area delivery, Maxwell heat, frozen replay and
independent mechanical results. The portable scenario-study regression uses the same actual runtime
and verifies source/missing-data refusals and manufacturing independence. All these inputs are
explicitly synthetic numerical tests, not measured fabric/fluid qualification.
