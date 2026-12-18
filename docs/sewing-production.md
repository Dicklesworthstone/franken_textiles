# Sewing production across garment copies

Optional `SewOptions.production` schedules the actual operations of several garment copies on a
declared machine, or across the independently qualified cells described below. Each copy retains
its own seam dependencies; compatible operations from different
copies can share an installed needle/thread setup. The existing bounded ordering solver minimizes
identity changes, explicitly sourced directed setup durations, or complete declared serial
feed/setup/handling time when the independent handling model is requested.

Every source operation first passes the ordinary material, thickness, geometry, stitch/feed, seam,
pressure and requested process-qualification checks. A material substitution reruns those checks.
Production scheduling adds no substitute material model or assumed process qualification.

## Run a complete example

The example uses the existing synthetic two-piece pattern, two sequential seam passes and three
copies. The machine envelope and timing table are invented software inputs, not measured recipes.

```sh
cargo run -p ftx-cli --bin ftx-materials -- sew-plan \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-production-options.json

cargo run -p ftx-cli --bin ftx-materials -- sew-stitches \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-production-options.json
```

The primary `ftx materials` commands and portable/browser adapters consume the same options.
In this example, the baseline finishes `join` then `reinforce` on each copy in turn. The selected
schedule joins all three copies before reinforcing them. Each copy's own join remains a predecessor
of its reinforcement. Including the explicitly declared initial thread installation, the result is:

| Quantity | Baseline | Selected |
|---|---:|---:|
| Actual stitch intervals across three copies | 240 | 240 |
| Continuous feed | 24 s | 24 s |
| Directed setup time | 6.5 s | 1.5 s |
| Feed plus declared setup time | 30.5 s | 25.5 s |
| Thread identity changes, including initial installation | 6 | 2 |

This is an exact conditional software example, not an elapsed manufacturing-time measurement.

## Policy and quantity

Add the following to otherwise ordinary sewing options for a count-only schedule:

```json
{
  "production": {
    "production_copies": 3,
    "ordering": {
      "objective": "minimize_setup_changes",
      "max_search_nodes": 2000
    }
  }
}
```

For timed scheduling use `minimize_setup_time`, an explicit `initial_setup` and the existing
source-bearing `setup_times` table, as shown in the full example. Every required directed setup
transition must have a duration; missing evidence never becomes zero. The same-setup transition
has zero *setup-change* duration. It does not establish zero garment handling time. Estimated
durations need their own explicit consent, independently of material or seam qualification.

One-garment `ordering` and `production` are mutually exclusive. If `production_copies` is omitted,
the standalone planner inherits an explicitly requested consumables quantity, otherwise uses one.
Material/design studies also inherit the common requested cutting quantity. Explicit scheduling,
thread and cutting counts must agree. The admitted plan freezes the resolved count into its options
so it can be replayed independently.

Thread consumption still starts with each qualified source operation's actual traversal and its
once-per-operation/channel allowances. It repeats that contribution on every copy, then aggregates
complete yarn demands before existing minimum orders, increments, tiers and inventory checks. A
thread inventory request by itself retains its earlier behavior and does not create a schedule.

## Report and stitch program

The opt-in produces `ftx-sewing-plan/12`. Source station arrays remain in `plan.seams` once per
original operation. `plan.production.operations` references those arrays by `seam_index` and retains
the original operation ID, zero-based garment `copy`, exact qualification ID, scoped prerequisites,
traversals and feed duration. Its unambiguous scoped ID is `copy/operation_id`; original IDs may
contain slashes without colliding with another copy.

`plan.production.ordering` contains the complete baseline and selected sequences, separate
needle/thread counts, qualified timing, search work, lower bound and proof/budget status. The initial
setup is charged once for the entire batch. No final reset is assumed. Timing sums use 64-bit integer
milliseconds on native and WASM, so large complete batch totals cannot wrap at 32 bits. Within a
cell's serial or independent-cell calendar search, untouched garment copies share identical
prerequisites, setups, handling classes, fixture lifecycles and feed clocks; the search starts one
untouched representative at a time in existing lexicographic ID order (matching shared-operator
search) while keeping all ready operations of started copies independently interleavable.

`plan.stitch_intervals` and `plan.feed_seconds` retain their one-garment scope. Batch totals live at
`plan.production.stitch_intervals` and `plan.production.feed_seconds`. Rust callers can use
`SewPlan::total_stitch_intervals()`, `total_feed_seconds()` and `ordering_report()` to consume the
active scope; `SewOptions::ordering_policy()` exposes the corresponding request policy. Material
study and qualified recipe-selection consumers use these same authorities.

`sew-stitches` emits `ftx-sewing-program/4` when production is requested. Every traversed interval
follows the selected batch sequence and carries its physical `copy` plus the original operation
index. Reverse passes, locks, partial seams and qualified flat-fold coordinates keep their existing
meanings. The original station geometry is retained once; the complete repeated output is charged
against the existing 250000-interval expansion limit before allocation.

## Finite fixtures and workholding

Optional `production.workholding` enforces finite reusable resources while choosing the actual
copy-scoped sewing sequence. A hold acquires its complete integer demand **before** its acquisition
operation starts and releases it **after** its release operation finishes. Every hold repeats for
each garment copy. A fixture held between `join` and `reinforce` therefore prevents starting more
unfinished garments than the declared inventory supports.

Using the same three-copy setup table above, a qualification covering one fixture per garment gives:

| Available holding fixtures | Selected declared setup time | Maximum occupied fixtures |
|---:|---:|---:|
| 1 | 6.5 s | 1 |
| 2 | 4.0 s | 2 |
| 3 | 1.5 s | 3 |

Feed remains 24 seconds. These are independent exhaustive software checks over synthetic process
observations. The resource constraint changes the sequence, rather than merely annotating an
otherwise unconstrained result. Loading, unloading and handling are included only by the independent
handling policy below; a shared needle/thread identity does not establish zero handling time.

Run the complete two-fixture example, including its actual source locks and explicit synthetic
qualification/estimate permissions:

```sh
cargo run -p ftx-cli --bin ftx-materials -- sew-plan \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-workholding-options.json

cargo run -p ftx-cli --bin ftx-materials -- sew-stitches \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-workholding-options.json
```

The following is the policy shape. Replace the descriptive digest placeholders with the exact
typed machine and qualification content locks, and supply applicable source evidence:

```json
{
  "workholding": {
    "machine_sha256": "FULL_MACHINE_SHA256",
    "qualifications": {
      "join": [{"id": "qualified-join", "sha256": "FULL_JOIN_QUALIFICATION_SHA256"}],
      "reinforce": [{"id": "qualified-reinforce", "sha256": "FULL_REINFORCEMENT_QUALIFICATION_SHA256"}]
    },
    "resources": [{"id": "holding-jig", "capacity": 2}],
    "holds": [{
      "id": "garment-in-jig", "resource": "holding-jig", "units": 1,
      "acquire": "join", "release": "reinforce"
    }],
    "source": {
      "reference": "retained-local-qualification-identity",
      "accessed_on": "2026-10-27",
      "note": "Identify the observed inventory and supported fixture/process combinations"
    },
    "method": "Describe the actual inventory and workholding qualification protocol",
    "conditions": {"configuration": "exact qualified fixture configuration"},
    "evidence": "estimate",
    "allow_estimates": true
  }
}
```

The source policy covers its stated finite inventory and lifecycle applicability. Every original
operation must have an **actually admitted** sewing qualification, and the policy must list its full
content lock. A reference never substitutes for material estimate consent or an operation passing
the ordinary stack, feed, speed, reverse-travel and pressure checks. Several explicitly supported
qualifications may be listed for one operation, so qualified recipe selection can still compare
supported alternatives. Every listed reference must resolve to unchanged source evidence, including
unselected alternatives. Reusing a qualification ID after changing its materials, process envelope,
method or source does not preserve its lock. Changing any part of the machine configuration also
requires a new admitted workholding policy.

Rust callers can construct the locks with
`production::workholding::machine_sha256(&options.machine)` and
`production::workholding::qualification_sha256(&qualification)`. These hash the complete typed value
after JSON object keys are sorted; explicit typed defaults and normalized numeric representations
are included. Hashing the original file bytes is a different operation. The complete source policy
is retained in `plan.options.production.workholding` for exact native and portable replay.

Distinct acquisition/release anchors add a real release-after-acquire predecessor in the expanded
copy graph. Cycles refuse. If both anchors are the same operation, its resources still have to be
available before start; they cannot be reused until that operation completes. Likewise, an operation
cannot borrow resources from a different hold that it will release only at completion.

The preferred baseline finishes each copy in the source plan's topological order. When that order
violates an augmented predecessor or finite resource capacity, the same bounded optimizer searches
for a complete feasible replacement before pruning against an incumbent or taking a zero-cost
optimality shortcut. It backtracks out of fixture deadlocks without changing the qualified resource
capacities or adding invented dependencies. Feasibility discovery and objective improvement share
the existing node cap. The first complete replacement becomes the reported baseline and sets
`production.ordering.baseline_replaced: true`; the field is omitted for an already feasible seed.

Exhausting the budget before finding a complete schedule returns `not_converged`, leaving recipe
selection unresolved. Only exhaustive search without a complete schedule establishes infeasibility
under the declared prerequisite and acquire-before-start/release-after-completion model. Once a
complete incumbent is found, a work limit retains it. Baseline and selected fixture, handling and
stitch histories replay their actual respective orders. Existing lower bounds remain valid because
ignoring resources only relaxes the problem; none of these results establish physical fixture adequacy.

Requested workholding produces `ftx-sewing-plan/13`, `ftx-sewing-production/2` and the nested
`ftx-sewing-workholding/1` report. The report retains each expanded hold, actual qualified operation
locks, resource capacities, and complete baseline/selected histories. Every operation records
occupancy before acquisition, during execution, and after completion-time release, together with
acquired/released hold IDs. Peak occupancy includes holds used by only one operation. The selected
stitch program follows the same constrained sequence; its geometry and continuous-feed calculations
are unchanged. Omitted workholding preserves existing serialization and results.

The bounded policy admits 1–16 resources, 1–64 source holds, at most 1024 expanded holds, and at most
256 qualification references. Each resource capacity and hold demand is an integer in 1–4096.
Fixture geometry, mechanical grip adequacy, seam accessibility and machine execution are not inferred
from these inventory counts. `fixture_geometry_and_access_validated` remains false.

The materials browser shows each resource's capacity and baseline/selected peak, followed by the
selected operation timeline with occupancy before acquisition, during execution and after release.
The same display is available in direct stitch-program results and manufacturing/scenario
comparisons. Expand the source detail to inspect the retained policy, machine/qualification locks
and both complete timelines. All values come from the Rust report; edits withdraw stale results.

## Handling changes the production schedule

Optional `production.handling` adds explicit initial loading, directed between-operation handling
and final unloading to the actual optimizer. Use `production.ordering.objective:
"minimize_production_time"`, the ordinary complete setup-time table and an explicit initial setup.
Handling and the production-time objective require each other. Feed remains determined by the
qualified operation geometry and rate; the variable search objective is setup plus handling.

The model is `serial_operation_transitions/1`: the source protocol must identify nonoverlapping
feed, setup and handling phases whose durations are added. It cannot express simultaneous worker
activity, parallel machines, queueing, unobserved breakdowns or probabilistic durations. Do not put
needle/thread setup or continuous stitch feed into the handling rows a second time.

`initial_milliseconds` and `final_milliseconds` are maps from every original operation ID to its
explicit loading/unloading duration. Each `transitions` row supplies `from`, `to`, `relation` and
`milliseconds`. The relation is `same_copy` or `different_copy`; switching between garments must
remain explicit even if the needle, thread and original operation are identical. Same-copy
self-transitions cannot occur and refuse. Every other pair in the expanded operation domain needs
a row, including pairs excluded by prerequisites. This conservative coverage check prevents an
unmeasured transfer from becoming zero. Unused rows are allowed for a reusable source table.

Every duration is an integer from 0 through 86400000 milliseconds. Zero must be explicit. There
are at most 63 original operations, 8192 transition rows and 256 qualification references; the
256 expanded-operation and 200000 search-node limits still apply. Integer accumulated
durations use u64 on native and WASM, including the complete final unload. The search lower bound
includes a valid minimum possible final unloading duration, so an expensive final operation can
change which operation is scheduled last.

The policy carries the same full `machine_sha256` and per-operation `qualifications` content locks
as workholding, plus independent `source`, `method`, `conditions`, `evidence` and `allow_estimates`.
Use the existing `production::workholding::machine_sha256` and `qualification_sha256` functions to
construct these typed locks. Every actual admitted sewing qualification must be covered. A machine,
material/process qualification or source revision invalidates its old applicability. Missing
transition evidence or uncovered admitted qualifications yield `NotConverged`; recipe search retains
these as unresolved trials instead of claiming the unmeasured recipe is infeasible.

For the synthetic three-copy, two-pass job, specify 100 ms first loading, 100 ms for the same-copy
join-to-reinforcement transition, 5000 ms for changing garments, and 200 ms final unloading. Minimizing
setup alone groups garments and uses 1.5 seconds of setup. Minimizing setup plus handling instead
finishes each garment in turn: 6.5 seconds of setup plus 10.6 seconds of handling plus 24 seconds of
feed gives **41.1 modeled seconds**. With only a 2000 ms inter-copy duration, a mixed schedule can win;
the optimizer evaluates these costs jointly with finite workholding and all ordinary seam/access
requirements. Independent exhaustive software enumeration checks capacities one, two and three.
These timings are synthetic test inputs, not observed manufacturing performance.

Requested handling produces plan `/15`, production `/3` and `ftx-sewing-handling/1`. The complete
policy remains in ordinary replay options. `production.handling.baseline` and `.selected` retain
every scoped transition plus initial/final steps and exact handling totals. The emitted stitch
program follows that same selected order. The ordinary `ordering.timing` still reports the actual
setup total and feed-plus-setup total of that order; joint optimality does not establish that setup
alone is minimal. Its setup-only lower bound is conservatively zero in combined mode.

`ordering.handling_timing` reports separate baseline/selected handling milliseconds,
baseline/selected modeled production seconds, and the combined lower bound
`lower_bound_setup_and_handling_milliseconds`. Add the unchanged feed duration to that bound when
comparing complete modeled time. `SewPlan::modeled_production_seconds()` returns the selected full
model only when qualified handling is present. Budget exhaustion retains complete handling,
resource and stitch replay for the incumbent while leaving optimality unproved. Omission preserves
existing wire output and timing meanings.

For recipe selection, use `ftx-sewing-selection/4` and
`objective: "minimize_modeled_production_seconds"`. Every complete recipe runs the same joint
scheduler, and the selector uses its actual modeled total. Missing timing or an incomplete inner
search prevents an optimum claim. In the three-copy synthetic case, a slower common-thread recipe
loses the feed-plus-setup comparison but wins with handling at 38.0 modeled seconds. Template and
alternative process/source qualifications remain mandatory. Source timing and software feasibility
do not establish empirical seam quality or authorize machine execution.

## Concurrent independent machine cells

