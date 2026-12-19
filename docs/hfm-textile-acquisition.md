# Source-locked HFM textile acquisition

`import_hfm_textiles.py` imports **individual Wintherm conductivity runs** into the
existing `ftx-textile-catalog/1` schema. Each record carries instrument thickness and
`thermal_response.conductivity`. A matched geometry record can supply mass and
plate conditions independently. A matched capacity export adds the storage
observations needed for dry heating and cooling.
The importer leaves unreported properties absent.

```sh
python3 scripts/import_hfm_textiles.py \
  tests/fixtures/materials/hfm/synthetic-manifest.json --out /tmp/ftx-hfm-example
python3 -m unittest discover -s scripts -p 'test_import_hfm_textiles.py' -v
```

The `synthetic-manifest.json` example is entirely **synthetic**, including its instrument identity.
Use a new output directory: existing results are never replaced. A successful import
writes `catalog.json`, `acquisition.json` and byte-for-byte copies under
`evidence/<sha256>.tst`. It also writes one self-contained selection to
`selections/<source-sha256>.json` for each run. The CLI's JSON output lists each
material ID and its selection path; filenames use source hashes, not specimen IDs.
All input validation precedes directory creation; an I/O failure
may leave an incomplete directory without the final completion receipt. It is not a
successful import and must not be consumed as one.

After a successful import, choose one generated selection under **Or load a
source-bearing selection JSON** in the Material Workbench, then **Inspect sources & capabilities**. The
selection carries the complete imported record, its original source references,
conditioning and source-byte hash; it does not depend on a built-in catalog ID.
Inspect the same file natively, or bind it to a pattern:

```sh
ftx materials inspect OUT/selections/SOURCE-SHA256.json --json
ftx-materials inspect OUT/selections/SOURCE-SHA256.json
ftx-materials bind pattern.json OUT/selections/SOURCE-SHA256.json NEW-PATTERN.json
```

Both inspection commands share the browser's report and read estimate consent from the file.
They do not need a pattern or create output files. Use the actual selection path from the importer's
output and a new destination when binding a pattern. Rust
still validates and normalizes the record and produces its ordinary frozen digest.
Estimate consent defaults to false. The importer's optional `--allow-estimates`
switch applies to **all selections in the new batch**. It records that choice in
the acquisition receipt and leaves the source observations unchanged. Use separate
batches if different runs require different policies.

