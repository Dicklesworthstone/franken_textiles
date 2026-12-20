# Material-driven dry thermal transients

`ftx-materials thermal-transient STACK.json` advances a dry multilayer thermal model using the same
source-complete, hash-locked selections as material binding, mechanical drape and purchasing. Changing
a layer's resistance changes heat transfer; changing its areal mass or specific heat changes sensible
heat storage. No fiber or brand name chooses hidden coefficients.

```sh
cargo run -p ftx-cli --bin ftx-materials -- thermal-transient \
  tests/fixtures/materials/synthetic-thermal.json > thermal-history.json
```

The fixture is entirely synthetic. It is a numerical example, not measured insulation or a human
comfort assessment. Its `ftx-thermal-transient/1` JSON is the full input example: ordered `layers` from
inside to outside, one explicit `interface_resistance_m2_k_w` per layer interface, `cells_per_layer`,
area, inner/outer temperatures, separate film resistances, uniform initial temperature, time step,
step count and trace interval. An empty interface array is correct for a one-layer stack. Zero means
declared perfect thermal contact, not an estimated air gap. Zero film resistance prescribes a surface
temperature; it does not supply a wind model.

## Heat a two-layer sample in the browser

1. Open [Steady heat flow](../web/materials.html?blank=1#steadySource). Choose
   **NIST example · Aralite and Nomex III-Defender**, allow the published property
   fits and click **Fill example conditions**. Calculate steady heat flow.
2. In the result choose **Use this stack for a heating or cooling history**.
   This keeps the exact layers, source locks, contact and boundary conditions.
   Supply a uniform starting temperature of **23 °C**. The two materials share
   a 20–70 °C range. Steady face temperatures are separate from the starting state.
3. Enter **4** cells per layer, **0.5** seconds per step, **20** steps and record
   every **5** steps. Select **Check sensitivity to time step and cell size** and
   run the history. Move the slider to a retained time and select a bar or enter
   its cell number. The plot shows change since the start on a fixed scale.
   Cells run from inside to outside. Equal bar widths represent cell order only.

The [example input](../tests/fixtures/materials/nist-7282-transient.json) uses
1 m², 35 °C inside, 20 °C outside, two 0.1 m² K/W films and a 0.005 m² K/W
contact. These are illustrative conditions. With the [NIST property fits](nist-thermal-materials.md)
the predicted steady power is 47.909 W. After ten seconds the calculations give
the following changes in stored energy and temperatures.

| Calculation | Stored energy change | Largest temperature difference from the original run |
|---|---:|---|
| Original | 587.107 J | — |
| Half the time step | 588.918 J | +0.03401 °C at 2.5 s in cell 1 |
| Three times as many cells per layer | 594.346 J | +0.03318 °C at 5 s in cell 1 |

Each extra run changes one setting while preserving the duration and retained times.
Splitting each cell into three places the middle child at the original centre.
The table shows the signed difference (refined minus original) with the largest
absolute value across matching centres and times. These checks measure numerical
sensitivity. They cannot establish physical accuracy or predict comfort.
If a refinement exceeds a solver limit, the original run remains available.
Download each successful report and its frozen replay separately.

## Compare two layer orders over time

1. Run the example above or open a dry multilayer report and run it.
   Choose **Keep as heating and cooling reference**.
2. Select **Run the kept history in reverse layer order** and run the history.
   The innermost material becomes the outermost. Each scalar contact stays
   between its original pair. Check that those values still apply to the
   facing surfaces. All boundary and time settings stay fixed.
3. Read the energy totals and move **Compare at retained time** to see the two
   boundary powers and the energy stored since the start. Positive power points
   outwards. Check sensor positions before using the reversed stack for a
   comparison with measurements.

To edit the stack or compare steady heat flow separately, choose **Keep as heat
flow reference** on the steady run, then **Edit a copy under reference
conditions** and **Reverse layers with the same contacts**. Recalculate steady
heat flow. The steady and heating references are independent.

| Inside → outside | Steady power | Energy entering from inside over 10 s | Energy leaving to outside over 10 s | Stored energy change |
|---|---:|---:|---:|---:|
| Aralite → Nomex III-Defender | 47.909 W | 844.61 J | 257.50 J | +587.11 J |
| Nomex III-Defender → Aralite | 47.903 W | 1006.10 J | 216.54 J | +789.56 J |

The model predicts **202.46 J more stored energy** in the reversed stack,
despite nearly equal steady powers. Changes use unrounded values. Starting both
runs at 50 °C instead gives −3671.09 J and −3486.00 J respectively. Both stacks
lose energy. The property fits are group estimates. These examples establish
neither the behaviour of a particular specimen nor a garment comfort rating.

Only fixed-film runs with matching area, reservoirs, films, initial temperature,
time settings, retained times and cells per layer can be compared. Cell indices
can refer to different depths across stacks. The comparison therefore reports
whole-stack quantities. Save `thermal-history-changes.csv` alongside
`thermal-history-reference-replay.json` and `thermal-history-replay.json`.
Changes are current minus reference. The CSV leaves readings at time zero blank
because the initial sample contains temperatures only.

To return later, open either frozen replay or a dry `thermal-history-report.json`
from the workbench or CLI. **Run dry heating / cooling history** recalculates
from the embedded replay, including its source locks and estimate policy, and
ignores the saved result values. Keep the first run again before opening the
second. The reference lasts until replaced, forgotten or the page closes.

## Compare a sensor with a cell centre

Before running the history, open **Plan an independent temperature, power or heat flux check**.
Leave **Cell centre temperature** selected. Use the
[independent reading procedure](steady-conduction.md#compare-independent-readings)
with absolute error and reading half-width in °C. Match the sensor position to a cell
centre in the original stack. Cell numbers start at 1 and continue across layers from
inside to outside. Record sensor location, timing reference and the repeat order.
Keep the same order for each step so the raw paired series remain available.

For a practice check on the two-layer example, choose cell **8**, steps **5 10 20**,
three repeats and a **0.5 °C** error limit. These steps correspond to 2.5, 5 and 10 s.
Save `thermal-history-prediction.json`. To reopen it, select file mode, leave the
new-plan checkbox off, load the prediction and run the history again. Enter three
readings per step, using `?` for missing repeats. Leave practice readings undeclared.
Download `thermal-history-comparison.json` before changing the calculation.

For a series of readings, expand **Use a spreadsheet** and download
`thermal-history-readings.csv`. Follow the [spreadsheet procedure](steady-conduction.md#load-a-spreadsheet-of-readings).
The table lists each planned cell, step, elapsed time in seconds and repeat number.
Enter temperatures in °C in the last column only. Keep missing readings as `?` and
retain rows even for unrecorded steps. The workbench checks the time and repeat order
against the original prediction. It does not interpolate or shift measurements to a
nearby time. A reading at an unavailable step cannot make that comparison pass.

Select **Check sensitivity to time step and cell size** when running or reopening
the prediction to see the change at the planned sensor for each retained time.
The comparison file includes these changes under `numerical_sensitivity`. Each
`sensor_delta_c` entry uses the original step number and gives the refined value
minus the original in °C. A missing pair stays null. A refused refinement keeps its
reason. Neither changes the reading intervals, error limits or comparison counts.

The comparison uses the original time step and cell grid. The final step is always
retained. An unrecorded step, a time beyond the run or a missing cell stays unavailable.
The workbench never substitutes a nearby temperature or a refined solution. Check
numerical sensitivity separately before interpreting differences with measurements.

## Compare a power meter with one face

Select **Inside power** or **Outside power** in the same plan. Use the meter's
signed watts over the modeled area at the end of each chosen step. Positive inside
power enters the stack. Positive outside power leaves it. Record the meter's
orientation and timing in the method. The power worksheet accepts only
end-of-step watts. For meters that report W/m², use the heat flux check below.

For example, at step 5 (2.5 s) the [two-layer example](../tests/fixtures/materials/nist-7282-transient.json)
predicts 91.431 W entering and 26.597 W leaving over 1 m². The stack is still
warming. Choose the face that the meter covers and keep these example values
for practice only. Time zero has no power reading.

Set the error limit and any reading half-width in watts. Save a separate prediction
for each face before taking readings. Changing the selection clears both limits and
the current check. The power worksheet keeps `face,area_m2,step,time_s,repeat,power_W`
in that order. Enter only the last column. The workbench rejects a different face
or area and leaves unrecorded steps unavailable. With sensitivity enabled, each
`power_delta_w` gives refined minus original power at the same face and elapsed time.

## Compare a heat flux meter in W/m²

Use **Boundary readings in the table** to switch between power, end-of-step flux
and mean flux without changing the calculation. Choose the corresponding face
and reading type in the independent check before collecting measurements.
Positive inside flux enters the stack. Positive outside flux leaves it.
Keep the same specimen, pressure, contact conditions and modeled area. A local
sensor on a nonuniform garment may see different conditions from a flat coupon.

The native and browser reports keep the following values in each retained
sample after time zero.

| Meter reading | Inside field | Outside field |
|---|---|---|
| End of step | `inside_flux_w_m2` | `outside_flux_w_m2` |
| Mean since the preceding retained sample | `inside_mean_flux_w_m2` | `outside_mean_flux_w_m2` |

The interval starts at `interval_start_seconds` and ends at `time_seconds`.
Each equal-duration backward Euler step contributes its signed flux, including
steps omitted from the trace. Selecting fewer steps for comparison leaves
these intervals unchanged. With a 0.5 s step and a recording every five steps,
step 19 of a 19-step run covers 7.5–9.5 s. Its mean includes four steps.

In the [two-layer example](../tests/fixtures/materials/nist-7282-transient.json)
the inside flux at 2.5 s is about 91.43 W/m². The mean over 0–2.5 s is about
96.69 W/m². Select the one your meter reports. Enter the error limit and
reading half-width in W/m². The worksheet retains `face,area_m2,step`, then
`time_s` for an endpoint or `start_s,end_s` for a mean, then `repeat,flux_W_m2`.
An unavailable interval has a `?` start. Keep that row in place.
With sensitivity enabled, `flux_delta_w_m2` compares the same face and time
or interval. This numerical check does not establish instrument accuracy.

## Browser and shared Rust API

The generated WebAssembly module exposes `thermal_transient(input_json)` with the same request
and complete report as the native command. `thermal_at(selection_json, temperature_c)` returns
the same `ftx-thermal-point/1` report as `ftx-materials thermal-at`, and accepts either a catalog ID
selection or a complete frozen selection. Both are local, synchronous calls with no file or network
access; callers can place repeated runs in a Web Worker.

The materials workbench provides these operations directly. Evaluate the current source selection
at an explicit temperature to inspect resistance, areal heat capacity and the admitted temperature
domain. Load a `ftx-thermal-transient/1` request for layered heating or cooling. The history view
shows signed incoming, outgoing and stored energy, the numerical balance error, steady targets and
the selected cell's sampled temperatures. Switch the table between boundary power, end flux and
mean flux. It displays at most 50 rows at once. Cell selection and paging retain access to the
full history. Original requests and complete engine reports remain downloadable, and changed source inputs
withdraw stale results.

```js
import init, { thermal_at, thermal_transient } from "./ftx_wasm.js";
await init();
const selection = {
  id: "nist/7282/cotton-duck-linear-cp",
  allow_estimates: true
};
const point = JSON.parse(thermal_at(JSON.stringify(selection), 50));
const history = JSON.parse(thermal_transient(JSON.stringify({
  schema: "ftx-thermal-transient/1",
  layers: [selection],
  interface_resistance_m2_k_w: [],
  cells_per_layer: 4,
  area_m2: 1,
  inside_c: 35,
  outside_c: 20,
  inside_resistance_m2_k_w: 0.1,
  outside_resistance_m2_k_w: 0.1,
  initial_temperature_c: 23,
  step_seconds: 0.5,
  steps: 20,
  record_every: 5
})));
const replay = JSON.parse(thermal_transient(history.replay_request_json));
```

This example's area, boundaries and schedule are illustrative. The historical Cotton Duck model
requires estimate consent and admits only the common 20–70 °C characterization interval. Its frozen
selection carries the source record and digest; changing an observation while keeping its digest
refuses. Missing heat capacity, disallowed estimates, source conflicts and extrapolation remain
errors in the browser. See [the NIST source qualifications](nist-thermal-materials.md).

Every successful transient report includes `replay_request_json`, generated by the shared Rust
authority with each layer replaced by its frozen selection. It preserves initial temperature,
independent evidence policies, layer order, contacts, films, exterior observations and the complete
integration/trace schedule. Supply that string directly to `thermal_transient`, or save it as the
next native command's input file. The same request replays against an empty Rust catalog. Expanded
frozen requests exceeding the existing 64 MiB input limit refuse before integration.

Use original frozen JSON text and the returned replay string unchanged. Parsing reports for display
is safe; rebuilding source-bearing requests with JavaScript `JSON.stringify` can change numerical
representations used by source identities. The workbench downloads the exact engine-generated
replay text and a source-locked point selection without reconstructing those records in JavaScript.

Rust callers use `ftx_drape::thermal::request::point` and `Request::evaluate` with an explicit
catalog; complete frozen selections replay with an empty catalog. The native and browser adapters
delegate to this one authority. Requests retain the existing limits: 64 MiB JSON at the adapters,
4096 cells, 100,000 steps, ten million cell steps and one million retained temperature values.
Invalid stack dimensions refuse before material snapshots are expanded. A failed step returns
no partial history. Optional source-qualified `exterior_exchange` supports the same convection
and radiation behavior in both adapters; see [exterior exchange](exterior-thermal-exchange.md).

## What is solved

Each layer supplies effective resistance R (m² K/W), areal mass (kg/m²) and specific heat (J/(kg K)).
It is subdivided into equal finite volumes: each cell has R/n and areal heat capacity mass*cp/n.
Adjacent cell centres connect through the sum of their half-cell resistances, plus the declared
interface resistance at a layer boundary. The boundary reservoirs connect through a half-cell and
its corresponding film resistance. Backward Euler solves the tridiagonal conservation equations in
linear time and bounded memory. The implementation solves temperature increments, checks positive
pivots, checks the maximum principle, and reports the residual of stored heat minus net boundary heat.
A failed step never mutates the caller's previous state.

The report contains the full frozen material snapshots, per-cell capacities/resistances, sampled
cell temperatures, boundary heat in watts, integrated incoming/outgoing energy and stored-energy
change in joules, numerical energy-balance error and the exact steady solution of the same network.
Area scales heat and storage, not temperature. Trace and integration budgets are bounded. Independently
reduce `step_seconds` and increase `cells_per_layer` until the quantities of interest converge;
unconditional stability is not accuracy.

All layer evidence policies are checked individually. One layer permitting estimates does not
relax another layer's policy. Missing heat capacity is an error, never a polymer-average default.
For resistance-only supplier data use the existing `ftx-materials thermal STACK.json` static command;
it does not need specific heat. A thermal-ready record is not necessarily mechanically characterized.

For measured vapor resistance, [potential evaporative transfer](vapor-resistance.md) provides the
separate `thermal-vapor` consumer. It uses canonical Ret observations and explicit vapor pressures,
films and latent heat; it does not add evaporation to this dry transient model.

## Scope and next acceptance work

This is an effective **dry one-dimensional model** with constant or source-qualified
temperature-dependent properties, not a prediction of garment
comfort, safe outdoor temperature or survival time. It does not yet extract air gaps from the draped
mesh, change loft with pressure, model liquid/vapor transport or evaporation, infer wind-dependent
films, include seam thermal bridges in this transient, or simulate human thermoregulation. Effective
R and cp must be qualified for the specimen and relevant conditions; a small energy residual only
checks the numerical balance, not the empirical model. Geometry and material parameters are held
fixed throughout each run; time-varying boundaries are available through the Rust API.

Plan §25 / `ftx-tm5` remains open for those couplings and independent measured validation. The swatch
identification workflow in `material-calibration.md` similarly implements a measurement-to-solver
software path while `ftx-tm2` remains open for actual construction-specific empirical records.