Optional `production.parallel` assigns **whole garments** to source-qualified physical cells. Every
cell is an explicitly qualified instance of the same complete admitted machine configuration. It
has its own initial setup, setup-time table, handling observations, availability time and optional
fixture inventory. A garment stays in its selected cell for all operations; this model contains no
inter-cell transfers. The source must explicitly establish independent machines, fixture units and
handling labor. One shared operator cannot be counted as simultaneously loading two cells.

Run the complete source-locked synthetic example, with two independent jig inventories and two
independently declared handling workers:

```sh
cargo run -p ftx-cli --bin ftx-materials -- sew-plan \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-parallel-options.json

cargo run -p ftx-cli --bin ftx-materials -- sew-stitches \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-parallel-options.json
```

The policy requires these exact declarations:

```json
{
  "model": "independent_whole_garment_cells/1",
  "objective": "minimize_makespan",
  "time_basis": "ceil_cell_feed_milliseconds/1",
  "independence": "independent_machines_fixtures_and_handling_labor/1",
  "max_search_nodes": 10000,
  "machine_sha256": "FULL_TYPED_CONFIGURATION_HASH",
  "qualifications": {"join": [{"id": "qualified-join", "sha256": "FULL_QUALIFICATION_HASH"}]},
  "cells": [{
    "id": "physical-cell-a",
    "available_at_milliseconds": 0,
    "ordering": "COMPLETE_EXISTING_PRODUCTION_TIME_ORDERING_POLICY",
    "handling": "COMPLETE_EXISTING_SOURCE_QUALIFIED_HANDLING_POLICY",
    "workholding": "OPTIONAL_INDEPENDENT_FIXTURE_POLICY"
  }],
  "source": "COMPLETE_SOURCE_OBJECT",
  "method": "Observed qualification of these exact configurations and independent resources",
  "conditions": {"resources": "Identify the distinct machine, fixture units and handling labor"},
  "evidence": "estimate",
  "allow_estimates": true
}
```

The descriptive placeholders above stand for the ordinary complete typed objects, not literal
accepted strings. Every original operation needs its actual admitted qualification content lock.
Each cell's `ordering.objective` is `minimize_production_time`; its `handling` and optional
`workholding` use the existing schemas above. These inputs are independently admitted on every
cell/copy-count subproblem, including cells that are idle in the final allocation. Missing evidence
is an unresolved result, never a zero duration or proof that the cell is infeasible.

The planner solves each cell's serial schedule for every possible positive assigned copy count,
using the existing scheduler and all its seam, access, setup, handling and fixture authorities.
An exact dynamic program then selects copy counts summing to the full batch, minimizing the maximum
used-cell finish. A second dynamic program uses valid inner-schedule lower bounds. It can prove the
selected makespan only if the feasible assignment attains that global bound. An exhausted inner
search still supplies a complete feasible schedule and its lower bound; it does not manufacture a
global optimum. The complete baseline assigns all garments to the first lexicographic cell.

The explicit time convention rounds **total generated feed upward once per used cell** to an
integer millisecond, then adds that cell's exact integer setup, handling and availability durations.
Raw continuous feed and the less-than-one-millisecond padding remain in the report. The proved
optimum is conditional on this declared millisecond planning convention, not a sub-millisecond
physical timing claim. An idle cell incurs no setup, loading, final unloading or availability delay.

For two independent copies of the synthetic cell in `sewing-handling-options.json`, three garments
split into two plus one. The single-cell baseline finishes at 41.1 modeled seconds and the selected
two-cell job at **25.5 modeled seconds**. Aggregate feed remains 24 seconds, selected setup work is
5.5 seconds and handling work is 5.9 seconds. Their sum, 35.4 seconds of work across two cells, is
distinct from the 25.5-second elapsed span. These are synthetic arithmetic checks, not measured
factory throughput or a claim that an actual operator or fixture can perform concurrent work.

There are at most eight cells and 256 total copy/operation pairs. The complete batch must also fit
the ordinary 250000 expanded stitch-interval limit before any cell/count search begins, so an
accepted parallel plan cannot exceed the ordinary stitch program's output bound.
`parallel.max_search_nodes` is one global cap covering every nested serial search, reconstruction
of the returned schedules and both complete allocation dynamic programs. Allocation work is
reserved first; the remaining cap covers all cell/count trials, one baseline replay and up to
`min(cells, copies)` selected-cell replays, also respecting each cell's own ordering cap. The outer
serial-reference cap plus the parallel cap must total at most 200000.
`SewOptions::scheduling_work_bound()` reserves that complete configured amount for recipe and
material cross products; increasing inherited production quantity cannot silently evade the
reservation. Too-small budgets refuse before inner work rather than omit counts.

The count cache holds fixed-size timing, bound and search receipts plus a streamed digest of each
ordinary schedule. Full operation and fixture histories are retained only for the returned baseline
and selected allocation. Reconstruction repeats the ordinary solver at the exact recorded node cap
and verifies the complete receipt and schedule digest; a mismatch returns `NotConverged`. Reported
actual search work includes these reconstructions. Every inner trial must establish a complete
supported baseline; an unsupported baseline refuses the requested parallel result without proving
all allocations infeasible.

Parallel output uses plan `/16`, production `/4` and nested `ftx-sewing-parallel/1`. The outer
production `ordering`, `handling` and `workholding` remain **single-machine reference reports**.
`SewPlan::ordering_report()` and `modeled_production_seconds()` therefore return no serial selected
result for a parallel job. Use `parallel_makespan_seconds()` and `parallel_optimality_proven()` for
the active parallel objective, and `parallel.selected` for aggregate actual work.

Each baseline/selected cell retains its complete ordinary serial schedule. IDs in those nested
operation, dependency, fixture and handling records are cell-local; `cell.copies[local_copy]` maps
every record to its global physical garment. This map is shared by every nested history, not only
the operation table. Stitch program `/5` emits a physical `cell` and global `copy` on every interval,
grouped by cell and that cell's selected order. The file is a collection of independent streams,
not one chronological needle stream across machines. Geometry, feed, source identities and actual
traversal counts retain their ordinary meanings. Omitted parallel policy preserves earlier output.

The existing recipe selector accepts `ftx-sewing-selection/5` with
`objective: "minimize_parallel_makespan"`. It evaluates every complete qualified recipe with this
same cell allocator and compares elapsed completion. If an inner allocation is unproved, its
complete recipe remains usable but unresolved for a recipe-optimum claim. Old serial time objectives
refuse parallel options rather than score the retained serial reference. Feed-only and complete
thread-order objectives retain their batch meanings.

Material and design studies expose `sewing_parallel_makespan_seconds` as a nominal objective or
inclusive constraint. The same metric is available to model-backed single-case and named-case
scenario comparisons. The complete cell resource/source policy qualifies comparisons, and absent
evidence cannot produce a zero score. Browser direct sewing and study views show original versus
selected completion, aggregate work, physical copy assignments, each cell's local order, fixture
occupancy and handling. The full source-bearing allocations remain downloadable, and changed
inputs withdraw obsolete results.

## Different machine configurations and actual cell recipes

Version 2 of the existing parallel policy, `independent_whole_garment_cells/2`, supports a different
fully qualified machine configuration in each independent cell. Every cell supplies a
`configuration` with a complete `machine`, its typed `machine_sha256`, ordinary full process
`qualifications`, and a `qualification_refs` map locking the qualifications admitted for every
operation. Version 1 retains its original shared-configuration behavior and serialized output.

The optional `configuration.recipes` map uses the existing recipe model, keyed by original
operation ID: `id`, `needle`, `thread`, `max_stitch_mm` and `stitches_per_minute`. Explicit overrides
remain fixed. Omitted operations inherit the current parent template or recipe-search candidate.
The actual pattern, seam topology, operation dependencies, assemblies, paths, pressure requests,
backtacks and source material assignments remain unchanged. A machine-specific optional `access`
map supplies replacement source-qualified access policies for existing operations. Omission retains
the original clearance requirement; changing a machine never silently removes it.

Each cell builds a **fresh ordinary sewing plan** on the original pattern before allocation.
The planner regenerates its actual stitch stations, traversal counts and feed durations, and reruns
machine, material-stack, process, reverse-feed, pressure and requested access checks. Matching a
machine name is insufficient: full configuration and qualification locks must match. Every cell
is admitted, including one left idle by the selected allocation. Missing or changed applicability
refuses the requested job rather than becoming a zero-cost cell or unproved ineligibility.

The existing copy-count allocation and serial schedule optimizer then use those actual per-cell
plans. No equivalent speed, stitch pitch or needle/thread suitability is inferred across machines.
The complete ordinary cell plans are retained once in `parallel.cell_plans`; per-count schedules
reuse their cell-local seam indices. The outer plan and serial ordering remain a reference.
`SewPlan::parallel_cell_plan(cell)` retrieves the source actually used by a cell, and the active
`total_feed_seconds()` and `total_stitch_intervals()` sum selected physical cell schedules.
Stitch program `/6` resolves each `operation` index in the identified cell's own source plan, so
coordinates, advances, rate, lock travel and global copy identity all come from the selected recipe.

Thread inventory follows the **selected cell allocation**, including every actual traversal and
per-operation/channel allowance. Contributions and missing-coverage records identify their cell.
The same exact yarn's demand is summed across all used cells before applying one supplier minimum,
increment, tier, stock check and complete order. The largest complete operation/channel demand
still controls required continuous length; whole batch length is not mistaken for a continuous
piece. Idle cells contribute no demand. Missing coverage in any used cell withholds complete
quantity, mass and purchase totals, while retaining its partial diagnostics. Purchasing preflight
reserves the union of yarn identities from all supplied cell qualifications, including unused ones.
This uses the original canonical price engine and does not reserve or purchase inventory.

Run the complete source-locked example:

```sh
cargo run -p ftx-cli --bin ftx-materials -- sew-plan \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-heterogeneous-options.json

cargo run -p ftx-cli --bin ftx-materials -- sew-stitches \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-heterogeneous-options.json

cargo run -p ftx-cli --bin ftx-materials -- sew-cell-svg \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-heterogeneous-options.json cell-b join NEW-cell-b-join.svg
```

`sew-cell-svg` is also available through `ftx materials` and the file-free native/browser
`sew_cell_svg(pattern_json, options_json, cell, operation)` API. It rebuilds the entire job before
rendering the explicitly named cell's actual station spacing, recipe rate and feed duration.
The SVG retains its exact machine and qualification content locks, cell identity and selected
global copy IDs. An admitted idle cell can be reviewed with an empty copy list. Plain `sew-svg`
refuses configured-cell jobs until a cell is named, so the outer serial reference cannot be
mistaken for actual selected-cell geometry. Shared-configuration and ordinary previews retain
their existing output. All SVG files use create-new semantics and remain planning views in
independent source-pattern frames.

The synthetic example keeps the two-pass garment and changes the second cell to an explicitly
declared higher-rate configuration with a 5 mm recipe at 900 stitches/minute. Its separate source
observations govern the changed setup, handling and consumption. The selected three-garment job
assigns one copy to cell A and two to cell B:

| Quantity | Selected result |
|---|---:|
| Modeled elapsed completion | 9.9 s |
| Cell B completion, with explicit feed ceiling | 7.334 s |
| Actual stitch intervals | 160 |
| Aggregate continuous feed | 13.333333333333332 s |
| Aggregate setup work | 2.0 s |
| Aggregate handling work | 1.9 s |
| Same-yarn requirement across both cells | 3.0 m |
| Consumed inventory mass at the retained nominal 24 tex | 0.000072 kg |
| One minimum/increment-rounded order | 4.0 m |
| Complete observed synthetic order cost | USD 14.00 |

The retained Coats Epic yarn density is an existing source observation. The cell configurations,
seam/process envelopes, thread-consumption coefficients, handling times and offer are explicitly
synthetic examples. Their arithmetic establishes neither measured seam quality nor factory throughput.
Pricing each cell separately would miss the combined 4 m price tier and incorrectly report USD 20.

Configured output uses plan `/17`, production `/5`, parallel `/2`, consumables `/3` and stitch `/6`.
Complete frozen replay preserves each source plan, the selected allocation and its combined order.
The existing makespan objective remains the default allocation authority: actual feed, inventory and
cost are conditional outputs of that assignment. Heterogeneous recipe searches must match that
objective unless they explicitly request the complete thread-order or scheduled-feed allocations
below. A time-selected
allocation does not establish a separate feed or purchasing minimum. The scheduled-feed objective
below supplies a separate additive allocation authority when machine feed work is the requirement.

The same eight-cell, 256-expanded-operation and aggregate 200000 scheduling-work bounds apply.
The retained outer and all configured cell source plans additionally share a 250000-station bound.
Before count search, every cell's all-copy possibility must also fit the ordinary 250000-interval
stitch-program bound; this conservatively bounds every mixed allocation. Material/design studies
reserve source operations across the outer plan, configured cells, variants and recipe trials,
and count every retained source station table, including idle cells, once toward their aggregate
limits. Scheduling replays and complete-order purchasing retain their own separate work reservations.
Every garment still stays in one cell, with independently qualified machines, fixture units and
handling labor. Shared labor requires the separately qualified optional protocol below. Inter-cell
garment transfer, hardware control and empirical seam qualification remain outside this model.

### Allocate whole garments by complete thread order cost

Configured cells (`independent_whole_garment_cells/2`) can explicitly optimize the
complete thread order instead of elapsed completion. Keep the existing qualified machine, setup,
handling, fixture, availability and source declarations, and supply ordinary `consumables.purchasing`
with its unchanged quote book and comparable market. Add these fields to `production.parallel`:

```json
{
  "objective": "minimize_thread_observed_order_cost",
  "thread_order_search": {
    "max_search_nodes": 1000,
    "max_order_evaluations": 16,
    "completion_deadline_milliseconds": 25500
  }
}
```

The optional deadline is inclusive and measured from the job origin; every used cell must finish
its complete retained schedule, including final unloading. It must be an exact integer from zero
through `9007199254740991`. Independently staffed cells use their own complete schedules. A separately
qualified shared operator, calendars and shared fixtures use the coupled dispatch search described below.

The existing cell/count solvers and complete fastest allocation supply the initial feasible
incumbent. Deterministic bounded count-prefix search then considers whole-garment allocations,
preserving the first equal-cost incumbent. Each complete feasible allocation passes every actual
cell/operation/copy through the existing consumption and purchasing authority. All exact-yarn demand
is combined before supplier minimums, increments, price tiers, observed stock and continuity checks.
Split supplier orders use their existing bounded allocator. The cost is never a sum of separately
rounded per-cell purchases, and an incomplete quantity or unavailable order cannot become zero.

`thread_order_search.max_search_nodes` reserves 1–200000 units **inside** the enclosing parallel cap.
It charges the seed and each count-prefix choice; the original serial/count/replay and two dynamic
program reservations remain intact. `max_order_evaluations` permits 1–64 distinct complete prices,
including the seed; repeated count vectors reuse their retained score. Purchasing preflight reserves
that many full evaluations plus final replay, including all declared yarns, quotes, aliases and split
order work. Recipe and material searches multiply both complete scheduling and purchasing bounds.
No prefix price or monotonic-price assumption prunes the allocation domain.