For a conductivity-only selection, use [Steady heat flow](steady-conduction.md#try-it-in-the-local-material-workbench)
with **Current material selection above**. This works without borrowing a heat capacity
or areal mass from a different specimen.

## Record a weighed stack before heat capacity is available

Use `matched_geometry` on a conductivity run when you have the actual plate
geometry and conditioned mass but no capacity test. Keep the original
`ftx-hfm-import/1` run fields and add this member to the run.

```json
"matched_geometry": {
  "path": "geometry.json",
  "sha256": "<lowercase SHA-256 of the geometry file>"
}
```

Follow the [geometry example](../tests/fixtures/materials/hfm/synthetic-geometry.json)
and the [matching rules](#matching-and-units) below. The independent geometry
file names only the conductivity export in `conductivity_sha256`. Omit
`capacity_sha256`. Identify the complete stack, conditioning, lot, replicate,
pressure, ply count, direction and exact printed thickness. Include the full
stack's mass and footprint or a source-reported `areal_density_kg_m2`.
The geometry file needs its own source, retention note and evidence level.

For example, 6 g over 0.04 m² yields 0.15 kg/m² for the full stack. At a plate
thickness of 0.30 mm its bulk density is 500 kg/m³. Both values appear under
`matched_geometry` in `acquisition.json`. The generated selection carries the
mass per area and plate conditions. Use it to calculate steady heat flow.
The mass footprint alone does not establish the metered heat-transfer area.
Specific heat, transient storage and unloaded clearance remain unavailable.

When a capacity test becomes available, supply `matched_capacity.geometry`
with the hashes of both exports in a new import. The importer refuses two
geometry links in one run and refuses a capacity hash without its export.

## From paired exports to a dry layer history

The [synthetic matched example](../tests/fixtures/materials/hfm/synthetic-matched.json)
shows the required inputs. Run it with a new output directory and use its printed
selection path in either CLI.

```sh
python3 scripts/import_hfm_textiles.py tests/fixtures/materials/hfm/synthetic-matched.json \
  --out hfm-example --allow-estimates
ftx materials thermal-at --selection hfm-example/selections/*.json 30 --json
ftx-materials thermal-at --selection hfm-example/selections/*.json 30
```

The wildcard here matches one file. Both commands accept an imported selection or
the frozen selection downloaded after evaluation. They honor its estimate consent
and check any stored digest. Combining `--selection` with `--allow-estimates` refuses.

In the Material Workbench, load that selection and choose **Inspect sources & capabilities**.
The plate test lists the lot, replicate, ply count and pressure. In each table,
**Readings** counts observations within one run at the nominal temperature. This
example has two conductivity readings at 15 °C and one specific heat reading at
30 °C. A single reading has no sample standard deviation.

Choose **30 °C** in the specific heat table to evaluate the layer directly. You
can also enter a temperature manually. The links follow the engine's common
temperature interval and the selection's estimate policy. The 10 °C and 65 °C
rows remain visible for review outside the 15–50 °C overlap. The two FSRI
cotton runs below support steady heat only, so neither offers these links.
Check **Start a one-layer history**. For a synthetic heating run use area **0.04 m²**,
inside/outside **40 / 20 °C**, inside/outside film resistances **0.1 / 0.2 m² K/W**,
one cell, four 1 s steps and record every step. Change the inside temperature
to **20 °C** for cooling. Download the replay for `ftx-materials thermal-transient
thermal-history-replay.json` or choose **Open a request or frozen history replay** and load the file.
Cooling should give a negative stored energy change. These examples exercise the
solver and carry no physical qualification.

### Matching and units

* Put the second Wintherm export under `matched_capacity`. It must have the SI
  columns Mean Temp (°C), Enthalpy (J/m³) and Spc Heat (J/(m³ K)), one row per
  interval between setpoints. Only the last column supplies volumetric capacity.
  Keep the sample names exactly as printed in their respective files.
* Lock `matched_capacity.geometry` to a separate JSON record by SHA-256. That
  record must in turn identify **both** instrument files by SHA-256. Review the
  actual specimen, lot, replicate, through-thickness direction, ply count, plate
  pressure and mass basis under the same conditions. The three thicknesses
  and conditioning descriptions must agree. The importer archives the geometry
  under `evidence/<sha256>.json` alongside the two retained exports.
  A hash identifies bytes. The experimenter must establish that
  the same specimen and loading conditions apply.
* For either geometry path, supply `pressure_pa` directly or give both
  `normal_force_n` and `loaded_area_m2`. All values must be positive. With a
  force and contact area the importer retains the two observations, records
  their ratio as mean `pressure_pa` alongside the original geometry in the
  receipt, and shows the basis in the material inspector. A force alone
  cannot establish pressure. A single plate state cannot establish a
  compression or unloading curve.
* Provide the conditioned full-stack mass and the actual footprint used for
  weighing. Choose one option per row in the table below. A direct measurement
  of `areal_density_kg_m2` replaces **both** rows. The importer refuses duplicate
  or partial inputs. A nominal catalog weight cannot stand in for this specimen.

  | Quantity | SI observation | Raw observations |
  |---|---|---|
  | Net mass | `mass_kg` | `gross_mass_g` and `tare_mass_g` |
  | Weighed footprint | `area_m2` | `footprint_length_mm` and `footprint_width_mm` for a rectangle |

  For example, in the [synthetic geometry](../tests/fixtures/materials/hfm/synthetic-geometry.json)
  replace `mass_kg` and `area_m2` with the following four fields and update the
  geometry hash in the manifest.

  ```json
  "gross_mass_g": 106.7,
  "tare_mass_g": 100.7,
  "footprint_length_mm": 250,
  "footprint_width_mm": 160
  ```

  Weigh the container and specimen together for the gross reading. Use the
  empty container for the tare, or explicitly enter zero for a zeroed balance.
  Gross must exceed tare. The importer subtracts the readings before converting
  grams to kilograms. Both lengths must be positive. For an irregular specimen
  supply its measured area directly. The receipt keeps the original observations
  in `geometry` and the converted 0.006 kg and 0.04 m² alongside it. The loaded
  contact area for pressure and the metered area for power remain separate.
* Set geometry evidence to `estimate` for synthetic data. Use `measured` only
  for a documented set of matched measurements. Specific heat remains a derived
  estimate either way. The importer divides the full-stack areal density by
  plate thickness in metres, then divides each volumetric
  mean and within-run sample SD by this bulk density. Geometry uncertainty is
  excluded from that SD. The full stack is one thermal layer, even with several plies.
* For this example 0.006 kg / 0.04 m² gives 0.15 kg/m². At 0.30 mm the density
  is 500 kg/m³. At 30 °C, 600000 J/(m³ K) gives 1200 J/(kg K) and 180 J/(m² K).
  In `acquisition.json`, each run’s `matched_capacity.areal_heat_capacity_j_m2_k`
  gives the volumetric mean and sample SD multiplied by the full plate thickness
  in metres. This quantity is independent of the mass conversion. Its SD excludes
  gauge uncertainty and stays null for a single reading. The series retains all
  capacity temperatures, including those outside the overlap with conductivity.
  The common temperature interval is 15–50 °C. The two series must overlap over
  a nonzero interval. Rust checks every evaluation and transient step.

The import receipt makes no readiness claim. Inspect the generated selection in
Rust for applicable capabilities. Loaded plate thickness cannot qualify sewing or
cutter clearance, and the importer supplies no mechanical law.

### Three different areas

These illustrative areas can differ even for one specimen. Record each where
it was observed. The workbench does not infer any of them from the others.

| Quantity | Input | Synthetic example |
|---|---|---|
| Mass per area | `area_m2` in the geometry file | 0.006 kg over 0.04 m² gives 0.15 kg/m² |
| Mean plate pressure | `loaded_area_m2` in the same file | 10 N over 0.02 m² gives 500 Pa |
| Total power | `area_m2` in the [steady heat calculation](steady-conduction.md#compare-independent-readings) | 1620 W/m² through 0.01 m² gives 16.2 W |

## Manifest and acquisition boundary

The executable fixture documents every required field. Each run declares an exact
instrument `Sample Name`, a reviewed conditioning description, material form, source
citation/date, explicit retention note, manifest-relative file path and SHA-256 of the
**actual retained bytes**. Keep upstream revision and original-versus-transcribed scope
in the source note. Hash a UTF-8 transcription as a transcription; its hash is not the
hash of the original UTF-16 instrument export. The importer does no network access and
does not imply that a public download grants redistribution rights. Source pages,
photographs and copyrighted narrative are not included by this example.

Set each run’s `evidence` to `measured` only for reviewed observations of an actual
specimen. Use `estimate` for synthetic examples. A Wintherm file format alone cannot
establish that an experiment took place. When reimporting a manifest without this field,
the importer now treats conductivity and thickness as estimates. To retain measured
status, review the source and add the declaration before reimporting. Previously
saved selections are unchanged. Matching measured geometry cannot promote an
estimated run, and estimated geometry makes the matched layer an estimate.

UTF-16 must carry its endian BOM; UTF-8 is also accepted. Duplicate headers, unknown
columns, non-SI/ambiguous tables, inconsistent printed averages, missing setpoints,
nonpositive or nonfinite values and mismatched source identity refuse. Instrument warnings,
errors, aborted runs, unreached setpoints and manually supplied thickness also refuse;
they are not silently removed from an otherwise useful results table. Files must stay
within the manifest directory, including after symlink resolution. A batch is limited
to 128 runs and 32 MiB; an individual source to 8 MiB and 4096 table rows. Repeated
paths, source bytes, material IDs or Sample Names cannot masquerade as more replicates.

Upper/lower/average consistency is checked exactly at the source's printed precision,
independently of the caller's Decimal precision. Additional decimal places do not
establish instrument accuracy or physical uncertainty; exported observations remain f64.

## Repeated readings are not independent specimens

Grouping is explicitly admitted with `within_run_nearest_integer_c` and a reviewed
maximum temperature deviation strictly less than 0.5 C. This follows the nominal-degree
binning used by the primary FSRI processing script, but **does not pool different runs**.
The deviation limit is inclusive and compares decimal representations of the retained
f64 readings and tolerance, without an extra allowance. A zero limit admits only retained
integer temperatures; half-degree ties exceed every permitted limit.
The receipt preserves every printed temperature, upper/lower/average conductivity,
source row index, reading count and run count. Catalog means and sample standard
deviations describe repeated readings *within this single run*. A singleton has no
reported variability, not zero uncertainty. Means are not rounded to the website's
three-decimal presentation. Interpolation still needs the existing explicit estimate
consent. The declared grouping tolerance is not a solver extrapolation permission.

The matching thickness comes from that same file and carries that exact specimen and
conditioning. It is instrument-reported full specimen thickness, not an inferred single
ply thickness or a compression law. No density file is automatically joined by a similar
name. `conditions.gauge_scope` marks this contact-plate observation for the shared
unloaded-clearance guard: it cannot supply free-sheet sewing or cutter clearance.
Its thermal observation remains available. Existing frozen selections stay immutable;
re-importing carries the corrected qualification into a new selection.
The conductivity slot refuses a heat-capacity table. Only the matched path above
converts volumetric observations to the specific heat used by the transient model.

When a run reports corner gauges, the acquisition receipt keeps all four positions
under `corner_thickness_mm` and their maximum minus minimum under `corner_span_mm`.
Inspect conductivity and `matched_capacity` separately. Each export must give
one positive value in mm per position or omit all four. Check the plate seating
and loading protocol when the readings differ. The span describes variation across
the plate. It supplies neither uncertainty bounds nor unloaded loft. The printed
`Thickness` remains authoritative, including when rounding the four readings would
give a different value.

## Bundled, individually identified source runs

`fsri-manifest.json` replays two **factual header/results transcriptions**, not complete
upstream telemetry exports. The source note records the pinned upstream revision and
original Git blob identity; the manifest SHA-256 locks the actual UTF-8 excerpt bytes.
The source filenames retain `Dry` and `Wet`. The pinned
[Technical Reference Guide, HFM sample preparation](https://github.com/ulfsri/fsri_materials_database/blob/a432697e4b7d40f642b5cc8f384506439ebb32df/04_Documentation/Technical_Reference_Guide/FSRI_MaP_Tech_Guide.tex#L289-L295)
describes unconditioned as-received tests, followed by oven drying at 105 C for at least
48 hours until mass stabilizes. The records now carry this protocol and its source
identity. Mapping the `Wet` group to that as-received stage is an explicit protocol
interpretation, not a measured water loading. Neither group establishes moisture at
each test temperature, contact pressure, ply count or lot identity. These are separate
records, not a controlled before/after moisture experiment.

| Built-in ID | Instrument thickness | Mean conductivity at nominal 15 / 65 C (W/m K) |
| --- | --- | --- |
| `fsri/hfm/cotton-sheet/dry/220330-r1` | 0.30 mm | 0.022633333333333335 / 0.026846666666666668 |
| `fsri/hfm/cotton-sheet/wet/220318-r1` | 0.43 mm | 0.02562666666666667 / 0.030783333333333333 |

The dry run's corner gauges range from 0.23 to 0.38 mm (span 0.15 mm).
The as-received run's gauges range from 0.25 to 0.61 mm (span 0.36 mm).

Each mean retains three readings from **one run**, with within-run sample SD. All twelve
original printed rows and actual temperatures survive in the acquisition receipt. The
bundled catalog is regenerated from these retained facts and compared exactly in the
Python regression, with independent numerical known answers. No source narratives or
photos are bundled and no general redistribution license is asserted.

```sh
python3 scripts/import_hfm_textiles.py \
  tests/fixtures/materials/hfm/fsri-manifest.json --out /tmp/ftx-fsri-runs
```

The dry R2 file reports `Warning: At least one setpoint was not reached!`. Its warning
and result table are retained in a separate **rejection fixture**, never bundled as an
admitted material. No parsing success can override the instrument warning. The existing
pooled FSRI website records are not rewritten to match these individual runs.

## Primary-source basis and remaining work

FSRI repository version `a432697e4b7d40f642b5cc8f384506439ebb32df`:

- https://github.com/ulfsri/fsri_materials_database/tree/a432697e4b7d40f642b5cc8f384506439ebb32df/01_Data/Cotton_Sheet/HFM
- https://github.com/ulfsri/fsri_materials_database/blob/a432697e4b7d40f642b5cc8f384506439ebb32df/02_Scripts/plot_HFM_data_html.py
- https://materials.fsri.org/materialdetail/cotton-sheet

Attribution: McKinnon, Weinschenk, Dow, DiDomizio and Madrzykowski, *Materials and
Products Database*, version 1.0.0, FSRI, UL Research Institutes (2023). Source inspection
was on 2026-10-15. The library's existing pooled website records remain separate.

This is a software acquisition slice of `ftx-tme`, not closure of its empirical gate.
Matched mass/area, ply count, pressure, lot linkage, thermal history and independent
held-out validation remain necessary for a qualified garment model. Drape readiness,
transient readiness, temperature ratings, flammability, cut protection and robot
execution are not established by successfully importing a conductivity table.

The 2026-11-01 source review also checked the pinned dry cotton-sheet R1 heat-capacity
export and density CSV. The conductivity run reports 0.30 mm, while the heat-capacity
run reports 0.27 mm and volumetric `Spc Heat` in J/(m3 K). The upstream processing script
divides pooled volumetric observations by a conditioning-group mean density; that does
not establish the matched specimen/geometry conversion required here. The guide's
nominal 200 mm square also permits smaller specimens with surrounding filler, so it
cannot supply an unreported actual area. Specific heat, areal mass and transient
readiness remain unavailable in these records. The reviewed guide has SHA-256
`9df19964f73ea1a6bcdaa930da954def5d422bf41b6127eb5806219e0cc42726`;
raw instrument excerpts, their hashes and all conductivity readings are unchanged.
