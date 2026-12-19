# Source-qualified steady textile conduction

`ftx-materials thermal-steady` connects the shared materials database to an integrated,
nonlinear layer-stack heat-flow solver. It needs sourced thermal resistance, or matched
thickness and conductivity. It does **not** require or invent areal mass or specific heat.
Those remain mandatory for transient heat storage. Mechanical readiness remains separate.

## Try it in the local Material Workbench

Open [Steady heat flow](../web/materials.html?blank=1#steadySource) in the served workbench.
Choose **FSRI cotton sheet · Dry · 220330 R1**, check **Allow estimated interpolation**
and click **Fill example conditions**. Click **Calculate steady heat flow** and follow
the results link. Positive power flows from the inside reservoir to the outside.
The tables show both material faces, any source bounds and the numerical residuals.
The two example runs use separate selections. Changing the run resets the interpolation choice.

For your own sample, select **Current material selection above**. The workbench uses
the selection editor’s exact record and estimate policy. Enter the area, both reservoir
temperatures and both film resistances. Download the report, input and frozen replay
before changing the selection or boundary conditions.

To assemble a sample without writing JSON, choose **Build a stack from inspected materials**.
Search the catalog for a fabric, select it and click **Inspect sources & capabilities**.
Click **Add inspected material as outermost layer**. Start with the innermost layer
and repeat for each successive layer. Each addition keeps the frozen selection
independent of subsequent catalog edits. Use **Remove outermost layer** to undo it.
Supply one contact resistance for each adjacent pair, including an explicit zero
for ideal contact. Changing the stack withdraws the previous result.

For an arithmetic check, add `demey/2025/cotton-jersey` and then
`demey/2025/linen65-cotton35-woven`. Use 0.01 m², 35 °C inside, 25 °C outside,
zero films and an illustrative 0.01 m² K/W contact. The predicted power is
`0.01 × (35 − 25) / (0.0368 + 0.01 + 0.0164)`, about 1.5823 W.
The [published resistances](measured-apparel-thermal.md) describe individual
hotplate samples. Neither the contact nor this assembled stack was measured.

Choose **Open a stack request, frozen replay or saved prediction** and load `thermal-steady-replay.json`
to repeat a calculation. This mode also accepts a complete multilayer request with
interfaces and its own boundary conditions. It ignores the selection editor.

Open **Layer 1 sources** in the result or kept reference to review the specimen,
conditioning and thermal observations. Layers run from inside to outside. For example,
keep the dry sample as a reference and open the corresponding layer on the wet run
to compare the instrument readings. Each panel stays with its own calculation.
To reuse a single layer, download its `thermal-steady-layer-1.json` or
`thermal-reference-layer-1.json` and open it under **Edit or import the source selection**.
The file preserves the material digest and estimate policy. Use the full replay
to retain the layer order, contacts and boundary conditions.

The steady result checks heat storage for each frozen layer under its own estimate policy.
If all layers qualify, choose **Use this stack for a heating or cooling history**. Enter
one starting temperature shared by every layer. The workbench shows the overlap of the
source intervals and refuses starts outside it. A constant model supplies no interval.
The solver still checks temperatures throughout the history.

The [two-layer NIST example](material-thermal.md#heat-a-two-layer-sample-in-the-browser)
allows starts from 20 to 70 °C. The conductivity-only FSRI samples lack the mass per
area and specific heat needed for storage. Missing evidence or disjoint intervals
disable the handoff. The steady report, comparison and replay remain available.

## Compare two samples under the same conditions

**Inspect sources & capabilities** shows the usable temperature range, specimen conditions
and the reported means and standard deviations for tabulated thermal data. A reported zero
can reflect rounding. An unreported deviation stays unknown. Fitted laws show their domain.
The catalog count covers scalar properties only.

After the dry cotton example, click **Keep as heat flow reference**. Choose
**FSRI cotton sheet · Wet (as received) · 220318 R1**, allow interpolation again and calculate.
For 0.01 m², reservoirs at 60 and 20 °C and films of 0.01 and 0.02 m² K/W, predicted
heat flux changes from 953.9194 to 888.8546 W/m². The change in power is about −0.651 W.
These are different specimens with different loaded thicknesses (0.30 and 0.43 mm).
This comparison cannot isolate the effect of moisture or establish comfort.

The table subtracts the reference from the current result for the whole stack, including its
contacts. Face temperatures refer to the innermost and outermost surfaces. Both runs must
use the same area, reservoir temperatures and fixed films. **Use reference area, temperatures
and films** restores those five fields in the form. File inputs keep their own conditions.

### Change one layer or contact

Keep a fixed-film result and choose **Edit a copy under reference conditions**.
The copy starts with every layer and contact in inside-to-outside order. The
reference supplies the area, temperatures and films. Your manual stack stays
separate. You can switch between the two using **Material or stack**.

1. Open the NIST example, fill its example conditions, allow the property fits,
   calculate and keep it. An unchanged copy reproduces the original replay.
2. Inspect a replacement, for example the dry FSRI selection downloaded from
   a previous run. Click **Replace layer 1 with inspected material**.
3. Enter a contact resistance for the new pair. An illustrative value of
   0.01 m² K/W lets you try the calculation. An interior replacement requires
   new values on both sides. A different source record with the same material
   ID also changes the pair. Unaffected contacts keep their values.
4. Calculate again. The comparison lists changed positions and contacts when
   layer counts match. The difference includes all changes. The dry cotton
   substitute still lacks heat storage, so this stack supports steady heat only.

Use **Reset to reference layers and contacts** to restore the copy.
Replacing or forgetting the reference ends the previous comparison. Save any
candidate replay you want to keep first. Exterior exchange and microclimate
requests retain their own boundary models and cannot serve as fixed-film references.
The reference stays in this tab until replaced, forgotten or reloaded. Save
`thermal-reference-replay.json`, `thermal-steady-replay.json` and `thermal-steady-changes.csv`
together. The CSV includes both request hashes and differences computed before display rounding.

## Compare independent readings

Before calculating, open **Plan an independent heat flux or power check** and enable the comparison.
Identify the specimen, lot, repeat order and test method. Record the conditioning, plate load,
contacts, direction and source of any uncertainty in the method field. Reserve the observations
independently of material selection and model tuning.

Choose **Heat flux (W/m²)** for readings per unit area or **Total power (W)** for a meter
that reports watts through the sample. For power, enter the actual metered area in the
steady calculation. Check it against the instrument setup. The footprint used to measure
mass can include material outside the metered area. The prediction stores the modeled
area and uses the solver's signed power directly. Positive values mean heat flows from
inside to outside for either quantity.

Choose the repeat count and maximum absolute error in the selected units. Leave the
reading uncertainty blank when it is unknown. Switching quantity clears both limits.

Calculate and save `thermal-steady-prediction.json` **before** looking at the readings.
This includes the plan, prediction and exact frozen solver input. To resume in another tab,
choose file mode and supply this original prediction with the new-plan checkbox off. Run again.
The workbench compares the replay and calculated targets with the saved values before opening
blank reading fields. Keep the original separately. Reproduction alone cannot authenticate a
file or establish when the plan was chosen.

For practice, use the dry FSRI example above with three repeats, an error limit of 2 and
a reading half-width of 0.5 W/m². Enter `954 950 ?` and leave the independent-readings
checkbox off. The first synthetic reading falls within the limit, the second falls outside
and the third is missing. Negative flux means heat flows from outside to inside.

Enter one value per planned repeat in the original order. Use `?` for each missing reading.
**Compare readings** reports prediction minus reading. A repeat meets the limit when the
absolute difference is at most the declared limit. The separate interval count checks whether
the prediction falls within the reading plus or minus its stated half-width. Missing or
unavailable pairs cannot satisfy the full plan. No mean uncertainty or confidence level is
inferred from repeats. Numerical residuals and property bounds remain separate.

Save `thermal-steady-comparison.json` for unrounded results. Changing readings withdraws
that download. Changing the plan or stack clears the reading fields. Use the separate
`thermal-steady-replay.json` for native CLI replay. Keep private specimen records local.

### Load a spreadsheet of readings

After saving the prediction, expand **Use a spreadsheet** and download
`thermal-steady-readings.csv`. The worksheet has one row per planned repeat. Fill only the
last column with signed values in the selected units. For the flux example above, use

```csv
repeat,flux_W_m2
1,954
2,950
3,?
```

For a power check on the same 0.01 m² example the prediction is about 9.53919 W.
Try a 0.2 W error limit, a 0.1 W reading half-width and these synthetic readings.
Keep the independent-readings checkbox off.

```csv
repeat,power_W
1,9.54
2,9.1
3,?
```

The first reading meets the limit, the second misses it and the last is missing.
A worksheet with a flux header cannot supply power readings, or vice versa.

Open the filled UTF-8 CSV or TSV file (up to 512 KiB), or paste the table including its
header. Use plain decimal numbers with a decimal point and no grouping marks, quotes or
formulas. Enter `?` for a missing reading. Keep all rows in order. Verify the specimen,
conditions and repeat order against the saved prediction. The worksheet does not identify
the physical sample.

Choose **Replace readings from table**. A rejected table leaves the earlier entries intact.
Correct it or clear the table before comparing. Review the loaded values and declare
independence only for actual held-out readings. **Compare readings** uses the same error
limits and uncertainty intervals as manual entry.

Use **Show only missing or unavailable readings and comparisons outside the limit or
reading interval** to review exceptions. If a plan has more than 100 readings and a mix
of results, this filter starts enabled. Clear it to see every row. Totals and downloads
always include all planned repeats.

## Run a sourced example

```sh
cargo run --locked -p ftx-cli --bin ftx-materials -- \
  show fsri/hfm/cotton-sheet/dry/220330-r1 --allow-estimates

cargo run --locked -p ftx-cli --bin ftx-materials -- \
  thermal-steady tests/fixtures/materials/fsri-steady-conduction.json > steady-result.json
```

The fixture selects a real, individually matched FSRI instrument run. Its **area, reservoir
and film inputs are an illustrative scenario, not a reproduced measurement or garment**.
The bundled thickness and conductivity readings retain the original run identity and
conditioning limitations. See [the HFM acquisition notes](hfm-textile-acquisition.md) and
[the source-bearing catalog](../crates/ftx-pattern/src/material_catalog/hfm-runs.json).

In this scenario the dry-labelled run yields approximately 953.9194 W/m², 9.53919 W over
0.01 m², and material faces at 50.46081 °C and 39.07839 °C. Changing only the selected ID to
`fsri/hfm/cotton-sheet/wet/220318-r1` yields approximately 888.8546 W/m² and 8.88855 W.
These are **calculated scenario results**, not measured performance. The records are
separate instrument runs, with different reported thicknesses; this is not a controlled
wet/dry comparison and does not establish how wetting a garment changes its insulation.
No moisture content, pressure, ply count, mass or heat capacity is inferred from either label.

Both records have a 15–65 °C conductivity interval. Every material face must stay inside
its own interval. Reservoir temperatures behind a declared film need not be material
measurements, but a film never authorizes extrapolation of the material law. Linear
interpolation between reported means is an estimate: each relevant selection must opt in.
The three NIST records whose conflicting mass or specific-heat observations remain withheld
can likewise use their qualified conductivity without being marked transient-ready.

## Input and replay

The complete `ftx-thermal-steady/1` request is demonstrated by the fixture. Layers are ordered
inside-to-outside. Supply exactly one nonnegative `interface_resistance_m2_k_w` per adjacent
pair, a common positive `area_m2`, two reservoir temperatures, and both nonnegative film
resistances. Zero film means a prescribed material-face temperature; it is not a guessed
convective coefficient. Fiber and yarn observations do not become characterized sheets.
There are no default cells, time steps, latent heats or heat capacities. Unknown fields refuse.

The result includes signed through-flux, power, both faces of every layer, numerical residuals,
validity intervals and a complete, digest-locked `request` that is directly runnable again:

```sh
jq '.request' steady-result.json > steady-replay.json
cargo run --locked -p ftx-cli --bin ftx-materials -- \
  thermal-steady steady-replay.json > steady-replayed-result.json
cmp steady-result.json steady-replayed-result.json
```

Frozen records replay without a live catalog. Changing a locked source/property without
updating its material identity refuses. `request_sha256` identifies the complete frozen
scenario; it is not an authenticity signature, physical certification or machine permission.
A deliberate new scenario may change boundary inputs or unlock/reselect a different record.

`show ID [--allow-estimates]` now reports `steady_conduction` and `transient_thermal`
readiness, domains and explicit refusals alongside the existing mechanical readiness.
A successful steady solve does not remove a missing-property refusal from another consumer.

The shared Rust API is `ftx_drape::thermal::steady::SteadyConductionModel`, with
`request::Request` as the portable boundary. The file-free `ftx_wasm::thermal::steady`
entry point and wasm-bindgen export `thermal_steady` use the same request and evaluator.
The compiled-Wasm workbench regression in `tools/check_materials_frontend.cjs` covers
both FSRI examples, reverse flow in a synthetic stack, refused inputs and the digest
of the downloaded frozen request.

## Equations, acceptance and limits

For each conductivity-based layer, with inside and outside material-face temperatures
`Ta` and `Tb`, the solver enforces `q = integral(k(T), Tb..Ta) / thickness`. Direct resistance
records instead use `q = (Ta-Tb)/R`. Tabulated segments and bounded cubic fits use their
exact antiderivatives, not conductivity sampled at a mean temperature. Contacts and films
satisfy their separately declared `temperature drop = q*R` equations.

A cold-to-hot monotone flux search handles nonlinear layers, reversed flow and separated
local domains connected by explicit contact drops. It never clamps or extrapolates a
material evaluation. At most 256 layers and 128 iterations per bracket/search/inversion
are admitted. A result must satisfy the maximum principle, layer-flux residuals within
`1e-9*abs(q)`, and film/contact temperature residuals within
`256*EPSILON*(1+max(abs(Tinside),abs(Toutside))) + 1e-11*abs(Tinside-Toutside)`.
These are numerical tolerances, not material uncertainty intervals. Unrepresentable power,
overflow, invalid inputs, incompatible domains or nonconvergence return no partial result.

## Conditional source-reported ranges

Constant-property solves now propagate complete, positive `bounds` from the **same selected
transport observations** used by the nominal solver. A selected scalar `thermal_resistance`
uses its reported endpoints in `m2*K/W`. A selected thickness/conductivity pair requires endpoints
for both quantities in `m` and `W/(m*K)`, and uses `[thickness_low/conductivity_high,
thickness_high/conductivity_low]`. A missing endpoint is never replaced by its nominal value,
another property, a sample standard deviation or a catalog-wide default. Existing source,
unit, specimen, conditioning and estimate-consent checks still apply.

`state.reported_bounds` contains `layer_resistance_m2_k_w`, `total_resistance_m2_k_w` and
`flux_w_m2`, each an increasing `[low, high]` pair. At the request-result level,
`reported_bounds.power_w` applies the exact authored area. Films and interfaces remain fixed
scenario inputs. For example, a synthetic resistance of `0.4` with endpoints `[0.3, 0.5]`,
total film resistance `0.3`, a 30 K reservoir difference and area `2 m²` gives power endpoints
`[75, 100] W`. Reversing the reservoirs gives `[-100, -75] W`. The bounds enclose the supplied
input combinations; they are not a probability distribution or a confidence interval.

Every selected layer must supply a supported range. Missing or nonpositive endpoints,
temperature-dependent conductivity (including a constant-valued table), coupled exterior
exchange, unrepresentable range arithmetic, or a source interval too narrow for the admitted
nominal solver precision produces `reported_bounds: null` and an explicit `bounds_unavailable`
reason. The nominal solve and its numerical residuals remain available. Source-locked replay
retains the original endpoints, and changing them without updating the material identity refuses.

Independent surface results expose the same power fields on `steady` and each patch, and retain
the full conduction endpoints on every column. Each current triangle area scales its own signed
flux range before the interval endpoints are summed. Mixed inward and outward fluxes therefore
retain their signs. An unbounded contributing patch makes the total range unavailable; a partial
subtotal is never presented as the whole surface range.

These are conditional material-source calculations on the admitted fixed geometry and boundaries.
They do not propagate drape, body, temperature, film, interface, numerical-solver or general
measurement uncertainty. The existing `uncertainty_propagated: false`, `comfort_claim: false`
and `empirical_validation_claim: false` flags retain that broader scope.

The model assumes equal conducting area, fixed geometry and fixed conditioning. It does not
simulate moisture redistribution, evaporation, compression-dependent loft, inferred draped
air gaps, radiative exchange, thermal bridges or human thermoregulation. Contact and film
resistances are scenario declarations, not measured automatically from the material label.
It provides no warmth, comfort, survival, fire-safety or manufacturing-qualification rating.

Regression coverage includes resistance sums, exact cubic primitives, homogeneous splitting,
multisegment tables, manufactured nonlinear stacks at validity endpoints, disjoint local
domains, reversal, scalar/table mixtures, real-source substitution, frozen replay and refusal
paths. This is numerical and integration validation; independent physical validation and
matched transient characterization remain separate open work.

## Steady fields on a retained drape

`SteadySurface` uses the actual solver triangle positions, owners and frozen material records
retained in `sim_report.json`. It does not require heat capacity or fabricate a transient state.
A characterized drape records `steady_thermal_surface.available` separately from the existing
storage-bearing `thermal_surface.available`. Incomplete conductivity/resistance still refuses.

### Reopen a drape in the Material Workbench

Under **Thermal exchange on a drape**, choose **Open a saved drape report** and select the
original `sim_report.json`. This works on a blank page. The saved pose and material records
remain independent of the current pattern, outfit and viewer. Changing the report clears all
three exchange results. Keep the report private because it can contain wearer geometry.

To try this locally, use the synthetic files in [tests/fixtures/materials](../tests/fixtures/materials).

1. Open `synthetic-steady-surface-report.json`. Choose `steady-surface-conditions.json` for
   sheet heat. The two half-square-metre pieces contribute 21.42857 W and 13.63636 W.
   Positive power flows outwards. Mean flux divides signed power by current cloth area.
   Overlapping sheets each count in full.
2. For body coverage, supply `steady-coverage-map.json` and `steady-coverage-conditions.json`.
   The reference body has 1 m² covered and 0 m² bare. Each body patch counts once. Any
   unassigned cloth is reported at reference size, separately from bare body area.
3. Save the result and its adjacent input downloads together. Heat retains the original
   drape and conditions, coverage also retains the map and optional bridges, and vapor
   includes a frozen replay request. Reformatting JSON can invalidate receipt hashes.

Open **Inspect** in a result to see the retained mesh from the front, back, side or top.
Select a visible triangle or type its zero-based index to read an obscured layer. The cloth
maps show signed heat flux or potential latent heat flux per current square metre. Each
map uses its own symmetric scale. Read the numbers when comparing different runs.
The body map colors each triangle by its covered fraction. Its power includes the bare
portion and excludes bridge corrections. A partly covered triangle has one average color
because the result does not locate the boundary within it. The map shows nominal values.
Consult the source bounds and the downloaded report for limitations and full precision.

Vapor requires its own retained surface with sourced evaporative resistance. This example
only carries conduction data and will refuse vapor. Review the original settling and gating
flags even when a calculation succeeds. These are prescribed conditions on one frame and
cannot establish fit, comfort or measured performance.

### Evaluate the same report from the command line

```bash
ftx-materials thermal-steady-surface sim_report.json conditions.json
ftx materials thermal-steady-surface sim_report.json conditions.json --json
```

Both commands call the same `SurfaceConditions::evaluate` method. The main `ftx` command wraps
its result in the standard `ftx-cli/1` envelope; the companion prints the result directly.
`ftx materials thermal-steady STACK.json --json` also exposes the equal-area stack command above.
All inputs are read-only, with a combined 64 MiB input limit. A global `--allow-estimates` switch
is not accepted here: each frozen material's original evidence consent remains authoritative.

Conditions use `ftx-steady-surface-conditions/1` and a `boundaries` array. Each boundary explicitly
specifies `inside_c`, `outside_c`, `inside_resistance_m2_k_w`, and
`outside_resistance_m2_k_w`. One boundary broadcasts uniformly. Multiple boundaries require one
per model column and its exact `model_sha256`; this prevents a material swap from silently
changing which conditions apply to which material. No wind coefficient or skin temperature is
inferred. Unknown fields (including transient settings), invalid films and out-of-domain material
face temperatures refuse rather than changing the calculation.

The `ftx-steady-surface-result/1` output includes current triangle areas, signed powers in W,
column fluxes in W/m², layer face temperatures in °C, numerical residuals, vertex positions,
triangle owners and a source-complete frozen `request`. To replay, save `request.report` and
`request.conditions` as the two command inputs. Frozen conditions bind the model hash even for a
uniform boundary. For a deliberate material comparison, reuse the original unbound uniform
conditions on each newly draped material; do not edit an old receipt or remove its material hashes.
Unrelated top-level report metadata is not copied to the replay request; geometry remains local
user data and should not be published without permission.

Runnable synthetic example (two declared triangles, **not** a simulated or measured garment):

```bash
cargo run --locked -p ftx-cli --bin ftx-materials -- thermal-steady-surface \
  tests/fixtures/materials/synthetic-steady-surface-report.json \
  tests/fixtures/materials/steady-surface-conditions.json
```

The declared two half-square-metre patches have resistances 0.4 and 0.8 m² K/W; with a 30 K
reservoir difference and films summing to 0.3 m² K/W, their independent total is
`0.5*30/0.7 + 0.5*30/1.1 = 35.064935064935064 W`. This is an analytic interface check, not
measured jacket heat loss. An additional actual synthetic sewn-drape test changes only transport,
verifies identical mechanical positions, changed heat flow and refusal of old bound conditions.

The browser export `thermal_steady_surface(report_json, conditions_json)` has the same data
contract and input budget; `ftx_wasm::thermal::steady_surface` is its native-testable entry point.
Native equality and wasm compilation are not browser-runtime parity. These remain independent
fixed-characterization sheet columns: adjacent triangles from different garments do not imply a
series layer stack or body coverage. The separate coverage/motion path is not silently upgraded
from storage-bearing materials to conduction-only records. No whole-wearer warmth, empirical
fit, uncertainty propagation or hardware authorization is claimed.