Plan `/32`, production `/20` and parallel `/7` retain the selected real cell schedules and
`parallel.thread_order_search`. That report separates count-search completion, cost proof, both
budget limits, unavailable/unproved orders and `unresolved_cell_counts`: a slow serial incumbent
can miss a window or deadline even when its valid lower bound still permits a cheaper feasible
count. Such a count withholds a global cost proof. Finishing the count search alone cannot prove
that the discarded serial possibilities fail. The parent's `parallel.optimality_proven` continues
to mean **makespan** proof; choosing a cheaper slower allocation normally leaves it false.

A cap preserves the complete incumbent. If no examined order is fully priced, the fastest complete
sewing allocation remains usable with `selected_order_cost: null`; no cost minimum is claimed.
If no retained schedule meets the deadline, the planner refuses, distinguishing a valid impossible
lower bound from unresolved serial search. A first-cell baseline outside the deadline is replaced
by the complete selected allocation and identified by `thread_order_search.baseline_replaced`.
Independent schedule reconstruction and final canonical consumables must exactly reproduce the
chosen assignment and its score before publishing a result.

The synthetic regression gives three garments a choice between a slow cell using 0.5 m of yarn per
garment and a fast cell using 0.8 m. The fastest split finishes at 9900 ms and needs a USD 14 order;
cost-directed allocation finishes at 25500 ms with one USD 10 order. A 25500 ms deadline admits
that cheaper job; 25499 ms selects the USD 14 allocation. With a linear USD 2/m offer, all three
garments move to the slow cell for USD 3 and finish at 41100 ms. These are independent synthetic
arithmetic cases, without a factory timing, seam-quality or purchasing authorization claim.

Use `ftx-sewing-selection/3` and `minimize_thread_observed_order_cost` when comparing recipes under
this allocation objective. An outer completion deadline tightens each inner deadline before search.
Actual stitches, complete thread inventory, manufacturing/design/scenario studies and ordinary
browser views consume the same retained allocation. Feed-only and thread-only comparisons retain
the complete allocation policy and purchasing inputs, including unused cells and original outer
selection domains. Omitting the new policy preserves the existing schemas and allocation behavior.

#### Complete orders with one shared operator

The same cost objective and `thread_order_search` compose with `shared_operator`, its resource
calendars and optional shared fixture pools. Keep `ceil_operation_feed_milliseconds/1`, the exact
cell locks, qualified unattended feed, travel and attendance, and the applicable shared-resource
independence declaration. This changes allocation selection; it does not infer a worker or drop
the supplied qualifications.

Only a complete coupled dispatch is a feasible candidate. Each occupied machine interval and
operator trip, wait, setup, handling and final unload must satisfy the existing calendars, windows
and fixture lifecycles. The complete-job deadline includes final unloading on every used cell.
An allocation that fits independent cell schedules can therefore fail the shared-operator test.

Each distinct feasible count vector sends its whole actual demand to the canonical thread-order
consumer once. Subsequent dispatch interleavings reuse that exact price. Selection minimizes
complete observed order cost, then complete-job finishing time; equal cost and finish retain the
first deterministic incumbent. A faster but more expensive schedule cannot prune an unpriced
allocation. The independent makespan lower bound cannot terminate a cost search.

`thread_order_search.max_search_nodes` charges seed attempts and count-prefix choices, and
`shared_operator.max_search_nodes` continues to bound dispatch and allocation work. The separate
`max_order_evaluations` cap counts distinct complete order evaluations, including unavailable
orders. All reservations remain inside the existing enclosing scheduling and purchasing limits.
Reaching any cap preserves a complete feasible incumbent when one has been found. If every examined
price is unavailable, the best retained complete timeline remains useful with an absent cost.

Production `/27`, parallel `/12` and shared-operator `/3` retain both the actual operator timeline
and the complete-order result. The cost report uses
`search_scope: "shared_operator_bounded_joint_operation_order_search/1"`. Each allocation searches
dependency-ready local operations and cell dispatches together instead of fixing the serial
incumbent's order. Within one cell, untouched garment copies have the same recipes, prerequisites,
handling transitions and fixture lifecycles. The search starts one representative of those copies
at a time in its existing deterministic traversal order, avoiding permutations that only rename
identical garments. Once a copy has started, all of its ready operations remain independently
interleavable with other started copies. Actual copy identities and every fixture hold remain in
the selected schedule and stitch replay. This reduction applies to whole-garment parallel cells;
specialist routes with independently qualified copy windows keep their own search.

`optimality_proven` requires complete joint count/order/dispatch exploration,
every relevant complete order to have a proved price, and no unresolved assignments or cell counts.
The former `retained_order_optimality_proven` field is omitted for this broader scope. Makespan
proof remains a separate claim based on the selected feasible finish and its independent lower bound.

Recipe selection `/3` retains the selected cost and tightens the inner deadline, preserving the
joint search's actual proof status. Ordinary stitches, material studies and browser review use the
same complete allocation and exact purchasing replay. The browser displays the retained-order
proof separately and preserves the full original result in downloads. These are source-qualified
numerical planning results, not observed factory throughput or authorization to purchase or operate
machinery.

### Minimize scheduled feed work across configured cells

Configured independent cells can minimize total scheduled feed work while retaining complete
garments and the existing exact source qualification. Keep the qualified version-2 policy,
machines, recipes, setup, handling and availability declarations, and set:

```json
{
  "objective": "minimize_feed_milliseconds",
  "feed_time_search": {
    "completion_deadline_milliseconds": 27334
  }
}
```

The deadline is optional: `"feed_time_search": {}` searches without an additional finish limit.
An explicit limit is inclusive, measured from the common job origin and at most
`9007199254740991` milliseconds. It includes availability, setup, handling, actual feed and final
unloading. It does not merely cap the feed sum. Each cell's separately qualified finish window
also remains in force.

This objective requires `independent_whole_garment_cells/2` with independently qualified machines
and explicit labor/fixture policies. Independently staffed cells use the once-per-cell convention
below; a qualified shared operator uses the coupled per-operation search described after it.
Thread-order search and mismatched time conventions refuse. Every supplied configuration is still
admitted even if left idle. Omitting the objective and its policy preserves the existing makespan path and schema.

The score is the sum of the existing `ceil_cell_feed_milliseconds/1` clocks: round the complete
actual feed of each used cell upward once, then add those integers. Idle cells contribute zero.
Do not round the whole allocation's raw seconds once, or substitute the specialist route's
per-operation ceiling. Exact addition is bounded by the existing integer clock domain.

Two complete count-allocation dynamic programs reuse the original cell/count schedules. One
admits only retained schedules that actually finish within all limits and selects the least feed.
The other uses valid finish lower bounds to relax feasibility while keeping the same exact feed
costs. Both are reserved within the original aggregate scheduling budget, alongside the retained
makespan programs and schedule replays. Among allocations with the same minimum feed, the
planner selects the earliest complete finish. If the original fastest allocation also attains
that feed minimum, it keeps its original assignment. Remaining ties use the existing deterministic
cell/count order. Feed proof and the independent makespan proof retain their separate meanings.

Plan `/35`, production `/23` and parallel `/8` retain the chosen physical cell schedules plus
`parallel.feed_time_search`. Its `selected_feed_milliseconds`,
`lower_bound_feed_milliseconds`, `lower_bound_attained` and `optimality_proven` describe the
feed objective. `parallel.optimality_proven` still describes makespan. The report also retains
the effective deadline, unresolved cell/count timing and any replacement of an infeasible
first-cell baseline.

A complete feasible feed incumbent remains usable when an inner serial search stops early.
Matching the independently relaxed feed bound proves the feed minimum, even when an unrelated
timing search remains unfinished. A potentially feasible cheaper count prevents that proof.
If no retained allocation meets a deadline, the planner distinguishes unresolved timing from
a valid lower bound that proves infeasibility; it never publishes an incomplete garment.
Final source-schedule replay must reproduce both the chosen counts and exact feed score.

For a synthetic illustration, give cell B in `examples/sewing-heterogeneous-options.json`
an availability of 20000 ms while retaining its existing three-garment source inputs:

| Objective | Copies on A / B | Complete job (ms) | Scheduled feed work (ms) |
|---|---:|---:|---:|
| Existing minimum makespan | 2 / 1 | 25500 | 18667 |
| Minimum feed, no extra deadline | 0 / 3 | 31100 | 8000 |
| Minimum feed, deadline 27334 ms | 1 / 2 | 27334 | 13334 |

These are conditional software arithmetic examples. A later finish can reduce feed work; neither
quantity establishes measured labor capacity, energy use, seam quality or factory throughput.

Recipe selection accepts `ftx-sewing-selection/9` with
`"objective": "minimize_parallel_feed_milliseconds"` and the same inner feed policy. An outer
`completion_deadline_milliseconds` tightens the inner deadline before search. Selection report
`/9` retains exact selected and per-trial scheduled milliseconds and separate feed proof.
Material/design comparisons bind the complete allocation policy, original recipe domain and all
cell sources, including unused ones, even for raw feed or thread metrics. Scheduled-feed readings
also verify matching report versions, clocks, deadline and proof consistency.

Native commands, portable bindings and the materials workbench consume this same allocation.
The workbench shows integer feed, its independent lower bound and proof separately from elapsed
completion and any deadline. Focused regressions independently enumerate feasible counts, check
rounding and bounded proof, and replay full plans, stitches, recipes and study outcomes through
the existing native and portable interfaces. No machine execution is authorized.

### Share autonomous-feed cells among qualified operators

Set `production.parallel.shared_operator.model` to
`eligible_setup_handling_autonomous_feed/1` to schedule a pool of two through eight people. This
uses the same whole-garment cells, source-qualified setup and handling durations, operation
dependencies, autonomous-feed protocol and bounded search. Every garment stays in its assigned
cell; different eligible people may handle its successive operations and final unloading.

The original `operator`, availability, arrival and transfer fields describe the primary person.
Their optional `eligible_cells` is a nonempty subset of the configured cells; omission retains
all cells. Add one through seven `additional_operators`, each with its own identity, nonempty
`eligible_cells`, `available_at_milliseconds`, optional inclusive `available_until_milliseconds`,
`initial_arrival_milliseconds`, and `transfers`. Initial travel must cover exactly that person's
eligible cells, and transfers must cover every directed pair of distinct cells in their domain.
Zero travel is an explicit qualified observation, never an omitted default. The outer source,
method, conditions and estimate consent qualify the complete pool, and the original `cells`
content locks still cover every configured cell, including idle cells. All eligible people use that
cell's qualified handling/setup durations; worker-specific productivity factors are not inferred.

A person's optional `attendance_by_cell` map narrows their qualification on each eligible cell.
Use the pass ID from the sewing plan. For example, a worker qualified to join garments on just
`"cell-a"` can declare the following fields on their operator record.

```json
{
  "eligible_cells": ["cell-a"],
  "attendance_by_cell": {
    "cell-a": {"operations": ["join"], "final_unload": false}
  }
}
```

Another worker can handle the remaining passes and final unloading. A worker qualified only to
unload can supply `"operations": []` with `"final_unload": true`. When the map is present, it must
cover all of that person's eligible cells. Across the pool, every cell needs coverage for every
pass and for final unloading. These qualifications apply to every garment copy. Omitting the map
keeps the person's existing qualification for all passes and unloading on their eligible cells.

The optional resource calendars can name any declared person or cell. A person's trip, destination
wait, handling and setup must fit one opening and their outer shift. Feed releases the person but
occupies the machine; final unloading needs an eligible person and remains inside the completion
deadline. Shared fixture acquisition and release use the actual chronological schedule. A late
worker who is never used contributes no completion time.

The scheduler jointly chooses cell allocations, ready operations and eligible people within the
existing work allowance. A complete feasible incumbent survives exhaustion. Completion, feed and
whole-thread-order cost retain separate proof conditions; an incomplete search is not evidence
that a different assignment is infeasible. The legacy
`exclusive_setup_handling_autonomous_feed/1` model still describes exactly one person and refuses
pool-only fields.

Plan `/40`, production `/28`, parallel `/13` and shared-operator `/4` retain the selected pool.
Each timeline step names its actual `operator`; `operator_usage` gives every declared person's
travel, waiting, busy time, optional calendar delay and last attended release (`null` when unused).
Aggregate labor quantities sum person-time, while makespan is elapsed completion time. The
workbench displays individual eligibility and timelines, and exact native/portable reports and
material-study comparisons preserve the same source policies and selected operations.

### Minimize feed with one operator and shared fixtures

The same feed objective now composes with `production.parallel.shared_operator`, optional
resource calendars and qualified shared workholding pools. Retain the complete operator protocol,
cell locks, transfer observations, qualified windows and existing independence declaration. Shared
labor requires `ceil_operation_feed_milliseconds/1`: every positive operation keeps its own
upward-rounded feed slot, including after setup, waiting or calendar delay.

The bounded search chooses complete cell/count assignments, dependency-ready local operation
orders and their interleavings through the existing one-person dispatcher. Actual feasibility
includes exclusive operator travel, waiting, setup, handling and final unloading; autonomous feed, machine calendars, fixture
holds and pool capacity remain enforced. The optional feed deadline also includes the last unload.
For equal total feed, the search prefers earlier completion and retains a complete feasible result
when its explicit work allowance is exhausted.

A separate count relaxation uses each cell/count's valid completion lower bound and exact
per-operation feed cost. It deliberately omits shared-resource contention only when computing a
lower bound; it never supplies a feasible shared schedule. Feed optimality requires the actual
incumbent to attain that bound. Joint operation-order search completion and this independent bound
are separate receipts; an unfinished search does not prove physical impossibility. A proved feed
minimum may still have an unfinished search for earlier completion, so feed proof remains
independent of makespan proof and the parent budget flag.

Production `/27`, parallel `/12` and shared-operator `/3` retain both coupled timelines and
`feed_time_search.search_scope: "shared_operator_bounded_joint_operation_order_search/1"`.
Recipe selection `/9` tightens the same deadline and uses only feed proof for the feed objective.
Material comparisons verify the shared time convention and complete coupled receipt; browser
results show per-operation rounding and the distinct proof. Source edits still invalidate cell locks.

For the same synthetic delayed-cell example with one explicitly qualified operator and zero
travel, all three garments on B consume six 1334 ms feed slots: **8004 ms** of feed and
**31104 ms** complete finishing time. An inclusive **27336 ms** deadline selects A1/B2,
using **13336 ms** of feed. These are conditional arithmetic regressions, not measured factory
throughput, energy, worker capacity or machine authorization.

## Finite cell availability windows

Either shared-configuration or separately configured cells can now supply
`available_until_milliseconds` alongside `available_at_milliseconds`. Both instants use the same
job origin. The end is inclusive: a used cell must finish its initial setup/loading, complete
generated feed, every setup and handling transition, and **final unloading** by that instant.
The complete parallel policy's retained source must qualify the declared window for that physical
cell and its independently available labor/fixtures. A date, shift label or assumed opening time
does not supply a duration. Omission preserves the previous open-ended behavior.

For example, in `examples/sewing-heterogeneous-options.json`, adding these two fields to the
existing respective cells changes the actual manufacturing decision:

```json
{
  "cell-a": {"available_until_milliseconds": 9899},
  "cell-b": {"available_until_milliseconds": 11100}
}
```

These keyed objects illustrate which fields to add; the actual policy keeps its existing `cells`
array and full machine/process/source qualifications. The artificial slow cell needs 9900 ms for
even one garment including unloading, so the 9899 ms window admits none. All three garments move
to the faster configuration and complete at exactly 11100 ms. Its actual recipes produce 120 stitch
intervals and 2.4 m of qualified yarn demand, changing the previous 160 intervals and 3 m. The same
one-order minimum/increment rules still yield a synthetic USD 14 order. These values describe the
software example and its supplied observations, not a measured factory shift.

The report uses `ftx-sewing-parallel/3`. Every baseline/selected cell retains the supplied end, and
`availability.cells[].counts[]` exposes the complete cached incumbent finish, valid lower bound,
feasibility and proved-infeasibility status for every positive copy count. The same two bounded
allocation passes operate on actual feasible finishes and valid lower bounds respectively. A
window that excludes a slow incumbent must not exclude a potentially feasible shorter schedule
from the lower-bound pass. Thus an incomplete search cannot manufacture infeasibility or a proof
that its current assignment is optimal.

If the previous all-copies-on-first-cell baseline exceeds its window, the planner returns the
complete selected feasible allocation as the baseline too and sets `availability.baseline_replaced`.
Both reported assignments satisfy the windows; the out-of-window count remains visible in the
bounded admission receipts. Reconstruction still consumes the existing shared work reservation.
If no complete incumbent fits, but the lower-bound allocation still permits one, the planner
returns `not_converged` and identifies the unresolved search. If even the full allocation over
valid lower bounds cannot fit, it definitively refuses the requested quantity and windows.

An end equal to the start represents a cell with no usable interval and leaves it idle. An end
before the start refuses even if that cell would have been unused. Ends above the exact JSON
integer limit 9007199254740991 refuse. The explicit once-per-cell millisecond feed ceiling remains
part of the planning convention, and the final unload cannot be hidden behind a boundary rounding.

The ordinary stitch program, selected thread inventory, material studies, both native commands
and portable/browser APIs all consume this same constrained assignment and frozen replay options.
No calendar lookup, reservation, source update or hardware execution is implied. Shared labor requires
the additional protocol below; independent cells can use the qualified calendars in the next section. Preemption and
garment transfers remain outside whole-garment parallel mode.

## Independent cell shifts and breaks

Fully staffed independent cells can set `production.parallel.availability_calendars` using the
same `nonpreemptive_resource_windows/1` qualification as routed and shared-operator production.
Keep `independence: "independent_machines_fixtures_and_handling_labor/1"` and explicitly select
`time_basis: "ceil_operation_feed_milliseconds/1"`. The following is a policy fragment; existing
machine, recipe, handling, fixture and cell qualifications remain required:

```json
{
  "availability_calendars": {
    "model": "nonpreemptive_resource_windows/1",
    "resources": {
      "cell-a": [
        {"start_milliseconds": 0, "end_milliseconds": 5100},
        {"start_milliseconds": 6000, "end_milliseconds": 12000}
      ]
    },
    "source": {
      "reference": "retained-local-cell-qualification",
      "accessed_on": "2026-11-23",
      "note": "Declared operating openings and inactive garment/fixture retention"
    },
    "method": "Qualification of complete nonpreemptive blocks and retained setup across breaks",
    "conditions": {},
    "evidence": "estimate",
    "allow_estimates": true
  }
}
```

These numbers illustrate the contract; they are not measured manufacturing timings. Each named
cell receives 1–16 sorted, strictly separated windows inside its original outer availability.
Unnamed cells retain their contiguous outer window. Source validation includes idle cells.
This independent-cell policy is exclusive with shared-operator mode, which keeps its own
worker/cell calendar authority.

For every candidate cell order, the complete handling transition, setup and operation feed
must fit one opening. Final unloading is another complete block. No operation is paused across
a break, and each positive feed receives its own integer-millisecond ceiling. Setup state,
garment ownership and local fixture holds persist through gaps; an opening never frees inventory.
The report separates productive work from `calendar_delay_milliseconds` and retains each exact
phase boundary in `cells[].calendar_timeline`.

Each cell/count first obtains its admitted serial-work incumbent and productive-work lower bound.
The remaining portion of that **same original prefix-node allowance** then searches operation orders
against the actual calendar, preserving every prerequisite and finite fixture lifecycle. It minimizes
complete finishing time, including final unloading. The two searches and subsequent reconstruction
stay inside the existing per-cell and whole-job work reservations; calendar search adds no unbounded
permutation pass. Omission preserves the ordinary serial optimizer.

The finish lower bound spends the minimum remaining feed, setup and handling time only in
qualified openings. For the bound alone this work can split at any break, so no real order can
finish earlier. When the remaining openings cannot hold even that much work, every order extending
the prefix is infeasible. This can rule out an entire cell/count before spending search nodes.
Only a replay of complete, nonpreemptive blocks supplies an actual finishing time.

This matters even for two operations. With zero setup/handling, feed durations of 2400 and 4000 ms,
and openings `[0, 4000]` and `[10000, 12400]`, the uninterrupted order that puts 2400 ms first
cannot finish. The calendar search finds the reverse order and finishes at 12400 ms. These are
synthetic scheduling inputs, not machine observations.

The allocation search uses only complete calendar-feasible cell/count schedules and declares
`calendar_order_scope: "bounded_calendar_order_search/1"`. If the cap stops search, a complete
incumbent remains usable; otherwise the count retains `incumbent_finish_milliseconds: null` and
stays unresolved. No prefix supplies partial garments. Exhaustive search can prove one count
infeasible without excluding a usable alternative cell. A missing complete allocation is
`not_converged` while valid bounds and unfinished searches still admit one; a complete exclusion
requires exhausted orders or independent bounds for every relevant allocation.

Every used cell's `schedule.ordering.calendar_timing` retains the serial incumbent's nullable
calendar finish, selected complete finish, finish lower bound, additional charged nodes, and
separate search-completion, budget, optimality and infeasibility fields. A calendar optimum may
use more productive setup/handling work to finish earlier; in that case the ordinary
`ordering.optimality_proven` remains false while the calendar proof can be true. Existing timing
totals still exclude calendar waiting. The parallel allocation propagates valid calendar finish
bounds; makespan, feed and thread-cost proofs remain separate.

Plan `/37`, production `/25` and parallel `/10` retain the policy and exact selected timelines.
Stitch generation, cell-qualified thread purchasing, recipe selection and material comparisons
use the same allocation and frozen source declarations. The workbench shows windows, delays,
final unloading and unresolved counts. Omitting independent calendars preserves the previous
once-per-cell feed rounding and serialized output. Synthetic regression and replay checks do not
establish physical factory performance, safe workholding or hardware execution permission.

## One operator tending autonomous-feed cells

Optional `production.parallel.shared_operator` supports a qualified person tending several machines.
The machines and fixture inventories remain independent, and every garment stays in one cell.
The source must explicitly qualify unattended feed, safe waiting, the actual handling/setup protocol
and the operator's travel. Existing independent-cell mode keeps its original inputs and output.

Shared mode requires these two declarations on the enclosing parallel policy:

```json
{
  "time_basis": "ceil_operation_feed_milliseconds/1",
  "independence": "independent_machines_and_fixtures_shared_operator/1"
}
```

The new operator policy has this shape, alongside the existing complete cell policies:

```json
{
  "model": "exclusive_setup_handling_autonomous_feed/1",
  "operator": "qualified-person-identity",
  "available_at_milliseconds": 0,
  "available_until_milliseconds": 3600000,
  "cells": {"cell-a": "FULL_CELL_SOURCE_HASH", "cell-b": "FULL_CELL_SOURCE_HASH"},
  "initial_arrival_milliseconds": {"cell-a": 100, "cell-b": 500},
  "transfers": [
    {"from": "cell-a", "to": "cell-b", "milliseconds": 400},
    {"from": "cell-b", "to": "cell-a", "milliseconds": 450}
  ],
  "max_search_nodes": 20000,
  "source": {"reference": "RETAINED_OBSERVATION", "accessed_on": "YYYY-MM-DD", "note": "EXACT_APPLICABILITY"},
  "method": "QUALIFIED_PHASE_TRAVEL_AND_UNATTENDED_FEED_PROTOCOL",
  "evidence": "measured"
}
```

The example numbers illustrate the input fields and are not physical observations. Actual inputs
need the complete source and their own durations. Estimated applicability or travel additionally
requires the operator policy's separate `allow_estimates: true`; material/process or setup consent
does not supply it. The optional operator end is inclusive and omission leaves the shift open ended.
All cell ends still apply. Every possible initial destination and every directed pair of different
cells needs explicit travel, including a zero if zero is qualified. Travel is additional to the
existing handling/setup timings and must be measured with compatible phase boundaries. Staying at
the same cell adds no inter-cell travel.

Use `production::parallel::operator::cell_sha256(&cell, &options)` to compute each content lock. It
covers the full physical cell policy, availability, setup/handling tables, fixture policy and actual
effective inherited/overridden recipes, access and process qualifications. Global production quantity,
allocation and purchasing are excluded. All supplied cells are checked even when idle; changing a
cell's recipe, timing or availability requires renewed qualification and its new lock. A hash alone
does not establish source applicability or qualify safe autonomous machinery.

For each operation the person travels, waits if necessary, handles the garment, changes the setup,
then releases the cell to autonomous feed. Handling and setup form one nonpreemptive attended block.
The person may travel to another cell during that feed. Final unloading is an explicit attended
operation after the last feed; both the cell and person stay reserved until it ends. Waiting at a
chosen destination occupies the person, so the search also considers different dispatch orders.
Existing fixture lifecycles remain active through any added waits in their cell.

Shared mode rounds **each complete operation's feed upward independently** to integer milliseconds.
The cell and all copy-count lower bounds use the sum of those operation ceilings. Padding before an
intervening setup, handling interval or wait cannot release later positive feed early: two 0.2 ms feeds
separated by attended work each receive a full 1 ms slot. Raw feed and total numerical padding remain
separate; padding can exceed 1 ms per cell. Independent-labor mode retains its prior once-per-cell
rounding and unchanged serialization.

The planner searches whole-garment allocations and dependency-ready operations jointly across
cells. The ordinary cell/count serial incumbent supplies a deterministic seed, but does not fix the
order of later search candidates. Every chosen next operation uses the actual directed setup and
handling transition from that cell's preceding operation; original predecessors, copy identity and
finite fixture lifecycles stay enforced. Complete schedules include every used cell's final unloading.
No additional request switch is needed: the existing bounded shared-operator policy selects this
search. Full source geometry is not duplicated across candidates. Seeds, allocation-prefix extensions
and operation/dispatch extensions consume the operator's reserved portion of the enclosing parallel
work limit, alongside all ordinary count solves, lower-bound DPs and exact returned
schedule replays. The operator cap must at least cover every operation plus final unloading of a
complete first-cell seed. The combined serial-reference and parallel limit remains 200000 units.

`ftx-sewing-parallel/12` includes `shared_operator.baseline` and `.selected` timelines with departure,
arrival, handling start, setup start, operator release and feed completion, plus actual global garment
identities. Travel, busy time and waiting are separate from aggregate machine feed and elapsed
makespan. If the first-cell seed fails a cell or operator limit, the complete selected feasible
assignment replaces it and `shared_operator.baseline_replaced` is true. Existing cell/count
`availability` receipts are explicitly a **cell-only relaxation**: a count that fits without
operator contention need not fit the combined timeline.

The `shared_operator.serial_order_scope` is `bounded_joint_operation_order_search/1`.
Its `search_nodes`, `search_complete` and `budget_exhausted` describe the joint operation and dispatch
search within the original allowance. The selected cells' `schedule.ordering.selected_order` is the
actual searched order used by stitch expansion and purchasing, including when it differs from the
productive-work seed. Independent complete DPs supply valid lower bounds for cell completion and
total attended work. The parent `optimality_proven` is true only when the actual feasible makespan
meets their valid global bound. A missing incumbent is unresolved unless an independent bound
proves the windows impossible; an unfinished search never proves unexamined operation orders fail.
The workbench displays actual local orders, joint search work and completion, and the separate
makespan, feed and complete-order-cost proofs in direct, manufacturing and scenario results.

Synthetic one-operation tests give two four-second feeds with 1100 ms initial loading/setup and
200 ms final unloading. Independent workers finish two cells in 5300 ms; one operator finishes in
6400 ms while attending them exclusively. Independent exhaustive allocation/dispatch checks add
asymmetric arrivals, directed travel, delayed cell starts and inclusive limits. Actual heterogeneous
recipes, generated stitch streams, combined yarn orders and bound-material studies use the selected
operator-constrained allocation through both native commands and the portable/browser interface.
The page displays these exact timelines and withdraws them when inputs change. These checks establish
the declared software model; physical seam quality, safe unattended equipment and hardware execution
still require their own evidence and authorization.

### Qualified shifts and breaks with autonomous feed

Optional `production.parallel.shared_operator.availability_calendars` reuses the routed scheduler's
`nonpreemptive_resource_windows/1` policy. Its `resources` map names the exact operator and/or declared
cell IDs; each value contains 1–16 sorted, strictly separated `{start_milliseconds, end_milliseconds}`
windows inside that resource's outer availability. Unnamed resources keep their contiguous outer
window. The calendar needs its own source, method, conditions, evidence and explicit consent for
estimates. Unknown IDs, operator/cell identity collisions and overlapping or out-of-bounds windows
refuse even when the affected cell would be idle.

Each worker interval from departure through destination waiting, handling and setup must fit one
operator opening. Each cell interval from handling start through the complete autonomous feed must
fit one cell opening. Final unloading is its own complete attended phase. The operator can therefore
take a declared break during qualified autonomous feed, but a machine feed cannot pause across a
machine break. A later opening can delay departure; that time is unoccupied and appears separately
as `calendar_delay_milliseconds`, rather than as busy time or occupied destination waiting.

The source must qualify inactive garment and fixture retention. Existing setup state and persistent
fixture holds continue through gaps; a calendar never releases held inventory. The scheduler
rechecks windows after shared-pool delays and rechecks pools after calendar delays. Its bounded
allocation and dispatch search retains complete feasible incumbents, and independently replayed
baseline/selected timelines check source durations, travel, exclusivity and every occupied window.
Cell/count availability receipts remain a relaxation before calendars and shared-resource contention.

For the synthetic two-cell example above, an operator opening `[0,1100]` followed by `[6000,30000]`
allows the first feed to run from 1100 to 5100 during the break. The selected complete allocation
finishes at 11300 ms with 4900 ms of unoccupied calendar delay. Moving the first opening's end to
1099 ms prevents the 1100 ms attended block from starting there; completion becomes 12400 ms.
These independently calculated examples test software interval semantics, not factory timing.

Local order can also determine whether the job fits at all. With two independent operations taking
2400 ms and 4000 ms, zero qualified setup/handling/travel, and cell openings `[0,4000]` and
`[10000,12400]`, the short-first serial seed cannot finish. The joint search selects the 4000 ms
operation first, then the 2400 ms operation in the later opening, completing at 12400 ms. The
returned local operation order, actual stitch stream and frozen native/portable study replay all
use that complete schedule. This synthetic case demonstrates the calendar-order capability; it
does not supply measured zero handling times or physical process qualification.

Shared-operator jobs, with or without calendars, use parallel report `/12` and shared-operator `/3`.
The report and workbench retain every declared window and its separate qualification,
including unused resources. Actual stitches, yarn demand, recipe selection and material/design
comparisons follow the resulting allocation. Feed-only and thread-only comparisons also include
the complete calendar-constrained production/selection domain in their protocol identity.

## Shared fixture and tool pools across cells

Optional `production.parallel.shared_workholding` lets independently qualified cells draw from one
finite fixture inventory while the existing shared operator handles their garments. This changes the
actual allocation and dispatch search: a cell cannot start handling until its requested pool units
are available. It retains the existing whole-garment cell assignment and each cell's admitted serial
operation order.

Use `independence: "independent_machines_shared_operator_and_workholding_pools/1"` together with
`shared_operator` and `time_basis: "ceil_operation_feed_milliseconds/1"`. The pool policy has this shape:

```json
{
  "model": "shared_workholding_pools/1",
  "release_protocol": "available_at_feed_completion_with_access_in_cell_handling/1",
  "cells": {"cell-a": "FULL_CELL_SOURCE_HASH", "cell-b": "FULL_CELL_SOURCE_HASH"},
  "resources": [{"id": "common-jig-pool", "capacity": 1}],
  "bindings": [
    {"cell": "cell-a", "resource": "local-jig-a", "pool": "common-jig-pool"},
    {"cell": "cell-b", "resource": "local-jig-b", "pool": "common-jig-pool"}
  ],
  "source": {"reference": "RETAINED_OBSERVATION", "accessed_on": "YYYY-MM-DD", "note": "EXACT_APPLICABILITY"},
  "method": "QUALIFIED_COMMON_POOL_ACCESS_AND_RETURN_WITHIN_CELL_HANDLING",
  "evidence": "measured"
}
```

The names and capacity above illustrate the schema, not an observed factory inventory. Every binding
names an existing resource in that cell's source-qualified `workholding` policy. Its existing per-copy
holds remain authoritative, including integer units and acquire/release operation identities. Unbound
local resources remain independent. A local resource can draw from only one pool, and the pool policy
must lock every declared cell through `operator::cell_sha256`, including idle cells. Recipe, material,
timing, fixture or availability changes invalidate those locks. Estimated inventory or applicability
requires separate `shared_workholding.allow_estimates: true` consent.

The release protocol must be independently supported by the source: pool access and return are
included in the existing cell handling times, and units become available when the declared release
operation's feed completes. No extra transfer duration is guessed. Acquisition occurs before handling
starts and continues through setup, feed, intervening operations and waits. Release and another
acquisition may occur at the same instant. The search waits for in-flight releases when possible and
rejects dispatch branches blocked by holds that have not reached their release operation. Operator
and cell windows still include all waiting and final unloading.

Parallel report `/5` includes `shared_workholding` with the exact source locks, capacities, bindings,
and complete baseline/selected reservation histories. Each hold records its physical cell, global
garment copy, local operation identities, units, acquisition time and release time. An independent
interval sweep verifies capacities, processes equal-time releases before acquisitions, and requires
zero final occupancy. The workbench displays these histories in sewing, manufacturing and scenario
results; ordinary report and options downloads preserve exact replay.

The joint search considers dependency-ready local orders while preserving the complete finite
fixture lifecycle. Shared pools can make an allocation wait or fail, but they do not turn the
cell-only timing lower bounds into a proof about shared-resource feasibility. An unfinished search
with no complete result remains unresolved unless an independent
bound proves impossibility. Pool accounting does not establish physical access, safe unattended
operation, garment transfers between cells or hardware permission.

## Route one garment through specialist cells

Optional `production.routing` lets each garment visit several qualified machines: for example,
join at one cell, reinforce at another, then return to the first for finishing. Every copy follows
the same explicitly supplied total route. Each original operation appears exactly once and every
authored predecessor must occur earlier. The scheduler can interleave copies and reuse installed
setups, while each specialist needs process qualification only for the operations it actually owns.

The following structural excerpt shows the routing fields inside `production`. Its durations are
illustrative. A runnable request must also provide the source-bearing `cells`, `cell_locks`, routing
source and transfer source described below; this excerpt supplies no factory qualification or hashes.

```json
{
  "production_copies": 2,
  "ordering": {"objective": "minimize_setup_changes", "max_search_nodes": 1},
  "routing": {
    "model": "fixed_operation_route/1",
    "objective": "minimize_makespan",
    "time_basis": "ceil_operation_feed_milliseconds/1",
    "protocol": "unloaded_between_operations/1",
    "independence": "independent_attended_cells_and_transfer_resource/1",
    "max_search_nodes": 10000,
    "staging_capacity": 2,
    "route": [
      {"operation": "join", "cell": "cell-a"},
      {"operation": "reinforce", "cell": "cell-b"},
      {"operation": "finish", "cell": "cell-a"}
    ],
    "transfer": {
      "id": "handoff-worker",
      "model": "serialized_unloaded_handoffs/1",
      "available_at_milliseconds": 0,
      "transfers": [
        {"from": "cell-a", "to": "cell-b", "milliseconds": 700},
        {"from": "cell-b", "to": "cell-a", "milliseconds": 700}
      ]
    }
  }
}
```

`cells` uses the existing configured-cell shape: unique `id`, availability, required
`configuration`, timed `ordering`, and `handling`. Each configuration supplies its complete
machine and `machine_sha256`, process qualifications, `qualification_refs`, and optional fixed
recipe/access overrides. Overrides and qualification locks may name only operations assigned to
that cell. Each cell's setup table must admit all of its actual directed setup transitions and its
initial setup. The existing handling model `serial_operation_transitions/1` supplies explicit
`initial_milliseconds` and `final_milliseconds` for **every owned operation**, with an empty
`transitions` list: routing applies a complete load and unload each time, including same-cell
successors. Source locks and estimate consent retain their ordinary independent admission rules.

Populate `cell_locks` as a map from each physical cell ID to
`ftx_export::sewing::production::parallel::operator::cell_sha256(cell, &options)`. This hashes the
complete typed cell and effective template, including recipes and timing. Recompute it from actual
inputs; neither a configuration name nor a reused qualification ID protects changed source content.
Both routing and transfer policies additionally require their own `source`, `method`, optional
`conditions`, and `evidence`; estimated applicability needs that policy's own `allow_estimates`.

The outer `machine` and qualification fields are retained template metadata in routing mode.
No all-capable serial reference machine is required. The legacy required `production.ordering`
field must be untimed count metadata, as in the excerpt, without initial setup or timing tables;
it does not control routed dispatch. Routing refuses an outer one-garment ordering, production
handling/workholding, or parallel allocation. Source geometry is built separately for each
specialist on the unchanged original pattern. All passes together must still cover both full
seam sides, including partial operations split across cells, and preserve all original dependencies.

By default every cell has its own independently qualified attending worker. Loading, setup, feed and
unloading occupy that cell and worker consecutively; **feed does not release the worker**. Unloading releases
the cell while the garment waits in staging or moves elsewhere. Needle/thread setup persists until
the cell's next operation. Without `bounded_staging`, all copies start in the first cell's unloaded
staging, and the declared `staging_capacity` applies at **every used cell** and must be at least the
complete copy count. The explicit finite-buffer policy below changes that entry/exit boundary.

Without explicit worker ownership or the transfer pool below, one separately qualified resource
performs all inter-cell handoffs without overlap. Each directed row includes complete positioning,
pickup, movement and deposit work
and return to its qualified
ready state before another handoff. Its duration is additional to source unloading and destination
loading; neither empty travel nor carrying time is inferred from a cell name. Supply exactly the
directed edges actually used by the route. Same-cell successors need no handoff. Cell and transfer
availability may have `available_until_milliseconds`; these inclusive limits cover complete
unloading and complete handoffs. A cell can finish one garment while another waits for the mover.

Optional cell `workholding` policies admit fixtures confined to one complete operation or, under
the explicit retained protocol below, reserved at their owning cell across several operations.
Separately qualified common pools and existing per-operation planar access checks still apply.
Moving an occupied fixture and autonomous feed require separately qualified extensions. Explicit
finite staging and worker sharing are described below. Eligible-machine domains retain the
selected cell's fixture obligations.

The bounded search appends a copy's next handoff and cell operation at their earliest admitted
times. It considers copy dispatch permutations for the fixed route; it does not enumerate arbitrary
prestaging and later cell reordering. Untouched copies with identical declared release and deadline
bounds (or all untouched copies when `copy_windows` is absent) are interchangeable, so search
branches only on the smallest untouched copy in each equivalence class while keeping all started
copies independently interleavable. The baseline executes each copy's route in copy order, while
independent cell clocks still permit overlap. A source-window failure of that seed allows a complete
feasible searched replacement. A work limit retains a complete incumbent; if none has been found,
the result is `not_converged`, not proof that the factory job is impossible.

`search_complete` concerns `coupled_handoff_cell_append_dispatch/1`. `optimality_proven` is stronger:
the selected completion must equal an independent lower bound from mandatory cell work, relaxed
directed setup entries, garment paths and transfer-resource work. Restricted search exhaustion alone
does not prove an unrestricted optimum. Up to 256 expanded operations and eight used cells are
admitted. `max_search_nodes` reserves at least a complete seed; two full baseline/selected replays
are reserved separately, and search plus replay cannot exceed 200000 work units.

Plan `/18`, production `/6`, routing `/1`, and stitch program `/7` retain the actual specialist
geometry, exact global garment IDs, per-operation phase boundaries and serialized handoffs. The
outer ordering report carries only dispatch identities and summed per-cell setup changes; it has
no serial timing or optimization proof. `ordering_report()` and `ordering_policy()` therefore
return no serial authority. Existing `parallel_makespan_seconds()` and
`sewing_parallel_makespan_seconds` consumers use actual routed completion. Thread requirements
repeat only each specialist's assigned operations, then combine exact yarn demands before one
ordinary whole-order purchasing evaluation. Explicit-cell previews use that cell's actual passes.

Both native command families, portable interfaces, recipe/material studies and the workbench use
these ordinary sewing inputs. Browser views show the route, actual cell recipes, complete operation
and transfer times, sources and exact reports. Synthetic `sewing_routing` regressions specify
specialist-only qualification, reentry, source changes, seam coverage, shared handoffs, inclusive
windows, bounded incumbents, actual stitches, purchasing, selection and study replay. The focused
Rust regressions pass. The separate real-command workflow and current compiled-WASM
acceptance remain distinct checks. No measured factory timing, physical seam quality or hardware
permission is established.

### Independently qualified parallel transfer carriers

Optional `routing.transfer_pool` lets the scheduler choose among several independent carriers for
each actual inter-cell handoff. It uses model `independent_unloaded_transfer_resources/1` and
`additional_resources`, an authored list of **1–7** ordinary transfer policies alongside the
existing primary `routing.transfer`. The pool requires its own `source`, `method`, optional
`conditions`, `evidence` and separate `allow_estimates` consent: individual carrier timings do not
establish that the carriers can operate simultaneously.

Each independent carrier uses `serialized_unloaded_handoffs/1`, its own unique `id`, outer
availability and source-bearing directed `transfers`. Its nonempty edge list may cover a subset of
the route's admitted directed edges. The primary and additional carriers must **jointly cover every
required edge**, including all adjacent eligible-cell combinations; none must be a universal mover.
For example, a route A → B → C can use a primary qualified only for A → B and another carrier
qualified only for B → C. An uncovered, extraneous or unknown edge refuses; a duration from another
carrier cannot fill missing qualification. Without a pool, the primary still covers the complete
edge domain. A carrier ID must differ from every cell, worker and other carrier. This independent
model refuses worker-owned transfers. To combine independent carriers with attending-worker
resources, use the qualified ownership model below.

Every supplied duration includes complete positioning, pickup, carriage, deposit and return to
that carrier's qualified ready state. The scheduler never infers location-dependent travel or
substitutes another carrier's duration. Optional `availability_calendars.resources` can name any
carrier, and the complete handoff must fit its own outer availability and one of its windows.
Different carriers can move different garments concurrently; each carrier remains exclusive.

Search considers eligible carriers in authored order, after the primary, for the actual selected
source and destination cells. Same-cell successors consume no carrier. Carrier choices share the
existing dispatch-node allowance and complete-incumbent rules; adding carriers does not multiply
the declared search budget. For each move, the copy-major baseline uses the first carrier that
qualifies its directed edge, considering the primary first and then the authored additional order.
It retains the primary everywhere when that resource covers the full domain. If the chosen seed
misses a window, bounded search can retain a complete feasible replacement using another qualified
carrier; seed selection does not silently borrow another resource's timing or availability.
The complete selected schedule continues through ordinary specialist stitch, thread-order,
recipe-selection and material-study consumers.

Finite staging, attending labor and local/shared fixtures retain their existing constraints.
An independent carrier reserves both source and destination staging slots throughout its complete
handoff under `bounded_staging`; a second carrier cannot bypass a full buffer. Any buffer-induced
delay rechecks the chosen carrier's clock and calendar along with the complete destination
operation. Independent movement never releases a machine's attending worker during its feed.

The lower bound uses the minimum qualified duration among carriers eligible for each directed
edge. Its parallel transfer-work relaxation divides unavoidable minimum work by the number of
declared carriers and uses the earliest carrier availability. It does not serialize all movement
through the primary or treat a late unused carrier as mandatory work. Bound equality remains the
only makespan-optimality proof; exhausted append dispatch does not establish unrestricted factory
optimality or infeasibility.

Pool requests use plan `/27`, production `/15` and routing `/10`. The nested
`ftx-sewing-transfer-pool/1` report retains the exact pool and primary policies plus baseline and
selected usage for every carrier, including unused alternatives. Each usage row reports handoff
count, occupied milliseconds and optional first-start/last-finish clocks. Routed handoffs add the
selected `resource` ID and remain in operation-dispatch order. Summed occupied carrier time is
resource work, separate from elapsed job completion.

The workbench's existing sewing, study and scenario result views show each carrier's baseline
and selected usage, all qualified directed timings, carrier availability and the actual resource
beside every selected handoff. Unused resources stay visible. The display preserves native
dispatch order and overlapping clocks; it does not reschedule or rank carriers. Exact policies,
source details and complete downloadable reports remain available for replay.

An independent replay verifies every reported carrier, qualified edge duration, outer/calendar
window, nonoverlapping use and usage total. Staging replay verifies the selected carrier's exact
duration as well. Omission preserves existing schemas and wire output. These are software
scheduling capabilities; `physical_pool_validated` remains false, and measured carrier
independence, factory throughput, physical access and hardware authorization remain separate.

### Combine independent and worker-owned carriers

Set `routing.transfer_pool.model` to `qualified_unloaded_transfer_resources/1` to choose between
independent carriers and resources operated by named attending workers in the same route. Set
`routing.independence` to `shared_attending_workers_and_qualified_transfer_resources/1`, or
`shared_attending_workers_workholding_and_qualified_transfer_resources/1` when using shared
fixture pools. The pool must include at least one explicitly owned carrier and an ordinary
`attending_labor` policy. Each carrier, including the primary, may qualify a nonempty subset of
directed edges; their union must cover the complete domain. The seed uses the first qualified
carrier per edge as described above. The existing eight-carrier limit applies.

Each independent carrier retains `serialized_unloaded_handoffs/1` and its complete ready-state
duration. Each owned carrier uses `attended_source_to_destination_handoffs/1` with its exact
`attending_worker` ID and independently qualified pickup/carry/deposit durations. Pool evidence
must qualify these physical resource identities and ownership relationships. Every owner needs
the existing complete initial-arrival and directed empty-travel domain, including cells where
they do not attend machines. Missing owners, travel, source evidence or estimate consent refuse.

A worker can own several carriers. Their machine duties and every owned handoff share one
exclusive clock and actual location; naming another cart cannot create another worker. Empty
approach and waiting occupy that person, and deposit updates their location before later work.
Independent carriers and different workers can overlap when all other resources allow it.
Worker and carrier calendars are checked separately over their respective occupied intervals.

Finite staging follows the carrier actually selected for each handoff. Independent transfers
reserve the source until handoff completion and the destination from handoff start. Owned
transfers release the source at pickup and reserve the destination from deposit. Fixture,
buffer or calendar delays recheck the complete coupled assignment. The existing bounded search
can replace an unavailable seed; only complete garment schedules become incumbents.
The labor lower bound relaxes optional carrying work rather than charging every move to the
primary owner. Equality with the independent lower bound retains its existing proof scope.

These requests use plan `/29`, production `/17`, routing `/12`, transfer-pool `/2`, attending-labor
`/4`, and, when requested, staging `/2`. Labor `owned_transfers` retains every owned policy,
including unused resources; `transfer` still identifies an owned primary when present. Actual
owned handoffs appear in labor timelines and per-worker usage, while all handoffs retain their
selected carrier in the route timeline. The workbench displays ownership, actual worker work,
unused alternatives and carrier-specific staging in ordinary sewing and material-study results.
Exact requests and reports remain downloadable. Existing independent-only pools and single
owned carriers keep their original schemas and behavior. Physical resource qualification,
factory throughput and hardware execution remain separate from this software scheduling model.

### Finite staging buffers and explicit batch entry/exit

Optional `routing.bounded_staging` with model `finite_unloaded_cell_buffers/1` schedules the
existing uniform `staging_capacity` as a finite slot resource at every cell. Capacity may be
smaller than the garment batch, but must be in `1..=4096`. The new policy requires its own
`source`, `method`, optional `conditions`, `evidence`, and separate `allow_estimates` consent.
Omission preserves the original complete-batch admission, schemas and timing arithmetic.

For cells with different qualified storage, supply `bounded_staging.cell_capacities` as a
complete map from configured cell ID to its own positive slot limit. The same source, method,
conditioning and estimate consent must qualify every declared value and the reservation protocol.
Every configured cell, including unused eligible alternatives, must appear exactly once; unknown,
missing, zero or greater-than-4096 capacities refuse. For example:

```json
"cell_capacities": {"cell-a": 2, "cell-b": 1}
```

This map replaces the uniform fallback at every cell. The original `staging_capacity` remains a
required valid fallback but supplies no additional inventory when an explicit map is present.
Omission or `null` retains the original uniform behavior and serialized output. Both the bounded
search and independent timeline sweep use the actual selected cell's limit, so a larger source
buffer cannot lend its spare slots to the destination. No new transfer capacity or storage outside
the declared first-loading/final-unloading boundary is inferred.

Explicit per-cell limits use plan `/33`, production `/21`, routing `/15` and nested staging `/3`.
The nested report's `cell_capacities` is the effective complete map; its `capacity` field records
only the authored uniform fallback. Exact requests, source protocols, selected stitches and
material-study comparisons retain the complete map even when some extra capacity is unused.
In the synthetic two-copy regression, a joining cell closing at 9600 ms needs two slots while the
independent carrier is unavailable until 20000 ms. A one-slot finishing buffer remains sufficient:
the complete job finishes at 25800 ms, with independently replayed peaks of two and one. These
declared software times and capacities do not establish measured factory storage or throughput.

The policy qualifies a different modeled boundary: each copy enters directly at its first actual
cell's loading start and leaves at its final unloading finish. External input queues, delivery and
finished-output storage are outside these buffers. Their transport or handling costs are not
inferred. Each intermediate unloaded garment reserves a slot until its next admitted loading or
handoff; the source qualification must support this entry/exit and reservation convention.

Handoff reservations respect the existing transfer model:

| Transfer model | Source reservation ends | Destination reservation begins |
|---|---|---|
| `serialized_unloaded_handoffs/1` | Complete handoff finishes | Complete handoff starts |
| `attended_source_to_destination_handoffs/1` | Qualified pickup starts | Qualified deposit finishes |

The independent mover's duration includes positioning and return, so its internal pickup/deposit
times are unknown. Reserving both buffers throughout that interval conservatively covers them.
The worker-owned model has explicit pickup/deposit boundaries and uses those actual boundaries.
Destination reservations end when loading starts. Same-cell continuation releases the previous
output slot at loading, without inventing a transfer. Intervals are half-open: a release at an
instant permits reuse at that same instant, and zero-duration stays consume no positive-time slot.

Finite staging can delay an incoming handoff or shift a complete operation until its output fits.
Loading, setup, feed and unloading remain one nonpreemptive interval; the scheduler does not add
an unqualified pause inside an operation. Every timing shift rechecks the existing cell, worker,
fixture, transfer and calendar constraints from the unchanged dispatch prefix. Closed historical
reservations remain relevant because dispatch construction is not chronological across cells.

An undispatched next operation leaves an open output reservation. Search can extend another copy
to close a blocking reservation, but never guesses its release. This conservative
`coupled_bounded_staging_append_dispatch/1` scope can exclude schedules requiring a release that
has not yet been constructed. A failed bounded search returns `not_converged`, not a general
deadlock or factory-infeasibility proof. A complete feasible incumbent survives search exhaustion;
the existing independent mandatory-work bound still governs makespan optimality.

Bounded staging uses plan `/26`, production `/14` and routing `/9`. The nested
`ftx-sewing-routing-staging/1` report retains the exact policy, capacity, entry/exit protocol and
handoff reservation convention. Baseline and selected timelines are independently reconstructed
and swept for capacity, with positive-duration per-copy/per-cell reservations, peak reserved slots
and final zero reservations at every admitted cell. Each row identifies its actual selected cell,
copy-scoped operation, `before_loading` or `after_unloading` boundary, and exact integer-millisecond
interval. These are slot reservations; the independent mover can reserve two cells for one garment
while it is in transit.

Fixed and eligible routes, retained fixtures, shared workers, worker-owned handoffs, finite
calendars and complete-order cost selection retain their existing authorities. Actual selected
operations still determine stitches, thread demand and modeled completion. Synthetic scheduling
checks do not establish measured factory timing, geometric staging access, physical seam quality
or hardware authorization; `physical_staging_validated` remains false.

### Finite fixtures during routed operations

Each routed cell may supply the existing `workholding` policy with its full machine content lock,
actual process/material qualification references, finite `resources`, per-copy `holds`, source,
method, conditions, evidence and separate estimate consent. Qualification coverage names exactly
that specialist's owned operations. Under `unloaded_between_operations/1`, every hold must have
the same `acquire` and `release` operation. That protocol cannot retain a cross-operation hold;
the explicit extension below reserves it at its owning cell without transporting an occupied fixture.
All holds on one operation accumulate; their combined demand must fit the declared local capacity.
The cell's exclusive execution then prevents those local reservations from overlapping between copies.
Matching resource names at different cells remain independent inventories.

To share an actual finite pool, add `routing.shared_workholding` using the existing
`shared_workholding_pools/1` shape and change routing `independence` to
`independent_attended_cells_shared_workholding_and_transfer_resource/1`. For example, this
structural excerpt binds two independently qualified local resources to one explicitly observed pool:

```json
{
  "model": "shared_workholding_pools/1",
  "release_protocol": "available_after_unload_with_access_in_cell_handling/1",
  "cells": {"cell-a": "FULL_CELL_LOCK", "cell-b": "FULL_CELL_LOCK"},
  "resources": [{"id": "common-jigs", "capacity": 1}],
  "bindings": [
    {"cell": "cell-a", "resource": "jig", "pool": "common-jigs"},
    {"cell": "cell-b", "resource": "jig", "pool": "common-jigs"}
  ]
}
```

The complete request must also provide the pool policy's independent `source`, `method`,
`conditions`, `evidence` and, for estimated applicability, `allow_estimates: true`. Its `cells` map
must cover every exact cell lock, including machine, recipe, process qualification, fixture policy,
handling and availability. Each binding names an existing cell-local resource and one declared
pool; a resource can draw from only one pool. Unbound local resources remain independent. Multiple
resources bound to the same pool contribute their full summed demand. A material/process or cell
change cannot reuse an old pool lock merely because its IDs are unchanged.

The release protocol explicitly qualifies access/acquisition inside the existing loading phase,
and complete return/release inside unloading. A reservation covers **loading, setup, feed and the
entire unloading phase**. It cannot release at feed completion or borrow from a hold that has not
finished unloading. Equal-time release may supply the next acquisition. No fixture travel duration
is guessed: its access and return must already be covered by the independent source qualification
and the locked cell handling observations. Garment handoffs keep their own separately qualified
resource and durations.

The actual dispatch search checks complete time intervals against all retained reservations.
This matters because dispatch construction order is not chronological: a later-dispatched cell
operation can start before an earlier-dispatched operation on another cell. A clear start instant
is insufficient if the operation would collide with a future reservation. Search finds the earliest
complete admissible interval, retains complete feasible incumbents under its existing shared work
cap, and replaces a copy-order seed when resource delays cause it to miss a window. Failure to find
an incumbent stays `not_converged`, scoped to the bounded fixed-route dispatch model.

Requested local or shared fixtures produce plan `/20`, production `/8`, routing `/3`, and nested
`ftx-sewing-routed-workholding/1`; the stitch payload remains `/7`. The nested report retains local
source qualifications/capacities/lifecycles, the exact optional pool policy and both complete hold
timelines. Separate event sweeps verify local and shared capacities, simultaneous release ordering,
peaks and zero final occupancy. Every hold identifies its actual cell, global garment copy, source
resource, optional pool and exact operation. Existing consumers use constrained routed completion,
while emitted stitches, source geometry and thread demand keep their ordinary authorities. Omitted
fixture policies preserve previous schemas and output.

In the synthetic two-copy specialist regression, one common jig changes selected completion from
12,600 to 14,700 milliseconds and the copy-order baseline becomes 16,100 milliseconds. Two supplied
units recover 12,600 milliseconds. These are exact software examples, not measured factory timing.
Direct regressions also cover full unloading, future reservations, accumulated/multiple pool demands,
independent local names, source invalidation, deadlines, bounded incumbents, stitch replay and material
study substitution. Total routed fixture inputs are bounded at 64 source holds, 1024 expanded holds
and 256 qualification references; each existing cell policy retains its own resource limits and
common pools retain the existing 16-pool/128-binding bound. Grip adequacy, physical pool access,
seam quality and machine execution authorization remain separate requirements.

### Retain a fixture at its cell across several operations

Set `routing.protocol` to `unloaded_operations_with_cell_retained_fixtures/1` to admit an existing
source-qualified hold whose `acquire` and `release` name different operations at the same cell.
For example, this fragment belongs inside that cell's existing `workholding.holds`:

```json
{
  "id": "return-jig",
  "resource": "jig",
  "units": 1,
  "acquire": "join",
  "release": "finish"
}
```

Both anchors must be eligible at the owning cell and release must follow acquisition in the route.
The actual physical copy must choose that same cell for both anchors. Selecting a different
release cell cannot abandon the original hold or borrow an unused alternative's source lifecycle.
Every cell's full material/process, machine, fixture and handling qualification remains required.
After changing a lifecycle, update its qualified cell locks; an old shared-pool lock cannot be reused.

The reservation starts at acquisition loading and ends **after the release operation finishes
unloading**. It remains occupied while that garment is unloaded, transferred to another specialist,
processed there, and returned, or while its cell is outside an operating window. This is reserved
inventory at the owning cell, not a claim that the garment stays clamped during transport. Every
operation still charges its complete supplied loading, setup, feed and unloading durations. Passive
inventory retention does not occupy an attending worker or bypass an operation's calendar.

If a shared pool is present, it must independently qualify the exact release protocol
`available_after_declared_release_unload_at_owning_cell/1`. Both the local capacity and bound pool
capacity remain occupied continuously. A retained jig cannot supply an intermediate operation's
additional jig demand. Acquisition at the exact completed release time is allowed; acquisition
inside unloading is not. No access, fixture movement or return duration is inferred.

In the synthetic two-copy A → B → A regression, local capacity one produces **41,100 ms** completion;
capacity two produces **23,200 ms**, reaching the independent machine-work lower bound. Both emit
the same 200 stitches. A single shared jig cannot complete the route when B also needs a jig while
A retains it; two shared units can. These are software known answers with declared synthetic times,
not measured factory throughput.

The complete one-jig request, including the synthetic qualifications and current content locks,
is available as an ordinary sewing example. It uses the existing synthetic pattern:

```sh
cargo run -p ftx-cli --bin ftx-materials -- sew-stitches \
  tests/fixtures/materials/synthetic-sewing-pattern.json \
  examples/sewing-routed-retained-options.json
```

In Materials, load the same pattern, freeze its selections, and evaluate those sewing options.
Choose `cell-a` and `join` in the operation sheet. Copy 0 reserves the jig at 0 ms.
The garment travels to `cell-b` for `reinforce`, while the jig stays at `cell-a`.
Select `finish` on `cell-a` to see the return and release at 18,800 ms. Copy 1 can then
acquire the jig. Each sheet shows only visits to the selected station and operation.
These timestamps come from the selected synthetic schedule. Continuous feed time alone
excludes loading, setup, transfers and unloading.

The declared search scope is `coupled_cell_retained_fixture_append_dispatch/1`. An undispatched
release has no invented time: the search conservatively reserves its open tail and considers
already-placed future reservations. Dispatching the actual release shortens that interval. This
construction can miss schedules that require an unconstructed release to admit another choice;
`search_complete` and thread-order cost proof apply only to this scope. Makespan optimality still
requires reaching the independent lower bound. No complete incumbent yields `not_converged`,
without establishing unrestricted infeasibility or an impossible deadline.

Retained requests use plan `/25`, production `/13`, routing `/8` and nested workholding `/2`.
The stitch format remains `/7`. Each retained report hold keeps `operation` as the exact acquisition
ID and adds `release_operation` for a distinct release; ordinary single-operation holds omit it.
Baseline and selected lifecycle reports independently reconstruct both actual anchors and replay
local/shared capacities, peaks and zero final inventory. The previous protocol, schemas and
single-operation output remain unchanged. Source and expanded-work limits are the same as above.
This delivers the retained-inventory slice of `ftx-pb2.2.16`; measured grip, access, seam quality,
physical timing and hardware authorization remain separate requirements.

## Choose eligible cells separately for each garment operation

`eligible_operation_route/1` retains the authored operation sequence but lets each physical copy
choose among independently qualified cells at each step. A bottleneck operation can therefore be
split between machines without requiring either cell to make the complete garment. This differs
from comparing several fully authored routes: eligible assignment is performed inside each admitted
policy, and the existing route-selection search can compare those complete policies separately.

Within an otherwise complete source-qualified routing request, replace the model and route fields:

```json
{
  "model": "eligible_operation_route/1",
  "route": [
    {"operation": "join", "cell": "cell-a", "eligible_cells": ["cell-a", "cell-b"]},
    {"operation": "reinforce", "cell": "cell-b", "eligible_cells": ["cell-b"]}
  ]
}
```

`cell` is the explicit seed assignment, not a preferred-machine cost or inferred eligibility.
Every nonempty `eligible_cells` list must contain that seed, contain no duplicates and name only
configured cells. Every configured cell must occur in at least one domain, although the selected
schedule may leave it idle. The fixed model rejects eligible lists and retains its prior reports.
The complete policy source must qualify the eligible domain, independently attending workers and
staging protocol. The modeled job begins with each garment already in its chosen first cell's
unloaded staging; transport into that initial distribution is outside this schedule. Subsequent
inter-cell moves always occupy the separately qualified handoff resource.

Each cell admits every operation for which it is eligible against the original pattern and its
own machine, recipe, material/process and access evidence. Loading/unloading observations and
setup transitions cover that cell's complete eligible subset. Recompute the ordinary full cell
locks after any configuration, recipe, timing or availability change. Merely leaving an alternative
unused cannot admit a stale source. Supply exactly every directed cross-cell pair between adjacent
eligible domains; staying at the same cell requires no transfer. Missing transfer evidence refuses
the complete declared domain rather than silently removing an inconvenient choice.

The search visits the seed cell first and other eligible cells in authored order for each next
copy operation. Its actual preceding cell determines the handoff, and each selected cell supplies
its own feed duration, setup, loading, unloading and inclusive operating window. An infeasible seed
can be replaced by a complete feasible mixed assignment. The existing search-and-replay budget,
256 expanded-operation limit and eight-cell limit apply. All eligible source plans share the station
reservation, and the largest eligible stitch count at each stage bounds the complete output before
search. A work limit never publishes a partially manufactured garment.

Eligible reports without fixtures use plan `/19`, production `/7`, routing `/2` and the existing
stitch `/7`. Adding local or shared fixtures uses plan `/20`, production `/8` and routing `/3`.
`routing.reference_scope: "seed_route_one_garment/1"` explicitly identifies the outer `seams`, feed
and stitch totals as one seed-route reference garment. **Actual batch totals and stitches come from
the selected timeline.** Each eligible `production.operations[]` row includes its actual `cell`;
its `seam_index`, qualification, stitch count and feed describe that cell's source operation.
The ordinary `total_*` methods and elapsed-completion consumer use the selected batch. Explicit-cell
previews identify precisely which global copies use that operation at that cell.

Thread channels and their start/end allowances are multiplied by the actual selected
`(cell, operation)` execution count. An admitted but unused recipe contributes no demand and does
not require consumption evidence for that unexecuted operation. Exact yarn totals aggregate across
all selected cells before one ordinary supplier order; the largest single operation/channel still
sets the continuous-length requirement. Comparisons retain only executed recipe qualifications,
while their protocol identity also locks the entire eligible routing policy: changing an unused
alternative or search cap must not silently preserve the same decision protocol.

Because cell assignment minimizes makespan, recipe/route selection with an eligible policy requires
`minimize_parallel_makespan`. Feed and yarn cost remain actual consequences of the selected schedule;
this inner search does not optimize them. The policy cannot establish a feed-minimum or thread-cost-
minimum result merely because one retained assignment has attractive values.

The relaxed lower bound combines minimum eligible operation work, unavoidable transfers, total cell
capacity and work forced onto a single cell. Optional setups and unused late-opening cells do not
become fictitious mandatory work. `search_complete` refers only to
`coupled_eligible_handoff_cell_append_dispatch/1`; `optimality_proven` additionally requires equality
with the independent lower bound. Arbitrary prestaging and later cell reordering are not enumerated.
The workbench shows every eligible recipe, its seed flag and actual selected copy count, including
zero-use alternatives, alongside the complete selected operation and transfer timeline.

Independent synthetic regressions enumerate small assignment/dispatch combinations and check mixed
window feasibility, actual geometry, yarn demand, complete-incumbent limits, source invalidation and
protocol identity. They establish this bounded software model, not measured factory throughput,
physical seam quality or hardware authorization. Optional local and shared inventories follow the
selected cell for every actual operation; retained lifecycles pair their actual owning anchors.

## Minimize occupied feed through qualified specialist routes

Set a fixed or eligible route's `objective` to `minimize_feed_milliseconds` and add
`feed_time_search: {}` to minimize the sum of each actual operation's separately ceiled feed
milliseconds across the complete batch. The optional
`feed_time_search.completion_deadline_milliseconds` limits final unloading inclusively. It remains
independent of every cell, worker, carrier, per-copy and calendar window. All original material,
recipe, fixture, staging and handling qualifications still apply. Thread-cost search is exclusive
with this objective.

This choice can favor a cell that occupies its needle for less time but becomes available later.
Raw continuous-feed seconds, scheduled integer feed and elapsed batch completion remain separate
readings. In particular, rounding the batch's raw feed once does not reproduce the sum of the
individually scheduled durations.

Search reuses the existing dispatch allowance and complete copy-major seed. A minimum-feed suffix
for each remaining route stage supplies a conservative bound that relaxes resource contention;
it does not establish assignment feasibility. Equal scores retain the first complete schedule.
Budget exhaustion retains a complete incumbent with an unproved objective.
`routing.feed_time_search` reports the selected integer score, independent lower bound, whether
that bound was reached, and the feed proof in the declared dispatch scope. The existing
`routing.optimality_proven` continues to describe makespan only.

The ordinary recipe selector accepts `objective: minimize_routed_feed_milliseconds` with schema
`ftx-sewing-selection/8` for recipe alternatives, or `/6` for complete authored route alternatives.
Every route must request the matching feed objective. An outer completion deadline tightens each
route's own limit before searching; it never loosens an existing one. Reports preserve exact
`scheduled_feed_milliseconds` and `feed_optimality_proven` on each trial and
`selected_scheduled_feed_milliseconds` for the winner. Material studies retain the same score and
complete source protocol, and selected options replay through ordinary stitches and previews.
Existing `minimize_feed_seconds` retains its original raw-seconds semantics. These conditional
numerical decisions do not qualify measured factory throughput or authorize hardware execution.

## Several specialist cells with fewer attending workers

With model `exclusive_full_operation_attendance/1`, optional
`production.routing.attending_labor` assigns every configured cell to exactly one explicit
physical worker. Multiple cells may share one person; separate workers can operate
concurrently. This protocol attends **every phase**, including feed. It does not infer the
autonomous-feed qualification used by whole-garment `parallel.shared_operator`.

Set routing `independence` to `shared_attending_workers_and_transfer_resource/1`, or to
`shared_attending_workers_workholding_and_transfer_resource/1` when sharing fixture pools.
The following is a structural excerpt; its invented durations are not labor measurements:

```json
{
  "attending_labor": {
    "model": "exclusive_full_operation_attendance/1",
    "cells": {"cell-a": "FULL_CELL_SHA256", "cell-b": "FULL_CELL_SHA256"},
    "workers": [{
      "id": "attending-worker", "cells": ["cell-a", "cell-b"],
      "available_at_milliseconds": 0,
      "available_until_milliseconds": 60000,
      "initial_arrival_milliseconds": {"cell-a": 100, "cell-b": 200},
      "transfers": [
        {"from": "cell-a", "to": "cell-b", "milliseconds": 300},
        {"from": "cell-b", "to": "cell-a", "milliseconds": 500}
      ]
    }],
    "source": {"reference": "YOUR_QUALIFIED_LABOR_SOURCE", "accessed_on": "2026-10-29"},
    "method": "Qualified full attendance, initial location, directed travel and worker availability",
    "conditions": {}, "evidence": "estimate", "allow_estimates": true
  }
}
```

Use the same full cell hashes as routing `cell_locks`, computed by the existing
`parallel::operator::cell_sha256` authority. Every configured cell belongs to one worker,
including eligible alternatives that the selected schedule leaves unused. Every worker needs
explicit initial travel to each owned cell and every directed pair between their cells.
Worker identities must be unique and distinct from the cells and garment-transfer resource.
Source applicability and estimate consent are independent of machine/process qualification.

An operation waits for its garment, machine, attending worker and fixture availability. The worker
is occupied from departure through any waiting, loading, setup, feed and complete unloading;
their inclusive shift must contain that entire interval. By default garment transfers use the separately
qualified independent handoff resource and unloaded staging. Reusing a person requires the explicit
source-to-destination ownership protocol below.
Fixed routes, eligible-cell choices, finite fixture pools and bounded dispatch all use this same
worker state. Optional work on an unused worker cannot raise the mandatory-work lower bound.

Requested labor produces plan `/21`, production `/9`, routing `/4` and nested
`ftx-sewing-attending-labor/1`. The nested report retains the exact policy, both complete timelines,
each worker's movement and operation phases, and separate travel/waiting/attendance totals.
The existing workbench shows these values in ordinary sewing, material and scenario results.
Stitch geometry and yarn demand still follow the selected cell's actual source operation.
Absent labor retains existing report versions and dedicated-attendant timing.

Synthetic routing regressions and actual native/portable replay cover the software contract.
They do not qualify measured labor, seam quality, unrestricted factory optimization or hardware
execution. The explicit eligibility model below permits different qualified people to attend a
cell during the job; qualified calendars specify breaks. Cooperative handling remains outside
these full-attendance models.

### Choose among qualified attending workers

Set `attending_labor.model` to `eligible_full_operation_attendance/1` to let each operation choose
one qualified attending worker. Each `workers[].cells` list becomes that person's explicit
machine qualification domain. Domains may overlap, every configured cell must be covered, and
**1–8 workers** are admitted even when there are fewer cells. A person can attend several cells,
and different qualified people can attend the same cell at different times. The existing labor
source must qualify those complete domains against the exact cell/recipe/timing locks; names or
similar machines do not establish interchangeable skills or different worker-specific feed rates.

A dedicated garment carrier may declare `cells: []` in this eligible model when they explicitly
own at least one qualified source-to-destination handoff edge. Their initial and directed travel
must cover every endpoint of every carrier they own, using the ownership rules below. This grants
no machine skills: every admitted operation/cell pair still needs a separately qualified attending
worker. A dedicated carrier omits `operation_cells`; an empty or nonempty operation map cannot
substitute for machine qualifications. Ordinary workers without an owned edge and all workers in
the exclusive model still need a nonempty machine domain. An owned resource with no qualified edges
does not admit an otherwise unqualified person, even if it declares unused travel observations.

Every person retains their own initial location, complete directed travel domain, outer shift and
optional nonpreemptive availability windows. The chosen worker is occupied from departure through
travel, waiting, loading, setup, feed and complete unloading. A different worker cannot take over
an operation midway through a break. Initial and directed travel are never borrowed from another
worker or inferred from cell names.

The copy-major seed chooses the first authored eligible worker for each cell. Search considers
eligible workers in authored order together with actual cell and transfer-carrier choices. Every
combined dispatch attempt consumes the existing node budget. A closed or unavailable seed worker
can be replaced by a complete feasible searched schedule; a work limit retains a complete
incumbent. All worker domains and travel tables are compiled once, and worker clock/location
state is bounded by eight people.

This model composes with finite staging, local/shared retained fixtures, independent transfer
carriers and qualified calendars. Buffer or fixture delays refit the chosen worker's complete
interval. Explicit worker-owned handoffs still occupy their named owner through approach,
waiting, pickup, carriage and deposit before machine attendance is considered. The operation
may then use that owner or another eligible person. Ownership never creates a second clock for
the same worker, and independent carrier pools retain their existing ownership restriction.

Lower bounds charge work to an individual only when every eligible assignment forces that work
onto that person. A separate total-attendance capacity relaxation uses the actual worker count.
Unused workers, optional travel and late availability cannot become fictitious mandatory work.
Bound equality governs makespan-optimality claims; exhaustive append dispatch remains scoped to
its declared scheduling model.

Eligible labor uses plan `/28`, production `/16`, routing `/11` and
`ftx-sewing-attending-labor/3`. Every routed operation adds its exact `attending_worker` ID, and
independent labor reconstruction uses that choice to verify qualified attendance, travel, windows
and nonoverlap. Baseline and selected labor histories include `worker_usage` for every declared
person, with operation/handoff counts, separate travel/waiting/attendance/carrying totals and
optional first-departure/last-finish clocks. A person used only for garment handoffs remains
visible as active; wholly unused people have no occupied endpoints. Existing fixed ownership
retains its schemas and omits the new fields. Ordinary selected stitch geometry, purchasing and
material-study consumers continue to use the same complete routed schedule.

The workbench's sewing, study and scenario views show each operation's actual attending worker,
the declared qualification domains and baseline/selected per-person usage. A handoff-only worker
remains active even with zero machine operations; an unused worker has no occupied endpoints.
Travel, waiting, attendance and carrying remain separate native totals. Exact report downloads,
source provenance and stale-input invalidation retain the existing worker/report authorities;
the browser does not reassign people or recompute schedules. The compiled native/Wasm replay
lane includes an eligible-worker capture with exact report-byte and download comparisons.

These source-qualified scheduling inputs do not establish measured worker skill, physical labor
performance, safe cooperative handling or hardware authorization. `physical_labor_validated`
remains false.

### Qualify different operations on the same machine

An eligible worker can optionally supply `operation_cells`, mapping original operation IDs to the
exact cells where that person may perform each operation. This permits, for example, one person
qualified to join at cell A and another qualified to finish at that same physical cell after the
garment returns from cell B. The machine, its setup state and its availability remain shared.
The existing labor source must qualify these operation-specific skills against the same complete
cell/recipe/timing locks; different worker-specific feed rates are not inferred.

```json
{
  "id": "joining-specialist",
  "cells": ["cell-a"],
  "operation_cells": {"join": ["cell-a"]},
  "available_at_milliseconds": 0,
  "initial_arrival_milliseconds": {"cell-a": 0},
  "transfers": []
}
```

This is a structural worker excerpt; the enclosing eligible labor policy still requires its source,
exact cell locks and every other qualified worker. An explicit map must be nonempty, each cell list
must be nonempty and unique, and every pair must be an actual admitted route operation/cell choice
within that person's `cells`. Its cell union must equal that worker's declared cell domain. The
collective workers must cover **every** admitted operation/cell pair, including unused eligible
machine alternatives. Unknown operations, seam names in place of operation IDs, copy-scoped IDs,
unsupported pairs, missing coverage and stale cell locks are refused. Exclusive fixed ownership does
not accept operation restrictions.

Omitting `operation_cells` preserves that person's qualification for all admitted operations at their
listed cells and omits the field from serialized output. Maps may be supplied for some or all eligible
workers. The seed chooses the first authored worker qualified for the actual operation and cell;
bounded search considers only that same domain. The independent labor replay checks both identities,
and forced-worker lower bounds use each operation's complete cell/worker alternatives. No qualification
is borrowed from a different operation performed on the same machine.

Travel, shift windows, nonpreemptive calendars, finite staging, fixture reservations and owned garment
handoffs retain the existing full-attendance protocol and the same per-person clock. Owning a carrier
does not qualify its worker to sew at either endpoint. Explicit operation qualifications produce plan
`/30`, production `/18`, routing `/13` and nested labor `/5`; the exact maps remain in the retained policy.
Inputs without maps retain their existing report versions, timing and qualification behavior.

## An attending worker can also carry garments

An explicit `routing.transfer.attending_worker` names one existing `attending_labor.workers[].id`.
That person performs every actual inter-cell handoff as well as their assigned machine operations.
The resource ID remains distinct from every worker ID; equal names never infer shared ownership.
Both the route and labor sources must qualify this assignment, the complete visit/travel domain and
the worker's availability. The transfer source independently qualifies pickup, carrying and deposit.

Ownership requires `transfer.model: "attended_source_to_destination_handoffs/1"`. A supplied duration
starts with pickup of an already unloaded garment at the source and ends after deposit at the
destination, with the worker also at that destination. It excludes empty approach to the source and
any return trip. **Legacy `serialized_unloaded_handoffs/1` durations include positioning and return
to a qualified ready state and cannot be relabeled as this different phase law.** Supply observations
qualified for the requested model. This structural example uses invented software durations:

```json
{
  "independence": "shared_attending_workers_and_worker_owned_transfer_resource/1",
  "transfer": {
    "id": "handoff-resource",
    "model": "attended_source_to_destination_handoffs/1",
    "attending_worker": "attending-worker",
    "available_at_milliseconds": 0,
    "transfers": [{"from": "cell-a", "to": "cell-b", "milliseconds": 700}],
    "source": {"reference": "YOUR_QUALIFIED_CARRYING_SOURCE", "accessed_on": "2026-10-30"},
    "method": "Qualified source pickup, carrying and destination deposit; empty approach is separate, with no return included",
    "conditions": {}, "evidence": "estimate", "allow_estimates": true
  }
}
```

With common fixture pools, use
`shared_attending_workers_workholding_and_worker_owned_transfer_resource/1`. The transfer owner's
`initial_arrival_milliseconds` declares their exact travel domain. It must include the machines they
attend and both endpoints of **every qualified edge on every carrier they own**, including unused
eligible alternatives. Their `transfers` must cover every directed pair of distinct cells in that
domain. A worker who attends A and carries only A→B therefore needs qualified travel at A and B;
another worker can attend B and carry only B→C with a B/C travel domain. Neither needs observations
for an unrelated zone. If one person owns both carriers, their domain must include A, B and C,
including empty return travel between those zones.

The initial-arrival table may include additional configured cells when all initial and directed
travel observations for that complete declared domain are qualified. Existing full-factory tables
therefore remain valid. Unknown cells, missing carrier endpoints, partial directed tables and
duplicate trips refuse; a missing observation never becomes zero travel. Their `cells` still lists
only machines they attend, and carrier ownership does not qualify sewing at an endpoint. Workers
without a carrier retain their exact attended-cell travel domains. Separate workers may supply
different observed travel durations for the same directed edge.

For each actual move, the owner first travels empty from their previous operation or handoff endpoint
to the garment's source. They remain occupied while waiting for full source unloading and transfer
resource readiness, then perform the complete pickup/carry/deposit interval. The same worker clock
and location govern all these phases and subsequent machine work. If they also attend the destination,
that operation starts from the destination without charging a second source-to-destination trip.
If someone else attends it, the mover is available after deposit while that other person operates.
The mover's next visit starts from the actual deposit location, even if it is not one of their machines.

Worker shifts inclusively contain empty approach, waiting, handoffs and attended machine phases.
The transfer resource's inclusive window contains pickup through complete deposit; the worker may
approach before the resource opens and wait at the source. Staging remains fully unloaded and sized
for the batch. Ordinary source holds release after complete unloading; explicitly retained holds
stay reserved at their owning cell until their declared release finishes unloading. Destination
fixtures are acquired for the later destination operation. No occupied fixture is transported,
and no physical travel speed, return law or cooperative handling is inferred.

Fixed routes, eligible assignments and finite fixture pools share this exact state transition.
A failed copy-major seed may be replaced by a complete feasible searched execution, and a bounded
search retains only complete incumbents. The labor lower bound adds only minimum unavoidable
handoff work to forced machine work. It relaxes setup, empty travel and incompatible adjacent choices;
optional handoffs and unused late workers cannot create a false minimum. Exhausting append dispatch
still does not prove unrestricted factory optimality or enumerate arbitrary independent prestaging.

Requested ownership produces plan `/22`, production `/10`, routing `/5` and nested labor `/2`.
`attending_labor.transfer` retains the exact ownership and source-qualified transfer policy.
Baseline/selected labor `transfers` retain global source/destination operation IDs, worker/resource,
previous worker location, source/destination cells, departure, arrival, pickup start and deposit finish.
Labor travel/waiting totals include empty approaches and pre-pickup waiting; `transfer_milliseconds`
counts pickup/carry/deposit separately from machine `attended_milliseconds`. Selected stitches still
come from each actual chosen cell and copy. Omitted ownership preserves prior model, schemas and
serialized fields. Synthetic regressions establish these software rules, not measured labor capacity,
factory throughput, seam quality or hardware authorization.

## Routed operating calendars: shifts, breaks and maintenance windows

Optional `production.routing.availability_calendars` restricts any existing specialist cell,
attending worker or transfer resource to explicit nonpreemptive windows. Both fixed and eligible
routes use the same calendar scheduler. Standalone serial and whole-garment parallel policies
retain their existing availability model. This example uses synthetic software timings:

```json
{
  "availability_calendars": {
    "model": "nonpreemptive_resource_windows/1",
    "resources": {
      "cell-a": [
        {"start_milliseconds": 0, "end_milliseconds": 5299},
        {"start_milliseconds": 10000, "end_milliseconds": 20000}
      ],
      "handoff-resource": [
        {"start_milliseconds": 0, "end_milliseconds": 15999},
        {"start_milliseconds": 17000, "end_milliseconds": 25000}
      ]
    },
    "source": {"reference": "YOUR_QUALIFIED_CALENDAR_SOURCE", "accessed_on": "2026-10-30"},
    "method": "Resource-specific operating windows and complete nonpreemptive occupancy",
    "conditions": {},
    "evidence": "estimate",
    "allow_estimates": true
  }
}
```

Each key names an existing physical resource; an unlisted resource keeps its outer availability.
The calendar needs its own source, method, conditions, evidence class and explicit estimate consent,
independently of machine, process, handling and labor qualifications. Existing cell locks still
apply. This planning input does not query or reserve a live factory calendar.

Every named resource has 1–16 strictly sorted, separated windows inside its existing
`available_at_milliseconds` and optional `available_until_milliseconds` bounds. Endpoints are
inclusive exact integer milliseconds from the common job origin, at most `9007199254740991`.
Touching windows are rejected; combine continuous availability into one window. A zero-length
window can admit only zero-duration occupancy. Unknown IDs, empty calendars, overlapping windows,
excess windows and out-of-domain clocks refuse. Up to 17 resources can be named: eight cells,
eight workers and the transfer resource.

The complete machine interval—loading, setup, feed and final unloading—must fit one cell window.
A 5,300 ms operation misses a window ending at 5,299 ms and moves intact to the next window.
A handoff occupies its transfer resource through complete deposit. Worker windows also contain
empty approach, waiting and the whole attended operation or owned handoff. Departure may move
to a later window; inactive time before departure is not charged as occupied waiting. An owned
handoff must fit both the worker and transfer calendars.

Fixture and calendar delays are rechecked together. Each advance crosses a bounded window opening
or retained fixture release. Gaps preserve setup, worker location and retained state; they do not
imply travel, inventory return, setup reset or preemption. Complete operations remain dispatch units.
An unavailable or too-late seed can be replaced by a complete eligible alternative. A branch that
cannot finish inside the exact clock domain is unavailable, without clamping or preventing other
qualified cells from being searched. Conservative lower bounds ignore calendar gaps; budget
exhaustion retains only complete incumbents and does not prove unvisited schedules infeasible.

Calendar jobs use plan `/23`, production `/11` and routing `/6`. The routing report retains the
exact `availability_calendars` policy. The workbench displays each window beside authoritative
operation and transfer timelines; retained requests replay without browser-side rescheduling.
Omission preserves the original schemas and scheduling path.

Synthetic regressions cover complete-phase endpoints, worker travel, shared handoff windows,
fixture-induced closures, eligible alternatives, finite search, source admission and late-clock
branches. Native/portable replay checks actual selected stitches and complete schedules. These
checks do not establish empirical labor capacity, factory throughput, seam quality or hardware
authorization.

## Individual garment arrivals and completion deadlines

Specialist routing can declare a complete `copy_windows` policy when cut kits become available at
different times or individual garments have different completion requirements:

```json
{
  "copy_windows": {
    "model": "explicit_copy_release_and_completion/1",
    "copies": [
      {"copy": 0, "available_at_milliseconds": 6000, "complete_by_milliseconds": 20000},
      {"copy": 1, "available_at_milliseconds": 0, "complete_by_milliseconds": 8800}
    ],
    "source": {
      "reference": "YOUR_ARRIVAL_AND_WAITING_SOURCE",
      "accessed_on": "2026-11-08",
      "note": "Declared kit availability and unloaded waiting at each eligible first cell"
    },
    "method": "Available kits may wait unloaded at their selected first cell until complete loading starts; deadlines are authored order requirements",
    "conditions": {},
    "evidence": "estimate",
    "allow_estimates": true
  }
}
```

Place this object inside `production.routing`. Name every resolved physical garment copy exactly
once, using its existing zero-based index. Row order does not change identity or dispatch priority.
Release and optional completion times are inclusive integer milliseconds from the common job origin,
at most `9007199254740991`; a deadline cannot precede that copy's release. Omitted deadlines impose
no extra completion requirement. Unknown, duplicated or missing copies refuse before planning.

This policy independently qualifies availability and unloaded waiting at whichever first cell the
route selects. Inbound transport and that pre-loading holding area are outside the modeled route;
the optional finite in-process staging buffer still begins at first loading. The source must support
that boundary and every eligible first-cell choice. No kit is assumed to arrive through an unmodeled
carrier, and no capacity for an external holding area is inferred. Deadlines are authored scheduling
requirements, not measured material properties or predictions of physical factory performance.

First loading cannot precede release. Final unloading must finish on or before the individual
deadline, in addition to any whole-batch deadline. Existing cell, worker, fixture, carrier, finite
staging and calendar constraints remain in force; a late copy-major seed can be replaced by a
complete feasible dispatch. After the copy-major seed, the bounded search tries the garment with
the least remaining deadline slack first. It estimates the earliest finish of each unfinished
garment using its release or current location, the next eligible cell's current availability, and
the minimum loading, feed, unloading and handoff time along a connected eligible route to completion.
A dispatch that leaves another garment past its deadline even under this optimistic estimate ends
that search branch. Setup and future contention can delay the actual finish. Every selected
operation still passes the complete timing checks and replay. Equal slack retains physical copy ID
order. A search that exhausts its allowance before finding a complete schedule remains unresolved.

The routing report retains the exact policy plus baseline and selected rows for each copy: its
actual first cell, release, first loading, pre-loading wait, final unloading, optional deadline and
deadline slack. New-policy jobs use plan `/31`, production `/19` and routing `/14`. Omitting
`copy_windows` preserves the earlier schemas, timestamps and serialized output. These planning
receipts neither reserve live factory resources nor authorize machine execution.

The materials workbench shows both schedules' per-copy arrivals, first loading, unloaded wait,
final unloading, deadlines and slack in exact integer milliseconds. Missing deadlines remain explicit.
The sewing, manufacturing-study and scenario views retain the full arrival/waiting qualification.

### Minimize the worst delivery delay

Set `production.routing.objective` to `"minimize_maximum_tardiness"` and add
`due_at_milliseconds` to at least one row in the existing qualified `copy_windows.copies` policy.
For example, `{"copy":1,"available_at_milliseconds":0,"due_at_milliseconds":8000}` gives garment
1 a delivery target eight seconds after the job origin. A kit can arrive after its due time.
The delay is the positive part of complete final unloading time minus the due time. The search
minimizes the largest delay across the targeted garments, retaining the first complete schedule
when scores tie. Other copies still consume all their qualified resources. Any `complete_by_milliseconds`
value remains a hard constraint, including on a garment with a soft target.

Both fixed and eligible routes use the same copy, machine, worker, staging, transfer and calendar
authority. Each copy's relaxed completion through eligible cells supplies a lower bound. The
`maximum_tardiness` report gives the baseline, selected and lower-bound delays in exact integer
milliseconds and records whether the search proved its minimum within the stated dispatch scope.
A bounded feasible incumbent can still have avoidable delay. Each targeted row includes its
due time and actual tardiness. In the two-copy fixed-route synthetic fixture, moving the second
garment to the front reduces its delay from 4,600 ms to 800 ms while producing the same 120 stitches.
These jobs use plan `/40`, production `/28`, routing `/17` and copy windows `/2`.

## Bounds and remaining scope

The expanded graph supports at most **256 copy/operation pairs** and 1–200000 examined search nodes.
For example, 32 copies with eight source operations use all 256 pairs. Every dependency, fixture
acquisition/release and completed operation remains exact across the full graph on native and WASM.
Search state uses four fixed 64-bit words; increasing the batch does not increase the node cap or
change the traversal, objective or proof rules. Existing one-garment ordering keeps its 20-operation
limit. Handling and workholding retain their independent 63-source-operation qualification limits;
many physical copies reuse those source policies and geometry.

Parallel count-allocation work and routed complete replays must still fit their original aggregate
200000-work bounds. For example, 256 one-operation copies on two independent cells require more
allocation work than the small example budget provides; an insufficient reservation refuses before
search. The expanded stitch budget and resource/source limits remain in force. A search limit returns
a complete feasible incumbent and a sound lower
bound with `budget_exhausted: true` and `optimality_proven: false`; it never returns a partial garment
or proves unvisited schedules infeasible. Full search proves only the declared count/time objective
under the declared predecessor graph and source table.

Serial mode covers a single declared machine/configuration; qualified parallel mode assigns whole
garments to explicitly independent instances, with separately admitted configurations in version 2.
Those modes retain needle/thread
transitions, optional source-qualified finite workholding and explicit serial operation/copy handling
inside each used cell. Routing instead admits the specialist operation, staging and handoff
protocol above, with fixed assignments or explicit eligible-cell domains. None infers additional
machines, undeclared inventory, grip adequacy, three-dimensional machine approach,
acceleration or measured seam quality. Planar seam access requires its own independently qualified
policy. These other physical constraints remain open under `ftx-pb2`/`ftx-sp2`; hardware
authorization remains false.

The focused `sewing_production` tests cover shared setups, directed timing, complete incumbents,
quantity conflicts, unchanged legacy output, source-material refusal, actual repeated stitch travel,
allocation limits and 63/64/128/192/256-operation arithmetic. Large-batch regressions retain every
actual stitch, copy-scoped predecessor and fixture lifecycle, distinguish a 255-node unfinished
search from a complete 256-node improvement, and verify parallel allocation and specialist handoffs.
Workholding cases additionally compare constrained
count/time optima to independent exhaustive enumeration, verify finite integer demands, lifecycle
precedence, complete bounded incumbents, source invalidation and exact stitch replay. Existing
`sewing` and `sewing_program` tests preserve the original numerical and geometric behavior.
